# immagini.py <cartella>: disegna i segni dei comandi (caselle, freccette) nello stile di Universal OS.
import sys,subprocess
from PIL import Image,ImageDraw
D=sys.argv[1];B='#C6CFDA';A='#2B95E5';W='#FFFFFF';G='#5C6878';K=16
def salva(n,w,h,f):
    g=Image.new('RGBA',(w*K,h*K),(255,255,255,0));d=ImageDraw.Draw(g);f(d,K)
    uno=g.resize((w,h),Image.LANCZOS);q=g.resize((w*4,h*4),Image.LANCZOS)
    # la seconda pagina e' la stessa figura quattro volte piu' fitta
    uno.save('/tmp/_1.tiff',dpi=(72,72));q.save('/tmp/_4.tiff',dpi=(288,288));subprocess.run(['convert','/tmp/_1.tiff','/tmp/_4.tiff','-compress','lzw',f'{D}/{n}.tiff'],check=True)
def lin(d,p,c,s,k):
    p=[(x*k,y*k) for x,y in p];d.line(p,fill=c,width=int(s*k),joint='curve')
    for x,y in(p[0],p[-1]):r=s*k/2;d.ellipse([x-r,y-r,x+r,y+r],fill=c)
def cas(d,k,c,b):d.rounded_rectangle([.5*k,.5*k,14.5*k,14.5*k],3.5*k,fill=b,outline=c,width=k)
salva('common_SwitchOff',15,15,lambda d,k:cas(d,k,'#AEB9C7',W))
salva('common_SwitchOn',15,15,lambda d,k:(cas(d,k,A,A),lin(d,[(4,7.8),(6.6,10.4),(11,4.9)],W,1.8,k)))
salva('common_SwitchMixed',15,15,lambda d,k:(cas(d,k,A,A),lin(d,[(4.5,7.5),(10.5,7.5)],W,1.8,k)))
salva('common_RadioOff',16,16,lambda d,k:d.ellipse([.5*k,.5*k,15.5*k,15.5*k],fill=W,outline='#AEB9C7',width=k))
salva('common_RadioOn',16,16,lambda d,k:(d.ellipse([.5*k,.5*k,15.5*k,15.5*k],fill=A),d.ellipse([5*k,5*k,11*k,11*k],fill=W)))
salva('common_Nibble',11,12,lambda d,k:(lin(d,[(3,4.5),(5.5,2),(8,4.5)],G,1.4,k),lin(d,[(3,7.5),(5.5,10),(8,7.5)],G,1.4,k)))
giu=[(2.2,3.4),(4.5,5.8),(6.8,3.4)]
def gira(p,n):
    for _ in range(n):p=[(9-y,x) for x,y in p]
    return p
for nome,n in(('Down',0),('Left',1),('Up',2),('Right',3)):
    for s,c in(('',G),('H',A)):salva(f'common_Arrow{nome}{s}',9,9,lambda d,k,n=n,c=c:lin(d,gira(giu,n),c,1.4,k))
    salva(f'common_3DArrow{nome}',9,9,lambda d,k,n=n:lin(d,gira(giu,n),G,1.4,k))
