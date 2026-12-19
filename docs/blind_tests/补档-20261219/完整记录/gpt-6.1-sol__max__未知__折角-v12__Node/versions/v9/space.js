'use strict';
// Cheap geometric margins for choosing *between* plans; official SDK probe still decides predicted deaths.
// Only current public projectiles and wall rectangles are read here.
const R=Math.PI/180, F=1,B=2,L=4,T=8, FIRE=16;
const lookup=new WeakMap();
function local(maze){
 let a=lookup.get(maze);
 if(a)return a;
 const {w,h,s,box}=maze;
 a=Array.from({length:w*h},()=>[]);
 for(const b of box){
   const loX=Math.max(0,Math.floor((b[0]-s*.62)/s)),hiX=Math.min(w-1,Math.floor((b[2]+s*.62)/s));
   const loY=Math.max(0,Math.floor((b[1]-s*.62)/s)),hiY=Math.min(h-1,Math.floor((b[3]+s*.62)/s));
   for(let r=loY;r<=hiY;r++)for(let c=loX;c<=hiX;c++)a[r*w+c].push(b);
 }
 lookup.set(maze,a);
 return a;
}
function meet(b,x,y,dx,dy,maxT){
 let tx=-Infinity, ty=-Infinity, qx=Infinity,qy=Infinity;
 if(Math.abs(dx)<1e-9){if(x<b[0]||x>b[2])return null;}
 else{const p=(b[0]-x)/dx,q=(b[2]-x)/dx;tx=Math.min(p,q);qx=Math.max(p,q);}
 if(Math.abs(dy)<1e-9){if(y<b[1]||y>b[3])return null;}
 else{const p=(b[1]-y)/dy,q=(b[3]-y)/dy;ty=Math.min(p,q);qy=Math.max(p,q);}
 const t=Math.max(tx,ty);
 if(t<1e-7||t>maxT||t>Math.min(qx,qy))return null;
 return [t,tx>=ty?1:2];
}
function flight(maze,from,H,all){
 let x=from.x,y=from.y,vx=from.vx,vy=from.vy;
 let max=Math.min(H,from.ticks_left??H);
 const reflex=from.kind!=='fragment', type=from.kind||'bullet';
 const list=local(maze), weight=type==='fragment'?.73:(type==='frag'?1.14:1.0);
 for(let j=0;j<max;j++){
   let dx=vx,dy=vy;
   for(let bounce=0;bounce<2;bounce++){
     let best=1,n=0;
     for(const b of list[maze.index(x,y)]){
       const hit=meet(b,x,y,dx,dy,best);
       if(hit){best=hit[0];n=hit[1];}
     }
     const xx=x+dx*best,yy=y+dy*best;
     if(!(from.ticks_left===250&&j===0&&from.skipOwner&&!n))
       all[j].push([x,y,xx,yy,weight,type,from.owner]);
     x=xx;y=yy;
     if(!n)break;
     if(!reflex)return;
     const frac=1-best;
     dx*=frac;dy*=frac;
     if(n===1){vx=-vx; dx=-dx;x+=Math.sign(vx)*maze.s*.0004;}
     else{vy=-vy;dy=-dy;y+=Math.sign(vy)*maze.s*.0004;}
     if(frac<.001)break;
   }
 }
}
function prepare(o,me,maze,H,maxProj=25){
 const rr=Array.from({length:H},()=>[]);
 const {s}=maze;
 const all=o.bullets.concat(o.projectiles.filter(d=>d.kind!=='fragment'||d.armed));
 const cand=[];
 for(const b of all){
   const x=b.x-me.x,y=b.y-me.y,r=(x*x+y*y)/(s*s);
   if(r>(b.kind==='fragment'?2.65:2.40)**2)continue;
   const v=Math.hypot(b.vx,b.vy);
   if(v<.002*s)continue;
   const closing=-(x*b.vx+y*b.vy)/(s*v);
   cand.push({b,rank:r-(closing>0?closing*.38:0)});
 }
 cand.sort((a,b)=>a.rank-b.rank);
 for(let i=0;i<Math.min(cand.length,maxProj);i++){
   const b=cand[i].b;flight(maze,{...b,skipOwner:b.owner===me.id},H,rr);
 }
 return rr;
}
function poseClear(p,maze,list,turret){
 const s=maze.s, sn=Math.sin(p.a*R), cs=Math.cos(p.a*R);
 const halfW=.170*s, halfL=.224*s;
 const lx=halfW*Math.abs(cs)+halfL*Math.abs(sn),ly=halfW*Math.abs(sn)+halfL*Math.abs(cs);
 const ux=p.x+sn*turret*s,uy=p.y-cs*turret*s;
 for(const b of list[maze.index(p.x,p.y)]){
   if(ux>=b[0]&&ux<=b[2]&&uy>=b[1]&&uy<=b[3])return false;
   if(p.x+lx<=b[0]||p.x-lx>=b[2]||p.y+ly<=b[1]||p.y-ly>=b[3])continue;
   // Separating axis checks for the rotated rectangle against the wall rectangle.
   const dx=(b[0]+b[2])*.5-p.x,dy=(b[1]+b[3])*.5-p.y;
   const bw=(b[2]-b[0])*.5,bh=(b[3]-b[1])*.5;
   if(Math.abs(dx*cs+dy*sn)>halfW+bw*Math.abs(cs)+bh*Math.abs(sn))continue;
   if(Math.abs(dx*sn-dy*cs)>halfL+bw*Math.abs(sn)+bh*Math.abs(cs))continue;
   return false;
 }
 return true;
}
function move(me,mask,maze,list,turret){
 const delta=mask&L?-10:mask&T?10:0;
 const d=(mask&F?.080:mask&B?-.050:0)*maze.s;
 const aim=me.a+delta, path=me.a+delta*.58;
 const dx=Math.sin(path*R)*d,dy=-Math.cos(path*R)*d;
 let next={x:me.x+dx,y:me.y+dy,a:aim};
 if(poseClear(next,maze,list,turret))return next;
 next={x:me.x,y:me.y,a:aim};
 if(!poseClear(next,maze,list,turret))next.a=me.a;
 const h={x:me.x+dx*.88,y:me.y,a:next.a};
 const v={x:me.x,y:me.y+dy*.88,a:next.a};
 if(Math.abs(dx)>Math.abs(dy)){
   if(Math.abs(dx)>0.0001&&poseClear(h,maze,list,turret))return h;
   if(Math.abs(dy)>0.0001&&poseClear(v,maze,list,turret))return v;
 }else{
   if(Math.abs(dy)>0.0001&&poseClear(v,maze,list,turret))return v;
   if(Math.abs(dx)>0.0001&&poseClear(h,maze,list,turret))return h;
 }
 return next;
}
function margin(me,maze,rr,rows,idx,goal){
 const {s}=maze,list=local(maze); const turret=me.weapon==='mine'?.223:me.weapon==='laser'?.348:.300;
 let old={x:me.x,y:me.y,a:me.angle},cost=0,danger=0,wantMove=0,doneMove=0;
 for(let j=0;j<rows.length;j++){
   const key=rows[j][idx];
   const p=move(old,key,maze,list,turret);
   if(key&3){wantMove++;if((p.x-old.x)**2+(p.y-old.y)**2>s*s*.0007)doneMove++;}
   const sn=Math.sin(p.a*R),cs=Math.cos(p.a*R);
   let risk=0;
   for(const b of rr[j]){
     if(Math.max(b[0],b[2])<p.x-s*.64||Math.min(b[0],b[2])>p.x+s*.64||
        Math.max(b[1],b[3])<p.y-s*.64||Math.min(b[1],b[3])>p.y+s*.64)continue;
     const x=(old.x*.23+p.x*.77),y=(old.y*.23+p.y*.77),ux=b[2]-b[0],uy=b[3]-b[1];
     const d2=ux*ux+uy*uy, t=Math.max(0,Math.min(1,d2>1e-8?((x-b[0])*ux+(y-b[1])*uy)/d2:0));
     const dx=b[0]+t*ux-x,dy=b[1]+t*uy-y;
     const lat=Math.abs(dx*cs+dy*sn)/s,lon=Math.abs(dx*sn-dy*cs)/s;
     // Wide margin near the hull, including a smaller second window in front for the muzzle.
     const scaled=Math.max(lat/.185,lon/.245);
     let f=Math.max(0,1.83-scaled)*b[4];
     if(dx*sn-dy*cs>0 && lat<.105 && lon<.37) f=Math.max(f,.40*b[4]);
     risk=Math.max(risk,f);
   }
   danger=Math.max(danger,risk);
   cost+=risk/(1+j*.12);
   old=p;
 }
 let advance=0;
 if(goal)advance=(Math.hypot(goal.x-me.x,goal.y-me.y)-Math.hypot(goal.x-old.x,goal.y-old.y))/s;
 return {cost:cost+.18*danger, advance, stall:wantMove?1-doneMove/wantMove:0};
}

