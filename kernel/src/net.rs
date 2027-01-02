//! Rete: scheda (nic.rs) + stack TCP/IP smoltcp (DHCP, DNS, TCP, ICMP).
//! Tutto funziona a polling dal ciclo principale; le operazioni "bloccanti"
//! continuano a far girare rete e desktop mentre aspettano.

use crate::nic::{self, Nic};
use crate::{interrupts, pci};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::net::Ipv4Addr;
use smoltcp::iface::{Config, Interface, SocketHandle, SocketSet};
use smoltcp::phy::{self, Checksum, ChecksumCapabilities, Device, DeviceCapabilities, Medium};
use smoltcp::socket::{dhcpv4, dns, icmp, tcp};
use smoltcp::time::Instant;
use smoltcp::wire::{DnsQueryType, EthernetAddress, HardwareAddress, Icmpv4Packet, Icmpv4Repr, IpAddress, IpCidr, Ipv4Cidr};
use spin::Mutex;

pub struct Net {
    nic: Nic,
    /// Altre schede pronte: si passa a una di queste se il cavo in uso si stacca.
    spare: Vec<Nic>,
    iface: Interface,
    sockets: SocketSet<'static>,
    dhcp: SocketHandle,
    dns: SocketHandle,
    pub ip: Option<Ipv4Cidr>,
    pub gateway: Option<Ipv4Addr>,
    pub dns_servers: Vec<Ipv4Addr>,
    /// I DNS scelti a mano non si cambiano quando il DHCP rinnova l'indirizzo.
    dns_chosen: bool,
    next_port: u16,
    pub dhcp_since: u64,
    /// Indirizzo scelto a mano: quello del DHCP non conta.
    pub fixed: bool,
    closing: Vec<(SocketHandle, u64)>,
    checked: u64,
    /// Il socket UDP verso il server della VPN, finche' e' accesa.
    vpn: Option<SocketHandle>,
}

pub static NET: Mutex<Option<Net>> = Mutex::new(None);

fn now() -> Instant {
    Instant::from_millis(interrupts::uptime_ms() as i64)
}

pub struct RxTok(Vec<u8>);
pub struct TxTok<'a>(&'a mut Nic);

impl phy::RxToken for RxTok {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R {
        f(&self.0)
    }
}

impl phy::TxToken for TxTok<'_> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R {
        if !crate::vpn::on() {
            return self.0.send(len, |b| {
                let r = f(b);
                crate::muro::outbound(b);
                r
            });
        }
        // Con la VPN accesa la trama si guarda prima: quelle per il tunnel non arrivano alla scheda.
        let mut frame = alloc::vec![0u8; len];
        let r = f(&mut frame);
        crate::muro::outbound(&frame);
        if !crate::vpn::outgoing(&frame) {
            self.0.send(len, |b| b.copy_from_slice(&frame));
        }
        r
    }
}

impl Device for Nic {
    type RxToken<'a> = RxTok;
    type TxToken<'a> = TxTok<'a>;

    fn receive(&mut self, _t: Instant) -> Option<(RxTok, TxTok<'_>)> {
        // Prima i pacchetti usciti dal tunnel della VPN.
        while let Some(p) = crate::vpn::take_inner(&self.mac) {
            if crate::muro::inbound(&p) {
                return Some((RxTok(p), TxTok(self)));
            }
        }
        loop {
            let p = self.recv()?;
            if let (Some(l), true) = (self.seen.as_mut(), p.len() >= 42 && p[12..14] == [8, 6] && p[21] == 2) {
                l.push(Ipv4Addr::new(p[28], p[29], p[30], p[31]));
            }
            if !p.is_empty() && crate::muro::inbound(&p) {
                return Some((RxTok(p), TxTok(self)));
            }
        }
    }

