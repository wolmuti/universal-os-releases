//! /proc: informazioni sui processi e sul sistema, generate al momento.

use crate::errno::{EINVAL, EPERM, ESRCH};
use crate::file::{File, FileKind};
use crate::fs::{Kind, Node, S_IFDIR, S_IFLNK, S_IFREG};
use crate::process::{self, Process, State, Thread};
use crate::{gdt, memory, time};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt::Write;
use core::sync::atomic::Ordering;

const PID_DIRS: [&str; 4] = ["fd", "fdinfo", "task", "ns"];
/// Gli spazi di un processo, come li elenca /proc/N/ns.
const SPAZI: [&str; 8] = ["user", "pid", "net", "mnt", "ipc", "uts", "cgroup", "time"];
const PID_FILES: [&str; 21] = [
    "uid_map", "gid_map", "setgroups",
    "cmdline", "comm", "stat", "statm", "status", "maps", "smaps", "smaps_rollup", "environ", "auxv", "mounts", "mountinfo", "cgroup", "oom_score_adj", "oom_score", "limits", "io", "loginuid",
];
const PID_LINKS: [&str; 3] = ["exe", "cwd", "root"];
const ROOT_FILES: [&str; 13] = ["cpuinfo", "meminfo", "stat", "uptime", "loadavg", "version", "filesystems", "cmdline", "partitions", "swaps", "modules", "devices", "diskstats"];
const SYS: [(&str, &str); 32] = [
    ("sys/kernel/osrelease", "6.8.0-osu\n"),
    ("sys/kernel/ostype", "Linux\n"),
    ("sys/kernel/version", "#1 SMP PREEMPT Wolmuti OS\n"),
    ("sys/kernel/hostname", "wolmuti-os\n"),
    ("sys/kernel/domainname", "(none)\n"),
    ("sys/kernel/pid_max", "4194304\n"),
    ("sys/kernel/threads-max", "16384\n"),
    ("sys/kernel/ngroups_max", "65536\n"),
    ("sys/kernel/cap_last_cap", "40\n"),
    ("sys/kernel/overflowuid", "65534\n"),
    ("sys/kernel/overflowgid", "65534\n"),
    ("sys/kernel/shmmax", "18446744073692774399\n"),
    ("sys/kernel/shmall", "18446744073692774399\n"),
    ("sys/kernel/shmmni", "4096\n"),
    ("sys/kernel/sched_rt_runtime_us", "950000\n"),
    ("sys/kernel/core_pattern", "core\n"),
    ("sys/kernel/randomize_va_space", "2\n"),
    ("sys/kernel/random/boot_id", ""),
    ("sys/kernel/random/uuid", ""),
    ("sys/kernel/random/entropy_avail", "256\n"),
    ("sys/vm/overcommit_memory", "0\n"),
    ("sys/vm/max_map_count", "1048576\n"),
    ("sys/vm/mmap_min_addr", "4096\n"),
    ("sys/vm/swappiness", "60\n"),
    ("sys/fs/file-max", "1000000\n"),
    ("sys/fs/nr_open", "1048576\n"),
    ("sys/fs/pipe-max-size", "1048576\n"),
    ("sys/fs/inotify/max_user_watches", "65536\n"),
    ("sys/fs/inotify/max_user_instances", "128\n"),
    ("sys/net/core/somaxconn", "4096\n"),
    ("sys/net/core/wmem_max", "212992\n"),
    ("sys/net/core/rmem_max", "212992\n"),
];

fn dir(p: String) -> Arc<Node> {
    let n = Node::new(Kind::ProcDir(p), S_IFDIR | 0o555);
    n.i.g().volatile = true;
    n
}
fn file(p: String) -> Arc<Node> {
    Node::new(Kind::ProcFile(p), S_IFREG | 0o444)
}
fn link(t: String) -> Arc<Node> {
    Node::new(Kind::Link(t), S_IFLNK | 0o777)
}
fn magic(n: Arc<Node>, p: String) -> Arc<Node> {
    Node::new(Kind::Magic(n, p), S_IFLNK | 0o777)
}

pub fn is_map(path: &str) -> bool {
    matches!(path.rsplit('/').next(), Some("uid_map" | "gid_map" | "setgroups"))
}

