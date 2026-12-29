//! I conti del traffico di rete: in tutto, per utente (le app Android) e per programma.
//!
//! I totali della scheda si contano dove passano i pacchetti (nic.rs); quelli dei programmi dove
//! leggono e scrivono le loro socket (inet.rs). Li leggono /proc/net/dev, i servizi di Android
//! (bpf.rs) e il menu della rete.

use crate::process::proc;
use crate::smp::Bkl;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};
use spin::Mutex;
use x86_64::instructions::interrupts::without_interrupts;

/// Pacchetti e byte ricevuti, pacchetti e byte inviati: l'ordine e' quello di StatsValue in Android.
pub type Count = [u64; 4];
static CARD: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
/// Per utente di Android: il totale e quello non ancora passato alle tabelle dei suoi servizi.
static USERS: Bkl<BTreeMap<u32, (Count, Count)>> = Bkl::new(BTreeMap::new());
/// Per programma: byte ricevuti e inviati dall'ultimo secondo contato.
static APPS: Mutex<BTreeMap<String, (u64, u64)>> = Mutex::new(BTreeMap::new());

const MSS: u64 = 1448;
pub const MINUTE: usize = 60;

/// Un pacchetto passato dalla scheda.
pub fn card(sent: bool, len: usize) {
    let k = sent as usize * 2;
    CARD[k].fetch_add(1, Relaxed);
    CARD[k + 1].fetch_add(len as u64, Relaxed);
}

pub fn totals() -> Count {
    core::array::from_fn(|i| CARD[i].load(Relaxed))
}

/// Il processo corrente ha ricevuto o inviato `len` byte su Internet.
pub fn program(sent: bool, len: usize) {
    if len == 0 {
        return;
    }
    let p = proc();
    p.net += len as u64;
    let (k, n) = (sent as usize * 2, len as u64);
    if p.droid {
        let u = USERS.g().entry(p.uid).or_default();
        for c in [&mut u.0, &mut u.1] {
            c[k] += n.div_ceil(MSS);
            c[k + 1] += n;
        }
    }
    let known = p.app.as_ref().map(|a| a.name.as_str()).filter(|n| !n.is_empty());
    let name = if p.droid { "Android" } else { known.unwrap_or(&p.name) };
    without_interrupts(|| {
        let mut l = APPS.lock();
        if !l.contains_key(name) {
            l.insert(name.into(), (0, 0));
        }
        let c = l.get_mut(name).unwrap();
        *if sent { &mut c.1 } else { &mut c.0 } += n;
    });
}

/// I totali degli utenti di Android.
pub fn users() -> impl Iterator<Item = (u32, Count)> {
    USERS.g().iter().map(|(u, c)| (*u, c.0))
}

/// Quello che gli utenti di Android hanno usato dall'ultima chiamata.
pub fn fresh() -> Vec<(u32, Count)> {
    USERS.g().iter_mut().filter(|(_, c)| c.1 != [0; 4]).map(|(u, c)| (*u, core::mem::take(&mut c.1))).collect()
}

// ---------------- velocita' ----------------

#[derive(Clone, Default)]
pub struct Speed {
    /// Byte al secondo, ricevuti e inviati.
    pub now: (u64, u64),
    /// L'ultimo minuto, dal piu' vecchio.
    pub past: VecDeque<(u64, u64)>,
    /// Chi usa la rete adesso, dal piu' ingordo.
    pub who: Vec<(String, u64)>,
    last: Count,
    at: u64,
}
static SPEED: Mutex<Speed> = Mutex::new(Speed { now: (0, 0), past: VecDeque::new(), who: Vec::new(), last: [0; 4], at: 0 });

/// Una volta al secondo.
pub fn tick(ms: u64) {
    let t = totals();
    let apps = without_interrupts(|| core::mem::take(&mut *APPS.lock()));
    // Lo Store e gli aggiornamenti scaricano dal nucleo, senza un processo a cui dare il conto.
    let ours = if crate::negozio::doing().is_some() { "Store" } else { "Universal OS" };
    without_interrupts(|| {
        let mut s = SPEED.lock();
        let span = ms.saturating_sub(s.at).max(1);
        let rate = |n: u64| n * 1000 / span;
        if s.at != 0 {
            let (rx, tx) = (t[1] - s.last[1], t[3] - s.last[3]);
            s.now = (rate(rx), rate(tx));
            s.who = apps.into_iter().map(|(n, c)| (n, rate(c.0 + c.1))).filter(|x| x.1 > 0).collect();
            let known: u64 = s.who.iter().map(|x| x.1).sum();
            // Le intestazioni dei pacchetti non sono un programma: si conta solo un avanzo vero.
            let rest = rate(rx + tx).saturating_sub(known + known / 8);
            if rest > 2048 {
                s.who.push((ours.into(), rest));
            }
            s.who.sort_by(|a, b| b.1.cmp(&a.1));
            let now = s.now;
            s.past.push_back(now);
            if s.past.len() > MINUTE {
                s.past.pop_front();
            }
        }
        (s.last, s.at) = (t, ms);
    });
}

pub fn speed() -> Speed {
    without_interrupts(|| SPEED.lock().clone())
}
