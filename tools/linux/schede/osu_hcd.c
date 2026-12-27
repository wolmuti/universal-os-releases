// SPDX-License-Identifier: GPL-2.0
/*
 * Universal OS by wolmuti: a USB controller made of messages.
 *
 * Universal OS drives the real controllers and hands over single devices (Bluetooth radios):
 * here they appear on the ports of a root hub, so that the original drivers can use them.
 * One message per read or write:
 *   to us:   'A' port speed 0                 plugged in (speed: 0 low, 1 full, 2 high or more)
 *            'D' port 0 0                     unplugged
 *            'R' port status 0 tag:4 data     outcome: 0 done, 1 refused, 2 failed
 *   from us: 'C' port 0 0 tag:4 setup:8 data  control request
 *            'T' port endpoint 0 tag:4 data   transfer out; in: the length wanted, 4 bytes
 *            'X' port 0 0 tag:4               never mind
 * The other letters belong to the Bluetooth bridge (net/bluetooth/osu_bt.c).
 */
#include <linux/interrupt.h>
#include <linux/platform_device.h>
#include <linux/slab.h>
#include <linux/unaligned.h>
#include <linux/usb.h>
#include <linux/usb/hcd.h>
#include <irq_kern.h>
#include <irq_user.h>
#include <os.h>
#include <osu.h>

#define PORTS	8
#define HEAD	8
#define MOST	4096

struct work {
	struct list_head list;
	struct urb *urb;
	u32 tag;		/* 0: still waiting for its turn */
	int port, at;		/* bytes already moved */
};

static DEFINE_SPINLOCK(lock);
static LIST_HEAD(works);
static struct usb_hcd *hcd;
static u32 port[PORTS], tags;
static int usb_fd = -1;
static u8 inbox[HEAD + MOST + 16];

int osu_bt_message(const u8 *b, int n);
int osu_usb_write(const void *b, int n);

int osu_usb_write(const void *b, int n)
{
	return usb_fd < 0 ? -ENODEV : os_write_file(usb_fd, b, n);
}

static int msg(char kind, int p, u8 a, u32 tag, const void *x, int nx, const void *y, int ny)
{
	u8 *b = kmalloc(HEAD + nx + ny, GFP_ATOMIC);
	int r;

	if (!b)
		return -ENOMEM;
	b[0] = kind;
	b[1] = p;
	b[2] = a;
	b[3] = 0;
	put_unaligned_le32(tag, b + 4);
	memcpy(b + HEAD, x, nx);
	memcpy(b + HEAD + nx, y, ny);
	r = osu_usb_write(b, HEAD + nx + ny);
	kfree(b);
	return r < 0 ? r : 0;
}

static int piece(struct work *w)
{
	return min_t(int, w->urb->transfer_buffer_length - w->at, MOST);
}

/* The next piece of a request, if nothing else is going on in the same place. */
static void go(struct work *w)
{
	struct urb *u = w->urb;
	bool in = usb_urb_dir_in(u), ctl = usb_pipecontrol(u->pipe);
	u8 *data = u->transfer_buffer;
	int n = piece(w), r;
	__le32 want = cpu_to_le32(n);
	struct work *o;

	list_for_each_entry(o, &works, list)
		if (o != w && o->tag && o->urb && o->urb->ep == u->ep)
			return;
	w->tag = ++tags ?: ++tags;
	if (ctl)
		r = msg('C', w->port, 0, w->tag, u->setup_packet, 8, data, in ? 0 : n);
	else
		r = msg('T', w->port, u->ep->desc.bEndpointAddress, w->tag,
			in ? (void *)&want : data + w->at, in ? 4 : n, NULL, 0);
	if (r)
		pr_err("osu-usb: %d\n", r);
}

static void finish(struct work *w, int status)
{
	struct urb *u = w->urb;
	struct usb_host_endpoint *ep = u->ep;
	struct work *o;

	list_del(&w->list);
	u->hcpriv = NULL;
	kfree(w);
	usb_hcd_unlink_urb_from_ep(hcd, u);
	spin_unlock(&lock);
	usb_hcd_giveback_urb(hcd, u, status);
	spin_lock(&lock);
	list_for_each_entry(o, &works, list)
		if (o->urb->ep == ep) {
			if (!o->tag)
				go(o);
			break;
		}
}

