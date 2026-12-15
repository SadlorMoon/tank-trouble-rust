#!/usr/bin/env node
'use strict';
// Tank Trouble (Pure 4399 v4.0) bot — v3: lethal + survival-aware sim bot.
// - Only fires shots the simulator confirms hit an enemy and never return onto me/teammate.
// - Considers BOTH direct-lead and ricochet-bank shots every tick; fires when aligned, else steers.
// - Movement = short probe survival search (dodges live bullets) + exposure/LOS management.
// - Geometry fallback so a seat never crashes.

const readline = require('node:readline');
const D2R = Math.PI / 180;
let sim = null;
try { const M=require('./sdk/sim_client.js'); sim = new M.SimClient(); } catch (e) { sim = null; }

function norm180(a){ a%=360; if(a>180)a-=360; if(a<-180)a+=360; return a; }
function angleTo(dx,dy){ return (Math.atan2(dx,-dy)/D2R+360)%360; }
function dist(ax,ay,bx,by){ return Math.hypot(ax-bx,ay-by); }
function dirVec(deg){ const r=deg*D2R; return {x:Math.sin(r),y:-Math.cos(r)}; }
const F=1,B=2,L=4,R=8;
const _p=(typeof performance!=='undefined'&&performance.now)?performance:Date;
function now(){ return _p.now(); }
const S={prev:{},lastFire:-999,think:-999,lastSay:-999,still:0,lx:0,ly:0,seedTick:0,postFireTick:-999,postFireAngle:0,mineTick:-999,mineX:0,mineY:0};

function velOf(t,tick){const p=S.prev[t.id];if(!p)return{x:0,y:0};const dt=tick-p.tick;if(dt<=0||dt>30)return{x:0,y:0};return{x:(t.x-p.x)/dt,y:(t.y-p.y)/dt};}
function estIntent(t,tick){const p=S.prev[t.id];if(!p)return 0;const dt=tick-p.tick;if(dt<=0||dt>30)return 0;
  const da=norm180(t.angle-p.ang);let k=0;if(da>4)k|=R;else if(da<-4)k|=L;const d=dirVec(t.angle);
  const vx=(t.x-p.x)/dt,vy=(t.y-p.y)/dt,al=vx*d.x+vy*d.y;if(al>0.12)k|=F;else if(al<-0.12)k|=B;return k;}
function intercept(mx,my,tx,ty,vx,vy,bs){let px=tx,py=ty;for(let i=0;i<3;i++){const d=Math.hypot(px-mx,py-my);const t=bs>0?d/bs:0;px=tx+vx*t;py=ty+vy*t;}return{x:px,y:py};}
function loadSim(obs){if(!sim)return false;try{sim.load_obs(obs);return true;}catch(e){return false;}}
function firstSegLen(tr){if(!tr.points||tr.points.length<2)return 0;const a=tr.points[0],b=tr.points[1];return Math.hypot(b[0]-a[0],b[1]-a[1]);}
function traceAlong(obs,me,deg,owner,unit,max_ticks=72){const d=dirVec(deg);const muz=0.28125*obs.maze.scale;const bs=4.5*unit;
  return sim.trace_bullet(me.x+d.x*muz,me.y+d.y*muz,d.x*bs,d.y*bs,owner,max_ticks,250);}
