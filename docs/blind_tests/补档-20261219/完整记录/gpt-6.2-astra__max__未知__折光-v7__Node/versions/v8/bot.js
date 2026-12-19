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
let loaded=false, dodgePlan=[];
function load(raw){if(loaded)return true;sim.load_obs(raw);loaded=true;return true;}
function probe(o,ps,watch,other=null){
  const n=o.tanks.length, h=ps[0].length, ix=o.tanks.findIndex(t=>t.id===o.my_id), data=new Uint8Array(n*h*ps.length);
  for(let j=0;j<ps.length;j++)for(let i=0;i<h;i++){
    const off=(j*h+i)*n; data[off+ix]=ps[j][i]&31;
    if(other&&other.idx!==ix&&i<other.forTicks)data[off+other.idx]=other.keys[i%other.keys.length];
  }
  sim._with(data,(ptr,len)=>sim.e.sim_probe(ptr,len,n,h,watch));
  const out=sim._out();
  if(!out.ok)throw new Error('probe failed: '+JSON.stringify(out));
  return out.results;
}
function decodeOther(o,me,s){
  let q=null;
  for(const p of o.projectiles||[]){
    if(p.owner===me.id||p.kind!=='remote'||dist(p,me)>.96*s)continue;
    if(me.team!=null&&o.tanks.some(t=>t.id===p.owner&&t.team===me.team))continue;
    const idx=o.tanks.findIndex(t=>t.id===p.owner&&t.alive);if(idx<0)continue;
    const err=norm(bearing(me.x-p.x,me.y-p.y)-p.angle);
    if(Math.abs(err)>8)q={idx,keys:[err>0?R:L],forTicks:Math.min(6,Math.ceil(Math.abs(err)/15))};
  }
  return q;
}
function seq(h,a,n,b,c=b,k=h){
  return Array.from({length:h},(_,i)=>i<n?a:i<k?b:c);
}
function defensiveScore(r,h,me,allies){
  let av=0;
  if(r.hit_tick!=null)av-=120+(h+1-r.hit_tick)*6;
  for(const hit of r.hits||[]){
    if(hit.victim===me.id)continue;
    if(allies.some(t=>t.id===hit.victim)&&hit.owner===me.id)av-=70;
    else if(hit.owner===me.id)av+=2.0;
  }
  return av;
}
function defense(o,me,idx,want,goal,allies,raw,thought){
  const s=g.s, p=o.projectiles||[], end=thought==='守残局';
  const distance=(end?2.68:1.82)*s, remote=decodeOther(o,me,s)||(!end?threatShot(o,me):null);
  const danger=(o.bullets||[]).some(t=>dist(t,me)<distance)
    ||p.some(t=>(t.kind!=='fragment'||t.armed)&&dist(t,me)<distance*(t.kind==='fragment'?1.12:1))
    ||(o.lasers||[]).some(l=>l.owner!==me.id)
    ||(o.death_rays||[]).some(l=>l.owner!==me.id)
    ||(o.mines||[]).some(l=>dist(l,me)<1.08*s&&(l.armed||l.countdown!=null))
    ||!!(want&S)||!!remote;
  if(!danger||me.control_locked){dodgePlan=[];return [want,thought];}
  const begin=performance.now(), once=!!(want&S);
  const light=(o.bullets?.length||0)+(o.projectiles?.length||0)<28;
  const h=end?(o.tanks.length>=5&&!light?17:23):freeForAll(o)?(light?17:12):o.tanks.length>4?12:15;
  const mov=want&3, turn=want&12, sp=me.weapon==='gatling';
  const prefer=Array.from({length:h},(_,i)=>i===0?want:i<3?(want&15|(sp?want&S:0)):(mov|(sp?want&S:0)));
  const primary=[prefer];
  let cont=null;
  if(dodgePlan.length) {
    cont=[...dodgePlan.slice(0,h)];
    while(cont.length<h)cont.push(0);
    primary.push(cont);
  }
  load(raw);
  const primaryResults=probe(o,primary,me.id);
  const val=primaryResults.map(r=>defensiveScore(r,h,me,allies));
  let rr=remote&&val[0]>-30?probe(o,primary,me.id,remote):null;
  function value(q,r=null){const base=defensiveScore(q,h,me,allies);if(!r)return base;const risk=defensiveScore(r,h,me,allies);const w=remote?.forecast?(remote.laser?.52:.34):.65;return Math.min(base,base*(1-w)+risk*w)}
  if(rr)for(let i=0;i<val.length;i++)val[i]=value(primaryResults[i],rr[i]);
  if(val[0]>=0&&(!cont||val[0]>=val[1]+.01)){
    dodgePlan=[];return [want,thought];
  }
  if(cont&&val[1]>=0){
    const frame=dodgePlan.shift();return [frame,'避弹'];
  }
  const opts=[];
  function push(p,label,importance=.0){
    if(!opts.some(q=>q.p.every((a,i)=>a===p[i])))opts.push({p,label,importance});
  }
  if(once){
    if(me.weapon==='bullet'){
      const aim=want&(L|R|S);
      push(seq(h,aim,1,B),'后撤开火',.3);
      push(seq(h,aim|B,1,B),'后撤开火',.42);
      push(seq(h,aim,1,L|B,B,6),'后撤开火',.2);
      push(seq(h,aim,1,R|B,B,6),'后撤开火',.2);
    }else{
      push(seq(h,want|B,1,B),'让线开火',.25);
      push(seq(h,want,1,0),'停稳开火',.28);
    }
  }
  for(const k of keys9){
    push(seq(h,k,k&12?3:h,k&3),'避弹');
  }
  for(const tr of [L,R])for(const drive of [F,B]){ 
    push(seq(h,tr,4,drive),'先转再躲',.16);
    if(end||o.tanks.length<=4||freeForAll(o)&&performance.now()-begin<3.5){
      push(seq(h,tr,7,drive),'先转再躲',.05);
      push(seq(h,tr|drive,7,drive),'持续绕弹',.25);
    }
  }
  const finish=probe(o,opts.map(z=>z.p),me.id);
  let others=null;
  if(remote&&(o.tanks.length<=4||performance.now()-begin<2.4))others=probe(o,opts.map(z=>z.p),me.id,remote);
  const gd=dist(me,goal), bearingGoal=gd>1e-5?bearing(goal.x-me.x,goal.y-me.y):me.angle;
  const oldErr=norm(bearingGoal-me.angle);
  let winner={p:prefer,label:thought,importance:0}, best=val[0]+.7;
  if(cont&&val[1]+.55>best){winner={p:cont,label:'避弹',importance:.3};best=val[1]+.55;}
  for(let i=0;i<opts.length;i++){
    const q=opts[i], k=q.p[0], dTurn=k&L?-1:k&R?1:0, drive=k&F?.08:k&B?-.05:0;
    let v=value(finish[i],others?.[i])+q.importance;
    if(!end){
      const err=norm(oldErr-10*dTurn);v+=(Math.abs(oldErr)-Math.abs(err))*.034+Math.cos(err*D)*drive*5.5;
      if((k&15)===(lastBits&15))v+=.10;
    } else {
      v-=k===0?.01:.16;
      const center=g.center(g.cell(me.x,me.y));
      const px=me.x+s*drive*2*sin(me.angle+dTurn*10),py=me.y+s*drive*2*cos(me.angle+dTurn*10);
      v+=(dist(me,center)-Math.hypot(px-center.x,py-center.y))/s*.7;
    }
    if(k&S) v+=.55;
    if(v>best){best=v;winner=q;}
  }
  if(winner.p!==prefer)dodgePlan=winner.p.slice(1,Math.min(10,h));
  else dodgePlan=[];
  return [winner.p[0],winner.label];
}
function laser(o,me,foes,allies,raw,currentPlan){
  if(me.trigger_latched||me.control_locked||me.live_bullets===null)return null;
  const s=g.s, d=Math.min(...foes.map(t=>dist(t,me)));
  if(d>s*10||(o.tanks.length>4&&d>s*2.8))return null;
  if(d>s*3.4&&o.tick%3!==0)return null;
  const h=11, p=[];
  for(const [tr,n] of [[0,0],[L,1],[R,1],[L,2],[R,2],[L,3],[R,3]]){
    if(n>1&&d>s*4.5)continue;
    const k=Math.max(0,n-1), a=seq(h,tr,k,tr|S,0,k+1);
    p.push([a,tr,n,false]);
    if(n<=1&&d<s*3.8&&o.tanks.length<5)p.push([seq(h,tr|F,0,tr|F|S,0,1),tr,n,true]);
  }
  load(raw);const r=probe(o,p.map(e=>e[0]),me.id);
  let q=null;
  const cand=foes.filter(t=>g.clear(me.x,me.y,t.x,t.y,g.t));
  for(let i=0;i<r.length;i++){
    const item=r[i];if(item.hit_tick!=null&&item.hit_by===me.id)continue;
    if(item.hits.some(z=>z.owner===me.id&&allies.some(t=>z.victim===t.id)))continue;
    const kill=item.hits.filter(z=>z.owner===me.id&&foes.some(t=>z.victim===t.id));
    if(!kill.length)continue;
    const [a,tr,n,move]=p[i];
    const v=kill.length*10-kill[0].tick*.55-Math.max(n-1,0)*1.4-(move?.2:0);
    if(!q||v>q.v)q={b:a[0],v};
  }
  if(q)return q.b;
  if(cand.length){
    cand.sort((a,b)=>dist(a,me)-dist(b,me));
    const t=cand[0], predicted=projected(t,Math.max(1,dist(me,t)/s*.73)), u=norm(bearing(predicted.x-me.x,predicted.y-me.y)-me.angle);
    if(Math.abs(u)>5&&dist(t,me)<s*4.5)return u>0?R:L;
  }
  return null;
}