static void outcome(u32 tag, int status, const u8 *b, int n)
{
	struct work *w;
	struct urb *u;
	int want;

	list_for_each_entry(w, &works, list)
		if (w->tag == tag && tag)
			goto found;
	return;
found:
	u = w->urb;
	want = piece(w);
	if (status) {
		finish(w, status == 1 ? -EPIPE : -EPROTO);
		return;
	}
	if (usb_urb_dir_in(u)) {
		n = min(n, want);
		memcpy(u->transfer_buffer + w->at, b, n);
	} else {
		n = want;
	}
	w->at += n;
	u->actual_length = w->at;
	if (n == MOST && w->at < u->transfer_buffer_length &&
	    !usb_pipecontrol(u->pipe)) {
		w->tag = 0;
		go(w);
		return;
	}
	finish(w, usb_urb_dir_in(u) && w->at < u->transfer_buffer_length &&
		  (u->transfer_flags & URB_SHORT_NOT_OK) ? -EREMOTEIO : 0);
}

static irqreturn_t osu_usb_irq(int irq, void *data)
{
	int n;

	while ((n = os_read_file(usb_fd, inbox, sizeof(inbox))) > 0) {
		int p = inbox[1];

		if (n < 4)
			continue;
		if (inbox[0] == 'R' && n >= HEAD) {
			spin_lock(&lock);
			outcome(get_unaligned_le32(inbox + 4), inbox[2], inbox + HEAD, n - HEAD);
			spin_unlock(&lock);
		} else if ((inbox[0] == 'A' || inbox[0] == 'D') && p < PORTS) {
			spin_lock(&lock);
			port[p] &= USB_PORT_STAT_POWER | USB_PORT_STAT_C_CONNECTION << 16;
			port[p] |= USB_PORT_STAT_C_CONNECTION << 16;
			if (inbox[0] == 'A')
				port[p] |= USB_PORT_STAT_CONNECTION |
					(inbox[2] >= 2 ? USB_PORT_STAT_HIGH_SPEED :
					 inbox[2] == 0 ? USB_PORT_STAT_LOW_SPEED : 0);
			spin_unlock(&lock);
			usb_hcd_poll_rh_status(hcd);
		} else {
			osu_bt_message(inbox, n);
		}
	}
	return IRQ_HANDLED;
}

static int osu_enqueue(struct usb_hcd *h, struct urb *u, gfp_t mem)
{
	struct usb_ctrlrequest *c = (void *)u->setup_packet;
	unsigned long flags;
	struct work *w;
	int err;

	if (usb_pipeisoc(u->pipe) || !u->dev->portnum || u->dev->portnum > PORTS)
		return -EINVAL;
	w = kzalloc(sizeof(*w), mem);
	if (!w)
		return -ENOMEM;
	w->urb = u;
	w->port = u->dev->portnum - 1;
	spin_lock_irqsave(&lock, flags);
	err = port[w->port] & USB_PORT_STAT_CONNECTION ? usb_hcd_link_urb_to_ep(h, u) : -ENODEV;
	if (err) {
		kfree(w);
		goto out;
	}
	u->hcpriv = w;
	u->actual_length = 0;
	list_add_tail(&w->list, &works);
	/* the real address was given long ago by the real controller */
	if (usb_pipecontrol(u->pipe) && !c->bRequestType && c->bRequest == USB_REQ_SET_ADDRESS)
		finish(w, 0);
	else
		go(w);
out:
	spin_unlock_irqrestore(&lock, flags);
	return err;
}

static int osu_dequeue(struct usb_hcd *h, struct urb *u, int status)
{
	unsigned long flags;
	struct work *w;
	int err;

	spin_lock_irqsave(&lock, flags);
	err = usb_hcd_check_unlink_urb(h, u, status);
	w = u->hcpriv;
	if (!err && w) {
		if (w->tag)
			msg('X', w->port, 0, w->tag, NULL, 0, NULL, 0);
		finish(w, status);
	}
	spin_unlock_irqrestore(&lock, flags);
	return err;
}

static int osu_hub_status(struct usb_hcd *h, char *buf)
{
	unsigned long flags;
	int i;

	buf[0] = buf[1] = 0;
	spin_lock_irqsave(&lock, flags);
	for (i = 0; i < PORTS; i++)
		if (port[i] >> 16)
			buf[(i + 1) / 8] |= 1 << (i + 1) % 8;
	spin_unlock_irqrestore(&lock, flags);
	return buf[0] || buf[1] ? 2 : 0;
}

