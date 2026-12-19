'use strict';

const readline = require('node:readline');
const {F,B,L,R,FIRE,MOVES,sin,cos,mux,diff,angle,dist,clamp,Maze,drive,hull,rayPath,bulletStep} = require('./physics');
const {SimClient} = require('./sandbox/sim_client');
const sim = new SimClient();

const HORIZON = 16;
const SPEED = .09;
const USEFUL = {death_ray:1.5,laser:1.4,frag:1.27,shield:1.13,gatling:1.05,homing:.69,mine:.57,remote:.62,el_toro:.58};
let map, round, last = new Map(), lastTalk = -100, lastShot = -100, aim = null, intent = 0;
let mineMemory = [], objective = null, stuck = 0, startPos = null;
let simWarning=false;

function tankOf(t) {
  return {...t,x:t.x/map.s,y:t.y/map.s,a:(Math.round(t.angle)%360+360)%360};
}

function capture(o,me) {
  const people=[];
  const newLast=new Map();
  for (const t of o.tanks) {
    if (!t.alive || t.id===me.id) continue;
    const p=tankOf(t), prev=last.get(t.id);
    p.friend=me.team!=null && t.team===me.team;
    p.vx=prev?clamp((p.x-prev.x)*.8+prev.vx*.2,-.085,.085):0;
    p.vy=prev?clamp((p.y-prev.y)*.8+prev.vy*.2,-.085,.085):0;
    if (Math.hypot(p.vx,p.vy)<.012 || p.control_locked) {p.vx=0;p.vy=0;}
    newLast.set(t.id,p);
    p.shield=t.equipment?.kind==='shield' && t.equipment.impacts_left>0 ? t.equipment.radius/map.s : 0;
    p.range=dist(p,me);
    p.sight=map.clear(me.x,me.y,p.x,p.y);
    p.route=map.route(me,p);
    people.push(p);
  }
  last=newLast;
  return people;
}

function guess(t,n) {
  const k=Math.min(n,8)+clamp(n-8,0,9)*.44+clamp(n-17,0,14)*.14;
  let x=t.x+t.vx*k, y=t.y+t.vy*k;
  if ((t.vx || t.vy) && !map.clear(t.x,t.y,x,y,.15)) {
    const distance=Math.hypot(x-t.x,y-t.y);
    const stop=map.ray(t.x,t.y,(x-t.x)/distance,(y-t.y)/distance,distance,.15).n;
    x=t.x+(x-t.x)*stop/distance; y=t.y+(y-t.y)*stop/distance;
  }
  return {x,y};
}

function recordMines(o) {
  const put=(m,x,y) => {
    const old=mineMemory.find(p=>p.owner===m.owner && Math.hypot(p.x-x,p.y-y)<.11);
    if (!old) mineMemory.push({owner:m.owner,x,y,tick:o.tick});
  };
  for (const m of o.mines) if (m.settled) put(m,m.x/map.s,m.y/map.s);
  for (const e of o.events) {
    if(e.kind==='detonated' && e.weapon==='mine') mineMemory=mineMemory.filter(p=>Math.hypot(p.x-e.x/map.s,p.y-e.y/map.s)>.25);
    if(e.kind==='mine_settled') put(e,e.x/map.s,e.y/map.s);
    if(e.kind==='weapon_fired' && e.owner===o.my_id) lastShot=o.tick-1;
  }
}

