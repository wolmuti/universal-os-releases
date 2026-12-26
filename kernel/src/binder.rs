//! Binder: la comunicazione tra i processi di Android (/dev/binder, /dev/hwbinder, /dev/vndbinder).
//!
//! Protocollo 8, a 64 bit, scritto da noi seguendo l'interfaccia pubblica <linux/android/binder.h>.
//! Ogni processo che apre il dispositivo mappa una zona in sola lettura: i messaggi per lui
//! finiscono li', copiati una volta sola. Tutto e' protetto dal blocco grande del kernel.

use crate::errno::*;
use crate::file::{self, File};
use crate::fs::Node as FsNode;
use crate::mm::{self, get, put};
use crate::process::{self, NO_DEADLINE, WaitQueue, Wake};
use crate::smp::Bkl;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

const MAX_AREA: u64 = 4 << 20;
const TF_ONE_WAY: u32 = 1;
const TF_ACCEPT_FDS: u32 = 0x10;
const F_SECCTX: u32 = 0x1000;

const T_BINDER: u32 = 0x7362_2A85;
const T_WEAK_BINDER: u32 = 0x7762_2A85;
const T_HANDLE: u32 = 0x7368_2A85;
const T_WEAK_HANDLE: u32 = 0x7768_2A85;
const T_FD: u32 = 0x6664_2A85;
const T_FDA: u32 = 0x6664_6185;
const T_PTR: u32 = 0x7074_2A85;

const BR_TRANSACTION: u32 = 0x8040_7202;
const BR_TRANSACTION_SEC: u32 = 0x8048_7202;
const BR_REPLY: u32 = 0x8040_7203;
const BR_DEAD_REPLY: u32 = 0x7205;
const BR_COMPLETE: u32 = 0x7206;
const BR_INCREFS: u32 = 0x8010_7207;
const BR_ACQUIRE: u32 = 0x8010_7208;
const BR_RELEASE: u32 = 0x8010_7209;
const BR_DECREFS: u32 = 0x8010_720A;
const BR_NOOP: u32 = 0x720C;
const BR_SPAWN_LOOPER: u32 = 0x720D;
const BR_DEAD_BINDER: u32 = 0x8008_720F;
const BR_CLEAR_DEATH_DONE: u32 = 0x8008_7210;
const BR_FAILED_REPLY: u32 = 0x7211;

/// Oggetto offerto da un processo agli altri.
struct Obj {
    owner: Weak<Proc>,
    ptr: u64,
    cookie: u64,
    flags: u32,
    /// Riferimenti forti e deboli tenuti dagli altri processi o da messaggi in viaggio.
    strong: Bkl<u32>,
    weak: Bkl<u32>,
    /// Quello che il proprietario sa gia', e le conferme che ancora deve dare.
    told: Bkl<(bool, bool)>,
    pending: Bkl<(bool, bool)>,
    queued: Bkl<bool>,
    /// I messaggi senza risposta verso un oggetto passano uno alla volta.
    busy: Bkl<bool>,
    waiting: Bkl<VecDeque<Arc<Msg>>>,
}

struct Ref {
    obj: Arc<Obj>,
    strong: u32,
    weak: u32,
    death: Option<u64>,
}

struct Buf {
    size: u64,
    /// Oggetti del destinatario tenuti vivi finche' il messaggio non viene liberato.
    held: Vec<Arc<Obj>>,
    handles: Vec<(u32, bool)>,
    /// Descrittori da installare quando il messaggio viene letto: posizione, file, fa parte di un vettore.
    fds: Vec<(u64, Arc<File>, bool)>,
    /// Descrittori di vettori gia' installati: si chiudono insieme al messaggio.
    close: Vec<i32>,
    target: Option<Arc<Obj>>,
    one_way: bool,
    /// Il programma l'ha ricevuto: solo allora lo puo' liberare.
    given: bool,
}

struct Msg {
    from: Option<(Weak<Proc>, u32)>,
    from_parent: Option<Arc<Msg>>,
    to_parent: Bkl<Option<Arc<Msg>>>,
    to: Weak<Proc>,
    to_tid: Bkl<u32>,
    reply: bool,
    code: u32,
    flags: u32,
    pid: u32,
    uid: u32,
    off: u64,
    data: u64,
    offsets: u64,
    offsets_at: u64,
    secctx: Option<u64>,
    /// La risposta (o l'errore) e' gia' stata mandata.
    done: Bkl<bool>,
}

#[derive(Clone)]
enum Work {
    Msg(Arc<Msg>),
    Complete,
    Error(u32),
    Obj(Arc<Obj>),
    Dead(u64),
    ClearDone(u64),
}

#[derive(Default)]
struct Thread {
    todo: VecDeque<Work>,
    stack: Option<Arc<Msg>>,
    looper: bool,
    /// Thread avviato su nostra richiesta.
    asked: bool,
    waiting: bool,
    /// Deve tornare al programma anche senza lavori: qualcuno ha chiuso il dispositivo.
    leave: bool,
    /// Ultimi comandi e ultime risposte, per capire un errore (solo con android::TRACE).
    past: VecDeque<(u32, u64)>,
}

impl Thread {
    fn note(&mut self, c: u32, v: u64) {
        if crate::android::TRACE {
            if self.past.len() >= 40 {
                self.past.pop_front();
            }
            self.past.push_back((c, v));
        }
    }
}

