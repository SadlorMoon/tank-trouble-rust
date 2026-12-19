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
let M, H, lastRound=-1, lastTick=-1, prev={}, fireTick=-100, stall=0, lastText='', lastTalk=-100, dodgeK=0, dodgeTo=-1, escape=null, lastMine=-100, crowdGoal=null, seenMines=[], wallK=0, wallUntil=-1, wallAt=-100, lastAfter=[];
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
 const m=o.me,tick=o.tick,started=performance.now();
 if(tick===0||lastRound!==o.round||lastTick>=tick){
  prepare(o.maze);lastRound=o.round;prev={};fireTick=-100;stall=0;lastText='';lastTalk=-100;dodgeK=0;dodgeTo=-1;escape=null;lastMine=-100;crowdGoal=null;seenMines=[];wallK=0;wallUntil=-1;wallAt=-100;lastAfter=[];
  if(sim)try{sim.load_obs(line);sim.trace_bullet_hit(m.x,m.y,0,-M.s*.09,m.id,4);const row=o.tanks.map(()=>0);sim.probe([[row,row]],m.id)}catch(_){}
 }
 lastTick=tick;
 const old=prev[m.id];
 if(old&&p2(m.x-old.x,m.y-old.y)<.00022*M.s*M.s)stall++;else stall=Math.max(0,stall-3);
 const [dist,next]=routes(cell(m)), s=M.s;
 const allies=[], enemies=[];
 for(const t of o.tanks)if(t.alive&&t.id!==m.id){(m.team!=null&&t.team===m.team?allies:enemies).push(t)}
 const previous=prev;prev={};for(const t of o.tanks)prev[t.id]=t;
 if(!m.alive||!['playing','aftermath'].includes(o.phase))return [0,m.alive?'休整':'观战',''];
 let enemy=null,bestD=Infinity,inSight=false;
 for(const t of enemies){
  const raw=Math.hypot(t.x-m.x,t.y-m.y)/s, dn=dist[cell(t)], seen=clear(m.x,m.y,t.x,t.y,s*.035);
  let score=(seen?raw*.65:dn+raw*.13)+(t.equipment?.kind==='shield'?.42:0);
  if(allies.length>0&&o.tanks.length>=6&&seen){const peer=Math.min(...allies.map(a=>Math.hypot(a.x-t.x,a.y-t.y)/s));if(peer<1.65)score-=.22;}
  if(score<bestD){bestD=score;enemy=t;inSight=seen}
 }
 let [gx,gy]=enemy?(inSight?[enemy.x,enemy.y]:go(enemy,next)):[m.x,m.y];
 let crate=null, crateD=Infinity;
 const factions=new Set(enemies.map(t=>t.team??('p'+t.id)));
 const multi=o.tanks.length>=4&&factions.size>=3;
 const initialPeers=m.team==null?0:o.tanks.filter(t=>t.id!==m.id&&t.team===m.team).length;
 const localClash=enemy&&enemies.some(a=>a.id!==enemy.id&&((a.team??a.id)!==(enemy.team??enemy.id))&&p2(a.x-enemy.x,a.y-enemy.y)<s*s*4.5);
 const reserve=enemy&&tick<770&&(multi||factions.size>=2&&initialPeers>0&&(localClash||!allies.length));
 let guard=false, regroup=false;
 if(enemy && (m.weapon==='bullet'||!m.equipment) && o.crates?.length){
  for(const q of o.crates){
   if(q.weapon&&m.weapon!=='bullet'||q.equip&&m.equipment)continue;
   const d=dist[cell(q)]+Math.hypot(q.x-m.x,q.y-m.y)/s*.32;
   if(d<crateD){crate=q;crateD=d}
  }
  if(crateD<(reserve?Math.min(7.8,Math.max(3,bestD*.94+2.7)):Math.min(4.6,bestD*.76+.75))&&(!inSight||bestD>(reserve?1.10:1.45))){
   [gx,gy]=clear(m.x,m.y,crate.x,crate.y,.09*s)?[crate.x,crate.y]:go(crate,next)
  }else crate=null;
 }
 const ps=threats(o,m), weap=m.weapon||'bullet';
 for (const q of o.mines||[])if(q.settled){
  const found=seenMines.find(p=>p.owner===q.owner&&p2(p.x-q.x,p.y-q.y)<M.s*M.s*.018);
  if(found){found.t=tick;found.x=q.x;found.y=q.y;}
  else seenMines.push({owner:q.owner,x:q.x,y:q.y,t:tick,first:tick});
 }
 if(seenMines.length)seenMines=seenMines.filter(p=>tick-p.t<460&&!(o.events||[]).some(x=>x.kind==='detonated'&&x.weapon==='mine'&&p2(x.x-p.x,x.y-p.y)<M.s*M.s*.12));
 for(const z of seenMines)if(tick-z.first>19&&p2(z.x-m.x,z.y-m.y)<M.s*M.s*1.7&&clear(z.x,z.y,m.x,m.y,0)&&!ps.some(p=>p[5]===2&&p2(p[0]-z.x,p[1]-z.y)<M.s*M.s*.012))ps.push([z.x,z.y,0,0,M.s*.39,2,z.owner,0]);
 const urgent=ps.length;
 const hostileLanes=[];
 const meRadius=M.s*.34;
 for(const a of o.aimers||[])if(a.owner!==m.id&&a.points?.length>1)for(let i=1;i<a.points.length;i++){
  const [x,y]=a.points[i-1],[u,v]=a.points[i];
  if(pointSeg(m.x,m.y,x,y,u,v)<M.s*M.s*.77)hostileLanes.push([x,y,u,v,.47*M.s,45]);
 }
 for(const e of enemies)if(e.equipment?.kind==='el_toro'&&p2(e.x-m.x,e.y-m.y)<M.s*M.s*8.42){
  const d=.95*M.s;
  const x=e.x+vx(e.angle)*M.s*2.55,y=e.y+vy(e.angle)*M.s*2.55;
  if(clear(e.x,e.y,m.x,m.y,.045*M.s)&&pointSeg(m.x,m.y,e.x,e.y,x,y)<d*d)hostileLanes.push([e.x,e.y,x,y,M.s*.58,e.equipment.phase==='ready'?32:115]);
 }
 for(const e of o.death_rays||[])if(e.owner!==m.id&&e.origin){
  const [x,y]=e.origin, u=e.end&&e.phase==='firing'?e.end[0]:x+vx(e.angle)*M.s*12, v=e.end&&e.phase==='firing'?e.end[1]:y+vy(e.angle)*M.s*12;
  if(pointSeg(m.x,m.y,x,y,u,v)<M.s*M.s*1.16)hostileLanes.push([x,y,u,v,meRadius*1.5,65]);
 }
 const chaser=(o.projectiles||[]).filter(p=>{
  if(p.kind!=='homing')return false;
  const d=p2(p.x-m.x,p.y-m.y);
  if(p.locked&&p.target===m.id)return d<M.s*M.s*9;
  if(p.locked||p.ticks_left>218||d>M.s*M.s*3.8)return false;
  const x=m.x-p.x,y=m.y-p.y,toward=x*p.vx+y*p.vy;
  return (toward>0||d<M.s*M.s*.70)&&clear(m.x,m.y,p.x,p.y,.035*M.s);
 }).sort((u,v)=>p2(u.x-m.x,u.y-m.y)-p2(v.x-m.x,v.y-m.y))[0];
 let kiting=false;
 const beamFoe=enemies.find(a=>a.weapon==='laser'&&p2(a.x-m.x,a.y-m.y)<M.s*M.s*7.3&&Math.abs(wrap(aim(m.x-a.x,m.y-a.y)-a.angle))<42);
 const classicTwo=o.tanks.length===2&&o.mode!=='item'&&weap==='bullet'&&enemy!=null;
 const scared=ps.some(([x,y,dx,dy,r])=>p2(x-m.x,y-m.y)<.65*s*s||pointSeg(m.x,m.y,x,y,x+dx*7,y+dy*7)<.36*s*s);
 if(reserve&&!crate){
  guard=true;
  const c=cell(m),exposed=inSight&&Math.hypot(enemy.x-m.x,enemy.y-m.y)<s*2.5;
  if(!crowdGoal||tick>=crowdGoal[0]||exposed&&tick+5>=crowdGoal[0]){
   let a=-Infinity,b=[m.x,m.y];
   const opts=[c,...H[c],...H[c].flatMap(z=>H[z])];
   for(const cc of [...new Set(opts)]){
    if(dist[cc]>2||H[cc].length<2&&dist[cc]>0)continue;
    const x=(cc%M.w+.5)*s,y=((cc/M.w|0)+.5)*s;
    let high=0,low=3.4,nearMate=5;
    for(const e of enemies){
     const d=Math.hypot(e.x-x,e.y-y)/s;
     low=Math.min(d,low);
     if(d<3.65&&clear(x,y,e.x,e.y,s*.03)){
      const face=Math.abs(wrap(aim(x-e.x,y-e.y)-e.angle));
      high+=(3.65-d)*(face<45?1.8:1.09);
     }
    }
    for(const e of allies)nearMate=Math.min(nearMate,Math.hypot(e.x-x,e.y-y)/s);
    let sc=low*1.10-high*1.8-dist[cc]*(exposed?.40:.68)+(H[cc].length>=2?.3:-.35);
    if(allies.length)sc-=Math.max(0,nearMate-3)*.20;
    for(const [px,py,vx0,vy0] of ps)if(pointSeg(x,y,px,py,px+vx0*12,py+vy0*12)<s*s*.20)sc-=1.8;
    if(sc>a){a=sc;b=cc===c?[x,y]:go({x,y},next);}
   }
   crowdGoal=[tick+13,b[0],b[1]];
  }
  [gx,gy]=crowdGoal.slice(1);
  if(!scared&&p2(gx-m.x,gy-m.y)<.025*s*s){gx=m.x;gy=m.y;}
 }
 if(enemy&&!crate&&!scared&&!inSight&&factions.size>=2&&allies.length>0){
  const a=allies.slice().sort((a,b)=>(dist[cell(a)]-dist[cell(b)])||(a.id-b.id))[0];
  if(a&&dist[cell(a)]>=3&&dist[cell(a)]<=8&&bestD>=1.4&&tick>15&&tick<570){
   [gx,gy]=go(a,next);regroup=true;guard=false;
  }
 }
 if(enemy&&chaser){
  const c=cell(m), dd=routes(cell(chaser))[0];
  let top=-Infinity,np=c;
  for(const g of new Set([...H[c],...H[c].flatMap(x=>H[x])])){
   if(g===c||dist[g]>2)continue;
   const x=(g%M.w+.5)*M.s,y=((g/M.w|0)+.5)*M.s;
   const los=clear(x,y,chaser.x,chaser.y,M.s*.045);
   const score=(dd[g]>=999?8:dd[g])*1.44-dist[g]*.60+(H[g].length<2?-2.50:0)+Math.min(3,Math.hypot(x-chaser.x,y-chaser.y)/M.s)*.49+(los?-.35:.62);
   if(score>top){top=score;np=g;}
  }
  if(np!==c){
   const [x,y]=go({x:(np%M.w+.5)*M.s,y:((np/M.w|0)+.5)*M.s},next);
   [gx,gy]=[x,y];kiting=true;guard=false;regroup=false;crate=null;
  }
 }
 if(!enemy&&urgent){
  const c=cell(m),cx=c%M.w,cy=c/M.w|0;
  let a=-Infinity;
  for(const g of [[m.x,m.y],...[[.28,.32],[.28,.68],[.72,.32],[.72,.68],[.5,.5]].map(([x,y])=>[(cx+x)*s,(cy+y)*s])]){
   if(!wc(g[0],g[1],s*.215))continue;
   let x=(g[0]-m.x)/s,y=(g[1]-m.y)/s,z=-Math.hypot(x,y)*.40;
   for(const [u,v,dx,dy] of ps)if(Math.hypot(g[0]-u,g[1]-v)<1.6*s)z-=Math.max(0,1-Math.sqrt(pointSeg(g[0],g[1],u,v,u+dx*13,v+dy*13))/(s*.55));
   if(z>a){a=z;[gx,gy]=g;}
  }
 }
 if(!guard&&!kiting&&!regroup&&!classicTwo&&enemy&&stall>9&&(!inSight||eDistU()>=1.15)&&!scared){
  if(!escape||tick>=escape[0]||p2(m.x-escape[1],m.y-escape[2])<s*s*.008){
   const c=cell(m), cx=c%M.w,cy=c/M.w|0;
   const C=[(cx+.5)*s,(cy+.5)*s];
   if(p2(m.x-C[0],m.y-C[1])<s*s*.019){
    const q=next[cell(enemy)];if(q>=0&&q!==c){C[0]=(q%M.w+.5)*s;C[1]=((q/M.w|0)+.5)*s;}
   }
   escape=[tick+8,C[0],C[1]];
  }
  [gx,gy]=escape.slice(1);
 }
 function eDistU(){return Math.hypot(enemy.x-m.x,enemy.y-m.y)/s;}
 let loaded=false;const bind=()=>{if(!sim)return false;if(!loaded){sim.load_obs(line);loaded=true;}return true;};
 const candidates=[];
 const shotRoutes=[];
 const after=!enemy&&o.phase==='aftermath';
 let returnWarn=false;
 if(sim&&o.bullets?.length&&!(m.equipment?.kind==='shield'&&m.equipment.impacts_left>=2)){
  const points=o.bullets.map(b=>[p2(b.x-m.x,b.y-m.y),b]).filter(([d])=>d<s*s*(after?6.8:o.tanks.length>=6?1.64:3.6)).sort((a,b)=>a[0]-b[0]);
  const limit=after?5:o.tanks.length>=6?2:o.tanks.length>=4?3:4;
  for(let z=0;z<Math.min(limit,points.length)&&performance.now()-started<4.5;z++)try{
   const [dc,b]=points[z];
   const constSpeed=Math.hypot(b.vx,b.vy);if(constSpeed<.01)continue;
   bind();
   const q=sim.trace_bullet(b.x,b.y,b.vx,b.vy,b.owner,after?29:o.tanks.length>=6?10:18,b.ticks_left);
   if(!q.points||q.points.length<2)continue;
   if(q.hit_tank===m.id&&q.ticks<=(after?24:16))returnWarn=true;
   const path=[];
   let pi=0, walked=0;
   function at(dist){
    while(pi<q.points.length-1){
     const pa=q.points[pi],pb=q.points[pi+1], l=Math.hypot(pb[0]-pa[0],pb[1]-pa[1]);
     if(l>.000001&&dist<=walked+l){const z=clamp((dist-walked)/l,0,1);return [pa[0]+(pb[0]-pa[0])*z,pa[1]+(pb[1]-pa[1])*z]}
     walked+=l;pi++;
    }
    if(q.hit_tank===m.id&&pi>0){
     const aa=q.points[pi-1], vv=q.points[pi],ll=Math.hypot(vv[0]-aa[0],vv[1]-aa[1]);
     const f=clamp(dist-walked,0,s*.42)/(ll||1);
     return [vv[0]+(vv[0]-aa[0])*f,vv[1]+(vv[1]-aa[1])*f];
    }
    return null;
   }
   for(let j=0;j<=Math.min(q.ticks+(q.hit_tank===m.id?4:0),after?17:13);j++)path.push(at(j*constSpeed));
   shotRoutes.push([path,b.owner,b.ticks_left]);
  }catch(_){}
 }
 let best=-Infinity,key=0,st='瞄准';
 if(m.my_rc_missile){
  const q=m.my_rc_missile;let g=enemy, bd=10000;
  for(const t of enemies){const dd=Math.hypot(q.x-t.x,q.y-t.y);if(dd<bd){g=t;bd=dd}}
  if(g){
   const gd=previous[g.id], move=gd?[clamp(g.x-gd.x,-s*.08,s*.08),clamp(g.y-gd.y,-s*.08,s*.08)]:[0,0];
   const nn=routes(cell(q))[1];const los=clear(q.x,q.y,g.x,g.y,.05*s);
   const [x,y]=los?[g.x+move[0]*1.7,g.y+move[1]*1.7]:go(g,nn);
   let mk=0,max=-Infinity;
   for(const k of [0,L,R])for(const dur of [2,4]){
    let ax=q.x,ay=q.y,a=q.angle,val=0;
    for(let j=0;j<7;j++){
     if(j<dur)a+=k===L?-15:k===R?15:0;
     const xx=ax+vx(a)*s*.091,yy=ay+vy(a)*s*.091;
     if(!clear(ax,ay,xx,yy,0)||!wc(xx,yy,s*.068)){val-=11;break;}
     if(pointSeg(m.x,m.y,ax,ay,xx,yy)<s*s*.083&&j>0)val-=23;
     for(const fr of allies)if(pointSeg(fr.x,fr.y,ax,ay,xx,yy)<s*s*.083)val-=20;
     ax=xx;ay=yy;
    }
    val-=Math.hypot(x-ax,y-ay)/s*5;
    val-=Math.abs(wrap(aim(x-ax,y-ay)-a))*.023;
    if(val>max){max=val;mk=k}
   }
   if(sim&&Math.hypot(q.x-m.x,q.y-m.y)<s*.92)try{
    bind();const i=o.tanks.findIndex(t=>t.id===m.id),rr=(k)=>o.tanks.map((_,j)=>i===j?k:0);
    const ks=[mk,...[0,L,R].filter(k=>k!==mk)], zs=sim.probe(ks.map(k=>Array.from({length:5},(_,t)=>rr(t<3?k:0))),m.id);
    if(zs[0].hit_tick!=null){const g=zs.findIndex(z=>z.hit_tick==null);if(g>=0)mk=ks[g];}
   }catch(_){}
   return [mk,'遥控转向','']}
  return [0,'遥控收束',''];
 }
 if(m.control_locked)return [0,'蓄力中',''];
 const direct=!!(enemy&&inSight&&!crate&&!guard&&!kiting&&!regroup&&(classicTwo||!(escape&&tick<escape[0]&&stall>9&&!scared)));
 const rayAim=weap==='death_ray'&&enemy&&!scared&&!crate;
 const faceGuard=guard&&inSight;
 const friendlyLines=[];
 if(allies.length&&o.tanks.length>=4)for(const a of allies){
  if(a.weapon!=='bullet'&&a.weapon!=='gatling'||p2(a.x-m.x,a.y-m.y)>s*s*3.1)continue;
  if(!enemies.some(e=>p2(e.x-a.x,e.y-a.y)<s*s*7.7&&Math.abs(wrap(aim(e.x-a.x,e.y-a.y)-a.angle))<19&&clear(a.x,a.y,e.x,e.y,s*.015)))continue;
  const x=a.x+vx(a.angle)*s*.26,y=a.y+vy(a.angle)*s*.26;
  friendlyLines.push([x,y,a.x+vx(a.angle)*s*2.35,a.y+vy(a.angle)*s*2.35]);
 }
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
  for(let j=1;urgent&&j<=6;j++){const u=j===1?p1:j===2?p2s:p;z-=weights(u.x,u.y,u.angle,j,ps,m)*(returnWarn?.66:1)}
  if(shotRoutes.length){
   const h=after&&returnWarn?13:o.tanks.length>=6?7:10; let extra=p;
   for(let j=1;j<=h;j++){
    if(j>3)extra=planned(extra,k&(F|B),1);
    const q=j===1?p1:j===2?p2s:extra;
    for(const [tr,owner,left] of shotRoutes){
     if(left===250&&owner===m.id&&j===1)continue;
     const a=tr[j-1],b=tr[j];
     if(!a||!b)continue;
     const d=pointSeg(q.x,q.y,a[0],a[1],b[0],b[1])/(s*s);
     if(d<.2025){const gain=.45-Math.sqrt(d);z-=(j<4?110:j<7?71:39)*gain*gain;}
    }
   }
  }
  if(enemy||urgent){
   const dd=Math.hypot(gx-p.x,gy-p.y), a=aim(gx-p.x,gy-p.y);
   z+=(dist0-dd)/s*(kiting?23:guard?(scared?9:13):enemy?(direct&&(eDist<.75)?-23:18):8);
   let ang=Math.abs(wrap(a-p.angle));
   if(!direct&&!kiting)ang=Math.min(ang,Math.abs(180-ang)+15);
   z-=ang*(kiting?.081:guard&&dist0<.11*s?0:rayAim?.016:direct?.066:(classicTwo?.043:dist0>.16*s?.044:.021));
   if(direct||rayAim||faceGuard)z-=Math.abs(wrap(shootAim-p1.angle))*(rayAim?.205:guard?.062:.078);
   if(classicTwo){if(stall>14&&!direct&&k&(F|B))z+=.86;}
   else if(!guard&&stall>9&&!direct&&k&(F|B)&&p2(p.x-m.x,p.y-m.y)>.008*s*s)z+=1.05;
  } else if(k)z-=1.2;
  for(const [x,y,u,v] of friendlyLines){const h=Math.sqrt(pointSeg(p.x,p.y,x,y,u,v))/(s*.33);if(h<1.1)z-=3.0*(1.1-h)*(1.1-h);}
  if(beamFoe&&clear(beamFoe.x,beamFoe.y,p.x,p.y,s*.07)){
   const f=Math.abs(wrap(aim(p.x-beamFoe.x,p.y-beamFoe.y)-beamFoe.angle)), f0=Math.abs(wrap(aim(m.x-beamFoe.x,m.y-beamFoe.y)-beamFoe.angle));
   if(f<32)z-=(32-f)*(m.equipment?.kind==='el_toro'?.21:.11);
   if(f>f0&&f<48)z+=.4;
  }
  for(const [x,y,u,v,r,power] of hostileLanes){const h=Math.sqrt(pointSeg(p.x,p.y,x,y,u,v))/r;if(h<1.12)z-=power*(1.12-h)*(1.12-h);}
  if(k&(F|B)&&p2(p.x-m.x,p.y-m.y)<.0004*s*s)z-=1.5;
  if(k&(L|R))z-=.14;
  if(k&B)z-=.17;
  if(guard&&dist0<.1*s&&k&(F|B)&&!scared)z-=.55;
  if((!classicTwo||returnWarn)&&tick<dodgeTo){if(k===dodgeK)z+=3.0;else if((k&(F|B))===(dodgeK&(F|B)))z+=.85;}
  if(!enemy&&urgent&&k===0)z-=scared?1.4:0;
  for(const a of allies){const v=p2(p.x-a.x,p.y-a.y)/(s*s);if(v<.27)z-=2.2*(.27-v)}
  candidates.push([z,k]);
  if(z>best){best=z;key=k}
 }
 let forceDodge=false;
 const imminent=ps.some(([x,y,dx,dy,r])=>p2(x-m.x,y-m.y)<s*s*1.32||pointSeg(m.x,m.y,x,y,x+dx*7,y+dy*7)<s*s*.51);
 const beams=(o.lasers||[]).length+(o.death_rays||[]).length;
 if(sim&&(imminent||beams||returnWarn||after&&lastAfter.length||hostileLanes.some(t=>t[5]>70))&&o.tanks.length<=8&&performance.now()-started<7){try{
  bind();
  candidates.sort((a,b)=>b[0]-a[0]);
  const mi=o.tanks.findIndex(t=>t.id===m.id), N=o.tanks.length;
  const row=(keys)=>{const r=Array(N).fill(0);r[mi]=keys;return r};
  const steps=after&&returnWarn?(N>=6?9:15):N>=6?5:kiting&&N<=3?13:returnWarn?(N<=3?13:10):hostileLanes.length&&N<4?12:N>=4?8:classicTwo?7:(!enemy?13:10);
  const trials=candidates.slice(0,N>=6?5:classicTwo&&!returnWarn?8:9);
  const make=(k)=>Array.from({length:steps},(_,i)=>row(i<3?k:k&(F|B)));
  const actions=trials.map(([,k])=>make(k));
  if(returnWarn&&(N<=4||after)){
   const d0=candidates[0][0];
   for(const k of [L,R])for(const v of [F,B]){
    trials.push([d0-7,k]);
    actions.push(Array.from({length:steps},(_,i)=>row(i<(after?5:4)?k:v)));
   }
  }
  if(after&&N<=4&&returnWarn){
   const base=candidates[0][0]-5;
   for(const v of [F,B])for(const turn of [L,R]){
    trials.push([base,v]);
    actions.push(Array.from({length:steps},(_,i)=>row(i<3?v:i<7?v|turn:v)));
   }
  }
  if(after&&lastAfter.length){
   const k=lastAfter[0];
   trials.push([candidates[0][0]+2.5,k]);
   actions.push(Array.from({length:steps},(_,i)=>row(lastAfter[i]??(lastAfter[lastAfter.length-1]&(F|B)))));
  }
  const probes=sim.probe(actions,m.id);
  let a=-Infinity,choice=0;
  for(let j=0;j<probes.length;j++){
   const h=probes[j].hit_tick, weight=h!=null?-120+(h*5):0;
   const sc=trials[j][0]+weight*(after?2.2:1);
   if(sc>a){[a,key]=[sc,trials[j][1]];forceDodge=j>0&&probes[0].hit_tick!=null;choice=j;}
  }
 if(after&&probes[choice].hit_tick==null&&returnWarn)lastAfter=actions[choice].slice(1,8).map(r=>r[mi]);
  else if(after&&probes[choice].hit_tick==null&&lastAfter.length&&choice===actions.length-1)lastAfter.shift();
  else if(after)lastAfter=[];
 }catch(err){if(tick===0)console.error('probe '+String(err));}}
 if(forceDodge){dodgeK=key;dodgeTo=tick+3;}
 let corner=false;
 if(!forceDodge&&!scared&&!inSight&&!kiting&&!guard&&enemy&&!beams&&!hostileLanes.length&&!returnWarn){
  if(tick<wallUntil){key=wallK;corner=true;}
  else if(sim&&stall>7&&tick-wallAt>7&&p2(gx-m.x,gy-m.y)>s*s*.19&&performance.now()-started<4.0){
   wallAt=tick;
   try{
    bind();
    const mi=o.tanks.findIndex(t=>t.id===m.id), row=k=>o.tanks.map((_,i)=>i===mi?k:0);
    const n=o.tanks.length>=7?4:6;
    const branches=[[key,n,key],[F,3,F],[B,3,B],[L,4,F],[R,4,F],[L,4,B],[R,4,B],[F|L,3,F],[F|R,3,F]];
    let merit=-Infinity, pick=key, keep=1, base=-Infinity;
    if(sim.save_slot(0))try{
     for(let j=0;j<Math.min(branches.length,o.tanks.length>=7?5:9)&&performance.now()-started<7;j++){
      const [k,u,last]=branches[j];
      sim.restore_slot(0);
      let a=sim.step_n(row(k),u);
      if(u<n)a=sim.step_n(row(last),n-u);
      const t=a.tanks?.find(a=>a.id===m.id);
      if(!t||!t.alive)continue;
      const ar=Math.abs(wrap(aim(gx-t.x,gy-t.y)-t.angle));
      const score=(Math.hypot(gx-m.x,gy-m.y)-Math.hypot(gx-t.x,gy-t.y))/s*5.5-Math.min(ar,Math.abs(180-ar)+17)*.012+(p2(t.x-m.x,t.y-m.y)>s*s*.012?.26:0);
      if(j===0)base=score;
      if(score>merit){merit=score;pick=k;keep=u;}
     }
    }finally{sim.restore_slot(0);}
    if(merit>base+.26&&pick!==key){key=pick;wallK=pick;wallUntil=tick+Math.min(keep,3);corner=true;}
   }catch(_){}
  }
 }
 let shooting=false,simLaser=false,banked=false,shortShot=false;
 if(enemy){
  const pp=planned(m,weap==='bullet'?(key&~F):key,1), a=pp.angle, dx=vx(a),dy=vy(a), mx=pp.x+dx*s*.28125,my=pp.y+dy*s*.28125;
  const last=previous[enemy.id], lx=last?clamp(enemy.x-last.x,-.08*s,.08*s):0,ly=last?clamp(enemy.y-last.y,-.08*s,.08*s):0;
  const travel=clamp(eDist/.09-3,0,9), px=enemy.x+lx*travel*.6,py=enemy.y+ly*travel*.6;
  const error=Math.abs(wrap(aim(px-pp.x,py-pp.y)-a));
  const straight=inSight&&error<clamp(16/Math.max(.55,eDist),5,29);
  const blockedAlly=nearest(pp,.15*s,allies,dx,dy,Math.min((eDist+.22)*s,12*s),.30*s);
  const liveSpecial=(o.projectiles||[]).some(p=>p.owner===m.id&&p.kind===weap);
  if(sim&&['frag','remote','homing'].includes(weap)&&!liveSpecial&&!m.trigger_latched&&!forceDodge&&!kiting&&eDist<2.10&&eDist>.48&&(inSight||bestD<1.9)&&error<48&&performance.now()-started<5.5){try{
   bind();
   const mi=o.tanks.findIndex(t=>t.id===m.id),row=k=>o.tanks.map((_,i)=>i===mi?k:0);
   const trials=[key&~F,0,L,R,B,B|L,B|R].filter((x,j,a)=>a.indexOf(x)===j).slice(0,o.tanks.length>=4?4:7);
   const frames=o.tanks.length>=5?8:13;
   const qp=sim.probe(trials.map(k=>[row(k|SHT),...Array.from({length:frames-1},()=>row(weap==='remote'?0:k&B))]),m.id);
   let high=-Infinity;
   for(let i=0;i<qp.length;i++){
    const r=qp[i], hits=(r.hits||[]).filter(h=>h.owner===m.id), ou=hits.filter(h=>enemies.some(t=>t.id===h.victim));
    if(r.hit_tick!=null||!ou.length||hits.some(h=>allies.some(t=>t.id===h.victim)))continue;
    const k=trials[i], p=planned(m,k,1), ang=Math.abs(wrap(aim(qx-p.x,qy-p.y)-p.angle));
    const val=ou.length*9-Math.min(...ou.map(t=>t.tick))*.26-ang*.025+(k===key?.5:0);
    if(val>high){high=val;key=k;shooting=true;shortShot=true;}
   }
  }catch(_){} }
  if(!shortShot){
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
   if(!shooting&&!forceDodge&&!scared&&sim&&!inSight&&performance.now()-started<7&&bestD<3.7&&bestD>1.02&&!m.trigger_latched&&(m.live_bullets||0)<=2&&tick-fireTick>4&&(o.tanks.length<5||tick%2===0)){
    try{
     bind();const ku=key&(F|B), shots=[key,ku,ku|L,ku|R].filter((t,j,a)=>a.indexOf(t)===j);let bonus=0;
     for(const k of shots){
      const pos=planned(m,k&~F,1), a=pos.angle, x=vx(a),y=vy(a);
      const q=sim.trace_bullet_hit(pos.x+x*s*.28125,pos.y+y*s*.28125,x*s*.09,y*s*.09,m.id,39);
      if(q.ticks>36||q.bounces>2||q.hit_tank==null||!enemies.some(t=>t.id===q.hit_tank))continue;
      const e=enemies.find(t=>t.id===q.hit_tank),old=previous[e.id];
      const drift=old?Math.hypot(e.x-old.x,e.y-old.y)/s:0;
      const sc=7-q.ticks*.093-q.bounces*.53-drift*q.ticks*.89+(k===key?.35:0);
      if(sc>bonus+(guard?.60:0)){bonus=sc;shooting=true;key=k;banked=true;}
     }
    }catch(_){}
   }
  }else if(weap==='death_ray') shooting=!m.trigger_latched&&error<clamp(30/Math.max(1,eDist),9,24)&&!blockedAlly&&!scared;
  else if(weap==='laser'){
   if(!forceDodge&&!m.trigger_latched&&sim&&performance.now()-started<6&&((inSight&&error<31)||(!inSight&&bestD<4.6&&!scared&&(o.tanks.length<5||tick%2===0)))){try{
    bind();
    const mi=o.tanks.findIndex(t=>t.id===m.id),row=k=>o.tanks.map((_,i)=>i===mi?k:0);
    const moving=key&(F|B), trial=[key,moving,moving|L,moving|R].filter((t,j,a)=>a.indexOf(t)===j);
    const n=o.tanks.length>=6?6:9;
    const qs=sim.probe(trial.map(k=>[row(k|SHT),...Array.from({length:n-1},()=>row(k&B?B:0))]),m.id);
    let high=-Infinity;
    for(let i=0;i<qs.length;i++){
     const rr=qs[i], hits=(rr.hits||[]).filter(h=>h.owner===m.id);
     if(rr.hit_tick!=null||hits.some(h=>allies.some(t=>t.id===h.victim)))continue;
     const kills=hits.filter(h=>enemies.some(t=>t.id===h.victim));
     const val=kills.length*8-Math.min(...kills.map(h=>h.tick))*.1+(trial[i]===key?.4:0);
     if(kills.length&&val>high){high=val;key=trial[i];shooting=true;simLaser=true;}
    }
   }catch(_){} }
  }
  else if(weap==='frag'){
   const f=m.my_frag;
   if(f){
    const e=Math.min(...enemies.map(t=>Math.hypot(t.x-f.x,t.y-f.y)));
    shooting=!m.trigger_latched&&f.can_detonate&&e<s*.84&&Math.hypot(m.x-f.x,m.y-f.y)>s*(clear(m.x,m.y,f.x,f.y,0)?1.13:.70)&&!allies.some(t=>Math.hypot(t.x-f.x,t.y-f.y)<s*.92);
   }else {
    shooting=!m.trigger_latched&&straight&&!blockedAlly&&eDist>.84&&clear(mx,my,mx+dx*s*.53,my+dy*s*.53,s*.015);
    if(shooting&&sim)try{bind();const q=sim.trace_bullet_hit(mx,my,dx*s*.09,dy*s*.09,m.id,14);if(q.hit_tank===m.id)shooting=false;}catch(_){}
   }
  }else if(weap==='gatling'){
   shooting=!blockedAlly&&((m.gatling?.active&&m.gatling?.shots_left>0)||straight&&eDist<3.7);
  }else if(weap==='mine'){
   shooting=!m.trigger_latched&&!scared&&tick-lastMine>=16&&((key&F)||eDist>2.0&&(m.mines_left||0)>0)&&!allies.some(t=>p2(t.x-m.x,t.y-m.y)<s*s*.92)&&!(o.mines||[]).some(t=>p2(t.x-m.x,t.y-m.y)<s*s*.58);
  }else if(weap==='homing'||weap==='remote'){
   const pathErr=Math.abs(wrap(aim(gx-pp.x,gy-pp.y)-a));
   const open=clear(mx,my,mx+dx*s*.58,my+dy*s*.58,.055*s);
   const launch=weap==='homing'?((straight&&eDist>.75)||(pathErr<22&&bestD>=1.20&&bestD<7.8&&open&&!scared)):(straight&&eDist>.85&&eDist<3.35&&open&&!scared);
   shooting=!m.trigger_latched&&launch&&!blockedAlly&&!kiting&&!liveSpecial;
  }
  }
 }
 if(shooting&&weap==='bullet'&&m.equipment?.kind!=='el_toro'&&sim){
  const k=key&~F,p=planned(m,k,1), dx=vx(p.angle),dy=vy(p.angle);
  const x=p.x+dx*s*.28125,y=p.y+dy*s*.28125;
  const wall=!wc(x,y,s*.038)||!clear(x,y,x+dx*s*.46,y+dy*s*.46,.026*s);
  if(o.tanks.length===2||wall||returnWarn||urgent>3){
   if(performance.now()-started>=7.5){if(wall)shooting=false;}
   else try{
    bind();
    const idx=o.tanks.findIndex(t=>t.id===m.id),row=k=>o.tanks.map((_,i)=>i===idx?k:0);
    const c=(wall||o.tanks.length===2)&&o.tanks.length<5?8:6;
    const safe=sim.probe([Array.from({length:c},(_,i)=>row(i===0?k|SHT:k&B)),Array.from({length:c},(_,i)=>row(i===0?k:k&B))],m.id);
    const [r,q]=safe;
    if(r.hit_by===m.id&&r.hit_tick!=null&&(q.hit_tick==null||q.hit_tick>r.hit_tick))shooting=false;
    if(r.hits?.some(h=>h.owner===m.id&&allies.some(a=>a.id===h.victim)))shooting=false;
   }catch(_){if(wall&&!inSight)shooting=false;}
  }
 }
 if(shooting&&weap==='bullet'&&enemy&&sim&&o.tanks.length===2&&m.live_bullets>=3&&performance.now()-started<5.5){
  const e0=previous[enemy.id];
  if(e0&&p2(enemy.x-e0.x,enemy.y-e0.y)<s*s*.0022&&p2(enemy.x-m.x,enemy.y-m.y)>s*s){try{
   bind();const q=(o.bullets||[]).filter(b=>b.owner===m.id&&p2(b.x-enemy.x,b.y-enemy.y)<s*s*2.5).slice(0,2);
   if(q.some(b=>sim.trace_bullet_hit(b.x,b.y,b.vx,b.vy,b.owner,11,b.ticks_left).hit_tank===enemy.id))shooting=false;
  }catch(_){} }
 }
 if(shooting&&weap==='mine')lastMine=tick;
 if(shooting&&forceDodge&&weap!=='gatling'&&weap!=='frag')shooting=false;
 if(shooting){key|=SHT;if(weap==='bullet'){fireTick=tick;key&=~F}}
 st=simLaser?'激光试线':shortShot?'道具抢攻':banked?'借墙打击':shooting?'火力压制':forceDodge||returnWarn?'预判闪避':kiting?'绕开追踪':urgent?'避弹':crate?'抢道具':regroup?'侧路会合':guard?'守住通道':enemy&&(corner||escape&&tick<escape[0])?'脱离墙角':direct?'盯防':enemy?'绕墙':'守住残局';
 let say='';
 if(m.team!=null&&tick-lastTalk>=18&&(st!==lastText||tick-lastTalk>48)){
  say=shooting?'我方开火，别进我的炮线':urgent?'附近有弹，注意散开':crate?'我去拿道具':regroup?'我从侧路靠过来，留出炮线':guard?'我先守侧路，别顺着火线追':direct?'眼前有对手，注意队友炮线':enemy?'我从通道接近对手':'先保命，等残局结算';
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
