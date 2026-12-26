//! Programmi Linux a 32 bit (i386): le chiamate arrivano con int 0x80, con numeri e strutture proprie.
//! Qui si traducono nelle nostre a 64 bit; le strutture tradotte stanno in una zona del processo sopra i 4 GiB.

use crate::errno::*;
use crate::gdt;
use crate::mm::{self, PROT_READ, PROT_WRITE, Vma, get, put};
use crate::process::{self, Regs, Thread, current, proc};
use crate::signal::{self, Action, SA_ONSTACK, SA_SIGINFO, SigInfo};
use crate::syscall;

type R = Result<u64, i32>;

/// Il processo corrente e' a 32 bit?
pub fn active() -> bool {
    proc().mm.as_ref().is_some_and(|m| m.g().i386)
}

const AREA: u64 = 0x2_0000;

/// Zona di lavoro del thread, sopra quella di `syscall::scratch`.
struct Tmp {
    at: u64,
    end: u64,
}

impl Tmp {
    fn new() -> Result<Tmp, i32> {
        let a = mm::MMAP_TOP + 0x0800_0000 + current().slot as u64 * AREA;
        if a + AREA > mm::USER_TOP {
            return Err(ENOMEM);
        }
        let m = proc().mm.as_ref().ok_or(EFAULT)?.g();
        if m.find(a).is_none() {
            m.insert(a, Vma { end: a + AREA, prot: PROT_READ | PROT_WRITE, shared: false, node: None, grows: false });
        }
        Ok(Tmp { at: a, end: a + AREA })
    }
    fn room(&mut self, n: u64) -> R {
        let a = self.at;
        self.at = (a + n + 15) & !15;
        if self.at > self.end { Err(EINVAL) } else { Ok(a) }
    }
    fn put<T: Copy>(&mut self, v: T) -> R {
        let a = self.room(size_of::<T>() as u64)?;
        put(a, v)?;
        Ok(a)
    }
    /// Coppie di numeri a 32 bit (timespec, timeval, itimerspec) allargate a 64.
    fn times<const N: usize>(&mut self, p: u64) -> R {
        if p == 0 {
            return Ok(0);
        }
        let v: [i32; N] = get(p)?;
        self.put(v.map(|x| x as i64))
    }
    /// Lo spazio per una risposta, se il programma la vuole.
    fn out(&mut self, p: u64, n: u64) -> R {
        if p == 0 { Ok(0) } else { self.room(n) }
    }
}

/// Riporta a 32 bit i numeri scritti in `t`.
fn narrow<const N: usize>(p: u64, t: u64) -> Result<(), i32> {
    if p == 0 {
        return Ok(());
    }
    let v: [u64; N] = get(t)?;
    put(p, v.map(|x| x as u32))
}

fn stat64(p: u64, t: u64) -> R {
    let s: [u64; 18] = get(t)?;
    let mut o = [0u32; 24];
    let mut w = |i: usize, v: u64| (o[i], o[i + 1]) = (v as u32, (v >> 32) as u32);
    w(0, s[0]);
    w(8, s[5]);
    w(11, s[6]);
    w(14, s[8]);
    w(22, s[1]);
    (o[3], o[4], o[5], o[6], o[7], o[13]) = (s[1] as u32, s[3] as u32, s[2] as u32, (s[3] >> 32) as u32, s[4] as u32, s[7] as u32);
    for i in 0..6 {
        o[16 + i] = s[9 + i] as u32;
    }
    put(p, o)?;
    Ok(0)
}

fn statfs64(p: u64, t: u64) -> R {
    let s: [u64; 15] = get(t)?;
    let mut o = [0u32; 21];
    (o[0], o[1]) = (s[0] as u32, s[1] as u32);
    for i in 0..5 {
        (o[2 + i * 2], o[3 + i * 2]) = (s[2 + i] as u32, (s[2 + i] >> 32) as u32);
    }
    (o[12], o[14], o[15], o[16]) = (s[7] as u32, s[8] as u32, s[9] as u32, s[10] as u32);
    put(p, o)?;
    Ok(0)
}

