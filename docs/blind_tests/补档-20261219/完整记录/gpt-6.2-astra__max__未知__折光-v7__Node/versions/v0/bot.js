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
function decide(o,raw){
  const idx=o.tanks.findIndex(t=>t.id===o.my_id);
  if(idx<0)return reply(o,0,'待命');
  const me={...o.tanks[idx],...o.me};
  if(!g||o.round!==lastRound||(o.tick===0&&tick0!==0)){
    g=grid(o.maze);lastRound=o.round;sinceFire=-500;lastSay=-500;lastBits=0;enemyVel.clear();lastX=me.x;lastY=me.y;
  }
  tick0=o.tick;
  if(!me.alive)return reply(o,0,'观战');
  const other=o.tanks.filter(t=>t.alive&&t.id!==me.id);
  const foes=other.filter(t=>me.team==null||t.team!==me.team), allies=other.filter(t=>me.team!=null&&t.team===me.team);
  const s=g.s, here=g.cell(me.x,me.y);
  function metric(t){return dist(t,me)/s+g.route(here,g.cell(t.x,t.y))[0]*.8;}
  foes.sort((a,b)=>metric(a)-metric(b));
  const target=foes[0];
  if(!target||o.phase==='aftermath')return reply(o,0,'守残局');
  let goal=target;
  const view=g.clear(me.x,me.y,target.x,target.y,g.t+0.11*s), near=dist(me,target);
  if(!view){
    const ti=g.cell(target.x,target.y), next=g.route(here,ti)[1];
    if(next>=0){
      const c=g.center(next), own=g.center(here);
      goal=g.clear(me.x,me.y,c.x,c.y,g.t+s*.15)||dist(me,own)<.22*s?c:own;
    }
  }
  let a=steer(me,goal.x,goal.y,s*.07), thought=view?'接敌':'绕墙', speak='';
  const dx=target.x-me.x,dy=target.y-me.y;
  const da=norm(bearing(dx,dy)-me.angle);
  const weapon=me.weapon||'bullet';
  function shot(n){const ux=sin(me.angle),uy=cos(me.angle);sim.load_obs(raw);return sim.trace_bullet_hit(me.x+ux*.28125*s,me.y+uy*.28125*s,ux*.09*s,uy*.09*s,me.id,n);}
  const friend=t=>allies.some(q=>q.id===t);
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
  }else if((me.live_bullets??0)<(me.max_bullets??5)&&o.tick-sinceFire>=3&&near<s*7&&(Math.abs(da)<23||(o.tick%3===0&&near<s*2.7))){
    const tr=shot(38);
    if(tr.hit_tank!=null&&tr.hit_tank!==me.id&&!friend(tr.hit_tank)&&foes.some(t=>t.id===tr.hit_tank)){
      a=S;thought=tr.bounces?'反弹射击':'开火';
    }else if(tr.hit_tank==null&&view&&near<s*2.2&&Math.abs(da)<10&&(me.live_bullets??0)<2){a=S;thought='试探射击';}
  }
  if(a&S)sinceFire=o.tick;
  if(o.tick-sinceFire<=2)a&=~F;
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
