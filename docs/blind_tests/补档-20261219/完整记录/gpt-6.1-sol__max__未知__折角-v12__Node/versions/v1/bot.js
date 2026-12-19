'use strict';
const readline=require('node:readline');
const {SimClient}=require('./sim_client.js');
const sim=new SimClient(); sim.rules();
const R=Math.PI/180, F=1,B=2,L=4,T=8,S=16;
const wrap=a=>((a+540)%360)-180;
const ang=(x,y)=>Math.atan2(x,-y)/R;
const dist=(a,b)=>Math.hypot(a.x-b.x,a.y-b.y);
let maze, lastRound=-1, lastShot=-99, prevFire=false, vars;
const versions={base:0};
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
  if(say)r.say=say; prevFire=r.fire; return r;
}
function trace(me,a,steps){
 const dx=Math.sin(a*R),dy=-Math.cos(a*R),s=maze.s,sp=s*.09;
 return sim.trace_bullet_hit(me.x+dx*s*.28125,me.y+dy*s*.28125,dx*sp,dy*sp,me.id,steps,250);
}
function decide(o,line){
  if(o.round!==lastRound||o.tick===0||!maze){maze=graph(o.maze);lastRound=o.round;lastShot=-99;prevFire=false;vars={fragAt:-99};}
  const tank=o.tanks.find(t=>t.id===o.my_id), me={...tank,...o.me}; 
  if(!me.alive)return done(o,0,'');
  for(const e of o.events)if(e.owner===me.id&&e.kind==='weapon_fired'){if(e.weapon==='bullet')lastShot=o.tick; if(e.weapon==='frag')vars.fragAt=o.tick;}
  const enemies=o.tanks.filter(t=>t.alive&&t.id!==me.id&&(me.team==null||t.team!==me.team));
  const friends=o.tanks.filter(t=>t.alive&&t.id!==me.id&&me.team!=null&&t.team===me.team);
  const s=maze.s, at=maze.index(me.x,me.y);
  if(!enemies.length)return done(o,0,'稳住');
  const rank=q=>(maze.routes[at].ds[maze.index(q.x,q.y)]*.80+relative(me,q,s)*.65);
  enemies.sort((a,b)=>rank(a)-rank(b)); const e=enemies[0]; const close=dist(me,e)/s;
  let goal=waypoint(me,e), pick=false;
  if(!me.control_locked&&me.weapon==='bullet'&&close>1.05&&o.crates.length){
    let c=o.crates.filter(t=>!me.equipment||!t.equip).sort((a,b)=>rank(a)-rank(b))[0];
    if(c&&rank(c)<Math.min(4,rank(e)*.70)){goal=waypoint(me,c);pick=true;}
  }
  let k=absoluteSteer(me,goal), note=pick?'找道具':'绕墙';
  const aim=ang(e.x-me.x,e.y-me.y), aligned=Math.abs(wrap(aim-me.angle)), los=open(me,e), decent=los&&close<3.0;
  const afe=me.weapon==='death_ray', lock=me.control_locked, toro=me.equipment?.kind==='el_toro';
  const teamLine=(a,range)=>friends.some(f=>{
    const d=dist(me,f)/s; return d<range&&d*Math.abs(Math.sin(wrap(ang(f.x-me.x,f.y-me.y)-a)*R))<.31&&Math.abs(wrap(ang(f.x-me.x,f.y-me.y)-a))<70;
  });
  if(o.tick===0){
    sim.load_obs(line);
    trace(me,me.angle,16);
  }
  if(lock&&me.my_rc_missile){
    const p=me.my_rc_missile, a=ang(e.x-p.x,e.y-p.y),diff=wrap(a-p.angle);
    return done(o,diff<-13?L:diff>13?T:0,'牵导弹');
  } else if(lock) return done(o,0,'蓄力');
  if((decent&&!pick)||(afe&&close<4)) {
    k=aligned>5?(wrap(aim-me.angle)<0?L:T):0;
    if(close>1.6&&aligned<22&&!afe)k|=F;
    if(close<.62&&aligned<60)k|=B;
    note='盯目标';
  }
  if(toro&&!prevFire&&los&&close<2.15&&aligned<15&&!teamLine(me.angle,2.3)){
    k=(k&12)|S; note='牛冲锋';
  } else if(me.weapon==='bullet'&&!toro&&me.live_bullets<me.max_bullets&&!pick&&(decent||o.tick%3===0)){
    sim.load_obs(line);
    const a=me.angle+((k&L)?-10:(k&T)?10:0);
    let tr=trace(me,a,decent?38:34);
    if(tr.hit_tank!=null&&enemies.some(e=>e.id===tr.hit_tank)&&!tr.hit_shield){
      k=(k&12)|S; note=tr.bounces?'借墙打':'直瞄';
    }
  } else if(me.weapon==='frag'){
    if(me.my_frag){
      const d=dist(me,my(me));
      if(!me.trigger_latched&&me.my_frag.can_detonate&&d>s*.9&&enemies.some(t=>dist(t,me.my_frag)<s*.60)&&friends.every(t=>dist(t,me.my_frag)>s*.9)){
        k|=S;note='爆破片';
      }
    } else if(!prevFire&&decent&&aligned<13&&!teamLine(me.angle,close+.2)){
      k=(k&12)|S;note='打破片';
    }
  } else if(me.weapon==='gatling'){
    if((decent&&aligned<20&&!teamLine(me.angle,close+.3))||me.gatling?.active&&me.gatling?.shots_left>0&&!teamLine(me.angle,2.5)){
      k=(k&12)|S; if(me.gatling?.active&&close<1.2) k|=B; note='扫连发';
    }
  } else if(me.weapon==='death_ray'){
    if(!prevFire&&aligned<12&&close<4&&!teamLine(me.angle,close+.5)){k=(k&12)|S;note='死光蓄力';}
  } else if(me.weapon==='laser'||me.weapon==='remote'||me.weapon==='homing'){
    if(!prevFire&&decent&&aligned<13&&!teamLine(me.angle,close+.45)){k=(k&12)|S;note='发道具';}
  } else if(me.weapon==='mine'&&!prevFire&&(k&F)&&close<2.5&&friends.every(f=>dist(f,me)>s*.85)&&o.tick%18===0){
    k|=S;note='放地雷';
  }
  if(me.weapon==='bullet'&&(o.tick-lastShot<=1||k&S))k&=~F;
  const say=friends.length?(o.tick===0?'我走迷宫通道':o.tick%43===0?(pick?'附近有箱，过去拿':k&S?'我在开火，小心弹道':null):null):null;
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
