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
let prior=new Map();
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
function hazardFrames(o,me,H) {
  const hazards=[];
  const S=grid.s;
  for(const [arr,ordinary] of [[o.bullets||[],true],[o.projectiles||[],false]]){
    for(const b of arr){
      if(!ordinary&&b.kind==='fragment'&&b.armed===false)continue;
      const x=b.x/S,y=b.y/S,vx=b.vx/S,vy=b.vy/S;
      if(!Number.isFinite(vx+vy)||hyp(x-me.x,y-me.y)>H*hyp(vx,vy)+.85)continue;
      const frames=grid.flight(x,y,vx,vy,Math.min(H,b.ticks_left??H),b.kind!=='fragment');
      hazards.push({frames,ordinary,owner:b.owner,first:b.ticks_left===250?2:1,kind:b.kind});
    }
  }
  const lines=[];
  for(const b of o.lasers||[])for(let i=1;i<b.points.length;i++)lines.push([...b.points[i-1].map(v=>v/S),...b.points[i].map(v=>v/S),1,2]);
  for(const b of o.death_rays||[]) if(b.owner!==me.id&&b.origin&&b.end) {
    const start=b.phase==='charging'?Math.max(1,15-b.tick):1;
    if(start<=H)lines.push([...b.origin.map(v=>v/S),...b.end.map(v=>v/S),start,H]);
  }
  const mines=(o.mines||[]).filter(m=>hyp(m.x/S-me.x,m.y/S-me.y)<1.45).map(m=>norms(m,S));
  return {hazards,lines,mines};
}
function ratePose(p,t,env,me,o){
  let risk=0;
  for(const h of env.hazards){
    const b=h.frames[t-1];
    if(!b||(h.ordinary&&h.owner===me.id&&t<h.first))continue;
    const d=pointSegment(p.x,p.y,b[0],b[1],b[2],b[3]);
    const guard=h.ordinary&&me.equipment?.kind==='shield'&&me.equipment.impacts_left>0?.22:1;
    if(d<.064)risk+=(d<.039?32:8)*guard;
    else if(d<.12)risk+=(.12-d)*20*guard;
  }
  for(const b of env.lines)if(t>=b[4]&&t<=b[5]&&pointSegment(p.x,p.y,...b.slice(0,4))<.064)risk+=30;
  for(const m of env.mines){
    const d=sq(m.x-p.x)+sq(m.y-p.y);
    if(d<.19&&(m.deadly_delay??0)<=t+2)risk+=m.armed?6:3;
  }
  return risk;
}
function walk(me,key,goal,o,limit){
  const H=8,env=hazardFrames(o,me,H),free=env.hazards.length+env.lines.length+env.mines.length;
  const options=[key,0,F,B,L,R,F|L,F|R,B|L,B|R].filter((x,i,a)=>a.indexOf(x)===i);
  const prefer=grid.motion(me,key);
  if(!free&&(hyp(prefer.x-me.x,prefer.y-me.y)>.001||!(key&3))&&stuck<6)return {k:key,dodge:false,risk:0};
  let best=key,value=MIN,baseRisk=0,bestRisk=999;
  for(const k of options){
    let p=me,risk=0,bump=0;
    for(let t=1;t<=H;t++){
      // One press, then keep translation without continuing to spin in place.
      const ctrl=t<=2?k:(k&3);
      const np=grid.motion(p,ctrl);
      if(ctrl&3&&hyp(np.x-p.x,np.y-p.y)<.001)bump+=.045;
      p=np;
      risk+=ratePose(p,t,env,me,o)/(1+(t-1)*.22);
    }
    let d=distance(p,goal),score=-risk-d-bump+(k===key?.32:0);
    if(o.tick-shotTick<=2 && k&F)score-=4;
    if(k===key)baseRisk=risk;
    if(score>value){value=score;best=k;bestRisk=risk;}
  }
  return {k:best,dodge:best!==key&&baseRisk>bestRisk+1,risk:bestRisk};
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
function decide(o,line,start) {
  const out={round:o.round,tick:o.tick};
  const meObs=o.tanks.find(x=>x.id===o.my_id);
  if(!meObs||!meObs.alive){out.thought='';return out;}
  if(!grid||o.round!==lastRound||o.tick<lastTick||o.my_id!==lastOwn||o.tick===0){
    grid=new Grid(o.maze); lastRound=o.round;lastOwn=o.my_id;lastPos=null;stuck=0;prevFire=false;
    lastSay=-1000;shotTick=-1000;mineAt=null;prior=new Map();state='';lastAim=o.me?.angle??meObs.angle;
  }
  lastTick=o.tick;
  const S=grid.s,me=norms({...meObs,...o.me},S),[e,f]=ids(o,me);
  const enemies=e.map(t=>norms(t,S)), friends=f.map(t=>norms(t,S));
  const nearest=enemies.reduce((best,t)=>!best||targetCost(me,t)<targetCost(me,best)?t:best,null);
  const range=nearest?distance(me,nearest):1e3;
  if(lastPos&&distance(me,lastPos)<.005) stuck++;else stuck=0;
  lastPos=me;
  let goal=nearest?grid.route(me,nearest):grid.center(grid.at(me.x,me.y));
  let status=nearest?'沿路接敌':'残局避弹',say=null,fire=false;
  if(!prevFire&&o.tick===0&&me.team!=null)say='我沿通道接敌，注意火线。';
  const w=me.weapon||'bullet',equipment=me.equipment?.kind;
  if(nearest&&w==='bullet'&&equipment!=='el_toro'&&o.crates?.length){
    const here=grid.at(me.x,me.y);
    let bestBox=null,best=MIN;
    for(const r of o.crates){
      const c=norms(r,S),d=grid.bfs(grid.at(c.x,c.y))[here];
      if(d>6)continue;
      const score=5.8-d+(c.weapon==='laser'||c.weapon==='death_ray'?1.4:0)+(range>1.4?1.0:-2);
      if(score>best){best=score;bestBox=c;}
    }
    if(best>1){goal=grid.route(me,bestBox); status='抢道具';}
  }
  let preferred=steer(me,goal);
  if(!nearest)preferred=0;
  if(o.tick-shotTick<=2&&preferred&F)preferred&=~F;
  let aimed=null,shotCode=0;
  if(nearest&&o.phase!=='aftermath'){
    const noEdge=!!me.trigger_latched;
    if(me.my_rc_missile){
      const m=norms(me.my_rc_missile,S);
      const t=enemies.reduce((a,b)=>targetCost(m,a)<targetCost(m,b)?a:b);
      const g=grid.route(m,t),diff=wrap(bearing(g.x-m.x,g.y-m.y)-m.a);
      preferred=diff>8?R:diff< -8?L:0;
      if(distance(m,me)<.55&&Math.abs(diff)>100)preferred=0;
      let p=preferred;
      if(friends.some(z=>distance(m,z)<.45))p=diff>=0?L:R;
      out.left=!!(p&L);out.right=!!(p&R);out.thought='导弹方向';prevFire=false;return out;
    }
    if(w==='bullet'&&equipment!=='el_toro'&&(me.live_bullets??0)<(me.max_bullets??5)&&range<3.45&&(status!=='抢道具'||range<1.3)){
      const angles=[0,-1,1,-2,2,-3,3,-4,4,-6,6,-9,9,-12,12,18];
      const vis=grid.clear(me.x,me.y,nearest.x,nearest.y,0);
      try {
        sim.load_obs(line);
        let best=MIN;
        for(const n of angles){
          if(performance.now()-start>4.5)break;
          if(n&&vis&&Math.abs(n)>4&&range>1.55)continue;
          const a=me.a+n*10,sn=Math.sin(a*DEG),cs=Math.cos(a*DEG);
          const tr=sim.trace_bullet_hit((me.x+sn*.28125)*S,(me.y-cs*.28125)*S,sn*.09*S,-cs*.09*S,me.id,49);
          if(tr.hit_tank===me.id || friends.some(f=>f.id===tr.hit_tank))continue;
          if(!enemies.some(t=>t.id===tr.hit_tank))continue;
          const score=11-tr.ticks*.115-Math.abs(n)*.31-tr.bounces*.25;
          if(score>best){
            best=score;aimed=n;shotCode=tr.bounces?'反弹射击':'直线射击';
          }
        }
      } catch(e){if(warnings++<2)console.error(String(e));}
      if(aimed!==null){
        preferred=aimed<0?L:aimed>0?R:0;
        // Only fire without translating; weapon sampling follows driver movement.
        fire=!noEdge&&Math.abs(aimed)<=1;
        if(fire)status=shotCode;
        else if(!aimed&&range<1.1)preferred=B;
        else if(!aimed) status='等下一发';
      } else if(vis&&range<.55) preferred|=B, preferred&=~F;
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
      if(ch!==null){preferred=ch<0?L:ch>0?R:0;fire=Math.abs(ch)<=1;status=fire?'激光出手':'激光瞄准';}
    }else if(w==='frag'&&me.my_frag) {
      const b=norms(me.my_frag,S);
      fire=!noEdge&&me.my_frag.can_detonate&&distance(me,b)>.85&&
        enemies.some(x=>distance(x,b)<.60&&grid.clear(b.x,b.y,x.x,x.y))&&
        friends.every(x=>distance(x,b)>.82||!grid.clear(b.x,b.y,x.x,x.y));
      if(fire)status='引爆破片';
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
          if(range<1.2)preferred|=B;
          fire=!test.friend&&(Math.abs(d)<32||!!me.gatling?.spinning);
          if(me.gatling?.spinning&&me.gatling.shots_left===0&&me.gatling.active)fire=false;
          if(fire)status='压制通道';
        }else{
          fire=!noEdge&&!test.friend&&Math.abs(wrap(bearing(nearest.x-me.x,nearest.y-me.y)-a))<(w==='remote'?18:12);
          if(fire)status=w==='frag'?'打出破片':w==='homing'?'追踪弹':'遥控发射';
          if(range<.7)preferred|=B;
        }
      }
    }
  }
  if(me.control_locked){
    out.thought='等待武器';return out;
  }
  const base=preferred,move=walk(me,preferred,goal,o,start);
  preferred=move.k;
  if(move.dodge){
    if(w!=='gatling'||!me.gatling?.spinning)fire=false;
    status='闪避弹道';
  }
  if(w==='bullet'&&equipment!=='el_toro'&&fire&&preferred!==base)fire=false;
  if(w==='death_ray'&&fire&&move.risk>5)fire=false;
  if(w==='laser'&&fire&&preferred!==base)fire=false;
  if(o.tick-shotTick<=2&&preferred&F&&w==='bullet')preferred&=~F;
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

