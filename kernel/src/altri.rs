//! I comandi di Linux, Windows (cmd e PowerShell) e Mac nel Terminale. Ogni riga ha tre strade: un
//! comando nostro con lo stesso effetto, la shell (con le funzioni di tools/linux/osu-comandi, che
//! traducono i comandi degli altri sistemi) o una spiegazione, quando qui quella cosa non esiste.
//! Non usa il resto del kernel: lo prova tools/prova-comandi.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[derive(Debug, Clone, PartialEq)]
pub enum To {
    /// Un comando nostro.
    Ours(String),
    /// Una riga per la shell.
    Shell(String),
    /// Una riga per la shell, che finisce negli appunti.
    Clip(String),
    /// Una nostra finestra.
    Window(&'static str),
    /// Un file, un indirizzo o un programma da aprire.
    Start(String),
    /// Una spiegazione, in italiano e in inglese.
    Say(String, String),
}

/// Comandi di cmd che diventano funzioni `w_` della shell, con le barre rovesciate nei percorsi.
const WINDOWS: &[&str] = &[
    "dir", "copy", "xcopy", "robocopy", "move", "del", "erase", "rd", "md", "type", "ren", "findstr", "fc", "comp", "where", "tree", "attrib", "icacls", "set", "vol", "timeout", "mklink", "tzutil", "chcp", "taskkill",
];
/// Righe di cmd che qui non cambiano nulla.
const NOTHING: &[&str] = &["title", "color", "rem", "pause", "setlocal", "endlocal", "verify", "prompt", "mode", "doskey"];
/// Comandi del Mac: funzioni `m_`.
const MAC: &[&str] = &["md5", "shasum", "ditto", "vm_stat", "uuidgen", "caffeinate", "mdls"];
/// PowerShell: nome e abbreviazione; funzioni `p_`.
const POWER: &[(&str, &str)] = &[
    ("get-childitem", "gci"), ("get-content", "gc"), ("set-content", "sc"), ("add-content", "ac"), ("copy-item", "cpi"), ("move-item", "mi"), ("remove-item", "ri"), ("new-item", "ni"), ("rename-item", "rni"), ("get-date", ""),
    ("write-output", ""), ("write-host", ""), ("select-string", "sls"), ("test-path", ""), ("sort-object", ""), ("select-object", "select"), ("measure-object", "measure"), ("start-sleep", ""), ("get-uptime", ""), ("new-guid", ""),
    ("get-process", "gps"), ("get-location", "gl"), ("out-file", ""),
];
/// Nomi di Linux che sono anche nostri: con le opzioni vale quello di Linux.
const SHARED: &[&str] = &["ls", "cat", "mkdir", "rm", "cp", "mv", "ps", "kill", "chmod", "echo", "uptime", "whoami", "pwd", "nslookup", "find", "ping", "wget"];
/// Cose che qui non ci sono; il numero dice che cosa rispondere (WHY).
const NONE: &[(&str, usize)] = &[
    ("reg", 0), ("regedit", 0), ("regsvr32", 0), ("gpupdate", 0), ("gpresult", 0), ("gpedit.msc", 0), ("bcdedit", 0), ("wmic", 0), ("sfc", 0), ("dism", 0), ("bootrec", 0), ("vssadmin", 0), ("assoc", 0), ("ftype", 0), ("subst", 0),
    ("schtasks", 0), ("at", 0), ("powercfg", 0), ("cipher", 0), ("compact", 0), ("manage-bde", 0), ("get-wmiobject", 0), ("get-ciminstance", 0), ("set-executionpolicy", 0), ("where-object", 0), ("foreach-object", 0), ("setx", 0),
    ("net", 0), ("msg", 0), ("fsutil", 0), ("driverquery", 0), ("eventvwr", 0), ("slmgr", 0),
    ("defaults", 1), ("launchctl", 1), ("osascript", 1), ("csrutil", 1), ("spctl", 1), ("codesign", 1), ("xcode-select", 1), ("xcodebuild", 1), ("nvram", 1), ("dscl", 1), ("mdutil", 1), ("hdiutil", 1), ("sips", 1), ("textutil", 1),
    ("plutil", 1), ("pmset", 1), ("say", 1), ("afplay", 1), ("tmutil", 1), ("scutil", 1), ("kextstat", 1), ("fdesetup", 1), ("dscacheutil", 1),
    ("systemctl", 2), ("service", 2), ("journalctl", 2), ("modprobe", 2), ("insmod", 2), ("rmmod", 2), ("grub-install", 2), ("update-grub", 2), ("iptables", 2), ("ufw", 2), ("crontab", 2), ("chroot", 2),
    ("format", 3), ("chkdsk", 3), ("diskpart", 3), ("mkfs", 3), ("fdisk", 3), ("parted", 3), ("label", 3), ("defrag", 3), ("mount", 4), ("umount", 4),
    ("useradd", 5), ("adduser", 5), ("userdel", 5), ("usermod", 5), ("passwd", 5), ("groupadd", 5),
    ("tracert", 6), ("traceroute", 6), ("pathping", 6), ("mtr", 6), ("nmap", 6), ("tcpdump", 6),
];
const WHY: [(&str, &str); 7] = [
    ("comanda una parte di Windows che in Universal OS non c'è.", "controls a part of Windows that does not exist in Universal OS."),
    ("comanda una parte di macOS che in Universal OS non c'è.", "controls a part of macOS that does not exist in Universal OS."),
    ("comanda servizi di Linux che in Universal OS non ci sono: il sistema ha un nucleo suo.", "controls Linux services that do not exist in Universal OS: the system has its own kernel."),
    ("qui si fa da Utilità disco, che chiede conferma prima di cancellare. 'dischi' mostra i dischi.", "is done in Disk utility here, which asks before erasing. 'disks' shows the disks."),
    ("qui non serve: i dischi esterni compaiono da soli in Esplora. 'espelli' li prepara per essere staccati.", "is not needed here: external disks appear in Files by themselves. 'eject' gets them ready to be unplugged."),
    ("qui si fa dal Pannello di controllo, voce Utenti.", "is done in the Control panel here, under Users."),
    ("qui non funziona. Per vedere se un computer risponde usa 'ping'.", "does not work here. To see whether a computer answers use 'ping'."),
];
/// Programmi da riga di comando che si prendono dallo Store.
const STORE: &[&str] = &["git", "ssh", "scp", "sftp", "rsync", "python3", "node", "npm", "gcc", "g++", "make", "cmake", "zip", "ffmpeg", "tmux", "jq", "php", "ruby", "java", "sqlite3", "screen", "convert", "pandoc", "perl", "gdb", "go", "cargo"];

/// Un pezzo della riga e l'operatore che lo segue: | || & && ;
struct Seg {
    text: String,
    op: String,
}

/// Divide la riga agli operatori fuori dalle virgolette.
fn split(line: &str) -> Vec<Seg> {
    let (mut v, mut cur, mut q) = (Vec::new(), String::new(), None);
    let mut it = line.chars().peekable();
    while let Some(c) = it.next() {
        match q {
            Some(x) => {
                if x == c {
                    q = None;
                }
                cur.push(c);
            }
            None => match c {
                '"' | '\'' => {
                    q = Some(c);
                    cur.push(c);
                }
                // 2>&1 non e' una fine.
                '&' if cur.ends_with('>') || it.peek() == Some(&'>') => cur.push(c),
                '|' | '&' | ';' => {
                    let mut op = String::from(c);
                    if c != ';' && it.peek() == Some(&c) {
                        op.push(c);
                        it.next();
                    }
                    v.push(Seg { text: core::mem::take(&mut cur).trim().to_string(), op });
                }
                _ => cur.push(c),
            },
        }
    }
    v.push(Seg { text: cur.trim().to_string(), op: String::new() });
    v
}

/// Le parole, con le virgolette al loro posto.
fn tokens(s: &str) -> Vec<String> {
    let (mut v, mut cur, mut q) = (Vec::new(), String::new(), None);
    for c in s.chars() {
        match q {
            None if c.is_whitespace() => {
                if !cur.is_empty() {
                    v.push(core::mem::take(&mut cur));
                }
                continue;
            }
            None if c == '"' || c == '\'' => q = Some(c),
            Some(x) if x == c => q = None,
            _ => {}
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        v.push(cur);
    }
    v
}

fn bare(s: &str) -> &str {
    s.trim_matches(['"', '\''])
}

/// C'e' un > o un < fuori dalle virgolette?
fn redirected(s: &str) -> bool {
    tokens(s).iter().any(|t| !t.starts_with(['"', '\'']) && t.contains(['<', '>']))
}

/// Il comando (minuscolo, senza .exe) e i suoi argomenti. `dir/s` si scrive anche attaccato.
fn word(seg: &str) -> (String, &str) {
    let seg = seg.trim();
    let end = seg.find(char::is_whitespace).unwrap_or(seg.len());
    let (w, rest) = (&seg[..end], seg[end..].trim());
    if let Some(i) = w.find('/').filter(|&i| i > 0) {
        let l = w[..i].to_lowercase();
        if WINDOWS.contains(&&*l) {
            return (l, seg[i..].trim());
        }
    }
    let l = w.to_lowercase();
    (l.strip_suffix(".exe").map(String::from).unwrap_or(l), rest)
}

/// Un percorso di Windows visto da qui: C:\Users\x e D: sono i documenti, Z: tutto il sistema.
pub fn path(p: &str) -> String {
    let quoted = p.starts_with(['"', '\'']);
    let b = bare(p).replace('\\', "/");
    let l = b.to_ascii_lowercase();
    let out = if let Some(r) = l.starts_with("c:/users/").then(|| &b[9..]).filter(|r| !r.is_empty()) {
        let rest = r.split_once('/').map_or("", |x| x.1);
        let (first, more) = rest.split_once('/').map_or((rest, String::new()), |(a, m)| (a, format!("/{m}")));
        let first = match &*first.to_ascii_lowercase() {
            "documents" => "Documenti",
            "downloads" => "Scaricati",
            "pictures" => "Immagini",
            "music" => "Musica",
            "desktop" => "Scrivania",
            _ => first,
        };
        if first.is_empty() { String::from("/dati") } else { format!("/dati/{first}{more}") }
    } else if l.len() >= 2 && l.as_bytes()[1] == b':' && matches!(l.as_bytes()[0], b'c' | b'd' | b'z') {
        let r = b[2..].trim_start_matches('/');
        let base = match l.as_bytes()[0] {
            b'c' => "$HOME/Windows",
            b'd' => "/dati",
            _ => "",
        };
        if r.is_empty() { String::from(if base.is_empty() { "/" } else { base }) } else { format!("{base}/{r}") }
    } else {
        b
    };
    if quoted { format!("\"{out}\"") } else { out }
}

/// %NOME% diventa ${NOME}; %USERPROFILE% sono i documenti.
fn percent(s: &str) -> String {
    let (mut out, mut rest) = (String::new(), s);
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        match rest.find('%') {
            Some(j) if j > 0 && rest[..j].chars().all(|c| c.is_alphanumeric() || c == '_') => {
                match &*rest[..j].to_uppercase() {
                    "USERPROFILE" | "HOMEPATH" | "PUBLIC" => out.push_str("/dati"),
                    "TEMP" | "TMP" => out.push_str("/tmp"),
                    "USERNAME" => out.push_str("${USER}"),
                    "COMPUTERNAME" => out.push_str("${HOSTNAME}"),
                    "CD" => out.push_str("$PWD"),
                    "OS" => out.push_str("UniversalOS"),
                    n => out.push_str(&format!("${{{n}}}")),
                }
                rest = &rest[j + 1..];
            }
            _ => out.push('%'),
        }
    }
    out + rest
}

/// Gli argomenti di un comando di cmd, pronti per la shell.
fn windows_args(name: &str, args: &str) -> String {
    // Qui il filtro lo legge il comando, non la shell; in find e findstr il testo cercato resta com'e'.
    let globs = matches!(name, "ren" | "dir" | "del" | "erase" | "where");
    let mut text = matches!(name, "find" | "findstr");
    let mut one = |a: &String| {
        let low = a.to_ascii_lowercase();
        if low.ends_with(">nul") {
            return format!("{}/dev/null", &a[..a.len() - 3]);
        }
        if low == "nul" {
            return String::from("/dev/null");
        }
        let given = name == "findstr" && low.starts_with("/c:");
        if given || (a.starts_with('/') && a[1..].split([':', '-']).next().is_some_and(|o| o.len() <= 3 && !o.contains('/'))) {
            text &= !given;
            return a.clone();
        }
        if core::mem::take(&mut text) {
            return a.clone();
        }
        let p = path(a);
        if globs && !p.starts_with('"') && p.contains(['*', '?']) { format!("\"{p}\"") } else { p }
    };
    // `/s/b` sono due opzioni.
    let glued = |a: &String| a.starts_with('/') && a.len() > 2 && a[1..].split('/').all(|o| o.len() == 1);
    let parts = tokens(&percent(args)).into_iter().flat_map(|a| if glued(&a) { a[1..].split('/').map(|o| format!("/{o}")).collect() } else { alloc::vec![a] }).collect::<Vec<_>>();
    parts.iter().map(one).collect::<Vec<_>>().join(" ")
}

/// Senza il /d di `cd /d D:\cartella`.
fn no_drive(a: &str) -> &str {
    a.strip_prefix("/d ").or(a.strip_prefix("/D ")).unwrap_or(a)
}

/// Il pezzo tradotto per la shell, se e' un comando di altri sistemi.
fn piece(seg: &str) -> Option<String> {
    let (name, args) = word(seg);
    let first = args.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    let slash = first.starts_with('/') && (2..=3).contains(&first.len());
    let w = |n: &str| Some(format!("w_{n} {}", windows_args(n, args)).trim().into());
    match &*name {
        "find" if slash || first.starts_with('"') => return w("find"),
        "sort" if first == "/r" => return w("sort"),
        "date" | "time" if first == "/t" => return Some(format!("w_{name}")),
        "cd" | "chdir" => return Some(format!("cd {}", windows_args("cd", no_drive(args)))),
        "rmdir" if args.contains('\\') || args.to_ascii_lowercase().split_whitespace().any(|a| a == "/s" || a == "/q") => return w("rd"),
        "mkdir" if args.contains('\\') => return w("md"),
        // Due nomi semplici: basta il nostro, che accetta anche gli spazi.
        "rename" if args.contains(['*', '\\']) => return w("ren"),
        "more" | "less" => return Some(format!("cat {}", windows_args("type", args)).trim().into()),
        "echo" if args.contains('%') => return Some(format!("echo {}", percent(args))),
        "tasklist" => return Some("ps".into()),
        "killall" if !args.starts_with('-') => return Some(format!("m_killall {args}")),
        "sysctl" if ["-n", "hw.", "machdep", "kern."].iter().any(|k| args.contains(k)) => return Some(format!("m_sysctl {args}")),
        n if NOTHING.contains(&n) => return Some("w_niente".into()),
        _ => {}
    }
    if WINDOWS.contains(&&*name) {
        return w(&name);
    }
    if MAC.contains(&&*name) {
        return Some(format!("m_{name} {args}").trim().into());
    }
    let (n, _) = POWER.iter().find(|(n, a)| *n == name || (!a.is_empty() && *a == name))?;
    let n = match *n {
        "write-host" => "write-output",
        "out-file" => "set-content",
        n => n,
    };
    let args = tokens(&args.replace("$env:", "$")).iter().map(|a| if a.contains('\\') || a[1..].starts_with(':') { path(a) } else { a.clone() }).collect::<Vec<_>>().join(" ");
    Some(format!("p_{} {args}", n.replace('-', "")).trim().into())
}

fn say(name: &str, i: usize) -> To {
    To::Say(format!("'{name}' {}", WHY[i].0), format!("'{name}' {}", WHY[i].1))
}

fn tell(it: &str, en: &str) -> Option<To> {
    Some(To::Say(it.into(), en.into()))
}

/// Il file in Scaricati per un indirizzo.
fn saved(url: &str) -> String {
    let u = url.split(['?', '#']).next().unwrap_or("");
    let n = u.split_once("://").map_or(u, |x| x.1).rsplit_once('/').map_or("", |x| x.1);
    format!("/dati/Scaricati/{}", if n.is_empty() { "index.html" } else { n })
}

/// Il valore dell'opzione, per esempio `-o file`.
fn value<'a>(t: &'a [String], names: &[&str]) -> Option<&'a str> {
    let i = t.iter().position(|a| names.contains(&&**a) || names.contains(&&*a.to_ascii_lowercase()))?;
    t.get(i + 1).map(|s| bare(s))
}

