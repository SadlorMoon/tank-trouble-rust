#!/usr/bin/env python3
"""梯间回声 v1. Public observations; all geometry normalized by cell width."""
import json
import math
import sys
from collections import deque
from time import perf_counter
from sim_client import SimClient

sin, cos, atan2, hypot, sqrt = math.sin, math.cos, math.atan2, math.hypot, math.sqrt
RAD = math.pi/180
DEG = 1/RAD
H = 7
sim = SimClient()
sim.rules()
sin10 = [sin(i*10*RAD) for i in range(36)]
cos10 = [cos(i*10*RAD) for i in range(36)]
OUT = [dict(forward=bool(k&1),backward=bool(k&2),left=bool(k&4),right=bool(k&8),fire=bool(k&16)) for k in range(32)]
KIN = ((0,0,0),(1,.08,0),(2,-.05,0),(4,0,-1),(8,0,1),(5,.08,-1),(9,.08,1),(6,-.05,-1),(10,-.05,1))

def delta(a,b):
    return (a-b+180)%360-180

def heading(x,y,u,v):
    return atan2(u-x,y-v)*DEG

def clamp(x,lo,hi):
    return min(hi,max(lo,x))

def distseg2(x,y,x1,y1,x2,y2):
    a=x2-x1; b=y2-y1
    t=(a*(x-x1)+b*(y-y1))/(a*a+b*b+1e-14)
    t=0 if t<0 else 1 if t>1 else t
    return (x-x1-a*t)**2+(y-y1-b*t)**2