/// Scrive la tabella degli utenti o dei gruppi di uno spazio isolato: righe "dentro fuori quanti".
/// Puo' farlo il processo stesso o chi lo ha creato, e una volta sola.
pub fn write_map(path: &str, data: &[u8]) -> Result<(), i32> {
    let mut it = path.split('/');
    let p = it.next().and_then(|x| x.parse().ok()).and_then(owner).ok_or(ESRCH)?;
    let name = path.rsplit('/').next().unwrap_or("");
    let me = process::cur_proc().pid;
    let pp = p.p.g();
    if !pp.sp.utente || p.pid != me && pp.ppid != me {
        return Err(EPERM);
    }
    if name == "setgroups" {
        return Ok(());
    }
    let user = name == "uid_map";
    let bit = if user { 1 } else { 2 };
    if pp.sp.scritte & bit != 0 {
        return Err(EPERM);
    }
    let out = if user { pp.sp.fuori.0 } else { pp.sp.fuori.1 };
    let mut found = None;
    for l in core::str::from_utf8(data).map_err(|_| EINVAL)?.lines() {
        let v: Vec<u32> = l.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if v.len() != 3 || v[2] == 0 {
            return Err(EINVAL);
        }
        if out >= v[1] && out - v[1] < v[2] {
            found = Some(v[0] + (out - v[1]));
        }
    }
    let id = found.ok_or(EPERM)?;
    pp.sp.scritte |= bit;
    if user { pp.sp.uid = id } else { pp.sp.gid = id }
    Ok(())
}

fn owner(pid: u32) -> Option<Arc<Process>> {
    process::by_pid(pid).or_else(|| process::by_tid(pid).and_then(|t| t.proc.clone()))
}

pub fn fd_name(f: &File) -> String {
    let id = f as *const File as usize as u64 >> 4 & 0xFFFF_FFFF;
    match &f.kind {
        FileKind::Node(n) => if f.path.is_empty() { n.path() } else { f.path.clone() },
        FileKind::PipeR(p) | FileKind::PipeW(p) => format!("pipe:[{}]", Arc::as_ptr(p) as usize as u64 >> 4 & 0xFFFF_FFFF),
        FileKind::Unix(_) | FileKind::Inet(_) | FileKind::Netlink(_) => format!("socket:[{id}]"),
        FileKind::PtyM(_) => "/dev/ptmx".into(),
        FileKind::PtyS(p) => format!("/dev/pts/{}", p.n),
        FileKind::Event(_) => "anon_inode:[eventfd]".into(),
        FileKind::Epoll(_) => "anon_inode:[eventpoll]".into(),
        FileKind::Binder(_) => "/dev/binder".into(),
        FileKind::Timer(_) => "anon_inode:[timerfd]".into(),
        FileKind::Signal(_) => "anon_inode:[signalfd]".into(),
        FileKind::Inotify => "anon_inode:inotify".into(),
        FileKind::PidFd(_) => "anon_inode:[pidfd]".into(),
        FileKind::Ponte => "/dev/ponte".into(),
        FileKind::Finestra(_) => "/dev/finestra".into(),
        FileKind::Audio => "/dev/audio-osu".into(),
        FileKind::Bpf(_) => "anon_inode:bpf-map".into(),
        FileKind::Fuse(_) => "/dev/fuse".into(),
        FileKind::Scheda => "/dev/osu-scheda".into(),
        FileKind::Rete => "/dev/osu-rete".into(),
        FileKind::Radio => "/dev/osu-usb".into(),
        FileKind::Energia => "/dev/osu-energia".into(),
        FileKind::Input(_) => "/dev/input/event".into(),
        FileKind::Console | FileKind::Domanda(_) => "/dev/console".into(),
        FileKind::Mappa(c) => format!("/proc/{c}"),
    }
}