// Short deterministic wall-ray forecast for ranking, not settlement. The SDK
// then vetoes imminent self/ally hits on the actual controls.
function ray(x,y,a,len,lim=10,stop=false){
  const out=[], box=g.ws, p=g.t, eps=.000025*g.s;
  let vx=sin(a),vy=cos(a), walked=0;
  for(let j=0;j<=lim&&len>eps;j++){
    let time=len, h=0;
    const ex=x+vx*len,ey=y+vy*len;
    const lo=Math.min(x,ex),hi=Math.max(x,ex),lw=Math.min(y,ey),hh=Math.max(y,ey);
    for(const q of box) {
      if(q[0]-p>hi||q[2]+p<lo||q[1]-p>hh||q[3]+p<lw)continue;
      if(Math.abs(vx)>1e-7) {
        const t=((vx>0?q[0]-p:q[2]+p)-x)/vx, yy=y+vy*t;
        if(t>=-eps&&t<=time+eps&&yy>=q[1]-p-eps&&yy<=q[3]+p+eps) {
          if(t<time-eps){time=Math.max(0,t);h=1}else h|=1;
        }
      }
      if(Math.abs(vy)>1e-7) {
        const t=((vy>0?q[1]-p:q[3]+p)-y)/vy, xx=x+vx*t;
        if(t>=-eps&&t<=time+eps&&xx>=q[0]-p-eps&&xx<=q[2]+p+eps) {
          if(t<time-eps){time=Math.max(0,t);h=2}else h|=2;
        }
      }
    }
    out.push({x,y,vx,vy,lo:walked,len:time});
    if(!h||stop)break;
    x+=vx*time;y+=vy*time;
    if(h&1)vx=-vx;
    if(h&2)vy=-vy;
    x+=vx*eps;y+=vy*eps;
    walked+=time+eps;len-=time+eps;
  }
  return out;
}
function gap(t,seg,speed,start=0,projection=1){
  let a=(t.x-seg.x)*seg.vx+(t.y-seg.y)*seg.vy;
  const k=Math.max(0,Math.min(seg.len,a));
  const p=projection?projected(t,(start+(seg.lo+k)/speed)*projection):t;
  a=Math.max(0,Math.min(seg.len,(p.x-seg.x)*seg.vx+(p.y-seg.y)*seg.vy));
  return [Math.hypot(p.x-seg.x-seg.vx*a,p.y-seg.y-seg.vy*a),seg.lo+a];
}
function aimShell(me,foes,allies,weapon){
  const s=g.s, speed=.09*s, d=Math.min(...foes.map(t=>dist(t,me)));
  const frag=weapon==='frag', remote=weapon==='remote', hom=weapon==='homing';
  const maxBounces=remote?2:4;
  let best=null;
  for(let j=-3;j<=3;j++){
    const a=me.angle+j*10,x=me.x+sin(a)*s*.28,y=me.y+cos(a)*s*.28;
    if(!g.clear(me.x,me.y,x,y,g.t-.003*s))continue;
    const segs=ray(x,y,a,(frag?4.1:hom?3.8:3.0)*s,maxBounces);
    if(!segs.length||segs[0].len<s*.12)continue;
    let value=-20;
    for(let n=0;n<segs.length;n++){
      const k=segs[n];
      for(const t of foes){
        const [off,at]=gap(t,k,speed,Math.abs(j));
        const nx=k.x+k.vx*(at-k.lo), ny=k.y+k.vy*(at-k.lo);
        const sep=Math.hypot(nx-me.x,ny-me.y)/s;
        if(off>=s*(frag?.52:.23)||at<.035*s)continue;
        const friend=allies.some(b=>{const [w,travel]=gap(b,k,speed,Math.abs(j));return w<s*(frag?.68:.27)&&travel<at+(frag?.9:.06)*s});
        if(friend)continue;
        if(frag&&sep<1.16&&g.clear(me.x,me.y,nx,ny,g.t))continue;
        const incoming=t.weapon==='death_ray'&&t.control_locked?0:1;
        const sc=7.0-(frag?3.5:7.0)*off/s-.72*at/s-.42*n-.48*Math.abs(j)+.10*incoming;
        value=Math.max(value,sc);
      }
    }
    if(!best||value>best.value)best={j,value};
  }
  return best&&best.value>(d<s*2.5?2.6:3.1)?best:null;
}
function remoteControl(o,me,foes,allies){
  if(!foes.length)return 0;
  const current=me.my_rc_missile, s=g.s, mcell=g.cell(current.x,current.y);
  const active=foes.map(t=>{
    const toward=projected(t,5), here=g.cell(toward.x,toward.y), [d,next]=g.route(mcell,here);
    const mid=g.clear(current.x,current.y,toward.x,toward.y,g.t+.03*s)||next<0?toward:g.center(next);
    return {t,d,mid,x:toward.x,y:toward.y};
  });
  active.sort((a,b)=>(a.d*.73+dist(current,a.t)/s)-(b.d*.73+dist(current,b.t)/s));
  const victim=active[0], gdir=bearing(victim.mid.x-current.x,victim.mid.y-current.y);
  const nx=me.x-current.x,ny=me.y-current.y;
  let best=0,bv=-1e6;
  for(const [cmd,turn] of [[0,0],[L,-15],[R,15]]){
    const a=current.angle+turn, v=ray(current.x,current.y,a,.41*s,1);
    const distNext=Math.hypot(current.x+sin(a)*.09*s-victim.mid.x,current.y+cos(a)*.09*s-victim.mid.y);
    let score=-Math.abs(norm(gdir-a))*.021-distNext/s;
    if(v[0]?.len<.14*s)score-=1.55;
    for(const p of [me,...allies]){
      const ux=sin(a),uy=cos(a),dx=p.x-current.x,dy=p.y-current.y;
      const steps=(dx*ux+dy*uy)/s, off=Math.abs(dx*uy-dy*ux)/s;
      if(steps>.01&&steps<.51&&off<.28&&!victim.t.control_locked)score-=2.3;
    }
    if(score>bv){best=cmd;bv=score;}
  }
  return best;
}
let knownMines=[], mineToday=null, mineStamp=-220;
function collectMines(o,me){
  const s=g.s;
  for(const m of o.mines||[]){
    if(!m.settled||m.opacity<=0)continue;
    const m0=knownMines.find(t=>dist(t,m)<.09*s);
    if(!m0)knownMines.push({x:m.x,y:m.y,owner:m.owner,tick:o.tick});
    else m0.tick=o.tick;
  }
  if(knownMines.length){
    for(const e of o.events||[])if(e.kind==='detonated'&&e.weapon==='mine')knownMines=knownMines.filter(t=>Math.hypot(t.x-e.x,t.y-e.y)>.25*s);
    if(knownMines.length>23)knownMines=knownMines.slice(-23);
  }
  if(o.tick%9===0)knownMines=knownMines.filter(t=>o.tick-t.tick<520);
}
function mineCaution(o,me,a,goal){
  if(!knownMines.length||!(a&(F|B)))return a;
  const s=g.s, turn=a&L?-10:a&R?10:0, ar=me.angle+turn, drive=a&F?.08:-.05;
  const nx=me.x+drive*3.2*s*sin(ar),ny=me.y+drive*3.2*s*cos(ar);
  for(const q of knownMines){
    if(dist(me,q)>.73*s||!g.clear(me.x,me.y,q.x,q.y,g.t))continue;
    if(Math.hypot(nx-q.x,ny-q.y)<.43*s&&dist(me,q)>Math.hypot(nx-q.x,ny-q.y)+.045*s){
      for(const k of [-1,1]){
        const dx=sin(ar+k*28)*drive*s*3.2,dy=cos(ar+k*28)*drive*s*3.2;
        if(Math.hypot(me.x+dx-q.x,me.y+dy-q.y)<.35*s)continue;
        if(g.clear(me.x,me.y,me.x+dx,me.y+dy,g.t+.14*s))
          return (k>0?R:L)|(a&3);
      }
    }
  }
  return a;
}
function dashAway(me,q,prefer=0){
  const s=g.s, a=bearing(me.x-q.x,me.y-q.y);
  let choice=0,bv=-Infinity;
  for(const j of [0,40,-40,75,-75,120,-120]){
    const angle=a+j,x=me.x+sin(angle)*.65*s,y=me.y+cos(angle)*.65*s;
    const k=steer(me,x,y), v=Math.hypot(x-q.x,y-q.y)/s+(g.clear(me.x,me.y,x,y,g.t+.14*s)?1.65:0)-.021*Math.abs(j)+(k===prefer?.2:0);
    if(v>bv){choice=k;bv=v;}
  }
  return choice;
}
function pathGoal(me,t,pad=.12){
  if(g.clear(me.x,me.y,t.x,t.y,g.t+pad*g.s))return t;
  const i=g.cell(me.x,me.y), next=g.route(i,g.cell(t.x,t.y))[1], own=g.center(i);
  if(next<0)return t;
  const c=g.center(next);
  return g.clear(me.x,me.y,c.x,c.y,g.t+.14*g.s)||dist(me,own)<.22*g.s?c:own;
}
function driveSpecial(o,raw,me,foes,allies,target,goal,a,thought){
  const s=g.s, near=dist(me,target), weapon=me.weapon||'bullet';
  const p=projected(target,Math.max(2,Math.min(10,near/s*7)));
  const da=norm(bearing(p.x-me.x,p.y-me.y)-me.angle);
  const face=(err)=>err<-5?L:err>5?R:0;
  const friendlyAhead=(radius,r)=>
    allies.some(t=>{const b=projected(t,4), dx=b.x-me.x,dy=b.y-me.y,u=sin(me.angle),v=cos(me.angle), n=dx*u+dy*v; return n>-.08*s&&n<r&&Math.abs(dx*v-dy*u)<radius&&g.clear(me.x,me.y,b.x,b.y,g.t);});
  function specialDefault(){return [a,thought];}
  if(me.my_rc_missile)return [remoteControl(o,me,foes,allies),'导弹绕路'];
  if(weapon==='laser'){
    if(near<s*9){
      const b=laser(o,me,foes,allies,raw,a);
      if(b!=null)return [b,b&S?'折射激光':'瞄激光'];
    }
    return specialDefault();
  }
  if(weapon==='death_ray'){
    if(me.control_locked)return [0,me.my_death_ray?.phase==='firing'?'死光扫线':'蓄死光'];
    const f=projected(target,14), rayAim=norm(bearing(f.x-me.x,f.y-me.y)-me.angle);
    if(near<s*11){
      if(!me.trigger_latched&&Math.abs(rayAim)<(near<s*2?10:7)&&!friendlyAhead(.40*s,near+.7*s))
        return [S,'蓄死光'];
      return [face(rayAim),'隔墙瞄准'];
    }
    return specialDefault();
  }
  if(weapon==='mine'){
    const run=a&F, ar=me.angle+(a&8?10:a&4?-10:0);
    const clear=g.clear(me.x,me.y,me.x+sin(ar)*s*.70,me.y+cos(ar)*s*.70,g.t+s*.145);
    const enough=!mineToday||dist(me,mineToday)>.68*s;
    const safeAll=allies.every(t=>dist(me,t)>s*.75);
    if(!me.trigger_latched&&enough&&run&&clear&&o.tick-mineStamp>=11&&safeAll){
      return [a|S,'行进布雷'];
    }
    if(!run&&enough&&clear&&near>1.1*s&&o.tick-mineStamp>=11&&safeAll&&!me.trigger_latched&&Math.abs(da)<70)return [F|S,'行进布雷'];
    return specialDefault();
  }
  if(weapon==='gatling'){
    const g0=me.gatling||{}, front=g.clear(me.x,me.y,me.x+sin(me.angle)*s*.55,me.y+cos(me.angle)*s*.55,g.t);
    const line=g.clear(me.x,me.y,target.x,target.y,g.t), goalErr=norm(bearing(goal.x-me.x,goal.y-me.y)-me.angle);
    if(g0.shots_left===0)return [a,'炮管冷却'];
    if(g0.spinning||g0.active){
      const aim=Math.abs(da)<60&&front?face(da):face(goalErr);
      const close=near<s*1.55&&g.clear(me.x,me.y,me.x-sin(me.angle)*.45*s,me.y-cos(me.angle)*.45*s,g.t+.14*s);
      return [aim|(close?B:0)|(front&&!friendlyAhead(.25*s,near+s*.1)?S:0),'连射压制'];
    }
    if(near<s*4.9&&front&&!friendlyAhead(.32*s,near+.1*s)&&(line&&Math.abs(da)<43||near<s*3.3&&Math.abs(goalErr)<25))
      return [S|face(line?da:goalErr),'预热机枪'];
    return specialDefault();
  }
  if(weapon==='frag'&&me.my_frag){
    const z=me.my_frag, distSelf=dist(me,z), enemy=foes.find(b=>dist(z,b)<s*.84&&g.clear(z.x,z.y,b.x,b.y,g.t));
    const selfCover=!g.clear(z.x,z.y,me.x,me.y,g.t);
    const friend=allies.some(b=>dist(z,b)<1.41*s&&g.clear(z.x,z.y,b.x,b.y,g.t));
    if(z.can_detonate&&enemy&&(distSelf>s*1.45||selfCover)&&!friend&&!me.trigger_latched)return [a|S,'引爆破片'];
    if(enemy&&distSelf<1.38*s&&!selfCover)return [dashAway(me,z,a),'远离破片'];
    return specialDefault();
  }
  if(weapon==='homing'&&(o.projectiles||[]).some(z=>z.owner===me.id&&z.kind==='homing')){
    const z=o.projectiles.find(z=>z.owner===me.id&&z.kind==='homing');
    if(dist(z,me)<1.30*s&&(z.target===me.id||z.ticks_left<198))
      return [dashAway(me,z,a),'拉开追踪弹'];
    return specialDefault();
  }
  if(['frag','homing','remote'].includes(weapon)){
    if(!me.trigger_latched&&near<s*5.4&&(Math.abs(da)<75||o.tick%3===0)&&!(weapon==='remote'&&near<.64*s)){
      const aim=aimShell(me,foes,allies,weapon);
      if(aim){
        const tr=aim.j>0?R:aim.j<0?L:0;
        if(Math.abs(aim.j)<=1)return [tr|S,weapon==='frag'?'放破片弹':weapon==='homing'?'发追踪弹':'发遥控弹'];
        return [tr,'调发射角'];
      }
    }
    if(weapon==='homing'&&near>s*1.6&&near<s*6.0&&!me.trigger_latched&&!friendlyAhead(.30*s,near+.6*s)&&g.clear(me.x,me.y,me.x+sin(me.angle)*.92*s,me.y+cos(me.angle)*.92*s,g.t)&&
      Math.abs(norm(bearing(goal.x-me.x,goal.y-me.y)-me.angle))<12)
      return [S,'沿路投弹'];
    return specialDefault();
  }
  if(me.equipment?.kind==='el_toro'){
    if(me.equipment.phase!=='ready')return [face(da),me.equipment.phase==='running'?'冲撞':'冲锋蓄力'];
    const soon=projected(target,12), dif=norm(bearing(soon.x-me.x,soon.y-me.y)-me.angle);
    const open=g.clear(me.x,me.y,soon.x,soon.y,g.t+s*.18);
    if(open&&near<s*2.8&&Math.abs(dif)<13&&!me.trigger_latched&&!friendlyAhead(s*.39,Math.max(near+.45*s,2.45*s)))
      return [S,'冲锋蓄力'];
    if(open&&near<s*2.15&&Math.abs(dif)>6)return [face(dif)|(near>s*1.4?F:0),'对准冲锋'];
  }
  return specialDefault();
}