struct State {
    base: u64,
    size: u64,
    area: Option<Arc<FsNode>>,
    bufs: BTreeMap<u64, Buf>,
    objs: BTreeMap<u64, Arc<Obj>>,
    refs: BTreeMap<u32, Ref>,
    threads: BTreeMap<u32, Thread>,
    todo: VecDeque<Work>,
    max: u32,
    requested: u32,
    started: u32,
    delivered: Vec<u64>,
    clearing: Vec<u64>,
    dead: bool,
}

pub struct Proc {
    id: u64,
    ctx: usize,
    pid: u32,
    s: Bkl<State>,
    pub q: WaitQueue,
}

static ALL: Bkl<BTreeMap<u64, Weak<Proc>>> = Bkl::new(BTreeMap::new());
/// Il gestore dei servizi di ognuno dei tre dispositivi.
static MANAGER: Bkl<[Option<Arc<Obj>>; 3]> = Bkl::new([None, None, None]);

pub fn open(ctx: u8) -> Arc<Proc> {
    static N: AtomicU64 = AtomicU64::new(1);
    let p = Arc::new(Proc {
        id: N.fetch_add(1, Ordering::Relaxed),
        ctx: ctx as usize,
        pid: process::cur_proc().pid,
        s: Bkl::new(State {
            base: 0,
            size: 0,
            area: None,
            bufs: BTreeMap::new(),
            objs: BTreeMap::new(),
            refs: BTreeMap::new(),
            threads: BTreeMap::new(),
            todo: VecDeque::new(),
            max: 0,
            requested: 0,
            started: 0,
            delivered: Vec::new(),
            clearing: Vec::new(),
            dead: false,
        }),
        q: WaitQueue::new(),
    });
    ALL.g().insert(p.id, Arc::downgrade(&p));
    p
}

fn align(v: u64) -> u64 {
    (v + 7) & !7
}
fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

impl Obj {
    fn new(p: &Arc<Proc>, ptr: u64, cookie: u64, flags: u32) -> Arc<Obj> {
        Arc::new(Obj {
            owner: Arc::downgrade(p),
            ptr,
            cookie,
            flags,
            strong: Bkl::new(0),
            weak: Bkl::new(0),
            told: Bkl::new((false, false)),
            pending: Bkl::new((false, false)),
            queued: Bkl::new(false),
            busy: Bkl::new(false),
            waiting: Bkl::new(VecDeque::new()),
        })
    }
    fn wanted(&self) -> (bool, bool) {
        let s = *self.strong.g() > 0 || self.pending.g().0;
        (s, s || *self.weak.g() > 0 || self.pending.g().1)
    }
    /// Se il proprietario va avvisato, mette l'avviso in coda (al thread indicato o al processo).
    fn sync(self: &Arc<Self>, tid: Option<u32>) {
        if *self.queued.g() || self.wanted() == *self.told.g() {
            return;
        }
        let Some(p) = self.owner.upgrade() else { return };
        // Il gestore dei servizi non ha un oggetto vero da tenere vivo.
        if p.s.g().dead || self.ptr == 0 {
            return;
        }
        *self.queued.g() = true;
        match tid {
            Some(t) => p.thread(t).todo.push_back(Work::Obj(self.clone())),
            None => p.s.g().todo.push_back(Work::Obj(self.clone())),
        }
        p.q.wake_all();
    }
    fn hold(self: &Arc<Self>, tid: Option<u32>) {
        *self.strong.g() += 1;
        self.sync(tid);
    }
    fn release(self: &Arc<Self>) {
        *self.strong.g() -= 1;
        self.sync(None);
    }
}

impl Proc {
    #[allow(clippy::mut_from_ref)]
    fn thread(&self, tid: u32) -> &mut Thread {
        self.s.g().threads.entry(tid).or_default()
    }

    /// Riferimento a un oggetto di un altro processo: lo crea o ne aumenta il conto.
    fn add_ref(&self, o: &Arc<Obj>, strong: bool, tid: Option<u32>) -> u32 {
        let s = self.s.g();
        let manager = MANAGER.g()[self.ctx].as_ref().is_some_and(|m| Arc::ptr_eq(m, o));
        let h = s.refs.iter().find(|r| Arc::ptr_eq(&r.1.obj, o)).map(|r| *r.0).unwrap_or_else(|| {
            let mut h = if manager { 0 } else { 1 };
            while s.refs.contains_key(&h) {
                h += 1;
            }
            *o.weak.g() += 1;
            s.refs.insert(h, Ref { obj: o.clone(), strong: 0, weak: 0, death: None });
            h
        });
        let r = s.refs.get_mut(&h).unwrap();
        if strong {
            r.strong += 1;
            if r.strong == 1 {
                *o.strong.g() += 1;
            }
        } else {
            r.weak += 1;
        }
        o.sync(tid);
        h
    }

    fn drop_ref(&self, h: u32, strong: bool) {
        let s = self.s.g();
        let Some(r) = s.refs.get_mut(&h) else { return };
        let o = r.obj.clone();
        if strong {
            if r.strong == 0 {
                return;
            }
            r.strong -= 1;
            if r.strong == 0 {
                *o.strong.g() -= 1;
            }
        } else {
            r.weak = r.weak.saturating_sub(1);
        }
        if r.strong == 0 && r.weak == 0 {
            s.refs.remove(&h);
            *o.weak.g() -= 1;
        }
        o.sync(None);
    }

