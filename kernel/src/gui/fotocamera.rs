//! La finestra Fotocamera: l'immagine della webcam e le foto. La webcam sta accesa solo mentre la
//! finestra si vede.

use super::*;
use crate::gfx::Icon;
use crate::lingua::t;
use crate::pic::Pic;
use crate::usb::occhio::{self, Kind as Form, Live, Mode};

pub const SIZE: (i32, i32) = (704, 600);
const BELOW: i32 = 104;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Fo {
    Shoot,
    /// Un'altra webcam.
    Next,
    Size,
    Open,
    Folder,
}

pub struct State {
    names: Vec<String>,
    at: usize,
    sizes: Vec<(usize, usize)>,
    /// La misura scelta; niente: quella di partenza.
    size: Option<(usize, usize)>,
    now: (usize, usize),
    view: Option<(Vec<u32>, usize, usize)>,
    message: (String, u32),
    shoot: bool,
    last: Option<String>,
    /// Dopo un errore si riprova solo se cambia qualcosa.
    stop: bool,
}

impl State {
    pub const fn new() -> State {
        State { names: Vec::new(), at: 0, sizes: Vec::new(), size: None, now: (0, 0), view: None, message: (String::new(), 0), shoot: false, last: None, stop: false }
    }
    pub fn opened(&mut self) {
        self.stop = false;
        self.message.0.clear();
    }
}

/// Lo spazio dell'immagine nella finestra.
fn frame(w: i32, h: i32) -> (i32, i32) {
    (w - 32, h - BELOW - 16)
}

pub fn draw(c: &mut Canvas, hits: &mut Vec<Hit>, st: &State) {
    hits.clear();
    let (w, h) = (c.w as i32, c.h as i32);
    c.fill(0, 0, w, h, C_PANEL());
    let (fw, fh) = frame(w, h);
    c.round_rect(16, 16, fw, fh, 10, 0x05070B);
    match &st.view {
        Some((v, vw, vh)) => {
            let (x, y) = (16 + (fw - *vw as i32) / 2, 16 + (fh - *vh as i32) / 2);
            c.blit_raw(v.as_ptr(), *vw, *vw as i32, *vh as i32, x, y);
            // La webcam e' accesa: si deve vedere.
            c.round_rect(28, 28, 76, 24, 12, 0x05070B);
            c.round_rect(38, 36, 8, 8, 4, C_ERR());
            c.write(Font::Small, 52, 34, t("Accesa", "On"), 0xFFFFFF);
        }
        None => {
            c.icon(Icon::Camera, w / 2 - 12, 16 + fh / 2 - 34, 0x8A94A6);
            let s = if st.names.is_empty() { t("Collega una webcam USB", "Plug in a USB webcam") } else if st.stop { t("La webcam non parte", "The webcam does not start") } else { t("Accendo la webcam…", "Turning the webcam on…") };
            c.text(w / 2 - gfx::text_width(s) / 2, 16 + fh / 2 + 4, s, 0x8A94A6);
        }
    }
    let y = h - BELOW + 14;
    let mut x = 16;
    if st.view.is_some() {
        x += button(c, hits, x, y, t("Scatta una foto", "Take a photo"), Action::Camera(Fo::Shoot), true) + 8;
    }
    if st.sizes.len() > 1 && st.now.0 > 0 {
        x += button(c, hits, x, y, &tf!("{} × {}", "{} × {}", st.now.0, st.now.1), Action::Camera(Fo::Size), false) + 8;
    }
    if st.names.len() > 1 {
        x += button(c, hits, x, y, t("Un'altra webcam", "Another webcam"), Action::Camera(Fo::Next), false) + 8;
    }
    if let Some(n) = st.names.get(st.at) {
        c.text(x + 6, y + 5, &gfx::fit(Font::Ui, n, w - x - 22), C_DIM());
    }
    let y = y + 44;
    let mut x = 16;
    if st.last.is_some() {
        x += button(c, hits, x, y, t("Apri", "Open"), Action::Camera(Fo::Open), false) + 8;
        x += button(c, hits, x, y, t("Mostra in Esplora", "Show in Files"), Action::Camera(Fo::Folder), false) + 14;
    }
    if !st.message.0.is_empty() {
        c.text(x, y + 5, &gfx::fit(Font::Ui, &st.message.0, w - x - 16), st.message.1);
    } else {
        c.text(x, y + 5, &gfx::fit(Font::Ui, t("L'immagine resta su questo computer.", "The picture stays on this computer."), w - x - 16), C_DIM());
    }
}

