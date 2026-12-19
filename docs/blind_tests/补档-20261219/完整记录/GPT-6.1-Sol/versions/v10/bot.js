'use strict';
const readline=require('node:readline');
const {SimClient}=require('./sim_client.js');
const sim=new SimClient(); sim.rules();
const space=require('./space.js');
const gunnery=require('./gunnery.js');
const arsenal=require('./arsenal.js');
const R=Math.PI/180, F=1,B=2,L=4,T=8,S=16;
const wrap=a=>((a+540)%360)-180;
const ang=(x,y)=>Math.atan2(x,-y)/R;
const dist=(a,b)=>Math.hypot(a.x-b.x,a.y-b.y);
let maze, lastRound=-1, lastShot=-99, prevFire=false, vars;


const config={safety:8,shotLook:53,orbit:false};
const fastMath=(x,y)=>x*x+y*y;
function observeMotion(o){
 const previous=vars.motion||new Map(), now=new Map();
 for(const t of o.tanks){
   let z=previous.get(t.id), v=z&&z.tick===o.tick-1;
   const ux=t.x-(v?z.x:t.x),uy=t.y-(v?z.y:t.y);
   const da=v?wrap(t.angle-z.angle):0;
   const fx=Math.sin(t.angle*R),fy=-Math.cos(t.angle*R);
   let key=fastMath(ux,uy)>(maze.s*.024)**2?(ux*fx+uy*fy>0?F:B):0;
   key|=da>5.5?T:da< -5.5?L:0;
   if(t.control_locked)key=0;
   now.set(t.id,{...t,ux,uy,da,tick:o.tick,key,oldKey:z?.key||0});
 }
 vars.motion=now;
}
function freshMines(o,me){
 const mem=vars.mines||(vars.mines=[]);
 for(const p of o.mines)if(p.settled){
   const near=mem.find(m=>dist(m,p)<maze.s*.06);
   if(!near)mem.push({x:p.x,y:p.y,owner:p.owner,seen:o.tick});
   else near.seen=o.tick;
 }
 for(const e of o.events){
   if(e.kind==='mine_settled'&&!mem.some(m=>dist(m,e)<maze.s*.06))mem.push({x:e.x,y:e.y,owner:e.owner,seen:o.tick});
   if(e.kind==='detonated'&&e.weapon==='mine'){
     const i=mem.findIndex(p=>dist(p,e)<maze.s*.11);if(i>=0)mem.splice(i,1);
   }
 }
 // Forget very old suspicions; only items that were actually visible populate this memory.
 while(mem.length>24)mem.shift();
}
function mineAvoid(me,k,goal){
 if(!vars.mines?.length||!(k&3))return k;
 const s=maze.s;
 const pose=(key,n=1)=>{
   const a=me.angle+(key&L?-9:key&T?9:0);
   const ds=key&F?.08: key&B?-.05:0;
   return {x:me.x+Math.sin(a*R)*ds*s*n,y:me.y-Math.cos(a*R)*ds*s*n};
 };
 for(const p of vars.mines){
   const d=dist(me,p)/s;
   if(d>.87||d<.13)continue;
   const end=pose(k,3);
   if(dist(end,p)/s>.46||dist(end,p)>=dist(me,p)||!open(me,p))continue;
   let chosen=k&12,best=-Infinity;
   for(const a of [F|L,F|T,B|L,B|T,B,F]){
     const q=pose(a,3);
     if(!open(me,q,s*.14))continue;
     const clearance=dist(q,p)/s;
     if(clearance<d+.025)continue;
     const score=clearance*2-(goal?dist(q,goal)/s*.45:0);
     if(score>best){best=score;chosen=a;}
   }
   return chosen;
 }
 return k;
}
function modeAim(o,line,me,enemies,friends){
 const w=me.weapon, isToro=me.equipment?.kind==='el_toro'&&me.equipment.phase==='ready';
 if(me.trigger_latched||me.control_locked||!enemies.length)return null;
 const s=maze.s, e=enemies[0], nearest=Math.min(...enemies.map(t=>dist(t,me)/s)), idx=o.tanks.findIndex(t=>t.id===me.id);
 if(w==='laser'&&o.lasers.some(p=>p.owner===me.id))return null;
 if(w==='death_ray'&&me.my_death_ray)return null;
 if(w!=='laser'&&w!=='death_ray'&&!isToro)return null;
 if(isToro&&(nearest>2.45||enemies.every(t=>!open(me,t,s*.04))))return null;
 if(w==='death_ray'&&nearest>7.2)return null;
 if(w==='laser'&&nearest>5.1)return null;
 if(isToro&&enemies.some(t=>t.weapon==='laser'&&dist(me,t)<s*2.2&&open(t,me)&&Math.abs(wrap(ang(me.x-t.x,me.y-t.y)-t.angle))<36))return null;
 if(w==='death_ray'&&o.tick%2!==0)return null;
 if(isToro&&o.tick%2!==0)return null;
 const H=w==='laser'?9:w==='death_ray'?23:24;
 const target=ang(e.x-me.x,e.y-me.y);
 // Only reachable inputs. One- and two-turn plans can yield a useful preparation move
 // without taking the shot until the next real observation confirms it.
 const options=[{turn:0,n:1},{turn:L,n:1},{turn:T,n:1}];
 if((w==='laser'&&o.tanks.length<=4)||(w==='death_ray'&&Math.abs(wrap(target-me.angle))<39)){
   options.push({turn:L,n:2},{turn:T,n:2});
 }
 const oppIds=new Set(enemies.map(t=>t.id));
 const fIds=new Set(friends.map(t=>t.id));
 const expected=(t,j)=>{
   if(t.id===me.id||!t.alive||t.control_locked)return 0;
   const m=vars.motion.get(t.id);
   if(!m)return 0;
   const horizon=w==='death_ray'?10:w==='laser'?6:8;
   if(j>=horizon)return 0;
   return m.key & (j<3?15:3);
 };
 const mk=(opt,model)=>Array.from({length:H},(_,j)=>{
   const a=o.tanks.map(t=>model?expected(t,j):0);
   a[idx]=j===opt.n-1?opt.turn|S:j<opt.n-1?opt.turn:0;
   return a;
 });
 sim.load_obs(line);
 const rr=sim.probe(options.map(x=>mk(x,true)),me.id);
 let best=null,bestU=-Infinity;
 for(let i=0;i<rr.length;i++){
   const r=rr[i], opt=options[i];
   if(r.hit_tick!=null||r.hits.some(h=>h.owner===me.id&&fIds.has(h.victim)))continue;
   const h=r.hits.filter(h=>h.owner===me.id&&oppIds.has(h.victim));
   if(!h.length)continue;
   const u=18*h.length- .43*h[0].tick - (opt.n-1)*2.7;
   if(u>bestU){bestU=u;best=opt;}
 }
 if(best){
   const chk=sim.probe([mk(best,false)],me.id)[0];
   if(chk.hit_tick!=null||chk.hits.some(h=>h.owner===me.id&&fIds.has(h.victim)))return null;
   return {k:best.n===1?best.turn|S:best.turn, note:isToro?'找冲线':w==='laser'?'反光切入':'穿墙蓄力'};
 }
 return null;
}
function guideRemote(o,me,e){
 const p=me.my_rc_missile, s=maze.s;
 const m=vars.motion.get(e.id);
 let goal=e;
 if(m&&open(p,e)){
   const lead=Math.min(8,dist(p,e)/(s*.1));
   const q={x:e.x+m.ux*lead*.64,y:e.y+m.uy*lead*.64};
   if(open(e,q,s*.09))goal=q;
 }
 goal=waypoint(p,goal,.04);
 const desire=ang(goal.x-p.x,goal.y-p.y);
 const aPhys=ang(p.vx,p.vy);
 const commanded=desire+Math.max(-39,Math.min(39,wrap(desire-aPhys)*.68));
 let diff=wrap(commanded-p.angle);
 if(dist(me,p)<s*.55 && Math.abs(wrap(ang(me.x-p.x,me.y-p.y)-aPhys))<28){
   const away=wrap(ang(p.x-me.x,p.y-me.y)-aPhys);
   diff=away>=0?60:-60;
 }
 return diff<-8?L:diff>8?T:0;
}