static int osu_hub_control(struct usb_hcd *h, u16 type, u16 value, u16 index, char *buf, u16 len)
{
	unsigned long flags;
	int err = 0, i = (index & 0xff) - 1;

	if (type != GetHubDescriptor && type != GetHubStatus && type != SetHubFeature &&
	    type != ClearHubFeature && (i < 0 || i >= PORTS))
		return -EPIPE;
	spin_lock_irqsave(&lock, flags);
	switch (type) {
	case GetHubDescriptor: {
		struct usb_hub_descriptor *d = (void *)buf;

		memset(d, 0, sizeof(*d));
		d->bDescriptorType = USB_DT_HUB;
		d->bDescLength = 7 + 2 * 2;
		d->bNbrPorts = PORTS;
		d->wHubCharacteristics = cpu_to_le16(HUB_CHAR_INDV_PORT_LPSM | HUB_CHAR_COMMON_OCPM);
		memset(d->u.hs.PortPwrCtrlMask, 0xff, 2);
		break;
	}
	case GetHubStatus:
		put_unaligned_le32(0, buf);
		break;
	case GetPortStatus:
		put_unaligned_le32(port[i], buf);
		break;
	case SetPortFeature:
		if (value == USB_PORT_FEAT_POWER)
			port[i] |= USB_PORT_STAT_POWER;
		else if (value == USB_PORT_FEAT_RESET && port[i] & USB_PORT_STAT_CONNECTION)
			port[i] |= USB_PORT_STAT_ENABLE | USB_PORT_STAT_C_RESET << 16;
		else if (value == USB_PORT_FEAT_SUSPEND)
			port[i] |= USB_PORT_STAT_SUSPEND;
		break;
	case ClearPortFeature:
		if (value >= USB_PORT_FEAT_C_CONNECTION)
			port[i] &= ~(1u << value);
		else if (value == USB_PORT_FEAT_ENABLE || value == USB_PORT_FEAT_SUSPEND)
			port[i] &= ~(1u << value);
		break;
	case SetHubFeature:
	case ClearHubFeature:
		break;
	default:
		err = -EPIPE;
	}
	spin_unlock_irqrestore(&lock, flags);
	return err;
}

static int osu_start(struct usb_hcd *h)
{
	h->power_budget = 0;
	h->uses_new_polling = 1;
	h->state = HC_STATE_RUNNING;
	return 0;
}

static void osu_stop(struct usb_hcd *h)
{
}

static int osu_frame(struct usb_hcd *h)
{
	return jiffies_to_msecs(jiffies) & 0x7ff;
}

static const struct hc_driver osu_driver = {
	.description = "osu-usb",
	.product_desc = "Universal OS USB",
	.flags = HCD_USB2,
	.start = osu_start,
	.stop = osu_stop,
	.urb_enqueue = osu_enqueue,
	.urb_dequeue = osu_dequeue,
	.get_frame_number = osu_frame,
	.hub_status_data = osu_hub_status,
	.hub_control = osu_hub_control,
};

static struct platform_driver osu_platform = { .driver = { .name = "osu-usb" } };

/* From the main thread, when there is a descriptor: the ports open. */
void osu_usb_start(void);
void osu_usb_start(void)
{
	struct platform_device *p;
	int fd = osu_open_usb(), err;

	if (fd < 0)
		return;
	platform_driver_register(&osu_platform);
	p = platform_device_register_simple("osu-usb", -1, NULL, 0);
	if (IS_ERR(p))
		return;
	hcd = usb_create_hcd(&osu_driver, &p->dev, "osu-usb");
	if (!hcd)
		return;
	hcd->has_tt = 1;
	err = usb_add_hcd(hcd, 0, 0);
	if (err) {
		pr_err("osu-usb: %d\n", err);
		return;
	}
	usb_fd = fd;
	err = um_request_irq(UM_IRQ_ALLOC, fd, IRQ_READ, osu_usb_irq, 0, "osu-usb", works.next);
	if (err < 0)
		pr_err("osu-usb: no interrupt: %d\n", err);
	osu_usb_write("P\0\0\0", 4);		/* ready: tell us what is plugged in */
}
