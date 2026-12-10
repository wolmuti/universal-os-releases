# OS Universale - build del kernel e dell'immagine ISO avviabile (BIOS + UEFI).

LIMINE_BRANCH := v11.x-binary
ISO := os-universale.iso
KERNEL := kernel/target/x86_64-unknown-none/release/kernel

.PHONY: all user kernel iso run run-uefi clean distclean

all: iso

limine/limine:
	git clone --depth 1 -b $(LIMINE_BRANCH) https://github.com/limine-bootloader/limine.git limine
	$(MAKE) -C limine

user:
	cd user && cargo build --release

kernel: user
	cd kernel && cargo build --release

ovmf/OVMF.fd:
	mkdir -p ovmf
	cp /usr/share/ovmf/OVMF.fd ovmf/OVMF.fd

iso: limine/limine kernel
	rm -rf iso_root
	mkdir -p iso_root/boot/limine iso_root/EFI/BOOT
	cp $(KERNEL) iso_root/boot/kernel
	cp limine.conf iso_root/boot/limine/
	cp limine/limine-bios.sys limine/limine-bios-cd.bin limine/limine-uefi-cd.bin iso_root/boot/limine/
	cp limine/BOOTX64.EFI limine/BOOTIA32.EFI iso_root/EFI/BOOT/
	xorriso -as mkisofs -R -r -J -b boot/limine/limine-bios-cd.bin \
		-no-emul-boot -boot-load-size 4 -boot-info-table -hfsplus \
		-apm-block-size 2048 --efi-boot boot/limine/limine-uefi-cd.bin \
		-efi-boot-part --efi-boot-image --protective-msdos-label \
		iso_root -o $(ISO)
	./limine/limine bios-install $(ISO)
	@echo "Creata $(ISO)"

run: iso
	qemu-system-x86_64 -M q35 -m 256M -cdrom $(ISO) -serial stdio

run-uefi: iso ovmf/OVMF.fd
	qemu-system-x86_64 -M q35 -m 256M -bios ovmf/OVMF.fd -cdrom $(ISO) -serial stdio

clean:
	cd kernel && cargo clean
	cd user && cargo clean
	rm -rf iso_root $(ISO)

distclean: clean
	rm -rf limine ovmf
