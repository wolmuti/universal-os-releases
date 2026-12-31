# firmware.py <voluti> <WHENCE> <elenco dei file> [<linux-firmware> <destinazione>]: quali file di linux-firmware servono ai driver compilati, con la licenza
import sys,re,fnmatch,posixpath
vol=[l.strip() for l in open(sys.argv[1]) if l.strip()]
files={l.strip() for l in open(sys.argv[3])}
pul=lambda s:s.strip().strip('"').replace('\\ ',' ')
link={};lic={};sect=[];drv='';nuovo=True
for l in open(sys.argv[2],errors='replace'):
    if l.startswith('Driver:') or l.startswith('-----'):sect=[]
    if l.startswith('Driver:'):drv=l[7:].strip()
    m=re.match(r'(?:Raw)?File:\s*(.+)',l)
    if m:
        if nuovo:sect=[];nuovo=False
        sect.append(pul(m[1]));lic[sect[-1]]=(drv,'?')
    m=re.match(r'Link:\s*(.+?)\s*->\s*(.+)',l)
    if m:a,b=pul(m[1]),pul(m[2]);link[a]=posixpath.normpath(posixpath.join(posixpath.dirname(a),b))
    if l.startswith('Licen'):
        t=l.split(':',1)[1].strip();nuovo=True
        for f in sect:
            if lic[f][1]=='?':lic[f]=(drv,t[:100])
def real(p):
    for _ in range(4):
        if p in files:return p
        if p not in link:return None
        p=link[p]
names=files|set(link);scelti={};manca=[]
def add(n):
    r=real(n)
    if r:scelti[n]=r
    return bool(r)
for v in vol:
    if '*' in v:
        l=[n for n in fnmatch.filter(names,v) if not re.match(r'intel/ibt-.*-pci\.',n)]   # le radio Intel su PCI Express non hanno driver qui
        for n in l:add(n)
        if not l:manca.append(v)
        continue
    # Intel: il driver compone il nome con la revisione letta dalla scheda (a0, b0, c0), ma nell'elenco ne scrive
    # una sola: si prendono tutte. cNN e' la numerazione nuova; se manca, il driver scende da 101 con la vecchia.
    m=re.match(r'(iwlwifi-.*)-(c?)(\d+)\.ucode$',v) or re.match(r'(iwlwifi-.*)(\.)(pnvm)$',v)
    if m:
        fam=re.sub(r'(?<=-)[a-z]0(?=-|$)','[a-z]0',m[1]);prese={}
        for n in names:
            k=re.match('('+fam+r')(?:-(c?)(\d+)\.ucode|\.pnvm)$',n)
            if not k or (k[3] is None)!=(m[2]=='.'):continue
            q=(0,0) if k[3] is None else (k[2]=='c',int(k[3]))
            if k[3] is not None and (q[0] and not m[2] or q[1]>(101 if m[2] and not q[0] else int(m[3]))):continue
            if q>=prese.get(k[1],((0,-1),))[0]:prese[k[1]]=(q,n)
        for q,n in prese.values():
            add(n);p=re.sub(r'-c?\d+\.ucode$','.pnvm',n)          # i dati radio che la accompagnano, se ci sono
            if p in names:add(p)
        if not prese:manca.append(v)
    elif not add(v):manca.append(v)
if len(sys.argv)<5:                       # solo il resoconto
    g={}
    for r in set(scelti.values()):g.setdefault(lic.get(r,('?','?')),[]).append(r)
    for k,x in sorted(g.items()):print(len(x),k,x[0])
else:                                     # copia compressa: <linux-firmware> <destinazione>
    import os,subprocess
    src,dst=sys.argv[4:6];testi=set()
    def dove(n):p=os.path.join(dst,n+'.zst');os.makedirs(os.path.dirname(p),exist_ok=True);return p
    for r in sorted(set(scelti.values())):
        m=re.search(r'GPL-2|LICEN[CS]E\.\S+',lic.get(r,('',''))[1])
        t=m and ('GPL-2.0' if m[0]=='GPL-2' else m[0].rstrip('.'))
        if not t or not os.path.exists(f'{src}/LICENSES/{t}'):sys.exit(f'{r}: licenza non trovata')
        testi.add(t);subprocess.run(['zstd','-19','-T0','-q','-f','--content-size','-o',dove(r),f'{src}/{r}'],check=True)
    for n,r in scelti.items():
        if n!=r:p=dove(n);os.path.lexists(p) or os.symlink(os.path.relpath(dove(r),os.path.dirname(p)),p)
    os.makedirs(f'{dst}/licenze',exist_ok=True)
    if any('qca' in t.lower() or 'Atheros' in t for t in testi):testi.add('NOTICE.qca')
    for t in testi:open(f'{dst}/licenze/{t}','wb').write(open(f'{src}/LICENSES/{t}','rb').read())
    open(f'{dst}/licenze/ELENCO','w').write(''.join(f'{r}\t{lic[r][1]}\n' for r in sorted(set(scelti.values()))))
print(len(scelti),'nomi',len(set(scelti.values())),'file; mancano',len(manca),' '.join(manca))
