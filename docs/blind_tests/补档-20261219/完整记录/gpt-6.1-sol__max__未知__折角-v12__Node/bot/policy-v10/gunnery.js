'use strict';
// Normal-gun firing from legal one-tick poses. Uses the official trace for walls,
// then only adds a light straight-line lead for an opponent whose movement is visible.
const R=Math.PI/180,F=1,B=2,L=4,T=8,S=16;
const norm=a=>((a%360)+360)%360;
const diff=a=>((a+540)%360)-180;
const angle=(x,y)=>Math.atan2(x,-y)/R;
const dist=(a,b)=>Math.hypot(a.x-b.x,a.y-b.y);
function setupPose(me,k,s,open){
 const delta=k&L?-10:k&T?10:0;
 const a=norm(Math.round((me.angle+delta)/10)*10);
 const d=(k&F?.08:k&B?-.05:0)*s;
 const p={x:me.x+Math.sin((me.angle+delta*.58)*R)*d,y:me.y-Math.cos((me.angle+delta*.58)*R)*d,id:me.id,angle:a};
 if(d&& !open(me,p,s*.135))return null;
 return p;
}
function friendRisk(p,a,far,friends,motion,s,thin){
 const vx=Math.sin(a*R),vy=-Math.cos(a*R);
 for(const f of friends){
   const m=motion.get(f.id), dx=f.x-p.x,dy=f.y-p.y, fd=dx*vx+dy*vy;
   if(fd<.09*s||fd>(far+.46)*s)continue;
   let x=dx,y=dy;
   if(m){const n=Math.min(6,fd/(s*.09));x+=m.ux*n*.45;y+=m.uy*n*.45;}
   const dis=Math.abs(x*vy-y*vx)/s;
   const staticDis=Math.abs(dx*vy-dy*vx)/s;
   if(Math.min(dis,staticDis)<(thin?.23:.32))return true;
 }
 return false;
}
function tryLead(p,a,enemies,friends,motion,s,staticTra,open){
 const vx=Math.sin(a*R),vy=-Math.cos(a*R);
 let best=null;
 for(const e of enemies){
   const m=motion.get(e.id), d=dist(p,e)/s;
   if(!m||d<.40||d>2.79||e.equipment?.kind==='shield')continue;
   if(Math.hypot(m.ux,m.uy)<s*.025)continue;
   if(!open(p,e))continue;
   const k=(m.key&12)?.42:(m.key===m.oldKey?.81:.56);
   const x=e.x-p.x,y=e.y-p.y,den=.09*s-(m.ux*vx+m.uy*vy)*k;
   if(den<s*.018)continue;
   const t=(x*vx+y*vy-.28125*s)/den;
   if(t<.05||t>23)continue;
   const q={x:e.x+m.ux*k*t,y:e.y+m.uy*k*t};
   const per=Math.abs((q.x-p.x)*vy-(q.y-p.y)*vx)/s;
   if(per>.134||!open(e,q,s*.105)||!open(p,q,s*.018))continue;
   if(staticTra.hit_tank===p.id&&staticTra.ticks<=t+2)continue;
   if(friends.some(f=>f.id===staticTra.hit_tank)||friendRisk(p,a,t*.09+.30,friends,motion,s,false))continue;
   const value=t+8*per+2.9;
   if(!best||value<best.value)best={tr:{hit_tank:e.id,ticks:t,bounces:0},kind:'打提前量',value};
 }
 return best;
}
function fire(sim,o,line,me,enemies,friends,aimContext){
 const {s,open,motion,base,lastShot,close,los,safety,trace,lastAim}=aimContext;
 sim.load_obs(line);
 let best=null;
 const dirs=[base&12,0,L,T].filter((k,i,a)=>a.indexOf(k)===i);
 const moves=[0];
 if(los&&close<2.05){
   if(base&3)moves.push(base&3);
   else if(close<1.35)moves.push(B);
   if(close<.95&&!moves.includes(B))moves.push(B);
 }
 const ok=id=>enemies.find(e=>e.id===id);
 const budgetMax=o.tanks.length>4?6:9;
 let evaluated=0;
 const stock=me.max_bullets-me.live_bullets;
 const look=stock===1?16:stock===2?31:los?46:39;
 for(const mv of moves)for(const k of dirs){
   if(evaluated>=budgetMax||(evaluated>=3&&performance.now()-aimContext.started>5.8))break;
   if(mv===F&&o.tick-lastShot<=1)continue;
   const step=setupPose(me,k|mv,s,open);
   if(!step)continue;
   evaluated++;
   const a=step.angle, tr=trace(step,a,look);
   let select=null;
   const e=ok(tr.hit_tank);
   if(e&&!tr.hit_shield){
     const m=motion.get(e.id);
     let repeat=lastAim!=null&&Math.abs(diff(lastAim-a))<4&&o.tick-lastShot<5&&tr.ticks>9?1.25:0;
     let value=tr.ticks+(tr.bounces||0)*1.75+repeat;
     if(!tr.bounces&&m&&tr.ticks>5){
       const dx=Math.sin(a*R),dy=-Math.cos(a*R);
       value+=Math.min(4,Math.abs(m.ux*dy-m.uy*dx)*tr.ticks/s*7.2);
     }
     if(tr.bounces||!friendRisk(step,a,tr.ticks*.09+.28,friends,motion,s,true)){
       select={tr,kind:tr.bounces?'借墙打':'跟进直射',value};
     }
   }
   if(los && (!select||select.value>8)){
     const lead=tryLead(step,a,enemies,friends,motion,s,tr,open);
     if(lead&&(!select||lead.value<select.value-.45))select=lead;
   }
   if(!select&&tr.hit_shield&&los&&tr.hit_tank!==me.id){
     const e=enemies.find(e=>e.equipment?.kind==='shield'&&dist(me,e)<s*1.75&&open(me,e)&&
       Math.abs(diff(angle(e.x-step.x,e.y-step.y)-a))<12);
     if(e&&!friendRisk(step,a,dist(me,e)/s,friends,motion,s,false)){
       select={tr:{hit_tank:e.id,ticks:12,bounces:0},kind:'先拆护盾',value:15.5};
     }
   }
   if(select){
     const lastDelta=lastAim==null?180:Math.abs(diff(lastAim-a));
     if(stock===1&&(select.tr.ticks>9||select.tr.bounces>0&&select.tr.ticks>5))select=null;
     else if(stock===2&&select.tr.ticks>18&&close>1.05)select=null;
     else if(lastDelta<6&&o.tick-lastShot<8&&select.tr.ticks>10&&close>1.05)select=null;
   }
   if(select&&((o.tick-lastShot)>=3||select.tr.ticks<=7)){
     const act=k|mv|S;
     let quality=select.value+(k!==(base&12)?.65:0)+(mv===(base&3)?-.28:.28);
     if(close<.92&&mv===B)quality-=.50;
     if(!best||quality<best.quality)best={action:act,quality,kind:select.kind,angle:a,tr:select.tr};
   }
 }
 if(best)return best;
 // Occasionally look beyond the three immediate angles for a short bank shot.
 if(stock<3||performance.now()-aimContext.started>5.8||o.tick%4!==0||safety||close>2.85||o.tanks.length>4&&close>1.65)return null;
 let prep=null;
 for(const delta of [-40,-30,-20,20,30,40]){
   const a=norm(Math.round((me.angle+delta)/10)*10);
   const tr=trace(me,a,35);
   if(tr.hit_shield||!ok(tr.hit_tank)||tr.ticks>30)continue;
   const score=tr.ticks+Math.abs(delta)/10*3+(tr.bounces||0)*2;
   if(!prep||score<prep.quality)prep={action:delta<0?L:T,quality:score,kind:'寻折射角'};
 }
 return prep;
}
module.exports={fire};