class Grid:
    def __init__(self,m):
        self.s=m['scale']; self.w=m['width']; self.h=m['height']
        self.t=m['wall_thickness']*.5/self.s
        self.segments=[]; self.adj=[]; self.cache={}
        blocked=set()
        w=self.w; h=self.h; s=self.s
        self.buckets=[[] for _ in range(w*h)]
        for x,y,u,v in m['walls']:
            x,y,u,v=round(x/s),round(y/s),round(u/s),round(v/s)
            x,u=min(x,u),max(x,u); y,v=min(y,v),max(y,v)
            q=(x-self.t,y-self.t,u+self.t,v+self.t)
            self.segments.append(q)
            for i in range(max(x-1,0),min(u+1,w-1)+1):
                for j in range(max(y-1,0),min(v+1,h-1)+1):
                    self.buckets[j*w+i].append(q)
            if x==u:
                for j in range(y,v): blocked.add((x-1,j,x,j))
            if y==v:
                for i in range(x,u): blocked.add((i,y-1,i,y))
        for y in range(h):
            for x in range(w):
                self.adj.append([v*w+u for u,v in ((x+1,y),(x-1,y),(x,y+1),(x,y-1))
                                 if 0<=u<w and 0<=v<h and (min(x,u),min(y,v),max(x,u),max(y,v)) not in blocked])

    def cell(self,x,y):
        i=int(x); j=int(y)
        return max(0,min(self.w-1,i))+self.w*max(0,min(self.h-1,j))

    def center(self,c):
        return (c%self.w+.5,c//self.w+.5)

    def wall(self,x,y,r=0):
        if x<0 or x>=self.w or y<0 or y>=self.h:
            return True
        for a,b,c,d in self.buckets[int(x)+int(y)*self.w]:
            if a-r<x<c+r and b-r<y<d+r:
                return True
        return False

    def clear(self,x,y,u,v,r=0):
        # Slab intersection with real wall rectangles, excluding no hidden state.
        a=u-x; b=v-y
        ii=1/a if abs(a)>1e-9 else None
        jj=1/b if abs(b)>1e-9 else None
        xl=min(x,u); xh=max(x,u); yl=min(y,v); yh=max(y,v)
        walls=self.buckets[self.cell((x+u)/2,(y+v)/2)] if abs(a)<1.2 and abs(b)<1.2 else self.segments
        for l,t,h,k in walls:
            l-=r; t-=r; h+=r; k+=r
            if l>xh or h<xl or t>yh or k<yl: continue
            en=0.; ex=1.
            if ii is not None:
                z=(l-x)*ii; zz=(h-x)*ii
                en=max(en,min(z,zz)); ex=min(ex,max(z,zz))
            if jj is not None:
                z=(t-y)*jj; zz=(k-y)*jj
                en=max(en,min(z,zz)); ex=min(ex,max(z,zz))
            if ex>=en: return False
        return True

    def distances(self,dst):
        cached=self.cache.get(dst)
        if cached is not None: return cached
        n=self.w*self.h; d=[999]*n
        d[dst]=0; todo=deque([dst])
        while todo:
            u=todo.popleft()
            for v in self.adj[u]:
                if d[v]==999:
                    d[v]=d[u]+1; todo.append(v)
        self.cache[dst]=d
        return d

    def waypoint(self,x,y,tx,ty):
        orig=self.cell(x,y); dst=self.cell(tx,ty)
        if orig==dst or self.clear(x,y,tx,ty,.21): return tx,ty
        d=self.distances(dst)
        opts=self.adj[orig]
        if not opts: return self.center(orig)
        u=min(opts,key=lambda t:(d[t],abs(self.center(t)[0]-tx)+abs(self.center(t)[1]-ty)))
        ix,iy=self.center(orig); ux,uy=self.center(u)
        # Move through an opening around its middle, instead of cutting a convex corner.
        if (ux!=ix and abs(y-iy)>.19) or (uy!=iy and abs(x-ix)>.19):
            ex=(ix+ux)*.5; ey=(iy+uy)*.5
            if not self.clear(x,y,ux,uy,.19):
                return ix+(ex-ix)*.31,iy+(ey-iy)*.31
        return ux,uy

    def projectile(self,x,y,vx,vy):
        u=x+vx; v=y+vy
        if not self.wall(u,v): return u,v,vx,vy
        okx=not self.wall(x-vx,v)
        oky=not self.wall(u,y-vy)
        if okx and not oky: vx=-vx
        elif oky and not okx: vy=-vy
        else: vx=-vx; vy=-vy
        u=x+vx; v=y+vy
        if not self.wall(u,v): return u,v,vx,vy
        return x,y,vx,vy

class Driver:
    def __init__(self):
        self.rnd=None; self.grid=None
        self.lastpos={}; self.stall=0; self.lastfire=-10000; self.lastact=0

    def set_round(self,o):
        self.rnd=o['round']; self.grid=Grid(o['maze']); self.lastpos={}
        self.stall=0; self.lastfire=-10000; self.lastsay=-10000; self.lastact=0
        self.mine_memory={}; self.lastintent=''; self.last_pr=None; self.stuck_until=-1
        self.last_target=None

    def normal_trace(self,x,y,a,owner,ticks):
        g=self.grid; r=a*RAD; dx=sin(r); dy=-cos(r)
        return sim.trace_bullet_hit((x+.28125*dx)*g.s,(y+.28125*dy)*g.s,dx*.09*g.s,dy*.09*g.s,owner,ticks)

    def foes_in_line(self,x,y,a,enemy,friend,vel,speed=.09,range_=4.0,width=.196,delay=1):
        g=self.grid; r=a*RAD; dx=sin(r); dy=-cos(r)
        ex0=x+.28125*dx; ey0=y+.28125*dy
        best=0.
        for u,v,tid,t in enemy:
            ux=u-x; vy=v-y
            along=ux*dx+vy*dy
            if along<.02 or along>range_+.35: continue
            vx,vy=vel.get(tid,(0,0))
            eta=min(13,max(1,delay+(along-.30)/speed))
            # Confident motion in open space, but braking/turning near walls is common.
            q=u+vx*eta*.64; p=v+vy*eta*.64
            if g.wall(q,p,.16): q,p=u,v
            d1=abs((q-x)*dy-(p-y)*dx)
            d0=abs(ux*dy-vy*dx)
            d=min(d1,d0+.045) if along<1.45 else d1
            if d>width or not g.clear(ex0,ey0,q,p): continue
            block=False
            for fx,fy,fid,_ in friend:
                f=(fx-x)*dx+(fy-y)*dy
                dv=abs((fx-x)*dy-(fy-y)*dx)
                fvx,fvy=vel.get(fid,(0,0))
                dw=abs((fx-x+min(12,f/speed)*fvx)*dy-(fy-y+min(12,f/speed)*fvy)*dx)
                if -.10<f<along+.4 and min(dv,dw)<.34 and g.clear(x,y,fx,fy):
                    block=True; break
            if block: continue
            score=4.7/(.75+along)-2.0*d
            best=max(best,score)
        return best

    def adopt_target(self,x,y,me,enemy,friend,o):
        g=self.grid; c=g.cell(x,y)
        # Keep close duels simple; otherwise favor reachable enemies or strong items.
        def tar(e):
            a,b,i,t=e
            r=g.distances(g.cell(a,b))[c]+.37*hypot(a-x,b-y)
            if g.clear(x,y,a,b): r=min(r,hypot(a-x,b-y)+.20)
            if i==self.last_target: r-=.24
            if t.get('control_locked'): r-=.28
            return r
        if enemy:
            e=min(enemy,key=tar); u,v,en,t=e; d=tar(e); self.last_target=en
        else:
            u,v=g.center(c); en=None; d=10.
        if enemy and me.get('weapon')=='bullet' and o.get('crates') and d>.80:
            vals={'laser':1.65,'shield':1.35,'death_ray':1.2,'frag':1.1,'gatling':.95,'homing':.52,'remote':.41,'mine':.75,'el_toro':.93}
            choices=[]
            for p in o['crates']:
                a=p['x']/g.s; b=p['y']/g.s
                i=g.cell(a,b); value=vals.get(p.get('weapon') or p.get('equip'),.5)
                if p.get('equip') and me.get('equipment'): continue
                q=g.distances(i)[c]+.8*hypot(x-a,y-b)-value
                if friend and min(hypot(fx-a,fy-b) for fx,fy,_,_ in friend)<hypot(x-a,y-b)-.5:
                    q+=.75
                if q<min(d+.25,5.3): choices.append((q,a,b))
            if choices:
                _,u,v=min(choices)
                return (*g.waypoint(x,y,u,v),None,'抢箱')
        return (*g.waypoint(x,y,u,v),en,'绕墙')

    def hazards(self,o,x,y,me,horizon):
        g=self.grid; s=g.s; ps=[[] for _ in range(horizon+1)]
        heavy=False
        for arr in (o.get('bullets',()),o.get('projectiles',())):
            for p in arr:
                px=p['x']/s; py=p['y']/s; vx=p['vx']/s; vy=p['vy']/s
                if (px-x)**2+(py-y)**2>3.35: continue
                kind=p.get('kind','bullet')
                if kind=='fragment' and not p.get('armed',True): continue
                if abs(vx)+abs(vy)<1e-8: continue
                left=p.get('ticks_left')
                if left is None: left=horizon
                bounced=False
                for i in range(1,min(horizon,left)+1):
                    if kind in ('fragment','gatling'):
                        px+=vx; py+=vy
                        if g.wall(px,py): break
                    else:
                        xx,yy,ux,uy=g.projectile(px,py,vx,vy)
                        bounced=bounced or vx!=ux or vy!=uy
                        px,py,vx,vy=xx,yy,ux,uy
                    if kind=='bullet' and i==1 and left==250 and p.get('owner')==me['id'] and not bounced:
                        continue
                    rad=.055 if kind in ('frag','remote','homing') else .010
                    weight=.52 if kind=='bullet' and (me.get('equipment') or {}).get('kind')=='shield' else 1.0
                    ps[i].append((px,py,rad,weight))
                    if i<=5 and (px-x)**2+(py-y)**2<.67: heavy=True
        for p in o.get('mines',()):
            if p.get('settled'):
                px=p['x']/s; py=p['y']/s
                if (x-px)**2+(y-py)**2<2.2:
                    self.mine_memory[(round(px,2),round(py,2))]=o['tick']+185
        if self.mine_memory:
            self.mine_memory={k:v for k,v in self.mine_memory.items() if v>=o['tick']}
        areas=[]
        for (px,py),expiry in self.mine_memory.items():
            if (x-px)**2+(y-py)**2<1.2: areas.append((px,py,.38,.75))
        lines=[]
        for layer in ('lasers','death_rays'):
            for p in o.get(layer,()):
                if layer=='lasers':
                    pts=[(a/s,b/s) for a,b in p['points']]
                    for (u,v),(q,r) in zip(pts,pts[1:]):
                        if distseg2(x,y,u,v,q,r)<2.5: lines.append((u,v,q,r,1,.22))
                elif p.get('owner')!=me['id']:
                    u,v=p['origin']; q,r=p['end']; u/=s; v/=s; q/=s; r/=s
                    if (q-u)**2+(r-v)**2<.1:
                        a=p['angle']*RAD
                        q=u+20*sin(a); r=v-20*cos(a)
                    k=max(1,16-p['tick']) if p['phase']=='charging' else 1
                    if k<=horizon and distseg2(x,y,u,v,q,r)<2.5:
                        lines.append((u,v,q,r,k,.27))
                        heavy=True
        return ps,areas,lines,heavy

    def predict(self,x,y,ai,mv,rot,turns,goal,ph,areas,lines,horizon,avoid_front=False):
        g=self.grid; risk=0.; worst=0.; forward_penalty=0.; first=(x,y,ai); bumps=0
        ox=x; oy=y
        for k in range(1,horizon+1):
            ar=rot if k<=turns else 0
            old=ai; ai=(ai+ar)%36
            dx=sin10[ai]; dy=-cos10[ai]
            xx=x+mv*(dx if ar==0 else (.6*dx+.4*sin10[old]))
            yy=y+mv*(dy if ar==0 else (.6*dy-.4*cos10[old]))
            if mv and not g.wall(xx,yy,.202):
                x,y=xx,yy
            elif mv:
                bumps+=1
                if not g.wall(xx,y,.198): x=xx
                elif not g.wall(x,yy,.198): y=yy
            if k==1: first=(x,y,ai)
            r=0.
            for u,v,radius,w in ph[k]:
                dx0=u-x; dy0=v-y
                if dx0*dx0+dy0*dy0>.30: continue
                along=dx0*dx+dy0*dy; across=dx0*dy-dy0*dx
                d=max(abs(along)-.221,abs(across)-.169)
                if 0<along<.309 and abs(across)<.052: d=min(d,-.023)
                d-=radius
                if d<.147: r=max(r,w*(.147-d)*16)
                if d<0: r+=w*(1.15-d*7)
            for u,v,a,w in areas:
                d2=(x-u)**2+(y-v)**2
                if d2<a*a: r+=w*(1-d2/(a*a))
            for u,v,q,p,after,rad in lines:
                if k<after: continue
                d2=distseg2(x,y,u,v,q,p)
                if d2<rad*rad: r+=3.3*(1-d2/(rad*rad))
            worst=max(worst,r*(1.06-.063*k))
            risk+=r*(.17-.012*k)
        tx,ty,aim,pref,pressure,hold=goal
        improvement=hypot(tx-ox,ty-oy)-hypot(tx-x,ty-y)
        # Align either the forward or reverse axis; preserve aim under pressure.
        ga=heading(x,y,tx,ty) if hypot(x-tx,y-ty)>.06 else ai*10
        err=min(abs(delta(ga,ai*10)),abs(delta(ga,ai*10+180))+.16*180)
        aimed=abs(delta(aim,ai*10))
        out=improvement*(4.1 if not hold else 1.0)-err*.010-aimed*pref-bumps*.041-worst-risk
        if hold and mv>0 and pressure<.58: out-=.32
        if avoid_front and mv>0: out-=.40
        return out,first,worst

    def probe(self,o,me,plans,h,vel,offensive=False):
        tanks=o['tanks']; myid=me['id']; pos=next(i for i,t in enumerate(tanks) if t['id']==myid)
        size=len(tanks); est=[0]*size
        if offensive:
            for i,t in enumerate(tanks):
                if i==pos or not t.get('alive'):continue
                vx,vy=vel.get(t['id'],(0,0))
                if vx*vx+vy*vy>.0008:
                    r=t['angle']*RAD
                    est[i]=1 if vx*sin(r)-vy*cos(r)>.012 else 2
        cases=[]
        for first,then,turns in plans:
            path=[]
            for i in range(h):
                row=est.copy()
                row[pos]=first if i==0 else (then[0] if i<turns else then[1])
                path.append(row)
            cases.append(path)
        return sim.probe(cases,watch=myid)

    def action(self,o,raw):
        now=perf_counter()
        tick=o['tick']; me=o['me']; me_id=o['my_id']
        if self.rnd!=o['round'] or tick==0: self.set_round(o)
        if not me.get('alive'): return 0,'',None
        g=self.grid; s=g.s
        x=me['x']/s; y=me['y']/s; a=me['angle']; ai=int((a+5)//10)%36
        enemy=[]; friend=[]; vel={}; last_xy=self.lastpos.get(me_id)
        for t in o['tanks']:
            if not t.get('alive'): continue
            tid=t['id']; tx=t['x']/s; ty=t['y']/s
            p=self.lastpos.get(tid)
            if p:
                vx=tx-p[0]; vy=ty-p[1]
                vel[tid]=(vx,vy)
            self.lastpos[tid]=(tx,ty)
            if tid==me_id: continue
            both=me.get('team') is not None and t.get('team')==me['team']
            (friend if both else enemy).append((tx,ty,tid,t))

        wp=me.get('weapon','bullet'); eq=(me.get('equipment') or {}).get('kind')
        latched=me.get('trigger_latched',False)
        m=me.get('my_rc_missile')
        say=None
        if m:
            px=m['x']/s; py=m['y']/s
            mc=g.cell(px,py)
            if enemy:
                u,v,_,_=min(enemy,key=lambda e:g.distances(g.cell(e[0],e[1]))[mc]+.40*hypot(e[0]-px,e[1]-py))
                if g.distances(g.cell(u,v))[mc]>0 and not g.clear(px,py,u,v,.03):
                    u,v=g.waypoint(px,py,u,v)
                vx=m['vx']/s; vy=m['vy']/s
                ang=m['angle']; velocity_heading=heading(0,0,vx,vy)
                desired=heading(px+vx,py+vy,u,v)
                desired+=clamp(delta(desired,velocity_heading),-39,39)*.59
                d=delta(desired,ang)
                return (8 if d>7 else 4 if d<-7 else 0),'遥控追击',None
            return 0,'遥控飞行',None
        if me.get('control_locked'):
            return 0,('死光蓄射' if wp=='death_ray' else '稳住'),None

        near=min(enemy,key=lambda e:(e[0]-x)**2+(e[1]-y)**2,default=None)
        dnear=hypot(near[0]-x,near[1]-y) if near else 99
        los=bool(near and dnear<4.4 and g.clear(x,y,*near[:2]))
        in_after=o.get('phase')=='aftermath' or not enemy
        tx,ty,tid,intent=self.adopt_target(x,y,me,enemy,friend,o)
        if in_after: intent='残局保命'; tx=x; ty=y
        aim=heading(x,y,tx,ty)
        if los and (dnear<2.10 or wp in ('laser','death_ray','gatling')) and intent!='抢箱':
            nx,ny,nid,_=near
            qv=vel.get(nid,(0,0))
            lead=min(9.,dnear/.09*.46)
            if wp in ('laser','death_ray'): lead=1.5 if wp=='laser' else 5.
            aim=heading(x,y,nx+lead*qv[0],ny+lead*qv[1])
            intent='侧身瞄准'
        if wp=='death_ray' and near and not in_after:
            aim=heading(x,y,near[0],near[1])
            intent='隔墙瞄准'
        if self.lastact&3 and last_xy and hypot(x-last_xy[0],y-last_xy[1])<.016:
            self.stall+=1
        else:
            self.stall=max(0,self.stall-2)
        if self.stall>8 and self.stuck_until<tick:
            self.stuck_until=tick+13
        if tick<self.stuck_until and not in_after:
            cx,cy=g.center(g.cell(x,y))
            tx,ty=cx,cy
            if hypot(cx-x,cy-y)<.12:
                tx+=.22*sin((a+60)*RAD); ty-=.22*cos((a+60)*RAD)
            intent='脱墙回中'

        ps,areas,lines,heavy=self.hazards(o,x,y,me,H)
        pref=.0
        if wp=='death_ray' and near: pref=.017
        elif los and intent!='抢箱' and dnear<2.65: pref=.016 if wp in ('laser','gatling') else .010
        hold=in_after or (los and dnear<.53)
        if in_after: pref=0.
        goal=(tx,ty,aim,pref,dnear,hold)
        avoid=wp=='bullet' and tick-self.lastfire<=2
        vals=[]
        for k,mv,rot in KIN:
            if avoid and k&1: continue
            turns=0 if rot==0 else 2 if abs(delta(aim,a))<38 else 3
            value,first,risk=self.predict(x,y,ai,mv,rot,turns,goal,ps,areas,lines,H,avoid)
            if k==self.lastact&15: value+=.036
            if hold and not (k&3):value+=.07
            if in_after and (k&3):value-=.11
            vals.append((value,k,first,risk,turns))
        vals.sort(reverse=True)
        chosen=vals[0]; fire=False; used=False
        # Only pack the observation into the physics SDK when a refinement would matter.
        have_sim=False
        def load():
            nonlocal have_sim
            if not have_sim:
                sim.load_obs(raw)
                have_sim=True
        if heavy and vals[0][3]>.30 and perf_counter()-now<.0055:
            # Compare exact short-step danger against stationary opponents, not future secrets.
            order=vals[:7]
            if not any(z[1]==0 for z in order): order=order[:6]+[next(z for z in vals if z[1]==0)]
            load()
            p=[(k,(k,k&3),max(1,turns)) for _,k,_,_,turns in order]
            probes=self.probe(o,me,p,7,vel)
            if len(probes)==len(order):
                chosen=max(zip(order,probes),key=lambda obj:obj[0][0]-(12-obj[1]['hit_tick']*.9 if obj[1]['hit_tick'] else 0))[0]
            if vals[0][3]>.68: intent='侧闪避弹'

        frag=me.get('my_frag'); gat=me.get('gatling') or {}
        if not in_after and wp=='frag' and frag and not latched:
            px=frag['x']/s; py=frag['y']/s
            nd=min((hypot(px-u,py-v) for u,v,_,_ in enemy if g.clear(px,py,u,v)),default=99.)
            fd=min([hypot(px-x,py-y) if g.clear(px,py,x,y) else 99.]+[hypot(px-u,py-v) for u,v,_,_ in friend if g.clear(px,py,u,v)])
            if frag.get('can_detonate',True) and ((nd<.86 and fd>max(.71,nd+.32)) or (fd>.67 and nd<1.05 and hypot(px-x,py-y)<.98)):
                fire=True; intent='破片引爆'

        if wp=='gatling' and gat.get('spinning') and not in_after:
            fire=bool(gat.get('shots_left',1)>0 and (gat.get('active') or gat.get('warmup_left',0)>0 or self.lastact&16))
            if fire: intent='加特林压制'

        active=frag or m or me.get('my_death_ray') or (wp=='gatling' and gat.get('spinning'))
        # Homing missiles are public; do not waste detailed aim searches after launching.
        if wp in ('homing','laser') and any(p.get('owner')==me_id and p.get('kind')=='homing' for p in o.get('projectiles',())): active=True
        if wp=='laser' and any(p.get('owner')==me_id for p in o.get('lasers',())): active=True
        enemy_ids={i for _,_,i,_ in enemy}; friend_ids={i for _,_,i,_ in friend}
        ammo=me.get('live_bullets',0)<me.get('max_bullets',5)
        if not in_after and not active and not latched and (wp!='bullet' or ammo) and perf_counter()-now<.006:
            # At most one trajectory per heading; prioritize accurate bursts, never shoot into a friend.
            candidates=[]; tried=set()
            for row in vals[:8]:
                value,k,(cx,cy,ca),risk,turns=row
                if chosen[3]+.65<risk: continue
                if ca in tried:continue
                tried.add(ca)
                aa=ca*10
                face=abs(delta(aa,aim))
                sd=self.foes_in_line(cx,cy,aa,enemy,friend,vel,
                                     speed=1.4 if wp=='laser' else .105 if wp=='gatling' else .09,
                                     range_=11 if wp=='laser' else 4.0,
                                     width=.22 if wp in ('laser','gatling') else .193,
                                     delay=10 if wp=='gatling' else 1)
                attack=0.
                if wp=='bullet' and eq!='el_toro':
                    reach=dnear<2.65 or (tick%4==me_id%4 and dnear<4.0)
                    if not reach or (sd<=0 and (tick+me_id)%3 and face>40): continue
                    if dnear>.99 and k&1 and abs(delta(heading(x,y,tx,ty),aa))<42 and sd<1.7: continue
                    load()
                    tr=self.normal_trace(cx,cy,aa,me_id,34 if sd<=0 else 42)
                    hit=tr.get('hit_tank'); n=tr.get('ticks',99)
                    if hit in friend_ids or hit==me_id and n<20: continue
                    shield=tr.get('hit_shield')
                    if hit in enemy_ids and n<=28:
                        attack=max(.98+(28-n)*.048,sd*.93)
                        if tr.get('bounces',0)>0: attack*=.81
                    elif sd>0 and (not shield or not friend):
                        attack=sd*.71
                    # A near shield can take two hits; use direct approach from outside the blast.
                    if shield and sd>0 and dnear>.62: attack=max(attack,sd*.59)
                    if attack<.75: continue
                elif wp=='laser':
                    if dnear>7.:continue
                    if sd>0 or tick%3==0 and dnear<3.6:
                        load()
                        # Exact laser preview, two hypotheses: observed drift and stationary.
                        p=self.probe(o,me,[(k|16,(k&3,k&3),1)],8,vel,True)[0]
                        victims=[v['victim'] for v in p.get('hits',[]) if v.get('owner')==me_id and 'victim' in v]
                        if me_id in victims or friend_ids.intersection(victims) or p.get('hit_tick') and not enemy_ids.intersection(victims):continue
                        attack=3.1 if enemy_ids.intersection(victims) else sd*.58
                elif wp=='death_ray' and dnear<9.:
                    if face<11. and not any(abs(delta(heading(cx,cy,u,v),aa))<10. and hypot(cx-u,cy-v)<dnear+.65 for u,v,_,_ in friend):
                        load()
                        p=self.probe(o,me,[(k|16,(0,0),1)],18,vel,False)[0]
                        victims=[v['victim'] for v in p.get('hits',[]) if v.get('owner')==me_id and 'victim' in v]
                        if not friend_ids.intersection(victims) and not p.get('hit_tick'):
                            attack=(2.5 if enemy_ids.intersection(victims) else 0.)+max(0.,.92-face*.052)
                elif wp=='frag':
                    if sd>0 and dnear>.51: attack=sd*.90
                    elif dnear<2.50 and tick%4==0:
                        load()
                        tr=self.normal_trace(cx,cy,aa,me_id,26)
                        if tr.get('hit_tank') in enemy_ids: attack=1.0
                elif wp in ('homing','remote'):
                    if sd>0 and dnear>.55: attack=sd*.81
                    elif wp=='homing' and tick>105 and face<12 and dnear>1.25 and dnear<4.7:
                        rr=aa*RAD
                        if g.clear(cx,cy,cx+sin(rr)*.9,cy-cos(rr)*.9,.01):
                            attack=.60
                    elif wp=='remote' and tick>130 and not los and not heavy and face<8 and dnear>1.6 and dnear<4.5:
                        rr=aa*RAD
                        if g.clear(cx,cy,cx+sin(rr)*.66,cy-cos(rr)*.66,.0):
                            attack=.65
                elif wp=='gatling':
                    if sd>0 and dnear>.52: attack=sd*.68
                elif wp=='mine':
                    if k&1 and tick-self.lastfire>22 and me.get('mines_left') and (dnear<2.8 or tick>105):
                        if not any(hypot(cx-u,cy-v)<.85 for u,v,_,_ in friend): attack=.91
                elif eq=='el_toro':
                    # Aligned open charge lane; avoid teammates and premature collisions.
                    if sd>0 and .75<dnear<2.60 and face<8:
                        attack=sd*.66
                if attack>0:
                    # Fire from the safest of the geometrically plausible actions.
                    candidates.append((value+attack,row))
                if perf_counter()-now>.009: break
            if candidates and max(candidates)[0]>chosen[0]+.36:
                chosen=max(candidates)[1]
                fire=True
                intent={'bullet':'普通弹截线' if eq!='el_toro' else '蛮牛冲锋','laser':'激光折射',
                        'death_ray':'死光封线','frag':'发射破片','homing':'放出追踪','remote':'放出遥控',
                        'gatling':'预热压制','mine':'行进布雷'}.get(wp,'开火')
        move=chosen[1]
        act=move|(16 if fire else 0)
        if fire and not self.lastact&16: self.lastfire=tick
        self.lastact=act
        if me.get('team') is not None:
            if tick==0: say='我走最近通道，先看弹线'
            elif tick-self.lastsay>=24:
                if fire: say='我在开火，别穿过我的枪线'
                elif intent=='侧闪避弹': say='近处有弹，先找掩护'
                elif intent=='抢箱': say='我去拿附近的箱子'
                elif in_after and self.lastintent!='残局保命': say='敌方已清，先躲残弹'
            if say: self.lastsay=tick
        self.lastintent=intent
        return act,intent,say

def main():
    driver=Driver()
    inp=sys.stdin.buffer; out=sys.stdout.buffer
    dumps=json.dumps; loads=json.loads
    errct=0
    for raw in inp:
        o=loads(raw)
        if o['type']=='end': break
        if o['type']!='tick': continue
        try:
            act,thought,say=driver.action(o,raw)
        except Exception as exc:
            if errct<5:
                print(f'round={o.get("round")} tick={o.get("tick")}: {exc!r}',file=sys.stderr,flush=True)
            errct+=1
            act,thought,say=0,'稳住',None
        a=dict(OUT[act],round=o['round'],tick=o['tick'],thought=thought)
        if say:a['say']=say
        out.write(dumps(a,ensure_ascii=False,separators=(',',':')).encode()+b'\n')
        out.flush()

if __name__=='__main__':
    main()
