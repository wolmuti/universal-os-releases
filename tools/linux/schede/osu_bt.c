// SPDX-License-Identifier: GPL-2.0
/*
 * Universal OS by wolmuti: the Bluetooth stack of Linux without user space.
 *
 * Everything that bluetoothd does (searching, pairing decisions, keys, keyboards, headphones)
 * is done by Universal OS. Here are only its two doors: the management socket and L2CAP
 * channels, carried by the same descriptor as osu_hcd.c, one message per read or write:
 *   both ways: 'M' 0 0 0 packet               management command, or event
 *              'L' channel 0 0 data           one packet of a channel
 *              'Q' channel 0 0                closed by the other side (from us only: the error, 4 bytes)
 *   to us:     'O' channel kind security address:6 psm:2
 *                                             open: kind 0 classic, 1 LE public, 2 LE random (ATT)
 *   from us:   'K' channel 0 0 mtu:2          opened
 *              'N' channel kind 0 address:6 psm:2 mtu:2   somebody called us
 *              'B' channel 0 0                a packet was lost: the radio is not keeping up
 * Channels opened by Universal OS count from 0, the incoming ones from INCOMING.
 */
#include <linux/kthread.h>
#include <linux/skbuff.h>
#include <linux/unaligned.h>
#include <net/bluetooth/bluetooth.h>
#include <net/bluetooth/hci_core.h>
#include <net/bluetooth/hci_sock.h>
#include <net/bluetooth/l2cap.h>

#define CHANNELS 32
#define INCOMING 16
#define MOST	 4096

int osu_usb_write(const void *b, int n);
int osu_bt_message(const u8 *b, int n);
void osu_bt_start(void);

static const u16 doors[] = { 1, 17, 19, 23, 25 };	/* SDP, HID, AVRCP, AVDTP */

static struct chan {
	struct socket *s;
	bool up;
} chans[CHANNELS];

static struct socket *mgmt, *door[ARRAY_SIZE(doors)];
static struct sk_buff_head inbox;
static DECLARE_WAIT_QUEUE_HEAD(wq);
static atomic_t kick;
static u8 out[4 + MOST], in[MOST];

static void wake(void)
{
	atomic_set(&kick, 1);
	wake_up(&wq);
}

/* From the interrupt of osu_hcd.c. */
int osu_bt_message(const u8 *b, int n)
{
	struct sk_buff *skb = alloc_skb(n, GFP_ATOMIC);

	if (!skb)
		return -ENOMEM;
	skb_put_data(skb, b, n);
	skb_queue_tail(&inbox, skb);
	wake();
	return 0;
}

static void changed(struct sock *sk)
{
	wake();
}

static void listen_to(struct socket *s)
{
	struct sock *sk = s->sk;

	lock_sock(sk);
	sk->sk_data_ready = changed;
	sk->sk_state_change = changed;
	sk->sk_write_space = changed;
	release_sock(sk);
}

static void tell(char kind, u8 ch, const void *d, int n)
{
	out[0] = kind;
	out[1] = ch;
	out[2] = out[3] = 0;
	memcpy(out + 4, d, n);
	osu_usb_write(out, 4 + n);
}

static int push(struct socket *s, const void *d, int n)
{
	struct kvec v = { .iov_base = (void *)d, .iov_len = n };
	struct msghdr m = { .msg_flags = MSG_DONTWAIT | MSG_NOSIGNAL };

	return kernel_sendmsg(s, &m, &v, 1, n);
}

static int pull(struct socket *s)
{
	struct kvec v = { .iov_base = in, .iov_len = sizeof(in) };
	struct msghdr m = { };

	return kernel_recvmsg(s, &m, &v, 1, sizeof(in), MSG_DONTWAIT);
}

static void drop(int i)
{
	if (chans[i].s)
		sock_release(chans[i].s);
	memset(&chans[i], 0, sizeof(chans[i]));
}

static void close_chan(int i, int why)
{
	__le32 e = cpu_to_le32(-why);

	if (!chans[i].s)
		return;
	drop(i);
	tell('Q', i, &e, 4);
}

static struct socket *l2cap(u8 security)
{
	struct bt_security sec = { .level = security };
	struct socket *s;

	if (sock_create_kern(&init_net, PF_BLUETOOTH, SOCK_SEQPACKET, BTPROTO_L2CAP, &s))
		return NULL;
	s->ops->setsockopt(s, SOL_BLUETOOTH, BT_SECURITY, KERNEL_SOCKPTR(&sec), sizeof(sec));
	return s;
}

/* A radio link that carries sound wants big packets. */
static void roomy(struct socket *s, u16 psm)
{
	struct l2cap_chan *c = l2cap_pi(s->sk)->chan;

	lock_sock(s->sk);
	c->imtu = psm == 25 ? 1024 : 672;
	if (psm == 25)
		c->flush_to = L2CAP_DEFAULT_FLUSH_TO;
	release_sock(s->sk);
}

