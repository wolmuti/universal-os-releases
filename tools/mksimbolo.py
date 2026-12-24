from PIL import Image
import math
S=6;P=48*S;k=P/512*1.42
im=Image.new('RGBA',(P,P));px=im.load()
def seg(p,a,b):
    dx,dy=b[0]-a[0],b[1]-a[1];t=max(0,min(1,((p[0]-a[0])*dx+(p[1]-a[1])*dy)/(dx*dx+dy*dy)));return math.hypot(p[0]-a[0]-dx*t,p[1]-a[1]-dy*t)
W=[(146,177),(201,343),(256,232),(311,343),(366,177)]
a=math.radians(20)
E=[(256+165.7*math.cos(t)*math.cos(a)+59.3*math.sin(t)*math.sin(a),263.5-165.7*math.cos(t)*math.sin(a)+59.3*math.sin(t)*math.cos(a)) for t in [i*math.pi/60 for i in range(121)]]
for y in range(P):
    for x in range(P):
        q=((x-P/2)/k+256,(y-P/2)/k+260);c=None
        if min(seg(q,E[i],E[i+1]) for i in range(120))<8: c=(138,148,166,255)
        if min(seg(q,W[i],W[i+1]) for i in range(4))<20: c=(91,184,255,255)
        if math.hypot(q[0]-402,q[1]-205)<18: c=(255,255,255,255)
        if c: px[x,y]=c
im.resize((48,48),Image.LANCZOS).tofile if 0 else open('/tmp/b/u/kernel/src/simbolo.bin','wb').write(im.resize((48,48),Image.LANCZOS).tobytes())
# posti dei puntini dei programmi aperti, lungo l'orbita, partendo dal pianeta
print([(round((E[i][0]-256)*k/S+24),round((E[i][1]-260)*k/S+24)) for i in (4,10,16,22,28,34,40,46,52,58,64,70)])