pub fn child(base: &str, name: &str) -> Option<Arc<Node>> {
    // Impostazioni di rete che Android puo' scrivere: file veri, preparati al suo avvio.
    if base == "sys/net" && matches!(name, "ipv4" | "ipv6") {
        return crate::fs::lookup(&format!("/sys/kernel/net/{name}"));
    }
    if base.is_empty() {
        if let Ok(pid) = name.parse::<u32>() {
            owner(pid)?;
            return Some(own(dir(name.to_string()), pid));
        }
        let me = process::current();
        return match name {
            "self" => Some(link(format!("{}", me.proc.as_ref()?.pid))),
            "thread-self" => Some(link(format!("{}/task/{}", me.proc.as_ref()?.pid, me.tid))),
            "mounts" => Some(link("self/mounts".into())),
            "net" | "sys" => Some(dir(name.to_string())),
            _ if ROOT_FILES.contains(&name) => Some(file(name.to_string())),
            _ => None,
        };
    }
    let full = format!("{base}/{name}");
    if base.starts_with("sys") {
        if SYS.iter().any(|(p, _)| *p == full) {
            return Some(file(full));
        }
        let pre = format!("{full}/");
        return SYS.iter().any(|(p, _)| p.starts_with(&pre)).then(|| dir(full));
    }
    if base == "net" {
        return ["dev", "route", "tcp", "udp", "unix", "arp", "wireless", "pnp", "if_inet6", "psched"].contains(&name).then(|| file(full));
    }
    let mut parts = base.split('/');
    let pid: u32 = parts.next()?.parse().ok()?;
    let p = owner(pid)?;
    let rest: Vec<&str> = parts.collect();
    let pp = p.p.g();
    match rest.as_slice() {
        [] | ["task", _] => {
            if rest.is_empty() && PID_DIRS.contains(&name) || !rest.is_empty() && name.starts_with("fd") {
                let n = own(dir(full), pid);
                if name == "task" {
                    // C'e' chi conta i thread dal numero di collegamenti di questa cartella.
                    n.i.g().nlink = 2 + pp.threads.len() as u32;
                }
                return Some(n);
            }
            if name == "exe" {
                return Some(magic(crate::fs::lookup(&pp.exe)?, pp.exe.clone()));
            }
            if name == "cwd" {
                return Some(magic(pp.cwd.clone(), pp.cwd.path()));
            }
            if name == "root" {
                // Chi sta fuori vede dove si trova davvero la radice del processo.
                let r = pp.root.clone().unwrap_or_else(crate::fs::root);
                let at = if process::own_root().is_some() || pp.root.is_none() { "/".into() } else { r.path() };
                return Some(magic(r, at));
            }
            PID_FILES.contains(&name).then(|| {
                let n = own(file(full), pid);
                if is_map(name) {
                    n.i.g().mode = S_IFREG | 0o644;
                }
                n
            })
        }
        ["task"] => {
            let t: u32 = name.parse().ok()?;
            let th = process::by_tid(t)?;
            (th.proc.as_ref()?.pid == p.pid).then(|| own(dir(full), pid))
        }
        [.., "fd"] => {
            let f = pp.files.g().fds.get(name.parse::<usize>().ok()?)?.as_ref()?.0.clone();
            Some(match f.node() {
                Some(n) => magic(n.clone(), fd_name(&f)),
                // Tubi, socket e simili non hanno un nome sul disco, ma chi li guarda da qui deve trovarli:
                // un tubo si puo' anche riaprire (/dev/fd/N).
                None => {
                    let n = match &f.kind {
                        FileKind::PipeR(q) | FileKind::PipeW(q) => Node::new(Kind::Fifo(q.clone()), 0o010600),
                        FileKind::Unix(_) | FileKind::Inet(_) | FileKind::Netlink(_) => Node::new(Kind::File, 0o140777),
                        _ => Node::new(Kind::File, 0o100600),
                    };
                    (n.i.g().uid, n.i.g().gid) = (pp.uid, pp.gid);
                    magic(n, fd_name(&f))
                }
            })
        }
        [.., "fdinfo"] => {
            pp.files.g().fds.get(name.parse::<usize>().ok()?)?.as_ref()?;
            Some(file(full))
        }
        ["ns"] => {
            let k = SPAZI.iter().position(|s| *s == name)?;
            let id = match k {
                0 => pp.sp.utente as u32 * (1 + pp.sp.fuori.0 % 1000),
                1 => pp.sp.init,
                2 => pp.sp.rete as u32,
                _ => 0,
            };
            Some(magic(Node::from_bytes(name, b""), format!("{name}:[{}]", 4026531835u32 + k as u32 + id * 16)))
        }
        _ => None,
    }
}

fn own(n: Arc<Node>, pid: u32) -> Arc<Node> {
    if let Some(p) = owner(pid) {
        (n.i.g().uid, n.i.g().gid) = (p.p.g().uid, p.p.g().gid);
    }
    n
}