function fields(o,me,people) {
  const incoming=Array.from({length:HORIZON+1},()=>[]);
  const clouds=[];
  let urgent=false, homing=false;
  const add=(b,ordinary)=>{
    if (b.kind==='fragment' && !b.armed) return;
    const x=b.x/map.s, y=b.y/map.s, vx=b.vx/map.s, vy=b.vy/map.s;
    const speed=Math.hypot(vx,vy);
    const range=Math.hypot(x-me.x,y-me.y);
    if (!speed || range>HORIZON*(.083+speed)+.52) return;
    if(range<1.32 && b.kind==='homing' && b.locked) homing=true;
    const substeps=ordinary || b.kind==='gatling' || b.kind==='frag'?7:b.kind==='fragment'?4:5;
    let p={x,y,vx,vy,substeps,bounce:b.kind!=='fragment',bounced:false};
    const end=Math.min(b.ticks_left??HORIZON,HORIZON);
    for(let t=1;t<=end;t++) {
      p=bulletStep(map,p);
      if(!p) break;
      if(ordinary && b.owner===me.id && b.ticks_left===250 && t===1 && !p.bounced) continue;
      if(b.kind==='gatling' && b.owner===me.id && b.ticks_left>=124 && t===1 && !p.bounced) continue;
      if(t<=10 && Math.hypot(p.x-me.x,p.y-me.y)<.55+(t-1)*.033) urgent=true;
      incoming[t].push({x:p.x,y:p.y,normal:ordinary, owner:b.owner, loose:b.kind==='homing' && b.locked || b.kind==='remote'});
    }
    if(b.kind==='frag' && range<2.8) {
      const positions=[];
      let f={x,y,vx,vy,substeps:7,bounce:true,bounced:false};
      for(let t=0;t<=HORIZON;t++) {positions.push(f);f=bulletStep(map,f);}
      clouds.push({x,y,vx,vy,w:b.owner===me.id?.23:.36,owner:b.owner,positions});
    }
  };
  for(const b of o.bullets) add(b,true);
  for(const b of o.projectiles) add(b,false);
  const beams=[];
  for (const d of o.death_rays) if(d.owner!==me.id) {
    const x=d.origin[0]/map.s, y=d.origin[1]/map.s;
    const a=(Math.round(d.angle)%360+360)%360;
    beams.push({x,y,dx:sin[a],dy:-cos[a],bend:0,from:d.phase==='charging'?Math.max(1,16-d.tick):1});
  }
  for (const l of o.lasers) {
    const p=l.points;
    for(let i=1;i<p.length;i++) {
      const x=p[i-1][0]/map.s, y=p[i-1][1]/map.s, xx=p[i][0]/map.s, yy=p[i][1]/map.s;
      const len=Math.hypot(xx-x,yy-y);
      if (len>.001) beams.push({x,y,dx:(xx-x)/len,dy:(yy-y)/len,len,from:1,to:3});
    }
  }
  const laserLanes=[];
  for(const e of people) {
    if(e.friend || e.weapon!=='laser' || e.range>4.2 || e.control_locked) continue;
    if(o.lasers.some(l=>l.owner===e.id)) continue;
    for(const a of [e.a,(e.a+10)%360,(e.a+350)%360]) {
      const x=e.x+sin[a]*.33, y=e.y-cos[a]*.33;
      if(map.pointWall(x,y)) continue;
      for(const leg of rayPath(map,x,y,sin[a],-cos[a],4.8,2)) {
        if(pass(leg,me).d<.85) laserLanes.push(leg);
      }
    }
  }
  return {incoming,clouds,beams,urgent,homing,laserLanes};
}

function danger(p,t,field,me) {
  let peak=0, near=0;
  for (const b of field.incoming[t]) {
    const x=b.x-p.x, y=b.y-p.y;
    const radius=Math.abs(x)+Math.abs(y);
    if (radius>.68) continue;
    if (hull(b.x,b.y,p,.028)) {
      const impact=b.normal && me.shield ? .37 : b.loose && t>4 ? .72 : 1;
      peak=Math.max(peak,impact);
    } else if(radius<.52) near=Math.max(near, .42*(1-radius/.52));
  }
  for (const beam of field.beams) if (t>=beam.from && t<=(beam.to??HORIZON)) {
    const rx=p.x-beam.x, ry=p.y-beam.y;
    const along=rx*beam.dx+ry*beam.dy, side=Math.abs(rx*beam.dy-ry*beam.dx);
    if(along>.05 && along<(beam.len??30) && side<(beam.len ? .25 : .29 + .013*along*along)) peak=Math.max(peak,beam.len?.53:.76);
  }
  for (const c of field.clouds) {
    const d=Math.abs(c.x+c.vx*Math.min(t,7)-p.x)+Math.abs(c.y+c.vy*Math.min(t,7)-p.y);
    if(d<.9) near=Math.max(near,c.w*(1-d/.9));
  }
  return [peak,near];
}

