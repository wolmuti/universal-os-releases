# Wolmuti OS - build del kernel e dell'immagine ISO avviabile (BIOS + UEFI).

LIMINE_BRANCH := v11.x-binary
ISO := wolmuti-os.iso
# Immagine delle applicazioni (vedi tools/linux/LEGGIMI.md); senza, la ISO contiene solo il sistema.
APP ?= applicazioni.img
# Cartella con modello.gguf e modello.stato di Wolmuti AI (vedi ia/LEGGIMI.md); senza, la ISO non ha l'AI.
IA ?=
# ARCH=arm64: ISO per computer e macchine virtuali ARM64 (sperimentale, solo UEFI). Serve il target
# aarch64-unknown-none-softfloat di Rust e aarch64-linux-gnu-gcc.
ARCH ?= amd64
ifeq ($(ARCH),arm64)
KERNEL := kernel/target/aarch64-unknown-none-softfloat/release/kernel
ISO := wolmuti-os-arm64.iso
else
KERNEL := kernel/target/x86_64-unknown-none/release/kernel
endif

.PHONY: all user kernel iso run run-uefi clean distclean

all: iso

limine/limine:
	git clone --depth 1 -b $(LIMINE_BRANCH) https://github.com/limine-bootloader/limine.git limine
	$(MAKE) -C limine

user:
	cd user && cargo build --release

ifeq ($(ARCH),arm64)
kernel:
	python3 tools/lingue.py
	cd kernel && cargo build --release --target aarch64-unknown-none-softfloat
else
kernel: user
	python3 tools/lingue.py
	cd kernel && cargo build --release
endif

ovmf/OVMF.fd:
	mkdir -p ovmf
	cp /usr/share/ovmf/OVMF.fd ovmf/OVMF.fd

ifeq ($(ARCH),arm64)
iso: limine/limine kernel
	rm -rf iso_root
	mkdir -p iso_root/boot/limine iso_root/EFI/BOOT iso_root/pacchetti
	cp $(KERNEL) iso_root/boot/kernel
	grep -m1 '^version' kernel/Cargo.toml | cut -d'"' -f2 > iso_root/boot/versione.txt
	ARCH=arm64 python3 tools/mkdisk.py $(KERNEL) $$(cat iso_root/boot/versione.txt) limine iso_root/boot/disco.img
	sed 's/^\(    cmdline: .*\)$$/\1\n    resolution: 1024x768/' limine.conf > iso_root/boot/limine/limine.conf
	cp limine/limine-uefi-cd.bin iso_root/boot/limine/
	cp limine/BOOTAA64.EFI iso_root/EFI/BOOT/
	if [ -f $(APP) ]; then ln -f $(APP) iso_root/applicazioni.img 2>/dev/null || cp $(APP) iso_root/applicazioni.img; fi
	if [ -n "$(IA)" ]; then python3 tools/mkia.py --controlla $(IA) && mkdir -p iso_root/ia; for f in modello.gguf modello.stato LICENZA.txt; do cp -L $(IA)/$$f iso_root/ia/$$f || exit 1; done || exit 1; fi
	xorriso -as mkisofs -V WOLMUTI_OS -R -r -J -iso-level 3 --efi-boot boot/limine/limine-uefi-cd.bin \
		-efi-boot-part --efi-boot-image --protective-msdos-label \
		iso_root -o $(ISO)
	@echo "Creata $(ISO)"
else
iso: limine/limine kernel
	rm -rf iso_root
	mkdir -p iso_root/boot/limine iso_root/EFI/BOOT
	cp $(KERNEL) iso_root/boot/kernel
	grep -m1 '^version' kernel/Cargo.toml | cut -d'"' -f2 > iso_root/boot/versione.txt
	python3 tools/mkdisk.py $(KERNEL) $$(cat iso_root/boot/versione.txt) limine iso_root/boot/disco.img
	mkdir -p iso_root/pacchetti
	cp pacchetti/indice.txt iso_root/pacchetti/
	for p in tabelline dado orologio; do cp user/target/x86_64-unknown-none/release/$$p iso_root/pacchetti/$$p.elf; done
	cp limine.conf iso_root/boot/limine/
	cp limine/limine-bios.sys limine/limine-bios-cd.bin limine/limine-uefi-cd.bin iso_root/boot/limine/
	cp limine/BOOTX64.EFI limine/BOOTIA32.EFI iso_root/EFI/BOOT/
	if [ -f $(APP) ]; then ln -f $(APP) iso_root/applicazioni.img 2>/dev/null || cp $(APP) iso_root/applicazioni.img; fi
	if [ -n "$(IA)" ]; then python3 tools/mkia.py --controlla $(IA) && mkdir -p iso_root/ia; for f in modello.gguf modello.stato LICENZA.txt; do cp -L $(IA)/$$f iso_root/ia/$$f || exit 1; done || exit 1; fi
	xorriso -as mkisofs -V WOLMUTI_OS -R -r -J -iso-level 3 -b boot/limine/limine-bios-cd.bin \
		-no-emul-boot -boot-load-size 4 -boot-info-table -hfsplus \
		-apm-block-size 2048 --efi-boot boot/limine/limine-uefi-cd.bin \
		-efi-boot-part --efi-boot-image --protective-msdos-label \
		iso_root -o $(ISO)
	./limine/limine bios-install $(ISO)
	@echo "Creata $(ISO)"
endif

disk.qcow2:
	qemu-img create -f qcow2 disk.qcow2 16G

# QEMU con chipset "pc": controller IDE come VirtualBox. Avvia dal CD se il disco e' vuoto.
run: iso disk.qcow2
	qemu-system-x86_64 -M pc -smp 4 -m 4G -hda disk.qcow2 -cdrom $(ISO) -boot order=dc -serial stdio

run-uefi: iso disk.qcow2 ovmf/OVMF.fd
	qemu-system-x86_64 -M pc -smp 4 -m 4G -bios ovmf/OVMF.fd -hda disk.qcow2 -cdrom $(ISO) -serial stdio

clean:
	cd kernel && cargo clean
	cd user && cargo clean
	rm -rf iso_root $(ISO)

distclean: clean
	rm -rf limine ovmf
