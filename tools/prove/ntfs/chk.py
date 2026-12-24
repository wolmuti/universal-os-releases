# controllo indipendente di un volume NTFS
import sys,struct,functools
d=open(sys.argv[1],'rb'); err=[]
def E(*a):
    err.append(' '.join(map(str,a)))
b=d.read(512); bps=struct.unpack_from('<H',b,11)[0]; spc=b[13] if b[13]<=128 else 1<<(256-b[13]); C=bps*spc
sz=lambda v:(v*C if v<128 else 1<<(256-v)); REC=sz(b[64]); IX=sz(b[68]); secs=struct.unpack_from('<Q',b,40)[0]; NC=secs//spc
mft0,mirr=struct.unpack_from('<QQ',b,48)
def rd(o,n): d.seek(o); return d.read(n)
def fix(r,m):
    r=bytearray(r)
    if r[:4]!=m: return None
    o,n=struct.unpack_from('<HH',r,4)
    assert n==len(r)//512+1
    for i in range(1,n):
        if r[i*512-2:i*512]!=r[o:o+2]: return None
        r[i*512-2:i*512]=r[o+2*i:o+2*i+2]
    return bytes(r)
def runs(a):
    o,=struct.unpack_from('<H',a,32); v,hi=struct.unpack_from('<Qq',a,16); l=0; out=[]
    while a[o]:
        n,m=a[o]&15,a[o]>>4; k=int.from_bytes(a[o+1:o+1+n],'little',signed=True); assert k>0
        if m: l+=int.from_bytes(a[o+1+n:o+1+n+m],'little',signed=True)
        out.append((v,l if m else None,k)); v+=k; o+=1+n+m
    if v!=hi+1: E('vcn finale',v,hi)
    return out
def parse(r,n):
    o,=struct.unpack_from('<H',r,20); used,al=struct.unpack_from('<II',r,24); nid,=struct.unpack_from('<H',r,40); out=[]; prev=(0,); ids=set()
    if al!=REC: E(n,'alloc record',al)
    while True:
        k,=struct.unpack_from('<I',r,o)
        if k==0xffffffff: break
        L,=struct.unpack_from('<I',r,o+4); a=r[o:o+L]; assert L%8==0 and L
        i,=struct.unpack_from('<H',a,14)
        if i in ids or i>=nid: E(n,'id attributo',i,nid)
        ids.add(i)
        no,=struct.unpack_from('<H',a,10); nm=a[no:no+2*a[9]].decode('utf-16le')
        if k<prev[0]: E(n,'ordine attributi')
        prev=(k,); out.append((k,nm,a,i,n)); o+=L
    if o+8!=used: E(n,'byte usati',o+8,used)
    return out
def val(a):
    if a[8]==0:
        n,=struct.unpack_from('<I',a,16); o,=struct.unpack_from('<H',a,20); return a[o:o+n]
def readruns(rs,size):
    out=bytearray()
    for v,l,k in rs:
        out+=rd(l*C,k*C) if l is not None else bytes(k*C)
    return bytes(out[:size])
r0=fix(rd(mft0*C,REC),b'FILE'); a0=parse(r0,0)
md=[x for x in a0 if x[0]==0x80][0][2]; mruns=runs(md); msize,=struct.unpack_from('<Q',md,48)
M=readruns(mruns,msize); N=msize//REC
R={}; ext={}
for n in range(N):
    raw=M[n*REC:(n+1)*REC]; r=fix(raw,b'FILE')
    if r is None:
        if raw[:4]==b'FILE': E('record rovinato',n)
        elif raw[:4]!=b'\0'*4: E('record strano',n,raw[:4])
        continue
    fl,=struct.unpack_from('<H',r,22)
    if fl&1: R[n]=(r,parse(r,n))
use={}
def full(n):
    r,at=R[n]; res={}
    lst=[a for a in at if a[0]==0x20]; allp=list(at)
    if lst:
        a=lst[0][2]; L=val(a) if a[8]==0 else readruns(runs(a),struct.unpack_from('<Q',a,48)[0]); o=0; ent=[]; pk=None
        while o<len(L):
            k,l,nl,no,low,ref,i=struct.unpack_from('<IHBBQQH',L,o); nm=L[o+no:o+no+2*nl].decode('utf-16le'); ent.append((k,nm,low,ref,i)); o+=l
            if pk and (k,nm.upper(),low)<pk: E(n,'elenco non in ordine')
            pk=(k,nm.upper(),low)
        for e in {x[3]&0xffffffffffff for x in ent}-{n}:
            if e not in R: E(n,'registro mancante',e); continue
            er=R[e][0]
            if struct.unpack_from('<Q',er,32)[0]!=n|struct.unpack_from('<H',r,16)[0]<<48: E(e,'base sbagliata')
            ext[e]=n; allp+=R[e][1]
        seen=sorted((k,nm,struct.unpack_from('<Q',a,16)[0] if a[8] else 0,m|struct.unpack_from('<H',R[m][0],16)[0]<<48,i) for k,nm,a,i,m in allp if k!=0x20)
        if seen!=sorted(ent): E(n,'elenco diverso dagli attributi',len(seen),len(ent))
        res['list']=len(ent)
    out={}
    for k,nm,a,i,m in allp:
        if a[8]==0: out.setdefault((k,nm),[]).append(['in',val(a),a]); continue
        rs=runs(a)
        if (k,nm) in out and out[k,nm][0][0]=='out': out[k,nm][0][1]+=rs; 
        else: out.setdefault((k,nm),[]).append(['out',list(rs),a,None])
        if struct.unpack_from('<Q',a,16)[0]==0: out[k,nm][0][3]=struct.unpack_from('<QQQ',a,40)
    for key,l in out.items():
        for x in l:
            if x[0]=='out':
                x[1].sort(); v=0
                for s,p,k in x[1]:
                    if s!=v: E(n,key,'buco nei tratti')
                    v+=k
                    if p is not None:
                        for c in range(p,p+k):
                            if c in use: E('blocco doppio',c,n,use[c])
                            use[c]=n
                al,si,va=x[3]
                if al!=v*C: E(n,key,'alloc',al,v*C)
                if not va<=si<=al: E(n,key,'dimensioni',al,si,va)
    return out