    fn alloc(&self, size: u64) -> Option<u64> {
        let s = self.s.g();
        let mut at = 0;
        for (o, b) in &s.bufs {
            if o - at >= size {
                break;
            }
            at = o + b.size;
        }
        (at + size <= s.size).then_some(at)
    }

    /// Libera un messaggio e tutto cio' che teneva vivo.
    fn free(&self, off: u64) {
        let Some(b) = self.s.g().bufs.remove(&off) else { return };
        for o in b.held {
            o.release();
        }
        for (h, strong) in b.handles {
            self.drop_ref(h, strong);
        }
        for fd in b.close {
            let _ = file::close(fd);
        }
        if let Some(o) = b.target {
            if b.one_way {
                match o.waiting.g().pop_front() {
                    Some(m) => {
                        self.s.g().todo.push_back(Work::Msg(m));
                        self.q.wake_all();
                    }
                    None => *o.busy.g() = false,
                }
            }
            o.release();
        }
    }

    /// Il thread puo' prendere i lavori rivolti a tutto il processo?
    fn idle(t: &Thread) -> bool {
        t.stack.is_none() && t.todo.is_empty() && t.looper
    }

    pub fn poll(&self, w: Option<(usize, u64)>) -> u32 {
        if let Some(w) = w {
            self.q.add(w);
        }
        let t = self.thread(process::current().tid);
        if !t.todo.is_empty() || Self::idle(t) && !self.s.g().todo.is_empty() { 1 } else { 0 }
    }

    pub fn mmap(&self, len: u64) -> Result<Arc<FsNode>, i32> {
        let s = self.s.g();
        if s.area.is_some() {
            return Err(EBUSY);
        }
        let n = FsNode::anon("/dev/binder");
        n.truncate(len.min(MAX_AREA));
        s.area = Some(n.clone());
        s.size = len.min(MAX_AREA);
        Ok(n)
    }
    pub fn mapped(&self, at: u64) {
        self.s.g().base = at;
    }

    // ---------------- dal programma ----------------

    fn command(self: &Arc<Self>, tid: u32, p: &mut u64, end: u64) -> Result<(), i32> {
        let cmd: u32 = get(*p)?;
        let n = (cmd >> 16 & 0x3FFF) as u64;
        let a = *p + 4;
        if a + n > end {
            return Err(EINVAL);
        }
        *p = a + n;
        let s = self.s.g();
        if cmd & 0xFF > 9 || cmd & 0xFF < 3 {
            self.thread(tid).note(cmd & 0xFFFF, get::<u64>(a).unwrap_or(0));
        }
        match cmd & 0xFFFF {
            0x6300 | 0x6301 | 0x6311 | 0x6312 => {
                let mut d = [0u8; 64];
                mm::copy_in(&mut d, a)?;
                let extra: u64 = if cmd & 0xFF >= 0x11 { get(a + 64)? } else { 0 };
                let reply = matches!(cmd & 0xFF, 1 | 0x12);
                if let Err(e) = self.send(tid, &d, extra, reply) {
                    self.thread(tid).todo.push_back(Work::Error(e));
                }
            }
            0x6303 => {
                let off = get::<u64>(a)?.wrapping_sub(s.base);
                if s.bufs.get(&off).is_some_and(|b| b.given) {
                    self.free(off);
                }
            }
            c @ (0x6304 | 0x6305) => {
                let h: u32 = get(a)?;
                let strong = c == 0x6305;
                let o = if h == 0 { MANAGER.g()[self.ctx].clone() } else { s.refs.get(&h).map(|r| r.obj.clone()) };
                if let Some(o) = o {
                    if !o.owner.upgrade().is_some_and(|x| Arc::ptr_eq(&x, self)) {
                        self.add_ref(&o, strong, None);
                    }
                }
            }
            c @ (0x6306 | 0x6307) => self.drop_ref(get(a)?, c == 0x6306),
            c @ (0x6308 | 0x6309) => {
                if let Some(o) = s.objs.get(&get::<u64>(a)?).cloned() {
                    let g = o.pending.g();
                    if c == 0x6309 { g.0 = false } else { g.1 = false }
                    o.sync(Some(tid));
                }
            }
            0x630B => {
                let t = self.thread(tid);
                (t.looper, t.asked) = (true, true);
                s.requested = s.requested.saturating_sub(1);
                s.started += 1;
            }
            0x630C => self.thread(tid).looper = true,
            0x630D => self.thread(tid).looper = false,
            0x630E => {
                let (h, cookie): (u32, u64) = (get(a)?, get(a + 4)?);
                if let Some(r) = s.refs.get_mut(&h) {
                    if r.death.is_none() {
                        r.death = Some(cookie);
                        if r.obj.owner.upgrade().is_none_or(|o| o.s.g().dead) {
                            s.todo.push_back(Work::Dead(cookie));
                            self.q.wake_all();
                        }
                    }
                }
            }
            0x630F => {
                let (h, cookie): (u32, u64) = (get(a)?, get(a + 4)?);
                if let Some(r) = s.refs.get_mut(&h) {
                    if r.death == Some(cookie) {
                        r.death = None;
                        // Se l'avviso e' gia' partito, prima si aspetta che il programma lo confermi.
                        if s.delivered.contains(&cookie) {
                            s.clearing.push(cookie);
                        } else {
                            s.todo.retain(|w| !matches!(w, Work::Dead(c) if *c == cookie));
                            self.thread(tid).todo.push_back(Work::ClearDone(cookie));
                        }
                    }
                }
            }
            0x6310 => {
                let cookie: u64 = get(a)?;
                s.delivered.retain(|c| *c != cookie);
                if let Some(i) = s.clearing.iter().position(|c| *c == cookie) {
                    s.clearing.swap_remove(i);
                    self.thread(tid).todo.push_back(Work::ClearDone(cookie));
                }
            }
            _ => return Err(EINVAL),
        }
        Ok(())
    }

