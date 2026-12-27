/* SPDX-License-Identifier: GPL-2.0 */
/* Universal OS by wolmuti: Linux drivers in a process of their own. */
#ifndef __OSU_H
#define __OSU_H

struct osu_info {
	unsigned long long dma;		/* physical address of the memory */
	unsigned long long len;		/* its size */
	unsigned int cards;
	unsigned int pad;
	struct { unsigned int id, flags; unsigned long long bar[6]; } card[8];
};

#define OSU_CFG(card, off)	(((unsigned long long)(card) + 1) << 40 | (off))
#define OSU_BAR(card, bar)	(((unsigned long long)(card) + 1) << 40 | ((unsigned long long)(bar) + 1) << 36)

extern int osu_fd;			/* /dev/osu-scheda, or -1 */
extern int osu_on;			/* the bridge is in use */
extern struct osu_info osu_info;
extern unsigned long osu_skip;		/* memory of the program image, not in the file */
extern char osu_firmware[];

int osu_open_memory(unsigned long long len);
long long osu_cfg(int card, unsigned int off, int size, int write, unsigned int val);
void *osu_map_bar(int card, int bar, unsigned long long len);
int osu_open_net(void);
int osu_open_usb(void);
void osu_thread_name(const char *name);
#endif