function motionGap(t,seg,speed,delay,factor){
  const u=enemyVel.get(t.id), s=g.s;
  if(!u||factor===0)return gap(t,seg,speed,delay,0);
  const clock=delay+seg.lo/speed, dt=seg.len/speed;
  let a=(t.x-seg.x)*seg.vx+(t.y-seg.y)*seg.vy;
  const vx=u.vx*factor,vy=u.vy*factor;
  const pvx=vx-seg.vx*speed,pvy=vy-seg.vy*speed;
  const px=t.x+vx*Math.min(8,clock)-seg.x,py=t.y+vy*Math.min(8,clock)-seg.y;
  let c=Math.max(0,Math.min(dt,-(px*pvx+py*pvy)/Math.max(.0001,pvx*pvx+pvy*pvy)));
  const est=projected(t,(clock+c)*factor);
  a=Math.max(0,Math.min(seg.len,(est.x-seg.x)*seg.vx+(est.y-seg.y)*seg.vy));
  return [Math.hypot(est.x-seg.x-seg.vx*a,est.y-seg.y-seg.vy*a),seg.lo+a];
}
function shotDynamic(me,foes,allies,raw,o,starter){
  const s=g.s, d=dist(me,foes[0]), n=o.tanks.length, speed=.09*s;
  if(d>s*3.0||n>=7&&d>s*2.0)return shotDirection(me,foes,allies,raw,starter);
  const snap=foes.slice(0,n>=5?2:3), use=n>=5?[0,-1,1]:[0,-1,1,-2,2];
  const output=[];
  for(const j of use){
    const a=me.angle+j*10,x=me.x+sin(a)*s*.28125,y=me.y+cos(a)*s*.28125;
    if(!g.clear(me.x,me.y,x,y,g.t-.01*s))continue;
    const delay=Math.max(1,Math.abs(j));
    const line=ray(x,y,a,s*(n>=5?2.6:3.55),n>=5?2:3);
    if(!line.length||line[0].len<s*.10)continue;
    let score=0, id=-1, ric=false;
    for(let z=0;z<line.length;z++){
      const seg=line[z];
      for(const target of snap) {
        const [dx,dd]=motionGap(target,seg,speed,delay,1.0);
        const [dn,ds]=motionGap(target,seg,speed,delay,.45);
        const up=enemyVel.get(target.id), fall=up?Math.hypot(up.vx,up.vy)/s:0;
        let weight=fall>.034?.67:.47;
        if(z>0)weight-=.07;
        const at=dx<dn?dd:ds;
        if(Math.min(dn,dx)>.245*s||at/s<.015)continue;
        if(z&&line.slice(1,z+1).some(k=>{
          const [nd,nt]=gap(me,k,speed,delay,0);return nd<.25*s&&nt<Math.min(at,.98*s);
        }))continue;
        const danger=allies.some(t=>line.slice(0,z+1).some((k,n)=>{
          const [fd,dp]=motionGap(t,k,speed,delay,.8), [fd0,dp0]=gap(t,k,speed,delay,0);
          if((fd<.26*s&&dp<=at+s*.03)||(fd0<.21*s&&dp0<=at+s*.09))return true;
          return (target.equipment?.kind==='shield')&&Math.min(fd,fd0)<s*.30;
        }));
        if(danger)continue;
        let g0=(Math.max(0,1-dx/(.27*s)))*weight+(Math.max(0,1-dn/(.27*s)))*(1-weight);
        const ammo=me.live_bullets||0;
        const old=(o.bullets||[]).some(q=>q.owner===me.id&&q.ticks_left>233&&Math.abs(norm(bearing(q.vx,q.vy)-a))<8&&Math.abs((q.x-x)*cos(a)-(q.y-y)*sin(a))<.22*s);
        let pts=7.4*g0-1.22*at/s-.64*z-.43*Math.abs(j)-(old&&ammo>1?.65:0);
        if(target.equipment?.kind==='shield'&&target.equipment.impacts_left>=1)pts-=.35;
        if(target.weapon==='laser'&&at<s*1.9)pts+=.16;
        if(pts>score){score=pts;id=target.id;ric=z>0;}
      }
    }
    if(score>1.55)output.push({j,score,id,ric,x,y,a});
  }
  output.sort((a,b)=>b.score-a.score);
  for(const q of output.slice(0,n>=5?2:3)){
    load(raw);
    const tr=sim.trace_bullet_hit(q.x,q.y,speed*sin(q.a),speed*cos(q.a),me.id,25);
    if(tr.hit_tank===me.id&&tr.ticks<=12)continue;
    if(allies.some(t=>t.id===tr.hit_tank))continue;
    if(tr.hit_tank===q.id)q.score+=.49;
    if(q.score>2.21)return {v:q.score,bits:q.j<0?L:q.j>0?R:0,j:q.j,id:q.id,ric:q.ric};
  }
  return shotDirection(me,foes,allies,raw,starter);
}
function threatShot(o,me){
  const s=g.s, tight=o.tanks.length>=5?1.17:1.67;
  let p=null;
  for(let i=0;i<o.tanks.length;i++){
    const t=o.tanks[i];if(!t.alive||t.id===me.id||t.team!=null&&t.team===me.team||t.control_locked)continue;
    const d=dist(t,me), laser=t.weapon==='laser';
    if(d>(laser?tight+.47:tight)*s||t.weapon!=='bullet'&&!laser||t.equipment?.kind==='el_toro'||t.live_bullets>=5)continue;
    const early=(o.bullets||[]).some(b=>b.owner===t.id&&b.ticks_left>=249);
    if(early&&!laser||!g.clear(t.x,t.y,me.x,me.y,g.t))continue;
    const err=norm(bearing(me.x-t.x,me.y-t.y)-t.angle);
    if(Math.abs(err)>(d<s*.8?26:14))continue;
    const tr=err>7?R:err<-7?L:0;
    if(!p||p.d>d)p={idx:i,keys:[tr|S],forTicks:1,d,forecast:true,laser};
  }
  return p;
}


