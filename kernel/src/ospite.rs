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
    /// Mouse normale: di quanto si e' mosso, al posto della posizione.
    pub step: Option<(i32, i32)>,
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
        _ => crate::lingua::t("di altro tipo", "another kind"),
    })
}

/// I movimenti arrivati dall'ospite e dai mouse USB; quelli del mouse PS/2 hanno la loro coda.
pub fn pointer() -> Vec<Pointer> {
    let mut v = crate::vmware::pointer();
    v.extend(crate::vbox::pointer());
    v.extend(crate::usb::pointer());
    v.extend(crate::hyperv::pointer());
    v.extend(crate::energia::pointer());
    v
}

/// Dal ciclo principale.
pub fn tick() {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let now = crate::interrupts::uptime_ms();
    if now < NEXT.load(Ordering::Relaxed) {
        return;
    }
    NEXT.store(now + 200, Ordering::Relaxed);
    if let Some(fresh) = crate::esterni::tick() {
        crate::gui::outsiders_changed(&fresh);
    }
    let copied = changed();
    for size in [crate::vbox::tick(copied.as_deref()), crate::vmware::tick(copied.as_deref())].into_iter().flatten() {
        if crate::schermo::can_change() {
            crate::gui::resize(size.0, size.1);
        }
    }
}

// ---------------- appunti ----------------
//
// Il testo copiato sta in memoria e, quando il sistema e' installato, anche in un file che leggono e
// scrivono i programmi Windows (il nostro strato) e quelli Linux (il ponte).

const CLIP: &str = "/tmp/.osu-appunti";
const MAX: usize = 4 << 20;
/// Gli ultimi testi copiati, il piu' recente per primo. Stanno solo in memoria.
static HISTORY: Mutex<Vec<String>> = Mutex::new(Vec::new());
const KEPT: usize = 12;

fn remember(s: &str) {
    // I testi enormi restano solo negli appunti.
    if s.trim().is_empty() || s.len() > 100_000 {
        return;
    }
    let mut h = HISTORY.lock();
    h.retain(|x| x != s);
    h.insert(0, String::from(s));
    h.truncate(KEPT);
}
pub fn history() -> Vec<String> {
    HISTORY.lock().clone()
}
/// Svuota la cronologia: lo chiede l'utente, o e' uscito.
pub fn forget() {
    HISTORY.lock().clear();
}

struct Hub {
    text: String,
    /// Il file com'era l'ultima volta che l'abbiamo letto o scritto.
    seen: (u64, u64),
    /// Copiato qui dentro e non ancora raccontato all'ospite.
    fresh: bool,
}
static HUB: Mutex<Hub> = Mutex::new(Hub { text: String::new(), seen: (0, 0), fresh: false });

fn stamp() -> (u64, u64) {
    crate::fs::lookup(CLIP).map(|n| n.stamp()).unwrap_or((0, 0))
}

fn read_file() -> Option<String> {
    let n = crate::fs::lookup(CLIP)?;
    let size = (n.stamp().1 as usize).min(MAX);
    let mut b = alloc::vec![0u8; size];
    let got = n.read_at(0, &mut b).ok()?;
    b.truncate(got);
    Some(String::from_utf8_lossy(&b).into_owned()).filter(|s| !s.is_empty())
}

/// Il file degli appunti; chi scrive lo trova vuoto.
pub fn clip_file(write: bool) -> Result<alloc::sync::Arc<crate::fs::Node>, i32> {
    if write || crate::fs::lookup(CLIP).is_none() {
        crate::fs::put_file(CLIP, b"", 0o666);
    }
    crate::fs::lookup(CLIP).ok_or(crate::errno::ENOENT)
}

/// Il testo copiato, vuoto se non ce n'e'.
pub fn clipboard() -> String {
    HUB.lock().text.clone()
}

/// Testo copiato qui dentro dall'ultima volta: da raccontare all'ospite.
fn changed() -> Option<String> {
    let s = if crate::fs::ready() { stamp() } else { (0, 0) };
    if s != (0, 0) && s != HUB.lock().seen {
        let new = read_file();
        let mut h = HUB.lock();
        h.seen = s;
        if let Some(t) = new.filter(|t| *t != h.text) {
            remember(&t);
            h.text = t;
            h.fresh = true;
        }
    }
    let mut h = HUB.lock();
    core::mem::take(&mut h.fresh).then(|| h.text.clone())
}

/// Testo in arrivo dall'ospite.
pub fn set_clipboard(s: &str) {
    store(s, false);
}

/// Testo copiato nel desktop o nel Terminale.
pub fn copy(s: &str) {
    store(s, true);
}

fn store(s: &str, fresh: bool) {
    if s.len() > MAX || HUB.lock().text == s {
        return;
    }
    {
        let mut h = HUB.lock();
        remember(s);
        h.text = String::from(s);
        h.fresh = fresh;
    }
    if crate::fs::ready() {
        crate::smp::with_bkl(|| crate::fs::put_file(CLIP, s.as_bytes(), 0o666));
        let now = stamp();
        HUB.lock().seen = now;
    }
}