/// I comandi, soli su una riga, che qui hanno un equivalente nostro.
fn single(seg: &str, root: bool, has: &dyn Fn(&str) -> bool) -> Option<To> {
    let (name, args) = word(seg);
    let n = &*name;
    let t = tokens(args);
    let low: Vec<String> = t.iter().map(|a| a.to_ascii_lowercase()).collect();
    let sub = low.first().map(|s| &**s).unwrap_or("");
    let ours = |s: &str| Some(To::Ours(s.into()));
    let with = |c: &str, a: &str| Some(To::Ours(format!("{c} {a}").trim().into()));
    // Gli argomenti che non sono opzioni.
    let plain: Vec<&str> = t.iter().map(|a| bare(a)).filter(|a| !a.starts_with('-') && !(a.starts_with('/') && a.len() <= 3)).collect();
    let last = plain.last().copied().unwrap_or("");
    let quoted = |p: &str| format!("\"{}\"", path(p));
    if sub == "/?" {
        return with("aiuto", n);
    }
    match n {
        "man" | "get-help" | "tldr" if !args.is_empty() => return with("aiuto", bare(&t[0])),
        "cmd" | "powershell" | "pwsh" | "bash" | "zsh" | "sh" if matches!(sub, "/c" | "-c" | "-command" | "/k") => {
            let inner = args[t[0].len()..].trim();
            let wrapped = inner.len() > 1 && inner.starts_with(['"', '\'']) && inner.ends_with(&inner[..1]);
            let inner = if wrapped { &inner[1..inner.len() - 1] } else { inner };
            return translate(inner, root, has).or_else(|| ours(inner));
        }
        "cmd" | "powershell" | "pwsh" | "zsh" | "bash" if args.is_empty() => {
            return tell("Sei già nel posto giusto: qui puoi scrivere i comandi di Windows, Mac e Linux.", "You are already in the right place: here you can type Windows, Mac and Linux commands.");
        }
        "sudo" | "doas" | "runas" => {
            if root && !args.is_empty() {
                return translate(args, root, has).or_else(|| ours(args));
            }
            return tell("Per i comandi da amministratore scrivi prima 'admin', poi il comando.", "For administrator commands first type 'admin', then the command.");
        }
        "su" if args.is_empty() || args == "-" => return ours("admin"),
        // Rete
        "ipconfig" if matches!(sub, "/flushdns" | "/release" | "/renew") => return tell("Qui non serve: l'indirizzo e i nomi si aggiornano da soli.", "Not needed here: the address and the names refresh by themselves."),
        "ipconfig" | "netsh" | "networksetup" | "get-netipaddress" | "get-netadapter" | "getmac" | "iwconfig" | "nmcli" | "arp" | "route" => return ours("rete"),
        "ifconfig" | "netstat" | "ss" if args.is_empty() => return ours("rete"),
        "ip" if matches!(sub, "" | "a" | "addr" | "address" | "r" | "route" | "link") => return ours("rete"),
        "ping" if t.len() > 1 => return with("ping", last),
        "test-connection" => return with("ping", last),
        "resolve-dnsname" | "dig" | "host" => return with("risolvi", last),
        "wget" | "curl" | "invoke-webrequest" | "iwr" => {
            let url = value(&t, &["-uri"]).or_else(|| t.iter().map(|a| bare(a)).find(|a| a.contains("://"))).unwrap_or("");
            let to = match n {
                "wget" => t.iter().position(|a| a == "-O").and_then(|i| t.get(i + 1)).map(|s| bare(s)),
                "curl" => t.iter().position(|a| a == "-o" || a == "--output").and_then(|i| t.get(i + 1)).map(|s| bare(s)),
                _ => value(&t, &["-outfile"]),
            };
            let keep = to.is_some() || n != "curl" || t.iter().any(|a| a == "-O");
            if !url.is_empty() && keep && to != Some("-") && (!has(n) || t.len() <= 3) {
                return with("scarica", &format!("{url} {}", to.map(path).unwrap_or_else(|| saved(url))));
            }
            if n == "curl" && !has(n) && !url.is_empty() {
                return Some(To::Shell(format!("wget -q -O - \"{url}\"")));
            }
        }
        // Sistema
        "ver" | "winver" | "sw_vers" | "system_profiler" | "msinfo32" | "systeminfo" | "get-computerinfo" | "lsb_release" | "hostnamectl" => return ours("info"),
        "lscpu" if !has(n) => return ours("cpu"),
        "lspci" | "devmgmt.msc" if !has(n) => return ours("pci"),
        "lsblk" | "blkid" | "get-disk" | "get-volume" | "get-psdrive" => return ours("dischi"),
        "lsusb" if !has(n) => return ours("usb"),
        "mount" if args.is_empty() => return Some(To::Shell("df -h".into())),
        "diskutil" => {
            return match sub {
                "list" | "info" | "" => ours("dischi"),
                "eject" | "unmount" | "unmountdisk" => with("espelli", last),
                _ => Some(say(n, 3)),
            };
        }
        "eject" => return with("espelli", last),
        "tasklist" | "get-process" | "gps" => return ours("ps"),
        "top" | "taskmgr" => return Some(To::Window("attivita")),
        "time" if args.is_empty() => return Some(To::Shell("w_time".into())),
        "bc" if args.is_empty() => return Some(To::Window("calcolatrice")),
        "alias" => return tell("Gli alias non ci sono: 'aiuto' mostra i comandi e i loro altri nomi.", "Aliases are not available: 'help' shows the commands and their other names."),
        "netstat" => return Some(To::Shell(format!("netstat {args} 2>/dev/null"))),
        "hostname" if args == "-I" => return ours("rete"),
        "htop" | "btop" if !has(n) => return Some(To::Window("attivita")),
        "taskkill" | "stop-process" | "spps" => {
            let pid = value(&t, &["/pid", "-id"]).or(Some(last).filter(|_| n != "taskkill")).filter(|p| p.parse::<u32>().is_ok());
            if let Some(p) = pid {
                return with("uccidi", p);
            }
            if n != "taskkill" {
                return Some(To::Shell(format!("m_killall {last}")));
            }
        }
        "kill" if t.len() == 2 && sub.starts_with('-') && last.parse::<u32>().is_ok() => return with("uccidi", last),
        "shutdown" if !args.is_empty() => {
            let is = |c: &str| low.iter().any(|a| a.len() == 2 && a.starts_with(['/', '-']) && a.ends_with(c));
            let timed = value(&t, &["/t", "-t"]).is_some_and(|v| v != "0") || low.iter().any(|a| (a.starts_with('+') && a != "+0") || a.contains(':'));
            if is("a") || is("c") || timed {
                return tell("Lo spegnimento a tempo non c'è: 'shutdown /s' spegne subito, 'shutdown /r' riavvia.", "Timed shutdown is not available: 'shutdown /s' turns off at once, 'shutdown /r' restarts.");
            }
            if is("r") || is("g") {
                return ours("riavvia");
            }
            let off = is("s") || is("p") || is("h") || low.iter().any(|a| a == "now" || a == "+0");
            return if off { ours("spegni") } else { with("aiuto", "spegni") };
        }
        "poweroff" | "halt" | "stop-computer" => return ours("spegni"),
        "restart-computer" => return ours("riavvia"),
        "init" | "systemctl" if matches!(sub, "0" | "poweroff") => return ours("spegni"),
        "init" | "systemctl" if matches!(sub, "6" | "reboot") => return ours("riavvia"),
        "exit" | "logout" | "logoff" | "quit" => return Some(To::Window("chiudi")),
        "clear-host" => return ours("pulisci"),
        "history" | "get-history" => return tell("Le frecce su e giù riprendono i comandi già scritti.", "The up and down arrows bring back the commands you typed."),
        "softwareupdate" | "wuauclt" | "usoclient" => return ours("aggiorna"),
        "screencapture" | "snippingtool" | "gnome-screenshot" | "scrot" => return ours("schermata"),
        "mdfind" | "locate" => return with("cerca", args.strip_prefix("-name ").unwrap_or(args)),
        "pbpaste" | "get-clipboard" | "gcb" => return ours("appunti"),
        "set-clipboard" | "scb" if !args.is_empty() => return with("appunti", bare(value(&t, &["-value"]).unwrap_or(args))),
        "get-filehash" => return with("impronta", &quoted(last)),
        "certutil" if sub == "-hashfile" => return with("impronta", &quoted(plain.first().copied().unwrap_or(""))),
        "lpr" | "lp" | "out-printer" => return with("stampa", &quoted(last)),
        "lpstat" | "lpq" => return Some(To::Window("stampanti")),
        // Aprire
        "notepad" | "nano" | "vi" | "vim" | "nvim" | "emacs" | "pico" | "ed" | "textedit" | "gedit" | "code" => {
            return if last.is_empty() { Some(To::Window("note")) } else { with("modifica", &quoted(last)) };
        }
        "calc" if args.is_empty() => return Some(To::Window("calcolatrice")),
        "control" | "ms-settings:" => return Some(To::Window("pannello")),
        "appwiz.cpl" => return Some(To::Window("programmi")),
        "explorer" | "finder" => return Some(if last.is_empty() { To::Window("file") } else { To::Start(path(last)) }),
        "start" | "xdg-open" | "invoke-item" | "ii" | "start-process" | "saps" => {
            // Il primo argomento fra virgolette di `start` e' il titolo della finestra.
            let skip = (n == "start" && t.len() > 1 && t[0].starts_with('"')) as usize;
            return Some(plain.get(skip).map_or(To::Window("file"), |p| To::Start(path(p))));
        }
        "open" if sub.starts_with('-') || args.contains("://") || sub == "." => return Some(To::Start(path(value(&t, &["-a"]).unwrap_or(last)))),
        // Programmi
        "apt" | "apt-get" | "aptitude" | "dnf" | "yum" | "zypper" | "apk" | "snap" | "flatpak" | "brew" | "port" | "winget" | "choco" | "scoop" | "pacman" => {
            if root && has(n) {
                return None;
            }
            // `pacman -S vlc` ha il nome subito dopo l'opzione.
            let name = plain.get(!sub.starts_with('-') as usize).copied().unwrap_or("").to_ascii_lowercase();
            return match sub {
                "install" | "add" | "-s" if !name.is_empty() => with("store installa", &name),
                "remove" | "uninstall" | "purge" | "-r" if !name.is_empty() => with("store togli", &name),
                "search" | "find" if !name.is_empty() => with("store cerca", &name),
                "update" | "upgrade" | "full-upgrade" | "dist-upgrade" | "refresh" | "-syu" => ours("store aggiorna"),
                "list" => Some(To::Window("programmi")),
                _ => with("aiuto", "store"),
            };
        }
        // Un file solo: il nostro 'rm' ne tiene una copia, se e' un documento.
        "del" | "erase" if t.len() == 1 && !args.contains(['*', '?', '%']) && !sub.starts_with('/') => return with("rm", &quoted(last)),
        "dir" if t.is_empty() || (t.len() == 1 && plain.len() == 1 && !args.contains(['*', '?', '%'])) => return with("ls", &path(args)),
        "cd" | "chdir" | "set-location" | "sl" => return with("cd", &path(&percent(no_drive(args)))),
        "cd.." => return ours("cd .."),
        "cd\\" | "cd/" => return ours("cd /"),
        "c:" | "d:" | "z:" if args.is_empty() => return with("cd", &path(n)),
        _ => {}
    }
    if let Some((_, i)) = NONE.iter().find(|x| x.0 == n || (x.0 == "mkfs" && n.starts_with("mkfs."))) {
        return Some(say(n, *i));
    }
    if STORE.contains(&n) && !has(n) {
        let p = match n {
            "ssh" | "scp" | "sftp" => "openssh-client",
            "java" => "default-jre",
            "node" => "nodejs",
            "convert" => "imagemagick",
            "go" => "golang",
            n => n,
        };
        return Some(To::Say(format!("'{n}' si aggiunge dallo Store: scrivi 'store installa {p}'."), format!("'{n}' comes from the Store: type 'store install {p}'.")));
    }
    None
}

