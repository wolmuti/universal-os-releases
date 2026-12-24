// Genera gli sfondi per il sistema: scritta intera (a), piccola in basso a destra (b), nessuna (c).
const {chromium}=require('playwright'),fs=require('fs');
const N=['wolmuti','wolmuti-orbita','aurora','notte','tramonto','dune','orbite','laguna','neve'],S=[7,8,0,1,2,3,4,5,6];
const small=[['Universal OS',700,58,2460,1330,-1,'right'],['by wolmuti',600,26,2458,1375,3,'right']];
(async()=>{const b=await chromium.launch({args:['--allow-file-access-from-files','--use-gl=angle','--use-angle=swiftshader','--enable-unsafe-swiftshader']});
const jobs=[];N.forEach((n,i)=>['a','b','c'].forEach((v,j)=>jobs.push([n+'-'+v,[S[i],...(j?[j==1?small:[]]:[])]])));
await Promise.all([0,1,2,3].map(async()=>{const p=await b.newPage();await p.goto('file://'+__dirname+'/sfondi.html');let x;while(x=jobs.shift()){const u=await p.evaluate(async s=>{const r=await draw(...s);const q=c.toDataURL('image/jpeg',.9);const o=document.createElement('canvas');o.id='c';c.replaceWith(o);return q},x[1]);fs.writeFileSync('out2/'+x[0]+'.jpg',Buffer.from(u.split(',')[1],'base64'))}}));await b.close()})()
