'use strict';
const readline = require('node:readline');
const {SimClient}=require('./sim_client.js');
let sim=null;try{sim=new SimClient()}catch(err){console.error(String(err))}
const F=1,B=2,L=4,R=8,SHT=16;
const K=[0,F,B,L,R,F|L,F|R,B|L,B|R], D=Math.PI/180;
const p2=(x,y)=>x*x+y*y;
const wrap=a=>((a+540)%360)-180;
const aim=(x,y)=>Math.atan2(x,-y)/D;
const vx=a=>Math.sin(a*D), vy=a=>-Math.cos(a*D);
const clamp=(x,l,h)=>Math.max(l,Math.min(x,h));
const pointSeg=(x,y,x1,y1,x2,y2)=>{const dx=x2-x1,dy=y2-y1;const t=clamp(((x-x1)*dx+(y-y1)*dy)/(p2(dx,dy)||1),0,1);return p2(x-x1-dx*t,y-y1-dy*t)};
let M, H, lastRound=-1, lastTick=-1, prev={}, fireTick=-100, stall=0, lastText='', lastTalk=-100;
function prepare(maze){
 const s=maze.scale,w=maze.width,h=maze.height,V=[],W=[];
 for(const [x1,y1,x2,y2] of maze.walls){if(x1===x2)V.push([x1,Math.min(y1,y2),Math.max(y1,y2)]);else W.push([y1,Math.min(x1,x2),Math.max(x1,x2)])}
 M={s,w,h,V,W,wt:maze.wall_thickness/2};
 H=Array.from({length:w*h},()=>[]);
 for(let i=0;i<H.length;i++){const x=i%w,y=i/w|0;for(const [dx,dy] of [[1,0],[-1,0],[0,1],[0,-1]]){
  if(x+dx<0||y+dy<0||x+dx>=w||y+dy>=h)continue;
  if(clear((x+.5)*s,(y+.5)*s,(x+.5+dx)*s,(y+.5+dy)*s,0))H[i].push(i+dx+dy*w);
 }}
}
function clear(x,y,u,v,pad){
 const dx=u-x,dy=v-y;
 if(dx)for(const [t,a,b] of M.V){const q=(t-x)/dx;if(q>0&&q<1&&y+dy*q>a-pad&&y+dy*q<b+pad)return false}
 if(dy)for(const [t,a,b] of M.W){const q=(t-y)/dy;if(q>0&&q<1&&x+dx*q>a-pad&&x+dx*q<b+pad)return false}
 return true
}
function wc(x,y,r){
 if(x<r||y<r||x>M.w*M.s-r||y>M.h*M.s-r)return false;
 for(const [t,a,b] of M.V) if(Math.abs(x-t)<r&&y>a-r*.70&&y<b+r*.70)return false;
 for(const [t,a,b] of M.W) if(Math.abs(y-t)<r&&x>a-r*.70&&x<b+r*.70)return false;
 return true;
}
function cell(t){return clamp(t.x/M.s|0,0,M.w-1)+clamp(t.y/M.s|0,0,M.h-1)*M.w}
function routes(from){
 const d=Array(H.length).fill(999), n=Array(H.length).fill(-1), q=[from]; d[from]=0;n[from]=from;
 for(let j=0;j<q.length;j++)for(const c of H[q[j]])if(n[c]<0){d[c]=d[q[j]]+1;n[c]=j===0?c:n[q[j]];q.push(c)}
 return [d,n]
}
function go(t,n){
 const c=cell(t),f=n[c];if(f<0||f===c)return [t.x,t.y];
 return [(f%M.w+.5)*M.s,(Math.floor(f/M.w)+.5)*M.s]
}
function nearest(p, q, allies, dx, dy, length, width){
 if(length<=0)return false; const X=p.x+dx*length,Y=p.y+dy*length;
 return allies.some(t=>pointSeg(t.x,t.y,p.x,p.y,X,Y)<width*width && p2(t.x-p.x,t.y-p.y)>q*q);
}
function threats(o,m){
 const s=M.s, near=s*2.75, out=[];
 function add(b,typ,rad){
  if(b.ticks_left===0||p2(b.x-m.x,b.y-m.y)>near*near)return;
  if(!clear(m.x,m.y,b.x,b.y,0)&&p2(b.x-m.x,b.y-m.y)>s*s*.7)return;
  out.push([b.x,b.y,b.vx||0,b.vy||0,rad,typ,b.owner,b.ticks_left]);
 }
 for(const b of o.bullets||[])add(b,0,.255*s);
 for(const b of o.projectiles||[])if(b.kind!=='fragment'||b.armed) add(b,1,.265*s);
 for(const b of o.mines||[])if((b.deadly_delay||0)<9)add(b,2,.43*s);
 return out;
}
function weights(x,y,a,step,T,m){
 const s=M.s;let d=0;
 for(const [bx,by,gx,gy,r,k,owner,left] of T){
  if((left&&step>left)||(k===0&&owner===m.id&&left===250&&step===1))continue;
  let h=Math.sqrt(p2(x-bx-gx*step,y-by-gy*step))/r;
  if(k===0&&m.equipment&&m.equipment.kind==='shield')h*=1.9;
  if(k===2)h*=1.15;
  if(h<1.25)d+=Math.pow(1.25-h,2)*(step<4?82:28);
 }
 return d;
}
function planned(m,k,step=1,r=.245*M.s){
 let x=m.x,y=m.y,a=m.angle;
 for(let i=0;i<step;i++){
  a+=(k&R?10:0)-(k&L?10:0);
  const v=(k&F?.08:k&B?-.05:0)*M.s;if(!v)continue;
  const xx=x+vx(a)*v, yy=y+vy(a)*v;
  if(wc(xx,yy,r)){x=xx;y=yy}
  else if(wc(xx,y,r))x=xx;else if(wc(x,yy,r))y=yy;
 }
 return {x,y,angle:a};
}
function think(o,line){
 const m=o.me,tick=o.tick;
 if(tick===0||lastRound!==o.round||lastTick>=tick){
  prepare(o.maze);lastRound=o.round;prev={};fireTick=-100;stall=0;lastText='';lastTalk=-100;
  if(sim)try{sim.load_obs(line);sim.trace_bullet_hit(m.x,m.y,0,-M.s*.09,m.id,4);const row=o.tanks.map(()=>0);sim.probe([[row,row]],m.id)}catch(_){}
 }
 lastTick=tick;
 const old=prev[m.id];
 if(old&&p2(m.x-old.x,m.y-old.y)<.00010*M.s*M.s)stall++;else stall=0;
 const [dist,next]=routes(cell(m)), s=M.s;
 const allies=[], enemies=[];
 for(const t of o.tanks)if(t.alive&&t.id!==m.id){(m.team!=null&&t.team===m.team?allies:enemies).push(t)}
 const previous=prev;prev={};for(const t of o.tanks)prev[t.id]=t;
 if(!m.alive||!['playing','aftermath'].includes(o.phase))return [0,m.alive?'休整':'观战',''];
 let enemy=null,bestD=Infinity,inSight=false;
 for(const t of enemies){
  const raw=Math.hypot(t.x-m.x,t.y-m.y)/s, dn=dist[cell(t)], seen=clear(m.x,m.y,t.x,t.y,s*.035);
  const score=(seen?raw*.65:dn+raw*.13)+(t.equipment?.kind==='shield'?.42:0);
  if(score<bestD){bestD=score;enemy=t;inSight=seen}
 }
 let [gx,gy]=enemy?(inSight?[enemy.x,enemy.y]:go(enemy,next)):[m.x,m.y];
 let crate=null, crateD=Infinity;
 if(enemy && (m.weapon==='bullet'||!m.equipment) && o.crates?.length){
  for(const q of o.crates){
   if(q.weapon&&m.weapon!=='bullet'||q.equip&&m.equipment)continue;
   const d=dist[cell(q)]+Math.hypot(q.x-m.x,q.y-m.y)/s*.32;
   if(d<crateD){crate=q;crateD=d}
  }
  if(crateD<Math.min(4.6,bestD*.76+.75)&&(!inSight||bestD>1.45)){
   [gx,gy]=clear(m.x,m.y,crate.x,crate.y,.09*s)?[crate.x,crate.y]:go(crate,next)
  }else crate=null;
 }
 const ps=threats(o,m), weap=m.weapon||'bullet', urgent=ps.length;
 let loaded=false;const bind=()=>{if(!sim)return false;if(!loaded){sim.load_obs(line);loaded=true;}return true;};
 const candidates=[];
 let best=-Infinity,key=0,st='瞄准';
 if(m.my_rc_missile){
  const q=m.my_rc_missile;let g=enemy, bd=10000;
  for(const t of enemies){const dd=Math.hypot(q.x-t.x,q.y-t.y);if(dd<bd){g=t;bd=dd}}
  if(g){const nn=routes(cell(q))[1];const [x,y]=clear(q.x,q.y,g.x,g.y,.04*s)?[g.x,g.y]:go(g,nn);
   const b=wrap(aim(x-q.x,y-q.y)-q.angle);return [Math.abs(b)>7.5?(b<0?L:R):0,'遥控转向','']}
  return [0,'遥控收束',''];
 }
 if(m.control_locked)return [0,'蓄力中',''];
 const direct=!!(enemy&&inSight&&!crate);
 const eDist=enemy?Math.hypot(enemy.x-m.x,enemy.y-m.y)/s:100;
 const lastEnemy=enemy&&previous[enemy.id];
 const ttLead=clamp(eDist/.09-3,0,9)*.62;
 const qx=enemy?enemy.x+(lastEnemy?clamp(enemy.x-lastEnemy.x,-.08*s,.08*s)*ttLead:0):0;
 const qy=enemy?enemy.y+(lastEnemy?clamp(enemy.y-lastEnemy.y,-.08*s,.08*s)*ttLead:0):0;
 const shootAim=enemy?aim(qx-m.x,qy-m.y):m.angle;
 const stopForward=(tick-fireTick<=2&&weap==='bullet');
 for(const k of K){
  if(stopForward&&k&F)continue;
  let z=0, dist0=Math.hypot(gx-m.x,gy-m.y);
  const p1=planned(m,k,1),p2s=planned(m,k,2),p=planned(m,k,3);
  for(let j=1;urgent&&j<=6;j++){const u=j===1?p1:j===2?p2s:p;z-=weights(u.x,u.y,u.angle,j,ps,m)}
  if(enemy){
   const dd=Math.hypot(gx-p.x,gy-p.y), a=aim(gx-p.x,gy-p.y);
   z+=(dist0-dd)/s*(direct&&(eDist<.75)?-24:18);
   let ang=Math.abs(wrap(a-p.angle));
   if(!direct)ang=Math.min(ang,Math.abs(180-ang)+15);
   z-=ang*(direct?.066:.043);
   if(direct)z-=Math.abs(wrap(shootAim-p1.angle))*.078;
   if(stall>14&&!direct&&k&(F|B))z+=.86;
  } else if(k)z-=1.2;
  if(k&(F|B)&&p2(p.x-m.x,p.y-m.y)<.0004*s*s)z-=1.5;
  if(k&(L|R))z-=.14;
  if(k&B)z-=.17;
  for(const a of allies){const v=p2(p.x-a.x,p.y-a.y)/(s*s);if(v<.27)z-=2.2*(.27-v)}
  candidates.push([z,k]);
  if(z>best){best=z;key=k}
 }
 let forceDodge=false;
 const imminent=ps.some(([x,y,dx,dy,r])=>p2(x-m.x,y-m.y)<s*s*1.32||pointSeg(m.x,m.y,x,y,x+dx*7,y+dy*7)<s*s*.51);
 const beams=(o.lasers||[]).length+(o.death_rays||[]).length;
 if(sim&&(imminent||beams)&&o.tanks.length<=8){try{
  bind();
  candidates.sort((a,b)=>b[0]-a[0]);
  const mi=o.tanks.findIndex(t=>t.id===m.id), N=o.tanks.length;
  const row=(keys)=>{const r=Array(N).fill(0);r[mi]=keys;return r};
  const steps=N>=6?5:7;
  const trials=candidates.slice(0,N>=6?5:8);
  const make=(k)=>Array.from({length:steps},(_,i)=>row(i<3?k:k&(F|B)));
  const probes=sim.probe(trials.map(([,k])=>make(k)),m.id);
  let a=-Infinity;
  for(let j=0;j<probes.length;j++){
   const h=probes[j].hit_tick, weight=h!=null?-120+(h*5):0;
   const sc=trials[j][0]+weight;
   if(sc>a){[a,key]=[sc,trials[j][1]];forceDodge=j>0&&probes[0].hit_tick!=null;}
  }
 }catch(err){if(tick===0)console.error('probe '+String(err));}}
 let shooting=false;
 if(enemy){
  const pp=planned(m,key,1), a=pp.angle, dx=vx(a),dy=vy(a), mx=pp.x+dx*s*.28125,my=pp.y+dy*s*.28125;
  const last=previous[enemy.id], lx=last?clamp(enemy.x-last.x,-.08*s,.08*s):0,ly=last?clamp(enemy.y-last.y,-.08*s,.08*s):0;
  const travel=clamp(eDist/.09-3,0,9), px=enemy.x+lx*travel*.6,py=enemy.y+ly*travel*.6;
  const error=Math.abs(wrap(aim(px-pp.x,py-pp.y)-a));
  const straight=inSight&&error<clamp(16/Math.max(.55,eDist),5,29);
  const blockedAlly=nearest(pp,.15*s,allies,dx,dy,Math.min((eDist+.22)*s,12*s),.30*s);
  if(m.equipment?.kind==='el_toro'&&m.equipment.phase==='ready'&&weap==='bullet'){
   shooting=straight&&error<13&&eDist<1.55&&!blockedAlly&&!urgent;
  }else if(weap==='bullet'){
   if(!m.trigger_latched&&(m.live_bullets||0)<(m.max_bullets||5)&&!blockedAlly&&(straight||error<10&&eDist<2.6)){
    if(sim){try{
     bind(); const q=sim.trace_bullet_hit(mx,my,dx*s*.09,dy*s*.09,m.id, Math.min(58,Math.max(16,Math.ceil(eDist/.09)+14)));
     shooting=q.hit_tank!=null?enemies.some(t=>t.id===q.hit_tank):straight&&eDist<2.0&&!q.hit_shield&&clear(mx,my,px,py,0);
    }catch(_){shooting=straight&&eDist<1.7}}
    else shooting=straight&&eDist<1.4;
   }
  }else if(weap==='death_ray') shooting=!m.trigger_latched&&error<clamp(26/Math.max(1,eDist),9,22)&&!blockedAlly&&!urgent;
  else if(weap==='laser') shooting=!m.trigger_latched&&straight&&!blockedAlly;
  else if(weap==='frag'){
   const f=m.my_frag;
   if(f){
    const e=Math.min(...enemies.map(t=>Math.hypot(t.x-f.x,t.y-f.y)));
    shooting=!m.trigger_latched&&f.can_detonate&&e<s*.66&&Math.hypot(m.x-f.x,m.y-f.y)>s*.72&&!allies.some(t=>Math.hypot(t.x-f.x,t.y-f.y)<s*.8);
   }else shooting=!m.trigger_latched&&straight&&!blockedAlly&&eDist>.66;
  }else if(weap==='gatling'){
   shooting=!blockedAlly&&((m.gatling?.active&&m.gatling?.shots_left>0)||straight&&eDist<3.7);
  }else if(weap==='mine'){
   shooting=!m.trigger_latched&&!urgent&&eDist<3.5&&key&F&&!allies.some(t=>p2(t.x-m.x,t.y-m.y)<s*s);
  }else if(weap==='homing'||weap==='remote'){
   shooting=!m.trigger_latched&&straight&&!blockedAlly&&eDist>.62&&eDist<2.6&&!(o.projectiles||[]).some(p=>p.kind===weap&&p.owner===m.id);
  }
 }
 if(shooting&&forceDodge&&weap!=='gatling'&&weap!=='frag')shooting=false;
 if(shooting){key|=SHT;if(weap==='bullet'){fireTick=tick;key&=~F}}
 st=shooting?'火力压制':forceDodge?'预判闪避':urgent?'避弹':crate?'抢道具':direct?'盯防':enemy?'绕墙':'守住残局';
 let say='';
 if(m.team!=null&&tick-lastTalk>=18&&(st!==lastText||tick-lastTalk>48)){
  say=shooting?'我方开火，别进我的炮线':urgent?'附近有弹，注意散开':crate?'我去拿道具':direct?'眼前有对手，注意队友炮线':enemy?'我从通道接近对手':'先保命，等残局结算';
  lastTalk=tick;lastText=st;
 }
 return [key,st,say];
}
const rl=readline.createInterface({input:process.stdin,crlfDelay:Infinity});
rl.on('line',line=>{
 let o;
 try{o=JSON.parse(line)}catch(_){return}
 if(o.type!=='tick')return;
 let k=0,p='稳住',msg='';
 try{[k,p,msg]=think(o,line)}catch(err){if(o.tick<=1)console.error(String(err));}
 const reply={round:o.round,tick:o.tick,forward:!!(k&F),backward:!!(k&B),left:!!(k&L),right:!!(k&R),fire:!!(k&SHT),thought:p};
 if(msg)reply.say=msg;
 process.stdout.write(JSON.stringify(reply)+'\n');
});