const planKeys=[0,F,B,L,T,F|L,F|T,B|L,B|T];
const chooseTurn=(a,b)=>wrap(a-b)<-5?L:wrap(a-b)>5?T:0;
function threatNear(o,me){
 const s=maze.s;
 for(const b of o.bullets){
   const dx=b.x-me.x,dy=b.y-me.y, r2=(dx*dx+dy*dy)/(s*s);
   if(r2<.19 || (r2<1.21&&dx*b.vx+dy*b.vy<=s*s*.012))return true;
   if(r2<(vars.ffa?1.63:.66)&&b.owner!==me.id)return true;
 }
 for(const b of o.projectiles){
   if(b.kind==='fragment'&&!b.armed)continue;
   if(dist(b,me)<s*(vars.ffa?1.80:1.45))return true;
 }
 if(o.lasers.some(x=>x.owner!==me.id)||o.death_rays.some(x=>x.owner!==me.id))return true;
 for(const m of o.mines)if(m.armed&&dist(m,me)<s*.8)return true;
 return o.tanks.some(t=>t.alive&&t.id!==me.id&&t.equipment?.kind==='el_toro'&&t.equipment.phase!=='ready'&&dist(t,me)<s*2.4);
}

function pressurePlan(o,me){
 const s=maze.s;
 let best=null,cost=Infinity;
 for(let i=0;i<o.tanks.length;i++){
   const t=o.tanks[i];
   if(!t.alive||t.id===me.id||t.control_locked||(me.team!=null&&t.team===me.team))continue;
   const d=dist(t,me)/s,a=ang(me.x-t.x,me.y-t.y),delta=Math.abs(wrap(a-t.angle)), w=t.weapon;
   if(d<.28||d>2.15||delta>55||(delta>37&&d>1.15)||!open(me,t))continue;
   if(!(['bullet','laser','frag','homing','remote'].includes(w))||(w==='bullet'&&((t.live_bullets??0)>=5||t.equipment?.kind==='el_toro')))continue;
   if(w==='laser'&&o.lasers.some(p=>p.owner===t.id))continue;
   const owning=o.projectiles.some(p=>p.owner===t.id&&p.kind===w);
   if(owning)continue;
   if(o.tanks.length>=4&&o.tanks.some(z=>z.alive&&z.id!==me.id&&z.id!==t.id&&(t.team==null||z.team!==t.team)&&
       dist(z,t)<d*s*.71&&Math.abs(wrap(ang(z.x-t.x,z.y-t.y)-t.angle))<32&&open(t,z)))continue;
   const c=d/0.09+delta/10;
   if(c<cost){cost=c;best={i,t,a};}
 }
 return best;
}
function evade(o,line,me,preferred,goal,enemy){
 if(me.control_locked)return preferred;
 const live=threatNear(o,me);
 // Simulated opponent inputs are hypotheses from current visible aim, not engine inputs.
 const hyp=enemy?(prospectiveProjectile(o,me)||pressurePlan(o,me)):null;
 if(!live&&!hyp)return preferred;
 const idx=o.tanks.findIndex(t=>t.id===me.id), stride=o.tanks.length;
 const aim=goal?ang(goal.x-me.x,goal.y-me.y):me.angle;
 const cheap=performance.now()-vars.frameStart>6.5;
 const ricochet=o.bullets.some(b=>b.owner===me.id&&dist(me,b)<maze.s*.68&&
   (b.x-me.x)*b.vx+(b.y-me.y)*b.vy<0&&b.ticks_left<244);
 const H=cheap?7:(!enemy)?14:ricochet?(o.tanks.length>4?10:12):vars.ffa?11:(o.tanks.length>4?8:9);
 const s=maze.s;
 const hypKeys=[];
 if(hyp){
   let a=hyp.projectile?.angle??hyp.t.angle, fired=false;
   for(let j=0;j<H;j++){
     if(hyp.kind==='blast'){hypKeys.push(j===1?S:0);continue;}
     if(hyp.kind==='steer'){
       const d=wrap(hyp.a-a), u=d>8?T:d< -8?L:0;
       a+=u===T?15:u===L?-15:0; hypKeys.push(u);continue;
     }
     const diff=wrap(hyp.a-a), turn=diff>5?T:diff< -5?L:0;
     a+=turn===T?10:turn===L?-10:0;
     let u=turn;
     if(!fired&&Math.abs(wrap(hyp.a-a))<10){u|=S;fired=true;}
     hypKeys.push(u);
   }
 }
 function mk(k,kind=0,threat=false){
   return Array.from({length:H},(_,j)=>{
     const a=Array(stride).fill(0);
     let u=k;
     if(j){
       u=k&15;
       if(j>=2&&(u&12))u=kind===1?u:u&3;
       if(kind===2&&j>=2)u=(u&~3)|((k&B)?F:B);
       if((k&S)&&j<=2)u&=~F;
       if((k&S)&&me.weapon==='gatling')u|=S;
     }
     a[idx]=u;
     if(threat&&hyp)a[hyp.i]=hypKeys[j];
     return a;
   });
 }
 sim.load_obs(line);
 const mainPlans=[mk(preferred)];
 if(hyp)mainPlans.push(mk(preferred,0,true));
 const [main,proj]=sim.probe(mainPlans,me.id);
 const geom=live&&(!enemy||ricochet&&o.tanks.length<=4)?space.prepare(o,me,maze,H):null;
 const baseline=geom?space.margin(me,maze,geom,mainPlans[0],idx,goal):null;
 const buffer=!!(baseline&&baseline.cost>(ricochet?1.42:1.16));
 if(main.hit_tick==null&&(!proj||proj.hit_tick==null||proj.hit_tick>H-1)&&!buffer)return preferred;
 const alt=planKeys.filter(k=>k!==preferred);
 const altPlans=alt.map(k=>({k,kind:0}));
 if(!cheap)for(const k of alt)if(k&12)altPlans.push({k,kind:1});
 if(preferred&S && !(preferred&F))for(const k of [preferred|B])if(k!==preferred)altPlans.unshift({k,kind:0});
 let ar=sim.probe(altPlans.map(z=>mk(z.k,z.kind)),me.id);
 if(!cheap&&!ar.some(r=>r.hit_tick==null)&&o.tanks.length<=4){
   const swaps=alt.filter(k=>k&3).map(k=>({k,kind:2}));
   const rr=sim.probe(swaps.map(z=>mk(z.k,z.kind)),me.id);
   altPlans.push(...swaps); ar.push(...rr);
 }
 const dt0=main.hit_tick==null?H+4:main.hit_tick;
 const dth0=!proj||proj.hit_tick==null?H+3:proj.hit_tick;
 const query=[];
 for(let i=0;i<ar.length;i++){
   const r=ar[i],z=altPlans[i];
   const dt=r.hit_tick==null?H+4:r.hit_tick;
   if(dt<dt0 || (dt===dt0&&!hyp&&!buffer))continue;
   query.push({z,dt,r});
 }
 if(hyp&&query.length){
   const res=sim.probe(query.map(q=>mk(q.z.k,q.z.kind,true)),me.id);
   for(let i=0;i<query.length;i++)query[i].pred=res[i];
 }
 let best=preferred, bestScore=-Infinity;
 for(const {z,dt,r,pred} of query){
   const k=z.k;
   const dtHyp=!pred||pred.hit_tick==null?H+3:pred.hit_tick;
   let extra=0;
   if(baseline){
     const q=space.margin(me,maze,geom,mk(k,z.kind),idx,goal);
     const upgrade=baseline.cost-q.cost, clearMove=q.advance-baseline.advance;
     if(dt===dt0&&dtHyp<dth0+2&&(!buffer||upgrade<.48||dtHyp<dth0))continue;
     extra=upgrade*3.7+clearMove*.85+(baseline.stall-q.stall)*.65;
   }else if(dt===dt0&&dtHyp<(dth0+2))continue;
   const a=me.angle+((k&L)?-10:(k&T)?10:0);
   const direction=(k&B)?a+180:a, mv=(k&F)?.08:(k&B)?.05:0;
   const align=Math.cos(wrap(direction-aim)*R);
   const turnBias=Math.cos(wrap(a-(enemy?ang(enemy.x-me.x,enemy.y-me.y):aim))*R);
   const shift={x:me.x+Math.sin(direction*R)*mv*s,y:me.y-Math.cos(direction*R)*mv*s};
   const moved=mv>0&&open(me,shift,s*.13);
   const mineDanger=mv>0&&(vars.mines||[]).some(p=>dist(p,shift)<s*.48&&dist(shift,p)<dist(me,p));
   let v=dt*25+dtHyp*2.2+(moved?2+align*1.20:0)+turnBias*.55+(k===vars.lastK?.26:0);
   v+=extra-(mineDanger?2.6:0);
   if(k&S)v+=.6;
   if(r.hits.some(h=>h.owner===me.id&&h.victim!==me.id&&o.tanks.some(t=>t.id===h.victim&&(me.team==null||t.team!==me.team))))v+=.75;
   if(pred&&pred.hits.some(h=>h.owner===me.id&&h.victim!==me.id&&o.tanks.some(t=>t.id===h.victim&&(me.team==null||t.team!==me.team))))v+=.65;
   if(v>bestScore){bestScore=v;best=k;}
 }
 return best;
}
function pullAway(o,me,enemy){
 const s=maze.s;
 const inferred=arsenal.fragRisk(o,me,{maze,open});
 let p=inferred||o.projectiles.filter(z=>{
   if(z.kind==='frag'&&z.owner!==me.id)return dist(z,me)<s*.91&&open(me,z);
   if(z.kind==='homing'&&z.target===me.id)return dist(z,me)<s*2.12;
   return z.kind==='remote'&&z.owner!==me.id&&dist(z,me)<s*1.68&&(open(me,z)||dist(z,me)<s*.87);
 }).sort((u,v)=>dist(me,u)-dist(me,v))[0];
 if(!p)return null;
 let best=null,score=-Infinity;
 for(let a=0;a<360;a+=45){
   const q={x:me.x+Math.sin(a*R)*s*.65,y:me.y-Math.cos(a*R)*s*.65};
   if(!open(me,q,s*.17))continue;
   const da=wrap(a-me.angle);
   const td=Math.min(Math.abs(da),Math.abs(wrap(da+180))+16);
   let v=dist(q,p)/s-td*.0038+(open(q,p)?0:.48);
   if(enemy)v+=Math.min(2,dist(q,enemy)/s)*.13;
   const room=maze.edges[maze.index(q.x,q.y)].length;
   if(room<2)v-=.17;
   if((vars.mines||[]).some(m=>dist(m,q)<s*.50))v-=1.72;
   if(v>score){score=v;best=q;}
 }
 return best;
}



