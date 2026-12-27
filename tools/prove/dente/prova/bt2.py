# bt2.py <cosa> <azione> <secondi> [t:comando ...]: la prova completa fuori dal sistema
import sys,subprocess,time,threading,os
cosa,act,secs=sys.argv[1:4]; cmds=sys.argv[4:]
sys.argv=['x']+(['v'] if os.environ.get('V') else [])
sys.path.insert(0,'/root/p'); import bt1,socket
nome={'tasti':'Tasti Prova','mouse':'Mouse Prova','tastiera':'Tastiera Prova','cuffie':'Cuffie Prova'}[cosa]
c=subprocess.Popen(['python3','/home/user/universal-os/tools/prove/usbdente/cose.py',cosa,'/tmp/chiavi-%s.json'%cosa],stdin=subprocess.PIPE,stdout=open('/root/p/cose.log','w'),stderr=subprocess.STDOUT,text=True)
time.sleep(3)
L=bt1.Lato(); A,B=socket.socketpair(socket.AF_UNIX,socket.SOCK_DGRAM); os.set_inheritable(B.fileno(),True)
d=subprocess.Popen(['/home/user/universal-os/tools/prove/dente/target/release/dente',str(B.fileno()),'/tmp/dente-chiavi',act,nome,secs],stdout=subprocess.PIPE,text=True,pass_fds=[B.fileno()])
def su():
    while True:
        with L.cv:
            while not L.msg: L.cv.wait()
            m=L.msg.pop(0)
        A.send(m)
def giu():
    while True:
        m=A.recv(8192)
        if os.environ.get("V"): print("<",chr(m[0]),m[1:].hex()[:200],flush=True)
        L.a.send(m)
for f in(su,giu): threading.Thread(target=f,daemon=True).start()
t0=time.time()
def eco():
    import re
    for l in d.stdout:
        print(l,end='',flush=True)
        k=re.search(r'Type\(.*"(\d+)"',l)
        if k: time.sleep(1); c.stdin.write(k[1]+'\n'); c.stdin.flush()
threading.Thread(target=eco,daemon=True).start()
try:
    for x in cmds:
        t,k=x.split(':',1); time.sleep(max(0,t0+float(t)-time.time())); print('>>',k,flush=True); c.stdin.write(k+'\n'); c.stdin.flush()
    d.wait()
finally:
    L.fine(); c.kill(); d.kill()
    print('--- cosa'); print(open('/root/p/cose.log').read()[-2500:])
