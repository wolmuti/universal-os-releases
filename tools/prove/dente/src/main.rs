//! Il Bluetooth di Universal OS provato fuori dal sistema: parla con `osu-schede` su un descrittore.
//!   dente <fd> <file delle chiavi> <azione> [nome]      azione: cerca | abbina | aspetta | suona
//!   dente sbc                                           da stdin a 48 kHz stereo a SBC su stdout
#![allow(dead_code)]
extern crate alloc;
#[path = "../../../../kernel/src/dente/mod.rs"]
mod dente;
use dente::*;
use std::io::{Read, Write};
use std::os::fd::FromRawFd;
use std::time::{Duration, Instant};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a[1] == "sbc" {
        let mut b = Vec::new();
        std::io::stdin().read_to_end(&mut b).unwrap();
        let pcm: Vec<i16> = b.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        std::io::stdout().write_all(&dente::prova_sbc(&pcm)).unwrap();
        return;
    }
    let s = unsafe { std::os::unix::net::UnixDatagram::from_raw_fd(a[1].parse().unwrap()) };
    s.set_read_timeout(Some(Duration::from_millis(5))).unwrap();
    let (keys, act, who) = (&a[2], a[3].as_str(), a.get(4).cloned().unwrap_or_default());
    let secs: u64 = a.get(5).and_then(|x| x.parse().ok()).unwrap_or(30);
    let mut st = Stack::new();
    st.named("Universal OS", 12345);
    let old: Vec<String> = std::fs::read_to_string(keys).unwrap_or_default().lines().map(String::from).collect();
    st.load(&old);
    let t0 = Instant::now();
    let (mut done, mut asked, mut played) = (false, None, 0u64);
    let mut b = vec![0u8; 8192];
    let mut start = None;
    while t0.elapsed().as_secs() < secs {
        let now = t0.elapsed().as_millis() as u64;
        if let Ok(n) = s.recv(&mut b) {
            if n == 0 {
                break;
            }
            st.hear(&b[..n], now);
        }
        st.tick(now);
        if st.on && act != "aspetta" && !done {
            let f = st.devices.iter().find(|d| d.name == who && !d.paired).map(|d| d.addr);
            match f {
                Some(x) if act != "cerca" => {
                    st.pair(x);
                    done = true;
                }
                _ => {
                    if !st.seeking {
                        st.seek()
                    }
                }
            }
        }
        if st.question != asked {
            asked = st.question.clone();
            println!("{now} DOMANDA {asked:?}");
            if let Some(Question::Same(..)) = asked {
                st.answer(true, "");
            }
        }
        if act == "suona" || act == "aspetta" && who == "suono" {
            if st.speaker().is_some() && st.wake() {
                let from = *start.get_or_insert(now);
                let want = (now - from) * 48;
                let v: Vec<i16> = (played..want).flat_map(|i| [((i as f64 * 1000.0 * 6.2831853 / 48000.0).sin() * 12000.0) as i16, ((i as f64 * 3000.0 * 6.2831853 / 48000.0).sin() * 6000.0) as i16]).collect();
                played = want;
                st.feed(&v);
            }
        }
        for m in std::mem::take(&mut st.out) {
            s.send(&m).unwrap();
        }
        for e in std::mem::take(&mut st.events) {
            match e {
                Event::Change => println!("{now} {}", st.devices.iter().map(|d| format!("{:?} {:?} {:?} abb={} link={} va={} occ={} {}", d.addr, d.name, d.what, d.paired, d.link, d.works, d.busy, d.error)).collect::<Vec<_>>().join(" | ")),
                Event::Save => std::fs::write(keys, st.lines().join("\n")).unwrap(),
                Event::Input(a, m) => println!("{now} PRONTO {a:?} {} byte di descrizione", m.len()),
                Event::Report(_, r) => println!("{now} RAPPORTO {r:02x?}"),
                Event::Gone(a) => println!("{now} ANDATO {a:?}"),
                Event::Key(k) => println!("{now} TASTO {k:x}"),
            }
        }
    }
}