/// siginfo da 64 a 32 bit: dopo i primi tre numeri i campi non hanno riempimenti.
fn siginfo(b: &[u8; 128]) -> [u8; 128] {
    let mut o = [0u8; 128];
    o[..12].copy_from_slice(&b[..12]);
    let n = |i: usize| i32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    if n(0) == 31 && n(8) > 0 {
        o[12..16].copy_from_slice(&b[16..20]);
        o[16..24].copy_from_slice(&b[24..32]);
    } else {
        o[12..24].copy_from_slice(&b[16..28]);
    }
    o
}

/// I messaggi di controllo (cmsg) hanno intestazioni di 12 byte invece di 16.
fn control_in(t: &mut Tmp, p: u64, len: u32) -> Result<(u64, u64), i32> {
    if p == 0 || len < 12 {
        return Ok((0, 0));
    }
    let c = mm::read_vec(p, len.min(8192) as usize)?;
    let mut o = alloc::vec::Vec::new();
    let mut i = 0;
    while i + 12 <= c.len() {
        let l = u32::from_le_bytes(c[i..i + 4].try_into().unwrap()) as usize;
        if l < 12 || i + l > c.len() {
            break;
        }
        o.extend_from_slice(&(l as u64 + 4).to_le_bytes());
        o.extend_from_slice(&c[i + 4..i + l]);
        o.resize(o.len().next_multiple_of(8), 0);
        i += l.next_multiple_of(4);
    }
    let a = t.room(o.len() as u64)?;
    mm::copy_out(a, &o)?;
    Ok((a, o.len() as u64))
}

fn control_out(p: u64, room: u32, a: u64, len: u64) -> Result<u32, i32> {
    let c = mm::read_vec(a, len as usize)?;
    let mut o = alloc::vec::Vec::new();
    let mut i = 0;
    while i + 16 <= c.len() {
        let l = u64::from_le_bytes(c[i..i + 8].try_into().unwrap()) as usize;
        if l < 16 {
            break;
        }
        o.extend_from_slice(&(l as u32 - 4).to_le_bytes());
        o.extend_from_slice(&c[i + 8..(i + l).min(c.len())]);
        o.resize(o.len().next_multiple_of(4), 0);
        i += l.next_multiple_of(8);
    }
    let n = o.len().min(room as usize);
    mm::copy_out(p, &o[..n])?;
    Ok(n as u32)
}

/// sendmsg e recvmsg: gli iovec li legge gia' `socket::iovec` nella misura giusta.
fn message(t: &mut Tmp, nr: u64, fd: u64, p: u64, flags: u64) -> R {
    let m: [u32; 7] = get(p)?;
    let send = nr == 46;
    let (c, cl) = if send {
        control_in(t, m[4] as u64, m[5])?
    } else if m[4] != 0 && m[5] >= 12 {
        let n = m[5].min(8192) as u64 + 4;
        (t.room(n)?, n)
    } else {
        (0, 0)
    };
    let h = t.put([m[0] as u64, m[1] as u64, m[2] as u64, m[3] as u64, c, cl, 0])?;
    let r = syscall::call(nr, [fd, h, flags, 0, 0, 0])?;
    if !send {
        let v: [u64; 7] = get(h)?;
        let n = if c != 0 { control_out(m[4] as u64, m[5], c, v[5].min(cl))? } else { 0 };
        put(p + 4, v[1] as u32)?;
        put(p + 20, [n, v[6] as u32])?;
    }
    Ok(r)
}

/// Il vecchio ingresso unico per la rete.
fn socketcall(t: &mut Tmp, n: u32, p: u64) -> R {
    const ARGS: [usize; 21] = [0, 3, 3, 3, 2, 3, 3, 3, 4, 4, 4, 6, 6, 2, 5, 5, 3, 3, 4, 5, 4];
    let k = *ARGS.get(n as usize).filter(|k| **k > 0).ok_or(EINVAL)?;
    let mut a = [0u64; 6];
    for (i, x) in a[..k].iter_mut().enumerate() {
        *x = get::<u32>(p + i as u64 * 4)? as u64;
    }
    let nr = [0, 359, 361, 362, 363, 0, 367, 368, 360, 369, 371, 369, 371, 373, 366, 365, 370, 372, 364, 337, 345][n as usize];
    if n == 5 { syscall::call(43, a) } else { translate(t, nr, a) }
}