function pairUp(o,me,enemies,friends){
 const s=maze.s;
 if(!friends.length||o.tanks.length<6||new Set(enemies.map(t=>t.team??t.id)).size<2||o.tick>510)return null;
 if(enemies.some(t=>dist(me,t)<s*2.15&&open(me,t)))return null;
 const ai=maze.index(me.x,me.y),rt=maze.routes[ai];
 const ranks=(t)=>rt.ds[maze.index(t.x,t.y)]+.32*dist(me,t)/s;
 const f=friends.reduce((a,b)=>ranks(a)<ranks(b)?a:b);
 const df=ranks(f), de=Math.min(...enemies.map(ranks));
 if(df<2.45||df>de+1.7||df>7.75)return null;
 const n=enemies.reduce((a,b)=>dist(a,f)<dist(b,f)?a:b);
 if(dist(n,f)>s*4.1&&o.tick>155)return null;
 const p=waypoint(me,f,.16);
 if(dist(p,me)<s*.12)return null;
 return p;
}
function prospectiveProjectile(o,me){
 const s=maze.s;
 for(const p of o.projectiles){
   if(!['remote','frag'].includes(p.kind)||p.owner===me.id||dist(me,p)>s*1.68)continue;
   const i=o.tanks.findIndex(t=>t.id===p.owner&&t.alive);
   if(i<0||!open(me,p))continue;
   if(p.kind==='frag'&&dist(me,p)<s*.89)return {i,t:o.tanks[i],a:0,projectile:p,kind:'blast'};
   if(p.kind==='remote'&&o.tanks[i].control_locked&&Math.abs(wrap(ang(me.x-p.x,me.y-p.y)-ang(p.vx,p.vy)))<95)
     return {i,t:o.tanks[i],a:ang(me.x-p.x,me.y-p.y),projectile:p,kind:'steer'};
 }
 return null;
}