    /// Manda un messaggio o una risposta. L'errore e' quello da dare al thread che manda.
    fn send(self: &Arc<Self>, tid: u32, d: &[u8; 64], extra: u64, reply: bool) -> Result<(), u32> {
        let me = self.thread(tid);
        let (code, flags) = (u32_at(d, 16), u32_at(d, 20));
        let (data, noff, pdata, poff) = (u64_at(d, 32), u64_at(d, 40), u64_at(d, 48), u64_at(d, 56));
        let one_way = !reply && flags & TF_ONE_WAY != 0;
        let mut target = None;
        let mut to_tid = 0;
        let mut request = None;
        let to = if reply {
            let r = me.stack.clone().filter(|m| *m.to_tid.g() == tid && m.to.upgrade().is_some_and(|x| Arc::ptr_eq(&x, self))).ok_or(BR_FAILED_REPLY)?;
            me.stack = r.to_parent.g().take();
            let dest = r.from.as_ref().and_then(|(p, t)| Some((p.upgrade()?, *t))).filter(|(p, _)| !p.s.g().dead);
            let Some((p, t)) = dest else {
                // Chi aveva chiesto non c'e' piu': non risponderanno neanche le nostre richieste
                // fatte a lui prima di questa, lungo la stessa catena.
                let mut m = r.from_parent.clone();
                while let Some(x) = m {
                    if x.to.upgrade().is_none_or(|p| p.s.g().dead) {
                        fail(&x, BR_DEAD_REPLY);
                    }
                    m = x.from_parent.clone();
                }
                return Err(BR_DEAD_REPLY);
            };
            // Chi aveva chiesto non aspetta piu'.
            if !p.s.g().threads.get(&t).and_then(|x| x.stack.as_ref()).is_some_and(|x| Arc::ptr_eq(x, &r)) {
                return Err(BR_DEAD_REPLY);
            }
            to_tid = t;
            request = Some(r);
            p
        } else {
            let h = u32_at(d, 0);
            let o = if h == 0 {
                MANAGER.g()[self.ctx].clone().ok_or(BR_DEAD_REPLY)?
            } else {
                self.s.g().refs.get(&h).filter(|r| r.strong > 0).map(|r| r.obj.clone()).ok_or(BR_FAILED_REPLY)?
            };
            let p = o.owner.upgrade().filter(|p| !p.s.g().dead).ok_or(BR_DEAD_REPLY)?;
            if Arc::ptr_eq(&p, self) && h == 0 {
                return Err(BR_FAILED_REPLY);
            }
            if !one_way {
                // Se il destinatario sta gia' aspettando noi piu' in su nella catena, risponde quel thread.
                let mut m = me.stack.clone();
                while let Some(x) = m {
                    if let Some((q, t)) = &x.from {
                        if q.upgrade().is_some_and(|q| Arc::ptr_eq(&q, &p)) {
                            to_tid = *t;
                            break;
                        }
                    }
                    m = x.from_parent.clone();
                }
            }
            target = Some(o);
            p
        };
        // Da qui in poi un errore in una risposta va detto anche a chi aspetta.
        let r = self.deliver(tid, &to, to_tid, target, request.clone(), (code, flags, data, noff, pdata, poff, extra), one_way);
        if let (Err(_), Some(q)) = (&r, &request) {
            fail(q, BR_FAILED_REPLY);
        }
        r
    }

    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    fn deliver(self: &Arc<Self>, tid: u32, to: &Arc<Proc>, to_tid: u32, target: Option<Arc<Obj>>, request: Option<Arc<Msg>>, (code, flags, data, noff, pdata, poff, extra): (u32, u32, u64, u64, u64, u64, u64), one_way: bool) -> Result<(), u32> {
        const BAD: u32 = BR_FAILED_REPLY;
        let reply = request.is_some();
        let sec = target.as_ref().is_some_and(|o| o.flags & F_SECCTX != 0);
        let ctx: &[u8] = b"u:r:su:s0\0";
        if noff & 7 != 0 || data > MAX_AREA || noff > MAX_AREA || extra > MAX_AREA || extra & 7 != 0 {
            return Err(BAD);
        }
        let (oat, xat) = (align(data), align(data) + noff);
        let sat = xat + extra;
        let size = (sat + if sec { align(ctx.len() as u64) } else { 0 }).max(8);
        // I messaggi senza risposta non possono occupare piu' di meta' dello spazio.
        let used: u64 = to.s.g().bufs.values().filter(|b| b.one_way).map(|b| b.size).sum();
        if one_way && used + size > to.s.g().size / 2 {
            return Err(BAD);
        }
        let at = to.alloc(size).ok_or(BAD)?;
        let base = to.s.g().base;
        let area = to.s.g().area.clone().ok_or(BAD)?;
        let mut v = alloc::vec![0u8; size as usize];
        mm::copy_in(&mut v[..data as usize], pdata).map_err(|_| BAD)?;
        mm::copy_in(&mut v[oat as usize..xat as usize], poff).map_err(|_| BAD)?;
        if sec {
            v[sat as usize..sat as usize + ctx.len()].copy_from_slice(ctx);
        }
        let mut b = Buf { size, held: Vec::new(), handles: Vec::new(), fds: Vec::new(), close: Vec::new(), target: None, one_way, given: false };
        let accept = match &request {
            Some(q) => q.flags & TF_ACCEPT_FDS != 0,
            None => target.as_ref().is_some_and(|o| o.flags & 0x100 != 0 || o.ptr == 0),
        };
        let r = self.translate(tid, to, &mut v, &mut b, (data, noff, oat, xat, sat), base + at, accept);
        if r.is_err() || area.write_at(at, &v).is_err() {
            b.held.drain(..).for_each(|o| o.release());
            b.handles.drain(..).for_each(|(h, s)| to.drop_ref(h, s));
            return Err(BAD);
        }
        if let Some(o) = &target {
            o.hold(None);
            b.target = Some(o.clone());
        }
        to.s.g().bufs.insert(at, b);
        let me = self.thread(tid);
        let m = Arc::new(Msg {
            from: (!reply && !one_way).then(|| (Arc::downgrade(self), tid)),
            from_parent: if reply || one_way { None } else { me.stack.clone() },
            to_parent: Bkl::new(None),
            to: Arc::downgrade(to),
            to_tid: Bkl::new(to_tid),
            reply,
            code,
            flags,
            pid: if one_way { 0 } else { self.pid },
            uid: process::proc().uid,
            off: at,
            data,
            offsets: noff,
            offsets_at: oat,
            secctx: sec.then_some(sat),
            done: Bkl::new(false),
        });
        me.todo.push_back(Work::Complete);
        if let Some(q) = request {
            *q.done.g() = true;
            let t = to.thread(to_tid);
            t.stack = q.from_parent.clone();
            t.todo.push_back(Work::Msg(m));
        } else {
            if !one_way {
                me.stack = Some(m.clone());
            }
            let o = target.unwrap();
            if one_way && *o.busy.g() {
                o.waiting.g().push_back(m);
                return Ok(());
            }
            if one_way {
                *o.busy.g() = true;
            }
            if to_tid != 0 { to.thread(to_tid).todo.push_back(Work::Msg(m)) } else { to.s.g().todo.push_back(Work::Msg(m)) }
        }
        to.q.wake_all();
        Ok(())
    }

