'use strict';
const readline = require('node:readline');
const {performance} = require('node:perf_hooks');
const {SimClient} = require('./sim_client');
const sim = new SimClient();
sim.rules();
const DEG = Math.PI/180;
const F=1,B=2,L=4,R=8,X=16;
const MIN=-1e9;
const clamp=(x,lo,hi)=>Math.max(lo,Math.min(hi,x));
const wrap=a=>((a+540)%360+360)%360-180;
const bearing=(x,y)=>Math.atan2(x,-y)/DEG;
const hyp=(x,y)=>Math.hypot(x,y);
const sq=x=>x*x;
const distance=(a,b)=>hyp(a.x-b.x,a.y-b.y);
function pointSegment(x,y,ax,ay,bx,by) {
  const px=bx-ax,py=by-ay,d=px*px+py*py;
  const t=d?clamp(((x-ax)*px+(y-ay)*py)/d,0,1):0;
  return sq(x-ax-t*px)+sq(y-ay-t*py);
}
// All geometric quantities below use the observed maze cell as one unit.
class Grid {
  constructor(maze) {
    this.s=maze.scale; this.w=maze.width; this.h=maze.height;
    const {w,h,s}=this;
    this.wall=(maze.wall_thickness||0)/s/2;
    this.V=new Uint8Array((w+1)*h);
    this.H=new Uint8Array(w*(h+1));
    this.rows=Array.from({length:w*h},()=>[]);
    const pad=this.wall;
    for(const q of maze.walls) {
      const ax=q[0]/s,ay=q[1]/s,bx=q[2]/s,by=q[3]/s;
      const x0=Math.min(ax,bx),x1=Math.max(ax,bx),y0=Math.min(ay,by),y1=Math.max(ay,by);
      if(Math.abs(ax-bx)<1e-6) for(let y=Math.round(y0);y<Math.round(y1);y++) this.V[y*(w+1)+Math.round(ax)]=1;
      else if(Math.abs(ay-by)<1e-6) for(let x=Math.round(x0);x<Math.round(x1);x++) this.H[Math.round(ay)*w+x]=1;
      const rect=[x0-pad,y0-pad,x1+pad,y1+pad];
      for (let y=Math.max(0,Math.floor(y0-.61));y<=Math.min(h-1,Math.floor(y1+.61));y++)
        for(let x=Math.max(0,Math.floor(x0-.61));x<=Math.min(w-1,Math.floor(x1+.61));x++) this.rows[y*w+x].push(rect);
    }
    this.adj=Array.from({length:w*h},(_,i)=>{
      const x=i%w,y=(i/w)|0,q=[];
      if(x && !this.V[y*(w+1)+x]) q.push(i-1);
      if(x+1<w && !this.V[y*(w+1)+x+1]) q.push(i+1);
      if(y && !this.H[y*w+x]) q.push(i-w);
      if(y+1<h && !this.H[(y+1)*w+x]) q.push(i+w);
      return q;
    });
    this.bfsCache=new Map();
  }
  at(x,y){return clamp(Math.floor(y),0,this.h-1)*this.w+clamp(Math.floor(x),0,this.w-1);}
  center(i){return {x:i%this.w+.5,y:Math.floor(i/this.w)+.5};}
  bfs(goal) {
    let d=this.bfsCache.get(goal); if(d) return d;
    d=new Int16Array(this.w*this.h); d.fill(30000);
    const q=[goal]; d[goal]=0;
    for(let k=0;k<q.length;k++) for(const n of this.adj[q[k]]) if(d[n]===30000){d[n]=d[q[k]]+1; q.push(n);}
    this.bfsCache.set(goal,d); return d;
  }
  solid(x,y,pad=0) {
    if(x<0||y<0||x>this.w||y>this.h)return true;
    for(const r of this.rows[this.at(x,y)]) if(x>r[0]-pad&&x<r[2]+pad&&y>r[1]-pad&&y<r[3]+pad)return true;
    return false;
  }
  clear(x,y,xx,yy,pad=0) {
    const span=Math.max(Math.abs(x-xx),Math.abs(y-yy));
    const n=Math.max(1,Math.ceil(span/(pad?.1:.16)));
    for(let k=1;k<n;k++){const u=k/n;if(this.solid(x+(xx-x)*u,y+(yy-y)*u,pad))return false;}
    return true;
  }
  poseFits(x,y,sn,cs){
    if(x<0||y<0||x>this.w||y>this.h) return false;
    const al=.215,aw=.161;
    const ac=Math.abs(cs),as=Math.abs(sn);
    const ex=al*as+aw*ac,ey=al*ac+aw*as;
    for(const r of this.rows[this.at(x,y)]){
      if(x+ex<=r[0]||x-ex>=r[2]||y+ey<=r[1]||y-ey>=r[3])continue;
      const rx=(r[2]-r[0])/2,ry=(r[3]-r[1])/2,dx=(r[2]+r[0])/2-x,dy=(r[3]+r[1])/2-y;
      if(Math.abs(dx*sn-dy*cs)>=al+rx*as+ry*ac)continue;
      if(Math.abs(dx*cs+dy*sn)>=aw+rx*ac+ry*as)continue;
      return false;
    }
    return true;
  }
  motion(p,k,turn=10,f=.08,b=.05){
    let a=p.a+(k&R?turn:k&L?-turn:0),sn=Math.sin(a*DEG),cs=Math.cos(a*DEG);
    if(!this.poseFits(p.x,p.y,sn,cs)){a=p.a;sn=Math.sin(a*DEG);cs=Math.cos(a*DEG);}
    const v=k&F?f:k&B?-b:0;
    let x=p.x,y=p.y;
    if(v){const xx=x+sn*v,yy=y-cs*v;
      if(this.poseFits(xx,yy,sn,cs)){x=xx;y=yy;}
      else if(this.poseFits(xx,y,sn,cs)){x=xx;}
      else if(this.poseFits(x,yy,sn,cs)){y=yy;}
    }
    return {x,y,a,sn,cs};
  }
  // Short in-air paths; subdivisions and reflected axes are approximations for ranking evasions.
  flight(x,y,vx,vy,len,bounce=true) {
    const frames=[];
    const jobs=Math.max(1,Math.ceil(Math.max(Math.abs(vx),Math.abs(vy))/.036));
    let dx=vx/jobs,dy=vy/jobs;
    for(let t=0;t<len;t++){
      const ax=x,ay=y;
      for(let j=0;j<jobs;j++){
        const xx=x+dx,yy=y+dy;
        if(!this.solid(xx,yy)){x=xx;y=yy;continue;}
        if(!bounce) {frames.push([ax,ay,x,y]); return frames;}
        let flipX=this.solid(xx,y),flipY=this.solid(x,yy);
        if(!flipX&&!flipY) {flipX=true;flipY=true;}
        if(flipX)dx=-dx; else x=xx;
        if(flipY)dy=-dy; else y=yy;
      }
      frames.push([ax,ay,x,y]);
    }
    return frames;
  }
  route(me,target) {
    const i=this.at(me.x,me.y),j=this.at(target.x,target.y);
    if(i===j)return target;
    const d=this.bfs(j);
    let best=i;
    for(const n of this.adj[i]) if(d[n]<d[best])best=n;
    if(best===i)return this.center(i);
    const to=this.center(best);
    if(this.clear(me.x,me.y,to.x,to.y,.19))return to;
    return this.center(i);
  }
}

let grid=null,lastRound=null,lastTick=-1,lastOwn=-1,lastPos=null,stuck=0,shotTick=-1000,
    mineAt=null,prevFire=false,lastSay=-1000,state='',warnings=0,lastAim=0;