function teamTarget(o,me,enemies,friends){
 const s=maze.s;
 const si=maze.index(me.x,me.y), row=maze.routes[si];
 const requests=new Set();
 for(const msg of (o.team_msgs||[])){
   const m=/^盯住([0-9]+)号车/.exec(msg.text);
   if(m&&o.tick-msg.tick<92)requests.add(+m[1]-1);
 }
 const score=t=>{
   const dst=maze.index(t.x,t.y), d=dist(me,t)/s, los=d<3.4&&open(me,t);
   let grade=row.ds[dst]*.71+d*.75-(los?1.23:0);
   if(friends.length){
     let paired=0;
     for(const f of friends){
       const fd=dist(f,t)/s;
       const fdPlan=maze.routes[maze.index(f.x,f.y)].ds[dst];
       if(fdPlan+1<row.ds[dst]&&(fd<2.7||requests.has(t.id)))paired+=.34;
       if(fd<1.1&&fd<d*.77&&open(f,t)&&los&&Math.abs(wrap(ang(f.x-t.x,f.y-t.y)-ang(me.x-t.x,me.y-t.y)))<42)paired+=.38;
     }
     if(requests.has(t.id)&&d>1.3)paired+=.38;
     grade+=Math.min(1.35,paired);
   }
   if(t.weapon==='laser'&&d<2.6)grade-=.29;
   if(t.equipment?.kind==='shield'&&me.weapon==='bullet'&&d>1.1)grade+=.23;
   return grade;
 };
 enemies.forEach(t=>{t._rank=score(t);});
 enemies.sort((a,b)=>a._rank-b._rank);
}
function coverCell(o,me,enemies){
 const s=maze.s, ai=maze.index(me.x,me.y), route=maze.routes[ai];
 const actual=me;
 const threat=enemies.filter(t=>dist(t,me)<s*4.15);
 let pressure=0,see=0,close=Infinity;
 for(const t of threat){
   const d=dist(t,me)/s;
   if(!open(t,me))continue;
   see++;
   close=Math.min(close,d);
   const a=Math.abs(wrap(ang(me.x-t.x,me.y-t.y)-t.angle));
   if(d<2.8&&a<53)pressure+=(2.95-d)*(.72+(t.weapon==='laser'?.63:0));
 }
 const alive=enemies.length+1;
 const currentD=dist(me,enemies[0])/s;
 // Delay entering a crowded crossfire. A clean isolated duel is still worth taking.
 if(o.tanks.length<4||!vars.ffa||alive<4||o.tick>660)return null;
 if(pressure<1.25&&see<=1&&currentD<2.15)return null;
 if(o.tick>240&&pressure<1.45&&see<=1)return null;
 if(vars.cover?.until>o.tick&&vars.cover.ai===ai&&pressure<2.2)return vars.cover.g;
 const cells=[ai,...maze.edges[ai],...maze.edges[ai].flatMap(i=>maze.edges[i])]
   .filter((id,i,a)=>a.indexOf(id)===i);
 let best=null, bestV=-Infinity;
 const allowedEnemies=threat.length?threat:enemies;
 for(const id of cells){
   const c=maze.center(id);
   const d=dist(me,c)/s;
   if(route.ds[id]>2||d>2.25)continue;
   let score=.15*maze.edges[id].length- .57*d-.20*route.ds[id], nearest=12;
   let exposed=0;
   for(const t of allowedEnemies){
     const d0=dist(c,t)/s;
     nearest=Math.min(nearest,d0);
     if(d0>3.45||!open(c,t))continue;
     exposed++;
     const face=Math.abs(wrap(ang(c.x-t.x,c.y-t.y)-t.angle));
     score-= (3.5-d0)*(face<45?.82:.43);
   }
   score-=Math.max(0,exposed-1)*1.1;
   score+=Math.min(3,nearest)*.24;
   for(const b of o.bullets){
     const d0=dist(c,b)/s;
     if(d0<.85&&open(c,b))score-=.55*(.91-d0);
   }
   for(const p of vars.mines||[])if(dist(p,c)<s*.55)score-=1.00;
   if(id===ai&&d<.18&&pressure<1.35)score+=.30;
   if(score>bestV){bestV=score;best=c;}
 }
 if(best){
   const g=waypoint(me,best,.16);
   vars.cover={until:o.tick+8,ai,g};
   return g;
 }
 return null;
}
function torolane(o,me){
 const s=maze.s;
 const ram=o.tanks.find(t=>t.alive&&t.id!==me.id&&t.equipment?.kind==='el_toro'&&
    t.equipment.phase!=='ready'&&dist(t,me)<s*2.85&&
    Math.abs(wrap(ang(me.x-t.x,me.y-t.y)-t.angle))<35&&open(t,me));
 if(!ram)return null;
 // Escape across the visible lane rather than reversing along it.
 const n=ram.angle+(wrap(ang(me.x-ram.x,me.y-ram.y)-ram.angle)>=0?90:-90);
 for(const a of [n,n+180,n+35,n-35]){
   const q={x:me.x+Math.sin(a*R)*s*.63,y:me.y-Math.cos(a*R)*s*.63};
   if(open(me,q,s*.17))return q;
 }
 return null;
}