pub fn list(base: &str) -> Vec<(String, u64, u32)> {
    let mut v = Vec::new();
    let mut add = |n: &str, m: u32| v.push((n.to_string(), 1 + n.bytes().fold(base.len() as u64, |a, b| a.wrapping_mul(131).wrapping_add(b as u64)) & 0xFFFF_FFFF, m));
    if base.is_empty() {
        for p in process::PROCS.g().keys() {
            add(&format!("{p}"), S_IFDIR);
        }
        for n in ["self", "thread-self", "mounts"] {
            add(n, S_IFLNK);
        }
        for n in ["net", "sys"] {
            add(n, S_IFDIR);
        }
        for n in ROOT_FILES {
            add(n, S_IFREG);
        }
        return v;
    }
    if base.starts_with("sys") {
        let pre = format!("{base}/");
        let mut seen: Vec<&str> = Vec::new();
        for (p, _) in SYS {
            if let Some(r) = p.strip_prefix(pre.as_str()) {
                let (n, d) = r.split_once('/').map(|x| (x.0, true)).unwrap_or((r, false));
                if !seen.contains(&n) {
                    seen.push(n);
                    add(n, if d { S_IFDIR } else { S_IFREG });
                }
            }
        }
        return v;
    }
    if base == "net" {
        for n in ["dev", "route", "tcp", "udp", "unix", "arp", "wireless", "pnp", "if_inet6", "psched"] {
            add(n, S_IFREG);
        }
        return v;
    }
    let Some(p) = base.split('/').next().and_then(|x| x.parse().ok()).and_then(owner) else { return v };
    let last = base.rsplit('/').next().unwrap_or("");
    match last {
        "fd" | "fdinfo" => {
            for (i, f) in p.p.g().files.g().fds.iter().enumerate() {
                if f.is_some() {
                    add(&format!("{i}"), if last == "fd" { S_IFLNK } else { S_IFREG });
                }
            }
        }
        "ns" => {
            for n in SPAZI {
                add(n, S_IFLNK);
            }
        }
        "task" => {
            for &s in &p.p.g().threads {
                if let Some(t) = process::thread(s) {
                    add(&format!("{}", t.tid), S_IFDIR);
                }
            }
        }
        _ => {
            for n in PID_FILES {
                add(n, S_IFREG);
            }
            for n in PID_LINKS {
                add(n, S_IFLNK);
            }
            for n in if base.contains("task") { &PID_DIRS[..2] } else { &PID_DIRS[..] } {
                add(n, S_IFDIR);
            }
        }
    }
    v
}

fn uuid(seed: bool) -> String {
    static BOOT: spin::Once<[u8; 16]> = spin::Once::new();
    let mk = || {
        let mut b = [0u8; 16];
        crate::random::fill(&mut b);
        b[6] = b[6] & 0x0F | 0x40;
        b[8] = b[8] & 0x3F | 0x80;
        b
    };
    let b = if seed { *BOOT.call_once(mk) } else { mk() };
    let mut s = String::new();
    for (i, x) in b.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            s.push('-');
        }
        let _ = write!(s, "{x:02x}");
    }
    s.push('\n');
    s
}

fn state_char(t: &Thread) -> char {
    match t.state {
        State::Running | State::Ready => 'R',
        _ => 'S',
    }
}

pub fn thread_name(t: &Thread) -> String {
    let n = t.name.iter().position(|&c| c == 0).unwrap_or(16);
    String::from_utf8_lossy(&t.name[..n]).into_owned()
}

fn maps(p: &Process, smaps: bool) -> String {
    let mut s = String::new();
    let Some(mm) = p.p.g().mm.clone() else { return s };
    let m = mm.g();
    for (a, v) in m.vmas.iter() {
        let (off, ino, path) = match &v.node {
            Some((n, o)) => (*o, n.ino, crate::fs::seen(&n.path())),
            None if *a >= m.brk_start && *a < m.brk => (0, 0, "[heap]".into()),
            None if v.grows => (0, 0, "[stack]".into()),
            None => (0, 0, String::new()),
        };
        let _ = write!(
            s, "{:08x}-{:08x} {}{}{}{} {:08x} {} {}", a, v.end,
            if v.prot & 1 != 0 { 'r' } else { '-' }, if v.prot & 2 != 0 { 'w' } else { '-' }, if v.prot & 4 != 0 { 'x' } else { '-' }, if v.shared { 's' } else { 'p' },
            off, if ino != 0 { "08:01" } else { "00:00" }, ino
        );
        if !path.is_empty() {
            while s.len() - s.rfind('\n').map(|x| x + 1).unwrap_or(0) < 73 {
                s.push(' ');
            }
            s.push_str(&path);
        }
        s.push('\n');
        if smaps {
            let kb = (v.end - a) / 1024;
            let _ = write!(s, "Size: {kb} kB\nKernelPageSize: 4 kB\nMMUPageSize: 4 kB\nRss: {kb} kB\nPss: {kb} kB\nShared_Clean: 0 kB\nShared_Dirty: 0 kB\nPrivate_Clean: 0 kB\nPrivate_Dirty: {kb} kB\nReferenced: {kb} kB\nAnonymous: 0 kB\nSwap: 0 kB\nVmFlags: rd\n");
        }
    }
    s
}