function exposure(p,t,foes,me) {
  let risk=0;
  for (const e of foes) {
    if(e.range>2.65 || e.weapon==='mine' || e.my_rc_missile || e.control_locked) continue;
    if(e.weapon==='bullet' && e.live_bullets>=5) continue;
    const x=p.x-e.x, y=p.y-e.y;
    const d=Math.hypot(x,y);
    if(d>2.8 || d<.14) continue;
    const along=x*sin[e.a]-y*cos[e.a];
    if(along<.13) continue;
    const across=Math.abs(x*cos[e.a]+y*sin[e.a]);
    const width=.25+.16*along;
    if(across>=width || !map.clear(e.x,e.y,p.x,p.y)) continue;
    const armor=me.shield && e.weapon==='bullet'?.46:1;
    risk=Math.max(risk,armor*(1-across/width)/(1+.48*d));
  }
  return risk;
}

function specialRisk(p,t,field,me,manual,fragMayBurst) {
  let risk=0;
  for(const l of field.laserLanes) {
    const d=pass(l,p).d;
    if(d<.34) risk=Math.max(risk,1.13*(1-d/.34));
  }
  for(const c of field.clouds) {
    const ours=c.owner===me.id;
    if(ours && !manual && !fragMayBurst && t<6) continue;
    const f=c.positions[ours && manual?1:t];
    const d=dist(f,p);
    const radius=ours ? (manual?1.85:1.12) : 1.42;
    if(d<radius && map.clear(f.x,f.y,p.x,p.y)) risk=Math.max(risk,(ours&&manual?1.5:1.02)*(1-d/radius));
  }
  return risk;
}

function pass(s,p) {
  const x=p.x-s.x, y=p.y-s.y;
  const along=clamp(x*s.dx+y*s.dy,0,s.n);
  return {u:along,d:Math.hypot(x-s.dx*along,y-s.dy*along)};
}

function shotPath(p,weapon,people,tick) {
  const speed=weapon==='laser'?1.4:weapon==='gatling'?.11:SPEED;
  const dx=sin[p.a],dy=-cos[p.a];
  const offset=weapon==='laser'?.335:weapon==='remote'?.365:weapon==='homing'?.345:mux;
  const x=p.x+dx*offset,y=p.y+dy*offset;
  if (map.pointWall(x,y) || !map.clear(p.x,p.y,x,y)) return null;
  const length=weapon==='laser'?11.05:weapon==='frag'?6:weapon==='remote'?4.5:6.3;
  const path=rayPath(map,x,y,dx,dy,length,weapon==='laser'?8:weapon==='remote'?1:4);
  if(!path.length) return null;
  let value=0, target=null, hitAt=Infinity, friendAt=Infinity, selfAt=Infinity, bank=0;
  const fragment=weapon==='frag';
  for(const s of path) {
    const self=pass(s,p);
    if(s.b && self.d<.257) selfAt=Math.min(selfAt,(s.d+self.u)/speed);
    for(const e of people) {
      // First estimate arrival at the projection of the observed tank, then lead its movement.
      const now=pass(s,e);
      if (now.d>1.43) continue;
      const travel=(s.d+now.u)/speed + 1 + (weapon==='gatling'?6:0);
      const g=guess(e,travel), lead=pass(s,g);
      const pad=fragment?.7:weapon==='gatling'?.25:.214;
      const cover=weapon==='bullet'&&e.shield?e.shield:0;
      if (lead.d>Math.max(pad,cover)+.22 && now.d>pad+.21) continue;
      if (fragment && !map.clear(s.x+s.dx*lead.u,s.y+s.dy*lead.u,g.x,g.y)) continue;
      const d=(s.d+lead.u)/speed;
      if(e.friend) {
        if (Math.min(lead.d,now.d)<Math.max(pad+.065,cover+.045)) friendAt=Math.min(friendAt,d);
        continue;
      }
      if (d>selfAt+4 && weapon==='laser') continue;
      const directness=clamp(1-lead.d/pad,0,1)*.68+clamp(1-now.d/pad,0,1)*.32;
      const chance=(directness+(Math.min(lead.d,now.d)<pad*.93?.15:0))*Math.exp(-d*(weapon==='laser'?.025:.016)-s.b*.18);
      const v=chance*(cover?.91:1)*(fragment?1.12:1);
      if(v>value) {value=v;target=e;hitAt=d;bank=s.b;}
    }
  }
  if(friendAt<hitAt+7 && friendAt<32) value=0;
  else if(friendAt<55) value*=.63;
  if (selfAt<3.5 && selfAt<hitAt-.9) return null;
  if (weapon==='laser' && selfAt<8 && selfAt<hitAt+4) return null;
  if (weapon==='frag' && selfAt<16 && selfAt<hitAt) return null;
  if (selfAt<10 && selfAt<hitAt) value*=.4;
  if (weapon==='homing' && hitAt>24 && value<.37) {
    value=0;
    const lock=path.find(s=>s.d<=4.5 && s.d+s.n>=4.5);
    if(lock && friendAt>40 && selfAt>28 && tick>27) {
      const d=4.5-lock.d, end={x:lock.x+lock.dx*d,y:lock.y+lock.dy*d};
      const own=map.route(end,p,.10).d;
      if(people.some(e=>!e.friend && map.route(end,e,.10).d+.65<own)) value=.33;
    }
  }
  return {value, target, hitAt, friendAt, selfAt, bank, path, speed};
}