impl Gui {
    pub(super) fn camera_act(&mut self, a: Fo) {
        let s = &mut self.camera;
        match a {
            Fo::Shoot => s.shoot = true,
            Fo::Next => {
                s.at = (s.at + 1) % s.names.len().max(1);
                (s.size, s.stop, s.view) = (None, false, None);
            }
            Fo::Size => {
                let i = s.sizes.iter().position(|z| *z == s.now).unwrap_or(0);
                s.size = s.sizes.get((i + 1) % s.sizes.len().max(1)).copied();
                s.stop = false;
            }
            Fo::Open => {
                if let Some(p) = s.last.clone() {
                    self.open_at(&p);
                }
            }
            Fo::Folder => {
                self.go_to("/dati/Immagini");
                self.show(Kind::Files);
            }
        }
        self.stale(Kind::Camera);
        DIRTY.store(true, Ordering::Release);
    }
}

/// La webcam accesa adesso, con l'ora dell'ultima immagine e di quando si puo' preparare la prossima.
struct Now {
    live: Live,
    who: crate::usb::Handle,
    seen: u64,
    next: u64,
}

static NOW: spin::Mutex<Option<Now>> = spin::Mutex::new(None);

/// Rimpicciolita e girata come in uno specchio.
fn mirror(p: &Pic, room: (i32, i32)) -> (Vec<u32>, usize, usize) {
    let (mw, mh) = (room.0.max(16) as usize, room.1.max(16) as usize);
    let (vw, vh) = if p.w * mh > p.h * mw { (mw, p.h * mw / p.w) } else { (p.w * mh / p.h, mh) };
    let mut v = p.scaled(vw, vh, 0);
    v.chunks_exact_mut(vw.max(1)).for_each(|r| r.reverse());
    (v, vw.max(1), vh.max(1))
}

fn save(m: &Mode, d: &[u8]) -> Result<String, &'static str> {
    const E: &str = "immagine non valida";
    let (ext, data) = match m.kind {
        Form::Mjpeg => ("jpg", occhio::whole(d).ok_or(E)?),
        _ => {
            let p = occhio::picture(m, d).ok_or(E)?;
            let mut c = Canvas::new(p.w, p.h, 0);
            c.px.copy_from_slice(&p.px);
            ("png", crate::schermata::png(&c))
        }
    };
    let d = crate::time::now_local();
    let base = tf!("Foto {}-{:02}-{:02} {:02}.{:02}.{:02}", "Photo {}-{:02}-{:02} {:02}.{:02}.{:02}", d.year, d.month, d.day, d.hour, d.minute, d.second);
    vfs::with(|v| {
        let dir = "/dati/Immagini";
        if !v.exists(dir) {
            v.mkdir(dir)?;
        }
        let p = (1..100).map(|n| if n == 1 { format!("{dir}/{base}.{ext}") } else { format!("{dir}/{base} ({n}).{ext}") }).find(|p| !v.exists(p)).ok_or("troppi file con lo stesso nome")?;
        v.write(&p, &data)?;
        Ok(p)
    })
}

