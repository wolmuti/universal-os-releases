//! Prova kernel/src/altri.rs e tools/linux/osu-comandi con la shell di questa macchina, in una cartella
//! temporanea sua. Da utente normale, mai da root: le righe provate creano e cancellano file.
//! Uso: prova-comandi <shell, per esempio "busybox sh"> <osu-comandi> <prove.txt>
extern crate alloc;
#[path = "../../../kernel/src/altri.rs"]
#[allow(dead_code)]
mod altri;
use altri::{To, translate};
use std::process::Command;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (sh, lib) = (a[0].split(' ').collect::<Vec<_>>(), &a[1]);
    let id = Command::new("id").arg("-u").output().unwrap().stdout;
    assert!(id != b"0\n", "non da root");
    let absent = ["git", "curl", "wget", "apt", "apt-get", "nano", "vim"];
    let has = |n: &str| !absent.contains(&n) && Command::new("sh").args(["-c", "command -v \"$1\"", "x", n]).output().unwrap().status.success();
    let dir = std::env::temp_dir().join(format!("prova-comandi-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let mut bad = 0;
    for (i, l) in std::fs::read_to_string(&a[2]).unwrap().lines().enumerate() {
        let Some((cmd, want)) = l.split_once(" => ").or_else(|| Some((l.trim_end().strip_suffix(" =>")?, ""))) else { continue };
        let got = match translate(cmd, false, &has) {
            Some(To::Shell(s)) => {
                let o = Command::new(sh[0]).args(&sh[1..]).args(["-c", &format!(". {lib}\n{s}")]).env("LANG", "it_IT.UTF-8").current_dir(&dir).output().unwrap();
                format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)).trim().replace('\n', "¶")
            }
            Some(To::Say(s, _)) => s,
            r => format!("{r:?}"),
        };
        let ok = match want.strip_prefix('~') {
            Some(w) => got.contains(w),
            None => got == want,
        };
        if !ok {
            bad += 1;
            println!("{}: {cmd}\n   atteso   {want}\n   ottenuto {got}", i + 1);
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
    println!("sbagliate: {bad}");
    std::process::exit((bad > 0) as i32);
}