function deathAim(p,people) {
  const dx=sin[p.a],dy=-cos[p.a];
  const candidates=[];
  for(const e of people) {
    const g=guess(e,16), x=g.x-p.x, y=g.y-p.y;
    const along=x*dx+y*dy, across=x*dy-y*dx;
    if(along>.18) candidates.push({e,along,across,d:Math.hypot(x,y)});
  }
  candidates.sort((a,b)=>a.d-b.d);
  const first=candidates[0];
  if(!first || first.e.friend) return null;
  const residual=Math.max(0,Math.abs(first.across)-Math.min(first.along*.20,first.along*first.along/29));
  if(residual>.42) return null;
  for(const c of candidates) if(c.e.friend && Math.abs(c.across)<.27+c.along*.13 && c.along<first.along+1.5) return null;
  return {value:(.89-residual*1.3)/(1+first.along*.06),target:first.e, hitAt:16, bank:0};
}

function detonate(o,me,people) {
  const f=o.me.my_frag;
  if(!f?.can_detonate || o.me.trigger_latched) return false;
  const p={x:f.x/map.s,y:f.y/map.s};
  if(dist(me,p)<1.52 && map.clear(me.x,me.y,p.x,p.y)) return false;
  let foes=0;
  for(const t of people) if(dist(t,p)<(t.friend?1.65:1.16) && map.clear(t.x,t.y,p.x,p.y)) {
    if(t.friend) return false;
    foes++;
  }
  return foes>0;
}

function remote(o,me,people) {
  const m=o.me.my_rc_missile;
  if(!m) return 0;
  const p={x:m.x/map.s,y:m.y/map.s,a:m.angle};
  let goal=null;
  for(const t of people) if(!t.friend) {
    const g=map.route(p,t,.10);
    if(!goal || g.d<goal.d) goal=g;
  }
  if(!goal) goal=map.cells[map.cell(p.x,p.y)];
  const desired=angle(goal.x-p.x,goal.y-p.y);
  const err=diff(desired,p.a), vel=angle(m.vx,m.vy);
  const turn=err+clamp(diff(desired,vel),-50,50)*.32;
  if(Math.abs(turn)<8) return 0;
  return turn<0?L:R;
}

