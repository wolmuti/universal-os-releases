// SPDX-License-Identifier: GPL-2.0
/*
 * Universal OS by wolmuti: real PCI cards for User-Mode Linux.
 *
 * The host kernel already filters the configuration space: BARs keep the addresses that
 * we assign here (it knows the real ones) and the message written for MSI is not sent to
 * the card but given back to us when the interrupt arrives.
 */
#include <linux/interrupt.h>
#include <linux/unaligned.h>
#include <linux/irq.h>
#include <linux/dma-direct.h>
#include <linux/pci.h>
#include <linux/slab.h>
#include <as-layout.h>
#include <irq_kern.h>
#include <irq_user.h>
#include <init.h>
#include <os.h>
#include "virt-pci.h"
#include <osu.h>

struct osu_card {
	struct um_pci_device pdev;
	int n;
	void *bar[PCI_STD_NUM_BARS];
};
#define to_card(p) container_of(p, struct osu_card, pdev)

static struct osu_card *cards[8];
void osu_pci_start(void);

static unsigned long osu_cfg_read(struct um_pci_device *p, unsigned int off, int size)
{
	long long v = osu_cfg(to_card(p)->n, off, size, 0, 0);

	return v < 0 ? ~0UL : v;
}

static void osu_cfg_write(struct um_pci_device *p, unsigned int off, int size, unsigned long val)
{
	osu_cfg(to_card(p)->n, off, size, 1, val);
}

static void *osu_bar(struct um_pci_device *p, int bar, unsigned int off)
{
	struct osu_card *c = to_card(p);
	unsigned long flags;

	if (unlikely(!c->bar[bar])) {
		local_irq_save(flags);
		c->bar[bar] = osu_map_bar(c->n, bar, osu_info.card[c->n].bar[bar]);
		local_irq_restore(flags);
		if (!c->bar[bar])
			panic("osu: BAR %d of card %d not mapped", bar, c->n);
	}
	return c->bar[bar] + off;
}

static unsigned long osu_bar_read(struct um_pci_device *p, int bar, unsigned int off, int size)
{
	void *a = osu_bar(p, bar, off);

	switch (size) {
	case 1: return *(volatile u8 *)a;
	case 2: return *(volatile u16 *)a;
	case 4: return *(volatile u32 *)a;
	default: return *(volatile u64 *)a;
	}
}

static void osu_bar_write(struct um_pci_device *p, int bar, unsigned int off, int size,
			  unsigned long val)
{
	void *a = osu_bar(p, bar, off);

	switch (size) {
	case 1: *(volatile u8 *)a = val; break;
	case 2: *(volatile u16 *)a = val; break;
	case 4: *(volatile u32 *)a = val; break;
	default: *(volatile u64 *)a = val; break;
	}
}

/* Cards want whole, aligned accesses: no memcpy that chooses by itself. */
static void osu_bar_copy_from(struct um_pci_device *p, int bar, void *buf, unsigned int off, int n)
{
	volatile u8 *a = osu_bar(p, bar, off);
	u8 *d = buf;

	for (; n && ((unsigned long)a & 3); n--)
		*d++ = *a++;
	for (; n >= 4; n -= 4, a += 4, d += 4)
		put_unaligned(*(volatile u32 *)a, (u32 *)d);
	for (; n; n--)
		*d++ = *a++;
}

static void osu_bar_copy_to(struct um_pci_device *p, int bar, unsigned int off, const void *buf, int n)
{
	volatile u8 *a = osu_bar(p, bar, off);
	const u8 *s = buf;

	for (; n && ((unsigned long)a & 3); n--)
		*a++ = *s++;
	for (; n >= 4; n -= 4, a += 4, s += 4)
		*(volatile u32 *)a = get_unaligned((const u32 *)s);
	for (; n; n--)
		*a++ = *s++;
}

static void osu_bar_set(struct um_pci_device *p, int bar, unsigned int off, u8 v, int n)
{
	volatile u8 *a = osu_bar(p, bar, off);

	for (; n && ((unsigned long)a & 3); n--)
		*a++ = v;
	for (; n >= 4; n -= 4, a += 4)
		*(volatile u32 *)a = v * 0x01010101u;
	for (; n; n--)
		*a++ = v;
}

static const struct um_pci_ops osu_ops = {
	.cfgspace_read = osu_cfg_read,
	.cfgspace_write = osu_cfg_write,
	.bar_read = osu_bar_read,
	.bar_write = osu_bar_write,
	.bar_copy_from = osu_bar_copy_from,
	.bar_copy_to = osu_bar_copy_to,
	.bar_set = osu_bar_set,
};

/* Each event is two words: the card, then the MSI message or 0 for the old interrupt line. */
static irqreturn_t osu_interrupt(int irq, void *data)
{
	u32 ev[32];
	int n, i;

	while ((n = os_read_file(osu_fd, ev, sizeof(ev))) > 0)
		for (i = 0; i + 1 < n / 4; i += 2) {
			struct osu_card *c = ev[i] < ARRAY_SIZE(cards) ? cards[ev[i]] : NULL;

			if (c)
				generic_handle_irq(ev[i + 1] ?: c->pdev.irq);
		}
	return IRQ_HANDLED;
}

/* The cards see our memory at another address. */
static int osu_pci_added(struct notifier_block *nb, unsigned long what, void *data)
{
	struct device *dev = data;

	if (what == BUS_NOTIFY_ADD_DEVICE)
		dma_direct_set_offset(dev, osu_skip, osu_info.dma, physmem_size - osu_skip);
	return NOTIFY_OK;
}
static struct notifier_block osu_nb = { .notifier_call = osu_pci_added };

void osu_pci_start(void)
{
	int i, err;

	if (osu_fd < 0)
		return;
	bus_register_notifier(&pci_bus_type, &osu_nb);
	err = um_request_irq(UM_IRQ_ALLOC, osu_fd, IRQ_READ, osu_interrupt, 0, "osu", cards);
	if (err < 0) {
		pr_err("osu: no interrupts: %d\n", err);
		return;
	}
	for (i = 0; i < min_t(int, osu_info.cards, ARRAY_SIZE(cards)); i++) {
		struct osu_card *c = kzalloc(sizeof(*c), GFP_KERNEL);

		if (!c)
			return;
		c->n = i;
		c->pdev.ops = &osu_ops;
		cards[i] = c;
		err = um_pci_device_register(&c->pdev);
		if (err)
			pr_err("osu: card %d: %d\n", i, err);
	}
}
