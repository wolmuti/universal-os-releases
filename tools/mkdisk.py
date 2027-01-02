#!/usr/bin/env python3
"""Crea l'immagine di avvio che l'installatore copia sul disco.

Contiene la tabella MBR con la sola partizione di avvio (FAT16, 32 MiB): Limine per BIOS
e UEFI, due slot del kernel (kernel-a, kernel-b) di dimensione fissa, limine.conf e
slots.txt anch'essi di dimensione fissa, cosi' gli aggiornamenti possono riscriverli
senza modificare la struttura del file system.

I cluster sono da 4 KiB e ogni parte e' allineata a 4 KiB: cosi' l'installatore puo' adattarla
anche ai dischi con blocchi da 4096 byte cambiando solo l'intestazione.

Uso: mkdisk.py <kernel> <versione> <cartella limine> <uscita>
"""
import os, subprocess, sys, tempfile

kernel, version, limine, out = sys.argv[1:5]
# ARCH=arm64: solo avvio UEFI con BOOTAA64.EFI. La risoluzione fissa serve alle macchine virtuali il cui schermo
# predefinito (800x600) Limine rifiuta; dove non esiste, Limine sceglie da solo.
ARM = os.environ.get("ARCH") == "arm64"
RIS = "    resolution: 1024x768\n" if ARM else ""
MIB = 1024 * 1024
BOOT_SECTORS = 65536          # 32 MiB
SLOT = 8 * MIB

def pad(text, size):
    if len(text) + 2 <= size:
        text += "#" + " " * (size - len(text) - 2) + "\n"
    return text.encode()

conf = (
    "timeout: 3\ndefault_entry: 1\ninterface_branding: Wolmuti OS - beta, solo per studio e test / for study and testing only\n\n"
    f"/Wolmuti OS {version} beta (slot A)\n    protocol: limine\n    path: boot():/kernel-a\n    cmdline: slot=a\n{RIS}\n"
    f"/Wolmuti OS {version} beta (slot B, precedente)\n    protocol: limine\n    path: boot():/kernel-b\n    cmdline: slot=b\n{RIS}"
)
slots = f"attivo=a\na={version}\nb={version}\n"

with tempfile.TemporaryDirectory() as t:
    kdata = open(kernel, "rb").read()
    assert len(kdata) <= SLOT, "kernel piu' grande dello slot"
    files = {
        "kernel-a": kdata + bytes(SLOT - len(kdata)),
        "kernel-b": kdata + bytes(SLOT - len(kdata)),
        "limine.conf": pad(conf, 2048),
        "slots.txt": pad(slots, 512),
    }
    for name, data in files.items():
        open(os.path.join(t, name), "wb").write(data)
    boot = os.path.join(t, "boot.img")
    subprocess.check_call(["mkfs.fat", "-F", "16", "-s", "8", "-r", "512", "-n", "OSU-AVVIO", "-C", boot, str(BOOT_SECTORS // 2)], stdout=subprocess.DEVNULL)
    env = dict(os.environ, MTOOLS_SKIP_CHECK="1")
    m = lambda *a: subprocess.check_call(list(a), env=env)
    for name in files:
        m("mcopy", "-i", boot, os.path.join(t, name), "::/" + name)
    if not ARM:
        m("mcopy", "-i", boot, os.path.join(limine, "limine-bios.sys"), "::/limine-bios.sys")
    m("mmd", "-i", boot, "::/EFI", "::/EFI/BOOT")
    for efi in ("BOOTAA64.EFI",) if ARM else ("BOOTX64.EFI", "BOOTIA32.EFI"):   # il secondo per i Mac e i tablet con firmware a 32 bit
        m("mcopy", "-i", boot, os.path.join(limine, efi), "::/EFI/BOOT/" + efi)

    b = open(boot, "rb").read(64)
    w = lambda i: int.from_bytes(b[i:i + 2], "little")
    assert b[13] == 8 and not any(x % 8 for x in (w(14), w(17) // 16, w(22))), "avvio non allineato a 4 KiB"
    img = bytearray(MIB) + bytearray(open(boot, "rb").read())
    e = 446
    img[e] = 0x80                       # avviabile
    img[e + 1:e + 4] = b"\xfe\xff\xff"
    img[e + 4] = 0xEF                   # partizione di sistema EFI
    img[e + 5:e + 8] = b"\xfe\xff\xff"
    img[e + 8:e + 12] = (2048).to_bytes(4, "little")
    img[e + 12:e + 16] = BOOT_SECTORS.to_bytes(4, "little")
    img[510:512] = b"\x55\xaa"
    open(out, "wb").write(img)

if not ARM:
    subprocess.check_call([os.path.join(limine, "limine"), "bios-install", out], stdout=subprocess.DEVNULL)
print(f"Creata {out} ({len(img) // MIB} MiB)")