/// Dal ciclo principale, fuori dal blocco del desktop: accende, spegne e prende le immagini.
pub fn tick() {
    let Some((want, at, size, stop, shoot, room)) = without_interrupts(|| {
        let mut guard = GUI.lock();
        let g = guard.as_mut()?;
        let w = &g.windows[g.index_of(Kind::Camera)];
        let want = w.visible && g.login.is_none();
        let room = frame(w.cw, w.ch);
        let s = &mut g.camera;
        Some((want, s.at, s.size, s.stop, core::mem::take(&mut s.shoot), room))
    }) else {
        return;
    };
    let mut now = NOW.lock();
    let put = |f: &mut dyn FnMut(&mut State)| {
        change(|g| {
            f(&mut g.camera);
            g.stale(Kind::Camera);
        })
    };
    if !want {
        if now.take().is_some() {
            put(&mut |s| s.view = None);
        }
        return;
    }
    let time = interrupts::uptime_ms();
    if now.is_none() {
        // Cerca due volte al secondo, non a ogni giro.
        static LOOK: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
        if time < LOOK.load(Ordering::Relaxed) {
            return;
        }
        LOOK.store(time + 500, Ordering::Relaxed);
    }
    let fail = |e: &str| {
        let e = err(e);
        let mut c = e.chars();
        let e: String = c.next().map(|x| x.to_uppercase().chain(c).collect()).unwrap_or_default();
        put(&mut |s| {
            (s.view, s.stop) = (None, true);
            s.message = (e.clone(), C_ERR());
        });
    };
    let list = occhio::list();
    let eye = list.get(at.min(list.len().saturating_sub(1)));
    // Staccata, cambiata, o con un'altra misura: si riparte.
    if now.as_ref().is_some_and(|n| eye.is_none_or(|e| e.dev != n.who) || size.is_some_and(|z| z != (n.live.mode.w, n.live.mode.h))) {
        *now = None;
        put(&mut |s| s.view = None);
    }
    let Some(eye) = eye else {
        put(&mut |s| {
            s.names.clear();
            s.sizes.clear();
            (s.at, s.size, s.stop, s.now) = (0, None, false, (0, 0));
        });
        return;
    };
    if now.is_none() {
        if stop {
            return;
        }
        let l = occhio::sizes(eye);
        // Di partenza una misura che si muove bene ovunque; le altre si scelgono.
        let m = size.and_then(|z| l.iter().find(|m| (m.w, m.h) == z)).or_else(|| l.iter().find(|m| m.w <= 1280 && m.kind == Form::Mjpeg)).or_else(|| l.iter().find(|m| m.w <= 640)).or(l.last()).copied();
        let Some(m) = m else { return };
        put(&mut |s| {
            s.names = list.iter().map(|e| e.name.clone()).collect();
            s.sizes = l.iter().map(|m| (m.w, m.h)).collect();
            s.now = (m.w, m.h);
            s.message.0.clear();
        });
        match Live::open(eye, m) {
            Ok(live) => *now = Some(Now { live, who: eye.dev, seen: time, next: 0 }),
            Err(e) => fail(e),
        }
        return;
    }
    let Some(n) = now.as_mut() else { return };
    let d = match n.live.look() {
        Ok(d) => d,
        Err(e) => {
            *now = None;
            return fail(e);
        }
    };
    let Some(d) = d else {
        if time > n.seen + 8000 {
            *now = None;
            fail("la webcam non manda immagini");
        }
        if shoot {
            put(&mut |s| s.shoot = true);
        }
        return;
    };
    n.seen = time;
    if shoot {
        let r = save(&n.live.mode, &d);
        put(&mut |s| match &r {
            Ok(p) => {
                s.message = (tf!("Salvata in Immagini: {}", "Saved in Pictures: {}", p.rsplit('/').next().unwrap_or("")), C_OK());
                s.last = Some(p.clone());
            }
            Err(e) => s.message = (err(e), C_ERR()),
        });
        change(|g| if g.files.cwd == "/dati/Immagini" && !g.files.searched { g.files_refresh() });
    }
    // Meta' del tempo al massimo per le immagini: il resto del desktop deve muoversi bene.
    if time < n.next && !shoot {
        return;
    }
    let Some(p) = occhio::picture(&n.live.mode, &d) else { return };
    let mut v = Some(mirror(&p, room));
    let end = interrupts::uptime_ms();
    n.next = end + (end - time).max(15);
    put(&mut |s| s.view = v.take());
}