const MOUNTS: &str = "/dev/app / ext4 rw,relatime 0 0\nproc /proc proc rw,relatime 0 0\nsysfs /sys sysfs ro,relatime 0 0\ntmpfs /dev tmpfs rw,relatime 0 0\ndevpts /dev/pts devpts rw,relatime 0 0\ntmpfs /dev/shm tmpfs rw,relatime 0 0\ntmpfs /tmp tmpfs rw,relatime 0 0\ntmpfs /run tmpfs rw,relatime 0 0\n/dev/dati /dati exfat rw,relatime 0 0\n/dev/sistema /sistema ext4 rw,relatime 0 0\n";

/// Contenuto di un file di /proc.
pub fn content(path: &str) -> Vec<u8> {
    let mut s = String::new();
    if path.starts_with("sys/") {
        return match path {
            "sys/kernel/random/boot_id" => uuid(true),
            "sys/kernel/random/uuid" => uuid(false),
            _ => SYS.iter().find(|x| x.0 == path).map(|x| x.1.to_string()).unwrap_or_default(),
        }
        .into_bytes();
    }
    let up = time::mono_ns();
    let ncpu = gdt::NCPU.load(Ordering::Relaxed);
    match path {
        "cpuinfo" => {
            let (vendor, model, fam, mdl, step, flags) = cpu();
            for i in 0..ncpu {
                let _ = write!(
                    s,
                    "processor\t: {i}\nvendor_id\t: {vendor}\ncpu family\t: {fam}\nmodel\t\t: {mdl}\nmodel name\t: {model}\nstepping\t: {step}\ncpu MHz\t\t: {}.000\ncache size\t: 4096 KB\nphysical id\t: 0\nsiblings\t: {ncpu}\ncore id\t\t: {i}\ncpu cores\t: {ncpu}\napicid\t\t: {i}\nfpu\t\t: yes\nfpu_exception\t: yes\ncpuid level\t: 13\nwp\t\t: yes\nflags\t\t: {flags}\nbogomips\t: {}.00\nclflush size\t: 64\ncache_alignment\t: 64\naddress sizes\t: 40 bits physical, 48 bits virtual\npower management:\n\n",
                    time::mhz(), time::mhz() * 2
                );
            }
        }
        "meminfo" => {
            let t = memory::total_pages() as u64 * 4;
            let f = memory::free_pages() as u64 * 4;
            let c = crate::fs::cached_pages() * 4;
            let _ = write!(
                s,
                "MemTotal:       {t:>8} kB\nMemFree:        {f:>8} kB\nMemAvailable:   {:>8} kB\nBuffers:        {:>8} kB\nCached:         {c:>8} kB\nSwapCached:     {:>8} kB\nActive:         {:>8} kB\nInactive:       {c:>8} kB\nSwapTotal:      {:>8} kB\nSwapFree:       {:>8} kB\nDirty:          {:>8} kB\nShmem:          {:>8} kB\nSlab:           {:>8} kB\nCommitLimit:    {t:>8} kB\nCommitted_AS:   {:>8} kB\nHugePages_Total:       0\nHugePages_Free:        0\nHugepagesize:       2048 kB\n",
                (f + c * 3 / 4).min(t), 0, 0, t - f - c.min(t - f), 0, 0, 0, 0, memory::heap_used() as u64 / 1024, t - f
            );
        }
        "stat" => {
            let mut tot = (0, 0);
            let mut l = String::new();
            for i in 0..ncpu {
                let c = gdt::cpu(i);
                let (b, d) = (c.ticks_busy.load(Ordering::Relaxed) / 5, c.ticks_idle.load(Ordering::Relaxed) / 5);
                tot = (tot.0 + b, tot.1 + d);
                let _ = write!(l, "cpu{i} {b} 0 0 {d} 0 0 0 0 0 0\n");
            }
            let _ = write!(
                s, "cpu  {} 0 0 {} 0 0 0 0 0 0\n{l}intr 0\nctxt {}\nbtime {}\nprocesses {}\nprocs_running 1\nprocs_blocked 0\n",
                tot.0, tot.1, process::SWITCHES.load(Ordering::Relaxed), time::real_s() - up / 1_000_000_000, process::PROCS.g().len()
            );
        }
        "uptime" => {
            let _ = write!(s, "{}.{:02} {}.00\n", up / 1_000_000_000, up / 10_000_000 % 100, up / 1_000_000_000);
        }
        "loadavg" => s.push_str("0.10 0.10 0.05 1/100 1000\n"),
        "version" => s.push_str("Linux version 6.8.0-osu (Wolmuti OS) #1 SMP PREEMPT\n"),
        "filesystems" => s.push_str("nodev\tproc\nnodev\ttmpfs\n\text4\n\texfat\n"),
        "cmdline" => s.push_str("wolmutios\n"),
        "partitions" => s.push_str("major minor  #blocks  name\n\n"),
        "swaps" => s.push_str("Filename\t\t\t\tType\t\tSize\t\tUsed\t\tPriority\n"),
        "devices" => s.push_str("Character devices:\n  1 mem\n  5 /dev/tty\n136 pts\n\nBlock devices:\n  8 sd\n"),
        // Come in Linux: i server DNS avuti dalla rete, nel formato di /etc/resolv.conf.
        "net/pnp" => {
            let v = x86_64::instructions::interrupts::without_interrupts(|| crate::net::NET.lock().as_ref().map(|n| n.dns_servers.clone()).unwrap_or_default());
            for a in v.iter().take(3) {
                let _ = writeln!(s, "nameserver {a}");
            }
            if v.is_empty() {
                s.push_str("nameserver 1.1.1.1\n");
            }
        }
        "net/dev" => {
            s.push_str("Inter-|   Receive                                                |  Transmit\n face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n");
            for (n, c) in [("lo", [0; 4]), ("eth0", crate::conta::totals())] {
                let _ = writeln!(s, "{n:>6}: {:7} {:7}    0    0    0     0          0         0 {:8} {:7}    0    0    0     0       0          0", c[1], c[0], c[3], c[2]);
            }
        }
        "net/route" => {
            s.push_str("Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n");
            let n = crate::net::NET.lock().as_ref().map(|n| (n.ip, n.gateway));
            if let Some((Some(ip), gw)) = n {
                let hex = |a: core::net::Ipv4Addr| u32::from_le_bytes(a.octets());
                if let Some(g) = gw {
                    s.push_str(&format!("eth0\t00000000\t{:08X}\t0003\t0\t0\t100\t00000000\t0\t0\t0\n", hex(g)));
                }
                s.push_str(&format!("eth0\t{:08X}\t00000000\t0001\t0\t0\t100\t{:08X}\t0\t0\t0\n", hex(ip.network().address()), hex(ip.netmask())));
            }
        }
        "net/psched" => s.push_str("000003e8 00000040 000f4240 3b9aca00\n"),
        "net/if_inet6" => {}
        "net/tcp" | "net/udp" => s.push_str("  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n"),
        "net/unix" => s.push_str("Num       RefCount Protocol Flags    Type St Inode Path\n"),
        "net/arp" => s.push_str("IP address       HW type     Flags       HW address            Mask     Device\n"),
        _ => return pid_content(path),
    }
    s.into_bytes()
}