    /// Traduce oggetti, riferimenti, descrittori e zone di memoria dal mittente al destinatario.
    #[allow(clippy::too_many_arguments)]
    fn translate(self: &Arc<Self>, tid: u32, to: &Arc<Proc>, v: &mut [u8], b: &mut Buf, (data, noff, oat, xat, sat): (u64, u64, u64, u64, u64), base: u64, accept: bool) -> Result<(), i32> {
        let mut min = 0;
        let mut next = xat;
        // Zone gia' copiate: numero d'ordine dell'oggetto, inizio e lunghezza nel messaggio.
        let mut zones: BTreeMap<u64, (u64, u64)> = BTreeMap::new();
        for i in 0..noff / 8 {
            let o = u64_at(v, (oat + i * 8) as usize);
            if o & 3 != 0 || o < min || o.checked_add(24).is_none_or(|e| e > data) {
                return Err(EINVAL);
            }
            let k = o as usize;
            let ty = u32_at(v, k);
            let len = match ty {
                T_PTR => 40,
                T_FDA => 32,
                _ => 24,
            };
            if o + len > data {
                return Err(EINVAL);
            }
            min = o + len;
            match ty {
                T_BINDER | T_WEAK_BINDER => {
                    let strong = ty == T_BINDER;
                    let (flags, ptr, cookie) = (u32_at(v, k + 4), u64_at(v, k + 8), u64_at(v, k + 16));
                    let obj = self.s.g().objs.entry(ptr).or_insert_with(|| Obj::new(self, ptr, cookie, flags)).clone();
                    if obj.cookie != cookie {
                        return Err(EINVAL);
                    }
                    if Arc::ptr_eq(to, self) {
                        return Err(EINVAL);
                    }
                    let h = to.add_ref(&obj, strong, Some(tid));
                    b.handles.push((h, strong));
                    v[k..k + 4].copy_from_slice(&(if strong { T_HANDLE } else { T_WEAK_HANDLE }).to_le_bytes());
                    v[k + 8..k + 16].copy_from_slice(&(h as u64).to_le_bytes());
                    v[k + 16..k + 24].fill(0);
                }
                T_HANDLE | T_WEAK_HANDLE => {
                    let strong = ty == T_HANDLE;
                    let h = u32_at(v, k + 8);
                    let obj = self.s.g().refs.get(&h).filter(|r| !strong || r.strong > 0).map(|r| r.obj.clone()).ok_or(EINVAL)?;
                    if obj.owner.upgrade().is_some_and(|p| Arc::ptr_eq(&p, to)) {
                        // Torna a casa: il destinatario riceve il suo oggetto.
                        obj.hold(None);
                        b.held.push(obj.clone());
                        v[k..k + 4].copy_from_slice(&(if strong { T_BINDER } else { T_WEAK_BINDER }).to_le_bytes());
                        v[k + 8..k + 16].copy_from_slice(&obj.ptr.to_le_bytes());
                        v[k + 16..k + 24].copy_from_slice(&obj.cookie.to_le_bytes());
                    } else {
                        let h = to.add_ref(&obj, strong, None);
                        b.handles.push((h, strong));
                        v[k + 8..k + 16].copy_from_slice(&(h as u64).to_le_bytes());
                        v[k + 16..k + 24].fill(0);
                    }
                }
                T_FD => {
                    if !accept {
                        return Err(EPERM);
                    }
                    b.fds.push((o + 8, file::get(u32_at(v, k + 8) as i32)?, false));
                }
                T_PTR => {
                    let (fl, p, n) = (u32_at(v, k + 4), u64_at(v, k + 8), u64_at(v, k + 16));
                    if n > sat - next {
                        return Err(EINVAL);
                    }
                    mm::copy_in(&mut v[next as usize..(next + n) as usize], p)?;
                    v[k + 8..k + 16].copy_from_slice(&(base + next).to_le_bytes());
                    zones.insert(i, (next, n));
                    if fl & 1 != 0 {
                        // La zona che contiene il puntatore a questa va corretta.
                        let (pi, po) = (u64_at(v, k + 24), u64_at(v, k + 32));
                        let &(z, zn) = zones.get(&pi).filter(|_| pi < i).ok_or(EINVAL)?;
                        if po.checked_add(8).is_none_or(|e| e > zn) {
                            return Err(EINVAL);
                        }
                        let q = (z + po) as usize;
                        v[q..q + 8].copy_from_slice(&(base + next).to_le_bytes());
                    }
                    next = align(next + n).min(sat);
                }
                T_FDA => {
                    if !accept {
                        return Err(EPERM);
                    }
                    let (n, pi, po) = (u64_at(v, k + 8), u64_at(v, k + 16), u64_at(v, k + 24));
                    let &(z, zn) = zones.get(&pi).ok_or(EINVAL)?;
                    if n > 1024 || po & 3 != 0 || po.checked_add(n * 4).is_none_or(|e| e > zn) {
                        return Err(EINVAL);
                    }
                    for j in 0..n {
                        let q = z + po + j * 4;
                        b.fds.push((q, file::get(u32_at(v, q as usize) as i32)?, true));
                    }
                }
                _ => return Err(EINVAL),
            }
        }
        Ok(())
    }

