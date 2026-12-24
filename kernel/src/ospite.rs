//! Quando il sistema gira in una macchina virtuale: mouse a posizione assoluta, schermo che segue
//! la finestra, appunti e cartelle in comune con il computer ospite. Ogni programma ha il suo
//! modulo (vbox, vmware, vdagent); qui c'e' cio' che hanno in comune.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};
use spin::Mutex;

/// Posizione tra 0 e 65535 sui due assi. I tasti mancano dove arrivano dal mouse PS/2.
#[derive(Clone, Copy, Default)]
pub struct Pointer {
    pub x: u32,
    pub y: u32,
    /// Bit 0 sinistro, 1 destro, 2 centrale.
    pub buttons: Option<u8>,
    pub wheel: i32,
}

/// Cerca i dispositivi dell'ospite. Da chiamare dopo la scoperta dei dischi e della rete.
pub fn init() {
    for d in crate::pci::scan() {
        if (d.vendor, d.device) == (0x80EE, 0xCAFE) {
            crate::vbox::init(&d);
        }
    }
    crate::vmware::init();
}

/// Il nome del programma di virtualizzazione, se ci siamo dentro.
pub fn name() -> Option<&'static str> {
    if core::arch::x86_64::__cpuid(1).ecx & 1 << 31 == 0 {
        return crate::vbox::present().then_some("VirtualBox");
    }
    let r = core::arch::x86_64::__cpuid(0x4000_0000);
    let mut id = [0u8; 12];
    for (i, v) in [r.ebx, r.ecx, r.edx].into_iter().enumerate() {
        id[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    Some(match &id {
        _ if crate::vbox::present() => "VirtualBox",
        b"VBoxVBoxVBox" => "VirtualBox",
        b"VMwareVMware" => "VMware",
        b"Microsoft Hv" => "Hyper-V",
        b"KVMKVMKVM\0\0\0" => "KVM (Proxmox, QEMU)",
        b"TCGTCGTCGTCG" => "QEMU",
        b"XenVMMXenVMM" => "Xen",
        b"bhyve bhyve " => "bhyve",
        b" lrpepyh  vr" | b"prl hyperv  " => "Parallels",
        _ => "macchina virtuale",
    })
}

/// La posizione del puntatore, se l'ospite ne da' una. Lista vuota: vale il mouse PS/2.
pub fn pointer() -> Vec<Pointer> {
    let v = crate::vmware::pointer();
    if !v.is_empty() {
        return v;
    }
    crate::vbox::pointer().into_iter().collect()
}

/// Dal ciclo principale.
pub fn tick() {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let now = crate::interrupts::uptime_ms();
    if now < NEXT.load(Ordering::Relaxed) {
        return;
    }
    NEXT.store(now + 200, Ordering::Relaxed);
    let copied = changed();
    for size in [crate::vbox::tick(copied.as_deref()), crate::vmware::tick(copied.as_deref())].into_iter().flatten() {
        if crate::schermo::can_change() {
            crate::gui::resize(size.0, size.1);
        }
    }
}

// ---------------- appunti ----------------
//
// Il testo copiato sta in un file che leggono e scrivono i programmi Windows (il nostro strato),
// quelli Linux (il ponte) e il desktop.

const CLIP: &str = "/tmp/.osu-appunti";
const MAX: usize = 4 << 20;
static SEEN: Mutex<(u64, u64)> = Mutex::new((0, 0));

fn stamp() -> (u64, u64) {
    crate::fs::lookup(CLIP).map(|n| n.stamp()).unwrap_or((0, 0))
}

/// Il testo copiato, se ce n'e'.
pub fn clipboard() -> Option<String> {
    let n = crate::fs::lookup(CLIP)?;
    let size = (n.stamp().1 as usize).min(MAX);
    let mut b = alloc::vec![0u8; size];
    let got = n.read_at(0, &mut b).ok()?;
    b.truncate(got);
    Some(String::from_utf8_lossy(&b).into_owned()).filter(|s| !s.is_empty())
}

/// Testo copiato qui dentro dall'ultima volta: da raccontare all'ospite.
fn changed() -> Option<String> {
    let s = stamp();
    let mut seen = SEEN.lock();
    if s == *seen {
        return None;
    }
    *seen = s;
    drop(seen);
    clipboard()
}

/// Testo in arrivo dall'ospite.
pub fn set_clipboard(s: &str) {
    if s.len() > MAX || !crate::fs::ready() || clipboard().as_deref() == Some(s) {
        return;
    }
    crate::smp::with_bkl(|| crate::fs::put_file(CLIP, s.as_bytes(), 0o666));
    *SEEN.lock() = stamp();
}
