//! Le tabelle BPF che i servizi di rete di Android pretendono di trovare.
//!
//! Solo archivi di chiavi e valori gia' pronti sotto /sys/fs/bpf: nessun programma BPF viene
//! caricato o eseguito. I conti del traffico li mette il nucleo (conta.rs) quando qualcuno guarda.

use crate::errno::*;
use crate::file::{self, File, FileKind};
use crate::mm::{self, put, read_vec};
use crate::process::proc;
use crate::smp::Bkl;
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;

const HASH: u32 = 1;
const ARRAY: u32 = 2;

/// Percorso, tipo, byte della chiave e del valore, posti.
type Def = (&'static str, u32, usize, usize, usize);
const DEFS: [Def; 32] = [
    ("netd_shared/map_netd_cookie_tag_map", HASH, 8, 8, 10000),
    ("netd_shared/map_netd_configuration_map", ARRAY, 4, 4, 2),
    ("netd_shared/map_netd_uid_owner_map", HASH, 4, 8, 4000),
    ("netd_shared/map_netd_uid_counterset_map", HASH, 4, 1, 4000),
    ("netd_shared/map_netd_stats_map_A", HASH, 16, 32, 5000),
    ("netd_shared/map_netd_stats_map_B", HASH, 16, 32, 5000),
    ("netd_shared/map_netd_app_uid_stats_map", HASH, 4, 32, 10000),
    ("netd_shared/map_netd_iface_stats_map", HASH, 4, 32, 1000),
    ("netd_shared/map_netd_uid_permission_map", HASH, 4, 1, 4000),
    ("netd_shared/map_netd_iface_index_name_map", HASH, 4, 16, 1000),
    ("net_shared/map_dscp_policy_switch_comp_map", ARRAY, 4, 8, 1),
    ("net_shared/map_dscp_policy_ipv4_socket_to_policies_map_A", HASH, 8, 44, 16),
    ("net_shared/map_dscp_policy_ipv4_socket_to_policies_map_B", HASH, 8, 44, 16),
    ("net_shared/map_dscp_policy_ipv4_dscp_policies_map", ARRAY, 4, 48, 16),
    ("net_shared/map_dscp_policy_ipv6_socket_to_policies_map_A", HASH, 8, 44, 16),
    ("net_shared/map_dscp_policy_ipv6_socket_to_policies_map_B", HASH, 8, 44, 16),
    ("net_shared/map_dscp_policy_ipv6_dscp_policies_map", ARRAY, 4, 48, 16),
    ("net_shared/map_clatd_clat_ingress6_map", HASH, 36, 8, 16),
    ("net_shared/map_clatd_clat_egress4_map", HASH, 8, 40, 16),
    ("net_shared/map_block_blocked_ports_map", ARRAY, 4, 8, 1024),
    ("tethering/map_offload_tether_error_map", ARRAY, 4, 4, 24),
    ("tethering/map_offload_tether_downstream6_map", HASH, 28, 20, 64),
    ("tethering/map_offload_tether_stats_map", HASH, 4, 48, 16),
    ("tethering/map_offload_tether_limit_map", HASH, 4, 8, 16),
    ("tethering/map_offload_tether_upstream6_map", HASH, 12, 20, 64),
    ("tethering/map_offload_tether_downstream4_map", HASH, 24, 64, 1024),
    ("tethering/map_offload_tether_upstream4_map", HASH, 24, 64, 1024),
    ("tethering/map_offload_tether_downstream64_map", HASH, 48, 40, 1024),
    ("tethering/map_offload_tether_dev_map", HASH, 4, 4, 64),
    ("map_gpu_mem_gpu_mem_total_map", HASH, 8, 8, 1024),
    ("map_gpu_work_gpu_work_map", HASH, 8, 32, 512),
    ("map_gpu_work_gpu_work_global_data", ARRAY, 4, 8, 1),
];

pub struct Map {
    id: usize,
    data: Bkl<BTreeMap<Vec<u8>, Vec<u8>>>,
    /// Qualcuno la sta svuotando: "prima chiave, cancella" finche' non resta niente.
    emptying: Bkl<bool>,
}
static MAPS: Bkl<BTreeMap<usize, Arc<Map>>> = Bkl::new(BTreeMap::new());

/// Una tabella dei conti del traffico, se i servizi di Android l'hanno gia' aperta.
fn table(name: &str) -> Option<&'static Arc<Map>> {
    MAPS.g().get(&DEFS.iter().position(|d| d.0.ends_with(name))?)
}
fn bytes(c: &crate::conta::Count) -> Vec<u8> {
    c.iter().flat_map(|n| n.to_le_bytes()).collect()
}