salva('common_3DArrowRightH',9,9,lambda d,k:lin(d,gira(giu,3),W,1.4,k))
salva('NSComboArrow',11,12,lambda d,k:lin(d,[(3,4.8),(5.5,7.4),(8,4.8)],G,1.4,k))
salva('common_outlineCollapsed',11,11,lambda d,k:lin(d,[(4.2,2.8),(6.9,5.5),(4.2,8.2)],G,1.5,k))
salva('common_outlineExpanded',11,11,lambda d,k:lin(d,[(2.8,4.2),(5.5,6.9),(8.2,4.2)],G,1.5,k))
salva('common_2DCheckMark',11,11,lambda d,k:lin(d,[(1.8,6),(4.4,8.6),(9.2,2.6)],G,1.6,k))
salva('common_2DDash',11,11,lambda d,k:lin(d,[(2.5,5.5),(8.5,5.5)],G,1.6,k))
pom=lambda d,k:d.ellipse([1*k,1*k,15*k,15*k],fill=W,outline='#9AA5B4',width=k)
salva('common_SliderHoriz',16,16,pom);salva('common_SliderVert',16,16,pom)
# I segni di sistema che i programmi chiedono per nome (NSImageName...), disegnati da noi.
N='#1C2430'
def giro(d,x,y,r,a,b,s,k,c=N):d.arc([(x-r)*k,(y-r)*k,(x+r)*k,(y+r)*k],a,b,fill=c,width=int(s*k))
def pol(d,p,k,c=N):d.polygon([(x*k,y*k) for x,y in p],fill=c)
def cer(d,x,y,r,k,c=N):d.ellipse([(x-r)*k,(y-r)*k,(x+r)*k,(y+r)*k],fill=c)
def segno(n,f,w=16,h=16):salva('NS'+n,w,h,f)
def ruota(d,k):
    import math
    for i in range(8):
        a=i*math.pi/4;lin(d,[(8+4.5*math.cos(a),8+4.5*math.sin(a)),(8+6.3*math.cos(a),8+6.3*math.sin(a))],N,2.2,k)
    giro(d,8,8,5.2,0,360,2.4,k)
