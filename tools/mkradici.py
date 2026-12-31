# mkradici.py <cacert.pem> <uscita.h>: autorita' che firmano i programmi, prese dall'elenco di Mozilla
import sys,re,ssl,subprocess
N=['DigiCert Assured ID Root CA','DigiCert Global Root CA','DigiCert High Assurance EV Root CA','DigiCert Trusted Root G4','DigiCert Assured ID Root G2','DigiCert Global Root G2','GlobalSign Root CA','OU=GlobalSign Root CA - R3','OU=GlobalSign Root CA - R6','GlobalSign Root R46','USERTrust RSA Certification Authority','COMODO RSA Certification Authority','AAA Certificate Services','Certum Trusted Network CA','Certum Trusted Network CA 2','Certum Trusted Root CA','Entrust Root Certification Authority - G2','Entrust Root Certification Authority','Go Daddy Root Certificate Authority - G2','Starfield Root Certificate Authority - G2','SSL.com Root Certification Authority RSA','SSL.com EV Root Certification Authority RSA R2','QuoVadis Root CA 2','QuoVadis Root CA 3','IdenTrust Commercial Root CA 1']
def tlv(d,p):
    l=d[p+1];h=2
    if l&128:n=l&127;l=int.from_bytes(d[p+2:p+2+n],'big');h+=n
    return p+h,l,p+h+l
out=[];got=set()
for pem in re.findall('-----BEGIN CERT.*?END CERTIFICATE-----',open(sys.argv[1]).read(),re.S):
    s=subprocess.run(['openssl','x509','-noout','-subject','-nameopt','sep_multiline,sname'],input=pem,capture_output=True,text=True,errors="replace").stdout
    hit=[n for n in N if n not in got and re.search(r'^\s*'+('' if '=' in n else 'CN=')+re.escape(n)+r'\s*$',s,re.M)]
    if not hit:continue
    d=ssl.PEM_cert_to_DER_cert(pem);p,_,_=tlv(d,0);p,_,_=tlv(d,p)
    if d[p]==0xA0:p=tlv(d,p)[2]
    for _ in range(4):q=p;p=tlv(d,p)[2]      # numero, algoritmo, chi lo firma, validita'
    e=tlv(d,p)[2];subj=d[p:e];k=e;ke=tlv(d,k)[2]
    got.add(hit[0]);out.append((hit[0],subj+d[k:ke]))
f=open(sys.argv[2],'w');f.write("// Fatto da tools/mkradici.py: nome e chiave pubblica delle autorita' che firmano i programmi (elenco di Mozilla).\nstatic const struct { u16 n; const char *d; } radici[] = {\n")
for n,b in out:f.write('    { %d, /* %s */ "%s" },\n'%(len(b),n.replace('OU=',''),''.join('\\%03o'%c for c in b)))
f.write('};\n');print(len(out),sum(len(b) for _,b in out),set(N)-got)