    // ---------------- verso il programma ----------------

    /// Un lavoro pronto per questo thread; `any`: anche di quelli rivolti a tutto il processo.
    fn next(&self, tid: u32, any: bool) -> Option<Work> {
        self.thread(tid).todo.pop_front().or_else(|| if any { self.s.g().todo.pop_front() } else { None })
    }

    /// Scrive le risposte in [p, end). Finisce dopo il primo messaggio, come su Linux.
    fn answers(self: &Arc<Self>, tid: u32, p: &mut u64, end: u64) -> Result<(), i32> {
        // Si decide una volta sola: chi legge l'esito di un proprio invio non deve ricevere
        // nella stessa lettura una richiesta nuova, che eseguirebbe a meta' dell'invio seguente.
        let any = Self::idle(self.thread(tid));
        while end - *p >= 80 {
            let Some(w) = self.next(tid, any) else { break };
            let s = self.s.g();
            self.thread(tid).note(0x10000 + match &w { Work::Complete => 1, Work::Error(e) => *e, Work::Obj(_) => 3, Work::Dead(_) => 4, Work::ClearDone(_) => 5, Work::Msg(m) => 6 + m.reply as u32 }, if let Work::Msg(m) = &w { (m.code as u64) << 32 | m.flags as u64 } else { 0 });
            match w {
                Work::Complete => {
                    put(*p, BR_COMPLETE)?;
                    *p += 4;
                }
                Work::Error(e) => {
                    put(*p, e)?;
                    *p += 4;
                }
                Work::Obj(o) => {
                    *o.queued.g() = false;
                    let (told, want) = (*o.told.g(), o.wanted());
                    let mut say = |c: u32| -> Result<(), i32> {
                        put(*p, c)?;
                        put(*p + 4, o.ptr)?;
                        put(*p + 12, o.cookie)?;
                        *p += 20;
                        Ok(())
                    };
                    if want.1 && !told.1 {
                        o.pending.g().1 = true;
                        say(BR_INCREFS)?;
                    }
                    if want.0 && !told.0 {
                        o.pending.g().0 = true;
                        say(BR_ACQUIRE)?;
                    }
                    if !want.0 && told.0 {
                        say(BR_RELEASE)?;
                    }
                    if !want.1 && told.1 {
                        say(BR_DECREFS)?;
                        s.objs.remove(&o.ptr);
                    }
                    *o.told.g() = want;
                }
                Work::Dead(c) | Work::ClearDone(c) => {
                    let dead = matches!(w, Work::Dead(_));
                    if dead {
                        s.delivered.push(c);
                    }
                    put(*p, if dead { BR_DEAD_BINDER } else { BR_CLEAR_DEATH_DONE })?;
                    put(*p + 4, c)?;
                    *p += 12;
                    // Un avviso di morte fa partire altre richieste: dietro non ci deve essere niente,
                    // altrimenti il programma le mescola con quello che ha gia' letto.
                    if dead {
                        break;
                    }
                }
                Work::Msg(m) => {
                    let area = s.area.clone().ok_or(EINVAL)?;
                    let Some(b) = s.bufs.get_mut(&m.off) else { continue };
                    b.given = true;
                    for (o, f, array) in core::mem::take(&mut b.fds) {
                        let fd = file::install(f, true, 0)?;
                        let _ = area.write_at(m.off + o, &(fd as u32).to_le_bytes());
                        if array {
                            b.close.push(fd);
                        }
                    }
                    let (ptr, cookie) = b.target.as_ref().map(|o| (o.ptr, o.cookie)).unwrap_or((0, 0));
                    let at = s.base + m.off;
                    put(*p, if m.reply { BR_REPLY } else if m.secctx.is_some() { BR_TRANSACTION_SEC } else { BR_TRANSACTION })?;
                    let t = *p + 4;
                    put(t, [ptr, cookie])?;
                    put(t + 16, [m.code, m.flags, m.pid, m.uid])?;
                    put(t + 32, [m.data, m.offsets, at, at + m.offsets_at])?;
                    *p = t + 64;
                    if let Some(x) = m.secctx {
                        put(*p, at + x)?;
                        *p += 8;
                    }
                    if m.from.is_some() {
                        let th = self.thread(tid);
                        *m.to_tid.g() = tid;
                        *m.to_parent.g() = th.stack.take();
                        th.stack = Some(m);
                    }
                    break;
                }
            }
        }
        Ok(())
    }

