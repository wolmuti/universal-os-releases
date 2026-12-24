# Universal OS

*[Versione italiana](README.md)*

An experimental operating system written from scratch in Rust, not based on Linux or any other kernel. Version **0.7** opens Windows programs with a layer of our own, runs 64-bit Linux programs unmodified, and updates itself with signed files. The interface is in Italian and English.

## What is new in 0.7

- **Windows programs without Wine**: 32 and 64-bit `.exe` files open with our own Windows layer. Tested: Notepad++, 7-Zip, PuTTY and PuTTYgen. If a program needs features that are still missing, Wine opens it; you can turn that off in Settings.
- **Orbit**, the new menu: search, favourite programs around the clock, folders, all programs, shutdown.
- **Personalize**: seven wallpapers or your own picture, five colours, taskbar at the bottom, left or top. The typeface is Inter.
- **Update now**: digitally signed updates, system and apps updated separately, one-click return to the previous version.
- **Disks**: NVMe, VMware SCSI, SAS (LSI and MegaRAID) and virtio, besides SATA and IDE.
- **Italian and English**, for programs too. **Trash** and **Notepad**.

## Getting the ISO

The ISO is about 1 GB, split in three parts. Download the four files of the `iso-0.7.0` folder into one Windows folder and double-click `unisci.bat`: it creates `universal-os-0.7.0.iso` and checks it. On Linux and macOS: `cat universal-os-0.7.0.iso.parte? > universal-os-0.7.0.iso`.

## Virtual machine requirements

| Item | Recommended | Minimum |
| --- | --- | --- |
| Memory | 4 GB | 2 GB, with one or two apps open |
| Processors | 2-4 | 1 |
| Disk | 16 GB, any type | 8 GB |
| Network | Intel e1000 or e1000e | |
| Firmware | BIOS, or UEFI without Secure Boot | |

### VMware Workstation or Player

1. File > New Virtual Machine > **Custom (advanced)** and choose `universal-os-0.7.0.iso`.
2. System: **Other**, version **Other 64-bit**.
3. Memory **4 GB**, 2 or more processors, a 16 GB disk. **NVMe**, **SATA**, **IDE** and **SCSI** with a *Paravirtualized* or *LSI Logic SAS* controller all work. Do not use plain *LSI Logic* or *BusLogic*.
4. **NAT** network to browse. To see every computer at home in Files choose **Bridged**.
5. When booting from the CD choose **italiano** or **English**. Click inside the window to use mouse and keyboard (Ctrl+Alt to leave).

With the machine off, you can open the `.vmx` file in a text editor and add or change these lines:

- no sound: `sound.present = "TRUE"` and `sound.virtualDev = "hdaudio"`;
- network card not recognised: `ethernet0.virtualDev = "e1000"`.

### VirtualBox

Type **Other/Unknown (64-bit)**, 4 GB of memory, 2 or more processors (with **I/O APIC** on), pointing device **PS/2 Mouse**, disk on NVMe, SATA or IDE, audio **Intel HD Audio**, network **Intel PRO/1000 MT Desktop**.

## Installing

Settings > Disk > **Install on this disk** > confirm. **The disk is completely erased.** At the end remove the ISO and restart. There are four partitions:

| Partition | Format | Purpose |
| --- | --- | --- |
| Boot | FAT16 | bootloader and two copies of the system |
| System | UFS | settings, personal files and installed Windows programs |
| Data | exFAT | documents, also readable from Windows, macOS and Linux |
| Apps | compressed | two copies of Firefox, LibreOffice, VLC, Wine and the rest |

You can also try the system from the CD, but everything you save is lost at shutdown.

**From 0.6 or earlier**: insert the 0.7 CD and press **Aggiorna ora** in the Plancia panel. When «Versione 0.7.0 scritta nello slot» appears, restart: files and settings stay. From 0.5 it is better to reinstall, after copying your files elsewhere.

Always turn off from Orbit or Settings > **Shut down**: files changed by the apps are written to the disk every 15-60 seconds and at shutdown.

## Using the desktop