function graph(m) {
  const {width:w,height:h,scale:s}=m, n=w*h, edges=Array.from({length:n},()=>[]);
  const barriers=new Set();
  const box=m.walls.map(([x,y,u,v])=>{
    const thick=(m.wall_thickness||0)*.5;
    if(Math.abs(x-u)<.1){
      const c=Math.round(x/s),r=Math.round(Math.min(y,v)/s);
      barriers.add('v'+c+','+r);
    } else {
      const c=Math.round(Math.min(x,u)/s),r=Math.round(y/s);
      barriers.add('h'+c+','+r);
    }
    const px=thick?Math.floor(Math.min(x,u)):Math.min(x,u);
    const py=thick?Math.floor(Math.min(y,v)):Math.min(y,v);
    return [px-thick,py-thick,(thick?Math.floor(Math.max(x,u)):Math.max(x,u))+thick,(thick?Math.floor(Math.max(y,v)):Math.max(y,v))+thick];
  });
  for(let r=0;r<h;r++)for(let c=0;c<w;c++){
    const id=r*w+c;
    if(c>0&& !barriers.has('v'+c+','+r))edges[id].push(id-1);
    if(c+1<w&& !barriers.has('v'+(c+1)+','+r))edges[id].push(id+1);
    if(r>0&& !barriers.has('h'+c+','+r))edges[id].push(id-w);
    if(r+1<h&& !barriers.has('h'+c+','+(r+1)))edges[id].push(id+w);
  }
  const center=id=>({x:(id%w+.5)*s,y:((id/w|0)+.5)*s});
  const index=(x,y)=>Math.max(0,Math.min(h-1,y/s|0))*w+Math.max(0,Math.min(w-1,x/s|0));
  const routes=edges.map((_,i)=>{
    const ds=new Int16Array(n).fill(32000),next=new Int16Array(n).fill(-1),q=[i]; ds[i]=0;next[i]=i;
    for(let j=0;j<q.length;j++)for(const u of edges[q[j]])if(next[u]<0){ds[u]=ds[q[j]]+1;next[u]=q[j]===i?u:next[q[j]];q.push(u);}
    return {ds,next};
  });
  return {s,w,h,box,edges,center,index,routes,near:null};
}
function open(a,b,pad=0){
  for(const [l,u,r,d] of maze.box) {
    if((a.x<l-pad&&b.x<l-pad)||(a.x>r+pad&&b.x>r+pad)||(a.y<u-pad&&b.y<u-pad)||(a.y>d+pad&&b.y>d+pad)) continue;
    let lo=0,hi=1;
    for(const [s,t,m,n] of [[a.x,b.x,l-pad,r+pad],[a.y,b.y,u-pad,d+pad]]) {
      if(Math.abs(s-t)<1e-7){if(s<m||s>n){lo=2;break;}continue;}
      const p=(m-s)/(t-s),q=(n-s)/(t-s);
      lo=Math.max(lo,Math.min(p,q)); hi=Math.min(hi,Math.max(p,q)); if(lo>hi) break;
    }
    if(lo<=hi)return false;
  }
  return true;
}
function relative(a,b,s){return Math.hypot(a.x-b.x,a.y-b.y)/s;}
function waypoint(me,q,pad=.14){
  const {s,index,center,routes}=maze;
  if(open(me,q,s*pad))return q;
  const at=index(me.x,me.y),end=index(q.x,q.y),rt=routes[at];
  let step=rt.next[end];
  if(step<0||at===end)return q;
  const c=center(at),n=center(step);
  const align=(c.x===n.x?Math.abs(me.x-c.x):Math.abs(me.y-c.y));
  if(align>s*.16&&!open(me,n,s*.14)) return c;
  return n;
}
function absoluteSteer(p,g,allowReverse=true,maxAngle=34){
  const delta=wrap(ang(g.x-p.x,g.y-p.y)-p.angle);
  const rev=allowReverse&&Math.abs(delta)>110;
  const diff=rev?wrap(delta+180):delta; 
  return ((diff<-5)?L:(diff>5)?T:0) | ((Math.abs(diff)<maxAngle && dist(p,g)>maze.s*.10)?(rev?B:F):0);
}
function done(obs,k,thought,say){
  const r={round:obs.round,tick:obs.tick,forward:!!(k&F),backward:!!(k&B),left:!!(k&L),right:!!(k&T),fire:!!(k&S),thought};
  if(say)r.say=say; prevFire=r.fire; if(vars)vars.lastK=k; return r;
}
function trace(me,a,steps){
 const dx=Math.sin(a*R),dy=-Math.cos(a*R),s=maze.s,sp=s*.09;
 return sim.trace_bullet_hit(me.x+dx*s*.28125,me.y+dy*s*.28125,dx*sp,dy*sp,me.id,steps,250);
}
function decide(o,line){
  if(o.round!==lastRound||o.tick===0||!maze){maze=graph(o.maze);lastRound=o.round;lastShot=-99;prevFire=false;vars={fragAt:-99,lastK:0};}
  const tank=o.tanks.find(t=>t.id===o.my_id), me={...tank,...o.me}; 
  if(!me.alive)return done(o,0,'');
  vars.frameStart=performance.now();
  vars.ffa=o.tanks.length>=4&&!o.tanks.some(t=>t.id!==me.id&&me.team!=null&&t.team===me.team);
  observeMotion(o); freshMines(o,me);
  const md=vars.motion.get(me.id);
  vars.stall=(vars.lastK&3)&&Math.hypot(md.ux,md.uy)<maze.s*.016?((vars.stall||0)+1):0;
  const badTwist=(vars.lastK&L)&&md.da>-5||(vars.lastK&T)&&md.da<5;
  vars.turnStall=badTwist?(vars.turnStall||0)+1:0;
  for(const e of o.events)if(e.owner===me.id&&e.kind==='weapon_fired'){if(e.weapon==='bullet')lastShot=o.tick; if(e.weapon==='frag')vars.fragAt=o.tick;}
  const enemies=o.tanks.filter(t=>t.alive&&t.id!==me.id&&(me.team==null||t.team!==me.team));
  const friends=o.tanks.filter(t=>t.alive&&t.id!==me.id&&me.team!=null&&t.team===me.team);
  const s=maze.s, at=maze.index(me.x,me.y);
  if(!enemies.length){let base=0;
    const live=o.projectiles.find(p=>p.kind!=='fragment'||p.armed);
    if(live&&dist(live,me)<s*1.25&&open(me,live)&&!me.control_locked){const a=ang(me.x-live.x,me.y-live.y); base=absoluteSteer(me,{x:me.x+Math.sin(a*R)*s,y:me.y-Math.cos(a*R)*s});}
    base=mineAvoid(me,base,null);
    const k=evade(o,line,me,base,null,null);return done(o,k,k?'残局避弹':'稳住');}
  const rank=q=>(maze.routes[at].ds[maze.index(q.x,q.y)]*.71+relative(me,q,s)*.75);
  teamTarget(o,me,enemies,friends); const e=enemies[0]; const close=dist(me,e)/s;
  let goal=waypoint(me,e), pick=false;
  if(!me.control_locked&&me.weapon==='bullet'&&close>1.05&&o.crates.length){
    let c=o.crates.filter(t=>!me.equipment||!t.equip).sort((a,b)=>rank(a)-rank(b))[0];
    if(c&&rank(c)<Math.min(3.9,rank(e)*.85)){goal=waypoint(me,c);pick=true;}
  }
  let k=absoluteSteer(me,goal), note=pick?'找道具':'绕墙';
  const join=pick?null:pairUp(o,me,enemies,friends);
  if(join){goal=join;k=absoluteSteer(me,join);note='并线支援';}
  const aim=ang(e.x-me.x,e.y-me.y), aligned=Math.abs(wrap(aim-me.angle)), los=open(me,e), decent=los&&close<3.0;
  const afe=me.weapon==='death_ray', lock=me.control_locked, toro=me.equipment?.kind==='el_toro';
  const teamLine=(a,range)=>friends.some(f=>{
    const d=dist(me,f)/s; return d<range&&d*Math.abs(Math.sin(wrap(ang(f.x-me.x,f.y-me.y)-a)*R))<.31&&Math.abs(wrap(ang(f.x-me.x,f.y-me.y)-a))<70;
  });
  if(o.tick===0){
    sim.load_obs(line);
    trace(me,me.angle,16);
    const idle=Array(o.tanks.length).fill(0); sim.probe([[idle,idle]],me.id);
  }
  if(lock&&me.my_rc_missile){
    return done(o,arsenal.remote(sim,o,line,me,e,{maze,open,waypoint,motion:vars.motion}),'牵导弹');
  } else if(lock) return done(o,0,'蓄力');
  if((decent&&!pick)||(afe&&close<4)) {
    k=aligned>5?(wrap(aim-me.angle)<0?L:T):0;
    if(close>1.6&&aligned<22&&!afe)k|=F;
    if(close<.62&&aligned<60)k|=B;
    note='盯目标';
  }
  const shelter=coverCell(o,me,enemies);
  if(shelter&&!pick&&(close>1.11||enemies.length>=5)){
    k=absoluteSteer(me,shelter,true,42);goal=shelter;
    if(dist(me,goal)<s*.16&&close<3.2&&los)k=chooseTurn(aim,me.angle);
    note='避交火区';
  }
  if(me.weapon==='bullet'&&!toro&&me.live_bullets<me.max_bullets&&!pick&&(decent||o.tick%2===0)){
    const shot=gunnery.fire(sim,o,line,me,enemies,friends,{
      s,open,motion:vars.motion,base:k,lastShot,close,los,
      safety:threatNear(o,me),trace,lastAim:vars.lastAim,started:vars.frameStart
    });
    if(shot){
      k=shot.action;note=shot.kind;
      if(k&S)vars.lastAim=shot.angle;
    }
  } else if(me.weapon==='frag'){
    if(me.my_frag){
      const d=dist(me,my(me));
      if(!me.trigger_latched&&me.my_frag.can_detonate&&(d>s*1.21||d>s*.51&&!open(me,me.my_frag))&&enemies.some(t=>dist(t,me.my_frag)<s*.99&&open(t,me.my_frag))&&friends.every(t=>dist(t,me.my_frag)>s*1.05||!open(t,me.my_frag))){
        k|=S;note='爆破片';
      }
    } else if(!me.trigger_latched&&decent&&aligned<13&&!teamLine(me.angle,close+.25)){
      k=(k&12)|S;note='打破片';
    }
  } else if(me.weapon==='gatling'){
    if((decent&&aligned<20&&!teamLine(me.angle,close+.3))||me.gatling?.active&&me.gatling?.shots_left>0&&!teamLine(me.angle,2.5)){
      k=(k&12)|S; if(me.gatling?.active&&close<1.2) k|=B; note='扫连发';
    }
  } else if(me.weapon==='remote'||me.weapon==='homing'){
    const launchDir=me.angle+(k&L?-10:k&T?10:0);
    const q={x:me.x+Math.sin(launchDir*R)*s*.89,y:me.y-Math.cos(launchDir*R)*s*.89};
    if(!me.trigger_latched&&decent&&aligned<13&&!(me.weapon==='remote'&&threatNear(o,me))&&
       !teamLine(launchDir,close+.45)&&open(me,q,s*.01)){
      k=(k&12)|S;note=me.weapon==='remote'?'发遥控':'放追踪';
    }
  } else if(me.weapon==='mine'){
    // Three deliberate deployments while moving away unlock the standard gun quickly.
    const a=me.angle+(k&L?-9:k&T?9:0);
    const look={x:me.x+Math.sin(a*R)*s*.33,y:me.y-Math.cos(a*R)*s*.33};
    if(!me.trigger_latched&&(k&F)&&close>.60&&open(me,look,s*.15)&&friends.every(f=>dist(f,me)>s*.65)){
      k|=S;note='退路布雷';
    }
    if(!me.trigger_latched&&!(k&F)&&o.tick>100&&close>1&&friends.every(f=>dist(f,me)>s*.80)){
      k|=S;note='清空雷袋';
    }
  }
  const sp=modeAim(o,line,me,enemies,friends);
  if(sp){k=sp.k;note=sp.note;}
  const escape=torolane(o,me)||pullAway(o,me,e);
  if(escape&&(!(k&S)||me.weapon!=='laser'&&me.weapon!=='frag'&&dist(me,e)>s*.8)){
    k=absoluteSteer(me,escape,true,50); goal=escape; note='离开弹区';
  }
  if(me.weapon==='bullet'&&(!me.equipment||me.equipment.kind!=='el_toro')&&
    !pick&&me.live_bullets>=me.max_bullets&&close>.34&&close<1.95&&los&&!escape){
    // Our clips last 250 ticks. Don't drive down a loaded opponent's muzzle with all slots occupied.
    const sgn=wrap(ang(me.x-e.x,me.y-e.y)-e.angle)>0?1:-1;
    const heading=aim+180;
    for(const a of [heading+sgn*51,heading-sgn*51,heading,aim+103,aim-103]){
      const p={x:me.x+Math.sin(a*R)*s*.54,y:me.y-Math.cos(a*R)*s*.54};
      if(open(me,p,s*.16)){
        k=absoluteSteer(me,p,true,49);goal=p;note='弹满撤位';break;
      }
    }
  }
  if(!(k&S)&&!me.control_locked&&(vars.turnStall>=3||vars.stall>=2&&!decent)
    &&(o.tick%2===0||vars.stall>5||vars.turnStall>=4)&&performance.now()-vars.frameStart<5.4){
    let navGoal=goal;
    if(vars.turnStall>=3){
      const a=me.angle*R, c=maze.center(maze.index(me.x,me.y));
      const retreat={x:me.x-Math.sin(a)*s*.38,y:me.y+Math.cos(a)*s*.38};
      if(dist(me,c)>s*.16&&open(me,c,s*.08))navGoal=c;
      else if(open(me,retreat,s*.09))navGoal=retreat;
    }
    const turn=space.navigation(me,maze,navGoal,k,Math.max(vars.stall,vars.turnStall));
    if(turn!==k){k=turn;note='贴墙挪开';}
  }
  const antiMine=mineAvoid(me,k,goal);
  if(antiMine!==k){k=antiMine;note='绕旧雷';}
  if(me.weapon==='bullet'&&o.tick-lastShot<=1)k&=~F;
  const defensive=evade(o,line,me,k,goal,e);
  if(defensive!==k){k=defensive;note='躲弹线';}
  const say=friends.length?(o.tick===0?'我走侧面，留出炮线':o.tick%43===me.id%7?(pick?'附近有箱，我去拿':note==='躲弹线'?'这里有回弹，别贴过来':`盯住${e.id+1}号车，留出炮线`):null):null;
  return done(o,k,note,say);
}
const my=me=>me.my_frag;
const rl=readline.createInterface({input:process.stdin,crlfDelay:Infinity});
rl.on('line',line=>{
 if(!line)return;
 const o=JSON.parse(line);
 if(o.type==='end'){rl.close(); return;}
 if(o.type==='tick')process.stdout.write(JSON.stringify(decide(o,line))+'\n');
});