    /// Un descrittore di questo dispositivo e' stato chiuso: chi aspetta torna al programma, che cosi' se ne
    /// accorge. Senza, i programmi che finiscono restano fermi ad aspettare i loro thread.
    pub fn flush(&self) {
        for t in self.s.g().threads.values_mut() {
            t.leave = true;
        }
        self.q.wake_all();
    }

    fn ready(&self, tid: u32) -> bool {
        let t = self.thread(tid);
        !t.todo.is_empty() || Self::idle(t) && !self.s.g().todo.is_empty()
    }

    fn write_read(self: &Arc<Self>, a: u64, nonblock: bool) -> Result<u64, i32> {
        let tid = process::current().tid;
        let mut w: [u64; 6] = get(a)?;
        if w[1] < w[0] {
            let end = w[2].checked_add(w[0]).ok_or(EFAULT)?;
            let mut p = w[2] + w[1];
            while p < end {
                let r = self.command(tid, &mut p, end);
                w[1] = p - w[2];
                if let Err(e) = r {
                    w[4] = 0;
                    let _ = put(a, w);
                    return Err(e);
                }
            }
            put(a, w)?;
        }
        if w[4] < w[3] {
            let end = w[5].checked_add(w[3]).ok_or(EFAULT)?;
            let mut p = w[5] + w[4];
            if w[4] == 0 {
                put(p, BR_NOOP)?;
                p += 4;
            }
            let start = p;
            while p == start {
                if !self.ready(tid) {
                    if nonblock {
                        return Err(EAGAIN);
                    }
                    let free = Self::idle(self.thread(tid));
                    self.thread(tid).waiting = free;
                    let r = self.q.wait(NO_DEADLINE, || self.ready(tid) || self.thread(tid).leave);
                    self.thread(tid).waiting = false;
                    if core::mem::take(&mut self.thread(tid).leave) && !self.ready(tid) && r != Wake::Signal {
                        break;
                    }
                    if r == Wake::Signal {
                        w[4] = p - w[5];
                        put(a, w)?;
                        return Err(EINTR);
                    }
                }
                self.answers(tid, &mut p, end)?;
                if end - p < 80 {
                    break;
                }
            }
            w[4] = p - w[5];
            put(a, w)?;
            // Tutti i thread sono occupati: se ne chiede un altro al programma.
            let s = self.s.g();
            if s.requested == 0 && s.started < s.max && self.thread(tid).looper && !s.threads.values().any(|t| t.waiting) {
                s.requested += 1;
                put(w[5], BR_SPAWN_LOOPER)?;
            }
        }
        Ok(0)
    }

    fn manager(self: &Arc<Self>, flags: u32) -> Result<u64, i32> {
        let m = &mut MANAGER.g()[self.ctx];
        if m.as_ref().is_some_and(|o| o.owner.upgrade().is_some_and(|p| !p.s.g().dead)) {
            return Err(EBUSY);
        }
        *m = Some(Obj::new(self, 0, 0, flags));
        Ok(0)
    }

