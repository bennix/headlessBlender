// 964-inspired coupe. X runs from nose to tail, Z points up. Dimensions in metres.
// Node is only the MCP client. All scene creation, export and rendering go through stdio.
import {spawn} from 'node:child_process'
import {createInterface} from 'node:readline'
import {resolve} from 'node:path'
import {mkdirSync} from 'node:fs'
const out=resolve(process.argv[2]||'911');mkdirSync(out,{recursive:true})
const paintName = process.env.PAINT || 'red'
if (!['red', 'silver'].includes(paintName)) throw Error('PAINT must be red or silver')
const width = Number(process.env.WIDTH || 1840)
const height = Number(process.env.HEIGHT || Math.round(width * .6))
const samples = Number(process.env.SS || (width * height * 4 <= 16777216 ? 2 : 1))
if (![width, height, samples].every(n => Number.isSafeInteger(n) && n > 0) || width * height * samples ** 2 > 16777216) {
  throw Error('Use positive integer WIDTH, HEIGHT and SS with WIDTH × HEIGHT × SS² ≤ 16,777,216')
}
const p=spawn(process.env.HB||'headless-blender',['--mcp'],{stdio:['pipe','pipe','inherit']})
const lines=createInterface({input:p.stdout})[Symbol.asyncIterator]();let id=0
async function rpc(method,params){p.stdin.write(JSON.stringify({jsonrpc:'2.0',method,id:++id,params})+'\n');const r=JSON.parse((await lines.next()).value);if(r.error)throw Error(JSON.stringify(r.error));return r.result}
async function call(name,args){const r=await rpc('tools/call',{name,arguments:args});if(r.isError)throw Error(r.content[0].text);return r.content[0].text}
const cmd=command=>call('scene_command',{command})
const {sin,cos,PI,sqrt,abs,min,max,exp}=Math,T=PI*2
const add=(a,b)=>a.map((x,i)=>x+b[i]),sub=(a,b)=>a.map((x,i)=>x-b[i]),mul=(a,k)=>a.map(x=>x*k),dot=(a,b)=>a.reduce((s,x,i)=>s+x*b[i],0)
const unit=a=>mul(a,1/Math.hypot(...a)),cross=([x,y,z],[a,b,c])=>[y*c-z*b,z*a-x*c,x*b-y*a]
const mix=(x,y,t)=>x*(1-t)+y*t,lerp=(a,b,t)=>a.map((x,i)=>mix(x,b[i],t)),clamp=x=>max(0,min(1,x)),sq=x=>x*x,gauss=x=>exp(-x*x)
const steps=(n,f)=>Array.from({length:n+1},(_,i)=>f(i/n,i))
function spline(data,x){
 if(x<=data[0][0])return data[0].slice(1)
 if(x>=data.at(-1)[0])return data.at(-1).slice(1)
 let i=data.findIndex(p=>p[0]>=x),b=data[i-1],c=data[i],a=data[i-2]||b,d=data[i+1]||c,h=c[0]-b[0],t=(x-b[0])/h
 return b.slice(1).map((v,k)=>{k++;return mix(v,c[k],t*t*(3-2*t))+t*(1-t)*h*((1-t)*(c[k]-a[k])/(c[0]-a[0])-t*(d[k]-b[k])/(d[0]-b[0]))})
}
const mat=(color,gloss=0,metal=0,smooth=true,emission=0)=>({color,gloss,metal,smooth,emission})
const paint = paintName === 'silver' ? mat([.52,.56,.61],.72,.58) : mat([0.505,0.008,0.003],0.84,0.028)
const edge=mat([0.006,0.005,0.006],0.04),rubber=mat([0.012,0.013,0.016],0.07),tread=mat([0.018,0.019,0.021],0.035),black=mat([0.008,0.009,0.011],0.36),glass={...mat([0.009,0.021,0.032],0.76,0.09),transmission:.48},silver=mat([0.64,0.67,0.7],0.66,0.68),chrome=mat([0.88,0.9,0.93],0.96,0.94),dark=mat([0.095,0.107,0.116],0.4,0.6),amber=mat([0.94,0.182,0.003],0.64,0.09,true,0.28),red=mat([0.49,0.003,0.005],0.82,0.15,true,0.18),white=mat([0.71,0.78,0.82],0.72,0.42,true,0.15),gold=mat([0.88,0.48,0.09],0.4,0.52)
let part;const parts=new Map()
function use(name,m){if(!parts.has(name))parts.set(name,{m,vertices:[],faces:[]});part=parts.get(name)}
function grid(n,k,fn,wrap=false,loop=false){
 const {vertices:v,faces:f}=part,base=v.length,w=wrap?k:k+1,h=loop?n:n+1
 for(let i=0;i<h;i++)for(let j=0;j<w;j++)v.push(fn(i/n,j/k,i,j))
 for(let i=0;i<n;i++)for(let j=0;j<k;j++){let a=base+i*w,b=base+(i+1)%h*w,l=(j+1)%w;f.push([a+j,b+j,b+l,a+l])}
}
function basis(axis){let u=unit(cross(axis,abs(axis[2])<.95?[0,0,1]:[0,1,0]));return [u,unit(cross(axis,u))]}
function lathe(c,axis,profile,n=48){
 const a=unit(axis),[u,v]=basis(a)
 grid(profile.length-1,n,(_,t,i)=>{let [r,h]=profile[i];return add(add(c,mul(a,h)),add(mul(u,r*cos(t*T)),mul(v,r*sin(t*T))))},true)
}
function disc(c,a,r,h,n=32){lathe(c,a,[[.00001,-h],[r,-h],[r,0],[.00001,0]],n)}
function torus(c,a,r,t,n=48,k=10){lathe(c,a,steps(k,x=>[r+t*cos(T*x),t*sin(T*x)]),n)}
function tube(points,r,k=7){
 let prev;const frames=points.map((p,i)=>{let a=unit(sub(points[min(i+1,points.length-1)],points[max(i-1,0)])),u=prev?unit(sub(prev,mul(a,dot(a,prev)))):basis(a)[0];prev=u;return [u,cross(a,u)]})
 grid(points.length-1,k,(_,t,i)=>{let [u,v]=frames[i];return add(points[i],mul(add(mul(u,cos(t*T)),mul(v,sin(t*T))),r))},true)
}
const sp=(x,k)=>Math.sign(x)*abs(x)**k
function oval(c,size,k=1,n=32,rotate=x=>x){
 grid(n/2,n,(s,t)=>{let a=(s-.5)*(PI-.0001),b=t*T;return add(c,rotate([size[0]*sp(cos(a)*cos(b),k),size[1]*sp(cos(a)*sin(b),k),size[2]*sp(sin(a),k)]))},true)
}
const Z=[0,0,1],X=[1,0,0],Y=[0,1,0],sides=[-1,1],wheels=[-1.22,1.052]
// Longitudinal stations: half width, hood/deck height, wing crest.
const stations=[
[-2.145,.12,.468,.47],[-2.115,.45,.482,.488],[-2.04,.68,.512,.54],[-1.945,.788,.545,.625],[-1.805,.847,.588,.718],[-1.6,.866,.623,.774],[-1.28,.868,.668,.814],[-1.02,.851,.721,.823],[-.84,.834,.756,.812],[-.6,.812,.788,.796],[-.18,.805,.798,.795],[.28,.817,.801,.802],[.61,.857,.803,.821],[.96,.891,.824,.863],[1.21,.9,.834,.879],[1.51,.885,.81,.851],[1.82,.843,.765,.792],[1.97,.786,.737,.74],[2.044,.65,.692,.685],[2.096,.36,.642,.638],[2.111,.07,.602,.604]]
function arch(x){return min(...wheels.map(f=>abs(x-f)))}
function floorZ(x){let d=arch(x);return d<.362?.315+sqrt(max(0,.362**2-d*d)):d<.378?mix(.315,.157,(d-.362)/.016):.157}
function shell(x,s,t){
 let [w,h,f]=spline(stations,x),d=arch(x),lo=floorZ(x),bulge=gauss((x+1.44)/.57),lip=gauss((x-1.14)/.54)
 let a=max(lo+.012,f-.095),b=max(lo+.008,mix(lo,a,.69)),c=mix(lo,b,.38)
 let profile=[[0,0,h+.009],[.21,.25,h+.005],[.4,.48,h],[.49,.56,h+.009],[.59,.66,mix(h,f,.49)],[.69,.785,f-.003],[.735,.83,f],[.78,.89,f-.011],[.825,.949,f-.039],[.86,.978,a],[.9,.988,b],[.96,.984,c],[1,.95,lo]]
 let [v,z]=spline(profile,t)
 let width=w*v+(t>.78?.021*gauss((t-.948)/.045)*(bulge+lip):0)
 let height=z+.020*gauss((x+1.52)/.46)*gauss((t-.71)/.17)
 if(x>1.464)width-=.098*clamp((x-1.464)/.14)*clamp((.695-height)/.15)
return [x,s*width,height]
}
const xs=steps(212,t=>mix(-1.62,2.111,t)).concat(...wheels.map(x=>steps(58,t=>x+.362*sin(PI*(t-.5))))).sort((a,b)=>a-b).filter((x,i,arr)=>!i||x-arr[i-1]>1e-6)
for(let s of sides){
 use('01 Coachwork',paint)
 grid(xs.length-1,54,(_,t,i)=>shell(xs[i],s,mix(.458,1,t)))
 const start=xs.findIndex(x=>x>-.952)
 if(s===1)grid(xs.length-1-start,48,(_,t,i)=>shell(xs[i+start],t<.5?-1:1,abs(2*t-1)*.458))
 use('Wheel housings',edge);grid(xs.length-1,2,(_,t,i)=>{let [x,y,z]=shell(xs[i],s,1);return [x,y*(1-t*.35),z-.012*t]})
 for(let f of wheels){
 let archline=steps(80,t=>shell(f-.362*cos(PI*t),s,1))
 use('Rolled arches',paint);tube(archline,.013,10)
 use('Arch lining',black);tube(archline.map(([x,y,z])=>[x,y-s*.015,z-.012]),.012)
 }
 use('Rockers',paint);oval([-.084,s*.79,.191],[.746,.046,.058],.24,32)
 use('Sill seal',rubber);tube(steps(42,t=>[mix(-.836,.662,t),s*.82,.238]),.009)
 use('Hood shutlines',edge);tube(steps(63,t=>{let [x,y,z]=shell(mix(-1.62,-.846,t),s,.458);return [x,y,z+.003]}),.0033)
}
use('Chassis',edge);oval([0,0,.195],[1.94,.682,.058],.23,36)
// Greenhouse: rounded roof, rake and tumblehome.
const roof=[[-.965,.722,.58,.723],[-.87,.826,.593,.754],[-.642,1.023,.598,.77],[-.36,1.241,.593,.784],[-.208,1.302,.583,.792],[.012,1.333,.57,.795],[.276,1.324,.568,.797],[.512,1.269,.57,.8],[.764,1.161,.579,.805],[1.034,1.02,.588,.821],[1.34,.87,.598,.827],[1.57,.806,.61,.803]]
function cap(x,s,t){
 let [z,w,base]=spline(roof,x),rise=max(.008,z-base),wid=.743-.036*gauss((x-1.58)/.6)
 let [y,h]=spline([[0,0,1],[.36,w*.62,.983],[.56,w*.94,.936],[.61,w,.899],[.65,w+.025,.84],[.85,mix(w,wid,.71),.385],[1,wid,0]],t)
 return [x,s*y,base+rise*h]
}
function panel(x,s,t,bias=.006){let a=cap(x,s,t);a[1]+=s*bias*min(t*2,1);a[2]+=bias*(1-t*.75);return a}
use('Interior beltline',rubber);oval([.09,0,.81],[.88,.714,.024],.36,42)
for(let s of sides){
 use('Interior door cards',black);tube(steps(40,t=>[mix(-.74,.861,t),s*.699,.82]),.025,14)
 use('02 Roof and pillars',paint)
 if(s===1)grid(44,48,(u,v)=>{let t=abs(2*v-1);return cap(mix(-.342+.036*t*t,.597+.04*t*t,u),v<.5?-1:1,t*.574)})
 for(let rear of [false,true]){
 grid(16,24,(u,t)=>cap(rear?mix(1.302-.045*t*t,1.57,u):mix(-.965,-.824+.036*t*t,u),s,t*.574))
 }
 grid(92,9,(u,t)=>cap(mix(-.953,1.53,u),s,mix(.544,.677,t)))
 grid(90,4,(u,t)=>cap(mix(-.953,1.53,u),s,mix(.95,1,t)))
 for(let rear of [false,true]){
 grid(28,27,(u,t)=>cap(rear?mix(1.174-.48*(1-t)**2,1.56,u):mix(-.96,-.268-.493*t,u),s,mix(.668,.96,t)))
 }
 use('Drip rail',paint);tube(steps(72,t=>panel(mix(-.85,1.34,t),s,.61)),.012)
 for(let rear of [false,true]){
 function window(u,t){
 let x=rear?mix(.586+.04*t*t,1.322-.045*t*t,u):mix(-.858+.034*t*t,-.336+.041*t*t,u)
 return panel(x,s,t*.552,.009)
 }
 if(s===1){use(rear?'Rear windshield':'Windshield',glass);grid(48,56,(u,t)=>{let [x,y,z]=window(u,abs(t*2-1));return [x,t<.5?-y:y,z]})}
 use('Glass seals',rubber)
 for(let a of [0,1])tube(steps(34,t=>window(a,t)),.012)
 tube(steps(46,t=>window(t,1)),.014)
 if(rear){use('Heater traces',dark);for(let j=1;j<14;j++)tube(steps(18,t=>window(j/14,t)),.00065,4)}
 }
 for(let quarter of [false,true]){
 function sidewindow(u,t){
 let x=quarter?mix(.382+.018*t,1.19-.48*(1-t)**2,u):mix(-.276-.493*t,.33+.016*t,u)
 let v=mix(.672+.014*(1-u),.957,t)
 return panel(x,s,v,.009)
 }
 use(quarter?'Quarter glass':'Door glass',glass);grid(54,14,sidewindow)
 for(let t of [0,1]){
 use('Window gaskets',rubber);tube(steps(48,u=>sidewindow(u,t)),.014)
 tube(steps(19,u=>sidewindow(t,u)),.014)
 }
 }
 use('B pillars',black);grid(4,16,(u,t)=>panel(.33+.054*u+.018*t,s,mix(.659,.963,t),.0095))
 use('Door joints',edge)
 const seam=(x,t)=>{let [a,b,c]=shell(x,s,t);return [a,b+s*.002,c+.001]}
 for(let x of [-.774,.415])tube(steps(48,t=>seam(x+.025*t,mix(.785,.977,t))),.0036)
 tube(steps(54,t=>seam(mix(-.749,.44,t),.977)),.0035)
 use('Handle recesses',black);oval([.252,s*.806,.684],[.09,.016,.022],.6,24)
 use('Handles',paint);oval([.252,s*.825,.692],[.092,.015,.014],.4,24)
 use('Lock',chrome);disc([.328,s*.844,.691],[0,s,0],.009,.006,12)
 use('Mirror stems',black);tube([[-.584,s*.731,.847],[-.59,s*.815,.876],[-.616,s*.888,.927]],.027,12)
 use('Mirrors',paint);oval([-.63,s*.918,.952],[.072,.121,.062],.64,36)
 use('Mirror insert',dark);oval([-.575,s*.918,.954],[.016,.107,.05],.61,28)
}
// Tyres, cross-drilled brakes, staggered alloys and recessed five-spoke centres.
for(let f of wheels)for(let s of sides){
 const rear=f>0,cy=rear?.775:.754,axis=[0,s,0],hub=[f,s*cy,.32],pos=(r,a,h)=>[f+r*cos(a),s*(cy+h),.32+r*sin(a)]
 const rim=rear?.107:.094
 use('Sidewalls',rubber)
 lathe(hub,axis,[[.211,rim-.008],[.223,rim+.001],[.246,rim+.007],[.273,rim+.007],[.301,rim-.002],[.315,rim-.016],[.32,rim-.032],[.32,-rim+.025],[.314,-rim+.006],[.29,-rim],[.217,-rim],[.211,rim-.008]],96)
 for(let r of [.227,.239,.291,.298])torus(pos(0,0,rim+(r<.28?.005:0)),axis,r,.0018,80,6)
 use('Tyre grooves',edge)
 for(let t of [-.053,-.018,.018,.053])torus(pos(0,0,t),axis,.3194,.0016,96,5)
 use('Tyre markings',mat([.032,.033,.037],.08))
 for(let j=0;j<40;j++){
 const a=T*j/40
 if(j%10<7)tube([pos(.251,a,rim+.006),pos(.263,a+.021,rim+.006),pos(.267,a+.033,rim+.006)],.0016,5)
 }
 use('Tyre shoulders',tread)
 for(let j=0;j<72;j++){
 const a=j*T/72
 for(let z of [-1,1])tube([pos(.32,a,z*.05),pos(.319,a+.037,z*(rim-.026)),pos(.311,a+.054,z*(rim-.01))],.0019,4)
 }
 use('Wheel barrels',dark);lathe(hub,axis,[[.224,rim],[.224,-rim],[.198,-rim],[.198,rim]],80)
 use('Polished lips',chrome);lathe(hub,axis,[[.226,rim],[.224,rim+.004],[.22,rim+.006],[.211,rim+.002],[.201,rim-.011],[.197,rim-.02]],96)
 use('Rotors',mat([.21,.207,.2],.33,.54));disc(pos(0,0,.038),axis,.165,.02,72)
 use('Cross drilling',edge)
 for(let j=0;j<22;j++)for(let i=0;i<3;i++)disc(pos(.117+i*.017,T*j/22+i*.045,.0386),axis,.0038,.002,8)
 use('Brake calipers',red);oval(pos(.135,rear?PI:0,.052),[.033,.019,.078],.38,20)
 use('Spokes',silver)
 lathe(hub,axis,[[.00001,rim-.012],[.055,rim-.011],[.079,rim-.019],[.094,rim-.031],[.09,.04]],48)
 for(let i=0;i<5;i++){
 const a=T*i/5+.24
 grid(14,18,(u,t)=>{let r=.068+u*.141,w=.038-.014*sin(PI*u)+.009*u**4
 return pos(r,a+.103*u+w*sp(cos(t*T),.52)/r,rim-.034+.011*cos(T*u)+.017*sp(sin(t*T),.5))},true)
 }
 use('Lug recesses',black);for(let i=0;i<5;i++)disc(pos(.055,T*(i+.5)/5+.24,rim-.009),axis,.012,.01,16)
 use('Lugs',dark);for(let i=0;i<5;i++)disc(pos(.055,T*(i+.5)/5+.24,rim-.005),axis,.0075,.006,6)
 use('Hub caps',silver);disc(pos(0,0,rim-.005),axis,.035,.014)
 use('Centre badge',gold);disc(pos(0,0,rim-.003),axis,.016,.004,16)
 use('Badge inlay',black);disc(pos(0,0,rim-.001),axis,.008,.003,14)
}
// The front clip ends at one shared transverse section just ahead of the tyre.
function bumper(q,z,off){
 let s=Math.sign(q),v=abs(q)
 let corner=2.18-.087*sq(.75/.76)-.098*(.75/.822)**10
 if(v<=.75)return [-2.18+.087*sq(v/.76)+.098*(v/.822)**10-off,q,z]
 let t=(v-.75)*4
 let [x,y]=spline([[0,-corner-off,.75],[.135,-1.993-off*.82,.790+off*.52],[.32,-1.909-off*.34,.835+off*.78],[.63,-1.787,.855+off],[1,-1.62,.86+off*.65]],t)
 return [x,s*y,z]
}
const apron=q=>bumper(q,.5,-.018)
function hood(s,u,v){
 let front=apron(s*.428*v),back=shell(-1.62,s,.458*v)
 let x=mix(front[0],back[0],u)
 let endSlope=(shell(-1.619,s,.458*v)[2]-back[2])/.001
 let z=mix(front[2],back[2],u)+u*u*(u-1)*((back[0]-front[0])*endSlope-(back[2]-front[2]))
 return [x,mix(front[1],back[1],u),z]
}
use('Bonnet',paint)
const join=xs.findIndex(x=>x>-.952)
grid(40+join,48,(_,v,i)=>{let s=v<.5?-1:1,t=abs(2*v-1)
return i<40?hood(s,i/40,t):shell(xs[i-40],s,.458*t)})
for(let s of sides){
 use('Hood shutlines',edge);tube(steps(46,t=>add(hood(s,mix(.159,1,t),1),[0,0,.0015])),.0031)
}
use('Bonnet outline',edge)
tube(steps(56,t=>add(hood(t<.5?-1:1,.136+.023*(2*t-1)**8,abs(2*t-1)),[0,0,.0015])),.0032)
// Bumpers wrap into the front and rear wings.
for(let rear of [false,true]){
 let sign=rear?1:-1
 const skin=(y,z,offset=0)=>[sign*((rear?2.154:2.18)-.087*sq(y/.76)-.098*(y/.822)**10+offset),y,z]
 function strip(name,m,profile){
 use(name,m)
 function wrap(u,i){
 let v=abs(u),d=Math.sign(u),[z,off]=profile[i]
 if(!rear)return bumper(u,z,off);if(v<=.75)return skin(u,z,off)
 let t=(v-.75)/.25,[x]=skin(.75,z,off),end=rear?1.447:1.615
 let [xx,yy]=spline([[0,x*sign,.75],[.12,x*sign-.047,.787],[.32,x*sign-.116,.816+off*.6],[.67,mix(x*sign,end,.64),.828+off],[1,end,(rear?.882:.821)+off]],t)
 return [sign*xx,d*(yy+.039*sin(PI*t)),z]
 }
 grid(240,profile.length-1,(u,_,__,i)=>wrap(2*u-1,i))
 }
 if(!rear){
 strip('Front apron',paint,[[.127,-.036],[.16,.008],[.195,.01],[.253,-.014],[.33,-.012],[.354,-.008],[.367,.01],[.426,.009],[.452,.002],[.48,-.006],[.496,-.012],[.5,-.018]])
 strip('Chin lip',rubber,[[.109,-.018],[.122,.012],[.138,.012],[.151,0]])
 strip('Bumper gasket',edge,[[.421,.011],[.425,.013],[.441,.012],[.446,.009]])
 strip('Upper seam',edge,[[.495,-.010],[.501,-.017]])
 strip('Impact strip',black,[[.333,-.006],[.34,.014],[.351,.02],[.361,.017],[.369,.01]])
 for(let s of sides){
 use('Bumper end seals',edge);tube(steps(22,t=>bumper(s,.15+.348*t,.005)),.007)
 use('Apron ends',paint)
 grid(16,3,(t,v)=>lerp(bumper(s,.135+.364*t,.004),[-1.606,s*.78,.155+.36*t],v))
 }
 }else{
 strip('Rear valance',paint,[[.161,-.078],[.196,-.029],[.261,.014],[.324,.019],[.409,.02],[.449,.016],[.51,.009],[.549,0],[.657,-.022],[.69,-.076]])
 strip('Rear rubber',black,[[.427,.019],[.451,.026],[.47,.021]])
 strip('Reflector panel',red,[[.531,.004],[.547,.014],[.647,.014],[.66,.003]])
 strip('Tail seal',edge,[[.652,.012],[.666,.006]])
 }
 function panelFace(name,m,mid,width,z,h,off){
 use(name,m);grid(28,6,(u,v)=>skin(mid+width*(u-.5),z+h*(v-.5)*(1-.11*(2*u-1)**12),off+.004*sin(PI*v)))
 }
 if(!rear){
 panelFace('Cooling aperture',edge,0,.635,.242,.109,.017)
 for(let j=0;j<4;j++)panelFace('Intake slats',dark,0,.615,.201+.025*j,.006,.023)
 for(let s of sides){
 panelFace('Light surrounds',black,s*.566,.399,.265,.135,.024)
 panelFace('Fog lenses',white,s*.473,.169,.265,.101,.03)
 panelFace('Indicators',amber,s*.664,.175,.265,.1,.031)
 for(let j=0;j<16;j++)panelFace('Amber prisms',mat([.83,.126,.001],.87,.34),s*(.582+.0106*j),.003,.265,.094,.036)
 for(let j=0;j<3;j++)panelFace('Indicator lenses',amber,s*.664,.167,.236+.03*j,.002,.038)
 for(let j=0;j<14;j++)panelFace('Lens ribs',silver,s*(.402+.011*j),.0015,.264,.092,.036)
 }
 }else{
 for(let s of sides){
 panelFace('Rear signals',amber,s*.686,.19,.603,.074,.019)
 panelFace('Reverse lights',white,s*.448,.084,.591,.079,.019)
 panelFace('Brake lamp',red,s*.547,.1,.599,.097,.022)
 }
 panelFace('Plate frame',black,0,.503,.353,.128,.042)
 panelFace('Registration plate',white,0,.475,.353,.109,.047)
 panelFace('Blue plate tab',mat([.004,.036,.23]),-.219,.033,.353,.106,.053)
 function text(str,z,size,off,radius,col,spacing){
 const font={P:['06004051524303'],O:['104051554616050110'],R:['060040423203','2346'],S:['5000010323535606'],C:['501001051656'],H:['0006','5056','0353'],E:['50000656','0343'],9:['05065650000353'],1:['012026','0646'],6:['50100106565303'],4:['400454','4046'],T:['0050','2026']}
 use('Script '+str,col)
 for(let [i,char] of [...str].entries())for(let path of font[char]||[]){
 let pts=[];for(let j=0;j<path.length;j+=2)pts.push(skin((i-(str.length-1)/2)*spacing+(+path[j]-2.5)*size/6,z+(3-path[j+1])*size/6,off))
 for(let j=1;j<pts.length;j++)tube([pts[j-1],pts[j]],radius,7)
 }
 }
 text('PORSCHE',.598,.044,.024,.0037,black,.087)
 text('911 964',.355,.062,.056,.005,edge,.056)
 }
}
for(let s of sides){

 const center=[-1.872,s*.637,.662],axis=unit([-.88,s*.061,.466]),[u,v]=basis(axis)
 const lamp=(x,y,d)=>add(center,add(mul(u,x),add(mul(v,y),mul(axis,d))))
 // One annular surface from the actual headlight bezel to the hood,
 // bumper, side return and aft fender. No body faces inside the opening.
 const n=144,k=38
 let low=.86,high=.98
 for(let i=0;i<24;i++){let mid=(low+high)/2;if(shell(-1.62,s,mid)[2]>.50)low=mid;else high=mid}
 const rearEnd=shell(-1.62,s,low)
 const rim=steps(n-1,(_,i)=>{
 let a=spline([[0,-126],[1,-66],[2,-25],[2.2,13],[2.4,62],[2.52,88],[2.69,126],[2.85,154],[3,174],[4,234]],i*4/n)[0]*PI/180
 return lamp(s*.147*cos(a),-.147*sin(a),.002)
 })
 const border=steps(n-1,(_,i)=>{
 let f=i*4/n,j=Math.floor(f),t=f-j
 if(j===0)return apron(s*mix(.428,.815,t))
 if(j===1)return add(apron(s*mix(.815,1,t)),mul(sub(rearEnd,apron(s)),t**5))
 if(j===2)return shell(-1.62,s,mix(low,.458,t))
 return hood(s,1-t,1)
 })
 const rings=steps(k,t=>rim.map((p,i)=>lerp(p,border[i],t)))
 // Relax the interior in both directions while keeping the mating edges fixed.
 for(let it=0;it<330;it++)for(let j=1;j<k;j++)for(let i=0;i<n;i++){
 let p=rings[j][i],a=rings[j-1][i],b=rings[j+1][i],l=rings[j][(i+n-1)%n],r=rings[j][(i+1)%n]
 const w=.062+.072*(1-j/k)
 for(let d=0;d<3;d++)p[d]+=1.55*((a[d]+b[d]+w*(l[d]+r[d]))/(2+2*w)-p[d])
 }
 // Match the longitudinal tangent of the main body at the aft boundary.
 for(let i=2*n/4+1;i<3*n/4;i++){
 let q=i*4/n-2,t=mix(low,.458,q)
 let tangent=mul(sub(shell(-1.615,s,t),shell(-1.62,s,t)),200)
 let strength=clamp(min(q,1-q)*7)
 for(let j=1;j<k;j++){
 let p=rings[j][i],end=border[i],weight=strength*clamp((j/k-.12)/.88)**1.65
 for(let d=1;d<3;d++)p[d]=mix(p[d],end[d]+(p[0]-end[0])*tangent[d],weight)
 }
 }
 use('Headlight nacelles',paint);grid(k,n,(t,b,j,i)=>rings[j][i],true)
 // A recessed return closes the join behind the curved panel.
 grid(36,2,(u,t)=>{let [x,y,z]=shell(-1.62,s,mix(low,.458,u));return [x+.007*t,y*(1-.014*t),z-.01*t]})
 use('Lamp gaskets',rubber);torus(center,axis,.148,.0085,64)
 use('Lamp bezels',paint);lathe(center,axis,[[.15,.001],[.147,.014],[.14,.024],[.132,.028],[.126,.024]],64)
 use('Reflector trim',chrome);torus(lamp(0,0,.021),axis,.125,.005,64)
 use('H4 lenses',mat([.37,.43,.46],.94,.78,true,.08))
 lathe(center,axis,steps(16,t=>[.124*(1-t)+.00001,.024+.039*(2*t-t*t)]),72)
 use('Fluted glass',mat([.44,.48,.53],.73,.45,true,.13))
 for(let j=-10;j<=10;j++){
 let x=.011*j,h=sqrt(.12**2-x*x)
 tube(steps(12,t=>{let y=mix(-h,h,t);return lamp(x,y,.064-.039*(x*x+y*y)/.124**2)}),.0011,5)
 }
 use('Projector rings',chrome)
 for(let r of [.069,.106])torus(lamp(0,0,.064-.039*(r/.124)**2),axis,r,.0017,64,5)
 use('Light dividers',dark);tube(steps(26,t=>{let x=mix(-.117,.117,t);return lamp(x,-.02,.064-.039*(x*x+.0004)/.124**2)}),.0019,6)
 use('Wing signals',amber);oval([-.818,s*.831,.591],[.044,.012,.016],.5,18)
}
function crest(x,y,h){
 const X=-1.929+x,s=y<0?-1:1
 let v=abs(y)/.44,u=0
 for(let i=0;i<3;i++){
 let a=hood(s,0,v),b=hood(s,1,v)
 u=(X-a[0])/(b[0]-a[0])
 v+=s*(y-hood(s,u,v)[1])/.44
 }
 return [X,y,hood(s,u,v)[2]+.0016+h]
}
use('Bonnet badge',gold)
grid(16,16,(a,b)=>crest((a-.5)*.085,(b-.5)*.063*sqrt(1-(1-a)**2*.996),.0005*sin(a*PI)))
for(let j=0;j<5;j++){
 use(j%2?'Crest black':'Crest red',j%2?edge:red)
 let y=j<3?-.014:.014
 tube([crest(-.024+j*.012,y-.011,.001),crest(-.024+j*.012,y+.011,.001)],.003,6)
}
use('Crest centre',black);oval(crest(0,0,.003),[.014,.01,.0015],.76,16,([x,y,z])=>[x,y,z+x*.26])
use('Crest rim',gold)
for(const sign of [-1,1])tube(steps(36,t=>crest((t-.5)*.085,sign*.0315*sqrt(1-(1-t)**2*.996),0)),.002,8)
tube([crest(.0425,-.0315,0),crest(.0425,.0315,0)],.002,8)
use('Crest stripe',gold);tube([crest(-.008,-.002,.005),crest(.008,.003,.005)],.002,6)
for(let s of sides){
 use('Wiper blades',rubber)
 tube(steps(32,t=>panel(-.767+.017*t,s,.05+t*.445,.023)),.006)
 tube(steps(20,t=>panel(-.856+.126*t,s,.19+.186*t,.028)),.007)
}
use('Cowl seal',rubber);tube(steps(54,t=>{let [x,y,z]=panel(-.861,t<.5?-1:1,.54*abs(t*2-1),.012);return [x-.007,y,z]}),.007)
use('Cowl vents',black)
for(let j=-17;j<=17;j++){let s=Math.sign(j)||1;let t=abs(j)*.015;tube(steps(5,u=>panel(-.93+.038*u,s,t,.006)),.004,6)}
use('Dashboard',rubber)
oval([-.61,0,.808],[.224,.662,.06],.46,40)
oval([-.498,-.336,.865],[.138,.231,.077],.62,36)
use('Column',black);tube([[-.52,-.335,.829],[-.312,-.335,.927]],.032,14)
use('Steering wheel',rubber);torus([-.313,-.335,.914],unit([1,0,.56]),.159,.015,56,10)
for(let s of sides){
 use('Steering spokes',black);tube([[-.313,-.335,.914],[-.31,-.335+.15*s,.914]],.022,10)
 use('Leather',mat([.128,.061,.026],.17))
 oval([.17,s*.334,.889],[.093,.223,.272],.57,32,([x,y,z])=>[x+.22*z,y,z])
 oval([.234,s*.334,1.112],[.083,.16,.107],.64,32)
 for(let j of sides)oval([.116,s*.334+j*.174,.906],[.077,.055,.204],.63,24)
 use('Seat trim',rubber);for(let j=-3;j<=3;j++)tube([[.05,.334*s+j*.039,.806],[.099,.334*s+j*.039,1.022]],.003)
}
use('Rear parcel shelf',black);oval([.97,0,.838],[.388,.638,.034],.36,28)
use('Rear-view mirror',black);oval([-.324,0,1.157],[.032,.133,.042],.39,24)
use('Deck grille',edge)
grid(22,34,(u,t)=>{let [x,y,z]=shell(mix(1.54,1.872,u),t<.5?-1:1,abs(2*t-1)*.471);return [x,y,z+.006]})
for(let i=0;i<13;i++){
 use('Engine lid slats',black);tube(steps(36,t=>{let [x,y,z]=shell(1.554+.025*i,t<.5?-1:1,abs(2*t-1)*.467);return [x,y,z+.013]}),.007)
}
// Side fuel filler cap, driver's fender.
use('Filler seam',black)
tube(steps(60,t=>{let [x,y,z]=shell(-1.045+.079*cos(T*t),-1,.855+.033*sin(T*t));return [x,y-.002,z+.001]}),.0025,6)
use('Exhaust lip',chrome);lathe([2.037,-.535,.151],X,[[.05,-.19],[.05,.053],[.047,.058],[.042,.058],[.041,.026]],40)
use('Exhaust bore',edge);disc([2.067,-.535,.151],X,.042,.05)
try{
 await rpc('initialize',{protocolVersion:'2025-11-25',capabilities:{},clientInfo:{name:'car-model',version:'1'}})
 p.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n')
 const materials={};let count=0
 for(const [name,{m,vertices,faces}] of parts){
 if(vertices.flat().some(x=>!Number.isFinite(x)))throw Error('invalid '+name)
 await cmd({op:'mesh',name,mesh:{vertices:vertices.map(v=>v.map(x=>+x.toFixed(7))),faces}})
 materials[name]=m;count+=faces.length
 }
 console.log(parts.size,'parts',count,'faces')
 const file=ext=>resolve(out,'911.'+ext)
 if(!process.env.PREVIEW){
 console.log(await cmd({op:'export_blend',path:file('blend'),compress:true,materials}))
 console.log(await cmd({op:'export_obj_file',path:file('obj')}))
 }
 const views={nose:[-.676,1.225,5.4,2.62,.517,-1.525],low:[-.585,1.415,7.47,5.14,.586],wheel:[-.25,1.357,4.2,1.97,.403,-1.1],front:[-.731,1.327,8.55,5.38,.605],rear:[.85,1.289,9,5.23,.642],side:[0,1.468,11,5.01,.644]}
 for(let key of (process.env.VIEWS||'front,nose,rear,side').split(',')){
 let [a,b,d,span,z,tx=0]=views[key]
 let camera={position:[tx+d*sin(a)*sin(b),-d*cos(a)*sin(b),z+d*cos(b)],rotation_euler:[b,0,a],horizontal_fov:2*Math.atan(span/(2*d)),width,height,samples_per_axis:samples,background:[.56,.603,.655],studio:{floor:-.0003,materials,occlusion_samples:+(process.env.AO||12)}}
 console.log(await call('render_png_file',{path:resolve(out,key+'.png'),camera}))
 }
}finally{p.stdin.end()}