let alliedMarks=new Map();
let prior=new Map(), knownMines=[], endPlan=null, warm=false, lastFireAngle=0, multiGoal=null, shotFrom=null, guardPost=null;
function ids(o,me) {
  const other=o.tanks.filter(t=>t.alive&&t.id!==me.id);
  const e=other.filter(t=>me.team==null||t.team!==me.team);
  return [e,other.filter(t=>!e.includes(t))];
}
function norms(o,s){return {...o,x:o.x/s,y:o.y/s,a:o.angle??0};}
function steer(p,goal,back=true){
  const dx=goal.x-p.x,dy=goal.y-p.y;
  let d=wrap(bearing(dx,dy)-p.a),reverse=false;
  if(back&&Math.abs(d)>115){reverse=true;d=wrap(d+180);}
  let key=d>6?R:d< -6?L:0;
  if(hyp(dx,dy)>.05&&Math.abs(d)<(key?34:180)) key|=reverse?B:F;
  return key;
}
function hazardFrames(o,me,H,enemies) {
  const hazards=[];
  const S=grid.s;
  for(const [arr,ordinary] of [[o.bullets||[],true],[o.projectiles||[],false]]){
    for(const b of arr){
      if(!ordinary&&b.kind==='fragment'&&b.armed===false)continue;
      const x=b.x/S,y=b.y/S,vx=b.vx/S,vy=b.vy/S;
      if(!Number.isFinite(vx+vy)||hyp(x-me.x,y-me.y)>H*hyp(vx,vy)+.85)continue;
      let frames;
      if(b.kind==='homing'&&b.locked&&b.target===me.id){
        frames=[]; let p={x,y,a:b.angle??bearing(vx,vy)};
        for(let t=0;t<Math.min(H,b.ticks_left??H);t++){
          const g=grid.route(p,me),d=wrap(bearing(g.x-p.x,g.y-p.y)-p.a);
          const a=p.a+clamp(d,-12,12),v=hyp(vx,vy);
          const q=grid.flight(p.x,p.y,Math.sin(a*DEG)*v,-Math.cos(a*DEG)*v,1,true)[0];
          frames.push(q); p={x:q[2],y:q[3],a:bearing(q[2]-q[0],q[3]-q[1])};
        }
      }else frames=grid.flight(x,y,vx,vy,Math.min(H,b.ticks_left??H),b.kind!=='fragment');
      hazards.push({frames,ordinary,owner:b.owner,first:b.ticks_left===250?2:1,kind:b.kind,weight:1});
    }
  }
  const lines=[];
  for(const b of o.lasers||[])for(let i=1;i<b.points.length;i++)lines.push([...b.points[i-1].map(v=>v/S),...b.points[i].map(v=>v/S),1,2]);
  for(const b of o.death_rays||[]) if(b.owner!==me.id&&b.origin&&b.end) {
    const start=b.phase==='charging'?Math.max(1,15-b.tick):1;
    if(start<=H)lines.push([...b.origin.map(v=>v/S),...b.end.map(v=>v/S),start,H]);
  }
  for(const e of enemies){
    const d=distance(me,e);
    if(d<2.15&&d>.34&&grid.clear(e.x,e.y,me.x,me.y)&&
       ['bullet','gatling','frag','remote','homing','laser'].includes(e.weapon)&&e.live_bullets<5){
      const err=wrap(bearing(me.x-e.x,me.y-e.y)-e.a);
      if(Math.abs(err)<35){
        const a=e.a+clamp(err,-10,10),sn=Math.sin(a*DEG),cs=Math.cos(a*DEG);
        const speed=e.weapon==='laser'?.59:e.weapon==='gatling'?.11:.09;
        const g=grid.flight(e.x+.28125*sn,e.y-.28125*cs,sn*speed,-cs*speed,H-1,true);
        hazards.push({frames:[null,...g],ordinary:e.weapon==='bullet',owner:e.id,first:1,weight:.18});
      }
    }
    const toro=e.equipment;
    if(toro?.kind==='el_toro'&&toro.phase!=='ready'&&d<3){
      const sn=Math.sin(e.a*DEG),cs=Math.cos(e.a*DEG);
      const delay=toro.phase==='running'?0:clamp(toro.ticks??5,1,9);
      const g=grid.flight(e.x,e.y,sn*.16,-cs*.16,H,true);
      hazards.push({frames:[...Array(delay).fill(null),...g].slice(0,H),first:1,weight:1.1});
    }
  }
  const mines=[...(o.mines||[]).map(m=>norms(m,S)),...knownMines].filter(m=>distance(me,m)<1.5);
  return {hazards,lines,mines};
}
function ratePose(p,t,env,me,o){
  let risk=0;
  for(const h of env.hazards){
    const b=h.frames[t-1];
    if(!b||(h.ordinary&&h.owner===me.id&&t<h.first))continue;
    const d=pointSegment(p.x,p.y,b[0],b[1],b[2],b[3]);
    const guard=h.ordinary&&me.equipment?.kind==='shield'&&me.equipment.impacts_left>0?.22:1;
    if(d<.061)risk+=(d<.038?28:8)*guard*h.weight;
    else if(d<.117)risk+=(.117-d)*19*guard*h.weight;
  }
  for(const b of env.lines)if(t>=b[4]&&t<=b[5]&&pointSegment(p.x,p.y,...b.slice(0,4))<.064)risk+=30;
  for(const m of env.mines){
    const d=sq(m.x-p.x)+sq(m.y-p.y);
    if(d<.19&&(m.deadly_delay??0)<=t+2)risk+=m.armed?6:3;
  }
  return risk;
}

function walk(me,key,goal,o,ctx,enemies){
  const H=8,env=hazardFrames(o,me,H,enemies),free=env.hazards.length+env.lines.length+env.mines.length;
  const options=[key,0,F,B,L,R,F|L,F|R,B|L,B|R].filter((x,i,a)=>a.indexOf(x)===i);
  const prefer=grid.motion(me,key);
  if(!free&&(distance(prefer,me)>.001||Math.abs(wrap(prefer.a-me.a))>1||key===0))return {k:key,dodge:false,risk:0};
  const rated=[];
  for(const k of options){
    let p=me,risk=0,bump=0;
    for(let t=1;t<=H;t++){
      const ctrl=t<=2?k:k&3;
      const q=grid.motion(p,ctrl);
      if(ctrl&3&&distance(q,p)<.001)bump+=.09;
      p=q;
      risk+=ratePose(p,t,env,me,o)/(1+(t-1)*.29);
    }
    const progress=distance(me,goal)-distance(p,goal);
    let score=-risk+progress*1.1-bump+(k===key?.75:0);
    if(o.tick-shotTick<=2&&k&F)score-=2.4;
    rated.push({k,risk,score});
  }
  const base=rated[0];
  // Exact, bounded checks for a short list of serious evasion plans.
  if(base.risk>=2&&env.hazards.some(h=>h.weight>=1)&&performance.now()-ctx.start<4.0){
    const order=rated.slice().sort((a,b)=>b.score-a.score);
    const need=o.tanks.length<5?8:5;
    const choices=Array.from(new Set([base,...order.slice(0,need)]));
    const stride=o.tanks.length,idx=o.tanks.findIndex(t=>t.id===me.id),T=stride<5?6:4;
    try{
      ctx.load();
      const plans=choices.map(q=>Array.from({length:T},(_,i)=>{
        const row=new Uint8Array(stride);row[idx]=i<2?q.k:(q.k&3);return row;
      }));
      const probes=sim.probe(plans,me.id);
      for(let i=0;i<probes.length;i++){
        const r=probes[i],q=choices[i];
        if(r.hit_tick!==null)q.score-=85/(1+(.33*r.hit_tick));
        else q.score+=Math.min(q.risk*.35,5.5);
      }
      for(const q of rated)if(!choices.includes(q))q.score-=18;
    }catch(err){if(warnings++<3)console.error(String(err));}
  }
  rated.sort((a,b)=>b.score-a.score);
  const q=rated[0];
  return {k:q.k,dodge:q.k!==key&&(base.risk>q.risk+.40||base.score<q.score-8),risk:q.risk};
}
function targetCost(me,t){
  const i=grid.at(me.x,me.y),j=grid.at(t.x,t.y);
  return grid.bfs(j)[i]*.91 + distance(me,t)*.38;
}
function lineEnemy(sx,sy,angle,e,f,len=.0,wide=.18) {
  const sn=Math.sin(angle*DEG),cs=Math.cos(angle*DEG);
  function seek(arr){let best=null,t0=len;for(const t of arr){
    const x=t.x-sx,y=t.y-sy,along=x*sn-y*cs,off=Math.abs(x*cs+y*sn);
    if(along>.10&&along<t0&&off<wide){best=t;t0=along;}}
    return [best,t0];}
  const [target,d]=seek(e),[friend,fd]=seek(f);
  return {target,d,friend:friend&&fd<d+.18?friend:null};
}
function reflectedLaser(me,a,en,fr) {
  const sn=Math.sin(a*DEG),cs=Math.cos(a*DEG);
  const segs=grid.flight(me.x+sn*.28125,me.y-cs*.28125,sn*.11,-cs*.11,102,true);
  let best=MIN,n=0;
  for(const s of segs){
    n++;
    for(const f of fr)if(pointSegment(f.x,f.y,...s)<.045)return MIN;
    if(n>2&&pointSegment(me.x,me.y,...s)<.035&&best===MIN)return MIN;
    for(const e of en)if(pointSegment(e.x,e.y,...s)<.034)best=Math.max(best,8-n*.05);
  }
  return best;
}