segno('ActionTemplate',ruota)
segno('ShareTemplate',lambda d,k:(lin(d,[(5.5,6.5),(3.2,6.5),(3.2,14),(12.8,14),(12.8,6.5),(10.5,6.5)],N,1.2,k),lin(d,[(8,10),(8,2)],N,1.2,k),lin(d,[(5.6,4.2),(8,1.8),(10.4,4.2)],N,1.2,k)))
def occhio(d,k):giro(d,8,13,8.2,218,322,1.2,k);giro(d,8,3,8.2,38,142,1.2,k);cer(d,8,8,2.2,k)
segno('QuickLookTemplate',occhio)
segno('RefreshTemplate',lambda d,k:(giro(d,8,8.5,5.4,-20,270,1.4,k),pol(d,[(8,.4),(8,5.8),(11.6,3.1)],k)))
segno('RefreshFreestandingTemplate',lambda d,k:(giro(d,8,8.5,5.4,-20,270,1.4,k),pol(d,[(8,.4),(8,5.8),(11.6,3.1)],k)))
ics=lambda d,k:(lin(d,[(3.6,3.6),(12.4,12.4)],N,1.5,k),lin(d,[(12.4,3.6),(3.6,12.4)],N,1.5,k))
segno('StopProgressTemplate',ics);segno('StopProgressFreestandingTemplate',ics)
segno('GoRightTemplate',lambda d,k:pol(d,[(5,2.5),(12,8),(5,13.5)],k));segno('GoLeftTemplate',lambda d,k:pol(d,[(11,2.5),(4,8),(11,13.5)],k))
segno('GoForwardTemplate',lambda d,k:lin(d,[(6,3),(11,8),(6,13)],N,1.6,k));segno('GoBackTemplate',lambda d,k:lin(d,[(10,3),(5,8),(10,13)],N,1.6,k))
segno('ListViewTemplate',lambda d,k:[lin(d,[(2.5,y),(13.5,y)],N,1.4,k) for y in(4,8,12)] and None)
segno('IconViewTemplate',lambda d,k:[d.rounded_rectangle([x*k,y*k,(x+4.6)*k,(y+4.6)*k],k,fill=N) for x in(2.4,9) for y in(2.4,9)] and None)
segno('ColumnViewTemplate',lambda d,k:[lin(d,[(x,3),(x,13)],N,2,k) for x in(3.5,8,12.5)] and None)
segno('LockLockedTemplate',lambda d,k:(d.rounded_rectangle([3.5*k,7*k,12.5*k,14*k],k,fill=N),giro(d,8,6.5,3.4,180,360,1.5,k)))
segno('LockUnlockedTemplate',lambda d,k:(d.rounded_rectangle([3.5*k,7*k,12.5*k,14*k],k,fill=N),giro(d,8,4.6,3.4,170,350,1.5,k)))
segno('RevealFreestandingTemplate',lambda d,k:(cer(d,7,7,5.5,k),lin(d,[(10.5,10.5),(14,14)],N,2,k),cer(d,7,7,3.6,k,(255,255,255,0))))
segno('InvalidDataFreestandingTemplate',lambda d,k:(cer(d,8,8,6.6,k,'#E5484D'),lin(d,[(8,4.6),(8,8.8)],W,1.7,k),cer(d,8,11.4,1,k,W)))
segno('FollowLinkFreestandingTemplate',lambda d,k:(cer(d,8,8,6.6,k),lin(d,[(5,8),(11,8)],W,1.5,k),lin(d,[(8.4,5.4),(11,8),(8.4,10.6)],W,1.5,k)))
segno('MenuOnStateTemplate',lambda d,k:lin(d,[(3.5,8.6),(6.6,11.8),(12.4,4.4)],N,1.7,k));segno('MenuMixedStateTemplate',lambda d,k:lin(d,[(3.5,8),(12.5,8)],N,1.7,k))
segno('EnterFullScreenTemplate',lambda d,k:(pol(d,[(8.8,2),(14,2),(14,7.2)],k),pol(d,[(2,8.8),(2,14),(7.2,14)],k)));segno('ExitFullScreenTemplate',lambda d,k:(pol(d,[(8.8,2),(8.8,7.2),(14,7.2)],k),pol(d,[(2,8.8),(7.2,8.8),(7.2,14)],k)))
segno('BookmarksTemplate',lambda d,k:pol(d,[(4,2),(12,2),(12,14),(8,10.5),(4,14)],k))
segno('HomeTemplate',lambda d,k:(pol(d,[(8,1.8),(14.6,8),(1.4,8)],k),d.rectangle([3.6*k,8*k,12.4*k,14*k],fill=N)))
segno('PathTemplate',lambda d,k:(lin(d,[(3,3),(3,12.5),(9,12.5)],N,1.4,k),lin(d,[(3,6),(9,6)],N,1.4,k),d.rectangle([9*k,4*k,14*k,8*k],fill=N),d.rectangle([9*k,10.5*k,14*k,14.5*k],fill=N)))
for n,c in(('StatusAvailable','#34C27B'),('StatusPartiallyAvailable','#F5B83D'),('StatusUnavailable','#E5484D'),('StatusNone','#AEB9C7')):segno(n,lambda d,k,c=c:cer(d,8,8,5,k,c))
def persona(d,k,x=8,c='#6B7A90'):cer(d,x,5.6,3,k,c);d.pieslice([(x-5.6)*k,8.8*k,(x+5.6)*k,21*k],180,360,fill=c)
segno('User',lambda d,k:persona(d,k));segno('UserAccounts',lambda d,k:persona(d,k));segno('UserGuest',lambda d,k:persona(d,k,8,'#AEB9C7'))
gente=lambda d,k:(persona(d,k,11,'#9AA8BB'),persona(d,k,6));segno('UserGroup',gente);segno('Everyone',gente)
segno('Folder',lambda d,k:(d.rounded_rectangle([1*k,2.5*k,8*k,8*k],1.2*k,fill='#D98A2B'),d.rounded_rectangle([1*k,4.5*k,15*k,13.5*k],1.4*k,fill='#F5A94A')))
segno('PreferencesGeneral',ruota);segno('Advanced',ruota);segno('Info',lambda d,k:(cer(d,8,8,6.8,k,A),cer(d,8,4.8,1.1,k,W),lin(d,[(8,7.6),(8,11.6)],W,1.8,k)))
segno('Caution',lambda d,k:(pol(d,[(8,1.4),(15.2,14.4),(.8,14.4)],k,'#F5B83D'),lin(d,[(8,6),(8,10)],N,1.6,k),cer(d,8,12.3,.95,k)))
segno('Network',lambda d,k:(cer(d,8,8,6.6,k,A),giro(d,8,8,6.6,0,360,1,k,W),lin(d,[(1.6,8),(14.4,8)],W,1,k),lin(d,[(8,1.6),(8,14.4)],W,1,k)))
segno('Computer',lambda d,k:(d.rounded_rectangle([1*k,2.5*k,15*k,11*k],k,fill=G),lin(d,[(5.5,13.5),(10.5,13.5)],G,1.5,k),d.rectangle([7*k,11*k,9*k,13.5*k],fill=G)))
