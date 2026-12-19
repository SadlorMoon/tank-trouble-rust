'use strict';
const R=Math.PI/180,F=1,B=2,L=4,T=8,S=16;
const wrap=a=>((a+540)%360)-180;
const angle=(x,y)=>Math.atan2(x,-y)/R;
const dist=(a,b)=>Math.hypot(a.x-b.x,a.y-b.y);
function remote(sim,obs,line,me,e,ctx){
 const p=me.my_rc_missile, s=ctx.maze.s;
 const v=angle(p.vx,p.vy), near=dist(me,p)/s, targetDist=dist(e,p)/s;
 const direct=ctx.open(p,e,s*.012);
 const m=ctx.motion.get(e.id);
 let target=e;
 if(m&&direct){
   const lead=Math.min(9,targetDist*7.3);
   const q={x:e.x+m.ux*lead*.67,y:e.y+m.uy*lead*.67};
   if(ctx.open(e,q,s*.08))target=q;
 }
 const w=ctx.waypoint(p,target,.042);
 const aim=angle(w.x-p.x,w.y-p.y);
 const desired=aim+Math.max(-53,Math.min(53,wrap(aim-v)*.80));
 const d=wrap(desired-p.angle), plain=d<-8?L:d>8?T:0;
 if(obs.tick%2&&near>.79&&targetDist>.70)return plain;
 if(targetDist>3.75&&near>1.1&&direct)return plain;
 const idx=obs.tanks.findIndex(t=>t.id===me.id);
 sim.load_obs(line);
 if(!sim.save_slot(8))return plain;
 let best=plain,val=-Infinity;
 const N=near<.78?5:targetDist<2.4?5:4;
 const hitEnemy=(id)=>obs.tanks.some(t=>t.id===id&&t.alive&&t.id!==me.id&&(me.team==null||t.team!==me.team));
 for(const k of [plain,0,L,T].filter((x,i,a)=>a.indexOf(x)===i)){
   sim.restore_slot(8);
   const row=Array(obs.tanks.length).fill(0); row[idx]=k;
   const state=sim.step_n(row,N);
   const hits=state.hits||[];
   if(hits.some(h=>h.owner===me.id&&h.victim!==me.id&&!hitEnemy(h.victim)))continue;
   let score=hits.some(h=>h.victim===me.id)?-120:0;
   if(hits.some(h=>h.owner===me.id&&hitEnemy(h.victim)))score+=24;
   const q=(state.projectiles||[]).find(z=>z.kind==='remote'&&z.owner===me.id);
   if(!q){
     if(score>val){val=score;best=k;}
     continue;
   }
   const r=dist(q,me)/s, motionAngle=angle(q.vx,q.vy);
   const p2=ctx.waypoint(q,target,.035), pd=dist(q,p2)/s, dir=angle(p2.x-q.x,p2.y-q.y);
   const mirrorAngle=angle(me.x-q.x,me.y-q.y);
   const rc=ctx.maze.index(q.x,q.y), ec=ctx.maze.index(target.x,target.y);
   score-=ctx.maze.routes[rc].ds[ec]*.50+pd*.62+Math.abs(wrap(dir-motionAngle))*.0075;
   score-=r<.78&&Math.abs(wrap(mirrorAngle-motionAngle))<44?3.50*(.88-r):0;
   if(k===plain)score+=.09;
   if(score>val){val=score;best=k;}
 }
 return best;
}
function fragRisk(obs,me,ctx){
 const s=ctx.maze.s;
 const r=obs.projectiles.filter(p=>p.kind==='frag'&&p.owner!==me.id&&dist(me,p)<s*1.24);
 let blast=null,weight=-Infinity;
 for(const p of r){
   for(let j=0;j<=5;j++){
     const q={x:p.x+p.vx*j,y:p.y+p.vy*j};
     if(j&&!ctx.open(p,q))break;
     const d=dist(me,q)/s;
     if(d>1.1)continue;
     if(!ctx.open(me,q)&&d>.45)continue;
     const value=1.32-d-j*.046;
     if(value>weight){weight=value;blast=q;}
   }
 }
 for(const e of obs.events){
   if(e.kind!=='detonated'||!['frag','mine'].includes(e.weapon))continue;
   if(dist(me,e)>s*1.40||!ctx.open(me,e))continue;
   if(.55>weight){weight=.55;blast=e;}
 }
 return blast;
}
module.exports={remote,fragRisk};