function freeForAll(o){
  if(o.tanks.length<4)return false;
  const present=o.tanks.filter(t=>t.team!=null), n=new Set(present.map(t=>t.team)).size;
  return n===present.length;
}
function nearestHostileCell(o,me,foes,allies,ffa){
  if(foes.length<2)return foes[0];
  const s=g.s, myCell=g.cell(me.x,me.y);
  let ranked=foes.map(t=>{
    const arc=Math.abs(norm(bearing(me.x-t.x,me.y-t.y)-t.angle));
    const open=g.clear(me.x,me.y,t.x,t.y,g.t);
    const travel=dist(me,t)/s+g.route(myCell,g.cell(t.x,t.y))[0]*.72-(open?.52:0);
    let risk=0;
    if(ffa&&foes.length>=3){
      const group=foes.filter(z=>z!==t&&dist(z,t)<1.5*s&&g.clear(z.x,z.y,t.x,t.y,g.t)).length;
      risk+=group*.28;
      if(open&&arc>70)risk-=.36;
      if(t.control_locked&&t.weapon!=='death_ray')risk-=.26;
      if(t.equipment?.kind==='shield'&&t.equipment.impacts_left>0)risk+=.32;
    }
    if(allies.length>1&&!open&&dist(me,t)>s*1.2){
      const angle=bearing(t.x-me.x,t.y-me.y);
      risk+=allies.filter(z=>dist(z,me)<1.30*s&&dist(z,t)<dist(me,t)&&Math.abs(norm(angle-z.angle))<45).length*.51;
    }
    return [t,travel+risk];
  });
  ranked.sort((a,b)=>a[1]-b[1]);
  return ranked[0][0];
}
function safeRetreat(me,threat,bestGoal,foes,visible){
  const s=g.s, h=g.cell(me.x,me.y), own=g.center(h), away=bearing(me.x-threat.x,me.y-threat.y);
  let q=null,bv=-1000;
  const poses=g.ns[h].map(j=>g.center(j)).concat([own]);
  for(const j of [0,32,-32,63,-63,104,-104])poses.push({x:me.x+.65*s*sin(away+j),y:me.y+.65*s*cos(away+j)});
  for(const p of poses){
    const walk=dist(me,p);if(walk<s*.14||walk>s*1.58)continue;
    if(!g.clear(me.x,me.y,p.x,p.y,g.t+.13*s))continue;
    const c=g.cell(p.x,p.y), d=g.route(c,g.cell(threat.x,threat.y))[0];
    const cover=!g.clear(threat.x,threat.y,p.x,p.y,g.t+.006*s);
    const relative=norm(bearing(p.x-me.x,p.y-me.y)-me.angle), steerEase=Math.min(Math.abs(relative),Math.abs(norm(relative+180))+.17*90);
    let v=dist(threat,p)/s-(walk/s)*.15-steerEase*.028+Math.min(3,d)*.32+(cover?1.7:0)+g.ns[c].length*.20;
    if(visible) {
      const lead=[me.x+(p.x-me.x)*.48,me.y+(p.y-me.y)*.48];
      if(g.clear(threat.x,threat.y,lead[0],lead[1],g.t))v-=.65;
    }
    for(const t of foes){if(t!==threat&&dist(t,p)<s*.62)v-=.79;}
    if(v>bv){bv=v;q=p;}
  }
  return q||{x:me.x+sin(away)*s*.49,y:me.y+cos(away)*s*.49};
}
function severeHazard(o,me,foes){
  const s=g.s,q=[];
  for(const t of o.projectiles||[]){
    if(t.kind==='frag'&&t.owner!==me.id&&dist(t,me)<2.45*s){
      const p=ray(t.x,t.y,bearing(t.vx,t.vy),.54*s,2);
      if(!p.length)continue;
      let cand=t;
      for(const a of p){
        const k=Math.max(0,Math.min(a.len,(me.x-a.x)*a.vx+(me.y-a.y)*a.vy));
        const z={x:a.x+a.vx*k,y:a.y+a.vy*k};
        if(dist(me,z)<dist(me,cand)&&g.clear(me.x,me.y,z.x,z.y,g.t))cand=z;
      }
      const dd=dist(cand,me);
      if(dd<1.52*s&&g.clear(me.x,me.y,cand.x,cand.y,g.t))q.push({point:cand,label:'远离爆点',danger:2.61-dd/s});
    }
    if(t.kind==='homing'&&t.locked&&t.target===me.id&&dist(t,me)<2.68*s){
      const [d]=g.route(g.cell(t.x,t.y),g.cell(me.x,me.y));
      if(d<=3)q.push({point:t,label:'甩开追踪',danger:2.41-dist(t,me)/s*.46});
    }
  }
  for(const m of o.mines||[]){
    if(m.armed&&dist(m,me)<1.27*s&&g.clear(me.x,me.y,m.x,m.y,g.t))
      q.push({point:m,label:'离开地雷',danger:2.3-dist(m,me)/s});
  }
  for(const z of o.death_rays||[]){
    if(z.owner===me.id||z.phase==='firing'||!z.origin)continue;
    const px=z.origin[0],py=z.origin[1],dx=me.x-px,dy=me.y-py,u=sin(z.angle),v=cos(z.angle);
    const a=dx*u+dy*v,b=dx*v-dy*u;
    if(a>.27*s&&a<s*9&&Math.abs(b)<s*.36){
      q.push({point:{x:px+u*a,y:py+v*a},label:'横躲死光',danger:1.82});
    }
  }
  if(!q.length)return null;
  q.sort((a,b)=>b.danger-a.danger);
  return q[0];
}
function spaciousPosture(o,me,target,foes,goal,view,ffa){
  const s=g.s, near=dist(me,target);
  if(!ffa||foes.length<2)return null;
  const live=me.live_bullets||0, facing=Math.abs(norm(bearing(target.x-me.x,target.y-me.y)-me.angle));
  const h=g.cell(me.x,me.y), c=g.center(h), exits=g.ns[h].length;
  const pressure=foes.filter(t=>dist(t,me)<2.22*s&&g.clear(me.x,me.y,t.x,t.y,g.t)).length;
  if(near<1.22*s&&view&&(facing>58||lifeLow(me)||live>=4)){
    const g0=safeRetreat(me,target,goal,foes,false);
    return [g0,steer(me,g0.x,g0.y,s*.05),'让开正面'];
  }
  if(near<s*2.7&&pressure>=2&&(exits<=2||live>=3)&&!me.equipment){
    const g0=safeRetreat(me,target,goal,foes,true);
    return [g0,steer(me,g0.x,g0.y,s*.07),'拉出交火'];
  }
  if(o.tanks.length>=6&&foes.length>=4&&o.tick<155&&near>2.85*s&&exits>=2&&goal!==target){
    // Prefer taking a clean fight rather than driving into the midpoint of
    // two nearby opponents. The detour lasts only while they are clustered.
    const next=g.cell(goal.x,goal.y);
    const crowd=foes.filter(t=>g.route(next,g.cell(t.x,t.y))[0]<=2);
    if(crowd.length>=2){
      const g0=c, k=dist(me,c)>.27*s?steer(me,c.x,c.y,s*.07):0;
      return [g0,k,'侧等开口'];
    }
  }
  return null;
}
function lifeLow(me){return me.equipment?.kind==='shield'&&me.equipment.impacts_left===0;}


