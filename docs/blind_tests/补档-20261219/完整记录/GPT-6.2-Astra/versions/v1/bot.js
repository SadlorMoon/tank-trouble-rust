'use strict';
const {SimClient}=require('./sim_client.js');
const readline=require('node:readline');
const sim=new SimClient();
sim.rules();
const D=Math.PI/180, F=1,B=2,L=4,R=8,S=16;
const norm=a=>((a+540)%360+360)%360-180;
const sin=a=>Math.sin(a*D), cos=a=>-Math.cos(a*D);
const bearing=(x,y)=>Math.atan2(x,-y)/D;
const dist=(a,b)=>Math.hypot(a.x-b.x,a.y-b.y);
let g, lastRound=-1, tick0=-1, sinceFire=-500, lastSay=-500, lastBits=0, lastX=0,lastY=0, enemyVel=new Map();
function grid(m){
  const s=m.scale,w=m.width,h=m.height,t=m.wall_thickness/2, ws=m.walls.map(e=>[Math.min(e[0],e[2]),Math.min(e[1],e[3]),Math.max(e[0],e[2]),Math.max(e[1],e[3])]);
  const cell=(x,y)=>Math.max(0,Math.min(w-1,Math.floor(x/s)))+w*Math.max(0,Math.min(h-1,Math.floor(y/s)));
  const center=i=>({x:(i%w+.5)*s,y:(Math.floor(i/w)+.5)*s});
  function clear(x,y,u,v,p=t){
    const lo=Math.min(x,u),hi=Math.max(x,u),low=Math.min(y,v),high=Math.max(y,v);
    for(const a of ws){
      if(hi<a[0]-p||lo>a[2]+p||high<a[1]-p||low>a[3]+p)continue;
      let n0=0,n1=1;
      if(Math.abs(u-x)>1e-8){let q=(a[0]-p-x)/(u-x),r=(a[2]+p-x)/(u-x);n0=Math.max(n0,Math.min(q,r));n1=Math.min(n1,Math.max(q,r))}
      if(Math.abs(v-y)>1e-8){let q=(a[1]-p-y)/(v-y),r=(a[3]+p-y)/(v-y);n0=Math.max(n0,Math.min(q,r));n1=Math.min(n1,Math.max(q,r))}
      if(n0<=n1)return false;
    }return true;
  }
  const ns=Array.from({length:w*h},(_,i)=>{
    const c=center(i);
    return [i%w>0?i-1:-1,i%w<w-1?i+1:-1,i>=w?i-w:-1,i<w*(h-1)?i+w:-1].filter(j=>{
      if(j<0)return false; const d=center(j); return clear(c.x,c.y,d.x,d.y);
    });
  });
  const nav=new Map();
  function route(from,until){
    if(!nav.has(until)){const d=new Int16Array(w*h).fill(999), step=new Int16Array(w*h).fill(-1), q=[until]; d[until]=0;
      for(let k=0;k<q.length;k++){const i=q[k];for(const j of ns[i])if(d[j]===999){d[j]=d[i]+1;step[j]=i;q.push(j)}}
      nav.set(until,{d,step});
    }const a=nav.get(until);return [a.d[from],a.step[from]];
  }
  return {s,w,h,t,ws,cell,center,ns,clear,route};
}
function steer(me,x,y,stop=0){
  const far=Math.hypot(x-me.x,y-me.y);
  if(far<stop)return 0;
  const diff=norm(bearing(x-me.x,y-me.y)-me.angle);
  if(Math.abs(diff)>147){
    const rev=norm(diff+180);
    return (rev<-5?L:rev>5?R:0)|(Math.abs(rev)<25?B:0);
  }
  return (diff<-5?L:diff>5?R:0)|(Math.abs(diff)<26?F:0);
}
function reply(o,a,thought,say){
  const r={round:o.round,tick:o.tick,forward:!!(a&F),backward:!!(a&B),left:!!(a&L),right:!!(a&R),fire:!!(a&S),thought};
  if(say)r.say=say;
  lastBits=a;
  return r;
}