fn sockopt(t: &mut Tmp, set: bool, a: [u64; 6]) -> R {
    // SO_RCVTIMEO e SO_SNDTIMEO portano un timeval.
    if a[1] != 1 || !matches!(a[2], 20 | 21) || a[3] == 0 {
        return syscall::call(if set { 54 } else { 55 }, a);
    }
    if set {
        let v = t.times::<2>(a[3])?;
        return syscall::call(54, [a[0], 1, a[2], v, 16, 0]);
    }
    let (v, l) = (t.put([0u64; 2])?, t.put(16u32)?);
    syscall::call(55, [a[0], 1, a[2], v, l, 0])?;
    narrow::<2>(a[3], v)?;
    put(a[4], 8u32)?;
    Ok(0)
}

/// Il blocco di pselect6: puntatore e misura della maschera.
fn mask_pair(t: &mut Tmp, p: u64) -> R {
    if p == 0 {
        return Ok(0);
    }
    let v: [u32; 2] = get(p)?;
    t.put(v.map(|x| x as u64))
}

fn flock64(t: &mut Tmp, a: [u64; 6], wide: bool) -> R {
    // struct flock: tipo e origine, inizio, lunghezza, processo.
    let (st, len) = if wide {
        (get::<i64>(a[2] + 4)?, get::<i64>(a[2] + 12)?)
    } else {
        let v: [i32; 2] = get(a[2] + 4)?;
        (v[0] as i64, v[1] as i64)
    };
    let h = t.put([get::<u32>(a[2])? as u64, st as u64, len as u64, 0])?;
    // 12..14 sono le forme a 64 bit di 5..7.
    let cmd = if wide && a[1] < 36 { a[1] - 7 } else { a[1] };
    syscall::call(72, [a[0], cmd, h, 0, 0, 0])?;
    if matches!(cmd, 5 | 36) {
        let v: [u64; 4] = get(h)?;
        put(a[2], v[0] as u32)?;
        if wide {
            put(a[2] + 4, [v[1] as u32, (v[1] >> 32) as u32, v[2] as u32, (v[2] >> 32) as u32, v[3] as u32])?;
        } else {
            put(a[2] + 4, [v[1] as u32, v[2] as u32, v[3] as u32])?;
        }
    }
    Ok(0)
}

fn sigevent(t: &mut Tmp, p: u64) -> R {
    if p == 0 {
        return Ok(0);
    }
    let v: [u32; 4] = get(p)?;
    t.put([v[0] as u64, v[1] as u64 | (v[2] as u64) << 32, v[3] as u64])
}

/// Le chiamate che cambiano solo numero: stessi argomenti e stesse strutture.
fn same(nr: u64) -> Option<u64> {
    const T: [(u16, u16); 129] = [
        (1, 60), (3, 0), (4, 1), (5, 2), (6, 3), (8, 85), (9, 86), (10, 87), (12, 80), (14, 133), (15, 90), (20, 39), (23, 105), (24, 102), (26, 101), (29, 34),
        (33, 21), (36, 162), (37, 62), (38, 82), (39, 83), (40, 84), (41, 32), (42, 22), (45, 12), (46, 106), (47, 104), (49, 107), (50, 108), (54, 16), (57, 109),
        (60, 95), (61, 161), (63, 33), (64, 110), (65, 111), (66, 112), (83, 88), (85, 89), (91, 11), (92, 76), (93, 77), (94, 91), (96, 140), (97, 141), (118, 74),
        (122, 63), (125, 10), (132, 121), (133, 81), (143, 73), (144, 26), (145, 19), (146, 20), (147, 124), (148, 75), (150, 149), (151, 150), (152, 151), (153, 152),
        (154, 142), (155, 143), (156, 144), (157, 145), (158, 24), (159, 146), (160, 147), (163, 25), (168, 7), (172, 157), (175, 14), (176, 127), (179, 130),
        (183, 79), (184, 125), (185, 126), (187, 40), (198, 94), (199, 102), (200, 104), (201, 107), (202, 108), (203, 113), (204, 114), (205, 115), (206, 116),
        (207, 93), (208, 117), (209, 118), (210, 119), (211, 120), (212, 92), (213, 105), (214, 106), (215, 122), (216, 123), (218, 27), (219, 28), (220, 217),
        (224, 186), (225, 187), (238, 200), (239, 40), (241, 203), (242, 204), (252, 231), (254, 213), (255, 233), (256, 232), (258, 218), (262, 225), (263, 226),
        (270, 234), (272, 221), (318, 309), (319, 281), (321, 282), (322, 283), (323, 284), (327, 289), (328, 290), (329, 291), (330, 292), (331, 293), (332, 294),
        (353, 316), (354, 317), (355, 318), (356, 319),
    ];
    const LATE: [(u16, u16); 41] = [
        (291, 253), (292, 254), (293, 255), (295, 257), (296, 258), (297, 259), (298, 260), (301, 263), (302, 264), (303, 265), (304, 266), (305, 267), (306, 268),
        (307, 269), (311, 273), (313, 275), (347, 310), (348, 311), (357, 321), (359, 41), (360, 53), (361, 49), (362, 42), (363, 50), (364, 288), (367, 51), (368, 52),
        (369, 44), (371, 45), (373, 48), (375, 324), (377, 326), (383, 332), (386, 334),
        // Le forme con il tempo a 64 bit.
        (403, 228), (406, 229), (407, 230), (408, 224), (409, 223), (410, 287), (411, 286),
    ];
    if (226..=237).contains(&nr) {
        return Some(nr - 226 + 188);
    }
    if nr >= 424 {
        return Some(nr);
    }
    let f = |t: &[(u16, u16)]| t.binary_search_by_key(&(nr as u16), |x| x.0).ok().map(|i| t[i].1 as u64);
    f(&T).or_else(|| f(&LATE))
}