function chooseTask(o,me,people) {
  const enemies=people.filter(t=>!t.friend);
  if(!enemies.length || o.phase==='aftermath') return {quiet:true, goal:me};
  let foe=null, rank=Infinity;
  for(const e of enemies) {
    const r=e.route.d*(e.sight?.90:1)+.25*Number(!!e.shield)-.22*Number(e.control_locked);
    if(r<rank) {rank=r;foe=e;}
  }
  let box=null, gain=-Infinity;
  for(const c of o.crates) {
    if(c.weapon && me.weapon!=='bullet') continue;
    if(c.equip && me.equipment) continue;
    const p={x:c.x/map.s,y:c.y/map.s};
    const r=map.route(me,p), v=USEFUL[c.weapon??c.equip]??.7;
    if (r.d>6 || r.d>1.1 && v<.65) continue;
    const contested=enemies.some(e=>dist(e,p)<.7 && e.sight);
    const teammate=people.some(t=>t.friend && dist(t,p)+.25<dist(me,p));
    const priority=(2.9+r.d*.12)*v-r.d-(contested?1.9:0)-(teammate?1.4:0)+(objective===`${c.x},${c.y}`?.4:0);
    if(priority>gain) {gain=priority;box={...p,key:`${c.x},${c.y}`,route:r};}
  }
  if (box && gain>(foe.sight && foe.range<2 ? 1.32 : .12)) {
    objective=box.key;
    return {foe,box,goal:box.route};
  }
  objective=null;
  if(foe.sight && foe.range<4.6) {
    const predicted=guess(foe,3);
    const goal={x:predicted.x,y:predicted.y};
    return {foe, fight:true, goal};
  }
  const goal=foe.route;
  if(stuck>24 && dist(me,goal)<.15) {
    const i=map.cell(me.x,me.y);
    const n=map.edges[i].find(n=>map.routes[map.cell(foe.x,foe.y)][n]<map.routes[map.cell(foe.x,foe.y)][i]);
    return {foe,goal:map.cells[n]??foe.route};
  }
  return {foe,goal};
}

function weaponReady(o,me,task) {
  if(task.quiet || me.control_locked) return false;
  if(me.weapon==='bullet') return !me.trigger_latched && me.live_bullets<me.max_bullets;
  if(me.weapon==='frag') return !me.trigger_latched && !me.my_frag;
  if(me.weapon==='remote') return !me.trigger_latched && !me.my_rc_missile;
  if(me.weapon==='homing') return !me.trigger_latched && !o.projectiles.some(b=>b.owner===me.id && b.kind==='homing');
  if(me.weapon==='laser') return !me.trigger_latched && !o.lasers.some(l=>l.owner===me.id);
  if(me.weapon==='death_ray') return !me.trigger_latched && !me.my_death_ray;
  if(me.weapon==='gatling') return !me.gatling?.spinning && !me.gatling?.active;
  return !me.trigger_latched;
}

function spacing(p,me,people,tick) {
  let penalty=0;
  for (const m of mineMemory) if (tick-m.tick>=10) {
    const d=Math.hypot(p.x-m.x,p.y-m.y);
    if(d<.68) penalty+=1.5*(.68-d);
  }
  for(const t of people) if(t.friend) {
    const d=Math.hypot(p.x-t.x,p.y-t.y);
    if(d<.62) penalty+=.49*(.62-d);
  }
  return penalty;
}

function steer(p,want,sign,body) {
  const error=diff(want,p.a);
  const turning=error<-5?L:error>5?R:0;
  if(Math.abs(error)>body) return turning;
  return turning | (sign>0?F:sign<0?B:0);
}

function expectedShot(shot,t) {
  const d=(t-1)*shot.speed;
  for(const s of shot.path) if(d>=s.d && d<=s.d+s.n+1e-6) {
    return {x:s.x+s.dx*(d-s.d),y:s.y+s.dy*(d-s.d),b:s.b};
  }
  return null;
}