    fn transmit(&mut self, _t: Instant) -> Option<TxTok<'_>> {
        if self.can_send() { Some(TxTok(self)) } else { None }
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut c = DeviceCapabilities::default();
        c.medium = Medium::Ethernet;
        c.max_transmission_unit = if crate::vpn::on() { 14 + crate::vpn::MTU } else { 1514 };
        c.max_burst_size = Some(32);
        let mut cs = ChecksumCapabilities::default();
        cs.ipv4 = Checksum::Both;
        cs.tcp = Checksum::Both;
        cs.udp = Checksum::Both;
        cs.icmpv4 = Checksum::Both;
        c.checksum = cs;
        c
    }
}

/// Schede arrivate da altrove (USB) e non ancora in uso.
static OFFERS: Mutex<Vec<Nic>> = Mutex::new(Vec::new());

pub fn offer(nic: Nic) {
    crate::serial_log(format_args!("[rete] {} {}", nic.name, mac_str(&nic.mac)));
    OFFERS.lock().push(nic);
}

/// Cerca le schede di rete supportate e avvia lo stack con quella che ha il cavo collegato.
/// Restituisce le righe di stato.
pub fn init(linux: bool) -> Vec<(bool, String)> {
    let mut out = Vec::new();
    let mut all: Vec<Nic> = Vec::new();
    for d in pci::scan().iter().filter(|d| d.class == 0x02 && !cfg!(feature = "hvprova")) {
        if linux && crate::schede::claim(d) {
            continue;
        }
        match (nic::supported(d), if nic::supported(d).is_some() { nic::init(d) } else { None }) {
            (_, Some(n)) => all.push(n),
            (Some(name), None) => out.push((false, crate::tf!("Rete: inizializzazione di {name} non riuscita", "Network: could not start {name}"))),
            (None, _) if crate::schede::claim(d) => out.push((true, crate::tf!("Rete: scheda {:04x}:{:04x} affidata ai driver di Linux", "Network: card {:04x}:{:04x} handed to the Linux drivers", d.vendor, d.device))),
            (None, _) if d.subclass == 0x80 => out.push((false, crate::tf!("Rete: Wi-Fi {:04x}:{:04x} senza driver", "Network: Wi-Fi {:04x}:{:04x} without a driver", d.vendor, d.device))),
            (None, _) => out.push((false, crate::tf!("Rete: scheda {:04x}:{:04x} non supportata", "Network: card {:04x}:{:04x} not supported", d.vendor, d.device))),
        }
    }
    all.append(&mut OFFERS.lock());
    all.extend(crate::hyperv::cards());
    if all.is_empty() {
        if out.is_empty() {
            out.push((false, String::from(crate::lingua::t("Rete: nessuna scheda di rete trovata", "Network: no network card found"))));
        }
        return out;
    }
    // Il cavo ci mette fino a qualche secondo a farsi sentire: si aspetta solo se c'e' da scegliere.
    if all.len() > 1 {
        crate::scsi::until(3000, || all.iter().any(|n| n.link_up()));
    }
    for n in &all {
        out.push((true, crate::tf!("Rete: {} ({}), MAC {}", "Network: {} ({}), MAC {}", n.name, if n.link_up() { crate::lingua::t("cavo collegato", "cable connected") } else { crate::lingua::t("cavo scollegato", "cable disconnected") }, mac_str(&n.mac))));
    }
    let i = all.iter().position(|n| n.link_up()).unwrap_or(0);
    let nic = all.remove(i);
    begin(nic, all);
    out
}

fn begin(mut nic: Nic, spare: Vec<Nic>) {
    let mut cfg = Config::new(HardwareAddress::Ethernet(EthernetAddress(nic.mac)));
    cfg.random_seed = crate::random::u64();
    let iface = Interface::new(cfg, &mut nic, now());
    let mut sockets = SocketSet::new(vec![]);
    let dhcp = sockets.add(dhcpv4::Socket::new());
    let dns = sockets.add(dns::Socket::new(&[], vec![]));
    *NET.lock() = Some(Net {
        nic,
        spare,
        iface,
        sockets,
        dhcp,
        dns,
        ip: None,
        gateway: None,
        dns_servers: Vec::new(),
        dns_chosen: false,
        next_port: 49152 + (crate::random::u64() % 10000) as u16,
        dhcp_since: interrupts::uptime_ms(),
        fixed: false,
        closing: Vec::new(),
        checked: 0,
        vpn: None,
    });
}