/// `echo ciao > cartella\file` e `comando > nul`: il file e' scritto come in Windows, il comando no.
fn written(seg: &str) -> Option<String> {
    let (mut next, mut any) = (false, false);
    let v: Vec<String> = tokens(seg).into_iter().map(|a| {
        let n = a.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches('>').len();
        let (head, file) = a.split_at(if a.contains('>') { a.len() - n } else { 0 });
        let here = !file.is_empty() && (next || head.ends_with('>'));
        next = head.ends_with('>') && file.is_empty();
        if here && (file.contains('\\') || file.as_bytes().get(1) == Some(&b':') || file.eq_ignore_ascii_case("nul")) {
            any = true;
            return format!("{head}{}", if file.eq_ignore_ascii_case("nul") { "/dev/null".into() } else { path(file) });
        }
        a
    }).collect();
    any.then(|| v.join(" "))
}

/// La riga con i comandi di altri sistemi tradotti, se ce ne sono.
fn shell(v: Vec<Seg>) -> Option<String> {
    let (mut out, mut any) = (String::new(), false);
    for s in v {
        let p = piece(&s.text).or_else(|| written(&s.text));
        // In cmd `a & b` fa prima uno e poi l'altro.
        let op = if p.is_some() && s.op == "&" { ";" } else { &s.op };
        any |= p.is_some();
        out.push_str(&p.unwrap_or(s.text));
        if !op.is_empty() {
            out.push_str(&format!(" {op} "));
        }
    }
    any.then(|| out.trim().into())
}