function exactDefense(options,o,me,field) {
  const top=options[0];
  if (!top || !(field.urgent || field.homing || field.beams.length && top.peak>.06 || top.fire && top.peak>.12)) return top;
  if (o.projectiles.length>65 || o.tanks.length>6 && o.bullets.length+o.projectiles.length>26) return top;
  const n=o.tanks.length, horizon=o.tanks.length>4?8:field.homing?15:11;
  const selected=[], seen=new Set();
  for(const c of options) {
    const key=`${c.keys}/${c.fire}`;
    if(seen.has(key)) continue;
    seen.add(key); selected.push(c);
    if(selected.length===(n>4?7:11)) break;
  }
  if(selected.length<2) return top;
  const plans=selected.map(c=>Array.from({length:horizon},(_,i)=>{
    const keys=new Uint8Array(n);
    keys[me.id]=(c.plan[i]??c.keys) | (i===0 && c.fire || c.holdFire?FIRE:0);
    return keys;
  }));
  let reports;
  try {
    sim.load_obs(o);
    reports=sim.probe(plans,me.id);
  } catch(error) {
    if(!simWarning) {simWarning=true;process.stderr.write(`沙盘复核失败 ${error.message}\n`);}
    return top;
  }
  let best=top, rank=-Infinity;
  for(let i=0;i<reports.length;i++) {
    const c=selected[i], hit=reports[i].hit_tick;
    const exact=hit==null?0:1/(1+.10*(hit-1));
    const harm=reports[i].hits.some(h=>h.victim!==me.id && h.owner===me.id && o.tanks.find(t=>t.id===h.victim)?.team===me.team && me.team!=null);
    const score=c.rank+c.peak*5.5-exact*16-(harm?6:0);
    if(score>rank) {rank=score;best=c;}
  }
  return best;
}