function rowsFor(o,me,keys,enemy=null,profile=0){
  const n=o.tanks.length,self=o.tanks.findIndex(t=>t.id===me.id);
  const ei=enemy?o.tanks.findIndex(t=>t.id===enemy.id):-1;
  const speed=enemy?enemy.dx*Math.sin(enemy.a*DEG)-enemy.dy*Math.cos(enemy.a*DEG):0;
  const turn=enemy?.turn>6?R:enemy?.turn< -6?L:0;
  const k=speed>.023?F:speed< -.020?B:0;
  return keys.map((own,t)=>{
    const row=new Uint8Array(n);row[self]=own;
    if(ei>=0&&profile===1)row[ei]=(t<6?k:0)|(t<3?turn:0);
    return row;
  });
}
function tacticalShot(o,me,enemy,friends,k0,wantsFire,ctx){
  const near=distance(me,enemy);
  const err=wrap(bearing(enemy.x-me.x,enemy.y-me.y)-me.a);
  if(Math.abs(err)>30||!grid.clear(me.x,me.y,enemy.x,enemy.y,.012))return null;
  const tests=[k0&~X,k0&12,0,L,R,B,B|L,B|R,F|L,F|R];
  const actions=Array.from(new Set(tests)).filter(k=>{
    const q=grid.motion(me,k);
    const aim=wrap(bearing(enemy.x-q.x,enemy.y-q.y)-q.a);
    return Math.abs(aim)<(near<.80?24:18);
  });
  if(!actions.length)return null;
  const crowded=o.tanks.length>=6&&me.team!=null,T=crowded?8:near<1.2?8:11,plans=[];
  const moving=!crowded&&(hyp(enemy.dx,enemy.dy)>.023||Math.abs(enemy.turn)>5);
  const choices=crowded?actions.slice(0,6):actions;
  for(const k of choices){
    const keys=Array.from({length:T},(_,i)=>i===0?(k|X):(k&B&&i<5?B:0));
    plans.push(rowsFor(o,me,keys,enemy,moving?1:0));
    if(moving)plans.push(rowsFor(o,me,keys,enemy,0));
  }
  try{
    ctx.load();
    const r=sim.probe(plans,me.id);let best=2.2,out=null;
    for(let i=0;i<choices.length;i++){
      const slots=moving?r.slice(i*2,i*2+2):[r[i]],k=choices[i];
      let value=(k===k0?.42:0)+(k&B?.35:0)-(k&F?.18:0);
      for(let j=0;j<slots.length;j++){
        const p=slots[j],wt=moving?(j===0?1:.64):1;
        if(p.hit_tick!==null||p.hits.some(h=>h.owner===me.id&&friends.some(f=>f.id===h.victim))){value-=50; continue;}
        const hit=p.hits.find(x=>x.owner===me.id&&x.victim===enemy.id);
        if(hit)value+=(7-hit.tick*.39)*wt;
        else if((me.live_bullets??0)>=3)value-=.90*wt;
      }
      if(wantsFire&&k!==k0)value-=.55;
      if(value>best){best=value;out=k;}
    }
    return out;
  }catch(err){if(warnings++<3)console.error(String(err));return null;}
}
function remoteSteer(m,me,friends,k0,ending=false){
  const d=distance(m,me), close=friends.filter(f=>distance(m,f)<1.15);
  if(!ending&&d>=.98&&!close.length)return k0;
  const directions=Array.from(new Set([k0,0,L,R]));
  function grade(k){
    const a=m.a+(k&R?15:k&L?-15:0);
    const v=clamp(hyp(m.vx,m.vy)/grid.s||.09,.06,.15);
    const path=grid.flight(m.x,m.y,Math.sin(a*DEG)*v,-Math.cos(a*DEG)*v,5,true);
    return Math.min(...path.map(q=>Math.min(pointSegment(me.x,me.y,...q),...close.map(t=>pointSegment(t.x,t.y,...q)))))+(k===k0?.025:0);
  }
  return directions.sort((a,b)=>grade(b)-grade(a))[0];
}
function specialCheck(o,me,weapon,key,ctx,friends){
  const activeFrag=!!me.my_frag;
  const T=weapon==='death_ray'?17:weapon==='remote'?6:weapon==='laser'?9:11;
  const k2=weapon==='death_ray'?0:(key&B?B:0);
  const plan=Array.from({length:T},(_,i)=>i===0?key|X:(i<6?k2:0));
  try{
    ctx.load();
    const r=sim.probe([rowsFor(o,me,plan)],me.id)[0];
    const f=new Set(friends.map(t=>t.id));
    const casualty=r.hits.some(h=>h.owner===me.id&&(h.victim===me.id||f.has(h.victim)));
    if(casualty)return false;
    if(r.hit_tick!==null&&r.hit_tick<=6&&weapon==='death_ray')return false;
    if(r.hit_tick!==null&&r.hit_by===me.id)return false;
    return true;
  }catch(err){if(warnings++<3)console.error(String(err));return null;}
}
function endingControl(o,me,ctx){
  const S=grid.s;
  const relevant=(o.bullets||[]).some(b=>hyp(b.x/S-me.x,b.y/S-me.y)<2.7)||
      (o.projectiles||[]).some(b=>hyp(b.x/S-me.x,b.y/S-me.y)<3.2)||
      (o.mines||[]).some(b=>b.armed&&hyp(b.x/S-me.x,b.y/S-me.y)<1.0)||
      (o.lasers||[]).length;
  if(!relevant){endPlan=null;return 0;}
  if(endPlan&&endPlan.next===o.tick&&endPlan.keys.length&&o.tick%3!==0){
    const k=endPlan.keys.shift();endPlan.next++;return k;
  }
  const small=o.tanks.length<=4,T=small?24:17,plans=[];
  const add=(key,n,after)=>{
    const q=Array.from({length:T},(_,i)=>i<n?key:after);
    if(!plans.some(p=>p.every((v,i)=>v===q[i])))plans.push(q);
  };
  add(0,T,0);
  if(endPlan?.next===o.tick&&endPlan.keys.length){
    const ks=endPlan.keys.slice(0,T);plans.push([...ks,...Array(T-ks.length).fill(0)]);
  }
  add(B,T,0);add(F,T,0);
  for(const turn of [L,R]){
    for(const n of small?[3,5,8,11]:[4,7,10]){
      add(turn,n,F);
      add(turn|B,n,B);
    }
  }
  try{
    ctx.load();
    const result=sim.probe(plans.map(k=>rowsFor(o,me,k)),me.id);
    let best=-Infinity,i0=0;
    for(let i=0;i<result.length;i++){
      const p=result[i];
      const h=p.hit_tick??T+7;
      const ally=p.hits.filter(x=>x.owner===me.id&&x.victim!==me.id);
      let score=h*3-(ally.length*8);
      if(!plans[i][0])score+=4.3;
      if(i===1&&endPlan?.next===o.tick)score+=1.1;
      if(p.hit_tick===null&&plans[i][0]===0){i0=i;break;}
      if(score>best){best=score;i0=i;}
    }
    endPlan={next:o.tick+1,keys:plans[i0].slice(1)};
    return plans[i0][0];
  }catch(err){if(warnings++<3)console.error(String(err));return walk(me,0,me,o,ctx,[]).k;}
}