function velocity(me,old,s){
  if(!old)return {x:0,y:0};
  const dx=me.x-old.x,dy=me.y-old.y;
  const q=Math.min(1, .085*s/Math.max(.001,Math.hypot(dx,dy)));
  return {x:dx*q,y:dy*q};
}
function predictor(o){
  const next=new Map();
  for(const t of o.tanks){
    const old=enemyVel.get(t.id), v=velocity(t,old,g.s);
    const f=old&&o.tick===old.tick+1?.55:1;
    next.set(t.id,{x:t.x,y:t.y,vx:v.x*f+(old?.vx||0)*(1-f),vy:v.y*f+(old?.vy||0)*(1-f),tick:o.tick});
  }
  enemyVel=next;
}
function projected(t,n){
  const v=enemyVel.get(t.id);
  if(!v)return t;
  const f=Math.min(10,n), x=t.x+v.vx*f,y=t.y+v.vy*f;
  return g.clear(t.x,t.y,x,y,g.t+.15*g.s)?{x,y}:t;
}
function shotDirection(me,foes,allies,raw,want){
  const s=g.s, own=me.id;
  if(!load(raw))return null;
  let best=null;
  for(const [j,c] of [[0,0],[-1,L],[1,R],[-2,L],[2,R]]){
    const a=me.angle+j*10, ux=sin(a),uy=cos(a);
    const x=me.x+ux*.28125*s,y=me.y+uy*.28125*s;
    if(!g.clear(me.x,me.y,x,y,g.t-.005*s))continue;
    const tr=sim.trace_bullet_hit(x,y,ux*.09*s,uy*.09*s,own,28);
    if(tr.hit_tank===own&&tr.ticks<14)continue;
    let score=-1, id=null;
    if(tr.hit_tank!=null&&foes.some(q=>q.id===tr.hit_tank)){
      id=tr.hit_tank;const t=foes.find(q=>q.id===id);
      const m=projected(t,tr.ticks);
      score=6.2-.13*tr.ticks-.32*tr.bounces-.35*Math.abs(j)-Math.min(2.4, dist(t,m)/s*2.4);
      if(tr.ticks<=4)score+=2;
    }
    if(tr.hit_tank!=null&&allies.some(q=>q.id===tr.hit_tank))continue;
    for(const t of foes){
      const p=projected(t,Math.max(1,(dist(me,t)/s-.28)/.09));
      const along=(p.x-x)*ux+(p.y-y)*uy, off=Math.abs((p.x-x)*uy-(p.y-y)*ux);
      if(along<-.02*s||along>2.8*s||off>.195*s||!g.clear(x,y,p.x,p.y,g.t+.01*s))continue;
      if(allies.some(b=>dist(me,b)<dist(me,t)+s*.1&&Math.abs((b.x-x)*uy-(b.y-y)*ux)<s*.27&&(b.x-x)*ux+(b.y-y)*uy>-.05*s))continue;
      const v=4.8-2.9*(off/s)-.7*(along/s)-.4*Math.abs(j);
      if(v>score){score=v;id=t.id;}
    }
    if(!best||score>best.v)best={v:score,bits:c,j,id,ric:tr.bounces};
  }
  return best&&best.v>1.12?best:null;
}
const keys9=[0,F,B,L,R,F|L,F|R,B|L,B|R];
let loaded=false;
function load(raw){if(loaded)return true;sim.load_obs(raw);loaded=true;return true;}
function defense(o,me,idx,want,goal,allies,raw,thought){
  const s=g.s, p=o.projectiles||[];
  const danger=(o.bullets||[]).some(t=>dist(t,me)<s*1.45)
    ||p.some(t=>(t.kind!=='fragment'||t.armed)&&dist(t,me)<s*1.65)
    ||(o.lasers||[]).some(l=>l.owner!==me.id)
    ||(o.death_rays||[]).some(l=>l.owner!==me.id&&l.phase!=='charging')
    ||(o.mines||[]).some(l=>dist(l,me)<s*.85&&l.armed)
    ||!!(want&S);
  if(!danger||me.control_locked)return [want,thought];
  const nowFiring=!!(want&S);
  const h=(nowFiring?10:9), n=o.tanks.length;
  const choices=[want,...keys9.filter(k=>k!==want)];
  const prev=lastBits&15;
  const gd=dist(me,goal);
  const aim=gd>1e-6?bearing(goal.x-me.x,goal.y-me.y):me.angle;
  const postFire=o.tick-sinceFire<2;
  const score=(k,j)=>{
    const action=k&15;
    const move=action&F?.08:action&B?-.05:0;
    const turn=action&R?1:action&L?-1:0;
    const old=norm(aim-me.angle);
    let d=0;
    if (thought==='守残局') {
      d=(action===0?1:0)-(move===0?0:.15);
    } else {
      const delta=Math.abs(old)-Math.abs(norm(aim-me.angle-turn*10));
      const toward=Math.cos((old-turn*13)*D)*move;
      d=0.07*delta+5.3*toward;
    }
    if(action===prev)d+=.14;
    if(j===0)d+=1.03;
    if(postFire&&(action&F))d-=1.2;
    if(move!==0){
      const a=me.angle+turn*15;
      if(!g.clear(me.x,me.y,me.x+move*3*s*sin(a),me.y+move*3*s*cos(a),g.t+.14*s))d-=.75;
    }
    return d;
  };
  const base=new Array(n).fill(0), plans=[];
  for(const k of choices){
    const seq=[];
    for(let i=0;i<h;i++){
      const bits=i===0?k:i<3?(k&15):k&3;
      const r=base.slice();r[idx]=bits;
      seq.push(r);
    }
    plans.push(seq);
  }
  load(raw);
  const res=sim.probe(plans,me.id);
  let best=0,bv=-Infinity,which=0;
  for(let i=0;i<res.length;i++){
    const r=res[i];
    let v=score(choices[i],i);
    if(r.hit_tick!=null)v-=24+(h+1-r.hit_tick)*5;
    for(const hit of r.hits||[]){
      if(hit.victim!==me.id&&allies.some(t=>t.id===hit.victim))v-=10;
      else if(hit.owner===me.id&&hit.victim!==me.id)v+=1.8;
    }
    if(v>bv){bv=v;best=choices[i];which=i;}
  }
  if(which!==0){
    return [best,(res[0]?.hit_tick!=null?'避弹':nowFiring?'收火':thought)];
  }
  return [best,thought];
}