function pairedDuelProbe(o,trials,h,watch){
  const n=o.tanks.length, own=o.tanks.findIndex(t=>t.id===watch);
  const out=new Uint8Array(trials.length*h*n);
  for(let z=0;z<trials.length;z++){
    const [a,b]=trials[z];
    for(let j=0,k=z*h*n;j<h;j++,k+=n){
      out[k+own]=a[j]&31;out[k+(1-own)]=b[j]&31;
    }
  }
  sim._with(out,(p,n0)=>sim.e.sim_probe(p,n0,n,h,watch));
  const r=sim._out();
  return r.ok?r.results:null;
}
function closeDuel(o,me,t,raw,q,da,view){
  const s=g.s, near=dist(me,t);
  if(o.tanks.length!==2||near<.34*s||near>1.86*s||Math.abs(da)>38||o.tick-sinceFire<3||!view&&near>1.18*s)return null;
  if(!q&&near>1.24*s)return null;
  const h=12, attacks=[];
  for(const [turn,num] of [[0,0],[L,1],[R,1],[L,2],[R,2]]){
    const theta=me.angle+(turn===R?10:turn===L?-10:0)*num;
    const d0=norm(bearing(t.x-me.x,t.y-me.y)-theta);
    if(Math.abs(d0)>27&&near>s*.8)continue;
    const x=me.x+sin(theta)*.28125*s,y=me.y+cos(theta)*.28125*s;
    if(!g.clear(me.x,me.y,x,y,g.t))continue;
    const before=Math.max(0,num-1), after=near<s*.94?B:0;
    const a=Array.from({length:h},(_,i)=>i<before?turn:i===before?turn|S|after:i<before+3?after:after?after:0);
    attacks.push({a,turn,num,b:after});
    if(num===0&&near<s*1.1)attacks.push({a:seq(h,S,1,0),turn,num,b:0});
  }
  if(attacks.length<2)return null;
  if(attacks.length>4&&(o.bullets?.length||0)>3){
    const keep=attacks.filter(a=>a.num<2||a.turn===q?.bits);
    attacks.splice(0,attacks.length,...keep.slice(0,4));
  }
  let projectedDrive=0;
  const z=enemyVel.get(t.id);
  if(z){
    const parallel=z.vx*sin(t.angle)+z.vy*cos(t.angle);
    if(parallel>.028*s)projectedDrive=F;else if(parallel<-.023*s)projectedDrive=B;
  }
  const opts=[];
  const add=(k,n,j,w)=>opts.push({b:seq(h,k,n,j),w});
  add(0,h,0,.23);add(F,h,0,projectedDrive===F?.23:.115);add(B,h,0,projectedDrive===B?.23:.12);
  add(F|L,4,F,.11);add(F|R,4,F,.11);
  add(L,4,B,.09);add(R,4,B,.09);
  const terr=norm(bearing(me.x-t.x,me.y-t.y)-t.angle);
  if(Math.abs(terr)<22&&t.weapon==='bullet'&&(t.live_bullets||0)<5&&!((o.bullets||[]).some(b=>b.owner===t.id&&b.ticks_left>248))){
    const e=terr>5?R:terr<-5?L:0;
    add(e|S,1,0,.27);
  }
  const trials=[];
  for(const a of attacks)for(const b of opts)trials.push([a.a,b.b]);
  load(raw);
  const rr=pairedDuelProbe(o,trials,h,me.id);if(!rr)return null;
  const ww=opts.reduce((p,b)=>p+b.w,0);
  let best=null;
  for(let k=0;k<attacks.length;k++){
    let kill=0, fail=0, earliest=0, mutual=0;
    for(let j=0;j<opts.length;j++){
      const r=rr[k*opts.length+j], w=opts[j].w/ww;
      const did=r.hits.find(y=>y.victim===t.id&&y.owner===me.id), dead=r.hit_tick!=null;
      if(did){kill+=w;earliest+=w*(h+1-did.tick)/h;}
      if(dead){if(did)mutual+=w;else fail+=w;}
    }
    const a=attacks[k], score=kill*3.0+earliest*.65-fail*4.8-mutual*2.5-Math.max(0,a.num-1)*.23+(a.b?.04:0);
    if(!best||score>best.score)best={score,kill,fail,bits:a.a[0],j:a.num,move:a.b};
  }
  if(best&&best.score>1.48&&best.kill>=.45&&best.fail<=.22)return best;
  return null;
}