pub fn mac() -> [u8; 6] {
    NET.try_lock().and_then(|n| n.as_ref().map(|n| n.nic.mac)).unwrap_or([0; 6])
}

pub fn mac_str(m: &[u8; 6]) -> String {
    format!("{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}", m[0], m[1], m[2], m[3], m[4], m[5])
}

impl Net {
    pub fn socks(&mut self) -> &mut SocketSet<'static> {
        &mut self.sockets
    }
    pub fn context(&mut self) -> (&mut smoltcp::iface::Context, &mut SocketSet<'static>) {
        (self.iface.context(), &mut self.sockets)
    }
    pub fn port(&mut self) -> u16 {
        self.next_port = if self.next_port >= 65000 { 49152 } else { self.next_port + 1 };
        self.next_port
    }
    /// Chiude un socket TCP lasciando partire i dati gia' accodati.
    pub fn linger(&mut self, h: SocketHandle) {
        self.closing.push((h, interrupts::uptime_ms() + 20_000));
    }

    /// Una volta al secondo: schede nuove, schede staccate, cavo spostato.
    fn choose(&mut self) {
        let ms = interrupts::uptime_ms();
        if ms < self.checked {
            return;
        }
        self.checked = ms + 1000;
        if let Some(mut o) = OFFERS.try_lock() {
            self.spare.append(&mut o);
        }
        self.spare.retain(|n| !n.gone());
        if self.nic.link_up() {
            return;
        }
        if let Some(i) = self.spare.iter().position(|n| n.link_up()) {
            let new = self.spare.remove(i);
            crate::serial_log(format_args!("[rete] passo a {}", new.name));
            self.iface.set_hardware_addr(HardwareAddress::Ethernet(EthernetAddress(new.mac)));
            self.spare.push(core::mem::replace(&mut self.nic, new));
            if !self.fixed {
                self.ip = None;
                self.dhcp_since = ms;
                self.sockets.get_mut::<dhcpv4::Socket>(self.dhcp).reset();
            }
        }
    }

    /// La VPN: porta al tunnel i datagrammi del server e spedisce i suoi. Vero se c'e' altro da far girare.
    fn tunnel(&mut self) -> bool {
        use smoltcp::socket::udp;
        if !crate::vpn::on() {
            if let Some(h) = self.vpn.take() {
                self.sockets.remove(h);
            }
            return false;
        }
        let h = match self.vpn {
            Some(h) => h,
            None => {
                let buf = || udp::PacketBuffer::new(alloc::vec![udp::PacketMetadata::EMPTY; 64], alloc::vec![0u8; 96 * 1024]);
                let mut s = udp::Socket::new(buf(), buf());
                let port = self.port();
                if s.bind(port).is_err() {
                    return false;
                }
                let h = self.sockets.add(s);
                self.vpn = Some(h);
                h
            }
        };
        crate::vpn::set_local(self.ip.map(|c| c.address()), self.ip.map(|c| c.prefix_len()).unwrap_or(32));
        let s = self.sockets.get_mut::<udp::Socket>(h);
        let mut arrived = Vec::new();
        while let Ok((d, from)) = s.recv() {
            arrived.push((from.endpoint.addr, d.to_vec()));
        }
        let Some((ip, port, out)) = crate::vpn::step(arrived.into_iter().filter_map(|(a, d)| matches!(a, IpAddress::Ipv4(_)).then_some((a, d))).collect()) else { return false };
        let sent = !out.is_empty();
        for m in out {
            let _ = s.send_slice(&m, (IpAddress::Ipv4(ip), port));
        }
        sent || crate::vpn::pending()
    }

    /// Fa avanzare la rete; true se qualche socket ha cambiato stato.
    pub fn poll(&mut self) -> bool {
        self.choose();
        let t = now();
        let mut changed = false;
        // Finche' arrivano pacchetti si continua, ma senza esagerare.
        for _ in 0..8 {
            if self.iface.poll(t, &mut self.nic, &mut self.sockets) != smoltcp::iface::PollResult::SocketStateChanged {
                break;
            }
            changed = true;
        }
        if self.tunnel() {
            // Qualcosa e' partito verso il server o e' uscito dal tunnel: un altro giro lo porta a destinazione.
            for _ in 0..4 {
                if self.iface.poll(t, &mut self.nic, &mut self.sockets) == smoltcp::iface::PollResult::SocketStateChanged {
                    changed = true;
                }
                if !self.tunnel() {
                    break;
                }
            }
        }
        if !self.closing.is_empty() {
            let ms = interrupts::uptime_ms();
            let l = core::mem::take(&mut self.closing);
            for (h, until) in l {
                let st = self.sockets.get_mut::<tcp::Socket>(h).state();
                if matches!(st, tcp::State::Closed | tcp::State::TimeWait) || ms > until {
                    self.sockets.remove(h);
                } else {
                    self.closing.push((h, until));
                }
            }
        }

        let ev = self.sockets.get_mut::<dhcpv4::Socket>(self.dhcp).poll().map(|e| match e {
            dhcpv4::Event::Configured(c) => Some((c.address, c.router, c.dns_servers.iter().copied().collect::<Vec<_>>())),
            dhcpv4::Event::Deconfigured => None,
        });
        match ev.filter(|_| !self.fixed) {
            None => {}
            Some(Some((address, router, dns_list))) => {
                self.ip = Some(address);
                self.iface.update_ip_addrs(|a| {
                    a.clear();
                    let _ = a.push(IpCidr::Ipv4(address));
                });
                self.gateway = router;
                if let Some(r) = router {
                    let _ = self.iface.routes_mut().add_default_ipv4_route(r);
                } else {
                    self.iface.routes_mut().remove_default_ipv4_route();
                }
                if !self.dns_chosen {
                    self.dns_servers = dns_list;
                }
                if self.dns_servers.is_empty() {
                    self.dns_servers.push(Ipv4Addr::new(1, 1, 1, 1));
                }
                let servers: Vec<IpAddress> = self.dns_servers.iter().map(|&a| IpAddress::Ipv4(a)).collect();
                self.sockets.get_mut::<dns::Socket>(self.dns).update_servers(&servers);
                crate::serial_log(format_args!("[rete] DHCP: indirizzo {} gateway {:?} dns {:?}", address, router, self.dns_servers));
            }
            Some(None) => {
                self.ip = None;
                self.gateway = None;
                self.iface.update_ip_addrs(|a| a.clear());
                self.iface.routes_mut().remove_default_ipv4_route();
            }
        }
        changed
    }

    pub fn nic(&self) -> &Nic {
        &self.nic
    }
}

