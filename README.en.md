# Wolmuti OS

*[Versione italiana](README.md)*

**Version 2.0.0 beta, for study and testing only.** An experimental operating system with a kernel written from scratch in Rust. It opens Linux, Windows and Intel Mac programs, and Android apps. It is free, in five languages, and comes without warranty: do not use it for banking, work or important data.

## What is new in 2.0.0

- Installation also on ARM64 computers and virtual machines, as an experiment: UEFI boot only, Linux programs from the Store, tested only in emulation.
- Full-disk encryption, optional during installation: password at startup, recovery code, password change from the Control Panel.
- WireGuard VPN and a firewall, on by default, in Control Panel, Network.
- Remote desktop on the home network, off by default, with a password.
- Keychain for passwords, encrypted with a main password.
- Guest user, which leaves no traces, and parental controls: hours, minutes per day, Internet on or off.
- On-demand antivirus with ClamAV, from the Store: checks a folder or the documents and moves files to quarantine.
- Screen reader, first version: reads aloud the system's windows, buttons and notices.
- Accessibility: high contrast, magnifier, screen scaling at 125, 150 and 200%, buttons reachable with the Tab key.
- Four desktops and windows placed side by side with the keyboard.
- Notification centre in the bell, with “Do not disturb”.
- Screen recording and capture of an area.
- Emoji panel and keyboard shortcuts of your choice for programs.
- New programs: Clock and alarms, Quick notes, Weather, Voice recorder, Phone to exchange files with a QR code.
- Wolmuti AI: optional more capable model, search of documents by content, guidance to the right setting, translation into the five languages as a draft to reread.
- Store: Compatibility page with the tested programs, automatic update every week, uninstall that also removes settings if you ask.
- USB speakers and headphones.
- Installation stick created from Disk Utility.
- “Reset as new”, which keeps the documents, and “Bring the files from the old computer”.
- Cards on the desktop (Today, Computer, Notes, Weather), five ready-made styles and windows that fade in.
- Faster startup of the installed system: in our emulation tests about a third of the previous time.
- More programs work: in our tests 29 of 29 for Linux, 22 of 26 for Windows, 11 of 22 for Mac, 27 of 30 for Android.
- Manual with a chapter on the new features, in the five languages.

What was new in earlier versions is in the [releases](https://github.com/wolmuti/wolmuti-os-releases/releases).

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

- It works on 64-bit Intel and AMD processors. The ARM64 version is experimental, tested only in emulation, without Wolmuti AI and without Windows, Mac and Android programs.
- The system was tested in QEMU only, with simulated devices: never with real printers, webcams, Bluetooth radios, Wi-Fi cards or laptops.
- Wi-Fi: no company networks or USB sticks.
- Bluetooth: no headset microphone, calls, LE Audio or file transfer.
- The webcam works only in Camera, not in other programs.
- Suspend turns off the screen and stops the processors, but uses more power than in other systems.
- Wolmuti AI is a small model and can be wrong: read the command before you press Run.
- Encrypted folder: without the password and the recovery code the documents are lost, and 1.1 cannot open it.
- Android: the first start takes a few minutes; apps tied to Google are missing; every app can read Android's shared storage.
- Mac programs: the few we tried are Skim, Seashore, Sequel Pro, Transmission and TigerVNC. Swift, Electron and Apple-processor-only programs do not work.
- Many Windows programs use functions that are still missing. Microsoft Office does not install. No 3D games.
- Acrobat Reader runs with its protected mode off: only PDFs you trust. Sign-in, cloud, paid trials and signing are off: its internal browser does not start here.
- The slowness on VMware ESXi was fixed and measured with simulated devices, never on a real ESXi.
- No USB audio, 3D graphics or Secure Boot.
- There is no antivirus.

## Building

You need Rust (the version in `rust-toolchain.toml`), xorriso, mtools, dosfstools, gcc, mingw-w64 and the X11 development libraries. The steps are in [tools/linux/LEGGIMI.md](tools/linux/LEGGIMI.md) (in Italian, like the comments in the code).

## Licences

The code of Wolmuti OS is free software under the GNU GPL version 2 ([text](kernel/testi/gpl-2.txt), [notice](LICENZA.txt)), without warranty. Limine, the Inter, Montserrat, JetBrains Mono, Liberation and DejaVu typefaces and the libraries keep their own licences, with the full texts in About > Open source licences. You choose the programs you install, and they stay under their makers' licence. Wolmuti OS contains no Microsoft or Apple files.

The names of other products are mentioned only to indicate compatibility and belong to their respective owners. Wolmuti is not connected to them or approved by them.

© 2026 Fly System di Toto Alex – wolmuti
