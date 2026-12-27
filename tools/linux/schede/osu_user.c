// SPDX-License-Identifier: GPL-2.0
/* Universal OS by wolmuti: host side of the driver process. */
#include <errno.h>
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <init.h>
#include <os.h>
#include <as-layout.h>
#include <osu.h>

#define OSU_IOC_INFO 0x4f530001

int osu_fd = -1;
int osu_on;
struct osu_info osu_info;
char osu_firmware[128] = "/usr/share/osu/firmware";
static char osu_net[64], osu_usb[64];

/* The memory the cards can reach: contiguous and below 4 GB. */
int osu_open_memory(unsigned long long len)
{
	if (osu_fd < 0)
		return -1;
	if (len > osu_info.len) {
		os_warn("osu: %llu bytes of memory asked, %llu available\n", len, osu_info.len);
		exit(1);
	}
	return osu_fd;
}

long long osu_cfg(int card, unsigned int off, int size, int write, unsigned int val)
{
	unsigned int v = val;
	int n;

	if (write)
		n = pwrite(osu_fd, &v, size, OSU_CFG(card, off));
	else {
		v = 0;
		n = pread(osu_fd, &v, size, OSU_CFG(card, off));
	}
	return n == size ? v : -1;
}

void *osu_map_bar(int card, int bar, unsigned long long len)
{
	void *p = mmap(NULL, len, PROT_READ | PROT_WRITE, MAP_SHARED, osu_fd, OSU_BAR(card, bar));

	return p == MAP_FAILED ? NULL : p;
}

static int door(const char *name)
{
	int fd;

	if (!strncmp(name, "fd:", 3))
		return atoi(name + 3);
	if (!name[0])
		return -ENODEV;
	fd = open(name, O_RDWR | O_CLOEXEC | O_NONBLOCK);
	return fd < 0 ? -errno : fd;
}

int osu_open_net(void)
{
	return door(osu_net);
}

int osu_open_usb(void)
{
	return door(osu_usb);
}

static int __init osu_card_setup(char *line, int *add)
{
	*add = 0;
	osu_fd = open(line, O_RDWR | O_CLOEXEC);
	if (osu_fd < 0 || ioctl(osu_fd, OSU_IOC_INFO, &osu_info)) {
		os_warn("osu: cannot use %s: %s\n", line, strerror(errno));
		exit(1);
	}
	physmem_size = osu_info.len;
	return 0;
}
__uml_setup("osu_scheda=", osu_card_setup,
"osu_scheda=<device>\n"
"    Drive the PCI cards that this device hands over.\n\n"
);

static int __init osu_net_setup(char *line, int *add)
{
	*add = 0;
	strncpy(osu_net, line, sizeof(osu_net) - 1);
	osu_on = 1;
	return 0;
}
__uml_setup("osu_rete=", osu_net_setup,
"osu_rete=<device or fd:number>\n"
"    Where packets and commands are exchanged.\n\n"
);

static int __init osu_usb_setup(char *line, int *add)
{
	*add = 0;
	strncpy(osu_usb, line, sizeof(osu_usb) - 1);
	return 0;
}
__uml_setup("osu_usb=", osu_usb_setup,
"osu_usb=<device or fd:number>\n"
"    Where USB devices and Bluetooth channels are handed over.\n\n"
);

static int __init osu_fw_setup(char *line, int *add)
{
	*add = 0;
	strncpy(osu_firmware, line, sizeof(osu_firmware) - 1);
	return 0;
}
__uml_setup("osu_firmware=", osu_fw_setup,
"osu_firmware=<directory>\n"
"    Firmware files.\n\n"
);