/// Da chiamare spesso dal ciclo principale.
pub fn poll() {
    if !available() {
        let n = OFFERS.lock().pop();
        if let Some(n) = n {
            begin(n, Vec::new());
            set_address(&crate::settings::SETTINGS.lock().address.clone());
        }
    }
    let changed = NET.try_lock().as_mut().and_then(|g| g.as_mut()).map(|n| n.poll()).unwrap_or(false);
    if WAKE.swap(false, core::sync::atomic::Ordering::AcqRel) || changed {
        crate::process::stir();
        crate::smp::with_bkl(|| crate::inet::NETWQ.wake_all());
    }
}

/// Usa la rete da una chiamata di sistema e spedisce subito cio' che e' pronto.
pub fn with<T>(f: impl FnOnce(&mut Net) -> T) -> Option<T> {
    let mut g = NET.lock();
    let n = g.as_mut()?;
    let r = f(n);
    let changed = n.poll();
    drop(g);
    if changed {
        crate::inet::NETWQ.wake_all();
        // `f` ha guardato prima di `poll`: chi ha chiamato puo' credere che non sia arrivato nulla e
        // sta per mettersi in attesa. Il prossimo giro di rete lo sveglia di nuovo.
        WAKE.store(true, core::sync::atomic::Ordering::Release);
    }
    Some(r)
}

pub fn available() -> bool {
    NET.lock().is_some()
}

