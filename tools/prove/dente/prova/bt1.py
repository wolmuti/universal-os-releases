# prova di osu-schede con la radio finta, qui: python3 bt1.py [secondi]
import socket,subprocess,sys,os,time,struct,threading
sys.path.insert(0,'/home/user/universal-os/tools/prove/usbdente')
from radio import Radio
class Lato:
    """Fa la parte di Universal OS: USB e canali."""
    def __init__(s, log='/root/p/bt1.log'):
        s.a,b=socket.socketpair(socket.AF_UNIX,socket.SOCK_SEQPACKET); r,b2=socket.socketpair(socket.AF_UNIX,socket.SOCK_SEQPACKET); s.r=r
        for x in(b,b2): os.set_inheritable(x.fileno(),True)
        s.p=subprocess.Popen(['/root/lin/prova/linux','mem=96M','osu_rete=fd:%d'%b2.fileno(),'osu_usb=fd:%d'%b.fileno(),'osu_solo=wlan9','root=/dev/root','rootfstype=hostfs','rootflags=/root/ap/root','rw','init=/bin/busybox','con=null','stderr=1','console=stderr','con0=null,fd:2','--','sleep','99999'],pass_fds=[b.fileno(),b2.fileno()],stdout=open(log,'w'),stderr=subprocess.STDOUT,stdin=subprocess.DEVNULL)
        s.lock=threading.RLock(); s.att=[]; s.msg=[]; s.cv=threading.Condition()
        s.radio=Radio(s.dai)
        threading.Thread(target=s.ciclo,daemon=True).start()
    def dai(s):
        with s.lock:
            for w in list(s.att):
                ep,tag,n=w; k=s.radio.prendi(ep,n)
                if k is not None: s.att.remove(w); s.a.send(struct.pack('<4BI',82,0,0,0,tag)+k)
    def ciclo(s):
        while True:
            m=s.a.recv(8192)
            if not m: return
            c=chr(m[0])
            if c=='P': s.a.send(b'A\0\1\0')
            elif c=='C':
                tag,=struct.unpack('<I',m[4:8]); ty,req,val,idx,n=struct.unpack('<2B3H',m[8:16])
                r,st=s.radio.controllo(ty,req,val,idx,n,m[16:]); s.a.send(struct.pack('<4BI',82,0,st and 1,0,tag)+r)
            elif c=='T':
                tag,=struct.unpack('<I',m[4:8])
                if m[2]&128:
                    with s.lock: s.att.append((m[2],tag,struct.unpack('<I',m[8:12])[0]))
                    s.dai()
                else:
                    s.radio.blocco(m[8:]); s.a.send(struct.pack('<4BI',82,0,0,0,tag))
            elif c=='X':
                tag,=struct.unpack('<I',m[4:8])
                with s.lock: s.att=[w for w in s.att if w[1]!=tag]
            else:
                with s.cv: s.msg.append(m); s.cv.notify_all()
                if 'v' in sys.argv: print(c,m[1:].hex(),flush=True)
    def aspetta(s,f,t=10):
        fine=time.time()+t
        with s.cv:
            while True:
                for m in s.msg:
                    if f(m): s.msg.remove(m); return m
                if time.time()>fine: return None
                s.cv.wait(.2)
    def mgmt(s,op,d=b'',idx=0,t=10):
        s.a.send(b'M\0\0\0'+struct.pack('<3H',op,idx,len(d))+d)
        m=s.aspetta(lambda m:m[0]==77 and len(m)>=12 and struct.unpack('<H',m[4:6])[0] in(1,2) and struct.unpack('<H',m[10:12])[0]==op,t)
        return m and (m[12],m[13:])
    def fine(s): s.p.kill(); subprocess.run(['pkill','-9','-P',str(s.p.pid)])
if __name__=='__main__':
    L=Lato()
    try:
        print(L.aspetta(lambda m:m[:2]==b'M\1',20))
        time.sleep(2)
        print('elenco',L.mgmt(3,idx=0xffff)); print('info',L.mgmt(4))
        for op,d in((0xb,b'\1'),(0xd,b'\1'),(0x2d,b'\1'),(9,b'\1'),(5,b'\1')): print(hex(op),L.mgmt(op,d))
        print('info',L.mgmt(4)); print('cerca',L.mgmt(0x23,b'\7'))
        t=time.time()
        while time.time()-t<6:
            m=L.aspetta(lambda m:m[0]==77,1)
            if m: print(m[4:].hex())
    finally: L.fine()
