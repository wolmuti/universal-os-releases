# Universal OS by wolmuti

*[Versione italiana](README.md)*

**Version 0.8 beta, for study and testing only.** An experimental operating system written from scratch in Rust, not based on Linux or any other kernel. It opens Windows programs with a layer of our own, 64-bit Linux programs unmodified, and command-line Mac programs. The interface is in Italian and English. It is free, not for sale and comes without warranty: do not use it for banking, work or important data.

## What is new in 0.8

**Fix in 0.8.1**: what you type in the Navigator address bar and in the Explorer boxes (new name, network computers) goes to the right window and not to the Terminal.

- **A single, light ISO with no programs by others.** The ISO holds only our system, with the programming libraries listed in About > Open source licences.
- **Store**: downloads Firefox, LibreOffice, GIMP, VLC, Wine and more from their publishers' official sites, when you decide to, and checks their signature.
- **Virtual machines**: precise mouse in VirtualBox, VMware, Proxmox and KVM; in VirtualBox also clipboard, shared folders and a screen that follows the window; virtio, vmxnet3, PCnet, Realtek 8139 and Hyper-V legacy network cards.
- **Control panel**: users and passwords, programs grouped by the system they come from, permissions, protection, network, screen, sound, disks, date and time, updates.
- **Security**: permissions for each program, a warning about unsigned programs, Firefox in its sandbox, and a stop to the mass changes typical of ransomware.
- **File recovery**: a Trash that restores, and automatic copies of documents before a program changes them.
- **Network**: automatic or fixed address. The Wi-Fi and Bluetooth pages are there, the radio drivers are not.
- **Command-line Mac programs**, and more Windows programs in our own layer.
- **Help in the Terminal**, a **full manual** on the desktop in Italian and English, and **feedback** from the Orbit menu.

## Virtual machine

| Item | Recommended | Minimum |
| --- | --- | --- |
| Memory | 4 GB | 2 GB |
| Processors | 2-4 | 1 |
| Disk | 32 GB, any type | 8 GB, without large programs |
| Firmware | BIOS, or UEFI without Secure Boot | |

- **VirtualBox** (6.1 or later): type **Other/Unknown (64-bit)**, with **I/O APIC** on. The proposed network, disk and pointing device are fine; audio **Intel HD Audio**. To copy and paste with your computer: Devices > Shared Clipboard > Bidirectional. Shared folders appear in `/condivise`. Guest Additions are not needed.
- **VMware**: **Other 64-bit**; NVMe, SATA, IDE or *Paravirtualized* / *LSI Logic SAS* SCSI disk (not plain *LSI Logic* or *BusLogic*). If there is no sound, with the machine off add the line `sound.virtualDev = "hdaudio"` to the `.vmx` file.
- **Proxmox and KVM**: the proposed settings are fine; virtio disk and network work too.
- **Hyper-V**: a **generation 1** machine with the **legacy network adapter**. Generation 2 does not work yet.

## Installing

Start from the ISO, choose the language, open **Control panel > Disks** and press **Install Universal OS**. **The disk is completely erased.** At the end remove the ISO and restart. You can also just try it from the ISO: what you save is lost at shutdown.

**You already have 0.7 or 0.8.0**: start from the 0.8.1 ISO (not from the disk), open **Control panel > Disks** and press **Update the system on the disk**. Documents, settings and user files stay; Firefox, LibreOffice and the other Linux programs come back from the Store. The old version stays in the boot menu. Make a copy of what matters first anyway. **Update now** in 0.7 does not see 0.8 on the CD, because it accepts signed updates only.

| Partition | Format | Purpose |
| --- | --- | --- |
| Boot | FAT16 | bootloader and two copies of the system |
| System | UFS | settings, personal files, installed programs |
| Data | exFAT | documents, also readable from Windows, macOS and Linux |
| Layer | compressed | two copies of the program layer |

Everyday use is explained in the **manual** on the desktop, which also opens from the Terminal with `manual`.

## Signed updates

**Update now** looks on the CD, in Data, in Downloads, in network folders and on the Internet, and accepts only signed and newer files. The public key that recognises them is in the ISO. To publish one:

1. `python3 tools/mkaggiornamento.py out 1 --sistema 0.8.1 kernel --app 0.8.1 applicazioni.img` prepares the files. The number grows with every update.
2. With `firma-universal-os.exe` and your private key sign `out/aggiornamento.txt`: it creates `aggiornamento.firma`. The private key stays on your computer only, with a copy on a USB stick: never on GitHub, in a chat or in shared folders.
3. In [universal-os-releases](https://github.com/wolmuti/universal-os-releases) create a release with the tag written in `aggiornamento.txt`, attach `kernel` and `applicazioni.img`, then upload `aggiornamento.txt` and `aggiornamento.firma` to the `main` branch.

Every day GitHub compares the components with known vulnerabilities and opens an issue in this repository. It starts once `.github/workflows/vulnerabilita.yml` is on the `main` branch.

## Known limits

- Tested in VirtualBox 7.0 and QEMU. The devices of VMware, Proxmox and Hyper-V were tested in simulation, not in the real program. Never tested on real computers.
- Many Windows programs use features that are still missing; for those there is Wine in the Store, which does not manage all of them.
- Mac apps with windows, those for Apple processors only, and Android apps do not work.
- Missing: Wi-Fi, Bluetooth, USB sticks and printers, 3D graphics, printing, webcam, Secure Boot.
- There is no antivirus. The defences reduce the risk, they do not remove it.
- Disks with 4096-byte sectors cannot be used to boot.

## Building

You need Rust (the version in `rust-toolchain.toml`), xorriso, mtools, dosfstools, gcc, mingw-w64 and the X11 development libraries. The steps are in [tools/linux/LEGGIMI.md](tools/linux/LEGGIMI.md) (in Italian, like the comments in the code).

## Next steps

Version 0.9: Android apps with F-Droid, drivers for real computers, installation on Intel Macs.

## Licences

The code of Universal OS is under the study and testing licence in [LICENZA.txt](LICENZA.txt): free, not for sale, without warranty. Limine, the Inter typeface and the libraries keep their own licences, with the full texts in About > Open source licences. You choose the programs you install, and they stay under their makers' licence. Universal OS contains no Microsoft or Apple files and is not connected to them.