pub fn configured() -> bool {
    NET.lock().as_ref().map(|n| n.ip.is_some()).unwrap_or(false)
}

/// Esegue `f` sulla rete finche' restituisce Some, oppure fino al timeout.
/// Nel frattempo fa girare il desktop.
pub fn wait<T>(timeout_ms: u64, f: impl FnMut(&mut Net) -> Option<T>) -> Result<T, &'static str> {
    wait_in(false, timeout_ms, f)
}

/// Qualche socket dei programmi e' cambiato mentre aspettavamo senza poterli svegliare.
static WAKE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// `fast`: aspetta senza cedere il processore (chi chiama tiene bloccato il file system).
fn wait_in<T>(fast: bool, timeout_ms: u64, mut f: impl FnMut(&mut Net) -> Option<T>) -> Result<T, &'static str> {
    let t0 = interrupts::uptime_ms();
    loop {
        {
            let mut g = NET.lock();
            let n = g.as_mut().ok_or("nessuna scheda di rete")?;
            if n.poll() {
                WAKE.store(true, core::sync::atomic::Ordering::Release);
            }
            if let Some(r) = f(n) {
                return Ok(r);
            }
        }
        if interrupts::uptime_ms() > t0 + timeout_ms {
            return Err("tempo scaduto");
        }
        if fast {
            for _ in 0..50 {
                core::hint::spin_loop();
            }
            continue;
        }
        crate::shell::pump_keys();
        crate::gui::poll();
        crate::process::relax();
    }
}

/// Legge "192.168.1.20/24 192.168.1.1 1.1.1.1" (il DNS puo' mancare).
pub fn parse_address(s: &str) -> Option<(Ipv4Cidr, Ipv4Addr, Ipv4Addr)> {
    let mut p = s.split([' ', ',']).filter(|x| !x.is_empty());
    let (ip, bits) = p.next()?.split_once('/')?;
    let bits: u8 = bits.parse().ok().filter(|b| (1..=30).contains(b))?;
    let gateway = p.next()?.parse().ok()?;
    let dns = p.next().map(|d| d.parse().ok()).unwrap_or(Some(gateway))?;
    Some((Ipv4Cidr::new(ip.parse().ok()?, bits), gateway, dns))
}

/// Indirizzo fisso, o automatico se il testo e' vuoto.
pub fn set_address(s: &str) {
    let mut g = NET.lock();
    let Some(n) = g.as_mut() else { return };
    let Some((address, router, dns_server)) = parse_address(s) else {
        if core::mem::take(&mut n.fixed) {
            n.ip = None;
            n.dns_chosen = false;
            n.dhcp_since = interrupts::uptime_ms();
            let h = n.dhcp;
            n.sockets.get_mut::<dhcpv4::Socket>(h).reset();
        }
        return;
    };
    n.fixed = true;
    n.ip = Some(address);
    n.gateway = Some(router);
    n.iface.update_ip_addrs(|a| {
        a.clear();
        let _ = a.push(IpCidr::Ipv4(address));
    });
    let _ = n.iface.routes_mut().add_default_ipv4_route(router);
    n.dns_servers = alloc::vec![dns_server];
    let h = n.dns;
    n.sockets.get_mut::<dns::Socket>(h).update_servers(&[IpAddress::Ipv4(dns_server)]);
}

