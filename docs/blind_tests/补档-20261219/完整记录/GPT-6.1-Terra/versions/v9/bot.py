#!/usr/bin/env python3
"""梯间回声 v9. Public observations; all geometry normalized by cell width."""
import json
import math
import sys
from collections import deque
from time import perf_counter
from sim_client import SimClient
from cohesion import Driver as TeamDriver

sin, cos, atan2, hypot, sqrt = math.sin, math.cos, math.atan2, math.hypot, math.sqrt
RAD = math.pi/180
DEG = 1/RAD
H = 9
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
        # Follow the SDK's seven ordinary-bullet substeps on the small fraction
        # of flight steps hitting walls rather than reflecting an entire tick early.
        dx=vx/7; dy=vy/7
        for _ in range(7):
            u=x+dx; v=y+dy
            if not self.wall(u,v):
                x,y=u,v; continue
            okx=not self.wall(x-dx,v)
            oky=not self.wall(u,y-dy)
            if okx and not oky: dx=-dx
            elif oky and not okx: dy=-dy
            else: dx=-dx; dy=-dy
            u=x+dx; v=y+dy
            if not self.wall(u,v): x,y=u,v
        return x,y,dx*7,dy*7

class Driver:
    def __init__(self):
        self.rnd=None; self.grid=None
        self.lastpos={}; self.stall=0; self.lastfire=-10000; self.lastact=0

    def set_round(self,o):
        self.rnd=o['round']; self.grid=Grid(o['maze']); self.lastpos={}
        self.stall=0; self.lastfire=-10000; self.lastsay=-10000; self.lastact=0
        self.mine_memory={}; self.lastintent=''; self.last_pr=None; self.stuck_until=-1
        self.last_target=None
        self.last_ballistic=-10000
        self.bank=None
        self.charge_dir=None
        self.opp_keys={}
        self.prev_aim={}
        self.rally=None
        self.last_focus=None
        self.laser_plan=None
        self.last_mine_tick=-1000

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


    def shelter(self,x,y,me,enemy,friend,o):
        """Protect a two-seat squad in multi-team fights; don't offer a free second target."""
        g=self.grid; c=g.cell(x,y); tick=o['tick']
        foreign={('solo',i) if t.get('team') is None else ('team',t['team']) for _,_,i,t in enemy}
        alive=len(enemy)
        if len(foreign)<2 or alive<3: self.rally=None; return None
        if friend and len(foreign)==2:
            g1={('solo',i) if t.get('team') is None else ('team',t['team']) for u,v,i,t in enemy if hypot(u-x,v-y)<2.85}
            if len(g1)<2:
                self.rally=None
                return None
        near=min(hypot(u-x,v-y) for u,v,_,_ in enemy)
        if me.get('weapon') in ('laser','death_ray') and near>1.1: return None
        # Replan sparingly unless an enemy closes in. Target only reachable public cells.
        if self.rally and self.rally[2]>=tick and near>1.75:
            u,v,_=self.rally
            return (*g.waypoint(x,y,u,v),'等夹击')
        gs=g.s
        opts={c}; border={c}
        for _ in range(3 if not friend else 2):
            border={j for z in border for j in g.adj[z]}-opts
            opts.update(border)
        own_team=me.get('team')
        ally=min(friend,key=lambda p:g.distances(g.cell(p[0],p[1]))[c]+.30*hypot(p[0]-x,p[1]-y),default=None)
        d_here=g.distances(c)
        enemy_cells=[(g.cell(u,v),u,v,t) for u,v,_,t in enemy]
        ac=g.cell(*ally[:2]) if ally else None
        crate_map={}
        for q in o.get('crates',()):
            wi=q.get('weapon') or q.get('equip')
            if wi in ('shield','laser','death_ray','frag'):
                a,b=q['x']/gs,q['y']/gs
                crate_map[g.cell(a,b)]=(a,b,wi)
        best=(-100.,x,y)
        for k in opts:
            u,v=g.center(k)
            dclear=11.; exposure=0.
            for ec,p,q,t in enemy_cells:
                d=g.distances(ec)[k]+.39*hypot(u-p,v-q)
                dclear=min(dclear,d)
                if d<4.15 and g.clear(u,v,p,q):
                    face=abs(delta(heading(p,q,u,v),t['angle']))
                    exposure+=(4.2-d)*(.29 if face>50 else .51)
            depth=d_here[k]
            value=min(dclear,4.8)*.59 - exposure*.62 - depth*.31
            if len(g.adj[k])<=1 and dclear<3.4: value-=.78
            if ac is not None:
                # Different firing lanes, still within a supporting cell or two.
                ad=g.distances(ac)[k]
                value-=.47*max(0,ad-2)+.28*(ad==0)
            if k in crate_map and me.get('weapon')=='bullet':
                a,b,wi=crate_map[k]
                if wi!='shield' or not me.get('equipment'):
                    u,v=a,b; value+=.87 if wi=='shield' else 1.35
            if k==c: value+=.17
            value-=.18*hypot(u-x,v-y)
            if value>best[0]:best=(value,u,v)
        _,u,v=best
        self.rally=(u,v,tick+9)
        return (*g.waypoint(x,y,u,v),'等夹击')

    def support_bias(self,x,y,ai,friend,enemy,tx,ty):
        if not friend or not enemy: return 0.
        g=self.grid; f=min(friend,key=lambda t:(t[0]-x)**2+(t[1]-y)**2)
        a,b,id_,t=f
        d=hypot(x-a,y-b)
        close=max(0.,.48-d)*1.03
        if .22<d<1.70 and g.clear(x,y,a,b):
            e=min(enemy,key=lambda e:(e[0]-a)**2+(e[1]-b)**2)
            if abs(delta(heading(a,b,x,y),t['angle']))<17:
                if d<hypot(e[0]-a,e[1]-b)+.40: close+=.54
            # Avoid getting pinned directly on top of a teammate's line.
            if hypot(e[0]-x,e[1]-y)<3.4:
                if distseg2(x,y,a,b,e[0],e[1])<.05 and d<1.05: close+=.28
        return close

    def hazards(self,o,x,y,me,horizon,enemy):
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
                    if i<=7 and (px-x)**2+(py-y)**2<(.93 if len(o['tanks'])<5 else .67): heavy=True
        for p in o.get('mines',()):
            if p.get('settled'):
                px=p['x']/s; py=p['y']/s
                if (x-px)**2+(y-py)**2<2.2:
                    self.mine_memory[(round(px,2),round(py,2))]=o['tick']+600
        if self.mine_memory:
            blasts=[(e['x']/s,e['y']/s) for e in o.get('events',()) if e.get('kind')=='detonated' and e.get('weapon')=='mine']
            self.mine_memory={k:v for k,v in self.mine_memory.items() if v>=o['tick'] and not any((k[0]-u)**2+(k[1]-p)**2<.008 for u,p in blasts)}
        areas=[]
        for (px,py),expiry in self.mine_memory.items():
            if (x-px)**2+(y-py)**2<1.2: areas.append((px,py,.40,1.45))
        for p in o.get('mines',()):
            if p.get('countdown') or p.get('detonation_left'):
                px=p['x']/s; py=p['y']/s
                if (x-px)**2+(y-py)**2<2 and g.clear(x,y,px,py):
                    areas.append((px,py,1.02,2.6))
        for p in o.get('projectiles',()):
            if p.get('kind')=='frag' and p.get('owner')!=me['id']:
                px=p['x']/s; py=p['y']/s
                if (x-px)**2+(y-py)**2<1.7 and g.clear(x,y,px,py):
                    areas.append((px,py,.79,1.38))
        lines=[]
        for layer in ('lasers','aimers','death_rays'):
            for p in o.get(layer,()):
                if layer in ('lasers','aimers'):
                    if layer=='aimers' and p.get('owner')==me['id']:continue
                    pts=[(a/s,b/s) for a,b in p['points']]
                    for (u,v),(q,r) in zip(pts,pts[1:]):
                        if distseg2(x,y,u,v,q,r)<1.50:
                            lines.append((u,v,q,r,1,.24 if layer=='lasers' else .17))
                elif p.get('owner')!=me['id']:
                    u,v=p['origin']; q,r=p['end']; u/=s; v/=s; q/=s; r/=s
                    if (q-u)**2+(r-v)**2<.1:
                        a=p['angle']*RAD
                        q=u+20*sin(a); r=v-20*cos(a)
                    k=max(1,16-p['tick']) if p['phase']=='charging' else 1
                    if k<=horizon and distseg2(x,y,u,v,q,r)<2.5:
                        lines.append((u,v,q,r,k,.27))
                        heavy=True
        # Soft incoming-fire hypotheses from what enemies actually expose this frame.
        # They steer movement before the first bullet exists, but are not judged as certain.
        for u,v,tid,t in enemy:
            d2=(u-x)**2+(v-y)**2
            te=(t.get('equipment') or {})
            if te.get('kind')=='el_toro' and te.get('phase') in ('charge','running') and d2<7.3:
                r=t['angle']*RAD; dx=sin(r); dy=-cos(r)
                n0=max(1,10-int(te.get('ticks') or 0)) if te['phase']=='charge' else 1
                for k in range(n0,horizon+1):
                    q=u+dx*(k-n0+1)*.16; p=v+dy*(k-n0+1)*.16
                    if not g.clear(u,v,q,p):break
                    ps[k].append((q,p,.14,1.35))
                if d2<3: heavy=True
            if not .20<d2<5.9 or t.get('control_locked') or not g.clear(u,v,x,y): continue
            theta=t['angle']
            err=delta(heading(u,v,x,y),theta)
            typ=t.get('weapon','bullet')
            if abs(err)>30 or typ not in ('bullet','frag','laser','gatling'): continue
            if typ=='bullet' and (t.get('live_bullets') or 0)>=5: continue
            inc=clamp(round(err/10)*10,-20,20)
            th=(theta+inc)*RAD; dx=sin(th); dy=-cos(th)
            if typ=='laser':
                k0=2+int(abs(inc)/10)
                for k in range(k0,min(horizon,k0+4)+1):
                    for l in (sqrt(d2)-.18,sqrt(d2)+.10):
                        ps[k].append((u+dx*l,v+dy*l,.022,.44))
                continue
            n0=2+int(abs(inc)/10)
            px=u+.28125*dx; py=v+.28125*dy; vx=dx*.09; vy=dy*.09
            for k in range(n0,horizon+1):
                px,py,vx,vy=g.projectile(px,py,vx,vy)
                ps[k].append((px,py,.015,.48 if typ=='bullet' else .36))
        return ps,areas,lines,heavy

    def predict(self,x,y,ai,mv,rot,turns,goal,ph,areas,lines,horizon,avoid_front=False,mv_after=None):
        g=self.grid; risk=0.; worst=0.; forward_penalty=0.; first=(x,y,ai); bumps=0
        ox=x; oy=y
        for k in range(1,horizon+1):
            ar=rot if k<=turns else 0
            stride=mv if k<=turns or mv_after is None else mv_after
            old=ai; ai=(ai+ar)%36
            dx=sin10[ai]; dy=-cos10[ai]
            xx=x+stride*(dx if ar==0 else (.6*dx+.4*sin10[old]))
            yy=y+stride*(dy if ar==0 else (.6*dy-.4*cos10[old]))
            if stride and not g.wall(xx,yy,.202):
                x,y=xx,yy
            elif stride:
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
        err=min(abs(delta(ga,ai*10)),abs(delta(ga,ai*10+180))+(39 if pressure<2.6 else 25))
        aimed=abs(delta(aim,ai*10))
        out=improvement*(3.75 if not hold else .95)-err*.010-aimed*pref-bumps*.043-worst*1.22-risk
        if hold and mv>0 and pressure<.58: out-=.32
        if pref>=.019 and mv<0 and abs(delta(aim,ai*10))>95: out-=.36
        if avoid_front and mv>0: out-=.40
        return out,first,worst

    def probe(self,o,me,plans,h,vel,offensive=False):
        tanks=o['tanks']; myid=me['id']; pos=next(i for i,t in enumerate(tanks) if t['id']==myid)
        size=len(tanks); est=[0]*size
        reacting={}
        if offensive:
            s=self.grid.s; ox=me['x']/s; oy=me['y']/s
            for i,t in enumerate(tanks):
                if i==pos or not t.get('alive'):continue
                est[i]=self.opp_keys.get(t['id'],0)
                if offensive==2 and (me.get('team') is None or t.get('team')!=me.get('team')):
                    u=t['x']/s; v=t['y']/s; dist=hypot(u-ox,v-oy)
                    if .33<dist<2.36 and t['weapon']=='bullet' and (t.get('live_bullets') or 0)<5 and self.grid.clear(u,v,ox,oy):
                        err=delta(heading(u,v,ox,oy),t['angle'])
                        if abs(err)<=43:
                            steps=min(4,max(0,round(abs(err)/10)))
                            reacting[i]=(steps,8 if err>0 else 4)
        cases=[]
        for first,then,turns in plans:
            path=[]
            for j in range(h):
                row=[k if j<2 else k&3 for k in est] if offensive else est.copy()
                for i,(steps,turn) in reacting.items():
                    row[i]=(turn if j<steps else 16 if (j-steps)%3==0 else 0)
                row[pos]=first if j==0 else (then[0] if j<turns else then[1])
                path.append(row)
            cases.append(path)
        return sim.probe(cases,watch=myid)


    def aim_laser(self,o,me,friend,enemy):
        """Exact bank-shot search on the public observation, with planned waits and turns."""
        n=len(o['tanks']); who=me['id']; idx=next(i for i,t in enumerate(o['tanks']) if t['id']==who)
        friendly={z[2] for z in friend}; enemies={z[2] for z in enemy}
        fam=[0,-1,1,-2,2,-3,3,-4,4]
        batch=[]
        for d in fam:
            plan=[]; hops=abs(d); turn=(4 if d<0 else 8)
            for j in range(12):
                keys=[0]*n
                if j<hops: keys[idx]=turn
                if j==max(0,hops-1): keys[idx]|=16
                plan.append(keys)
            batch.append(plan)
        out=[]
        for d,z in zip(fam,sim.probe(batch,watch=who)):
            if z.get('hit_tick'):continue
            our_hits=[p for p in z.get('hits',()) if p.get('owner')==who]
            if any(t['victim'] in friendly or t['victim']==who for t in our_hits):continue
            legit=[p['tick'] for p in our_hits if p.get('victim') in enemies]
            if legit:out.append((min(legit)+abs(d)*.75,d))
        if not out:return None
        _,turn=min(out)
        return ((me['angle']+turn*10)%360,o['tick']+max(2,abs(turn)+2))

    def evade_projectile(self,o,me,x,y):
        g=self.grid; s=g.s
        dangerous=[]
        for p in o.get('projectiles', ()):
            if p['kind'] not in ('homing','remote'):continue
            if p['kind']=='homing' and p.get('locked') and p.get('target') not in (None,me['id']):
                continue
            u,v=p['x']/s,p['y']/s; dx=p['vx']/s; dy=p['vy']/s
            d=hypot(x-u,y-v); vel=hypot(dx,dy)
            if d<2.05 and vel>.03 and g.clear(x,y,u,v) and (x-u)*dx+(y-v)*dy>-.011:
                dangerous.append((d,u,v,dx/vel,dy/vel))
        if not dangerous:return None
        d,u,v,dx,dy=min(dangerous)
        opt=[]
        for sign in (-1,1):
            nx=-dy*sign; ny=dx*sign
            for side in (.30,.46,.62):
                for length in (-.13,.20,.40):
                    q=x+nx*side+dx*length; p=y+ny*side+dy*length
                    if g.wall(q,p,.20) or not g.clear(x,y,q,p,.185):continue
                    lateral=abs((q-u)*dy-(p-v)*dx)
                    align=abs(delta(heading(x,y,q,p),me['angle']))
                    turns=min(align,abs(180-align)+19)
                    sc=min(.78,lateral)-.06*turns/10-.10*side+.16*(not g.clear(u,v,q,p))+.15*length
                    opt.append((sc,q,p))
        if not opt:return None
        z,q,p=max(opt)
        return (q,p) if z>.02 else None



    def missile_escape_route(self,o,me,x,y,enemy,goal):
        """Don't race a homing shot to a closed end. Favor reachable branching exits."""
        g=self.grid; s=g.s; home=g.cell(x,y)
        for p in o.get('projectiles',()):
            if p.get('kind')!='homing':continue
            u,v=p['x']/s,p['y']/s; current=hypot(x-u,y-v)
            if current>4.2:continue
            pc=g.cell(u,v); pd=g.distances(pc)
            eta=p.get('ticks_left') or 0
            if p.get('locked'):
                if p.get('target')!=me['id'] or pd[home]>3:continue
            else:
                if p.get('owner')!=me['id'] or not 194<=eta<=229:continue
                best_e=min((pd[g.cell(ex,ey)] for ex,ey,_,_ in enemy),default=999)
                if pd[home]>best_e or pd[home]>3:continue
            opts=set(g.adj[home])
            opts.update(q for q in list(opts) for q in g.adj[q])
            opts.discard(home)
            our=g.distances(home)
            own=a0=me['angle']
            ranked=[]
            for j in opts:
                px,py=g.center(j)
                a,b=g.waypoint(x,y,px,py)
                face=abs(delta(heading(x,y,a,b),own))
                align=min(face,abs(180-face)+26)
                target_dis=hypot(px-goal[0],py-goal[1])
                d1=pd[j]-pd[home]
                dist_gain=hypot(px-u,py-v)-current
                branching=len(g.adj[j])
                value=1.03*d1+.39*dist_gain+.63*min(branching-1,2)-.43*our[j]-.0065*align-.11*target_dis
                if branching<2 and current<2.3:value-=1.2
                if d1>0 or branching>=3 and dist_gain>.04:ranked.append((value,a,b))
            if ranked:
                val,a,b=max(ranked)
                if val>.47: return a,b
        return None

    def duel_window(self,o,me,near,raw):
        """Find a short shoot-and-sidestep window that works for two observable futures."""
        tid=me['id']; opp=near[2]; m_idx=next(i for i,t in enumerate(o['tanks']) if t['id']==tid); t_idx=1-m_idx
        movement=self.opp_keys.get(opp,0)
        angles=(0,-1,1,-2,2,-3,3)
        plans=[]; states=[]
        for ds in angles:
            turns=abs(ds); rot=(4 if ds<0 else 8) if turns else 0
            for leg in (0,2):
                k0=rot|leg
                fire_at=max(0,turns-1)
                if fire_at==0 and me.get('trigger_latched'):continue
                if len(plans)>=14:break
                first=k0|(16 if fire_at==0 else 0)
                path=[]
                for t in range(13):
                    mask=[0,0]
                    mask[m_idx]=(k0 if t<turns else leg)
                    if t==fire_at:mask[m_idx]|=16
                    if t>fire_at and t<=fire_at+5:mask[m_idx]=2
                    elif t>fire_at+5:mask[m_idx]=0
                    path.append(mask)
                plans.append(path)
                states.append((ds,leg,first,fire_at))
        if not plans:return None
        baseline=sim.probe(plans,watch=tid)
        promising=[]
        for i,z in enumerate(baseline):
            if z.get('hit_tick'):continue
            ht=[e['tick'] for e in z.get('hits',()) if e.get('owner')==tid and e.get('victim')==opp]
            if ht: promising.append((min(ht)+.40*abs(states[i][0]),i))
        if not promising:return None
        promising.sort(); promising=promising[:4]
        variants=[]
        for _,i in promising:
            path=[r.copy() for r in plans[i]]
            for j,row in enumerate(path):
                row[t_idx]=movement if j<2 else movement&3
            variants.append(path)
        out=[]
        for (base,i),z in zip(promising,sim.probe(variants,watch=tid)):
            if z.get('hit_tick'):continue
            ht=[e['tick'] for e in z.get('hits',()) if e.get('owner')==tid and e.get('victim')==opp]
            if ht:out.append((max(base,min(ht)),*states[i]))
        if not out:return None
        _,ds,mv,first,fire_at=min(out)
        return (first,fire_at,(me['angle']+10*ds)%360)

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
                aa=t['angle']*RAD
                m=vx*sin(aa)-vy*cos(aa)
                r=delta(t['angle'],self.prev_aim.get(tid,t['angle']))
                self.opp_keys[tid]=(1 if m>.024 else 2 if m<-.023 else 0)|(8 if r>6 else 4 if r<-6 else 0)
            self.prev_aim[tid]=t['angle']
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
                steer=(8 if d>7 else 4 if d<-7 else 0)
                if len(o['tanks'])<=4 and (tick+me_id)%3==0 and min(hypot(e[0]-px,e[1]-py) for e in enemy)<1.75:
                    sim.load_obs(raw)
                    maneuvers=(steer,)+tuple(k for k in (0,4,8) if k!=steer)
                    probes=self.probe(o,me,[(k,(k,0),5) for k in maneuvers],11,vel,True)
                    enemy_ids={e[2] for e in enemy}
                    friend_ids={e[2] for e in friend}
                    best=[]
                    for k,p in zip(maneuvers,probes):
                        if p.get('hit_tick'):continue
                        hits=[h for h in p.get('hits',()) if h.get('owner')==me_id]
                        if any(h.get('victim') in friend_ids for h in hits):continue
                        ticks=[h['tick'] for h in hits if h.get('victim') in enemy_ids]
                        if ticks: best.append((min(ticks),k!=steer,k))
                    if best: steer=min(best)[2]
                return steer,'遥控追击',None
            return 0,'遥控飞行',None
        if me.get('control_locked'):
            return 0,('死光蓄射' if wp=='death_ray' else '稳住'),None

        near=min(enemy,key=lambda e:(e[0]-x)**2+(e[1]-y)**2,default=None)
        n_tanks=len(o['tanks']); crowd=n_tanks>=6; horizon=7 if crowd else H
        enemy_laser=next((e for e in enemy if e[3].get('weapon')=='laser' and hypot(e[0]-x,e[1]-y)<4.75),None)
        dnear=hypot(near[0]-x,near[1]-y) if near else 99
        los=bool(near and dnear<4.4 and g.clear(x,y,*near[:2]))
        face_opp=abs(delta(heading(near[0],near[1],x,y),near[3]['angle'])) if near else 180.
        pressure=bool(los and dnear<2.35 and face_opp<49 and near[3].get('weapon')=='bullet' and (near[3].get('live_bullets') or 0)<5)
        in_after=o.get('phase')=='aftermath' or not enemy
        tx,ty,tid,intent=self.adopt_target(x,y,me,enemy,friend,o)
        shelter=None
        if not in_after and len(enemy)>=3:
            shelter=self.shelter(x,y,me,enemy,friend,o)
            if shelter:
                tx,ty,intent=shelter
        if in_after: intent='残局保命'; tx=x; ty=y
        near_cell=g.cell(x,y)
        route_near=g.distances(g.cell(*near[:2]))[near_cell] if near else 999
        aim=heading(x,y,tx,ty)
        if los and (dnear<2.10 or wp in ('laser','death_ray','gatling')) and intent not in ('抢箱','等夹击'):
            nx,ny,nid,_=near
            qv=vel.get(nid,(0,0))
            lead=min(9.,dnear/.09*.46)
            if wp in ('laser','death_ray'): lead=1.5 if wp=='laser' else 5.
            aim=heading(x,y,nx+lead*qv[0],ny+lead*qv[1])
            intent='侧身瞄准'
        if near and not los and route_near<=2 and dnear<2.30 and intent=='绕墙':
            # Face the entrance before exposing the hull to the next cell.
            aim=heading(x,y,tx,ty)
        if wp=='death_ray' and near and not in_after:
            vx,vy=vel.get(near[2],(0,0))
            px,py=near[0]+vx*5.5,near[1]+vy*5.5
            if g.wall(px,py,.18): px,py=near[:2]
            aim=heading(x,y,px,py)
            intent='隔墙瞄准'
        loaded=False
        def load():
            nonlocal loaded
            if not loaded:
                sim.load_obs(raw)
                loaded=True
        laser_aim=False
        if not in_after and wp=='laser' and near and dnear<5.55 and n_tanks<=4:
            if (tick+me_id)%5==0 and perf_counter()-now<.0031:
                load()
                self.laser_plan=self.aim_laser(o,me,friend,enemy)
            if self.laser_plan and self.laser_plan[1]>=tick:
                aim=self.laser_plan[0]
                intent='预判激光'
                laser_aim=True
        if not in_after and near and not los and wp in ('bullet','frag') and eq!='el_toro' and 1.0<dnear<3.7 and len(o['tanks'])==2:
            if (tick+me_id)%5==0 and perf_counter()-now<.0034:
                load(); options=[]
                for d in (0,-10,10,-20,20,-30,30,-40,40):
                    tr=self.normal_trace(x,y,ai*10+d,me_id,38 if wp=='laser' else 31)
                    if tr.get('hit_tank')==near[2] and tr.get('ticks',50)<32:
                        options.append((tr['ticks']+.19*abs(d),ai*10+d))
                self.bank=(min(options)[1],tick+5) if options else None
            if self.bank and self.bank[1]>=tick:
                aim=self.bank[0]; intent='试探折角'
        else:
            self.bank=None
        from_ray=False
        for beam in o.get('death_rays',()):
            if beam.get('owner')==me_id or beam.get('phase')!='charging':continue
            u,v=(z/s for z in beam['origin'])
            b=beam['angle']*RAD; dx=sin(b); dy=-cos(b)
            ahead=(x-u)*dx+(y-v)*dy; across=(x-u)*(-dy)+(y-v)*dx
            if ahead<0 or ahead>6 or abs(across)>.57+min(.35,ahead*ahead/41):continue
            # The death ray ignores internal walls; choose an available perpendicular escape early.
            escape=[]
            for sign in (-1,1):
                ax=x+sign*(-dy)*.75; ay=y+sign*dx*.75
                for mul in (1.,.72,.47):
                    q=x+(ax-x)*mul; p=y+(ay-y)*mul
                    if not g.wall(q,p,.19) and g.clear(x,y,q,p,.175):
                        escape.append((abs((q-u)*(-dy)+(p-v)*dx)-.024*hypot(q-tx,p-ty),q,p))
                        break
            if escape:
                _,tx,ty=max(escape); aim=heading(x,y,tx,ty); intent='横离死光'; from_ray=True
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

        missile_route=self.missile_escape_route(o,me,x,y,enemy,(tx,ty)) if wp=='homing' or len(o['tanks'])<=4 else None
        missile_plan=self.evade_projectile(o,me,x,y)
        if missile_route and (not missile_plan or min((hypot(p['x']/s-x,p['y']/s-y) for p in o.get('projectiles',()) if p.get('kind')=='homing'),default=0)>1.38):
            missile_plan=missile_route
        if missile_plan and not from_ray:
            tx,ty=missile_plan
            aim=heading(x,y,tx,ty)
            intent='横切导弹'
        ps,areas,lines,heavy=self.hazards(o,x,y,me,horizon,enemy)
        pref=.0
        if wp=='death_ray' and near: pref=.022
        elif los and intent!='抢箱' and dnear<2.9:
            pref=.028 if wp in ('laser','gatling','frag','bullet') else .022
        elif route_near<=2 and dnear<2.4 and intent=='绕墙': pref=.017
        if self.bank and self.bank[1]>=tick and not from_ray: pref=.026
        if laser_aim: pref=max(.035,pref)
        if from_ray or shelter or missile_plan: pref=.0
        face_off=len(o['tanks'])==2 and los and dnear<1.55 and abs(delta(aim,a))>(62 if face_opp<48 else 78) and not from_ray and intent!='抢箱'
        if face_off:
            pref=max(.026,pref)
            if face_opp<58:
                # Make space while bringing the cannon around; do not rotate in place into a burst.
                dx=(x-near[0])/max(dnear,.10); dy=(y-near[1])/max(dnear,.10)
                op=[]
                for q,r in ((x+dx*.65,y+dy*.65),(x-dy*.65,y+dx*.65),(x+dy*.65,y-dx*.65)):
                    if g.clear(x,y,q,r,.18):
                        op.append(((q-near[0])**2+(r-near[1])**2+.25*(not g.clear(q,r,*near[:2])),q,r))
                if op:
                    _,tx,ty=max(op)
                    pref=.021
                else: tx,ty=x,y
            else: tx,ty=x,y
        hold=in_after or (los and dnear<.54)
        if in_after and not missile_plan:
            pref=0.
            if heavy:
                opt=[g.center(near_cell)]+[g.center(k) for k in g.adj[near_cell]]
                sample=ps[4]+ps[horizon]
                if sample:
                    tx,ty=max(opt,key=lambda q:min(.88,min(hypot(q[0]-u,q[1]-v) for u,v,_,_ in sample))-.26*hypot(q[0]-x,q[1]-y))
                    hold=False
        if missile_plan: hold=False
        mine_escape=False
        if tick-self.last_mine_tick<=9 and not from_ray and not missile_plan and not in_after:
            rr=a*RAD; q=x+sin(rr)*.62; p=y-cos(rr)*.62
            if g.clear(x,y,q,p,.175):
                tx,ty=q,p; mine_escape=True; hold=False
                intent='绕开雷区'
        opening=False
        if n_tanks==2 and tick<13 and wp=='bullet' and eq!='el_toro' and not from_ray and not missile_plan and pressure and .59<dnear<1.47 and abs(delta(aim,a))>52 and face_opp<29:
            nearest=near
            rr=nearest[3]['angle']*RAD; dx=sin(rr);dy=-cos(rr)
            op=[]
            for sign in (-1,1):
                for depth in (.42,.61):
                    u=x-sign*dy*depth+dx*.11; v=y+sign*dx*depth+dy*.11
                    if g.clear(x,y,u,v,.177):
                        lead=abs(delta(heading(x,y,u,v),a))
                        b=min(lead,abs(180-lead)+19)
                        k=abs((u-nearest[0])*dy-(v-nearest[1])*dx)
                        op.append((k-.007*b,u,v))
            if op:
                _,tx,ty=max(op); pref=min(pref,.014); hold=False
                intent='侧出枪线'; opening=True
        goal=(tx,ty,aim,pref,dnear,hold)
        avoid=(wp!='mine' and tick-self.last_ballistic<=2)
        vals=[]
        for k,mv,rot in KIN:
            if avoid and k&1: continue
            turns=0 if rot==0 else 2 if abs(delta(aim,a))<38 else 3
            value,first,risk=self.predict(x,y,ai,mv,rot,turns,goal,ps,areas,lines,horizon,avoid)
            if face_off and k&2 and not heavy: value-=.52
            if (from_ray or missile_plan) and k==0: value-=.48
            if mine_escape and k&2: value-=.48
            if opening and k==0: value-=.16
            if k==self.lastact&15: value+=.036
            if friend:
                fx,fy,fa=first
                value-=self.support_bias(fx,fy,fa,friend,enemy,tx,ty)
            if shelter and not heavy and hypot(tx-x,ty-y)<.31 and k&3: value-=.20
            if hold and not (k&3):value+=.07
            if in_after and (k&3):value-=.11
            vals.append((value,k,first,risk,turns,k&3))
        if (heavy or pressure) and not crowd:
            # Braking turns followed by a pull-away, plus a hard curved retreat.
            for k,mv,rot,turns,rest,rbit in ((4,0.,-1,4,.08,1),(8,0.,1,4,.08,1),
                                        (6,-.05,-1,5,-.05,2),(10,-.05,1,5,-.05,2),
                                        (5,.08,-1,5,.08,1),(9,.08,1,5,.08,1),
                                        (4,0.,-1,3,-.05,2),(8,0.,1,3,-.05,2)):
                if avoid and k&1: continue
                value,first,risk=self.predict(x,y,ai,mv,rot,turns,goal,ps,areas,lines,horizon,avoid,mv_after=rest)
                vals.append((value-.049,k,first,risk,turns,rbit))
        vals.sort(reverse=True)
        chosen=vals[0]; fire=False; used=False
        # Only pack the observation into the physics SDK when a refinement would matter.
        if (heavy or pressure and n_tanks<=4 or enemy_laser and n_tanks==2 and tick%2==0) and (vals[0][3]>.19 or tick%(3 if crowd else 2)==me_id%(3 if crowd else 2) or in_after or enemy_laser and n_tanks==2) and perf_counter()-now<.0047:
            order=[]; seen=set()
            for z in vals:
                key=z[1]
                if key not in seen:
                    seen.add(key); order.append(z)
            cap=8 if len(o['tanks'])<=4 else 4
            order=order[:cap]
            if not any(z[1]==0 for z in order): order=order+[next(z for z in vals if z[1]==0)]
            if len(o['tanks'])<=4 and len(vals)>9:
                for z in vals[:6]:
                    if z not in order: order.append(z)
            load()
            p=[(k,(k,rest),max(1,turns)) for _,k,_,_,turns,rest in order]
            hmax=(14 if missile_plan else 12) if len(o['tanks'])<=4 else 7
            probes=self.probe(o,me,p,hmax,vel)
            hyp=(self.probe(o,me,p,min(12,hmax),vel,2) if pressure and not in_after and n_tanks<=4 and perf_counter()-now<.0040 else None)
            if not hyp and enemy_laser and n_tanks==2 and not enemy_laser[3].get('control_locked') and perf_counter()-now<.0035:
                # A possible pre-shot reflection, not an actual projectile. Keep penalty soft.
                en=enemy_laser[2]
                ei=next(i for i,t in enumerate(o['tanks']) if t['id']==en)
                mi=1-ei
                et=self.opp_keys.get(en,0)&12
                paths=[]
                for first,seq,length in p:
                    rows=[]
                    for j in range(10):
                        key=[0,0]
                        if j==0:key[ei]=16|et
                        key[mi]=first if j==0 else seq[0] if j<length else seq[1]
                        rows.append(key)
                    paths.append(rows)
                hyp=sim.probe(paths,watch=me_id)
            if len(probes)==len(order):
                adjusted=[]; scores={}
                for i,(row,q) in enumerate(zip(order,probes)):
                    h=q.get('hit_tick')
                    hf=hyp[i].get('hit_tick') if hyp and i<len(hyp) else None
                    penalty=(16-h*.92 if h else 0)
                    if hf: penalty=max(penalty,3.8-hf*.23)
                    adjusted.append((row[0]-penalty,row))
                    scores[row[1]]=min(scores.get(row[1],30),penalty)
                chosen=max(adjusted)[1]
                vals=[(z[0]-.63*scores.get(z[1],0),*z[1:]) for z in vals if scores.get(z[1],0)<10] or [chosen]
                vals.sort(reverse=True)
                chosen=(max(adjusted)[0],*chosen[1:])
            if vals[0][3]>.50 or chosen[1]!=vals[0][1]: intent='侧闪避弹'

        frag=me.get('my_frag'); gat=me.get('gatling') or {}
        if not in_after and wp=='frag' and frag and not latched:
            px=frag['x']/s; py=frag['y']/s
            nd=min((hypot(px-u,py-v) for u,v,_,_ in enemy if g.clear(px,py,u,v)),default=99.)
            fd=min([hypot(px-x,py-y) if g.clear(px,py,x,y) else 99.]+[hypot(px-u,py-v) for u,v,_,_ in friend if g.clear(px,py,u,v)])
            if frag.get('can_detonate',True) and (nd<1.18 and fd>max(1.16,nd+.48)):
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
            suppress=n_tanks==2 and wp=='bullet' and eq!='el_toro' and dnear<2.28 and los and dnear>.59 and (me.get('live_bullets') or 0)<3
            if suppress and face_opp<34 and len(ps[3])>=5:
                suppress=False
            # At most one trajectory per heading; prioritize accurate bursts, never shoot into a friend.
            candidates=[]; tried=set()
            for row in vals[:(6 if crowd else 10)]:
                value,k,(cx,cy,ca),risk,turns,rest=row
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
                    if not reach or (sd<=0 and (tick+me_id)%3 and face>40 and not self.bank): continue
                    if dnear>.99 and k&1 and abs(delta(heading(x,y,tx,ty),aa))<42 and sd<1.7: continue
                    load()
                    tr=self.normal_trace(cx,cy,aa,me_id,34 if sd<=0 else 42)
                    hit=tr.get('hit_tank'); n=tr.get('ticks',99)
                    if hit in friend_ids or hit==me_id and n<13: continue
                    shield=tr.get('hit_shield')
                    if hit in enemy_ids and n<=28:
                        attack=max(.98+(28-n)*.048,sd*.93)
                        if (heavy or opening) and dnear<1.65 and sd<=0 and n>11: attack*=.40
                        if tr.get('bounces',0)>0: attack*=.81
                    elif sd>0 and (not shield or not friend):
                        attack=sd*.71
                    # A near shield can take two hits; use direct approach from outside the blast.
                    if shield and sd>0 and dnear>.56: attack=max(attack,sd*.73)
                    if suppress and attack<.75 and face<=26 and k&3!=1:
                        rr=aa*RAD
                        if g.clear(cx,cy,cx+sin(rr)*.65,cy-cos(rr)*.65,.01):
                            attack=.79+.18*(face<15)+.12*(near[3].get('control_locked',False))
                    if attack<.75: continue
                elif wp=='laser':
                    if dnear>7.:continue
                    if sd>0 or tick%2==0 and dnear<4.8 or laser_aim:
                        load()
                        # A stationary hold is the real post-shot fallback, not a fictitious straight escape.
                        plan=[(k|16,(0,0),1)]
                        p0=self.probe(o,me,plan,10,vel,False)[0]
                        victims0={z['victim'] for z in p0.get('hits',[]) if z.get('owner')==me_id and 'victim' in z}
                        if p0.get('hit_tick') or me_id in victims0 or friend_ids.intersection(victims0): continue
                        victims1=set()
                        if perf_counter()-now<.0050:
                            p1=self.probe(o,me,plan,10,vel,True)[0]
                            victims1={z['victim'] for z in p1.get('hits',[]) if z.get('owner')==me_id and 'victim' in z}
                            if p1.get('hit_tick') or me_id in victims1 or friend_ids.intersection(victims1): continue
                        if enemy_ids.intersection(victims0|victims1):
                            attack=3.9 if enemy_ids.intersection(victims0&victims1) else 2.4
                        elif sd>1.2 and dnear<2.2: attack=sd*.40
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
                    elif wp=='homing' and tick>(88 if near and near[3].get('weapon')=='homing' else 19) and face<23 and dnear>1.34 and dnear<6.9:
                        rr=aa*RAD
                        if g.clear(cx,cy,cx+sin(rr)*.87,cy-cos(rr)*.87,.005):
                            attack=.85 if dnear<4.6 else .66
                    elif wp=='remote' and tick>130 and not los and not heavy and face<8 and dnear>1.6 and dnear<4.5:
                        rr=aa*RAD
                        if g.clear(cx,cy,cx+sin(rr)*.66,cy-cos(rr)*.66,.0):
                            attack=.65
                elif wp=='gatling':
                    if sd>0 and dnear>.52: attack=sd*.68
                elif wp=='mine':
                    if tick-self.lastfire>12 and me.get('mines_left') and (tick>3 or dnear<1.7):
                        rr=aa*RAD; dx=sin(rr); dy=-cos(rr)
                        px=cx+dx*.60; py=cy+dy*.60
                        if not k&2 and g.clear(cx,cy,px,py,.17) and not any(hypot(cx-u,cy-v)<.87 for u,v,_,_ in friend):
                            attack=1.65 if k&1 else 1.1
                elif eq=='el_toro':
                    # Aligned open charge lane; avoid teammates and premature collisions.
                    if near and .74<dnear<2.95 and face<13 and los and sd>0:
                        rr=aa*RAD
                        if g.clear(cx,cy,cx+sin(rr)*min(dnear,.95),cy-cos(rr)*min(dnear,.95),.15):
                            attack=max(1.45,sd*.83)
                if attack>0:
                    if opening and sd<=0 and wp=='bullet': attack*=.42
                    if shelter and dnear>1.30 and wp=='bullet' and g.clear(cx,cy,tx,ty,.06):
                        attack*=.78
                    # Fire from the safest of the geometrically plausible actions.
                    candidates.append((value+attack,row))
                if perf_counter()-now>(.0060 if crowd else .0080): break
            if candidates and max(candidates)[0]>chosen[0]+.33:
                shot=max(candidates)[1]
                moves=(shot[1],shot[5])
                safe=True
                if wp in ('bullet','frag','gatling','homing','remote') and eq!='el_toro' and perf_counter()-now<.0080:
                    load()
                    p=self.probe(o,me,[(moves[0]|16,(0,0),1),(moves[0]|16,(2,2),1),(moves[0]|16,(4,4),1),(moves[0]|16,(8,8),1)],7,vel)
                    if p:
                        safe=any(q.get('hit_tick') is None for q in p)
                        if all(any(v.get('owner')==me_id and v.get('victim') in friend_ids for v in q.get('hits',[])) for q in p): safe=False
                if safe:
                    chosen=shot
                    fire=True
                intent={'bullet':'普通弹截线' if eq!='el_toro' else '蛮牛冲锋','laser':'激光折射',
                        'death_ray':'死光封线','frag':'发射破片','homing':'放出追踪','remote':'放出遥控',
                        'gatling':'预热压制','mine':'行进布雷'}.get(wp,'开火')
        move=chosen[1]
        act=move|(16 if fire else 0)
        # Don't override a safe shot already chosen or an immediate evasive maneuver.
        if (not fire and n_tanks==2 and not in_after and wp=='bullet' and eq!='el_toro'
            and ammo and los and .54<dnear<1.92 and not heavy and face_opp>27
            and (tick+me_id)%3==0 and perf_counter()-now<.0036):
            load()
            tactic=self.duel_window(o,me,near,raw)
            if tactic:
                first,fire_at,ca=tactic
                if not avoid or not first&1:
                    act=first
                    fire=bool(act&16)
                    intent='卡窗开火' if fire else '预瞄短窗'
        if fire and not act&16: act|=16
        if fire and not self.lastact&16:
            self.lastfire=tick
            if wp=='mine': self.last_mine_tick=tick
            if wp in ('bullet','frag','homing','remote','gatling') and eq!='el_toro': self.last_ballistic=tick
        if any(e.get('kind')=='weapon_fired' and e.get('owner')==me_id and e.get('weapon') in ('bullet','frag','gatling','homing','remote') for e in o.get('events',())):
            self.last_ballistic=max(self.last_ballistic,tick-1)
        self.lastact=act
        if me.get('team') is not None:
            if tick==0: say='我走最近通道，先看弹线'
            elif tick-self.lastsay>=24:
                if fire: say='我在开火，别穿过我的枪线'
                elif intent=='侧闪避弹': say='近处有弹，先找掩护'
                elif intent=='抢箱': say='我去拿附近的箱子'
                elif intent=='等夹击' and self.lastintent!='等夹击': say='先找掩护，等对面交火'
                elif in_after and self.lastintent!='残局保命': say='敌方已清，先躲残弹'
            if say: self.lastsay=tick
        self.lastintent=intent
        return act,intent,say

def main():
    driver=Driver(); teamdriver=TeamDriver(); arena_round=None; active=driver
    inp=sys.stdin.buffer; out=sys.stdout.buffer
    dumps=json.dumps; loads=json.loads
    errct=0
    for raw in inp:
        o=loads(raw)
        if o['type']=='end': break
        if o['type']!='tick': continue
        try:
            if arena_round!=o['round'] or o['tick']==0:
                arena_round=o['round']
                sides={t.get('team') for t in o['tanks']}
                active=teamdriver if len(o['tanks'])>2 and len(sides)==2 and None not in sides else driver
            act,thought,say=active.action(o,raw)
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