function retreatPoint(me,threats){
  const i=grid.at(me.x,me.y),picks=[];
  for(const n of grid.adj[i]){
    picks.push(n);
    for(const j of grid.adj[n])if(j!==i&&!picks.includes(j))picks.push(j);
  }
  const pts=picks.map(q=>grid.center(q));
  if(!pts.length)return null;
  const grade=p=>{
    let near=99,weighted=0,vis=0;
    for(const t of threats){
      const d=distance(p,t);near=Math.min(near,d);
      if(d<2.8&&grid.clear(p.x,p.y,t.x,t.y))vis+=Math.max(.2,1.5-d*.4);
      weighted+=Math.min(2.8,d)*.10;
    }
    return near+weighted-vis-distance(p,me)*.15+
      grid.adj[grid.at(p.x,p.y)].length*.12;
  };
  pts.sort((a,b)=>grade(b)-grade(a));
  return pts[0];
}
function laserTactic(o,me,enemy,friends,ctx,old){
  const aim=Math.round(wrap(bearing(enemy.x-me.x,enemy.y-me.y)-me.a)/10);
  const large=o.tanks.length>=5;
  const tests=Array.from(new Set([0,-1,1,old,aim,aim-1,aim+1,-3,3].filter(n=>n!==null&&Math.abs(n)<=7))).slice(0,large?5:9);
  const T=large?12:15,profiles=!large&&hyp(enemy.dx,enemy.dy)>.038?[0,1]:[0];
  try{
    ctx.load();
    const plans=[];
    for(const n of tests)for(const profile of profiles){
      const turn=n<0?L:n>0?R:0,t0=Math.max(0,Math.abs(n)-1);
      const keys=Array.from({length:T},(_,i)=>i<t0?turn:i===t0?turn|X:0);
      plans.push(rowsFor(o,me,keys,enemy,profile));
    }
    const res=sim.probe(plans,me.id);
    let winner=null,best=-Infinity;
    const foes=new Set(o.tanks.filter(t=>t.alive&&t.id!==me.id&&(me.team==null||t.team!==me.team)).map(t=>t.id));
    for(let i=0;i<tests.length;i++){
      let q=-Math.abs(tests[i])*.60;
      let wins=0,valid=true;
      for(let j=0;j<profiles.length;j++){
        const p=res[i*profiles.length+j];
        if(p.hit_by===me.id||p.hits.some(h=>h.owner===me.id&&friends.some(f=>f.id===h.victim))){valid=false;break;}
        const h=p.hits.find(h=>h.owner===me.id&&foes.has(h.victim));
        if(h){q+=9-h.tick*.38;wins++;}
      }
      if(valid&&wins&&q>best){winner=tests[i];best=q;}
    }
    return winner;
  }catch(err){if(warnings++<3)console.error(String(err));return null;}
}

function ambush(o,me,foes){
  const here=grid.at(me.x,me.y);
  const nearestDist=Math.min(...foes.map(t=>targetCost(me,t)));
  // If enemies approach this bay, use the ordinary duel-evasion package.
  if(nearestDist<1.72)return null;
  let contests=0;
  for(let i=0;i<foes.length;i++)for(let j=i+1;j<foes.length;j++)
    if(targetCost(foes[i],foes[j])<4.7)contests++;
  if(contests===0&&!(o.tick<140&&foes.length>=3))return null;
  const nearCrate=(o.crates||[]).some(c=>['laser','death_ray','shield','el_toro'].includes(c.weapon||c.equip)&&
        targetCost(me,norms(c,grid.s))<3.0);
  if(nearCrate)return null;
  if(guardPost&&guardPost.until>=o.tick&&grid.bfs(guardPost.cell)[here]<5){
    const q=grid.center(guardPost.cell);
    if(Math.min(...foes.map(t=>targetCost(q,t)))>1.35)return guardPost;
  }
  const pool=[here],depth=new Map([[here,0]]);
  for(let i=0;i<pool.length;i++){
    const c=pool[i],d=depth.get(c);
    if(d===3)continue;
    for(const j of grid.adj[c])if(!depth.has(j)){depth.set(j,d+1);pool.push(j);}
  }
  let best=-Infinity,result=null;
  for(const cell of pool){
    const c=grid.center(cell),open=grid.adj[cell];
    if(!open.length)continue;
    const travelers=foes.map(t=>({t,cost:targetCost(c,t)})).sort((a,b)=>a.cost-b.cost);
    if(travelers[0].cost<1.65)continue;
    const t=travelers[0].t,tCell=grid.at(t.x,t.y),d=grid.bfs(tCell);
    const gate=open.reduce((a,b)=>d[a]<d[b]?a:b);
    const next=grid.center(gate),ex=next.x-c.x,ey=next.y-c.y;
    const lane=grid.clear(c.x,c.y,t.x,t.y,.02);
    const radial=Math.min(c.x,c.y,grid.w-c.x,grid.h-c.y);
    const score=Math.min(travelers[0].cost,6)*.48+
      (open.length===1?.68:open.length===2?.44:-.13)+(lane?-.75:.36)-
      .29*depth.get(cell)-.08*radial;
    if(score>best){
      best=score;
      const side=((o.my_id+cell)&1)?1:-1;
      const goal={x:c.x-ey*.17*side-ex*.09,y:c.y+ex*.17*side-ey*.09};
      result={cell,goal,look:next,until:o.tick+30};
    }
  }
  guardPost=result;
  return result;
}