/// Che cosa fare di una riga; None: e' gia' un comando di questo sistema, o non lo conosce nessuno.
/// `has` dice se c'e' un programma Linux con quel nome.
pub fn translate(line: &str, root: bool, has: &dyn Fn(&str) -> bool) -> Option<To> {
    let line = line.trim();
    if line.is_empty() || line.starts_with(['.', '/']) {
        return None;
    }
    let mut v = split(line);
    // `comando | clip`
    if v.len() > 1 && matches!(&*word(&v[v.len() - 1].text).0, "clip" | "pbcopy" | "set-clipboard" | "scb") {
        v.pop();
        let n = v.len() - 1;
        v[n].op.clear();
        let same = v.iter().map(|s| format!("{} {} ", s.text, s.op)).collect::<String>();
        return Some(To::Clip(shell(v).unwrap_or_else(|| same.trim().into())));
    }
    if v.len() == 1 && !redirected(line) {
        if let Some(t) = single(line, root, has) {
            return Some(t);
        }
        if let Some(p) = piece(line) {
            return Some(To::Shell(p));
        }
        let (name, args) = word(line);
        let t = tokens(args);
        let options = t.iter().any(|a| a.starts_with('-') && a.len() > 1 || a.contains(['*', '?', '$', '~', '`']));
        let many = match &*name {
            "cp" | "mv" => t.len() > 2,
            "ls" | "cat" | "rm" | "mkdir" => t.len() > 1,
            "echo" => args.contains(['"', '\'']),
            _ => false,
        };
        let linux = match &*name {
            "find" => args.starts_with(['.', '/', '-', '~']),
            _ => options || many,
        };
        return (linux && SHARED.contains(&&*name) && has(&name)).then(|| To::Shell(line.into()));
    }
    // Una riga con | > && la capisce la shell, se comincia con qualcosa che conosce.
    let (first, _) = word(&v[0].text);
    shell(v).or_else(|| (has(&first) || ["for", "while", "if", "export"].contains(&&*first)).then(|| line.into())).map(To::Shell)
}