let beamMemory=[];
function rememberLaser(o,me){
  beamMemory=beamMemory.filter(q=>o.tick-q.time<9);
  for(const e of o.events||[])if(e.kind==='weapon_fired'&&e.weapon==='laser'&&e.owner!==me.id){
    beamMemory.push({owner:e.owner,x:e.x,y:e.y,angle:e.angle,time:o.tick});
  }
}
function laserResponse(o,me,foes,planned,goal){
  if(me.control_locked)return null;
  const s=g.s, radius=(o.tanks.length>=5?3.1:4.7)*s;
  const source=foes.filter(t=>t.weapon==='laser'&&dist(t,me)<radius).sort((a,b)=>dist(a,me)-dist(b,me))[0];
  const lanes=[];
  function lineFromPoints(points,w){
    for(let k=1;k<points.length;k++){
      const a=points[k-1],b=points[k],dx=b[0]-a[0],dy=b[1]-a[1],d=Math.hypot(dx,dy);
      if(d<.00001)continue;
      lanes.push({x:a[0],y:a[1],vx:dx/d,vy:dy/d,len:d,w});
    }
  }
  for(const b of beamMemory){
    if(Math.hypot(b.x-me.x,b.y-me.y)>radius*1.9)continue;
    const len=Math.min(11.2,(o.tick-b.time+3)*1.4)*s;
    for(const a of ray(b.x,b.y,b.angle,len,7))lanes.push({...a,w:2.9});
  }
  if(!source&&!lanes.length)return null;
  if(source){
    for(const a of o.aimers||[])if(a.owner===source.id&&a.points?.length)lineFromPoints(a.points,1.32);
    if(dist(source,me)<s*3.85){
      for(const j of [0,-1,1]){
        const a=source.angle+j*10, x=source.x+sin(a)*.28125*s,y=source.y+cos(a)*.28125*s;
        if(!g.clear(source.x,source.y,x,y,g.t-.004*s))continue;
        for(const q of ray(x,y,a,s*5.8,4))lanes.push({...q,w:j===0?.85:.48});
      }
    }
  }
  if(!lanes.length)return null;
  let relevant=0;
  const usable=lanes.filter(g=>{
    const d=Math.max(0,Math.min(g.len,(me.x-g.x)*g.vx+(me.y-g.y)*g.vy));
    const w=Math.hypot(me.x-g.x-g.vx*d,me.y-g.y-g.vy*d);
    if(w<s*.35)relevant=Math.max(relevant,g.w);
    return w<.85*s;
  });
  if(!usable.length)return null;
  function value(k){
    const d=k&F?.08:k&B?-.05:0, t=k&R?10:k&L?-10:0;
    let x=me.x,y=me.y,a=me.angle,v=0;
    for(let i=0;i<4;i++){
      a+=i<3?t:0;
      const xx=x+sin(a)*d*s,yy=y+cos(a)*d*s;
      if(g.clear(x,y,xx,yy,g.t+.128*s)){x=xx;y=yy;}
      else if(d){
        if(g.clear(x,y,xx,y,g.t+.128*s))x=xx;
        if(g.clear(x,y,x,yy,g.t+.128*s))y=yy;
      }
      let wave=0;
      for(const z of usable){
        const q=Math.max(0,Math.min(z.len,(x-z.x)*z.vx+(y-z.y)*z.vy));
        const r=Math.hypot(x-z.x-z.vx*q,y-z.y-z.vy*q)/s;
        if(r<.38)wave=Math.max(wave,(.38-r)*z.w);
      }
      v+=wave*(i===0?.9:1.15);
    }
    if(me.weapon==='remote'&&source&&(k&S)&&relevant>0)v+=.95;
    return {v,x,y};
  }
  const before=value(planned);
  if(before.v<.38)return null;
  let q=null,min=before.v;
  for(const b of keys9){
    const obj=value(b),v=obj.v+(b===0?.03:0);
    if(v<min){q={b,...obj,improvement:before.v-v};min=v;}
  }
  if(q&&q.improvement>.19&&((planned&S)===0||me.weapon==='remote'&&relevant>=.48||relevant>=2.9||before.v>1.05)){
    if(me.weapon==='remote'&&before.v>1.4&&source&&dist(source,me)<s*2.8&&(q.b&3)===0){
      const u=safeRetreat(me,source,goal,foes,true);
      return {b:steer(me,u.x,u.y,.05*s),x:u.x,y:u.y};
    }
    return q;
  }
  return null;
}


