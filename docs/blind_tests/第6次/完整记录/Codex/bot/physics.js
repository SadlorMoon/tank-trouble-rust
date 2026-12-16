'use strict';

const RAD = Math.PI / 180;
const F = 1, B = 2, L = 4, R = 8, FIRE = 16;
const MOVES = [0, F, B, L, R, F|L, F|R, B|L, B|R];
const wrap = a => (a % 360 + 360) % 360;
const diff = (a, b) => ((a - b + 540) % 360) - 180;
const angle = (x, y) => wrap(Math.atan2(x, -y) / RAD);
const dist = (a, b) => Math.hypot(a.x-b.x, a.y-b.y);
const square = x => x*x;
const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
const sin = Array.from({length: 360}, (_, i) => Math.sin(i*RAD));
const cos = Array.from({length: 360}, (_, i) => Math.cos(i*RAD));
const mux = 0.28125;

class Maze {
  constructor(data) {
    this.s = data.scale;
    this.w = data.width;
    this.h = data.height;
    const half = data.wall_thickness/2;
    this.boxes = data.walls.map(([x,y,a,b]) => {
      const unit = n => half ? Math.floor(n) : n;
      return [(unit(Math.min(x,a))-half)/this.s,(unit(Math.min(y,b))-half)/this.s,
              (unit(Math.max(x,a))+half)/this.s,(unit(Math.max(y,b))+half)/this.s];
    });
    this.local = [];
    this.near = [];
    this.edges = [];
    this.cells = [];
    const walls = new Set();
    for (const [x,y,a,b] of data.walls) {
      const xx=Math.round(Math.min(x,a)/this.s), yy=Math.round(Math.min(y,b)/this.s);
      walls.add(`${xx},${yy},${x===a?'v':'h'}`);
    }
    const pad = .39;
    for (let y=0;y<this.h;y++) for (let x=0;x<this.w;x++) {
      this.cells.push({x:x+.5,y:y+.5});
      this.local.push(this.boxes.filter(b => b[0]<=x+1 && b[2]>=x && b[1]<=y+1 && b[3]>=y));
      this.near.push(this.boxes.filter(b => b[0]<=x+1+pad && b[2]>=x-pad && b[1]<=y+1+pad && b[3]>=y-pad));
      const i=y*this.w+x, neighbors=[];
      if (x>0 && !walls.has(`${x},${y},v`)) neighbors.push(i-1);
      if (x+1<this.w && !walls.has(`${x+1},${y},v`)) neighbors.push(i+1);
      if (y>0 && !walls.has(`${x},${y},h`)) neighbors.push(i-this.w);
      if (y+1<this.h && !walls.has(`${x},${y+1},h`)) neighbors.push(i+this.w);
      this.edges.push(neighbors);
    }
    this.routes = this.cells.map((_, start) => {
      const distances=new Int16Array(this.cells.length).fill(1000), queue=[start];
      distances[start]=0;
      for (let q=0;q<queue.length;q++) for (const n of this.edges[queue[q]]) {
        if (distances[n]===1000) { distances[n]=distances[queue[q]]+1; queue.push(n); }
      }
      return distances;
    });
  }

  cell(x,y) {
    return clamp(Math.floor(y),0,this.h-1)*this.w+clamp(Math.floor(x),0,this.w-1);
  }

  pointWall(x,y) {
    for (const b of this.local[this.cell(x,y)]) {
      if (x>=b[0] && x<=b[2] && y>=b[1] && y<=b[3]) return true;
    }
    return false;
  }