// Is a shot along `deg` safe? Two checks:
//  1. The live-enemy trace must not put the bullet directly onto us or a teammate.
//  2. WORST CASE - every other tank dodges: with all other tanks dead the bullet only sees
//     walls, so this is a full miss. If that missed bullet's ricochet comes back onto us over
//     its whole 250-tick life, the shot is a suicide waiting for a dodge, so refuse it.
function wallsOnlyHitsMe(obs,me,deg,myId,unit){
  // Shallow copy: only tanks/bullets need changing. A JSON round-trip per tick allocates the
  // whole maze and triggers GC pauses that can push a single tick over the 25ms budget.
  const o2=Object.assign({},obs);
  o2.tanks=obs.tanks.map(t=>t.id===myId?t:Object.assign({},t,{alive:false}));
  o2.bullets=[];
  if(o2.me) o2.me=Object.assign({},o2.me,{alive:true});
  try{
    sim.load_obs(o2);
    const d=dirVec(deg); const muz=0.28125*obs.maze.scale; const bs=4.5*unit;
    const tr=sim.trace_bullet(me.x+d.x*muz,me.y+d.y*muz,d.x*bs,d.y*bs,myId,250,250);
    return tr.hit_tank===myId;
  }catch(e){ return true; }
  finally{ try{ sim.load_obs(obs); }catch(_){ } }
}
function dodgeSafe(obs,me,deg,myId,unit,enemyIds,teamIds){
  const t=traceAlong(obs,me,deg,myId,unit,250);
  const v=t.hit_tank;
  if(v===myId||(v!=null&&teamIds.has(v)))return false;
  return !wallsOnlyHitsMe(obs,me,deg,myId,unit);
}
// can the enemy (from its hull, aiming at me) currently hit me with a straight normal bullet?
function enemyCanHitMe(obs,e,me,unit){const a=angleTo(me.x-e.x,me.y-e.y);const d=dirVec(a);const muz=0.28125*obs.maze.scale;const bs=4.5*unit;
  try{const tr=sim.trace_bullet(e.x+d.x*muz,e.y+d.y*muz,d.x*bs,d.y*bs,-1,72,250);return tr.hit_tank===me.id;}catch(err){return false;}}

// Aftermath (no live enemies) but the round still runs for ~74 ticks. Idling here lets a
// leftover bullet - often our own ricochet - drift back and kill us, turning a WIN into a
// draw/loss. Keep dodging every live bullet with a short survival search.
function dodgeAct(obs,myId,tanks,unit,round,tick){
  const out={round,tick,forward:false,backward:false,left:false,right:false,fire:false};
  const bullets=obs.bullets||[];
  if(!bullets.length) return out;
  if(sim && loadSim(obs)){
    const T=16;
    const cands=[0,F,B,L,R,F|L,F|R,B|L,B|R];
    const mk=(myK)=>Array.from({length:T},()=>{const r=[];for(let j=0;j<tanks.length;j++){const id=(tanks[j]||{}).id;r[j]=id===myId?myK:0;}return r;});
    let res=[];try{res=sim.probe(cands.map(mk),-1);}catch(e){res=null;}
    if(res){
      let bk=0,bs=-Infinity;
      for(let i=0;i<cands.length;i++){const hits=(res[i]&&res[i].hits)||[];const myD=hits.find(h=>h.victim===myId);
        const surv=myD?myD.tick:(T+4);
        const sc=surv*120+((cands[i]&(F|B))?10:0)+((cands[i]&(L|R))?4:0);
        if(sc>bs){bs=sc;bk=cands[i];}}
      out.forward=!!(bk&F);out.backward=!!(bk&B);out.left=!!(bk&L);out.right=!!(bk&R);
      if(tick-S.think>=5){S.think=tick;out.thought='dodge';}
      return out;
    }
  }
  // Geometric fallback: back off from the most imminent inbound bullet's line.
  const me=obs.me||{};let threat=null,tt=1e9;
  for(const b of bullets){const dx=me.x-b.x,dy=me.y-b.y,sp=Math.hypot(b.vx,b.vy)||1;
    const along=(dx*b.vx+dy*b.vy)/sp; if(along<=0)continue; const cross=(dx*b.vy-dy*b.vx)/sp;
    const d=Math.hypot(dx,dy); if(along<d*0.35 && d<tt){tt=d;threat=b;}}
  if(threat){const bv=Math.atan2(-threat.vy,threat.vx);const side=(Math.cos(bv)*(me.y-threat.y)-Math.sin(bv)*(me.x-threat.x))>0;out.backward=true;out.left=side;out.right=!side;}
  else out.forward=true;
  if(tick-S.think>=5){S.think=tick;out.thought='dodge';}
  return out;
}