fn pid_content(path: &str) -> Vec<u8> {
    let mut s = String::new();
    let mut parts = path.split('/');
    let Some(pid) = parts.next().and_then(|x| x.parse::<u32>().ok()) else { return Vec::new() };
    let Some(p) = owner(pid) else { return Vec::new() };
    let pp = p.p.g();
    let name = path.rsplit('/').next().unwrap_or("");
    let tid = path.split("task/").nth(1).and_then(|x| x.split('/').next()).and_then(|x| x.parse::<u32>().ok());
    let th = tid.and_then(process::by_tid).or_else(|| pp.threads.first().and_then(|&s| process::thread(s)));
    if path.contains("/fdinfo/") {
        if let Some((f, _)) = name.parse::<usize>().ok().and_then(|n| pp.files.g().fds.get(n)).and_then(|x| x.as_ref()) {
            let _ = write!(s, "pos:\t{}\nflags:\t0{:o}\nmnt_id:\t1\n", *f.pos.g(), *f.flags.g());
        }
        return s.into_bytes();
    }
    let total = pp.mm.as_ref().map(|m| m.g().total()).unwrap_or(0);
    let rss = pp.mm.as_ref().map(|m| m.g().rss).unwrap_or(0);
    let st = match &th {
        _ if pp.zombie => 'Z',
        Some(t) => state_char(t),
        None => 'S',
    };
    let comm = th.as_ref().map(|t| thread_name(t)).unwrap_or(pp.name.clone());
    match name {
        "cmdline" => return pp.cmdline.clone(),
        "comm" => {
            let _ = write!(s, "{comm}\n");
        }
        "environ" => {
            if let Some(m) = pp.mm.as_ref() {
                let m = m.g();
                return peek(m, m.env.0, (m.env.1 - m.env.0) as usize);
            }
        }
        "auxv" => return pp.mm.as_ref().map(|m| m.g().auxv.clone()).unwrap_or_default(),
        "maps" => s = maps(&p, false),
        "smaps" | "smaps_rollup" => s = maps(&p, true),
        "statm" => {
            let _ = write!(s, "{} {} {} 1 0 {} 0\n", total / 4096, rss, rss / 4, rss);
        }
        "stat" => {
            let ns: u64 = match (&tid, &th) {
                (Some(_), Some(t)) => t.cpu_ns,
                _ => pp.threads.iter().filter_map(|&s| process::thread(s)).map(|t| t.cpu_ns).sum(),
            };
            let (ss, bs) = pp.mm.as_ref().map(|m| (m.g().stack_top, m.g().brk_start)).unwrap_or((0, 0));
            let _ = write!(
                s, "{} ({comm}) {st} {} {} {} {} -1 4194304 0 0 0 0 {} 0 0 0 20 0 {} 0 {} {total} {rss} 18446744073709551615 0 0 {ss} 0 0 0 0 0 0 0 0 0 17 0 0 0 0 0 0 0 0 {bs} 0 0 0 0 0\n",
                tid.unwrap_or(p.pid), pp.ppid, pp.pgid, pp.sid, pp.tty.as_ref().map(|t| 34816 + t.n).unwrap_or(0), ns / 10_000_000, pp.threads.len().max(1), pp.started / 10_000_000
            );
        }
        "status" => {
            let (mask, pend) = th.as_ref().map(|t| (t.sigmask, t.sig.set)).unwrap_or((0, 0));
            let _ = write!(
                s,
                "Name:\t{comm}\nUmask:\t{:04o}\nState:\t{st} ({})\nTgid:\t{}\nNgid:\t0\nPid:\t{}\nPPid:\t{}\nTracerPid:\t0\nUid:\t{u}\t{u}\t{u}\t{u}\nGid:\t{g}\t{g}\t{g}\t{g}\nFDSize:\t256\nGroups:\t{g}\nVmPeak:\t{v} kB\nVmSize:\t{v} kB\nVmLck:\t0 kB\nVmHWM:\t{r} kB\nVmRSS:\t{r} kB\nRssAnon:\t{r} kB\nVmData:\t{v} kB\nVmStk:\t132 kB\nVmSwap:\t0 kB\nThreads:\t{}\nSigQ:\t0/63000\nSigPnd:\t{pend:016x}\nShdPnd:\t{:016x}\nSigBlk:\t{mask:016x}\nCapInh:\t0000000000000000\nCapPrm:\t0000000000000000\nCapEff:\t0000000000000000\nCapBnd:\t0000000000000000\nNoNewPrivs:\t{}\nSeccomp:\t{}\nCpus_allowed:\t{:x}\nCpus_allowed_list:\t0-{}\nvoluntary_ctxt_switches:\t1\nnonvoluntary_ctxt_switches:\t1\n",
                pp.umask, if st == 'R' { "running" } else { "sleeping" }, p.pid, tid.unwrap_or(p.pid), pp.ppid, pp.threads.len(), pp.sig.set,
                pp.no_new_privs as u8, if pp.threads.iter().any(|&s| process::thread(s).is_some_and(|t| t.seccomp.is_some())) { 2 } else { 0 },
                (1u64 << gdt::NCPU.load(Ordering::Relaxed)) - 1, gdt::NCPU.load(Ordering::Relaxed) - 1,
                u = pp.uid, g = pp.gid, v = total / 1024, r = rss * 4
            );
        }
        "mounts" => {
            s.push_str(MOUNTS);
            s.push_str(&crate::monta::elenco(pp.sp.monta, pp.root.as_ref(), pp.sp.radice_m, false));
        }
        "mountinfo" => {
            for (i, l) in MOUNTS.lines().enumerate() {
                let f: Vec<&str> = l.split(' ').collect();
                let _ = write!(s, "{} {} 0:{} / {} {} - {} {} rw\n", 20 + i, if i == 0 { 1 } else { 20 }, 20 + i, f[1], f[3], f[2], f[0]);
            }
            s.push_str(&crate::monta::elenco(pp.sp.monta, pp.root.as_ref(), pp.sp.radice_m, true));
        }
        "cgroup" => s.push_str("0::/\n"),
        "oom_score_adj" | "oom_score" => s.push_str("0\n"),
        "uid_map" | "gid_map" => {
            let sp = &pp.sp;
            let user = name == "uid_map";
            if !sp.utente {
                s.push_str("         0          0 4294967295\n");
            } else if sp.scritte & (if user { 1 } else { 2 }) != 0 {
                let _ = write!(s, "{:10} {:10} {:10}\n", if user { sp.uid } else { sp.gid }, if user { sp.fuori.0 } else { sp.fuori.1 }, 1);
            }
        }
        "setgroups" => s.push_str(if pp.sp.utente { "deny\n" } else { "allow\n" }),
        "loginuid" => s.push_str("1000\n"),
        "limits" => {
            s.push_str("Limit                     Soft Limit           Hard Limit           Units     \n");
            let _ = write!(s, "Max open files            {:<20} {:<20} files     \n", pp.rlimit[7].0, pp.rlimit[7].1);
        }
        "io" => {
            let _ = write!(s, "rchar: {}\nwchar: {}\nsyscr: 0\nsyscw: 0\nread_bytes: 0\nwrite_bytes: 0\ncancelled_write_bytes: 0\n", pp.io.0, pp.io.1);
        }
        _ => {}
    }
    s.into_bytes()
}