    pub fn ioctl(self: &Arc<Self>, cmd: u32, a: u64, nonblock: bool) -> Result<u64, i32> {
        let s = self.s.g();
        match cmd {
            0xC030_6201 => {
                let r = self.write_read(a, nonblock);
                if let Err(e) = r {
                    self.thread(process::current().tid).note(0x20000 + e as u32, 0);
                    if crate::android::TRACE && e != EINTR && e != EAGAIN {
                        crate::serial_log(format_args!("[binder] {} errore {e}", process::current().tid));
                    }
                }
                r
            }
            0x4004_6205 => {
                s.max = get(a)?;
                Ok(0)
            }
            0x4004_6207 => self.manager(0),
            0x4018_620D => self.manager(get(a + 4)?),
            0x4004_6208 => {
                self.end_thread(process::current().tid);
                Ok(0)
            }
            0xC004_6209 => put(a, 8u32).map(|_| 0),
            // Informazioni di diagnosi sugli oggetti: il successivo dopo quello indicato.
            0xC018_620B => {
                let from: u64 = get(a)?;
                let v = s.objs.range(from + 1..).next().map(|(p, o)| (*p, o.cookie, (*o.strong.g() > 0) as u32, (*o.weak.g() > 0) as u32)).unwrap_or((0, 0, 0, 0));
                put(a, [v.0, v.1])?;
                put(a + 16, [v.2, v.3]).map(|_| 0)
            }
            // Avviso di troppi messaggi senza risposta: si accetta e basta.
            0x4004_6210 => Ok(0),
            _ => Err(EINVAL),
        }
    }

    fn end_thread(self: &Arc<Self>, tid: u32) {
        let Some(t) = self.s.g().threads.remove(&tid) else { return };
        if t.asked {
            self.s.g().started = self.s.g().started.saturating_sub(1);
        }
        let mut m = t.stack;
        while let Some(x) = m {
            let mine = *x.to_tid.g() == tid && x.to.upgrade().is_some_and(|p| Arc::ptr_eq(&p, self));
            m = if mine {
                fail(&x, BR_DEAD_REPLY);
                x.to_parent.g().take()
            } else {
                x.from_parent.clone()
            };
        }
        for w in t.todo {
            self.discard(w);
        }
    }

    fn discard(&self, w: Work) {
        if let Work::Msg(m) = w {
            fail(&m, BR_DEAD_REPLY);
            self.free(m.off);
        }
    }

    /// Il processo ha chiuso il dispositivo (o e' finito).
    pub fn close(self: &Arc<Self>) {
        let s = self.s.g();
        if core::mem::replace(&mut s.dead, true) {
            return;
        }
        ALL.g().remove(&self.id);
        let m = &mut MANAGER.g()[self.ctx];
        if m.as_ref().is_some_and(|o| o.owner.upgrade().is_none_or(|p| Arc::ptr_eq(&p, self))) {
            *m = None;
        }
        for tid in s.threads.keys().copied().collect::<Vec<_>>() {
            self.end_thread(tid);
        }
        for w in core::mem::take(&mut s.todo) {
            self.discard(w);
        }
        for o in s.objs.values() {
            for m in core::mem::take(o.waiting.g()) {
                self.free(m.off);
            }
        }
        for off in s.bufs.keys().copied().collect::<Vec<_>>() {
            // I descrittori installati si chiudono con il processo.
            if let Some(b) = s.bufs.get_mut(&off) {
                b.close.clear();
            }
            self.free(off);
        }
        for (_, r) in core::mem::take(&mut s.refs) {
            if r.strong > 0 {
                *r.obj.strong.g() -= 1;
            }
            *r.obj.weak.g() -= 1;
            r.obj.sync(None);
        }
        // Chi teneva d'occhio i nostri oggetti va avvisato.
        for p in ALL.g().values().filter_map(|p| p.upgrade()) {
            let q = p.s.g();
            let n = q.todo.len();
            for r in q.refs.values() {
                if let (Some(c), true) = (r.death, r.obj.owner.ptr_eq(&Arc::downgrade(self))) {
                    q.todo.push_back(Work::Dead(c));
                }
            }
            if q.todo.len() != n {
                p.q.wake_all();
            }
        }
        s.objs.clear();
        s.area = None;
    }
}

/// Un thread sta per fermarsi con un errore: le sue ultime mosse.
pub fn history(tid: u32) {
    for p in ALL.g().values().filter_map(|p| p.upgrade()) {
        if let Some(t) = p.s.g().threads.get(&tid) {
            crate::serial_log(format_args!("[binder] {tid} dispositivo {}: {:x?}", p.ctx, t.past));
        }
    }
}

/// Dice a chi aspettava la risposta di `m` che non arrivera'.
fn fail(m: &Arc<Msg>, e: u32) {
    if *m.done.g() {
        return;
    }
    let Some((p, t)) = m.from.as_ref().and_then(|(p, t)| Some((p.upgrade()?, *t))) else { return };
    let Some(th) = p.s.g().threads.get_mut(&t) else { return };
    // Se intanto quel thread serve una richiesta arrivata dopo, lo sapra' quando avra' risposto.
    if th.stack.as_ref().is_some_and(|x| Arc::ptr_eq(x, m)) {
        *m.done.g() = true;
        th.stack = m.from_parent.clone();
        th.todo.push_back(Work::Error(e));
        p.q.wake_all();
    }
}