/// Chiede l'ora esatta (SNTP). Restituisce i nanosecondi dal 1970.
pub fn ask_time(server: &str) -> Result<u64, &'static str> {
    use smoltcp::socket::udp;
    let ip = resolve(server)?;
    let h = {
        let mut g = NET.lock();
        let n = g.as_mut().ok_or("nessuna rete")?;
        let buf = |k| udp::PacketBuffer::new(alloc::vec![udp::PacketMetadata::EMPTY; 4], alloc::vec![0u8; k]);
        let mut s = udp::Socket::new(buf(512), buf(512));
        let port = n.port();
        s.bind(port).map_err(|_| "porta occupata")?;
        let mut q = [0u8; 48];
        q[0] = 0x23; // versione 4, cliente
        s.send_slice(&q, (IpAddress::Ipv4(ip), 123)).map_err(|_| "errore di rete")?;
        n.sockets.add(s)
    };
    let t0 = crate::time::mono_ns();
    let r = wait(4000, |n| {
        let s = n.sockets.get_mut::<udp::Socket>(h);
        let (d, from) = s.recv().ok()?;
        // Solo risposte vere: dal server giusto, modo 4 e orologio sincronizzato.
        (from.endpoint.addr == IpAddress::Ipv4(ip) && d.len() >= 48 && d[0] & 7 == 4 && (1..16).contains(&d[1])).then(|| {
            let v = |o: usize| u32::from_be_bytes(d[o..o + 4].try_into().unwrap()) as u64;
            (v(40), v(44))
        })
    });
    if let Some(n) = NET.lock().as_mut() {
        n.sockets.remove(h);
    }
    let (s, f) = r?;
    let trip = (crate::time::mono_ns() - t0) / 2;
    // I secondi NTP partono dal 1900 e ricominciano nel 2036.
    let s = if s < 1 << 31 { s + (1 << 32) } else { s } - 2_208_988_800;
    Ok(s * 1_000_000_000 + (f * 1_000_000_000 >> 32) + trip)
}

/// Imposta a mano i server DNS (sostituisce quelli del DHCP fino al prossimo rinnovo).
pub fn set_dns(list: &[Ipv4Addr]) -> Result<(), &'static str> {
    let mut g = NET.lock();
    let n = g.as_mut().ok_or("nessuna rete")?;
    n.dns_servers = list.to_vec();
    n.dns_chosen = true;
    let servers: Vec<IpAddress> = list.iter().map(|&a| IpAddress::Ipv4(a)).collect();
    let h = n.dns;
    n.sockets.get_mut::<dns::Socket>(h).update_servers(&servers);
    Ok(())
}

/// Lascia l'indirizzo e ne chiede un altro al router; quello scritto a mano resta.
pub fn renew() {
    let mut g = NET.lock();
    let Some(n) = g.as_mut().filter(|n| !n.fixed) else { return };
    (n.ip, n.dns_chosen, n.dhcp_since) = (None, false, interrupts::uptime_ms());
    let h = n.dhcp;
    n.sockets.get_mut::<dhcpv4::Socket>(h).reset();
}

/// Aspetta l'indirizzo dal DHCP.
pub fn ensure_up() -> Result<(), &'static str> {
    if !available() {
        return Err("nessuna scheda di rete supportata");
    }
    wait(10_000, |n| n.ip.map(|_| ())).map_err(|_| "nessun indirizzo dal DHCP (la VM e' collegata in rete?)")
}

pub fn resolve(host: &str) -> Result<Ipv4Addr, &'static str> {
    if let Ok(a) = host.parse::<Ipv4Addr>() {
        return Ok(a);
    }
    ensure_up()?;
    let q = {
        let mut g = NET.lock();
        let n = g.as_mut().ok_or("nessuna rete")?;
        let dnsh = n.dns;
        let cx = n.iface.context();
        n.sockets.get_mut::<dns::Socket>(dnsh).start_query(cx, host, DnsQueryType::A).map_err(|_| "nome non valido")?
    };
    wait(8000, |n| match n.sockets.get_mut::<dns::Socket>(n.dns).get_query_result(q) {
        Ok(addrs) => Some(addrs.iter().find_map(|a| match a {
            IpAddress::Ipv4(v) => Some(*v),
        })),
        Err(dns::GetQueryResultError::Pending) => None,
        Err(_) => Some(None),
    })?
    .ok_or("nome non trovato (DNS)")
}

/// Connessione TCP bloccante.
pub struct TcpStream {
    h: SocketHandle,
    pub timeout_ms: u64,
    fast: bool,
}