fn wide(lo: u64, hi: u64) -> u64 {
    lo | hi << 32
}

fn limit_out(p: u64, t: u64) -> R {
    let v: [u64; 2] = get(t)?;
    put(p, v.map(|x| x.min(u32::MAX as u64) as u32))?;
    Ok(0)
}

fn translate(t: &mut Tmp, nr: u64, a: [u64; 6]) -> R {
    let call = |nr: u64, a: [u64; 6]| if syscall::unknown_flags(nr, &a) { Err(EINVAL) } else { syscall::call(nr, a) };
    if let Some(n) = same(nr) {
        return call(n, a);
    }
    Ok(match nr {
        13 => {
            let s = call(201, [0; 6])?;
            if a[0] != 0 {
                put(a[0], s as u32)?;
            }
            s
        }
        19 => call(8, [a[0], a[1] as i32 as i64 as u64, a[2], 0, 0, 0])?,
        27 => call(37, a)?,
        43 => {
            let o = t.out(a[0], 32)?;
            let r = call(100, [o, 0, 0, 0, 0, 0])?;
            narrow::<4>(a[0], o)?;
            r
        }
        55 | 221 => match a[1] {
            5..=7 => flock64(t, a, false)?,
            12..=14 | 36..=38 => flock64(t, a, true)?,
            _ => call(72, a)?,
        },
        75 => {
            let v: [u32; 2] = get(a[1])?;
            let v = t.put(v.map(|x| if x == u32::MAX { u64::MAX } else { x as u64 }))?;
            call(160, [a[0], v, 0, 0, 0, 0])?
        }
        76 | 191 => {
            let o = t.room(16)?;
            call(97, [a[0], o, 0, 0, 0, 0])?;
            limit_out(a[1], o)?
        }
        77 => {
            let o = t.room(144)?;
            call(98, [a[0], o, 0, 0, 0, 0])?;
            narrow::<18>(a[1], o)?;
            0
        }
        78 => {
            let o = t.out(a[0], 16)?;
            call(96, [o, 0, 0, 0, 0, 0])?;
            narrow::<2>(a[0], o)?;
            if a[1] != 0 {
                put(a[1], 0u64)?;
            }
            0
        }
        90 => {
            let v: [u32; 6] = get(a[0])?;
            call(9, v.map(|x| x as u64))?
        }
        192 => call(9, [a[0], a[1], a[2], a[3], a[4], a[5] << 12])?,
        102 => socketcall(t, a[0] as u32, a[1])?,
        104 => {
            let (v, o) = (t.times::<4>(a[1])?, t.out(a[2], 32)?);
            call(38, [a[0], v, o, 0, 0, 0])?;
            narrow::<4>(a[2], o)?;
            0
        }
        105 => {
            let o = t.room(32)?;
            call(36, [a[0], o, 0, 0, 0, 0])?;
            narrow::<4>(a[1], o)?;
            0
        }
        114 => {
            let o = t.out(a[3], 144)?;
            let r = call(61, [a[0], a[1], a[2], o, 0, 0])?;
            if r != 0 {
                narrow::<18>(a[3], o)?;
            }
            r
        }
        116 => {
            let o = t.room(112)?;
            call(99, [o, 0, 0, 0, 0, 0])?;
            let v: [u64; 14] = get(o)?;
            let mut w = [0u32; 16];
            // Oltre i 4 GiB la memoria si conta in pagine.
            for (i, x) in v[..10].iter().enumerate() {
                w[i] = if i >= 4 { x >> 12 } else { *x } as u32;
            }
            (w[10], w[13]) = (v[10] as u32, 4096);
            put(a[0], w)?;
            0
        }
        136 => call(135, a)?,
        140 => {
            let r = call(8, [a[0], wide(a[2], a[1]), a[4], 0, 0, 0])?;
            put(a[3], r)?;
            0
        }
        142 => {
            let v = t.times::<2>(a[4])?;
            call(23, [a[0], a[1], a[2], a[3], v, 0])?
        }
        161 => {
            let o = t.room(16)?;
            call(148, [a[0], o, 0, 0, 0, 0])?;
            narrow::<2>(a[1], o)?;
            0
        }
        162 | 267 => {
            let (i, n) = if nr == 162 { (0, 35) } else { (2, 230) };
            let (v, o) = (t.times::<2>(a[i])?, t.out(a[i + 1], 16)?);
            let mut b = a;
            (b[i], b[i + 1]) = (v, o);
            let r = call(n, b);
            if r == Err(EINTR) {
                narrow::<2>(a[i + 1], o)?;
            }
            r?
        }
        174 => {
            let act = if a[1] != 0 {
                let (v, m): ([u32; 3], u64) = (get(a[1])?, get(a[1] + 12)?);
                t.put([v[0] as u64, v[1] as u64, v[2] as u64, m])?
            } else {
                0
            };
            let o = t.out(a[2], 32)?;
            call(13, [a[0], act, o, a[3], 0, 0])?;
            if o != 0 {
                let v: [u64; 4] = get(o)?;
                put(a[2], [v[0] as u32, v[1] as u32, v[2] as u32, v[3] as u32, (v[3] >> 32) as u32])?;
            }
            0
        }
        177 | 421 => {
            let v = if nr == 177 { t.times::<2>(a[2])? } else { a[2] };
            let o = t.out(a[1], 128)?;
            let r = call(128, [a[0], o, v, a[3], 0, 0])?;
            if o != 0 {
                put(a[1], siginfo(&get(o)?))?;
            }
            r
        }
        178 | 335 => {
            let p = a[if nr == 178 { 2 } else { 3 }];
            let b: [u8; 128] = get(p)?;
            let mut w = [0u8; 128];
            w[..12].copy_from_slice(&b[..12]);
            w[16..28].copy_from_slice(&b[12..24]);
            let v = t.put(w)?;
            if nr == 178 { call(129, [a[0], a[1], v, 0, 0, 0])? } else { call(297, [a[0], a[1], a[2], v, 0, 0])? }
        }
        180 | 181 => call(nr - 163, [a[0], a[1], a[2], wide(a[3], a[4]), 0, 0])?,
        186 => {
            let v = if a[0] != 0 {
                let s: [u32; 3] = get(a[0])?;
                t.put(s.map(|x| x as u64))?
            } else {
                0
            };
            let o = t.out(a[1], 24)?;
            call(131, [v, o, 0, 0, 0, 0])?;
            narrow::<3>(a[1], o)?;
            0
        }
        193 => call(76, [a[0], wide(a[1], a[2]), 0, 0, 0, 0])?,
        194 => call(77, [a[0], wide(a[1], a[2]), 0, 0, 0, 0])?,
        195..=197 => {
            let o = t.room(144)?;
            call([4, 6, 5][nr as usize - 195], [a[0], o, 0, 0, 0, 0])?;
            stat64(a[1], o)?
        }
        300 => {
            let o = t.room(144)?;
            call(262, [a[0], a[1], o, a[3], 0, 0])?;
            stat64(a[2], o)?
        }
        240 => {
            // Solo queste operazioni aspettano: nelle altre il quarto argomento e' un numero.
            let v = if matches!(a[1] & 0x7F, 0 | 6 | 9 | 11 | 13) { t.times::<2>(a[3])? } else { a[3] };
            call(202, [a[0], a[1], a[2], v, a[4], a[5]])?
        }
        422 => call(202, a)?,
        243 => syscall::set_thread_area(a[0])?,
        259 => {
            let e = sigevent(t, a[1])?;
            call(222, [a[0], e, a[2], 0, 0, 0])?
        }
        260 | 325 => {
            let (v, o) = (t.times::<4>(a[2])?, t.out(a[3], 32)?);
            call(if nr == 260 { 223 } else { 286 }, [a[0], a[1], v, o, 0, 0])?;
            narrow::<4>(a[3], o)?;
            0
        }
        261 | 326 => {
            let o = t.room(32)?;
            call(if nr == 261 { 224 } else { 287 }, [a[0], o, 0, 0, 0, 0])?;
            narrow::<4>(a[1], o)?;
            0
        }
        264 | 404 => Err(EPERM)?,
        265 | 266 => {
            let o = t.out(a[1], 16)?;
            call(nr - 37, [a[0], o, 0, 0, 0, 0])?;
            narrow::<2>(a[1], o)?;
            0
        }
        268 | 269 => {
            let o = t.room(120)?;
            call(nr - 131, [a[0], o, 0, 0, 0, 0])?;
            statfs64(a[2], o)?
        }
        271 | 299 | 320 => {
            let (i, n) = [(1, 235), (2, 261), (2, 280)][match nr { 271 => 0, 299 => 1, _ => 2 }];
            let mut b = a;
            b[i] = t.times::<4>(a[i])?;
            call(n, b)?
        }
        412 => call(280, a)?,
        284 => {
            let o = t.out(a[2], 128)?;
            call(247, [a[0], a[1], o, a[3], 0, 0])?;
            if o != 0 {
                put(a[2], siginfo(&get(o)?))?;
            }
            0
        }
        308 | 413 => {
            let v = if nr == 308 { t.times::<2>(a[4])? } else { a[4] };
            let m = mask_pair(t, a[5])?;
            call(270, [a[0], a[1], a[2], a[3], v, m])?
        }
        309 | 414 => {
            let v = if nr == 309 { t.times::<2>(a[2])? } else { a[2] };
            call(271, [a[0], a[1], v, a[3], a[4], 0])?
        }
        312 => {
            let o = t.room(16)?;
            call(274, [a[0], o, o + 8, 0, 0, 0])?;
            put(a[1], get::<u64>(o)? as u32)?;
            put(a[2], 12u32)?;
            0
        }
        324 => call(285, [a[0], a[1], wide(a[2], a[3]), wide(a[4], a[5]), 0, 0])?,
        333 | 334 => call(nr - 38, [a[0], a[1], a[2], wide(a[3], a[4]), 0, 0])?,
        340 => call(302, a)?,
        337 | 417 | 345 => {
            let n = if nr == 345 { 46 } else { 47 };
            for i in 0..a[2].min(1024) {
                let p = a[1] + i * 32;
                let mut t = Tmp::new()?;
                let fl = if i > 0 { a[3] | 0x40 } else { a[3] };
                match message(&mut t, n, a[0], p, fl) {
                    Ok(k) => put(p + 28, k as u32)?,
                    Err(e) if i == 0 => Err(e)?,
                    Err(_) => return Ok(i),
                }
            }
            a[2].min(1024)
        }
        365 | 366 => sockopt(t, nr == 366, a)?,
        370 => message(t, 46, a[0], a[1], a[2])?,
        372 => message(t, 47, a[0], a[1], a[2])?,
        423 => call(148, a)?,
        _ => {
            crate::serial_log(format_args!("[linux] chiamata a 32 bit {nr} non prevista ({})", proc().name));
            Err(ENOSYS)?
        }
    })
}

