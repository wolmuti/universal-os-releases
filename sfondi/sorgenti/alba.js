// Disegna lo sfondo "Alba" (scuro e chiaro) in sfondi/ e mette la sua miniatura in cima a miniature.jpg.
// Uso: node sfondi/sorgenti/alba.js [mini]
const {chromium}=require('playwright'),fs=require('fs'),path=require('path'),D=path.join(__dirname,'..');
function sky(lt){const c=document.createElement('canvas');c.width=2560;c.height=1600;const x=c.getContext('2d');x.scale(1.6,1.6);const cx=1040,cy=2010,R=1330;
let s=x.createLinearGradient(0,0,0,1000);(lt?[[0,'#A9C9F2'],[.45,'#D9DDF5'],[.7,'#FFDCCB'],[1,'#FFC2A3']]:[[0,'#080C22'],[.4,'#17205A'],[.68,'#5A3A8C'],[1,'#C4577E']]).forEach(a=>s.addColorStop(...a));x.fillStyle=s;x.fillRect(0,0,1600,1000);
let r=4;const rn=()=>(r=(r*16807)%2147483647)/2147483647;if(!lt)for(let i=0;i<260;i++){x.fillStyle=`rgba(255,255,255,${rn()*.7*(1-i%3*.25)})`;x.beginPath();x.arc(rn()*1600,rn()*560,rn()*1.25+.2,0,7);x.fill()}
const sx=1040+R*Math.sin(-.16),sy=cy-R*Math.cos(.16);
let g=x.createRadialGradient(sx,sy,10,sx,sy,900);g.addColorStop(0,lt?'rgba(255,246,225,1)':'rgba(255,214,160,.95)');g.addColorStop(.12,lt?'rgba(255,222,180,.8)':'rgba(255,140,110,.62)');g.addColorStop(.45,lt?'rgba(255,190,170,.35)':'rgba(190,70,150,.25)');g.addColorStop(1,'rgba(120,80,200,0)');x.fillStyle=g;x.fillRect(0,0,1600,1000);
x.save();x.translate(800,430);x.rotate(-.2);for(const[a,b,o]of[[900,250,.10],[690,190,.15],[480,132,.2]]){x.strokeStyle=lt?`rgba(255,255,255,${o*4})`:`rgba(190,215,255,${o*1.5})`;x.lineWidth=1.4;x.beginPath();x.ellipse(0,0,a,b,0,0,7);x.stroke()}
for(const[a,b,t,q,k]of[[900,250,-.9,15,'#FFD9B0'],[690,190,2.5,10,'#9FD4FF'],[480,132,-2.2,7,'#fff']]){const px=a*Math.cos(t),py=b*Math.sin(t);let h=x.createRadialGradient(px,py,0,px,py,q*5);h.addColorStop(0,'rgba(255,240,225,.6)');h.addColorStop(1,'rgba(255,240,225,0)');x.fillStyle=h;x.fillRect(px-90,py-90,180,180);x.fillStyle=k;x.beginPath();x.arc(px,py,q,0,7);x.fill()}x.restore();
x.save();x.shadowColor=lt?'#fff':'#FFC49A';x.shadowBlur=112;x.fillStyle=lt?'#8FA6D8':'#0A1030';x.beginPath();x.arc(cx,cy,R,0,7);x.fill();x.restore();
x.save();x.beginPath();x.arc(cx,cy,R,0,7);x.clip();let p=x.createRadialGradient(cx,cy,R-330,cx,cy,R);(lt?[[0,'#7E97D0'],[.6,'#A9B9E6'],[.93,'#F3D9DE'],[1,'#fff']]:[[0,'#060A20'],[.62,'#0E1A48'],[.9,'#3C3B8E'],[.975,'#D9698F'],[1,'#FFE3BF']]).forEach(a=>p.addColorStop(...a));x.fillStyle=p;x.fillRect(0,600,1600,400);
if(!lt){x.fillStyle='#FFD08A';for(let i=0;i<150;i++){const k=Math.floor(rn()*7),ax=[200,480,700,980,1180,1420,1330][k]+(rn()+rn()-1)*110,ay=[880,905,850,900,840,915,960][k]+(rn()+rn()-1)*42;x.globalAlpha=rn()*.75;x.beginPath();x.arc(ax,ay,rn()*1.7+.3,0,7);x.fill()}x.globalAlpha=1}
let f=x.createLinearGradient(0,0,1600,0);f.addColorStop(0,'rgba(5,8,26,0)');f.addColorStop(.5,'rgba(5,8,26,0)');f.addColorStop(1,lt?'rgba(90,110,180,.25)':'rgba(5,8,26,.72)');x.fillStyle=f;x.fillRect(0,600,1600,400);x.restore();return c}
(async()=>{const b=await chromium.launch(),p=await b.newPage();
await p.addScriptTag({content:sky.toString()});
const put=(n,u)=>fs.writeFileSync(path.join(D,n),Buffer.from(u.split(',')[1],'base64'));
put('alba.jpg',await p.evaluate(()=>sky(0).toDataURL('image/jpeg',.86)));
put('alba-chiaro.jpg',await p.evaluate(()=>sky(1).toDataURL('image/jpeg',.86)));
if(process.argv[2]==='mini'){const old='data:image/jpeg;base64,'+fs.readFileSync(path.join(D,'miniature.jpg')).toString('base64');
put('miniature.jpg',await p.evaluate(async o=>{const i=new Image;i.src=o;await i.decode();const c=document.createElement('canvas');c.width=170;c.height=i.height+92;const x=c.getContext('2d');x.imageSmoothingQuality='high';x.drawImage(sky(0),0,80,2560,1385,0,0,170,92);x.drawImage(i,0,92);return c.toDataURL('image/jpeg',.9)},old));}
await b.close()})();