function travelPlan(me,task,people,field,o) {
  const weapon=me.equipment?.kind==='el_toro'?'toro':me.weapon;
  const ready=weaponReady(o,me,task);
  const manual=me.weapon==='frag' && !task.quiet && detonate(o,me,people);
  const activeGatling=me.weapon==='gatling' && me.gatling?.active && me.gatling.shots_left>0;
  let wanted=task.quiet?me.a:angle(task.goal.x-me.x,task.goal.y-me.y);
  let shootingAngle=wanted;
  const foe=task.foe;
  if(foe && (task.fight || me.weapon==='death_ray')) {
    const p=guess(foe,me.weapon==='laser'?2:me.weapon==='death_ray'?16:clamp((foe.range-.35)/SPEED,1,16));
    shootingAngle=angle(p.x-me.x,p.y-me.y);
  }
  if(!task.quiet && !task.box && (task.fight || me.weapon==='death_ray')) wanted=shootingAngle;
  if(ready && (me.weapon==='bullet' || me.weapon==='laser' || me.weapon==='frag') && !task.box) {
    if(o.tick%3===0 || !aim) {
      let best=-Infinity, aBest=wanted;
      for(let k=-9;k<=9;k++) {
        const pose={x:me.x,y:me.y,a:(Math.round(me.a/10)*10+k*10+360)%360};
        const s=shotPath(pose,me.weapon,people,o.tick);
        if(!s || s.value<.19) continue;
        const rank=s.value-.024*Math.abs(k)-(task.fight?.012:.034)*Math.abs(diff(pose.a,wanted))/10;
        if(rank>best) {best=rank;aBest=pose.a;}
      }
      aim={a:aBest,value:best};
    }
    if(aim.value>(task.fight?.19:.42)) wanted=aim.a;
  }
  const options=[];
  const foes=people.filter(e=>!e.friend && e.range<2.6);
  const sign=task.quiet?0:task.fight?(foe.range>1.35?1:foe.range<.87?-1:0):1;
  const goal=task.goal;
  const baseDistance=dist(me,goal);
  const desire=task.fight?1.1:0;
  const dangerNow=field.urgent || field.homing || field.laserLanes.length>0;
  const fragMayBurst=field.clouds.some(c=>c.owner===me.id && foes.some(t=>dist(t,c)<1.12));
  for(const first of MOVES) {
    const after=drive(map,me,first,weapon);
    let hit=null;
    if(ready) {
      if(me.weapon==='death_ray') hit=deathAim(after,people);
      else if(me.weapon==='mine') {
        const x=after.x-sin[after.a]*.37,y=after.y+cos[after.a]*.37;
        const spare=first&F && !map.pointWall(x,y) && dist(after,goal)>.5 && !people.some(e=>e.friend && Math.hypot(e.x-x,e.y-y)<1.25);
        if(spare && mineMemory.every(m=>Math.hypot(m.x-x,m.y-y)>.72) && (foe.range>1.16 || Math.abs(diff(foe.a,me.a))>20)) hit={value:.43,bank:0};
      } else if (weapon==='toro' && me.equipment?.phase==='ready') {
        const a=diff(angle(foe.x-after.x,foe.y-after.y),after.a);
        if (foe.sight && foe.range<2.5 && Math.abs(a)<18 && !people.some(e=>e.friend && e.sight && Math.abs(diff(angle(e.x-after.x,e.y-after.y),after.a))<23 && e.range<2.7)) hit={value:.55,bank:0};
      } else hit=shotPath(after,me.weapon,people,o.tick);
      if (hit && (hit.value < (me.weapon==='remote'?.42:me.weapon==='bullet'?.29:me.weapon==='gatling'?.26:.22) || (me.weapon==='remote' && hit.hitAt>23))) hit=null;
      if (hit && me.weapon==='bullet' && o.tick-lastShot<5 && hit.hitAt>10 && hit.value<.50) hit=null;
    }
    const moving=first&(F|B);
    const profiles = dangerNow ? [[2,0],[5,0],[17,0],[2,F],[4,F],[7,F],[2,B],[5,B],[4,16]] : [[3,0],[7,0],[17,0]];
    for(const [hold, follow] of profiles) {
      for (const shoot of hit?[false,true]:[false]) {
        const lock=shoot && (me.weapon==='death_ray' || me.weapon==='remote' || weapon==='toro');
        let peak=0, traceNear=0, trend=0, p=after, exposureCost=0, special=0;
        const plan=[first];
        for(let t=1;t<=HORIZON;t++) {
          let keys=0;
          if(t>1 && !lock) {
            keys=first;
            if(t>hold) {
              const left=dist(p,goal);
              const desired=task.quiet?p.a:task.fight || me.weapon==='death_ray'?wanted:angle(goal.x-p.x,goal.y-p.y);
              keys=follow ? (follow&3) : steer(p,desired,task.quiet?0:!task.fight && left<.09?0:sign,task.fight?35:58);
            }
            if((shoot && me.weapon==='bullet' && t===3) || me.weapon==='bullet' && o.tick-lastShot+t<=2) keys&=~F;
            p=drive(map,p,keys,weapon);
          }
          if(t>1) plan.push(keys);
          const [risk,near]=danger(p,t,field,me);
          const urgency=1/(1+.095*(t-1));
          peak=Math.max(peak,risk*urgency);
          traceNear+=near*urgency;
          if(t===2 || t===5 || t===9 || t===13) special=Math.max(special,specialRisk(p,t,field,me,manual,fragMayBurst)*urgency);
          if(shoot && hit.path && me.weapon!=='laser' && t>=2 && t<=hit.hitAt+3) {
            const b=expectedShot(hit,t);
            if(b && (t>2 || b.b) && hull(b.x,b.y,p,.02)) peak=Math.max(peak,urgency);
          }
          if(t===4 || t===9 || t===HORIZON) {
            const nav=task.quiet ? (dist(me,p)>.06?-.11:0) : task.fight ?
              (Math.abs(baseDistance-desire)-Math.abs(dist(p,goal)-desire))*.68 : baseDistance-dist(p,goal);
            const face=task.quiet?0:Math.abs(diff(task.fight || me.weapon==='death_ray'?wanted:angle(goal.x-p.x,goal.y-p.y),p.a));
            trend+=(nav-face/(task.fight?175:270)-spacing(p,me,people,o.tick+t))*(t===HORIZON?.55:t===9?.28:.17);
          }
          if(t===3 || t===8 || t===13) exposureCost+=exposure(p,t,foes,me)*(t===3?.35:t===8?.48:.35);
        }
        let score=trend-14*peak-.32*traceNear-exposureCost*(shoot && hit.hitAt<7?.43:1)-.91*special;
        if (first===intent) score+=.031;
        if (moving && dist(after,me)<.018) score-=.13;
        if (stuck>9 && moving && dist(after,me)>.026) score+=.075;
        if (shoot) score+=hit.value*(me.weapon==='bullet'?2.0:2.7)-.29;
        if (activeGatling && !task.quiet && first&F && foe?.range<.76) score-=.1;
        options.push({keys:first,fire:shoot||manual||activeGatling&&!task.quiet,holdFire:activeGatling&&!task.quiet,bank:shoot?hit.bank:0,
                      score:shoot?hit.value:0,dodge:dangerNow||traceNear>.6,peak,rank:score,plan});
      }
    }
  }
  options.sort((a,b)=>b.rank-a.rank);
  return exactDefense(options,o,me,field);
}