- **Orbit** opens with the Windows key or the round button on the taskbar. Type to find a program, a file or a command.
- **Alt+Tab** switches window, **Alt+F4** closes it. The dots minimise, maximise and close.
- **Files** opens PDFs, videos, music, Office documents, pictures, web pages and Windows programs with a double click. What you delete from Data goes to the **Trash**. With a picture selected, **Wallpaper** puts it on the desktop.
- **Network** (in Files): **Find computers** lists the ones that share folders, **Add computer** looks for one by name or IP address. If a user name and password are needed, Files asks for them: they are those of the computer you are opening. They stay in memory until shutdown.
- **Terminal**: `help` lists the commands, `linux <command>` runs an Ubuntu command, for example `linux ls /usr/bin`. For a full shell open **Linux shell** from Orbit.
- **Settings**: language, keyboard, mouse, disk, daily check, use of Wine, shutdown.

The first launch of each app is the slowest. Folder names on the disk stay in Italian (`/dati/Documenti`), but Files shows them in English.

## Updates

**Update now** looks at the CD, the Data, Downloads and Updates folders (also inside `.iso` files), network folders and the Internet. Once a day the Internet check runs by itself, and tells you if there is a new version or if the one you use has a known security problem. Nothing is installed without your yes.

- An update that is unsigned, wrongly signed, modified or older than one already seen is refused.
- The version in use stays on the disk: **go back** restores it at the next start, for the system or for the apps alone.
- This ISO does not contain the public key that recognises genuine updates yet. To add it: put a file `chiave-aggiornamenti.txt` with the key in Data, become administrator in Settings > Security and press **import it** in Update now.

### Publishing an update

1. Create the keys once with `firma-universal-os.exe`. The private key stays on your computer, protected by a password, plus a copy on a USB stick: never put it on GitHub, in a chat or in shared folders.
2. `python3 tools/mkaggiornamento.py out 1 --sistema 0.7.1 kernel --app 0.7.1 applicazioni.img` prepares the files. The number grows with every update. System and apps can also be published alone.
3. Sign `out/aggiornamento.txt` with the same program: it creates `aggiornamento.firma`.
4. In [universal-os-releases](https://github.com/wolmuti/universal-os-releases) create a release with the tag written in `aggiornamento.txt` and attach `kernel` and `applicazioni.img`; then upload `aggiornamento.txt` and `aggiornamento.firma` to the `main` branch.

Every day GitHub compares the components (`tools/componenti.txt` and the kernel libraries) with known vulnerabilities that already have a fix, and opens an issue in this repository. It starts once `.github/workflows/vulnerabilita.yml` is on the `main` branch.

## Known limits

- The Windows layer is young: many programs use features that are still missing and go to Wine, which does not manage all of them. `.msi` installers always use Wine.
- **Firefox runs without its internal protection (sandbox)**, because the system does not have the features it needs yet, and says so with a warning. Avoid sites you do not trust and delicate tasks such as banking.
- There is no antivirus, and no warning about unsigned programs.
- No 3D acceleration: games and 3D programs do not work.
- Linux and Windows apps are not isolated from the rest: this is an experimental system, do not keep important data in it without a copy.
- No USB or Wi-Fi drivers yet. Disks with 4096-byte sectors cannot be used to boot. Android and macOS are not supported.
- Network search uses SMB 2: devices with SMB 1 only do not open. Data travels signed but not encrypted.

## Building

You need Rust (the version in `rust-toolchain.toml`), xorriso, mtools and dosfstools. `make iso` builds the system without apps; to include them you also need mingw-w64 and `applicazioni.img`, prepared as described in [tools/linux/LEGGIMI.md](tools/linux/LEGGIMI.md) (in Italian, like the comments in the code).

## Next steps

Per-app permissions, a warning about unsigned programs, the Firefox sandbox, more Windows programs without Wine, USB drivers, NTFS and ext4.

## Licences

Universal OS: MIT or Apache 2.0, at your choice. Limine: BSD-2-Clause. Inter typeface: SIL Open Font License 1.1. The included apps keep their own licences: Firefox and LibreOffice MPL 2.0, Wine LGPL 2.1, VLC and qpdfview GPL 2, plus the Ubuntu packages (`/usr/share/doc/*/copyright`).