/// int 0x80 da un programma a 32 bit.
pub fn dispatch(regs: &mut Regs) {
    let nr = regs.rax as u32 as u64;
    let a = [regs.rbx, regs.rcx, regs.rdx, regs.rsi, regs.rdi, regs.rbp].map(|x| x as u32 as u64);
    (regs.orig, regs.vector) = (nr, process::V_INT80);
    current().syscalls += 1;
    if current().seccomp.is_some() {
        let mut f = *regs;
        [f.rdi, f.rsi, f.rdx, f.r10, f.r8, f.r9] = a;
        if let Some(r) = crate::seccomp::check(&f, 0x4000_0003) {
            regs.rax = r;
            return;
        }
    }
    let r = match nr {
        119 | 173 => {
            if sigreturn(regs, nr == 173).is_err() {
                process::exit_group(11);
            }
            regs.vector = 0;
            return;
        }
        2 => syscall::clone(regs, 17, 0, 0, 0, 0),
        190 => syscall::clone(regs, 0x4111, 0, 0, 0, 0),
        120 => clone(regs, a),
        11 => return syscall::exec(regs, -100, a[0], a[1], a[2], 0),
        358 => return syscall::exec(regs, a[0] as i32, a[1], a[2], a[3], a[4] as u32),
        _ => Tmp::new().and_then(|mut t| translate(&mut t, nr, a)),
    };
    regs.rax = match r {
        Ok(v) => v as u32 as u64,
        Err(e) => -(e as i64) as u64,
    };
    crate::guardia::hold();
}