static void open_chan(int i, u8 kind, u8 security, const u8 *addr, u16 psm)
{
	struct sockaddr_l2 a = { .l2_family = AF_BLUETOOTH };
	struct socket *s;
	int err;

	if (i >= INCOMING)
		return;
	drop(i);
	s = l2cap(security);
	if (!s)
		return;
	chans[i].s = s;
	if (kind) {
		a.l2_cid = cpu_to_le16(L2CAP_CID_ATT);
		a.l2_bdaddr_type = BDADDR_LE_PUBLIC;
		err = kernel_bind(s, (struct sockaddr *)&a, sizeof(a));
		if (err)
			goto bad;
	} else {
		roomy(s, psm);
	}
	listen_to(s);
	memcpy(&a.l2_bdaddr, addr, 6);
	a.l2_psm = kind ? 0 : cpu_to_le16(psm);
	a.l2_bdaddr_type = kind == 1 ? BDADDR_LE_PUBLIC : kind == 2 ? BDADDR_LE_RANDOM : BDADDR_BREDR;
	err = kernel_connect(s, (struct sockaddr *)&a, sizeof(a), O_NONBLOCK);
	if (!err || err == -EINPROGRESS)
		return;
bad:
	close_chan(i, err);
}

static u16 mtu(struct socket *s)
{
	return l2cap_pi(s->sk)->chan->omtu;
}

static void step(int i)
{
	struct chan *c = &chans[i];
	struct sock *sk = c->s->sk;
	__le16 m;
	int n;

	if (!c->up && sk->sk_state == BT_CONNECTED) {
		c->up = true;
		m = cpu_to_le16(mtu(c->s));
		tell('K', i, &m, 2);
	}
	while (c->up && (n = pull(c->s)) > 0)
		tell('L', i, in, n);
	if (sk->sk_state == BT_CLOSED || sk->sk_err)
		close_chan(i, sock_error(sk));
}

static void visitors(int d)
{
	struct l2cap_chan *l;
	struct socket *s;
	u8 b[10];
	int i;

	while (!kernel_accept(door[d], &s, O_NONBLOCK)) {
		for (i = INCOMING; i < CHANNELS && chans[i].s; i++)
			;
		if (i == CHANNELS) {
			sock_release(s);
			continue;
		}
		listen_to(s);
		chans[i].s = s;
		chans[i].up = true;
		l = l2cap_pi(s->sk)->chan;
		memcpy(b, &l->dst, 6);
		put_unaligned_le16(doors[d], b + 6);
		put_unaligned_le16(mtu(s), b + 8);
		tell('N', i, b, 10);
		wake();
	}
}

static void message(const u8 *b, int n)
{
	int i = b[1], r;

	switch (b[0]) {
	case 'M':
		r = push(mgmt, b + 4, n - 4);
		if (r < 0)
			pr_err("osu-bt: management: %d\n", r);
		break;
	case 'O':
		if (n >= 12)
			open_chan(i, b[2], b[3], b + 4, get_unaligned_le16(b + 10));
		break;
	case 'L':
		if (i < CHANNELS && chans[i].up) {
			r = push(chans[i].s, b + 4, n - 4);
			if (r == -EAGAIN || r == -ENOBUFS || r == -ENOMEM)
				tell('B', i, NULL, 0);
		}
		break;
	case 'Q':
		if (i < CHANNELS)
			drop(i);
		break;
	}
}

static int osu_bt(void *unused)
{
	struct sockaddr_hci h = { .hci_family = AF_BLUETOOTH, .hci_dev = HCI_DEV_NONE,
				  .hci_channel = HCI_CHANNEL_CONTROL };
	struct sk_buff *skb;
	int i, n, err;

	err = sock_create_kern(&init_net, PF_BLUETOOTH, SOCK_RAW, BTPROTO_HCI, &mgmt) ?:
	      kernel_bind(mgmt, (struct sockaddr *)&h, sizeof(h));
	if (err) {
		pr_err("osu-bt: %d\n", err);
		return 0;
	}
	listen_to(mgmt);
	for (i = 0; i < ARRAY_SIZE(doors); i++) {
		struct sockaddr_l2 a = { .l2_family = AF_BLUETOOTH, .l2_psm = cpu_to_le16(doors[i]) };

		/* anybody may ask what we are; the rest wants an encrypted link */
		door[i] = l2cap(doors[i] == 1 ? BT_SECURITY_LOW : BT_SECURITY_MEDIUM);
		if (!door[i])
			continue;
		roomy(door[i], doors[i]);
		err = kernel_bind(door[i], (struct sockaddr *)&a, sizeof(a)) ?: kernel_listen(door[i], 4);
		if (err) {
			pr_err("osu-bt: psm %d: %d\n", doors[i], err);
			sock_release(door[i]);
			door[i] = NULL;
			continue;
		}
		listen_to(door[i]);
	}
	tell('M', 1, NULL, 0);				/* ready */
	for (;;) {
		wait_event(wq, atomic_xchg(&kick, 0));
		while ((skb = skb_dequeue(&inbox))) {
			if (skb->len >= 4)
				message(skb->data, skb->len);
			kfree_skb(skb);
		}
		while ((n = pull(mgmt)) > 0)
			tell('M', 0, in, n);
		for (i = 0; i < ARRAY_SIZE(doors); i++)
			if (door[i])
				visitors(i);
		for (i = 0; i < CHANNELS; i++)
			if (chans[i].s)
				step(i);
	}
	return 0;
}

void osu_bt_start(void)
{
	skb_queue_head_init(&inbox);
	kthread_run(osu_bt, NULL, "osu-bt");
}
