from PIL import Image
import math, struct
# Il simbolo dell'orbita con la W per Orbita: 96x96 coppie (orbita, W) di copertura, senza il pallino,
# poi i 150 posti del pallino (x, y dal centro, 16384 = il lato). Il posto 0 e' quello del marchio.
S=6;P=48*S;k=P/512*1.42
o=Image.new('L',(P,P));w=Image.new('L',(P,P));po,pw=o.load(),w.load()
def seg(p,a,b):
    dx,dy=b[0]-a[0],b[1]-a[1];t=max(0,min(1,((p[0]-a[0])*dx+(p[1]-a[1])*dy)/(dx*dx+dy*dy)));return math.hypot(p[0]-a[0]-dx*t,p[1]-a[1]-dy*t)
W=[(146,177),(201,343),(256,232),(311,343),(366,177)]
a=math.radians(20)
ell=lambda t:(256+165.7*math.cos(t)*math.cos(a)+59.3*math.sin(t)*math.sin(a),263.5-165.7*math.cos(t)*math.sin(a)+59.3*math.sin(t)*math.cos(a))
E=[ell(i*math.pi/60) for i in range(121)]
for y in range(P):
    for x in range(P):
        q=((x-P/2)/k+256,(y-P/2)/k+260)
        if min(seg(q,E[i],E[i+1]) for i in range(120))<8: po[x,y]=255
        if min(seg(q,W[i],W[i+1]) for i in range(4))<20: pw[x,y]=255
b=lambda i:i.resize((96,96),Image.LANCZOS).tobytes()
r=bytes(v for p in zip(b(o),b(w)) for v in p)
for i in range(150):
    x,y=ell(i*2*math.pi/150);r+=struct.pack('<hh',round((x-256)*1.42/512*16384),round((y-260)*1.42/512*16384))
open('kernel/src/simbolo.bin','wb').write(r)
