#![allow(dead_code)]
extern crate alloc;
#[path="../../../../kernel/src/ntfs.rs"] mod ntfs;
mod block {
    use std::sync::Mutex; use std::sync::Arc; use std::os::unix::fs::FileExt;
    pub trait BlockDev: Send+Sync { fn sectors(&self)->u64; fn read(&self,l:u64,b:&mut [u8])->Result<(),&'static str>; fn write(&self,l:u64,b:&[u8])->Result<(),&'static str>; }
    pub struct RamDisk(Mutex<Vec<u8>>);
    impl RamDisk { pub fn from(mut d:Vec<u8>)->Arc<RamDisk>{ d.resize(d.len().div_ceil(512)*512,0); Arc::new(RamDisk(Mutex::new(d))) } }
    impl BlockDev for RamDisk { fn sectors(&self)->u64{(self.0.lock().unwrap().len()/512) as u64}
        fn read(&self,l:u64,b:&mut [u8])->Result<(),&'static str>{let d=self.0.lock().unwrap();let o=l as usize*512;b.copy_from_slice(&d[o..o+b.len()]);Ok(())}
        fn write(&self,_:u64,_:&[u8])->Result<(),&'static str>{Err("ro")} }
    pub static WR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    pub static RD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    pub struct F(pub std::fs::File, pub u64);
    impl BlockDev for F { fn sectors(&self)->u64{self.1/512}
        fn read(&self,l:u64,b:&mut [u8])->Result<(),&'static str>{assert!(b.len()%512==0);RD.fetch_add(1,std::sync::atomic::Ordering::Relaxed);self.0.read_exact_at(b,l*512).map_err(|_|"io")}
        fn write(&self,l:u64,b:&[u8])->Result<(),&'static str>{assert!(b.len()%512==0);assert!(l*512+b.len() as u64<=self.1);WR.fetch_add(1,std::sync::atomic::Ordering::Relaxed);self.0.write_all_at(b,l*512).map_err(|_|"io")} }
}
mod vfs { pub struct VEntry{pub name:String,pub is_dir:bool,pub size:u64,pub perm:Option<String>,pub owner:Option<u16>,pub modified:u32} }
mod time { pub struct T; impl T{pub fn to_fat(&self)->u32{0}} pub fn local(_:u64)->T{T}
    pub fn real_s()->u64{std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()}
    pub fn mono_ns()->u64{0} }
use std::sync::Arc; use std::collections::BTreeMap; use std::sync::atomic::Ordering::Relaxed;
fn open(p:&str)->Arc<ntfs::Ntfs>{ let f=std::fs::OpenOptions::new().read(true).write(true).open(p).unwrap(); let n=f.metadata().unwrap().len(); Arc::new(ntfs::Ntfs::open(Arc::new(block::F(f,n))).expect("open")) }
struct Rng(u64); impl Rng{fn n(&mut self,m:u64)->u64{self.0^=self.0<<13;self.0^=self.0>>7;self.0^=self.0<<17;self.0%m}}
fn main(){
    let a:Vec<String>=std::env::args().collect(); let n=open(&a[1]);
    match a[2].as_str(){
        "why"=>println!("{:?}",n.read_only()),
        "ls"=>for e in n.list(&a[3]).unwrap(){println!("{} {} {}",if e.is_dir{"d"}else{"f"},e.size,e.name)},
        "put"=>{println!("{:?}",n.write(&a[3],&std::fs::read(&a[4]).unwrap()));n.rest(true)},
        "rm"=>{println!("{:?}",n.remove(&a[3]));n.rest(true)},
        "mv"=>{println!("{:?}",n.rename(&a[3],&a[4]));n.rest(true)},
        "mkdir"=>{println!("{:?}",n.mkdir(&a[3]));n.rest(true)},
        "label"=>println!("{:?}",n.set_label(&a[3])),
        "many"=>{ let c:u64=a[3].parse().unwrap(); n.mkdir("/tanti").unwrap(); for i in 0..c{n.write(&format!("/tanti/file numero {i} lungo.txt"),format!("c{i}").as_bytes()).unwrap_or_else(|e|panic!("{i} {e}"));} n.rest(true); println!("w {} r {}",block::WR.load(Relaxed),block::RD.load(Relaxed)); }
        // Modello a caso: operazioni, confronto continuo, elenco finale su stdout.
        "fuzz"=>{
            let steps:u64=a[3].parse().unwrap(); let mut r=Rng(a[4].parse::<u64>().unwrap()*7919+1); let max:u64=a[5].parse().unwrap(); let grow:u64=a[6].parse().unwrap();
            let base:Vec<String>=n.list("/").unwrap().into_iter().map(|e|e.name).collect(); let mut m:BTreeMap<String,Option<Vec<u8>>>=BTreeMap::new(); m.insert("".into(),None); let mut full=0;
            for s in 0..steps{
                let dirs:Vec<String>=m.iter().filter(|x|x.1.is_none()).map(|x|x.0.clone()).collect(); let all:Vec<String>=m.keys().skip(1).cloned().collect();
                let d=dirs[r.n(dirs.len() as u64) as usize].clone();
                let nm=|r:&mut Rng|{let q=if r.n(10)==0{200}else{25};let l=1+r.n(q);let mut t=format!("{:x}",r.n(1<<40));for _ in 0..l{t.push(['a','B','è','z','_','9','Ж','Q'][r.n(8) as usize])} t};
                match r.n(100){
                    x if x<grow=>{ let nn=format!("{d}/{}",nm(&mut r)); let l=match r.n(4){0=>r.n(900),1=>0,2=>r.n(9000),_=>r.n(max)}; let v:Vec<u8>=(0..l).map(|i|(i as u8)^(s as u8)).collect();
                        let res= if r.n(3)==0 { n.reserve(&nn,l).map(|x|{let dv=n.device();let mut o=0usize;let mut b=v.clone();b.resize(b.len().div_ceil(512)*512,0);for (p,c) in x{let k=((c*512) as usize).min(b.len()-o);if k>0{dv.write(p,&b[o..o+k]).unwrap()};o+=k}}) } else {n.write(&nn,&v)};
                        match res{Ok(())=>{m.insert(nn,Some(v));},Err("disco pieno")=>full+=1,Err(e)=>panic!("{s} write {nn} {e}")} }
                    x if x<grow+8=>{ let nn=format!("{d}/{}",nm(&mut r)); match n.mkdir(&nn){Ok(())=>{m.insert(nn,None);},Err("disco pieno")=>full+=1,Err(e)=>panic!("{s} mkdir {e}")} }
                    x if all.is_empty()=>{let _=x;}
                    x if x<grow+18=>{ let f=&all[r.n(all.len() as u64) as usize]; if m[f].is_some(){ let l=r.n(max);let v:Vec<u8>=(0..l).map(|i|(i as u8).wrapping_mul(3)^(s as u8)).collect(); match n.write(f,&v){Ok(())=>{m.insert(f.clone(),Some(v));},Err("disco pieno")=>full+=1,Err(e)=>panic!("{s} over {f} {e}")} } }
                    x if x<grow+30=>{ let f=&all[r.n(all.len() as u64) as usize]; let nw=nm(&mut r); let (p,_)=f.rsplit_once('/').unwrap(); let t=format!("{p}/{nw}"); match n.rename(f,&nw){Ok(())=>{ let ks:Vec<String>=m.keys().filter(|k|*k==f||k.starts_with(&format!("{f}/"))).cloned().collect(); for k in ks{let v=m.remove(&k).unwrap();m.insert(format!("{t}{}",&k[f.len()..]),v);} },Err("disco pieno")=>full+=1,Err(e)=>panic!("{s} mv {e}")} }
                    _=>{ let f=&all[r.n(all.len() as u64) as usize]; if m[f].is_none()&&r.n(4)>0{continue} n.remove(f).unwrap_or_else(|e|panic!("{s} rm {f} {e}")); m.retain(|k,_|k!=f&&!k.starts_with(&format!("{f}/"))); }
                }
            }
            n.rest(true); drop(n); let n=open(&a[1]); assert_eq!(n.read_only(),None);
            for (k,v) in &m{ match v{ Some(v)=>assert!(n.read(k).unwrap()==*v,"diverso {k}"), None=>{ let mut w:Vec<(String,bool,u64)>=n.list(if k.is_empty(){"/"}else{k}).unwrap().into_iter().filter(|e|k!=""||!base.contains(&e.name)).map(|e|(e.name,e.is_dir,e.size)).collect(); w.sort(); let pre=format!("{k}/"); let mut z:Vec<(String,bool,u64)>=m.iter().filter(|x|x.0.starts_with(&pre)&&!x.0[pre.len()..].contains('/')).map(|x|(x.0[pre.len()..].to_string(),x.1.is_none(),x.1.as_ref().map_or(0,|v|v.len() as u64))).collect(); z.sort(); assert_eq!(w,z,"cartella {k}"); } } }
            std::fs::write(format!("{}.lista",a[1]),m.iter().map(|(k,v)|format!("{}\t{}\n",k,v.as_ref().map_or(-1,|v|v.len() as i64))).collect::<String>()).unwrap();
            println!("ok {} voci, {full} volte pieno",m.len());
        }
        _=>{}
    }
}