let attackPlan=[];
function peekDuel(o,me,target,allies,raw,want,da){
  const s=g.s,d=dist(me,target);
  const busy=(o.bullets?.length||0)>5||Math.abs(da)>38||!(d>s*.41&&d<s*1.49);
  if(o.tanks.length!==2||busy||o.tick-sinceFire<4||target.weapon!=='bullet')return null;
  const ss=g.clear(me.x,me.y,target.x,target.y,g.t+.035*s);
  if(!ss&&d>s*1.05)return null;
  const h=13, recipes=[], choices=[];
  const plan=(arr)=>Array.from({length:h},(_,i)=>i<arr.length?arr[i]:arr[arr.length-1]&3);
  const tryAngle=da<-7?L:da>7?R:0;
  recipes.push([tryAngle|S,0], [tryAngle|S|B,B],[S,0]);
  for(const [t,stop] of [[L,R],[R,L]]){
    recipes.push([t|F,t|F,stop|S,0],[t|B,t|B,stop|S,B],[t|B,t|S,B]);
    if(d<s*.76)recipes.push([t|F,stop|S,0]);
  }
  const acts=[];
  for(const a of recipes){
    const b=plan(a);
    if(acts.some(q=>q.every((x,i)=>x===b[i])))continue;
    acts.push(b);
  }
  const z=enemyVel.get(target.id), parallel=z?z.vx*sin(target.angle)+z.vy*cos(target.angle):0;
  const f0=parallel>s*.028?F:parallel<-s*.023?B:0;
  const tr=norm(bearing(me.x-target.x,me.y-target.y)-target.angle);
  const dir=tr<-7?L:tr>7?R:0;
  choices.push([seq(h,f0,h,f0),.30]);
  for(const bit of [0,F,B])if(bit!==f0)choices.push([seq(h,bit,h,bit),.13]);
  for(const t of [L,R])choices.push([seq(h,t|F,4,F),.105]);
  if((target.live_bullets||0)<5&&Math.abs(tr)<17&&!((o.bullets||[]).some(b=>b.owner===target.id&&b.ticks_left>248)))choices.push([seq(h,dir|S,1,0),.28]);
  const jobs=[];for(const u of acts)for(const v of choices)jobs.push([u,v[0]]);
  load(raw);const rs=pairedDuelProbe(o,jobs,h,me.id,raw);if(!rs)return null;
  let out=null;
  const zsum=choices.reduce((a,b)=>a+b[1],0);
  for(let k=0;k<acts.length;k++){
    let win=0,die=0,doom=0;
    for(let j=0;j<choices.length;j++){
      const u=rs[k*choices.length+j],p=choices[j][1]/zsum;
      const hit=u.hits.some(a=>a.owner===me.id&&a.victim===target.id);
      if(u.hit_tick==null&&hit)win+=p;
      if(u.hit_tick!=null){die+=p;doom+=p*(h+1-u.hit_tick)/h;}
    }
    const a=acts[k], first=a.findIndex(k=>k&S), score=win*3.0-die*5.8-doom*.7-first*.20;
    if(first>=0&&(!out||score>out.score))out={score,die,win,a:a.slice(0,first+1),target:target.id};
  }
  if(out&&out.score>1.6&&out.die<=.12&&out.win>=.62)return out;
  return null;
}