function decide(obs){
  const round=obs.round,tick=obs.tick;const me=obs.me||{};
  // Self-imposed per-tick deadline. Team games (4-8 tanks, several heavy bot copies sharing one
  // CPU) can push a full search past the 25ms engine budget -> timeout -> forfeit. We measure the
  // work we have done and skip the most expensive stages (bank sweep, dodge test, probe) before we
  // run out of time, degrading to cheaper-but-valid actions instead of losing the whole round.
  const T0=now(); const over=(ms)=>(now()-T0)>=ms;
  const act={round,tick,forward:false,backward:false,left:false,right:false,fire:false};
  if(obs.type==='end'||me.alive!==true) return act;
  // After the kill, the arena keeps ticking in phase 'aftermath' for ~74 ticks. If we go idle
  // our own ricochet can drift back and turn a WIN into a DRAW - keep dodging.
  if(obs.phase!=='playing' && obs.phase!=='aftermath') return act;
  const myId=obs.my_id,myTeam=(me.team===undefined?null:me.team);
  const tanks=obs.tanks||[];const scale=obs.maze.scale||128;const unit=scale/50;
  const enemies=[],enemyIds=new Set(),teamIds=new Set();
  for(const t of tanks){ if(t.id===myId)continue; if(myTeam===null){if(t.alive){enemyIds.add(t.id);enemies.push(t);}} else {if(t.team===myTeam)teamIds.add(t.id);else if(t.alive){enemyIds.add(t.id);enemies.push(t);}}}
  if(!enemies.length){for(const t of tanks)if(t.alive)S.prev[t.id]={x:t.x,y:t.y,ang:t.angle,tick};return dodgeAct(obs,myId,tanks,unit,round,tick);}
  const nearest=enemies.reduce((a,b)=>dist(me.x,me.y,a.x,a.y)<=dist(me.x,me.y,b.x,b.y)?a:b,enemies[0]);
  const weapon=me.weapon||'bullet',equip=me.equipment||null;
  const idxMy=tanks.findIndex(t=>t.id===myId);
  const simOk=loadSim(obs);
  const exposed = simOk ? enemies.slice().sort((a,b)=>dist(me.x,me.y,a.x,a.y)-dist(me.x,me.y,b.x,b.y)).slice(0,3).filter(e=>enemyCanHitMe(obs,e,me,unit)).length : 0;

  // ---- lethal + safe aim candidates: direct lead + bank sweep ----
  let kills=[];
  if(simOk && !me.control_locked){
    const nd=dist(me.x,me.y,nearest.x,nearest.y);
    const tol = weapon==='bullet' ? (nd<1.7*scale?13:10) : 15;
    const killTargets = enemies.length>4 ? enemies.slice().sort((a,b)=>dist(me.x,me.y,a.x,a.y)-dist(me.x,me.y,b.x,b.y)).slice(0,4) : enemies;
    for(const e of killTargets){
      if(over(7))break;
      const ev=velOf(e,tick);const ip=intercept(me.x,me.y,e.x,e.y,ev.x,ev.y,4.5*unit);
      const la=angleTo(ip.x-me.x,ip.y-me.y);const idist=dist(me.x,me.y,ip.x,ip.y);const ed=dist(me.x,me.y,e.x,e.y);
      const t=traceAlong(obs,me,la,myId,unit,60);
      if(t.hit_tank===myId||(t.hit_tank!=null&&teamIds.has(t.hit_tank)))continue;
      const clear=(t.hit_tank===e.id)||(t.bounces===0&&firstSegLen(t)>=idist*0.8);
      if(clear){ const g=traceAlong(obs,me,la,-1,unit,60); if(g.hit_tank!==myId)
        kills.push({deg:la,kind:'direct',score:1000-ed/scale-Math.abs(norm180(la-me.angle))+(t.hit_tank===e.id?250:0)}); }
    }
    // Scan bank angles outward from straight so if the deadline cuts the sweep we still tested the
    // most likely ricochets first rather than an arbitrary half of the circle.
    const offs=[]; for(let off=-176;off<=176;off+=16)offs.push(off);
    offs.sort((a,b)=>Math.abs(a)-Math.abs(b));
    for(const off of offs){ if(over(11))break; const a=(me.angle+off+360)%360;
      const t=traceAlong(obs,me,a,myId,unit,58); if(t.hit_tank==null||!enemyIds.has(t.hit_tank))continue;
      if(t.hit_tank===myId||teamIds.has(t.hit_tank))continue;
      const g=traceAlong(obs,me,a,-1,unit,58); if(g.hit_tank===myId)continue;
      kills.push({deg:a,kind:'bank',score:780-t.ticks*10-Math.abs(off)*0.6});
    }
  } else if(!simOk){
    const ev=velOf(nearest,tick);const ip=intercept(me.x,me.y,nearest.x,nearest.y,ev.x,ev.y,4.5*unit);
    kills.push({deg:angleTo(ip.x-me.x,ip.y-me.y),kind:'geo',score:500});
  }
  let bestAim=null;
  for(const k of kills){ if(!bestAim||k.score>bestAim.score)bestAim=k; }
  const aimDeg=bestAim?bestAim.deg:null;

  // Fire validates the ACTUAL barrel. When firing we suppress turning, so the
  // shot leaves along me.angle exactly - so trace that heading, never the aim
  // candidate (which may sit several degrees off and would be the real shot).
  const ha=me.angle, nd=dist(me.x,me.y,nearest.x,nearest.y);
  let wantFire=false, nowAngle=null;
  if(simOk && !me.control_locked){
    // dodgeSafe is the priciest fire check (a full-life walls-only trace). When we are close to
    // the deadline, refuse to fire rather than overrun the budget - a held shot is far cheaper
    // than a forfeited round.
    const fsafe=()=> !over(17) && dodgeSafe(obs,me,ha,myId,unit,enemyIds,teamIds);
    if(weapon==='bullet' && equip==='el_toro'){
      wantFire = nd<5.5*scale && (tick-S.lastFire)>=12;
    } else if(weapon==='laser'){
      const t=traceAlong(obs,me,ha,myId,unit,60); nowAngle=t.hit_tank;
      wantFire = t.hit_tank!=null && enemyIds.has(t.hit_tank) && (tick-S.lastFire)>=4;
    } else if(weapon==='gatling'){
      wantFire = aimDeg!=null && Math.abs(norm180(aimDeg-ha))<24 && fsafe();
    } else if(weapon==='remote'){
      wantFire=false;
    } else if(weapon==='mine'){
      // A dropped mine arms once every tank leaves its ring; we must not wander back onto it.
      const safe=fsafe();
      const aligned=kills.some(k=>Math.abs(norm180(k.deg-ha))<=12);
      wantFire = safe && aligned && nd>2.6*scale && (tick-S.mineTick)>=45;
      if(wantFire){S.mineTick=tick;S.mineX=me.x;S.mineY=me.y;}
    } else if(weapon==='homing'){
      const aligned=kills.some(k=>Math.abs(norm180(k.deg-ha))<=12);
      wantFire = aligned && nd>1.5*scale && (tick-S.lastFire)>=6 && fsafe();
    } else {
      // Normal bullet (and frag/death_ray): fire only along the real barrel, only if a lethal
      // line exists there, and only when dodgeSafe so a missed shot can never come back onto us.
      const t=traceAlong(obs,me,ha,myId,unit,60);
      const enemyNow=t.hit_tank!=null&&enemyIds.has(t.hit_tank);
      nowAngle=enemyNow?ha:null;
      const aligned=kills.some(k=>Math.abs(norm180(k.deg-ha))<=(weapon==='bullet'?7:12));
      const cooldown=(tick-S.lastFire)>= (weapon==='bullet'?3:6);
      const gating=(weapon==='bullet') ? ((exposed===0||enemyNow||nd<1.6*scale)) : true;
      if((enemyNow||aligned) && cooldown && gating)   // only pay for the costly dodge test when firing
        wantFire = fsafe();
    }
  } else if(!simOk){
    const aligned = kills.some(k=>Math.abs(norm180(k.deg-ha))<=6);
    nowAngle=aligned?ha:null;
    wantFire = aligned && (tick-S.lastFire)>=4;
  }
  if(wantFire){S.lastFire=tick;}
  act.fire=!!wantFire;

  // ---- movement ----
  const T=5;const ek={};for(const t of tanks)if(t.id!==myId&&t.alive)ek[t.id]=t.control_locked?0:estIntent(t,tick);
  function rowFor(myK){const r=[];for(let j=0;j<tanks.length;j++){const id=(tanks[j]||{}).id;r[j]=id===myId?myK:(ek[id]||0);}return r;}
  function plan(myK){return Array.from({length:T},()=>rowFor(myK));}
  const wantRange=(exposed>0?2.6:1.9)*scale, toN=angleTo(nearest.x-me.x,nearest.y-me.y);
  function planAim(){const a=[];let ang=me.angle;for(let t=0;t<T;t++){let k=0;if(aimDeg!=null){const d=norm180(aimDeg-ang);if(d>4){k|=R;ang+=10;}else if(d<-4){k|=L;ang-=10;}}a.push(rowFor(k));}return a;}
  function planMove(toward){const a=[];let ang=me.angle;for(let t=0;t<T;t++){let k=0;if(aimDeg!=null){const d=norm180(aimDeg-ang);if(d>4){k|=R;ang+=10;}else if(d<-4){k|=L;ang-=10;}}
    const fd=norm180(toward-ang);if(Math.abs(fd)<60)k|=F;else if(Math.abs(norm180(toward+180-ang))<60)k|=B;
    a.push(rowFor(k));}return a;}
  const useProbe = simOk && !over(13);
  let bestK=0,bestScore=-Infinity;
  if(useProbe){
    const plans=[plan(0),plan(F),plan(B),plan(L),plan(R),plan(F|L),plan(F|R),plan(B|L),plan(B|R),planAim(),
      planMove(toN),planMove(toN+90),planMove(toN-90),planMove(toN+180)];
    let res=[];try{res=sim.probe(plans,-1);}catch(e){res=[];}
    for(let i=0;i<plans.length;i++){ const hits=(res[i]&&res[i].hits)||[];const myD=hits.find(h=>h.victim===myId);
      const surv=myD?myD.tick:(T+4);const kdead=hits.find(h=>enemyIds.has(h.victim));
      const k=plans[i][0][idxMy]||0;
      let ha=me.angle;if(k&R)ha+=10;if(k&L)ha-=10;const dv=dirVec(ha);
      let nx=me.x,ny=me.y;if(k&F){nx+=dv.x*4*unit;ny+=dv.y*4*unit;}if(k&B){nx-=dv.x*2.5*unit;ny-=dv.y*2.5*unit;}
      const aimB=aimDeg!=null?(60-Math.min(180,Math.abs(norm180(aimDeg-ha)))):-30;
      const dAft=dist(nx,ny,nearest.x,nearest.y);const rangeB=-Math.abs(dAft-wantRange)/scale*9;
      const moveB=((k&(F|B))?10:0);
      let score=surv*150+(kdead?240:0)+aimB*1.7+rangeB+moveB;
      if(weapon==='mine' && (tick-S.mineTick)<45 && dist(nx,ny,S.mineX,S.mineY)<1.1*scale) score-=170;
      if(exposed>0){ if(k&L||k&R){} else if(!(k&(F|B))) score-=70; if(k&B)score+=24; if(dAft>dist(me.x,me.y,nearest.x,nearest.y))score+=18; }
      if(score>bestScore){bestScore=score;bestK=k;} }
  } else { const d=norm180((aimDeg!=null?aimDeg:toN)-me.angle);bestK=0;if(d>5)bestK|=R;else if(d<-5)bestK|=L;
    if(Math.abs(d)<90){ if(dist(me.x,me.y,nearest.x,nearest.y)>wantRange)bestK|=F;else if(dist(me.x,me.y,nearest.x,nearest.y)<wantRange*0.7)bestK|=B; } }
  act.forward=!!(bestK&F);act.backward=!!(bestK&B);act.left=!!(bestK&L);act.right=!!(bestK&R);
  if(act.fire){act.left=false;act.right=false;}

  if(weapon==='remote'&&me.my_rc_missile){const m=me.my_rc_missile;act.fire=false;act.forward=act.backward=act.left=act.right=false;
    const tg=enemies.reduce((a,b)=>dist(m.x,m.y,a.x,a.y)<=dist(m.x,m.y,b.x,b.y)?a:b,enemies[0]);
    const md=norm180(angleTo(tg.x-m.x,tg.y-m.y)-(m.angle||0));act.left=md<-4;act.right=md>4;}

  if(Math.hypot(me.x-S.lx,me.y-S.ly)<0.2)S.still++;else S.still=0;S.lx=me.x;S.ly=me.y;
  if(S.still>7){act.forward=!act.forward;act.backward=!act.backward;S.still=0;}

  if(tick-S.think>=5){S.think=tick;
    if(me.control_locked)act.thought=weapon==='remote'?'guiding':'locked';
    else if(exposed>0)act.thought='break LOS';
    else if(act.fire)act.thought='fire';
    else if(aimDeg!=null)act.thought='aim';
    else act.thought='repos'; }
  if(myTeam!==null && tick-S.lastSay>=5){let m=null;
    if(exposed>0&&nearest&&dist(me.x,me.y,nearest.x,nearest.y)<2.4*scale)m='被瞄'+nearest.id+'找掩体';
    else if(nowAngle!=null)m='集火'+nearest.id;
    else if(aimDeg!=null)m='打'+nearest.id;
    else m='拉开距离';
    if(m){act.say=m;S.lastSay=tick;} }

  for(const t of tanks)if(t.alive)S.prev[t.id]={x:t.x,y:t.y,ang:t.angle,tick};
  return act;
}