/// I nomi che si possono scrivere, per il tasto Tab.
pub fn names() -> impl Iterator<Item = &'static str> {
    const MORE: [&str; 18] = ["ipconfig", "tasklist", "systeminfo", "notepad", "explorer", "shutdown", "winget", "start", "sw_vers", "diskutil", "pbcopy", "pbpaste", "mdfind", "screencapture", "softwareupdate", "brew", "apt", "sudo"];
    WINDOWS.iter().copied().chain(MAC.iter().copied()).chain(POWER.iter().map(|x| x.0)).chain(MORE)
}

/// Per l'aiuto: gruppo ed esempi.
pub fn examples() -> [(&'static str, &'static str); 4] {
    [
        ("Windows", "dir copy move del ren md rd type find findstr xcopy tree fc tasklist taskkill ipconfig systeminfo notepad start clip shutdown winget"),
        ("PowerShell", "Get-ChildItem Get-Content Copy-Item Remove-Item Select-String Get-Process Stop-Process Invoke-WebRequest Get-FileHash"),
        ("Mac", "open pbcopy pbpaste mdfind md5 shasum ditto screencapture sw_vers diskutil brew"),
        ("Linux", "ls grep sed awk find sort tar gzip df du head tail wc cut diff xargs cp mv nano sudo apt | > && *"),
    ]
}