  // Ray against the axis-aligned wall rectangles. The two axes also give the bounce direction.
  ray(x,y,dx,dy,limit,pad=0) {
    let n=limit, rx=false, ry=false;
    const minX=Math.min(x,x+dx*limit), maxX=Math.max(x,x+dx*limit);
    const minY=Math.min(y,y+dy*limit), maxY=Math.max(y,y+dy*limit);
    const ix=Math.abs(dx)<1e-9?null:1/dx, iy=Math.abs(dy)<1e-9?null:1/dy;
    const boxes=limit<.29 && pad<.08 ? this.near[this.cell(x,y)] : this.boxes;
    for (const b of boxes) {
      const l=b[0]-pad, t=b[1]-pad, r=b[2]+pad, bot=b[3]+pad;
      if (r<minX || l>maxX || bot<minY || t>maxY) continue;
      if ((ix===null && (x<l || x>r)) || (iy===null && (y<t || y>bot))) continue;
      const p=ix===null?-Infinity:((dx>0?l:r)-x)*ix;
      const q=iy===null?-Infinity:((dy>0?t:bot)-y)*iy;
      const entry=Math.max(p,q);
      if (entry < -1e-6 || entry > n+1e-8) continue;
      const exit=Math.min(ix===null?Infinity:((dx>0?r:l)-x)*ix,iy===null?Infinity:((dy>0?bot:t)-y)*iy);
      if (exit<entry) continue;
      if (entry<n-1e-8) { rx=false; ry=false; }
      n=Math.max(0,entry);
      rx ||= p>=q-1e-8;
      ry ||= q>=p-1e-8;
    }
    return {n,rx,ry};
  }

  clear(x,y,xx,yy,pad=0) {
    const d=Math.hypot(xx-x,yy-y);
    if (d<1e-7) return true;
    return this.ray(x,y,(xx-x)/d,(yy-y)/d,d,pad).n>=d-1e-6;
  }

  route(a,b,pad=.19) {
    const from=this.cell(a.x,a.y), to=this.cell(b.x,b.y);
    const d=this.routes[to];
    if (from===to || this.clear(a.x,a.y,b.x,b.y,pad)) return {x:b.x,y:b.y,d:dist(a,b)};
    let i=from, goal=this.cells[from];
    for (let k=0;k<4;k++) {
      let next=-1, tie=Infinity;
      for (const n of this.edges[i]) if (d[n]<d[i]) {
        const p=this.cells[n];
        const score=dist(a,p)+.12*dist(p,b);
        if (score<tie) { tie=score; next=n; }
      }
      if (next<0) break;
      const p=this.cells[next];
      if (!this.clear(a.x,a.y,p.x,p.y,pad)) break;
      goal=p; i=next;
    }
    return {x:goal.x,y:goal.y,d:d[i]+dist(a,goal)};
  }
}

const body = [
  [-30.5,-40.5],[-15.25,-40.5],[15.25,-40.5],[30.5,-40.5],
  [-30.5,40.5],[-15.25,40.5],[0,40.5],[15.25,40.5],[30.5,40.5],
  ...[-27,-13.5,0,13.5,27].flatMap(y=>[[-30.5,y],[30.5,y]])
];
const nose = {
  bullet:[[-7.5,-53.28125],[7.5,-53.28125]],
  frag:[[-7.5,-55],[7.5,-55]], gatling:[[-7.5,-58.203],[7.5,-58.203]],
  homing:[[-7.5,-60.534],[7.5,-60.534]], remote:[[-7.5,-68.062],[7.5,-68.062]],
  death_ray:[[-7.5,-50.309],[7.5,-50.309]], mine:[[-9.55,-34.513],[9.55,-34.513]],
  laser:[[-22.593,-48.6],[22.593,-48.6],[-15.25,-48.6],[15.25,-48.6],[0,-62.891],[0,-49.219]],
  toro:[[0,-40.5],[-35.8,-51.184],[35.8,-51.184]]
};
const probes=Object.fromEntries(Object.entries(nose).map(([weapon,front])=>[weapon,sin.map((_,a)=>{
  const points=[...body,...front].map(([x,y])=>[.0055*(x*cos[a]-y*sin[a]),.0055*(x*sin[a]+y*cos[a])]);
  return {points,left:Math.min(...points.map(p=>p[0])),right:Math.max(...points.map(p=>p[0])),
          top:Math.min(...points.map(p=>p[1])),bottom:Math.max(...points.map(p=>p[1]))};
})]));

function blocked(map,x,y,a,weapon) {
  const p=(probes[weapon]??probes.bullet)[a];
  for (const box of map.near[map.cell(x,y)]) {
    if (x+p.right<box[0] || x+p.left>box[2] || y+p.bottom<box[1] || y+p.top>box[3]) continue;
    for (const q of p.points) {
      const px=x+q[0], py=y+q[1];
      if (px>=box[0] && px<=box[2] && py>=box[1] && py<=box[3]) return true;
    }
  }
  return false;
}