function decide(o) {
  const reply={round:o.round,tick:o.tick};
  if (round!==o.round || o.tick===0 || !map) {
    map=new Maze(o.maze); round=o.round; last.clear(); mineMemory=[]; lastTalk=-100; lastShot=-100;
    aim=null; intent=0; objective=null; stuck=0; startPos=null;
  }
  if(!o.me.alive || o.phase==='frozen' || o.phase==='reset') { reply.thought=''; return reply; }
  const me=tankOf(o.me);
  me.shield=me.equipment?.kind==='shield' && me.equipment.impacts_left>0;
  if(!startPos || dist(me,startPos)>.13) { startPos=me; stuck=0; } else stuck++;
  const people=capture(o,me);
  recordMines(o);
  const task=chooseTask(o,me,people);
  let choice;
  if(me.my_rc_missile) choice={keys:remote(o,me,people),fire:false};
  else if(me.control_locked) choice={keys:0,fire:false};
  else choice=travelPlan(me,task,people,fields(o,me,people),o);
  intent=choice.keys;
  reply.forward=!!(intent&F); reply.backward=!!(intent&B); reply.left=!!(intent&L); reply.right=!!(intent&R); reply.fire=choice.fire;
  if (me.my_rc_missile) reply.thought='遥控导弹';
  else if (me.my_death_ray) reply.thought='死光锁定';
  else if (choice.dodge) reply.thought='躲开炮线';
  else if (task.quiet) reply.thought='残局保命';
  else if (choice.fire) reply.thought=choice.bank?'借墙反弹':'开火压制';
  else if (task.box) reply.thought='去抢道具';
  else if (task.fight) reply.thought='瞄准敌车';
  else reply.thought='沿路找敌';
  if (me.team!=null && o.tick-lastTalk>=36) {
    const e=task.foe;
    if (choice.fire && e && me.weapon==='death_ray') reply.say='我要放死光，避开炮线';
    else if (choice.fire && e && me.weapon==='mine') reply.say='我在这里布雷，小心车尾';
    else if (choice.dodge && e?.sight) reply.say='这边有炮火，注意闪避';
    else if (task.quiet && o.tick-lastTalk>=100) reply.say='残局先躲弹，保住得分';
    else if (task.box && o.tick-lastTalk>=65) reply.say='我去拿附近的道具';
    else if (e && (o.tick<8 || o.tick-lastTalk>=95)) reply.say=`留意第${Math.floor(e.y)+1}行第${Math.floor(e.x)+1}列的敌车`;
    if(reply.say) lastTalk=o.tick;
  }
  return reply;
}

const input=readline.createInterface({input:process.stdin,crlfDelay:Infinity});
input.on('line',line=>{
  const o=JSON.parse(line);
  if(o.type==='end') {input.close();return;}
  if(o.type==='tick') process.stdout.write(JSON.stringify(decide(o))+'\n');
});
