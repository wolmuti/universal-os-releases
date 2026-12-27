# metti.sh <albero di linux>: mette i nostri file e le modifiche nell'albero di Linux 6.18.71
set -e
q=$(cd $(dirname $0); pwd); cd $1
cp $q/osu.h arch/um/include/shared/osu.h
cp $q/osu_pci.c $q/osu_user.c arch/um/drivers/
cp $q/osu_hcd.c drivers/usb/core/; cp $q/osu_bt.c net/bluetooth/
cp $q/osu_wifi.c $q/osu_sae.c $q/osu_sae.h net/wireless/
python3 - <<'P'
import re
def cambia(f,*c):
    s=open(f).read()
    for a,b in c:
        if b in s: continue
        assert s.count(a)==1,(f,a,s.count(a)); s=s.replace(a,b)
    open(f,'w').write(s)
cambia('arch/um/drivers/Makefile',
 ("obj-$(CONFIG_UML_PCI) += virt-pci.o\n","obj-$(CONFIG_UML_PCI) += virt-pci.o osu_pci.o osu_user.o\n"),
 ("USER_OBJS := fd.o","USER_OBJS := osu_user.o fd.o"))
cambia('net/wireless/Makefile',("obj-$(CONFIG_CFG80211) += cfg80211.o\n","obj-$(CONFIG_CFG80211) += cfg80211.o osu_wifi.o osu_sae.o\n"))
cambia('drivers/usb/core/Makefile',("obj-$(CONFIG_USB)		+= usbcore.o\n","obj-$(CONFIG_USB)		+= usbcore.o osu_hcd.o\n"))
cambia('net/bluetooth/Makefile',("obj-$(CONFIG_BT)	+= bluetooth.o\n","obj-$(CONFIG_BT)	+= bluetooth.o osu_bt.o\n"))
# le risposte dei punti di accesso, per WPA3
cambia('net/wireless/mlme.c',
 ("	if (ieee80211_is_auth(fc))\n		cfg80211_process_auth(wdev, buf, len);","	if (ieee80211_is_auth(fc)) {\n		void osu_auth(struct net_device *dev, const u8 *buf, size_t len);\n\n		osu_auth(dev, buf, len);\n		cfg80211_process_auth(wdev, buf, len);\n	}"))
cambia('arch/um/drivers/virt-pci.c',
 ("	um_pci_devices[free].dev = dev;\n\nout:","	irq_set_chip_and_handler(dev->irq, &dummy_irq_chip, handle_simple_irq);\n	um_pci_devices[free].dev = dev;\n\nout:"))
# memoria: quella delle schede, senza la parte occupata dal programma
cambia('arch/um/kernel/physmem.c',
 ("#include <os.h>\n","#include <os.h>\n#include <osu.h>\n\nunsigned long osu_skip;\n"),
 ("	physmem_fd = create_mem_file(len);\n","	if (osu_fd >= 0) {\n		osu_skip = PAGE_ALIGN(brk_start) - start;\n		physmem_fd = osu_open_memory(len - osu_skip);\n	} else\n		physmem_fd = create_mem_file(len);\n"),
 ("	err = os_map_memory((void *) reserve_end, physmem_fd, reserve,\n","	err = os_map_memory((void *) reserve_end, physmem_fd, reserve - osu_skip,\n"),
 ("	os_seek_file(physmem_fd, __pa(__syscall_stub_start));\n	os_write_file(physmem_fd, __syscall_stub_start, PAGE_SIZE);\n","	if (osu_fd < 0) {\n		os_seek_file(physmem_fd, __pa(__syscall_stub_start));\n		os_write_file(physmem_fd, __syscall_stub_start, PAGE_SIZE);\n	}\n"),
 ("		*offset_out = phys;\n","		*offset_out = phys - osu_skip;\n"))
# niente programmi dentro: le prove su ptrace e seccomp non servono
cambia('arch/um/os-Linux/start_up.c',
 ("	check_coredump_limit();\n\n	/* Need","	check_coredump_limit();\n	if (osu_fd >= 0)\n		return;		/* no user space inside */\n\n	/* Need"),
 ('#include "internal.h"\n','#include "internal.h"\n#include <osu.h>\n'))
cambia('init/main.c',
 ("	int ramdisk_command_access;\n","	extern int osu_fd;\n	int ramdisk_command_access;\n\n	if (osu_fd >= 0)\n		return;\n"),
 ("	do_sysctl_args();\n\n	if (ramdisk","	do_sysctl_args();\n\n	extern int osu_fd;\n	while (osu_fd >= 0)\n		schedule_timeout_uninterruptible(MAX_SCHEDULE_TIMEOUT);\n\n	if (ramdisk"))
# gli indirizzi di Universal OS vanno gia' bene, e personality() non dice se era gia' cambiata
cambia('arch/um/os-Linux/main.c',
 ("	ret = personality(PER_LINUX | ADDR_NO_RANDOMIZE);\n	if (ret","	ret = personality(PER_LINUX | ADDR_NO_RANDOMIZE);\n	if (access(\"/dev/osu-scheda\", F_OK) && ret"))
# avvisi dei descrittori: un filo con epoll, senza O_ASYNC (che Universal OS non ha)
cambia('arch/um/os-Linux/file.c',
 ("int os_set_fd_async(int fd)\n{\n	int err, flags;\n","int os_set_fd_async(int fd)\n{\n	int err, flags;\n\n	if (osu_on) {\n		sigio_broken();\n		err = os_set_fd_block(fd, 0) ?: add_sigio_fd(fd);\n		return err == -EEXIST ? 0 : err;\n	}\n"),
 ("#include <os.h>\n","#include <os.h>\n#include <osu.h>\n#include <sigio.h>\n"))
cambia('arch/um/os-Linux/sigio.c',
 ("void __init os_check_bugs(void)\n{\n","void __init os_check_bugs(void)\n{\n	if (osu_on)\n		return;		/* no need of terminals */\n"),
 ("#include <os.h>\n","#include <os.h>\n#include <osu.h>\n"))
cambia('arch/um/drivers/stderr_console.c',
 ("	unregister_console(&stderr_console);\n","	extern int osu_on;\n\n	if (!osu_on)			/* the log of Universal OS */\n		unregister_console(&stderr_console);\n"))
cambia('arch/um/os-Linux/process.c',
 ("	fd = create_mem_file(UM_KERN_PAGE_SIZE);\n","	if (osu_on)\n		return 0;\n	fd = create_mem_file(UM_KERN_PAGE_SIZE);\n"),
 ("#include <os.h>\n","#include <os.h>\n#include <osu.h>\n"))
# attesa: un avviso arrivato appena prima non deve restare in sospeso
cambia('arch/um/os-Linux/time.c',
 ("	/* block SIGALRM while we analyze the timer state */\n	sigemptyset(&set);\n	sigaddset(&set, SIGALRM);\n","	/* block signals while we analyze the state */\n	sigemptyset(&set);\n	sigaddset(&set, SIGALRM);\n	sigaddset(&set, SIGIO);\n"),
 ("	if (its.it_value.tv_sec || its.it_value.tv_nsec)\n","	if (!signals_waiting() && (its.it_value.tv_sec || its.it_value.tv_nsec))\n"),
 ("#include <string.h>\n","#include <string.h>\n\nint signals_waiting(void);\n"))
cambia('arch/um/os-Linux/signal.c',
 ("static unsigned int signals_pending;\n","static unsigned int signals_pending;\n\nint signals_waiting(void);\nint signals_waiting(void)\n{\n	return signals_pending;\n}\n"))
P