// Integrate the five steering substeps. Only retry the individual substeps near a collision.
function drive(map,p,keys,weapon) {
  const turn=keys&L?-2:keys&R?2:0;
  const v=keys&F?.016:keys&B?-.01:0;
  const snapped = a => (Math.floor((a+5)/10)*10)%360;
  if (!turn && !v) {
    const a=snapped(p.a);
    return a!==p.a && !blocked(map,p.x,p.y,a,weapon) ? {x:p.x,y:p.y,a} : p;
  }
  let x=p.x,y=p.y,a=p.a;
  if (turn && v) {
    for (let k=0;k<5;k++) { a=(a+turn+360)%360; x+=sin[a]*v; y-=cos[a]*v; }
  } else {
    a=(a+turn*5+360)%360;
    x+=sin[a]*v*5; y-=cos[a]*v*5;
  }
  if (!blocked(map,x,y,a,weapon)) {
    const b=snapped(a);
    return {x,y,a:blocked(map,x,y,b,weapon)?a:b};
  }
  x=p.x; y=p.y; a=p.a;
  for (let k=0;k<5;k++) {
    const na=(a+turn+360)%360;
    if (turn && !blocked(map,x,y,na,weapon)) a=na;
    if (v) {
      const dx=sin[a]*v, dy=-cos[a]*v;
      if (!blocked(map,x+dx,y+dy,a,weapon)) { x+=dx; y+=dy; }
      else if (dx && !blocked(map,x+dx,y,a,weapon)) x+=dx;
      else if (dy && !blocked(map,x,y+dy,a,weapon)) y+=dy;
    }
  }
  return {x,y,a};
}

function hull(x,y,p,pad=0) {
  const dx=x-p.x, dy=y-p.y;
  if (Math.abs(dx)>.34+pad || Math.abs(dy)>.34+pad) return false;
  const nx=sin[p.a], ny=-cos[p.a];
  const along=dx*nx+dy*ny, across=Math.abs(dx*(-ny)+dy*nx);
  return (across<=.16775+pad && along>=-.22275-pad && along<=.22275+pad) ||
         (across<=.045+pad && along<=.3025+pad && along>.22);
}

function rayPath(map,x,y,dx,dy,length,maxBounces) {
  const path=[];
  let d=0;
  for (let b=0;b<=maxBounces && d<length-1e-5;b++) {
    const hit=map.ray(x,y,dx,dy,length-d);
    if (hit.n>1e-6) path.push({x,y,dx,dy,n:hit.n,d,b});
    if (!hit.rx && !hit.ry) break;
    x+=dx*hit.n; y+=dy*hit.n; d+=hit.n;
    if (hit.rx) dx=-dx;
    if (hit.ry) dy=-dy;
    x+=dx*.001; y+=dy*.001; d+=.001;
  }
  return path;
}

function bulletStep(map,p) {
  const step=p.substeps;
  let {x,y,vx,vy}=p;
  const xx=x+vx, yy=y+vy, speed=Math.hypot(vx,vy);
  if (!speed || map.ray(x,y,vx/speed,vy/speed,speed).n>=speed) {
    if (!map.pointWall(xx,yy)) return {...p,x:xx,y:yy};
  }
  let bounced=false;
  for (let k=0;k<step;k++) {
    let dx=vx/step, dy=vy/step;
    if (map.pointWall(x+dx,y+dy)) {
      if (!p.bounce) return null;
      const flipX=!map.pointWall(x-dx,y+dy), flipY=!map.pointWall(x+dx,y-dy);
      if (flipX===flipY || flipX) { vx=-vx; dx=-dx; }
      if (flipX===flipY || flipY) { vy=-vy; dy=-dy; }
      if (map.pointWall(x+dx,y+dy)) { bounced=true; continue; }
      bounced=true;
    }
    x+=dx; y+=dy;
  }
  return {...p,x,y,vx,vy,bounced:p.bounced||bounced};
}

module.exports={F,B,L,R,FIRE,MOVES,RAD,sin,cos,mux,wrap,diff,angle,dist,square,clamp,Maze,drive,hull,rayPath,bulletStep};