/// clone: qui i dati del thread sono un descrittore di segmento, non un indirizzo.
fn clone(regs: &Regs, a: [u64; 6]) -> R {
    const SETTLS: u64 = 0x8_0000;
    let d: Option<[u32; 4]> = if a[0] & SETTLS != 0 { Some(get(a[3])?) } else { None };
    let id = syscall::clone(regs, a[0] & !SETTLS, a[1], a[2], a[4], 0)?;
    if let (Some(d), Some(t)) = (d, process::by_tid(id as u32)) {
        let i = (d[0] as usize).wrapping_sub(gdt::TLS_FIRST);
        if i < 3 {
            t.tls[i] = gdt::user_desc(&d);
            // Il selettore e' lo stesso di chi lo crea: cambia solo dove punta.
            let sel = (gdt::TLS_FIRST + i) as u16;
            if t.sel[3] >> 3 == sel {
                t.gs_base = d[1] as u64;
            }
            if t.sel[2] >> 3 == sel {
                t.fs_base = d[1] as u64;
            }
        }
    }
    Ok(id)
}

/// La pagina sopra lo stack: int 0x80 e ret; a 16 rt_sigreturn; a 32 pop eax e sigreturn.
pub const CODE: [u8; 40] = [
    0xCD, 0x80, 0xC3, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, //
    0xB8, 173, 0, 0, 0, 0xCD, 0x80, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, //
    0x58, 0xB8, 119, 0, 0, 0, 0xCD, 0x80,
];
const SA_RESTORER: u64 = 0x0400_0000;