function decide(o,raw){
  loaded=false;
  const idx=o.tanks.findIndex(t=>t.id===o.my_id);
  if(idx<0)return reply(o,0,'待命');
  const me={...o.tanks[idx],...o.me};
  if(!g||o.round!==lastRound||(o.tick===0&&tick0!==0)){
    g=grid(o.maze);lastRound=o.round;sinceFire=-500;lastSay=-500;lastBits=0;beamMemory=[];dodgePlan=[];attackPlan=[];knownMines=[];mineToday=null;mineStamp=-220;enemyVel.clear();lastX=me.x;lastY=me.y;
  }
  tick0=o.tick;
  if(!me.alive)return reply(o,0,'观战');
  predictor(o);
  collectMines(o,me);
  rememberLaser(o,me);
  const other=o.tanks.filter(t=>t.alive&&t.id!==me.id);
  const foes=other.filter(t=>me.team==null||t.team!==me.team), allies=other.filter(t=>me.team!=null&&t.team===me.team);
  const s=g.s, here=g.cell(me.x,me.y);
  function metric(t){return dist(t,me)/s+g.route(here,g.cell(t.x,t.y))[0]*.72-(g.clear(me.x,me.y,t.x,t.y,g.t)?0.52:0);}
  foes.sort((a,b)=>metric(a)-metric(b));
  const ffa=freeForAll(o);
  const target=nearestHostileCell(o,me,foes,allies,ffa);
  if(!target||o.phase==='aftermath'){
    const [safe,why]=defense(o,me,idx,0,me,allies,raw,'守残局');
    return reply(o,safe,why);
  }
  let goal=pathGoal(me,target);
  const view=g.clear(me.x,me.y,target.x,target.y,g.t+0.11*s), near=dist(me,target);
  if((o.crates||[]).length&&near>s*1.1){
    let loot=null,cost=99;
    for(const c of o.crates) {
      const rank=c.equip==='shield'||c.weapon==='laser'||c.weapon==='death_ray'?2.2:c.weapon==='frag'||c.equip==='el_toro'?1.15:0;
      const d=metric(c)-rank;
      if(rank&&d<cost&&d<metric(target)*(ffa&&foes.length>=3?1.17:.8)){loot=c;cost=d;}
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
  let committed=null;
  const hazard=(ffa||me.weapon==='homing'&&(o.projectiles||[]).some(p=>p.kind==='frag'&&p.owner!==me.id))?severeHazard(o,me,foes):null;
  if(hazard&&!me.control_locked){
    const g0=safeRetreat(me,hazard.point,goal,foes,true);
    goal=g0;a=steer(me,g0.x,g0.y,s*.048);thought=hazard.label;
  }
  if(!hazard){
    const space=spaciousPosture(o,me,target,foes,goal,view,ffa);
    if(space)[goal,a,thought]=space;
  }
  if((!hazard||me.control_locked)&&(weapon!=='bullet'||me.equipment?.kind==='el_toro')){
    [a,thought]=driveSpecial(o,raw,me,foes,allies,target,goal,a,thought);
  }else if(!hazard&&(me.live_bullets??0)<(me.max_bullets??5)&&o.tick-sinceFire>=3&&near<s*6&&(Math.abs(da)<50||(o.tick%3===0&&near<s*3))){
    const q=shotDynamic(me,foes,allies,raw,o,goal);
    const peek=attackPlan.length&&attackPlan[0].enemy===target.id?{a:attackPlan.map(z=>z.k),target:target.id}:peekDuel(o,me,target,allies,raw,a,da);
    const tactical=peek?null:closeDuel(o,me,target,raw,q,da,view);
    if(peek){a=peek.a[0];thought=a&S?'错身开火':'错身找角';committed=peek;}
    else if(tactical){a=tactical.bits;thought=a&S?'卡位开火':'抢先转向';}
    else if(q){a=q.bits|(Math.abs(q.j)<=1?S:0);thought=Math.abs(q.j)>1?'找射角':q.ric?'借墙开火':'开火';}
  }
  const beam=laserResponse(o,me,foes,a,goal);
  if(beam){goal={x:beam.x,y:beam.y};a=beam.b;thought='错开激光';}
  if(o.tick-sinceFire<2&&weapon==='bullet')a&=~F;
  if(!(a&S)&&weapon!=='remote')a=mineCaution(o,me,a,goal);
  [a,thought]=defense(o,me,idx,a,goal,allies,raw,thought);
  attackPlan=committed&&a===committed.a[0]&&thought==='错身找角'?committed.a.slice(1).map(k=>({k,enemy:committed.target})):[];
  if(a&S){
    sinceFire=o.tick;
    if(weapon==='mine'&&!me.trigger_latched){mineToday={x:me.x,y:me.y};mineStamp=o.tick;}
  }
  if(allies.length&&(o.tick===0||(a&S)&&o.tick-lastSay>35)){
    speak=o.tick===0?'我去接敌':weapon==='mine'?'我在身后布雷，小心回头':weapon==='laser'?'激光会反弹，避开射线':weapon==='frag'?'我在用破片弹，别挤一处':'我在开火，注意弹道';lastSay=o.tick;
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