function navigation(me,maze,goal,base,stalled){
 const s=maze.s,l=local(maze),turret=me.weapon==='laser'?.347:me.weapon==='mine'?.223:.30;
 const d0=Math.hypot(me.x-goal.x,me.y-goal.y);
 if(d0<s*.15)return base;
 const actAngle=(x,y)=>Math.atan2(x,-y)/R;
 const wrap=a=>((a+540)%360)-180;
 function steer(p){
   let d=wrap(actAngle(goal.x-p.x,goal.y-p.y)-p.a);
   const rev=Math.abs(d)>117;
   if(rev)d=wrap(d+180);
   return (d<-5?L:d>5?T:0)|(Math.abs(d)<48?(rev?B:F):0);
 }
 const opts=[base,F,B,L,T,F|L,F|T,B|L,B|T].filter((v,i,a)=>a.indexOf(v)===i);
 let best=base,val=-Infinity;
 for(let i=0;i<opts.length;i++){
   const first=opts[i];
   let p={x:me.x,y:me.y,a:me.angle}, moved=0;
   for(let j=0;j<8;j++){
     const k=j===0?first:j<=2&&stalled>=3?first:steer(p);
     const q=move(p,k,maze,l,turret);
     moved+=Math.hypot(q.x-p.x,q.y-p.y)/s;
     p=q;
   }
   const d=Math.hypot(p.x-goal.x,p.y-goal.y)/s;
   const a0=wrap(actAngle(goal.x-p.x,goal.y-p.y)-p.a);
   const a=Math.min(Math.abs(a0),Math.abs(wrap(a0+180))+18);
   let score=(d0/s-d)*4.0-a*.009+(first===base?.11:0);
   if(stalled>=3)score+=Math.min(.40,moved)*1.3;
   if(moved<.06&&d>.5)score-=.55;
   if(first&3)score+=.035;
   if(score>val){val=score;best=first;}
 }
 return best;
}
module.exports={prepare,margin,navigation};