// Misure delle cornici dei segnali.
const SC: usize = 22; // numeri di sigcontext
const RT_INFO: u64 = 16;
const RT_UC: u64 = RT_INFO + 128;
const RT_SC: u64 = RT_UC + 20;
const RT_END: u64 = RT_SC + SC as u64 * 4 + 8;

fn context(regs: &Regs, t: &Thread, fp: u64) -> [u32; SC] {
    let s = process::selectors();
    let mask = t.saved_mask.unwrap_or(t.sigmask);
    [
        s[3] as u64, s[2] as u64, s[1] as u64, s[0] as u64, regs.rdi, regs.rsi, regs.rbp, regs.rsp, regs.rbx, regs.rdx, regs.rcx, regs.rax,
        t.sig.trap.0, t.sig.trap.1, regs.rip, regs.cs, regs.rflags, regs.rsp, regs.ss, fp, mask, t.sig.trap.2,
    ]
    .map(|x| x as u32)
}

/// Prepara la chiamata al gestore di un segnale.
pub fn setup_frame(regs: &mut Regs, t: &mut Thread, si: &SigInfo, act: &Action) -> Result<(), i32> {
    let mut sp = regs.rsp as u32 as u64;
    let on = signal::on_altstack(t, sp);
    if act.flags & SA_ONSTACK != 0 && t.altstack.2 & 2 == 0 && !on {
        sp = t.altstack.0 + t.altstack.1;
    }
    let size = signal::fpu_size();
    // Prima dello stato completo ci sono 112 byte nel formato piu' vecchio.
    let fx = (sp - (size as u64 + 4)) & !63;
    signal::fpu_out(fx, size)?;
    let fp = fx - 112;
    let mut old = [0u32; 28];
    old[0] = 0xFFFF_037F;
    old[1] = 0xFFFF_0000;
    old[2] = 0xFFFF_FFFF;
    put(fp, old)?;
    let mask = t.saved_mask.unwrap_or(t.sigmask);
    let c = context(regs, t, fp);
    let info = act.flags & SA_SIGINFO != 0;
    let back = if act.flags & SA_RESTORER != 0 { act.restorer as u32 } else { mm::STACK32 as u32 + if info { 16 } else { 32 } };
    let len = if info { RT_END } else { 8 + SC as u64 * 4 + 4 };
    // All'ingresso del gestore lo stack e' allineato come dopo una chiamata.
    let frame = ((fp - len + 4) & !15) - 4;
    if info {
        put(frame, [back, si.signo as u32, (frame + RT_INFO) as u32, (frame + RT_UC) as u32])?;
        put(frame + RT_INFO, siginfo(&si.encode()))?;
        let st = if t.altstack.2 & 2 != 0 { 2 } else { on as u32 };
        put(frame + RT_UC, [0, 0, t.altstack.0 as u32, st, t.altstack.1 as u32])?;
        put(frame + RT_SC, c)?;
        put(frame + RT_SC + SC as u64 * 4, mask)?;
        (regs.rdx, regs.rcx) = (frame + RT_INFO, frame + RT_UC);
    } else {
        put(frame, [back, si.signo as u32])?;
        put(frame + 8, c)?;
        put(frame + 8 + SC as u64 * 4, (mask >> 32) as u32)?;
        (regs.rdx, regs.rcx) = (0, 0);
    }
    (regs.rsp, regs.rip, regs.rax) = (frame, act.handler, si.signo as u64);
    regs.rflags &= !(0x100 | 0x400 | 0x1_0000);
    (regs.cs, regs.ss) = (gdt::USER32_CS as u64, gdt::USER_DS as u64);
    Ok(())
}