function warmup(){ if(!sim)return;
  const maze={width:3,height:3,scale:128,wall_thickness:16,walls:[[0,0,384,0],[384,0,384,384],[384,384,0,384],[0,384,0,0]]};
  const o={round:0,tick:0,type:'tick',phase:'playing',mode:'classic',my_id:0,maze,
    me:{alive:true,id:0,x:120,y:120,angle:90,weapon:'bullet',team:null,live_bullets:1,max_bullets:5,control_locked:false},
    tanks:[{id:0,alive:true,x:120,y:120,angle:90,team:null},{id:1,alive:true,x:300,y:300,angle:270,team:null}],
    bullets:[{owner:1,x:200,y:200,vx:-6,vy:-6,ticks_left:240}],events:[],team_msgs:[]};
  // A 4-tank 2v2 frame exercises the team branches (teammate set, say) and the heavier multi-tank
  // probe/rowFor paths so the first real team tick is not paying for JIT on the 25ms budget.
  const o2={round:0,tick:0,type:'tick',phase:'playing',mode:'classic',my_id:0,maze,
    me:{alive:true,id:0,x:90,y:90,angle:45,weapon:'bullet',team:0,live_bullets:1,max_bullets:5,control_locked:false},
    tanks:[{id:0,alive:true,x:90,y:90,angle:45,team:0},{id:1,alive:true,x:150,y:150,angle:45,team:0},
           {id:2,alive:true,x:300,y:300,angle:225,team:1},{id:3,alive:true,x:240,y:320,angle:225,team:1}],
    bullets:[{owner:2,x:200,y:200,vx:-6,vy:-6,ticks_left:240},{owner:3,x:180,y:260,vx:5,vy:-5,ticks_left:200}],
    events:[],team_msgs:[]};
  const t0=Date.now();let n=0;
  do{try{decide(o);}catch(e){}try{decide(o2);}catch(e){}o.tick++;o2.tick++;n++;}while(Date.now()-t0<360&&n<6000);
  o.tick=0;o2.tick=0;}
try{warmup();}catch(e){}
for(const k in S){ if(k==='prev')S.prev={}; else if(k==='still'||k==='lx'||k==='ly'||k==='seedTick')S[k]=0; else S[k]=-999; }

function main(){ const rl=readline.createInterface({input:process.stdin,crlfDelay:Infinity});
  rl.on('line',(line)=>{ if(!line||!line.trim())return; let obs;try{obs=JSON.parse(line);}catch(e){return;}
    if(obs.type==='end')return; let a;try{a=decide(obs);}catch(e){a={round:obs.round,tick:obs.tick,forward:false,backward:false,left:false,right:false,fire:false};}
    process.stdout.write(JSON.stringify(a)+'\n'); }); }
main();