impl TcpStream {
    pub fn connect(ip: Ipv4Addr, port: u16) -> Result<TcpStream, &'static str> {
        ensure_up()?;
        Self::open(ip, port, 10_000, false)
    }

    /// Per la rete locale, da dentro il file system: attese brevi e senza cedere il processore.
    pub fn connect_fast(ip: Ipv4Addr, port: u16, ms: u64) -> Result<TcpStream, &'static str> {
        if !configured() {
            return Err("la rete non e' ancora pronta");
        }
        Self::open(ip, port, ms, true)
    }

    fn open(ip: Ipv4Addr, port: u16, ms: u64, fast: bool) -> Result<TcpStream, &'static str> {
        let h = {
            let mut g = NET.lock();
            let n = g.as_mut().ok_or("nessuna rete")?;
            let s = tcp::Socket::new(tcp::SocketBuffer::new(vec![0; 65536]), tcp::SocketBuffer::new(vec![0; 16384]));
            let h = n.sockets.add(s);
            n.next_port = if n.next_port >= 65000 { 49152 } else { n.next_port + 1 };
            let lp = n.next_port;
            let cx = n.iface.context();
            if n.sockets.get_mut::<tcp::Socket>(h).connect(cx, (IpAddress::Ipv4(ip), port), lp).is_err() {
                n.sockets.remove(h);
                return Err("connessione impossibile");
            }
            h
        };
        let s = TcpStream { h, timeout_ms: if fast { 6000 } else { 15_000 }, fast };
        let r = wait_in(fast, ms, |n| {
            let sock = n.sockets.get_mut::<tcp::Socket>(h);
            if sock.may_send() {
                Some(Ok(()))
            } else if sock.state() == tcp::State::Closed {
                Some(Err("connessione rifiutata"))
            } else {
                None
            }
        });
        match r {
            Ok(Ok(())) => Ok(s),
            Ok(Err(e)) => Err(e),
            Err(_) => Err("il server non risponde"),
        }
    }

    pub fn write_all(&mut self, mut data: &[u8]) -> Result<(), &'static str> {
        let h = self.h;
        while !data.is_empty() {
            let n = wait_in(self.fast, self.timeout_ms, |n| {
                let s = n.sockets.get_mut::<tcp::Socket>(h);
                if !s.may_send() {
                    return Some(Err("connessione chiusa"));
                }
                if s.can_send() { Some(s.send_slice(data).map_err(|_| "errore di invio")) } else { None }
            })??;
            data = &data[n..];
        }
        Ok(())
    }

    /// Legge almeno un byte; 0 = fine della connessione.
    pub fn read(&mut self, buf: &mut [u8]) -> Result<usize, &'static str> {
        let h = self.h;
        wait_in(self.fast, self.timeout_ms, |n| {
            let s = n.sockets.get_mut::<tcp::Socket>(h);
            if s.can_recv() {
                Some(s.recv_slice(buf).map_err(|_| "errore di ricezione"))
            } else if !s.may_recv() {
                Some(Ok(0))
            } else {
                None
            }
        })?
    }
}

impl Drop for TcpStream {
    fn drop(&mut self) {
        let h = self.h;
        if let Some(n) = NET.lock().as_mut() {
            n.sockets.get_mut::<tcp::Socket>(h).abort();
            n.poll();
            n.sockets.remove(h);
        }
    }
}

/// Chi c'e' nella rete locale: una domanda ARP a ogni indirizzo della propria sottorete (/24).
pub fn neighbours(ms: u64) -> Result<Vec<Ipv4Addr>, &'static str> {
    ensure_up()?;
    let me = {
        let mut g = NET.lock();
        let n = g.as_mut().ok_or("nessuna rete")?;
        n.nic.seen = Some(Vec::new());
        n.ip.ok_or("nessun indirizzo")?.address()
    };
    let o = me.octets();
    for k in 1..255u8 {
        if k == o[3] {
            continue;
        }
        wait(200, |n| {
            if !n.nic.can_send() {
                return None;
            }
            let mac = n.nic.mac;
            let mut f = [0u8; 60];
            f[..6].fill(0xFF);
            f[6..12].copy_from_slice(&mac);
            f[12..22].copy_from_slice(&[8, 6, 0, 1, 8, 0, 6, 4, 0, 1]);
            f[22..28].copy_from_slice(&mac);
            f[28..32].copy_from_slice(&o);
            f[38..42].copy_from_slice(&[o[0], o[1], o[2], k]);
            n.nic.send(f.len(), |b| b.copy_from_slice(&f));
            Some(())
        })?;
    }
    let _ = wait(ms, |_| None::<()>);
    let mut v = NET.lock().as_mut().and_then(|n| n.nic.seen.take()).unwrap_or_default();
    v.retain(|a| *a != me);
    v.sort();
    v.dedup();
    Ok(v)
}