F={}
for n in R:
    if struct.unpack_from('<Q',R[n][0],32)[0]==0: F[n]=full(n)
for n in R:
    if n not in F and n not in ext and n>=24: E('registro orfano',n)
def get(n,k,nm=''):
    x=F[n].get((k,nm)); 
    if not x: return None
    x=x[0]; return x[1] if x[0]=='in' else readruns(x[1],x[3][1])
bm=get(6,0x80)
bad=0
for c in range(NC):
    if (bm[c>>3]>>(c&7)&1)!=(c in use):
        bad+=1
        if bad<4: E('mappa blocchi',c,'usato' if c in use else 'libero ma segnato')
mb=get(0,0xb0)
for n in range(24,N):
    if (mb[n>>3]>>(n&7)&1)!=(n in R): E('mappa registri',n,n in R)
if len(mb)*8<N: E('mappa registri corta')
if rd(mirr*C,4*REC)!=M[:4*REC]: E('copia dei primi registri diversa')
up=struct.unpack('<65536H',get(10,0x80))
def U(s): return [up[c] for c in s]
def key(k): return struct.unpack_from('<%dH'%k[64],k,66)
names={}
def ents(b,o0):
    o,e,al,fl=struct.unpack_from('<IIII',b,o0); o+=o0; e+=o0; out=[]
    if e>len(b) or e-o0>al: E('indice oltre')
    while True:
        ref,l,kl,f=struct.unpack_from('<QHHH',b,o); s=struct.unpack_from('<Q',b,o+l-8)[0] if f&1 else None
        if bool(f&1)!=bool(fl&1): E('figli incoerenti')
        out.append((ref,b[o+16:o+16+kl],s,f&2)); o+=l
        if f&2: break
    if o!=e: E('fine indice',o,e)
    return out
depthmax=0
def index(n,nm='$I30'):
    global depthmax
    root=get(n,0x90,nm); al=F[n].get((0xa0,nm)); bits=get(n,0xb0,nm); step=C if C<=IX else 512; seen=set(); out=[]; depth=set()
    if (al is None)!=(bits is None): E(n,'blocchi senza mappa')
    data=readruns(al[0][1],al[0][3][1]) if al else b''
    def walk(L,dp):
        for ref,k,s,end in L:
            if s is not None:
                o=s*step
                if o in seen: E(n,'pezzo doppio')
                seen.add(o); b=fix(data[o:o+IX],b'INDX')
                if b is None or struct.unpack_from('<Q',b,16)[0]!=s: E(n,'pezzo rovinato',s); continue
                walk(ents(b,24),dp+1)
            else: depth.add(dp)
            if not end: out.append((ref,k))
    walk(ents(root,16),0)
    if len(depth)>1: E(n,'albero non pari',depth)
    depthmax=max(depthmax,max(depth))
    for i in range(len(data)//IX):
        if bool(bits[i>>3]>>(i&7)&1)!=(i*IX in seen): E(n,'mappa indice',i)
    return out
for n in F:
    r=R[n][0]; isd=struct.unpack_from('<H',r,22)[0]&2
    if n>=24 or n==5:
        nl=len(F[n].get((0x30,''),[])); 
        if n>=24 and struct.unpack_from('<H',r,18)[0]!=nl: E(n,'numero di nomi',nl)
        if n>=24 and nl==0: E(n,'senza nome')
    if isd:
        L=index(n); ks=[(U(key(k)),key(k)) for _,k in L]
        if any(a>=b for a,b in zip(ks,ks[1:])): E(n,'cartella non in ordine')
        for ref,k in L:
            c=ref&0xffffffffffff
            if c not in F: E(n,'voce verso il nulla',c); continue
            if ref>>48!=struct.unpack_from('<H',R[c][0],16)[0]: E(n,'numero di serie',c)
            kk=[x[1] for x in F[c][0x30,'']]
            m=[x for x in kk if x[64:]==k[64:] and x[:8]==k[:8]]
            if not m: E(n,'nome non trovato nel file',c); continue
            names.setdefault(c,0); names[c]+=1
            if c>=24 and k[8:64]!=m[0][8:64]: E(c,'dati ripetuti diversi')
            x=F[c].get((0x80,'')) 
            if c>=24 and x and not struct.unpack_from('<I',k,56)[0]&0x10000000:
                s=len(x[0][1]) if x[0][0]=='in' else x[0][3][1]
                if struct.unpack_from('<Q',k,48)[0]!=s: E(c,'dimensione ripetuta')
            if k[:8]!=struct.pack('<Q',n|struct.unpack_from('<H',r,16)[0]<<48): E(c,'cartella madre')
for n in F:
    if n>=24 and names.get(n,0)!=len(F[n].get((0x30,''),[])): E(n,'non sta in tutte le sue cartelle')
vi=get(3,0x70); 
if vi[10]&1: E('volume segnato da controllare')
print('ERRORI %d'%len(err) if err else 'pulito','file %d'%len(F),'altri registri %d'%len(ext),'profondita %d'%depthmax,'mft pezzi %d'%len(mruns),'blocchi usati %d/%d'%(len(use),NC))
for e in [x for x in err if "ripetut" not in x][:12]: print('  ',e)
sys.exit(bool(err))
