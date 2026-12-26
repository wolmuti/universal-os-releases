# Universal OS by wolmuti

*[Versione italiana](README.md)*

**Version 1.1.0 beta, for study and testing only.** An experimental operating system with a kernel written from scratch in Rust. It opens Linux, Windows and Intel Mac programs, and Android apps. It is free, in Italian and English, and comes without warranty: do not use it for banking, work or important data.

## What is new in 1.1

- **Backup of the whole computer**: scheduled, with a password, to another disk or a network folder. You can also restore it by starting from the ISO.
- **Windows programs**: LibreOffice opens without Wine and writes, saves and reopens documents.
- **Mac programs**: Skim opens PDF files, searches the text and saves notes. Intel processors only.
- **Android**: video and music, a folder shared with Universal OS, faster start. Apps no longer see your personal folders in the system.
- **32-bit Linux programs.**

## What was in 1.0

- **Look**: a single button at the bottom left, nine wallpapers with embossed lettering, light and dark theme, network menu at the top.
- **Start and installation**: a single window; disk choice, software RAID 0, 1 and 10, partition choice, user creation.
- **Full Android**, with nothing from Google, from the Store. Double-click an .apk file to open it.
- **Windows programs**: many open with our own layer, without Wine, which stays as a fallback.
- **Mac programs with windows**: the first ones, from .dmg, .pkg and .zip files. Intel processors only.
- **Network**: Linux drivers for the most common wired and Wi-Fi cards.
- **Folder sharing** with permissions, and network browsing.
- **Disk utility, device manager, writing to NTFS.**
- **Free software**, GNU GPL version 2.

## Virtual machine

| Item | Recommended | Minimum |
| --- | --- | --- |
| Memory | 4 GB, 6 GB for full Android | 2 GB |
| Processors | 2-4 | 1 |
| Disk | 32 GB | 8 GB, without large programs |
| Firmware | BIOS, or UEFI without Secure Boot | |

In VirtualBox choose **Other/Unknown (64-bit)**, in VMware **Other 64-bit**. The first chapter of the manual has advice for each program.

## Installing or updating

Start from the ISO and press **Install on this computer**. If you use the whole disk its content is erased; you see a summary before anything is written. If you already have an earlier version press **Update an installation**: documents, settings and users stay. Make a copy of what matters first anyway.

## Limits to know

- 1.1 was tested in QEMU only. Never on real computers, Macs, real Wi-Fi cards or a real Windows.
- Wi-Fi: no WPA3-only networks, company networks or USB sticks.
- Android: the first start takes a few minutes; apps tied to Google are missing; every app can read Android's shared storage.
- Mac programs: the few we tried are Seashore and TigerVNC. Swift, Electron and Apple-processor-only programs do not work.
- Many Windows programs use functions that are still missing. No 3D games.
- No Bluetooth, USB printers or audio, 3D graphics, webcam or Secure Boot.
- There is no antivirus.

## Building

You need Rust (the version in `rust-toolchain.toml`), xorriso, mtools, dosfstools, gcc, mingw-w64 and the X11 development libraries. The steps are in [tools/linux/LEGGIMI.md](tools/linux/LEGGIMI.md) (in Italian, like the comments in the code).

## Licences

The code of Universal OS is free software under the GNU GPL version 2 ([text](kernel/testi/gpl-2.txt), [notice](LICENZA.txt)), without warranty. Limine, the Inter, JetBrains Mono, Liberation and DejaVu typefaces and the libraries keep their own licences, with the full texts in About > Open source licences. You choose the programs you install, and they stay under their makers' licence. Universal OS contains no Microsoft or Apple files and is not connected to them.