/// Prova veloce di una porta TCP, senza bloccare il desktop.
pub fn port_open(ip: Ipv4Addr, port: u16) -> bool {
    TcpStream::open(ip, port, 700, false).is_ok()
}

/// Un ping: tempo di andata e ritorno in ms, o None se non risponde.
pub fn ping(ip: Ipv4Addr, seq: u16) -> Result<Option<u64>, &'static str> {
    ensure_up()?;
    let ident = 0x5155;
    let h = {
        let mut g = NET.lock();
        let n = g.as_mut().ok_or("nessuna rete")?;
        let rx = icmp::PacketBuffer::new(vec![icmp::PacketMetadata::EMPTY; 4], vec![0; 1024]);
        let tx = icmp::PacketBuffer::new(vec![icmp::PacketMetadata::EMPTY; 4], vec![0; 1024]);
        let mut s = icmp::Socket::new(rx, tx);
        s.bind(icmp::Endpoint::Ident(ident)).map_err(|_| "errore ICMP")?;
        n.sockets.add(s)
    };
    let t0 = interrupts::uptime_ms();
    let mut sent = false;
    let caps = ChecksumCapabilities::default();
    let r = wait(2000, |n| {
        let s = n.sockets.get_mut::<icmp::Socket>(h);
        if !sent && s.can_send() {
            let data = [0x55u8; 32];
            let repr = Icmpv4Repr::EchoRequest { ident, seq_no: seq, data: &data };
            if let Ok(buf) = s.send(repr.buffer_len(), IpAddress::Ipv4(ip)) {
                let mut p = Icmpv4Packet::new_unchecked(buf);
                repr.emit(&mut p, &caps);
                sent = true;
            }
        }
        if s.can_recv() {
            if let Ok((payload, _)) = s.recv() {
                if let Ok(p) = Icmpv4Packet::new_checked(payload) {
                    if let Ok(Icmpv4Repr::EchoReply { seq_no, .. }) = Icmpv4Repr::parse(&p, &caps) {
                        if seq_no == seq {
                            return Some(interrupts::uptime_ms() - t0);
                        }
                    }
                }
            }
        }
        None
    });
    if let Some(n) = NET.lock().as_mut() {
        n.sockets.remove(h);
    }
    Ok(r.ok())
}

#[derive(Clone)]
pub struct Status {
    pub nic: String,
    pub mac: String,
    pub link: bool,
    pub speed: u32,
    pub ip: Option<Ipv4Cidr>,
    pub gateway: Option<Ipv4Addr>,
    pub dns: Vec<Ipv4Addr>,
    pub rx: u64,
    pub tx: u64,
}

/// L'ultimo stato letto: quando qualcuno sta usando la rete si mostra quello, non "Rete assente".
static LAST: Mutex<Option<Status>> = Mutex::new(None);

pub fn status() -> Option<Status> {
    let Some(g) = NET.try_lock() else { return LAST.try_lock().and_then(|l| l.clone()) };
    let s = g.as_ref().map(|n| Status {
        nic: n.nic.name.clone(),
        mac: mac_str(&n.nic.mac),
        link: n.nic.link_up(),
        speed: n.nic.speed_mbps(),
        ip: n.ip,
        gateway: n.gateway,
        dns: n.dns_servers.clone(),
        rx: n.nic.rx_packets,
        tx: n.nic.tx_packets,
    });
    drop(g);
    if let Some(mut l) = LAST.try_lock() {
        *l = s.clone();
    }
    s
}
