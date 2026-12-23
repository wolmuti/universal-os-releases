import hashlib,base64,sys,subprocess,urllib.request,lzma,struct
A="0123456789abcdfghijklmnpqrsvwxyz"
def b32(b):
    n=(len(b)*8-1)//5+1; s=""
    for i in range(n-1,-1,-1):
        bit=i*5; j=bit//8; k=bit%8
        c=(b[j]>>k)|((b[j+1]<<(8-k)) if j+1<len(b) else 0); s+=A[c&31]
    return s
name,h,out=sys.argv[1:4]
hx=base64.b64decode(h).hex()
inner=hashlib.sha256(f"fixed:out:sha256:{hx}:".encode()).hexdigest()
d=hashlib.sha256(f"output:out:sha256:{inner}:/nix/store:{name}".encode()).digest()
t=bytearray(20)
for i,b in enumerate(d): t[i%20]^=b
p=b32(bytes(t)); print(p)
q=subprocess.run(["curl","-sf",f"https://cache.nixos.org/{p}.narinfo"],capture_output=True,text=True).stdout
if not q: sys.exit("non in cache")
u=[l[5:] for l in q.splitlines() if l.startswith("URL: ")][0]; print(q)
nar=subprocess.run(["curl","-sf",f"https://cache.nixos.org/{u}"],capture_output=True).stdout
nar=lzma.decompress(nar) if u.endswith('.xz') else subprocess.run(["zstd","-dc"],input=nar,capture_output=True).stdout
i=nar.index(b"contents")+8; n=struct.unpack("<Q",nar[i:i+8])[0]; data=nar[i+8:i+8+n]
assert hashlib.sha256(data).hexdigest()==hx; open(out,"wb").write(data); print("ok",n)