function decide(o,raw){
  loaded=false;
  const idx=o.tanks.findIndex(t=>t.id===o.my_id);
  if(idx<0)return reply(o,0,'待命');
  const me={...o.tanks[idx],...o.me};
  if(!g||o.round!==lastRound||(o.tick===0&&tick0!==0)){
    g=grid(o.maze);lastRound=o.round;sinceFire=-500;lastSay=-500;lastBits=0;enemyVel.clear();lastX=me.x;lastY=me.y;
  }
  tick0=o.tick;
  if(!me.alive)return reply(o,0,'观战');
  predictor(o);
  const other=o.tanks.filter(t=>t.alive&&t.id!==me.id);
  const foes=other.filter(t=>me.team==null||t.team!==me.team), allies=other.filter(t=>me.team!=null&&t.team===me.team);
  const s=g.s, here=g.cell(me.x,me.y);
  function metric(t){return dist(t,me)/s+g.route(here,g.cell(t.x,t.y))[0]*.8;}
  foes.sort((a,b)=>metric(a)-metric(b));
  const target=foes[0];
  if(!target||o.phase==='aftermath'){
    const [safe,why]=defense(o,me,idx,0,me,allies,raw,'守残局');
    return reply(o,safe,why);
  }
  let goal=target;
  const view=g.clear(me.x,me.y,target.x,target.y,g.t+0.11*s), near=dist(me,target);
  if(!view){
    const ti=g.cell(target.x,target.y), next=g.route(here,ti)[1];
    if(next>=0){
      const c=g.center(next), own=g.center(here);
      goal=g.clear(me.x,me.y,c.x,c.y,g.t+s*.15)||dist(me,own)<.22*s?c:own;
    }
  }
  if((o.crates||[]).length&&near>s*1.1){
    let loot=null,cost=99;
    for(const c of o.crates) {
      const rank=c.equip==='shield'||c.weapon==='laser'||c.weapon==='death_ray'?2.2:c.weapon==='frag'||c.equip==='el_toro'?1.15:0;
      const d=metric(c)-rank;
      if(rank&&d<cost&&d<metric(target)*.8){loot=c;cost=d;}
    }
    if(loot){
      const n=g.route(here,g.cell(loot.x,loot.y))[1]; const own=g.center(here);
      goal=n<0||g.clear(me.x,me.y,loot.x,loot.y,g.t+s*.13)?loot:(dist(me,own)<.23*s?g.center(n):own);
    }
  }
  let a=steer(me,goal.x,goal.y,s*.07), thought=goal!==target&&o.crates?.includes(goal)?'抢箱':view?'接敌':'绕墙', speak='';
  const lead=projected(target,dist(me,target)/s*5);
  const dx=lead.x-me.x,dy=lead.y-me.y;
  const da=norm(bearing(dx,dy)-me.angle);
  const weapon=me.weapon||'bullet';

  if(me.my_rc_missile){
    const m=me.my_rc_missile, diff=norm(bearing(target.x-m.x,target.y-m.y)-m.angle);
    a=diff<-7?L:diff>7?R:0; thought='控弹';
  }else if(weapon==='death_ray'){
    if(!me.control_locked&&Math.abs(da)<14&&near<s*8&&!allies.some(t=>dist(t,me)<near+s&&Math.abs(norm(bearing(t.x-me.x,t.y-me.y)-me.angle))<16)){
      a=me.trigger_latched?0:S;thought='蓄死光';
    }else if(!me.control_locked&&near<s*8){a=da<-5?L:da>5?R:0;thought='瞄死光'}
  }else if(weapon==='frag'&&me.my_frag){
    const d=dist(target,me.my_frag), self=dist(me,me.my_frag);
    if(me.my_frag.can_detonate&&d<s*.75&&self>d+s*.55&&!allies.some(t=>dist(t,me.my_frag)<s*.9)&&!me.trigger_latched){a|=S;thought='引爆'}
  }else if(weapon==='mine'){
    if(!me.trigger_latched&&near>1.7*s&&near<5*s&&g.clear(me.x,me.y,me.x+sin(me.angle)*s*.65,me.y+cos(me.angle)*s*.65,g.t+.2*s)&&o.tick-sinceFire>28){
      a=F|S;thought='布雷';
    }
  }else if(weapon==='gatling'){
    if(near<s*5&&Math.abs(da)<37&&g.clear(me.x,me.y,target.x,target.y,g.t)&&!allies.some(t=>dist(t,me)<near&&Math.abs(norm(bearing(t.x-me.x,t.y-me.y)-me.angle))<22)&&(me.gatling?.shots_left??1)>0){a=(a&(L|R))|S;thought='压制';}
  }else if(weapon!=='bullet'){
    if(!me.trigger_latched&&near<s*7&&Math.abs(da)<9&&g.clear(me.x,me.y,target.x,target.y,g.t)&&!allies.some(t=>dist(t,me)<near&&Math.abs(norm(bearing(t.x-me.x,t.y-me.y)-me.angle))<18)){a=S;thought='发道具';}
  }else if(me.equipment?.kind==='el_toro'){
    if(!me.trigger_latched&&view&&near<s*2.4&&Math.abs(da)<11&&!allies.some(t=>dist(t,me)<near+s&&Math.abs(norm(bearing(t.x-me.x,t.y-me.y)-me.angle))<20)){a=S;thought='冲锋';}
  }else if((me.live_bullets??0)<(me.max_bullets??5)&&o.tick-sinceFire>=3&&near<s*6&&(Math.abs(da)<50||(o.tick%3===0&&near<s*3))){
    const q=shotDirection(me,foes,allies,raw,goal);
    if(q){a=q.bits|(Math.abs(q.j)<=1?S:0);thought=Math.abs(q.j)>1?'找射角':q.ric?'借墙开火':'开火';}
  }
  if(o.tick-sinceFire<2&&weapon==='bullet')a&=~F;
  [a,thought]=defense(o,me,idx,a,goal,allies,raw,thought);
  if(a&S)sinceFire=o.tick;
  if(allies.length&&(o.tick===0||(a&S)&&o.tick-lastSay>35)){
    speak=o.tick===0?'我去接敌':'我在开火，注意弹道';lastSay=o.tick;
  }
  lastX=me.x;lastY=me.y;
  return reply(o,a,thought,speak);
}
const rl=readline.createInterface({input:process.stdin,crlfDelay:Infinity});
rl.on('line',raw=>{
  const o=JSON.parse(raw);
  if(o.type==='tick')process.stdout.write(JSON.stringify(decide(o,raw))+'\n');
  if(o.type==='end')rl.close();
});