/// Porta nelle tabelle il traffico contato finora: totali della scheda, totali per app e, nella
/// tabella attiva fra le due, quello nuovo per app, etichetta, primo piano e scheda.
fn count_traffic() {
    let u4 = |n: u32| n.to_le_bytes().to_vec();
    if let Some(m) = table("_iface_index_name_map") {
        for (i, n) in [(1u32, "lo"), (2, "eth0")] {
            let mut v = n.as_bytes().to_vec();
            v.resize(16, 0);
            m.data.g().insert(u4(i), v);
        }
    }
    if let Some(m) = table("_iface_stats_map") {
        m.data.g().insert(u4(2), bytes(&crate::conta::totals()));
    }
    if let Some(m) = table("_app_uid_stats_map") {
        for (u, c) in crate::conta::users() {
            m.data.g().insert(u4(u), bytes(&c));
        }
    }
    let second = table("netd_configuration_map").and_then(|m| m.data.g().get(&u4(1)).map(|v| v[0] == 1)).unwrap_or(false);
    let Some(m) = table(if second { "_stats_map_B" } else { "_stats_map_A" }) else { return };
    for (u, c) in crate::conta::fresh() {
        let front = table("_uid_counterset_map").and_then(|m| m.data.g().get(&u4(u)).map(|v| v[0] as u32)).unwrap_or(0);
        let k: Vec<u8> = [u, 0, front, 2].iter().flat_map(|x| x.to_le_bytes()).collect();
        let v = m.data.g().entry(k).or_insert_with(|| alloc::vec![0; 32]);
        for (b, n) in v.chunks_exact_mut(8).zip(c) {
            let old = u64::from_le_bytes((&*b).try_into().unwrap());
            b.copy_from_slice(&(old + n).to_le_bytes());
        }
    }
}

fn open(path: &str) -> Result<Arc<Map>, i32> {
    let p = path.strip_prefix("/sys/fs/bpf/").ok_or(ENOENT)?;
    let id = DEFS.iter().position(|d| d.0 == p).ok_or(ENOENT)?;
    let m = MAPS.g().entry(id).or_insert_with(|| {
        let mut t = BTreeMap::new();
        if DEFS[id].1 == ARRAY {
            t.extend((0..DEFS[id].4 as u32).map(|i| (i.to_le_bytes().to_vec(), alloc::vec![0; DEFS[id].3])));
        }
        Arc::new(Map { id, data: Bkl::new(t), emptying: Bkl::new(false) })
    });
    Ok(m.clone())
}

pub fn call(cmd: u32, a: u64, len: usize) -> Result<u64, i32> {
    // Le app non toccano le tabelle dei servizi.
    if proc().uid >= 10000 {
        return Err(EPERM);
    }
    let mut at = [0u8; 32];
    mm::copy_in(&mut at[..len.min(32)], a)?;
    let w = |o: usize| u32::from_le_bytes(at[o..o + 4].try_into().unwrap());
    let q = |o: usize| u64::from_le_bytes(at[o..o + 8].try_into().unwrap());
    if cmd == 7 {
        let m = open(&crate::syscall::path(q(0))?)?;
        return file::install(File::new(FileKind::Bpf(m), 2), true, 0).map(|f| f as u64);
    }
    if !matches!(cmd, 1..=4 | 15) {
        return Err(EPERM);
    }
    let f = file::get(w(0) as i32)?;
    let FileKind::Bpf(m) = &f.kind else { return Err(EINVAL) };
    let (_, ty, ks, vs, max) = DEFS[m.id];
    // Anche prima di scambiare le due tabelle: chi le scambia legge subito quella di prima.
    // Chi svuota una tabella non deve vederla riempirsi di nuovo, o non finisce piu'.
    let first = cmd == 4 && q(8) == 0;
    if (cmd < 3 || first) && !(first && *m.emptying.g()) && DEFS[m.id].0.contains("map_netd_") {
        count_traffic();
    }
    let t = m.data.g();
    *m.emptying.g() = cmd == 3 || first && *m.emptying.g() && !t.is_empty();
    match cmd {
        1 => {
            let v = t.get(&read_vec(q(8), ks)?).ok_or(ENOENT)?;
            mm::copy_out(q(16), v)?;
        }
        2 => {
            let (k, v) = (read_vec(q(8), ks)?, read_vec(q(16), vs)?);
            let there = t.contains_key(&k);
            match q(24) {
                1 if there => return Err(EEXIST),
                2 if !there => return Err(ENOENT),
                _ if !there && (ty == ARRAY || t.len() >= max) => return Err(E2BIG),
                _ => t.insert(k, v),
            };
        }
        3 if ty == ARRAY => return Err(EINVAL),
        3 => {
            t.remove(&read_vec(q(8), ks)?).ok_or(ENOENT)?;
        }
        4 => {
            use core::ops::Bound::{Excluded, Unbounded};
            let from = if q(8) == 0 { None } else { Some(read_vec(q(8), ks)?) };
            // Una chiave che non c'e' piu' fa ricominciare da capo.
            let n = match from.filter(|k| t.contains_key(k)) {
                Some(k) => t.range((Excluded(k), Unbounded)).next(),
                None => t.iter().next(),
            };
            mm::copy_out(q(16), n.ok_or(ENOENT)?.0)?;
        }
        _ => {
            let mut o = [0u32; 10];
            o[..5].copy_from_slice(&[ty, m.id as u32 + 1, ks as u32, vs as u32, max as u32]);
            let b: Vec<u8> = o.iter().flat_map(|x| x.to_le_bytes()).collect();
            let n = b.len().min(w(4) as usize);
            mm::copy_out(q(8), &b[..n])?;
            put(a + 4, n as u32)?;
        }
    }
    Ok(0)
}