function shortDuelEscape(o,me,k0,ctx){
  const S=grid.s;
  const close=(o.bullets||[]).some(b=>{
    if(b.owner===me.id&&b.ticks_left>=249)return false;
    const x=b.x/S-me.x,y=b.y/S-me.y,dx=b.vx/S,dy=b.vy/S;
    return x*x+y*y<1.26&&x*dx+y*dy<.014;
  })||(o.projectiles||[]).some(p=>p.armed!==false&&hyp(p.x/S-me.x,p.y/S-me.y)<.98);
  if(!close)return null;
  const large=o.tanks.length>=5,T=large?7:10;
  const ks=(a,span,b)=>Array.from({length:T},(_,i)=>i<span?a:b);
  const test=[ks(k0,2,k0&3),ks(k0,4,k0&3),ks(0,T,0),ks(F,T,0),ks(B,T,0)];
  for(const k of [L,R]){
    test.push(ks(k,large?3:4,F),ks(k|B,large?3:5,B),ks(k|F,large?3:4,F),ks(k,large?4:6,B));
  }
  try{
    ctx.load();
    const res=sim.probe(test.map(p=>rowsFor(o,me,p)),me.id);
    if(res[0].hit_tick===null||res[1].hit_tick===null&&res[0].hit_tick>4)return null;
    let best=-Infinity,index=0;
    for(let i=0;i<res.length;i++){
      const r=res[i],k=test[i][0];
      const safe=r.hit_tick??T+3;
      let score=safe*2+(k===k0?.42:0)-(k&F&&o.tick-shotTick<3?4:0);
      if(r.hit_tick===null&&!(k&3)&&k!==0)score+=.12;
      if(score>best){index=i;best=score;}
    }
    if((res[index].hit_tick??T+3)<=res[0].hit_tick+1)return null;
    return test[index][0];
  }catch(err){if(warnings++<3)console.error(String(err));return null;}
}
function escapeKnown(o,me,k0,ctx){
  const S=grid.s;
  const close=(o.bullets||[]).some(b=>{
    if(b.owner===me.id&&b.ticks_left>=249)return false;
    const x=b.x/S-me.x,y=b.y/S-me.y,dx=b.vx/S,dy=b.vy/S;
    return x*x+y*y<1.26&&x*dx+y*dy<.014;
  })||(o.projectiles||[]).some(p=>p.armed!==false&&hyp(p.x/S-me.x,p.y/S-me.y)<.98);
  const large=o.tanks.length>=5,T=large?9:11;
  const ks=(a,span,b)=>Array.from({length:T},(_,i)=>i<span?a:b);
  let returning=false;
  if(!close&&large&&o.tick%2===0&&performance.now()-ctx.start<4.5){
    const mine=(o.bullets||[]).filter(b=>b.owner===me.id&&b.ticks_left<248&&hyp(b.x/S-me.x,b.y/S-me.y)<1.45)
      .sort((a,b)=>hyp(a.x/S-me.x,a.y/S-me.y)-hyp(b.x/S-me.x,b.y/S-me.y)).slice(0,2);
    if(mine.length){
      try{
        ctx.load();
        for(const b of mine){
          const t=sim.trace_bullet_hit(b.x,b.y,b.vx,b.vy,b.owner,16,b.ticks_left);
          if(t.hit_tank===me.id&&t.ticks<14){returning=true;break;}
        }
      }catch(err){if(warnings++<3)console.error(String(err));}
    }
  }
  if(!close&&!returning)return null;
  const test=[ks(k0,2,k0&3),ks(k0,4,k0&3),ks(0,T,0),ks(F,T,0),ks(B,T,0)];
  for(const k of [L,R]){
    test.push(ks(k,large?3:4,F),ks(k|B,large?3:5,B),ks(k|F,large?3:4,F),ks(k,large?4:6,B));
  }
  try{
    ctx.load();
    const toRows=p=>rowsFor(o,me,p);
    const baseline=sim.probe(test.slice(0,2).map(toRows),me.id);
    if(baseline[0].hit_tick===null||baseline[1].hit_tick===null&&baseline[0].hit_tick>4)return null;
    if(performance.now()-ctx.start>7.2)return null;
    const res=baseline.concat(sim.probe(test.slice(2).map(toRows),me.id));
    let best=-Infinity,index=0;
    for(let i=0;i<res.length;i++){
      const r=res[i],k=test[i][0];
      const safe=r.hit_tick??T+3;
      let score=safe*2+(k===k0?.42:0)-(k&F&&o.tick-shotTick<3?4:0);
      if(r.hit_tick===null&&!(k&3)&&k!==0)score+=.12;
      if(score>best){index=i;best=score;}
    }
    if((res[index].hit_tick??T+3)<=res[0].hit_tick+1)return null;
    return test[index][0];
  }catch(err){if(warnings++<3)console.error(String(err));return null;}
}
function decide(o,line,start) {
  const out={round:o.round,tick:o.tick};
  const meObs=o.tanks.find(x=>x.id===o.my_id);
  if(!meObs||!meObs.alive){out.thought='';return out;}
  if(!grid||o.round!==lastRound||o.tick<lastTick||o.my_id!==lastOwn||o.tick===0){
    grid=new Grid(o.maze); lastRound=o.round;lastOwn=o.my_id;lastPos=null;stuck=0;prevFire=false;
    lastSay=-1000;shotTick=-1000;mineAt=null;prior=new Map();knownMines=[];state='';lastAim=o.me?.angle??meObs.angle;endPlan=null;lastFireAngle=lastAim;multiGoal=null;shotFrom=null;alliedMarks=new Map();guardPost=null;
  }
  lastTick=o.tick;
  const S=grid.s,me=norms({...meObs,...o.me},S),[e,f]=ids(o,me);
  const enemies=e.map(t=>{
    const q=norms(t,S),old=prior.get(q.id);
    q.dx=old?clamp(q.x-old.x,-.08,.08):0;q.dy=old?clamp(q.y-old.y,-.08,.08):0;
    q.turn=old?wrap(q.a-old.a):0;
    return q;
  }), friends=f.map(t=>norms(t,S));
  prior=new Map(enemies.map(x=>[x.id,x]));
  const ffa4=false;
  const melee=me.team==null&&o.tanks.length>=4&&enemies.length>=2;
  let nearest=enemies.reduce((best,t)=>!best||targetCost(me,t)<targetCost(me,best)?t:best,null);
  if(melee){
    const priority=t=>{
      const d=distance(me,t),angle=Math.abs(wrap(bearing(t.x-me.x,t.y-me.y)-me.a));
      const exposed=grid.clear(me.x,me.y,t.x,t.y,.012),busy=enemies.some(b=>b.id!==t.id&&distance(t,b)<.95);
      return targetCost(me,t)+(exposed&&d<2.4?-.95+angle*.003:0)-(t.control_locked?.55:0)-
             (busy&&d<2.6?.32:0)+(t.equipment?.kind==='shield'?.42:0);
    };
    nearest=enemies.reduce((a,b)=>priority(a)<priority(b)?a:b);
  }
  const range=nearest?distance(me,nearest):1e3;
  if(lastPos&&distance(me,lastPos)<.005&&Math.abs(wrap(me.a-lastPos.a))<2) stuck++;else stuck=0;
  lastPos=me;
  const ctx={start,loaded:false,load(){if(!this.loaded){sim.load_obs(line);this.loaded=true;}}};
  if(!warm&&o.tick===0){
    warm=true;
    try {ctx.load();sim.probe([[new Uint8Array(o.tanks.length)]],me.id);}
    catch(err){if(warnings++<3)console.error(String(err));}
  }
  for(const m of o.team_msgs||[]){
    const mt=/^我正朝 ([1-8]) 号位置开火/.exec(m.text);
    if(mt&&friends.some(f=>f.id===m.from))alliedMarks.set(m.from,{target:+mt[1]-1,tick:o.tick});
  }
  for(const [from,m] of alliedMarks)if(o.tick-m.tick>30)alliedMarks.delete(from);
  for(const ev of o.events||[]){
    if(ev.kind==='mine_settled'&&knownMines.length<24){
      knownMines.push({x:ev.x/S,y:ev.y/S,until:o.tick+575,deadly_delay:10,armed:false,tick:o.tick});
    }else if(ev.kind==='detonated'&&ev.weapon==='mine')knownMines=knownMines.filter(m=>hyp(m.x-ev.x/S,m.y-ev.y/S)>.24);
    if(ev.kind==='weapon_fired'&&ev.owner===me.id&&ev.weapon==='bullet'){
      shotTick=o.tick-1;lastFireAngle=ev.angle??me.a;
      shotFrom={x:ev.x/S-Math.sin(lastFireAngle*DEG)*.28125,y:ev.y/S+Math.cos(lastFireAngle*DEG)*.28125};
    }
  }
  knownMines=knownMines.filter(m=>m.until>=o.tick);
  for(const m of knownMines)m.deadly_delay=Math.max(0,m.tick+13-o.tick);
  let goal=nearest?grid.route(me,nearest):me;
  let status=nearest?'沿路接敌':'残局避弹',say=null,fire=false;
  const rangeCut=melee&&nearest&&(range<.48||range<1.12&&((me.live_bullets??0)>=4||nearest.equipment?.kind==='el_toro'));
  if(melee&&nearest){
    const near=enemies.filter(t=>distance(me,t)<1.75&&grid.clear(me.x,me.y,t.x,t.y));
    if(rangeCut||near.length>=2){
      if(!multiGoal||multiGoal.until<o.tick||distance(me,multiGoal)<.24){
        const p=retreatPoint(me,enemies);
        if(p)multiGoal={...p,until:o.tick+15};
      }
      if(multiGoal){goal=grid.route(me,multiGoal);status=rangeCut?'拉开间距':'绕开交火';}
    }
  }
  const guard=melee&&o.tanks.length<=4&&nearest&&range>=.85&&!rangeCut&&
    (me.weapon??'bullet')==='bullet'&&o.tick<900?ambush(o,me,enemies):null;
  if(guard){goal=grid.route(me,guard.goal);status='守侧通道';}
  if(!nearest&&!me.control_locked){
    const k=endingControl(o,me,ctx);
    out.forward=!!(k&F);out.backward=!!(k&B);out.left=!!(k&L);out.right=!!(k&R);
    out.thought=k?'绕开回弹':'残局留位';
    prevFire=false;
    return out;
  }
  if(!prevFire&&o.tick===0&&me.team!=null)say='我沿通道接敌，注意火线。';
  const w=me.weapon||'bullet',equipment=me.equipment?.kind;
  if(nearest&&w==='bullet'&&equipment!=='el_toro'&&o.crates?.length){
    const here=grid.at(me.x,me.y);
    let bestBox=null,best=MIN;
    for(const r of o.crates){
      const c=norms(r,S),d=grid.bfs(grid.at(c.x,c.y))[here];
      if(d>6)continue;
      const value=melee?({laser:1.9,death_ray:1.8,frag:.1,remote:-1.2,mine:-1.0,homing:-.35,gatling:.15}[c.weapon]??.85)
                     :ffa4?(c.weapon==='laser'||c.weapon==='death_ray'?1.5:0)
                       :({laser:1.65,death_ray:1.7,homing:-.80,mine:-.55,remote:-.25}[c.weapon]??0);
      const less=(!ffa4&&['homing','mine'].includes(c.weapon)&&enemies.some(e=>distance(e,c)<1.60&&grid.clear(e.x,e.y,c.x,c.y)))?3.0:0;
      const score=5.8-d+value+(range>1.4?1.0:-2)-(rangeCut?3:0)-less;
      if(score>best){best=score;bestBox=c;}
    }
    if(best>1){goal=grid.route(me,bestBox); status='抢道具';}
  }
  if(me.team!=null&&friends.length&&nearest&&status==='沿路接敌'&&range>1.05){
    const leader=friends.find(f=>alliedMarks.get(f.id)?.target===nearest.id&&distance(f,me)<1.1&&
        targetCost(f,nearest)<targetCost(me,nearest)-.10);
    if(leader){
      const here=grid.at(me.x,me.y),lead=grid.at(goal.x,goal.y),foe=grid.at(nearest.x,nearest.y);
      const d=grid.bfs(foe),opt=grid.adj[here].filter(i=>i!==lead&&d[i]<=d[here]+1);
      if(opt.length){
        const cell=opt.sort((a,b)=>d[a]-d[b])[0];
        goal=grid.route(me,grid.center(cell));status='队友先行';
      }
    }
  }
  const antiFrag=me.my_frag&&norms(me.my_frag,S);
  const seekers=(o.projectiles||[]).filter(p=>p.kind==='homing'&&p.locked&&p.target===me.id).map(p=>norms(p,S));
  let hazardGoal=false;
  if(antiFrag&&distance(me,antiFrag)<1.15||seekers.some(p=>distance(p,me)<2.15)){
    const danger=(seekers.filter(p=>distance(p,me)<2.15).sort((a,b)=>distance(me,a)-distance(me,b))[0])||antiFrag;
    const here=grid.at(me.x,me.y);
    const choices=[...grid.adj[here].map(i=>grid.center(i)),grid.center(here)];
    const away=choices.sort((a,b)=>(targetCost(a,danger)-distance(a,me)*.28)-(targetCost(b,danger)-distance(b,me)*.28)).at(-1);
    if(away){goal=grid.route(me,away);status='避开追弹';hazardGoal=true;}
  }
  const understock=w==='bullet'&&nearest&&range<1.53&&(me.live_bullets??0)>=(me.max_bullets??5)&&
      (range<.77||Math.abs(wrap(bearing(me.x-nearest.x,me.y-nearest.y)-nearest.a))<51);
  if(understock){
    const retreat=retreatPoint(me,[nearest]);
    if(retreat){goal=grid.route(me,retreat);status='让开近火线';hazardGoal=true;}
  }
  let preferred=steer(me,goal);
  if(guard&&status==='守侧通道'&&distance(me,guard.goal)<.18){
    const wanted=wrap(bearing(guard.look.x-me.x,guard.look.y-me.y)-me.a);
    if(distance(me,guard.goal)<.09)preferred=wanted>6?R:wanted< -6?L:0;
  }
  if(!nearest&&!hazardGoal)preferred=0;
  if(o.tick-shotTick<=2&&preferred&F)preferred&=~F;
  let aimed=null,shotCode=0,certainty=0,guessTicks=999;
  if(nearest&&o.phase!=='aftermath'){
    const noEdge=!!me.trigger_latched;
    if(me.my_rc_missile){
      const m=norms(me.my_rc_missile,S);
      const t=enemies.reduce((a,b)=>targetCost(m,a)<targetCost(m,b)?a:b);
      const g=grid.route(m,t),diff=wrap(bearing(g.x-m.x,g.y-m.y)-m.a);
      preferred=diff>8?R:diff< -8?L:0;
      const p=remoteSteer(m,me,friends,preferred);
      out.left=!!(p&L);out.right=!!(p&R);out.thought='操纵遥控弹';prevFire=false;return out;
    }
    if(w==='bullet'&&equipment!=='el_toro'&&(me.live_bullets??0)<(me.max_bullets??5)&&range<3.45&&
       (!rangeCut||range>.36)&&(status!=='抢道具'||range<1.3)&&
       (status!=='守侧通道'||range<2.13&&grid.clear(me.x,me.y,nearest.x,nearest.y,.01))){

      const vis=grid.clear(me.x,me.y,nearest.x,nearest.y,0);
      const dir=bearing(nearest.x-me.x,nearest.y-me.y);
      const leadTicks=clamp((range-.3)*6,0,7);
      const tx=nearest.x+nearest.dx*leadTicks,ty=nearest.y+nearest.dy*leadTicks;
      const lead=bearing(tx-me.x,ty-me.y);
      const qs=a=>Math.round(wrap(a-me.a)/10);
      const q=qs(dir),p=qs(lead),old=qs(lastAim);
      const scans=[0,-1,1,q,q-1,q+1,p,p-1,p+1,old,-2,2,-3,3,-4,4,-5,5,-6,6,-7,7,-8,8,-9,9,-10,10,-11,11,-12,12,-13,13,-14,14,-15,15,-16,16,-17,17,18];
      const angles=Array.from(new Set(scans.map(j=>j>18?j-36:j<-18?j+36:j)));
      let best=MIN;
      try {
        ctx.load();
        for(const n of angles){
          if(performance.now()-start>5.2)break;
          if(vis&&Math.abs(n)>8&&Math.abs(n-q)>2&&Math.abs(n-p)>1&&n!==old)continue;
          if(!vis&&Math.abs(n)>10&&o.tick%2&&![-18,-12,12,18].includes(n))continue;
          const a=me.a+n*10,sn=Math.sin(a*DEG),cs=Math.cos(a*DEG);
          const tr=sim.trace_bullet_hit((me.x+sn*.28125)*S,(me.y-cs*.28125)*S,sn*.09*S,-cs*.09*S,me.id,47);
          if(tr.hit_tank===me.id || friends.some(f=>f.id===tr.hit_tank))continue;
          const direct=Math.abs(wrap(dir-a));
          const target=enemies.find(t=>t.id===tr.hit_tank);
          let score=MIN;
          if(target){
            const approach=Math.abs(wrap(bearing(target.x-me.x,target.y-me.y)-a));
            score=13-tr.ticks*.22-Math.abs(n)*.52-tr.bounces*.75;
            if(vis&&approach<15)score+=1.6;
            if(tr.ticks>9&&hyp(target.dx,target.dy)>.035) score-=(tr.ticks-8)*.15;
            if(!tr.bounces&&tr.ticks>=5){
              const u=Math.min(tr.ticks,8);
              const offset=Math.abs((target.dx*Math.cos(a*DEG)+target.dy*Math.sin(a*DEG))*u);
              score-=clamp((offset-.11)*6,0,2.5);
            }
            if(melee&&(me.live_bullets??0)>=3)score-=Math.max(0,tr.ticks-5)*.25;
            if(melee&&tr.ticks>12&&range<1.13)score-=3.2;
          }else if(vis&&range<2.5&&tr.hit_shield&&nearest.equipment?.kind==='shield'&&direct<13){
            score=7.1-Math.abs(n)*.50-range*.8;
          }else if(vis&&range<1.78&&Math.abs(wrap(lead-a))<=Math.max(5,13-range*5)&&
                   friends.every(t=>pointSegment(t.x,t.y,me.x,me.y,tx,ty)>.072)&&
                   grid.clear(me.x,me.y,tx,ty)){
            score=5.2-range*.95-Math.abs(n)*.62;
          }
          if(score>MIN&&Math.abs(wrap(lastAim-a))<1)score+=.39;
          if(score>best){
            best=score;aimed=n;shotCode=tr.bounces?'反弹射击':'直线射击';
            certainty=target?(tr.ticks<=8&&tr.bounces<=1?3:tr.ticks<=15?2:1):tr.hit_shield?2:1;
            guessTicks=target?tr.ticks:999;
          }
        }
      } catch(e){if(warnings++<2)console.error(String(e));}
      if(aimed!==null){
        lastAim=me.a+aimed*10;
        preferred=aimed<0?L:aimed>0?R:0;
        const after=grid.motion(me,preferred);
        const inFlight=me.live_bullets??0;
        const repeats=shotFrom&&distance(me,shotFrom)<.32&&Math.abs(wrap(lastAim-lastFireAngle))<13;
        const shield=nearest.equipment?.kind==='shield'&&nearest.equipment.impacts_left>0;
        const young=o.tick-shotTick;
        const reserve=(inFlight>=4&&certainty<3||inFlight>=3&&certainty===1);
        const wait=repeats&&!shield&&young<(guessTicks<=4?4:guessTicks<=10?8:12)&&
          !(range<.64&&certainty>=3);
        const ammoHold=reserve||wait||melee&&(range>.61||best<10.5)&&inFlight>=3&&best<10.0;
        fire=!noEdge&&!ammoHold&&Math.abs(aimed)<=1&&Math.abs(wrap(after.a-lastAim))<4;
        if(ammoHold&&inFlight>=3){status='留一发近防';if(range<1.2&&!aimed)preferred|=B;}
        if(fire&&melee&&o.tanks.length>=5&&guessTicks>5){
          const sn=Math.sin(lastAim*DEG),cs=Math.cos(lastAim*DEG);
          const lines=grid.flight(me.x+sn*.28125,me.y-cs*.28125,sn*.09,-cs*.09,20,true);
          const comesBack=lines.some((q,i)=>i>1&&pointSegment(me.x,me.y,...q)<.065);
          if(comesBack&&!(certainty>=3&&range<.95)){fire=false;status='避自身回弹';}
        }
        if(fire)status=shotCode;
        else if(!aimed&&range<1.28)preferred|=B;
        else if(rangeCut)preferred=steer(me,goal);
        else status='瞄住通道';
      } else if(vis&&range<1.58){
        const d=wrap(lead-me.a);
        preferred=d>6?R:d< -6?L:0;
        if(Math.abs(d)<29&&range<.78)preferred|=B;
      }
    }else if(w==='death_ray'&&!me.my_death_ray&&!noEdge){
      const goalAngle=bearing(nearest.x-me.x,nearest.y-me.y);
      const delta=wrap(goalAngle-me.a);
      if(range<4.8){preferred=delta>6?R:delta< -6?L:0;
        const end=me.a+(preferred&R?10:preferred&L?-10:0);
        const ally=lineEnemy(me.x,me.y,end,enemies,friends,Math.max(6,range+.5),.26);
        const safe=!ally.friend&&(range>1.1||!grid.clear(me.x,me.y,nearest.x,nearest.y));
        if(safe&&Math.abs(wrap(goalAngle-end))<Math.max(3,11-range*1.5)){fire=true;status='死光蓄力';}
      }
    }else if(w==='laser'&&!noEdge&&range<4){
      let best=MIN,ch=null;
      for(const n of [0,-1,1,-2,2,-3,3,-5,5,-8,8,-12,12]){
        if(performance.now()-start>5)break;
        const score=reflectedLaser(me,me.a+n*10,enemies,friends)-Math.abs(n)*.22;
        if(score>best){best=score;ch=n;}
      }
      if(range<3.2&&performance.now()-start<5.3){
        const exact=laserTactic(o,me,nearest,friends,ctx,ch);
        if(exact!==null)ch=exact;
      }
      if(ch!==null){preferred=ch<0?L:ch>0?R:0;fire=Math.abs(ch)<=1;status=fire?'激光出手':'激光瞄准';}
    }else if(w==='frag'&&me.my_frag) {
      const b=norms(me.my_frag,S);
      fire=!noEdge&&me.my_frag.can_detonate&&(distance(me,b)>1.16||distance(me,b)>.66&&!grid.clear(b.x,b.y,me.x,me.y))&&
        enemies.some(x=>distance(x,b)<.66&&grid.clear(b.x,b.y,x.x,x.y))&&
        friends.every(x=>distance(x,b)>1.10||!grid.clear(b.x,b.y,x.x,x.y));
      if(fire)status='引爆破片';
      else if(distance(me,b)<1.35){
        const p=retreatPoint(me,[b]);
        if(p){goal=grid.route(me,p);preferred=steer(me,goal);hazardGoal=true;status='远离破片';}
      }
    }else if(w==='mine'&&!noEdge){
      const clearAhead=grid.clear(me.x,me.y,me.x+Math.sin(me.a*DEG)*.65,me.y-Math.cos(me.a*DEG)*.65,.10);
      const rear=wrap(bearing(nearest.x-me.x,nearest.y-me.y)-me.a);
      if((!mineAt||distance(me,mineAt)>.75)&&clearAhead&&
        (Math.abs(rear)>110||range>1.8)&&friends.every(t=>distance(t,me)>.9)){
        fire=true;preferred=F;status='行进布雷';
      }
    }else if((w==='frag'||w==='gatling'||w==='homing'||w==='remote'||equipment==='el_toro')&&range<2.9) {
      const d=wrap(bearing(nearest.x-me.x,nearest.y-me.y)-me.a);
      const visible=grid.clear(me.x,me.y,nearest.x,nearest.y,.03);
      const good=visible||w==='gatling'&&me.gatling?.spinning;
      if(good){
        preferred=d>6?R:d< -6?L:0;
        const a=me.a+(preferred&R?10:preferred&L?-10:0);
        const test=lineEnemy(me.x,me.y,a,enemies,friends,4,.22);
        if(equipment==='el_toro'){
          fire=!noEdge&&me.equipment.phase==='ready'&&range>.48&&range<2.1&&!test.friend&&Math.abs(d)<16;
          if(fire)status='蛮牛冲锋';
          else if(Math.abs(d)<16&&range>1.1)preferred|=F;
        }else if(w==='gatling'){
          if(range<1.38)preferred|=B;
          const sx=me.x+Math.sin(a*DEG)*.43,sy=me.y-Math.cos(a*DEG)*.43;
          fire=!test.friend&&!grid.solid(sx,sy)&&(Math.abs(d)<30||!!me.gatling?.spinning&&Math.abs(d)<70);
          if(me.gatling?.spinning&&me.gatling.shots_left===0&&me.gatling.active)fire=false;
          if(fire)status='压制通道';
        }else{
          const active=(o.projectiles||[]).some(p=>p.kind===w&&p.owner===me.id);
          const nose=Math.sin(a*DEG),ny=-Math.cos(a*DEG);
          const clearMuzzle=grid.clear(me.x+nose*.22,me.y+ny*.22,me.x+nose*.66,me.y+ny*.66,.015);
          const retreatRoom=grid.clear(me.x,me.y,me.x-nose*.54,me.y-ny*.54,.13);
          const fragGap=w==='frag'?(ffa4?1.01:retreatRoom?1.24:1.48):.43;
          fire=!noEdge&&!active&&!test.friend&&(clearMuzzle||range<.67&&w==='remote')&&range>fragGap&&Math.abs(wrap(bearing(nearest.x-me.x,nearest.y-me.y)-a))<(w==='remote'?18:12);
          if(!ffa4&&w==='frag'&&!fire&&range<fragGap){
            if(retreatRoom)preferred|=B;
            else{
              const avoid=retreatPoint(me,[nearest]);
              if(avoid){goal=grid.route(me,avoid);preferred=steer(me,goal);hazardGoal=true;}
            }
            status='拉开破片距离';
          }
          if(fire)status=w==='frag'?'打出破片':w==='homing'?'追踪弹':'遥控发射';
          if(range<.8 || w==='frag'&&fire)preferred|=B;
        }
      }
    }
  }
  if(me.control_locked){
    if(me.my_rc_missile){
      const m=norms(me.my_rc_missile,S);
      const k=remoteSteer(m,me,friends,0,true);
      out.left=!!(k&L);out.right=!!(k&R);out.thought='导弹远离车体';
    }else out.thought='等待武器';
    return out;
  }
  if((hazardGoal||rangeCut)&&!fire)preferred=steer(me,goal);
  const base=preferred,move=walk(me,preferred,goal,o,ctx,enemies);
  preferred=move.k;
  if(!ffa4&&o.phase==='playing'&&performance.now()-start<5.15){
    const escapeKey=(o.tanks.length===2||me.team==null&&o.tanks.length===4)?shortDuelEscape(o,me,preferred,ctx):escapeKnown(o,me,preferred,ctx);
    if(escapeKey!==null&&escapeKey!==preferred){
      preferred=escapeKey;move.dodge=true;
    }
  }
  if(move.dodge){
    if(w!=='gatling'||!me.gatling?.spinning||(preferred&F))fire=false;
    status='闪避弹道';
  }
  if(w==='gatling'&&fire)preferred&=~F;
  if(w==='bullet'&&equipment!=='el_toro'&&fire&&((preferred&12)!==(base&12)||(preferred&F)))fire=false;
  if(w==='death_ray'&&fire&&move.risk>5)fire=false;
  if(w==='laser'&&fire&&preferred!==base)fire=false;
  if(o.tick-shotTick<=2&&preferred&F&&w==='bullet'&&!move.dodge)preferred&=~F;
  if(nearest&&o.phase!=='aftermath'&&w==='bullet'&&equipment!=='el_toro'&&
     !rangeCut&&range<1.77&&move.risk<7&&o.tick-shotTick>=2&&!me.trigger_latched&&
     (!shotFrom||o.tick-shotTick>=4||range<.65||distance(me,shotFrom)>.22||nearest.equipment?.kind==='shield')&&
     (me.live_bullets??0)<(me.max_bullets??5)&&performance.now()-start<4.45){
    const p=tacticalShot(o,me,nearest,friends,preferred,fire,ctx);
    if(p!==null){fire=true;preferred=p;status='短程试射';}
  }
  if(fire&&['laser','frag','remote','homing','death_ray'].includes(w)&&
     performance.now()-start<6.25){
    const predicted=specialCheck(o,me,w,preferred,ctx,friends);
    if(predicted===false){fire=false;if(w==='laser'||w==='death_ray')status='等安全角度';}
  }
  if(fire&&!prevFire){
    if(w==='bullet'&&equipment!=='el_toro')shotTick=o.tick;
    if(w==='mine')mineAt=me;
  }
  if(o.phase==='aftermath')fire=false;
  if(me.team!=null&&o.tick-lastSay>=42){
    if(o.tick===0)say='我沿通道接敌，注意火线。';
    else if(status==='闪避弹道')say='我在闪避，先别跟太近。';
    else if(fire&&nearest)say='我正朝 '+(nearest.id+1)+' 号位置开火，请让开通道。';
    else if(status==='抢道具')say='我去附近道具箱。';
    else if(status==='让开近火线'||status==='留一发近防')say='我先让路，等弹位空出来。';
    else if(status==='队友先行')say='你走前面，我换一条边。';
    if(say){out.say=say;lastSay=o.tick;}
  }
  if(status!==state||o.tick%31===0)out.thought=status;
  state=status;prevFire=fire;
  out.forward=!!(preferred&F);out.backward=!!(preferred&B);
  out.left=!!(preferred&L);out.right=!!(preferred&R);out.fire=!!fire;
  return out;
}
const rl=readline.createInterface({input:process.stdin,crlfDelay:Infinity});
rl.on('line',line=>{
  const start=performance.now();
  let o;
  try{o=JSON.parse(line);}catch{return;}
  if(o.type==='end'){rl.close();return;}
  if(o.type!=='tick')return;
  let a;
  try{a=decide(o,line,start);}
  catch(e){if(warnings++<4)console.error(String(e.stack||e));a={round:o.round,tick:o.tick,thought:'重算局面'};}
  process.stdout.write(JSON.stringify(a)+'\n');
});

