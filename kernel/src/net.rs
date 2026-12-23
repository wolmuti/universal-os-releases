//! Rete: driver e1000 + stack TCP/IP smoltcp (DHCP, DNS, TCP, ICMP).
//! Tutto funziona a polling dal ciclo principale; le operazioni "bloccanti"
//! continuano a far girare rete e desktop mentre aspettano.

use crate::e1000::E1000;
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
    nic: E1000,
    iface: Interface,
    sockets: SocketSet<'static>,
    dhcp: SocketHandle,
    dns: SocketHandle,
    pub ip: Option<Ipv4Cidr>,
    pub gateway: Option<Ipv4Addr>,
    pub dns_servers: Vec<Ipv4Addr>,
    next_port: u16,
    pub dhcp_since: u64,
    closing: Vec<(SocketHandle, u64)>,
}

pub static NET: Mutex<Option<Net>> = Mutex::new(None);

fn now() -> Instant {
    Instant::from_millis(interrupts::uptime_ms() as i64)
}

pub struct RxTok(Vec<u8>);
pub struct TxTok<'a>(&'a mut E1000);

impl phy::RxToken for RxTok {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R {
        f(&self.0)
    }
}

impl phy::TxToken for TxTok<'_> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R {
        self.0.send(len, f)
    }
}

impl Device for E1000 {
    type RxToken<'a> = RxTok;
    type TxToken<'a> = TxTok<'a>;

    fn receive(&mut self, _t: Instant) -> Option<(RxTok, TxTok<'_>)> {
        loop {
            let p = self.recv()?;
            if !p.is_empty() {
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
        c.max_transmission_unit = 1514;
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

/// Cerca una scheda di rete supportata e avvia lo stack. Restituisce le righe di stato.
pub fn init() -> Vec<(bool, String)> {
    let mut out = Vec::new();
    let devs = pci::scan();
    let nics: Vec<_> = devs.iter().filter(|d| d.class == 0x02).collect();
    let Some((d, name)) = nics.iter().find_map(|d| crate::e1000::supported(d).map(|n| (*d, n))) else {
        if let Some(d) = nics.first() {
            out.push((false, format!("Rete: scheda {:04x}:{:04x} non supportata (serve una Intel PRO/1000 / e1000)", d.vendor, d.device)));
        } else {
            out.push((false, String::from("Rete: nessuna scheda di rete trovata")));
        }
        return out;
    };
    let Some(mut nic) = E1000::init(d, name) else {
        out.push((false, format!("Rete: inizializzazione di {name} non riuscita")));
        return out;
    };
    let mac = nic.mac;
    let mut cfg = Config::new(HardwareAddress::Ethernet(EthernetAddress(mac)));
    cfg.random_seed = crate::random::u64();
    let iface = Interface::new(cfg, &mut nic, now());
    let mut sockets = SocketSet::new(vec![]);
    let dhcp = sockets.add(dhcpv4::Socket::new());
    let dns = sockets.add(dns::Socket::new(&[], vec![]));
    out.push((true, format!("Rete: {} ({}), MAC {}", name, if nic.link_up() { "cavo collegato" } else { "cavo scollegato" }, mac_str(&mac))));
    *NET.lock() = Some(Net {
        nic,
        iface,
        sockets,
        dhcp,
        dns,
        ip: None,
        gateway: None,
        dns_servers: Vec::new(),
        next_port: 49152 + (crate::random::u64() % 10000) as u16,
        dhcp_since: interrupts::uptime_ms(),
        closing: Vec::new(),
    });
    out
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

    /// Fa avanzare la rete; true se qualche socket ha cambiato stato.
    pub fn poll(&mut self) -> bool {
        let t = now();
        let mut changed = false;
        // Finche' arrivano pacchetti si continua, ma senza esagerare.
        for _ in 0..8 {
            if self.iface.poll(t, &mut self.nic, &mut self.sockets) != smoltcp::iface::PollResult::SocketStateChanged {
                break;
            }
            changed = true;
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
        match ev {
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
                self.dns_servers = dns_list;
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

    pub fn nic(&self) -> &E1000 {
        &self.nic
    }
}

/// Da chiamare spesso dal ciclo principale.
pub fn poll() {
    let changed = NET.try_lock().as_mut().and_then(|g| g.as_mut()).map(|n| n.poll()).unwrap_or(false);
    if changed {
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
pub fn wait<T>(timeout_ms: u64, mut f: impl FnMut(&mut Net) -> Option<T>) -> Result<T, &'static str> {
    let t0 = interrupts::uptime_ms();
    loop {
        {
            let mut g = NET.lock();
            let n = g.as_mut().ok_or("nessuna scheda di rete")?;
            n.poll();
            if let Some(r) = f(n) {
                return Ok(r);
            }
        }
        if interrupts::uptime_ms() > t0 + timeout_ms {
            return Err("tempo scaduto");
        }
        crate::gui::poll();
        crate::process::relax();
    }
}

/// Imposta a mano i server DNS (sostituisce quelli del DHCP fino al prossimo rinnovo).
pub fn set_dns(list: &[Ipv4Addr]) -> Result<(), &'static str> {
    let mut g = NET.lock();
    let n = g.as_mut().ok_or("nessuna rete")?;
    n.dns_servers = list.to_vec();
    let servers: Vec<IpAddress> = list.iter().map(|&a| IpAddress::Ipv4(a)).collect();
    let h = n.dns;
    n.sockets.get_mut::<dns::Socket>(h).update_servers(&servers);
    Ok(())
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
}

impl TcpStream {
    pub fn connect(ip: Ipv4Addr, port: u16) -> Result<TcpStream, &'static str> {
        ensure_up()?;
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
        let s = TcpStream { h, timeout_ms: 15_000 };
        let r = wait(10_000, |n| {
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
            let n = wait(self.timeout_ms, |n| {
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
        wait(self.timeout_ms, |n| {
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

#[derive(Debug)]
pub struct IoErr(pub &'static str);

impl core::fmt::Display for IoErr {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.write_str(self.0)
    }
}

impl core::error::Error for IoErr {}

impl embedded_io::Error for IoErr {
    fn kind(&self) -> embedded_io::ErrorKind {
        embedded_io::ErrorKind::Other
    }
}

impl embedded_io::ErrorType for TcpStream {
    type Error = IoErr;
}

impl embedded_io::Read for TcpStream {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, IoErr> {
        TcpStream::read(self, buf).map_err(IoErr)
    }
}

impl embedded_io::Write for TcpStream {
    fn write(&mut self, buf: &[u8]) -> Result<usize, IoErr> {
        self.write_all(buf).map_err(IoErr)?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> Result<(), IoErr> {
        Ok(())
    }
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

pub fn status() -> Option<Status> {
    let g = NET.try_lock()?;
    let n = g.as_ref()?;
    Some(Status {
        nic: n.nic.name.clone(),
        mac: mac_str(&n.nic.mac),
        link: n.nic.link_up(),
        speed: n.nic.speed_mbps(),
        ip: n.ip,
        gateway: n.gateway,
        dns: n.dns_servers.clone(),
        rx: n.nic.rx_packets,
        tx: n.nic.tx_packets,
    })
}
