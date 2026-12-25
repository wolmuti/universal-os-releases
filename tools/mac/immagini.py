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