/// Ritorno da un gestore: la cornice con le informazioni (rt) o quella piu' vecchia.
fn sigreturn(regs: &mut Regs, rt: bool) -> Result<(), i32> {
    let sp = regs.rsp as u32 as u64;
    // Dallo stack sono gia' usciti l'indirizzo di ritorno e, nella forma vecchia, il numero del segnale.
    let sc = if rt { sp - 4 + RT_SC } else { sp };
    let c: [u32; SC] = get(sc)?;
    let mask = if rt { get(sc + SC as u64 * 4)? } else { c[20] as u64 | (get::<u32>(sc + SC as u64 * 4)? as u64) << 32 };
    let st: [u32; 3] = if rt { get(sc - 12)? } else { [0, 0, 0] };
    let v = c.map(|x| x as u64);
    [regs.rdi, regs.rsi, regs.rbp] = [v[4], v[5], v[6]];
    [regs.rbx, regs.rdx, regs.rcx, regs.rax] = [v[8], v[9], v[10], v[11] as u32 as i32 as i64 as u64];
    (regs.rip, regs.rsp) = (v[14], v[17]);
    regs.rflags = v[16] & 0x24_4DD5 | 0x202;
    (regs.cs, regs.ss) = (gdt::USER32_CS as u64, gdt::USER_DS as u64);
    if v[19] != 0 {
        signal::fpu_in(v[19] + 112)?;
    }
    let t = current();
    t.sigmask = mask & !(1 << 8 | 1 << 18);
    t.saved_mask = None;
    if rt && !signal::on_altstack(t, regs.rsp) {
        t.altstack = (st[0] as u64, st[2] as u64, st[1] & 2);
    }
    Ok(())
}