/// Legge la memoria di un processo qualsiasi (solo pagine gia' presenti).
pub fn peek(m: &mut crate::mm::Mm, a: u64, n: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(n);
    while v.len() < n {
        let va = a + v.len() as u64;
        if m.fault(va, false, false) != crate::mm::Fault::Ok {
            break;
        }
        let Some(e) = crate::paging::pte(m.pml4, va, false, true) else { break };
        let po = (va & 0xFFF) as usize;
        let k = (4096 - po).min(n - v.len());
        v.extend_from_slice(unsafe { core::slice::from_raw_parts(crate::paging::phys_to_virt(*e & crate::paging::ADDR).add(po), k) });
    }
    v
}

/// (produttore, modello, famiglia, modello, revisione, caratteristiche)
pub fn cpu() -> (String, String, u32, u32, u32, String) {
    use crate::arch::{cpuid as __cpuid, cpuid_count as __cpuid_count};
    let r = __cpuid(0);
    let mut v = Vec::new();
    for x in [r.ebx, r.edx, r.ecx] {
        v.extend_from_slice(&x.to_le_bytes());
    }
    let vendor = String::from_utf8_lossy(&v).into_owned();
    let mut m = Vec::new();
    if __cpuid(0x8000_0000).eax >= 0x8000_0004 {
        for l in 0x8000_0002u32..=0x8000_0004 {
            let r = __cpuid(l);
            for x in [r.eax, r.ebx, r.ecx, r.edx] {
                m.extend_from_slice(&x.to_le_bytes());
            }
        }
    }
    let model = String::from_utf8_lossy(&m).trim_matches(|c: char| c == '\0' || c == ' ').to_string();
    let f = __cpuid(1);
    let s = __cpuid_count(7, 0);
    let e = __cpuid(0x8000_0001);
    let mut fl = String::new();
    let mut put = |r: u32, l: &[(u32, &str)]| {
        for (b, n) in l {
            if r >> b & 1 != 0 {
                fl.push_str(n);
                fl.push(' ');
            }
        }
    };
    put(f.edx, &[(0, "fpu"), (1, "vme"), (2, "de"), (3, "pse"), (4, "tsc"), (5, "msr"), (6, "pae"), (8, "cx8"), (9, "apic"), (13, "pge"), (15, "cmov"), (16, "pat"), (19, "clflush"), (23, "mmx"), (24, "fxsr"), (25, "sse"), (26, "sse2"), (28, "ht")]);
    put(e.edx, &[(11, "syscall"), (20, "nx"), (27, "rdtscp"), (29, "lm")]);
    put(f.ecx, &[(0, "pni"), (1, "pclmulqdq"), (9, "ssse3"), (12, "fma"), (13, "cx16"), (19, "sse4_1"), (20, "sse4_2"), (22, "movbe"), (23, "popcnt"), (25, "aes"), (26, "xsave"), (28, "avx"), (29, "f16c"), (30, "rdrand"), (31, "hypervisor")]);
    put(e.ecx, &[(0, "lahf_lm"), (5, "abm")]);
    put(s.ebx, &[(0, "fsgsbase"), (3, "bmi1"), (5, "avx2"), (8, "bmi2"), (9, "erms"), (18, "rdseed"), (19, "adx")]);
    let mut fam = f.eax >> 8 & 0xF;
    let mut mdl = f.eax >> 4 & 0xF;
    if fam == 15 || fam == 6 {
        mdl |= f.eax >> 12 & 0xF0;
    }
    if fam == 15 {
        fam += f.eax >> 20 & 0xFF;
    }
    (vendor, model, fam, mdl, f.eax & 15, fl.trim_end().to_string())
}
