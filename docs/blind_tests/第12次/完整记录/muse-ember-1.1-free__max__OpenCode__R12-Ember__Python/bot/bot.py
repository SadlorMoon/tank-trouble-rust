#!/usr/bin/env python3
import json, math, sys, re
from pathlib import Path

def _load_sim():
    here = Path(__file__).resolve().parent
    for cand in (here, here.parent.parent / "sdk"):
        if (cand / "sim_client.py").is_file():
            sys.path.insert(0, str(cand))
            try:
                from sim_client import SimClient
                s = SimClient()
                s.rules()
                return s
            except Exception:
                return None
    return None

sim = _load_sim()

def norm180(a):
    a = (a + 180.0) % 360.0 - 180.0
    return a
def ang_of(dx, dy):
    return math.degrees(math.atan2(dx, -dy)) % 360.0
def dir_vec(ang):
    r = math.radians(ang)
    return math.sin(r), -math.cos(r)
def dist(ax, ay, bx, by):
    return math.hypot(ax-bx, ay-by)
def clamp(v, lo, hi):
    return lo if v < lo else hi if v > hi else v
def seg_point_dist(px, py, ax, ay, bx, by):
    vx, vy = bx-ax, by-ay
    wx, wy = px-ax, py-ay
    L2 = vx*vx+vy*vy
    if L2 <= 1e-9:
        return math.hypot(wx, wy), 0.0, 0.0
    t = clamp((wx*vx+wy*vy)/L2, 0.0, 1.0)
    dx = ax+vx*t-px; dy = ay+vy*t-py
    return math.hypot(dx, dy), t, t*math.sqrt(L2)
def seg_intersect(ax, ay, bx, by, cx, cy, dx, dy):
    def orient(px, py, qx, qy, rx, ry):
        v = (qy-py)*(rx-qx)-(qx-px)*(ry-qy)
        if abs(v) < 1e-9: return 0
        return 1 if v > 0 else 2
    def on(px, py, qx, qy, rx, ry):
        return min(px,rx)-1e-7 <= qx <= max(px,rx)+1e-7 and min(py,ry)-1e-7 <= qy <= max(py,ry)+1e-7
    o1=orient(ax,ay,bx,by,cx,cy); o2=orient(ax,ay,bx,by,dx,dy); o3=orient(cx,cy,dx,dy,ax,ay); o4=orient(cx,cy,dx,dy,bx,by)
    if o1!=o2 and o3!=o4: return True
    if o1==0 and on(ax,ay,cx,cy,bx,by): return True
    if o2==0 and on(ax,ay,dx,dy,bx,by): return True
    if o3==0 and on(cx,cy,ax,ay,bx,by): return True
    if o4==0 and on(cx,cy,bx,by,dx,dy): return True
    return False

# ---------- persistent state ----------
prev_round = -1; prev_tick = -999
vel = {}   # id -> (vx_per_tick, vy, last_x,last_y,last_tick,last_round)
prev_fire_sent = False
last_shot_tick_abs = -9999
just_fired_abs = -9999  # tick_abs of last bullet shot (for no-forward rule)
target_id = None
maze_key = None; blocked = None; wall_rects = []; walls_list = []
MW=0; MH=0; S=64.0
mines_mem = []  # (x,y)
hint_target = None; hint_expiry = -1
dodge_point = None; dodge_until = -1; dodge_side = 0
broad_angle = None; broad_score = 999; broad_until = -1; broad_hit_tick = 999
stuck_pos = None; stuck_since = 0; unstuck_until = -1; unstuck_dir = 1
last_say_tick = -999
last_fire_round_tick = 0
toro_first_tick = -1
gatling_holding = False
death_fired = False

def reset_round(rnd):
    global vel, prev_fire_sent, last_shot_tick_abs, just_fired_abs, target_id, mines_mem
    global hint_target, hint_expiry, dodge_point, dodge_until, broad_angle, broad_score, broad_until
    global stuck_pos, stuck_since, unstuck_until, gatling_holding, death_fired, maze_key
    global last_fire_round_tick, toro_first_tick
    vel = {}; prev_fire_sent=False; last_shot_tick_abs=-9999; just_fired_abs=-9999
    last_fire_round_tick=0; toro_first_tick=-1
    target_id=None; mines_mem=[]; hint_target=None; hint_expiry=-1
    dodge_point=None; dodge_until=-1; broad_angle=None; broad_score=999; broad_until=-1
    stuck_pos=None; stuck_since=0; unstuck_until=-1; gatling_holding=False; death_fired=False
    maze_key=None

def build_maze(obs):
    global maze_key, blocked, wall_rects, walls_list, MW, MH, S
    mz = obs.get("maze") or {}
    W = int(mz.get("width",0)); H=int(mz.get("height",0)); scale=float(mz.get("scale",64.0))
    key = (obs.get("round"), W,H, len(mz.get("walls") or []))
    if key == maze_key and W==MW:
        return
    maze_key=key; MW=W; MH=H; S=scale if scale>0 else 64.0
    walls_list = mz.get("walls") or []
    wt = float(mz.get("wall_thickness", 2*int(S//16))) if mz.get("wall_thickness") is not None else 2*int(S//16)
    half = wt/2.0
    wall_rects=[]
    blocked={}
    def add_block(a,b):
        blocked.setdefault(a,set()).add(b); blocked.setdefault(b,set()).add(a)
    for w in walls_list:
        try: x1,y1,x2,y2 = float(w[0]),float(w[1]),float(w[2]),float(w[3])
        except Exception: continue
        wall_rects.append((min(x1,x2)-half, min(y1,y2)-half, max(x1,x2)+half, max(y1,y2)+half, x1,y1,x2,y2))
        if abs(x1-x2)<0.01:
            gx=int(round(x1/S)); ylo=int(round(min(y1,y2)/S)); yhi=int(round(max(y1,y2)/S))
            for gy in range(ylo,yhi):
                a=(gx-1,gy); b=(gx,gy)
                if 0<=a[0]<W and 0<=a[1]<H and 0<=b[0]<W and 0<=b[1]<H: add_block(a,b)
        elif abs(y1-y2)<0.01:
            gy=int(round(y1/S)); xlo=int(round(min(x1,x2)/S)); xhi=int(round(max(x1,x2)/S))
            for gx in range(xlo,xhi):
                a=(gx,gy-1); b=(gx,gy)
                if 0<=a[0]<W and 0<=a[1]<H and 0<=b[0]<W and 0<=b[1]<H: add_block(a,b)

def cell_of(x,y):
    return (clamp(int(x//S),0,MW-1), clamp(int(y//S),0,MH-1))
def center_of(cell):
    return ((cell[0]+0.5)*S, (cell[1]+0.5)*S)

def bfs_path(start_cell, goal_cell, avoid_mine_cells=None):
    if MW<=0: return []
    if start_cell==goal_cell: return [start_cell]
    from collections import deque
    prev={goal_cell: None}
    q=deque([goal_cell])
    # BFS from goal
    while q:
        c=q.popleft()
        if c==start_cell: break
        cx,cy=c
        neigh=[]
        for nb in ((cx+1,cy),(cx-1,cy),(cx,cy+1),(cx,cy-1)):
            if not (0<=nb[0]<MW and 0<=nb[1]<MH): continue
            if nb in blocked.get(c,()) : continue
            neigh.append(nb)
        neigh.sort(key=lambda n: abs(n[0]-start_cell[0])+abs(n[1]-start_cell[1]))
        for nb in neigh:
            if nb not in prev and not (avoid_mine_cells and nb in avoid_mine_cells and nb!=goal_cell and nb!=start_cell):
                prev[nb]=c; q.append(nb)
    if start_cell not in prev:
        if avoid_mine_cells:
            return bfs_path(start_cell, goal_cell, None)
        return [start_cell, goal_cell]
    path=[start_cell]; c=start_cell
    while prev.get(c) is not None:
        c=prev[c]; path.append(c)
    return path

def bfs_distmap(start_cell):
    from collections import deque
    distm={start_cell:0}
    q=deque([start_cell])
    while q:
        c=q.popleft(); cx,cy=c; dc=distm[c]+1
        for nb in ((cx+1,cy),(cx-1,cy),(cx,cy+1),(cx,cy-1)):
            if not (0<=nb[0]<MW and 0<=nb[1]<MH): continue
            if nb in distm: continue
            if nb in blocked.get(c,()): continue
            distm[nb]=dc; q.append(nb)
    return distm

def seg_clear(ax,ay,bx,by,margin):
    # sample points, distance to wall centerlines > margin (thick walls approx)
    length=dist(ax,ay,bx,by)
    n=max(2,int(length/(S*0.12))+1)
    for i in range(n+1):
        t=i/n if n else 0
        px=ax+(bx-ax)*t; py=ay+(by-ay)*t
        if i==0 or i==n: continue
        for (rx1,ry1,rx2,ry2,x1,y1,x2,y2) in wall_rects:
            if px<rx1-margin or px>rx2+margin or py<ry1-margin or py>ry2+margin: continue
            d,_t,_l = seg_point_dist(px,py,x1,y1,x2,y2)
            if d < margin: return False
    return True

def los_clear(ax,ay,bx,by):
    _minx=min(ax,bx); _maxx=max(ax,bx); _miny=min(ay,by); _maxy=max(ay,by)
    for (rx1,ry1,rx2,ry2,x1,y1,x2,y2) in wall_rects:
        if rx2<_minx or rx1>_maxx or ry2<_miny or ry1>_maxy: continue
        if seg_intersect(ax,ay,bx,by,x1,y1,x2,y2):
            # ignore touches very near endpoints a/b (within 0.05S)
            return False
    return True

def ray_wall_dist(x,y,ang):
    dx,dy=dir_vec(ang); best=1e18
    for (rx1,ry1,rx2,ry2,x1,y1,x2,y2) in wall_rects:
        # segment ray vs rect edges approx via sampling is heavy; use segment intersect with expanded param
        # intersect ray with wall segment
        vx,vy=x2-x1,y2-y1
        den=dx*vy-dy*vx
        if abs(den)<1e-9: continue
        t=((x1-x)*vy-(y1-y)*vx)/den if False else None
        # solve x+dx*t = x1+vx*s
        # t*dx - s*vx = x1-x ; t*dy - s*vy = y1-y
        det=(-dx*(-vy))-((-dy)*(-vx))  # not used
        # linear solve via Cramer's: [dx -vx; dy -vy][t;s]=[x1-x;y1-y]
        a,b,c,d_ = dx,-vx,dy,-vy
        rhsx,rhsy=x1-x,y1-y
        det2=a*d_-b*c
        if abs(det2)<1e-9: continue
        tt=(rhsx*d_-b*rhsy)/det2; ss=(a*rhsy-rhsx*c)/det2
        if tt>0 and -0.01<=ss<=1.01 and tt<best: best=tt
    return best

def steer_to(tx,ty,angle,allow_reverse=True,stop_dist=0.28):
    """returns (fwd,back,left,right) steering"""
    return steer_internal(tx,ty,angle,allow_reverse,stop_dist,False)

def steer_internal(tx,ty,angle,allow_reverse,stop_dist,urgent):
    d = dist(tx,ty,steer_internal._px,steer_internal._py) if hasattr(steer_internal,'_px') else 0
    # px/py injected via globals below (set before call) - simpler: caller sets module vars
    return (False,False,False,False)

# We'll implement steering as a closure-like function using explicit pos args instead:
def steer(posx,posy,ang,tx,ty,allow_reverse=True,stop_dist=0.28,urgent=False):
    if dist(posx,posy,tx,ty) < stop_dist*S:
        return (False,False,False,False)
    desired = ang_of(tx-posx, ty-posy)
    diff = norm180(desired-ang)
    rev_desired = (desired+180.0)%360.0
    diff_rev = norm180(rev_desired-ang)
    fwd=back=left=right=False
    # decide forward vs reverse
    use_rev=False
    if allow_reverse:
        if abs(diff)>155 and abs(diff_rev)<35:
            use_rev=True
        elif urgent and abs(diff)>65 and abs(diff_rev)<95:
            # reversing arc escapes head-on bullets better
            use_rev=True
    if use_rev:
        back=True
        if diff_rev>6: right=True
        elif diff_rev<-6: left=True
        if abs(diff_rev)>55 and abs(diff)<abs(diff_rev):
            # turning in place may be better if neither direction close
            if abs(diff)>90: back=False
    else:
        if abs(diff)<=62 or urgent and abs(diff)<=95:
            fwd=True
        if diff>6: right=True
        elif diff<-6: left=True
        if abs(diff)>85 and not urgent:
            fwd=False  # turn in place
    return (fwd,back,left,right)

def turn_toward(ang, goal, tol=5.0):
    d=norm180(goal-ang)
    return (d<-tol, d>tol, d)

def lead_angle(px,py,tx,ty,vx,vy,speed_per_tick):
    # iterate
    t = dist(px,py,tx,ty)/max(speed_per_tick,1e-6)
    ang=ang_of(tx-px,ty-py)
    for _ in range(3):
        ax=tx+vx*t; ay=ty+vy*t
        ang=ang_of(ax-px,ay-py)
        d=dist(px,py,ax,ay)-0.28*S
        t=max(d,0)/max(speed_per_tick,1e-6)
        if t>200: t=200
    return ang,t

def point_along_points(points, d_along):
    if not points: return (0,0)
    acc=0.0
    for i in range(len(points)-1):
        ax,ay=points[i][0],points[i][1]; bx,by=points[i+1][0],points[i+1][1]
        seg=math.hypot(bx-ax,by-ay)
        if acc+seg>=d_along:
            t=(d_along-acc)/seg if seg>0 else 0
            return (ax+(bx-ax)*t, ay+(by-ay)*t)
        acc+=seg
    return (points[-1][0], points[-1][1])

def build_pred_list(ex,ey,evx,evy,px,py,my_cell):
    """Predicted enemy positions for ticks +0..90. Index k = position k ticks from now."""
    speed=math.hypot(evx,evy)
    if speed<0.003*S:
        return [(ex,ey)]*91
    vel_ang=ang_of(evx,evy)
    ec=cell_of(ex,ey)
    path=bfs_path(ec, my_cell)
    wps=[]
    for c in path[1:-1]:
        wps.append(center_of(c))
    wps.append((px,py))
    # first waypoint direction check
    if wps:
        d0=norm180(ang_of(wps[0][0]-ex,wps[0][1]-ey)-vel_ang)
    else:
        d0=999
    out=[(ex,ey)]
    if abs(d0)>55:
        # moving away from us: straight until wall, then stop
        wd=ray_wall_dist(ex,ey,vel_ang)
        stop_t=max((wd-0.2*S)/speed,0.0)
        for k in range(1,91):
            tt=min(k,stop_t)
            out.append((ex+evx*tt, ey+evy*tt))
        return out
    # travel along waypoints with turn pauses
    cx,cy=ex,ey; prev_dir=vel_ang
    for wi,wp in enumerate(wps):
        segd=math.hypot(wp[0]-cx,wp[1]-cy)
        if segd<1e-6: continue
        seg_ang=ang_of(wp[0]-cx,wp[1]-cy)
        if wi>0:
            turn=abs(norm180(seg_ang-prev_dir))
            pause=int(turn/10.0*0.6)
            for _ in range(pause):
                if len(out)>90: break
                out.append(out[-1])
        travel=segd/speed
        steps=int(math.ceil(travel))
        for s in range(1,steps+1):
            if len(out)>90: break
            tt=s/steps if steps else 1.0
            # position at integer tick: interpolate by distance travelled this tick approx
            frac=min(1.0, (speed*s)/segd) if segd>0 else 1.0
            out.append((cx+(wp[0]-cx)*frac, cy+(wp[1]-cy)*frac))
        cx,cy=wp; prev_dir=seg_ang
        if len(out)>90: break
    while len(out)<91:
        out.append(out[-1])
    return out[:91]

def lead_angle_pred(px_,py_,pred_list,spd_per_tick):
    if not pred_list: return ang_of(px_,py_),0
    t=dist(px_,py_,pred_list[0][0],pred_list[0][1])/max(spd_per_tick,1e-6)
    ang_aim=ang_of(pred_list[0][0]-px_,pred_list[0][1]-py_)
    for _ in range(3):
        kk=int(clamp(t,0,len(pred_list)-1))
        ax,ay=pred_list[kk]
        ang_aim=ang_of(ax-px_,ay-py_)
        t=max(dist(px_,py_,ax,ay)-0.28*S,0)/max(spd_per_tick,1e-6)
    return ang_aim,t

def eval_trace(ang, mx0,my0, target, teammates_vel, my_id, max_ticks=90, pred_list=None):
    """returns dict or None. teammates_vel list of (id,x,y,vx,vy)"""
    if sim is None: return None
    rad=math.radians(ang); ux,uy=math.sin(rad),-math.cos(rad)
    muzzle=0.28125*S; spd=4.5*(S/50.0)
    sx=mx0+ux*muzzle; sy=my0+uy*muzzle
    try:
        tr=sim.trace_bullet(sx,sy,ux*spd,uy*spd,owner=my_id,max_ticks=max_ticks,ticks_left=250)
    except Exception:
        return None
    pts=tr.get("points") or []
    if len(pts)<2:
        return {"min_dist":9999,"k":999,"hit_tank":tr.get("hit_tank"),"hit_shield":tr.get("hit_shield"),"bad":True}
    # total length
    total=0.0
    for i in range(len(pts)-1): total+=math.hypot(pts[i+1][0]-pts[i][0],pts[i+1][1]-pts[i][1])
    kmax=int(total/spd) if spd>0 else max_ticks
    if kmax>max_ticks: kmax=max_ticks
    if kmax<1: kmax=1
    tx,ty,tvx,tvy=target
    # precompute bullet positions per tick by walking segments once
    bullet_pos=[]
    _si=0; _acc=0.0; _seglen=0.0
    _seglens=[]
    for i in range(len(pts)-1):
        _seglens.append(math.hypot(pts[i+1][0]-pts[i][0],pts[i+1][1]-pts[i][1]))
    for k in range(1,kmax+1):
        _d=k*spd
        while _si < len(_seglens) and _acc+_seglens[_si] < _d:
            _acc+=_seglens[_si]; _si+=1
        if _si>=len(_seglens):
            bullet_pos.append((pts[-1][0],pts[-1][1]))
        else:
            _sl=_seglens[_si] or 1.0; _t=(_d-_acc)/_sl
            bullet_pos.append((pts[_si][0]+(pts[_si+1][0]-pts[_si][0])*_t, pts[_si][1]+(pts[_si+1][1]-pts[_si][1])*_t))
    best=1e18; bestk=999
    team_best=1e18
    self_best=1e18
    for k in range(1,kmax+1):
        bx,by=bullet_pos[k-1]
        if pred_list is not None and k+1 < len(pred_list):
            ex,ey=pred_list[k+1]
        else:
            ex=tx+tvx*(k+1); ey=ty+tvy*(k+1)
        dd=math.hypot(bx-ex,by-ey)
        if dd<best:
            # reject false intercepts through a wall (bullet point and predicted enemy on opposite sides)
            blocked=False
            if dd<0.45*S:
                for (rx1,ry1,rx2,ry2,x1,y1,x2,y2) in wall_rects:
                    if max(rx1,rx2) < min(bx,ex)-1 or min(rx1,rx2) > max(bx,ex)+1: continue
                    if max(ry1,ry2) < min(by,ey)-1 or min(ry1,ry2) > max(by,ey)+1: continue
                    if seg_intersect(bx,by,ex,ey,x1,y1,x2,y2): blocked=True; break
            if not blocked:
                best=dd; bestk=k
        # self (stationary assumption) after travelled >0.6S
        if k*spd>0.6*S:
            sd=math.hypot(bx-mx0,by-my0)
            if sd<self_best: self_best=sd
        for (_id,px_,py_,pvx,pvy) in teammates_vel:
            if k<=bestk+40:  # approx check all (cheap few)
                td=math.hypot(bx-(px_+pvx*(k+1)),by-(py_+pvy*(k+1)))
                if td<team_best: team_best=td
    # self check only up to intercept (bullet stops on hit; after miss we move away anyway)
    if bestk<900:
        sb=1e18
        for k in range(1,bestk+1):
            if k*spd<=0.6*S: continue
            bx,by=bullet_pos[k-1]
            sd=math.hypot(bx-mx0,by-my0)
            if sd<sb: sb=sd
        self_best=sb
        # if enemy is moving, intercept may miss: check trajectory a bit beyond intercept too
        if math.hypot(tvx,tvy)>0.015*S:
            for k in range(bestk+1, min(kmax,bestk+22)+1):
                bx,by=bullet_pos[k-1]
                sd=math.hypot(bx-mx0,by-my0)
                if sd<sb: sb=sd
            self_best=sb
    # teammate check only up to bestk recompute properly
    if teammates_vel and bestk<900:
        tb=1e18
        for k in range(1,bestk+1):
            bx,by=bullet_pos[k-1]
            for (_id,px_,py_,pvx,pvy) in teammates_vel:
                td=math.hypot(bx-(px_+pvx*(k+1)),by-(py_+pvy*(k+1)))
                if td<tb: tb=td
        team_best=tb
    bad=False
    if self_best < 0.36*S: bad=True
    if team_best < 0.32*S: bad=True
    ht=tr.get("hit_tank")
    # if trace hit a bad tank before our intercept (static), trajectory would stop - already truncated by length
    # if hit_tank is teammate/self and its hit tick <= bestk, mark bad
    ticks_hit=tr.get("ticks")
    if ht is not None and ht!=target_id_g and ticks_hit is not None:
        try:
            if int(ticks_hit) <= bestk+2: bad=True
        except Exception: pass
    return {"min_dist":best,"k":bestk,"hit_tank":ht,"hit_shield":bool(tr.get("hit_shield")),"bad":bad,"self_best":self_best,"team_best":team_best,"first_seg":(_seglens[0] if _seglens else 0.0)}

target_id_g = None

for raw_line in sys.stdin:
    line = raw_line.strip()
    if not line: continue
    try:
        obs = json.loads(line)
    except Exception:
        continue
    if obs.get("type")=="end": break
    if obs.get("type")!="tick": continue

    rnd = int(obs.get("round",0)); tick=int(obs.get("tick",0))
    tick_abs = rnd*100000+tick  # monotonic enough within match (rounds increase)
    if rnd!=prev_round or tick<prev_tick:
        reset_round(rnd)
    prev_round=rnd; prev_tick=tick

    my_id=int(obs.get("my_id",0))
    tanks=obs.get("tanks") or []
    me_raw = obs.get("me") or {}
    my_tank = next((t for t in tanks if int(t.get("id",-1))==my_id), {})
    me = {**my_tank, **me_raw}
    my_team = me.get("team")
    # Some obs may embed team in tanks only; fallback
    if my_team is None and my_tank.get("team") is not None: my_team=my_tank.get("team")
    out={"round":obs.get("round"),"tick":obs.get("tick"),"forward":False,"backward":False,"left":False,"right":False,"fire":False,"thought":""}
    if not me.get("alive"):
        prev_fire_sent=False
        print(json.dumps(out,ensure_ascii=False),flush=True); continue

    build_maze(obs)
    px=float(me.get("x",0)); py=float(me.get("y",0)); ang=float(me.get("angle",0))
    weapon=str(me.get("weapon") or "bullet")
    equip=me.get("equipment")
    phase=str(obs.get("phase") or "playing")
    mode=str(obs.get("mode") or "classic")

    # velocity tracking
    tank_by_id={}
    for t in tanks:
        tid=int(t.get("id",-999)); tank_by_id[tid]=t
        if tid==my_id: continue
        x=float(t.get("x",0)); y=float(t.get("y",0))
        old=vel.get(tid)
        if old and old[4]==tick-1 and old[5]==rnd:
            ivx=x-old[2]; ivy=y-old[3]
            # deaths / teleports guard
            if abs(ivx)>0.25*S or abs(ivy)>0.25*S:
                nvx=nvy=0.0
            else:
                nvx=0.55*ivx+0.45*old[0]; nvy=0.55*ivy+0.45*old[1]
        else:
            nvx=nvy=0.0
        vel[tid]=(nvx,nvy,x,y,tick,rnd)
    def get_vel(tid):
        v=vel.get(tid)
        return (v[0],v[1]) if v else (0.0,0.0)

    # mines memory from obs + events
    for m in (obs.get("mines") or []):
        try:
            mx_=float(m["x"]); my_=float(m["y"])
            if not any(dist(mx_,my_,a,b)<6 for a,b in mines_mem): mines_mem.append((mx_,my_))
        except Exception: pass
    for ev in (obs.get("events") or []):
        k=ev.get("kind")
        if k in ("mine_settled","mine_armed") and "x" in ev:
            mx_=float(ev["x"]); my_=float(ev["y"])
            if not any(dist(mx_,my_,a,b)<6 for a,b in mines_mem): mines_mem.append((mx_,my_))
        if k=="detonated" and ev.get("weapon")=="mine" and "x" in ev:
            mx_=float(ev["x"]); my_=float(ev["y"])
            mines_mem=[(a,b) for a,b in mines_mem if dist(mx_,my_,a,b)>0.6*S]

    # team msgs parse
    for msg in (obs.get("team_msgs") or []):
        txt=str(msg.get("text") or "")
        m=re.search(r'T(\d+)@(\d+),(\d+)',txt)
        if m:
            hint_target=int(m.group(1)); hint_expiry=tick+75

    # sim load (for traces / bullet threats)
    sim_ok=False
    if sim is not None:
        try:
            sim.load_obs(line); sim_ok=True
        except Exception:
            sim_ok=False

    enemies=[]; teammates=[]
    for t in tanks:
        if not t.get("alive"): continue
        tid=int(t.get("id",-1))
        if tid==my_id: continue
        if my_team is not None and t.get("team")==my_team: teammates.append(t)
        else: enemies.append(t)
    # target selection (single BFS distmap from my cell)
    _distmap=bfs_distmap(cell_of(px,py)) if enemies else {}
    def enemy_score(t):
        tid=int(t["id"]); evx,evy=get_vel(tid)
        d=dist(px,py,float(t["x"]),float(t["y"]))
        _dc=_distmap.get(cell_of(float(t["x"]),float(t["y"])))
        pd=(_dc*S if _dc is not None else d)
        sc=pd + 0.25*d
        eq=t.get("equipment") or {}
        if eq.get("kind")=="shield" and weapon=="bullet": sc+=0.7*S
        if tid==target_id: sc-=0.4*S
        return sc,pd,d
    chosen=None
    if enemies:
        scored=[]
        for t in enemies:
            sc,pd,d=enemy_score(t); scored.append((sc,t,pd,d))
        scored.sort(key=lambda z:z[0])
        chosen=scored[0][1]
        # hint override
        if hint_target is not None and tick<=hint_expiry:
            for sc,t,pd,d in scored:
                if int(t["id"])==hint_target and sc <= scored[0][0]+1.8*S:
                    chosen=t; break
        # hysteresis
        if target_id is not None and target_id!=int(chosen["id"]):
            for sc,t,pd,d in scored:
                if int(t["id"])==target_id and sc <= scored[0][0]+0.9*S:
                    chosen=t; break
        target_id=int(chosen["id"])
    else:
        target_id=None

    teammates_vel=[]
    for t in teammates:
        vx_,vy_=get_vel(int(t["id"])); teammates_vel.append((int(t["id"]),float(t["x"]),float(t["y"]),vx_,vy_))

    # ---------- threats ----------
    threat=None  # (arrival_tick_est, vx,vy, kind)
    threat_ticks=9999
    # bullets via trace
    if sim_ok:
        for b in (obs.get("bullets") or []):
            try:
                tl=int(b.get("ticks_left",250))
                tr=sim.trace_bullet_hit(float(b["x"]),float(b["y"]),float(b["vx"]),float(b["vy"]),owner=int(b.get("owner",-1)),max_ticks=45,ticks_left=tl)
                if tr.get("hit_tank")==my_id and not tr.get("hit_shield"):
                    tt=int(tr.get("ticks",999)) if tr.get("ticks") is not None else 999
                    if tt<threat_ticks: threat_ticks=tt; threat=(float(b["vx"]),float(b["vy"]),"bullet",float(b["x"]),float(b["y"]))
                elif tr.get("hit_tank")==my_id and tr.get("hit_shield"):
                    # shield deflects first; only threat if impact count low? shield exists so deflect
                    pass
            except Exception:
                pass
    # geometric near-miss for bullets (moving into a line that static trace misses)
    for b in (obs.get("bullets") or []):
        try:
            bx_=float(b["x"]); by_=float(b["y"]); bvx=float(b["vx"]); bvy=float(b["vy"])
            sp=math.hypot(bvx,bvy)
            if sp<1e-6: continue
            tstar=((px-bx_)*bvx+(py-by_)*bvy)/(sp*sp)
            _own = int(b.get("owner",-1))==my_id
            if tstar<0 or tstar>(34 if _own else 28): continue
            dmin=math.hypot(px-(bx_+bvx*tstar), py-(by_+bvy*tstar))
            if dmin<(0.50*S if _own else 0.34*S) and tstar<threat_ticks:
                threat_ticks=tstar; threat=(bvx,bvy,"bullet",bx_,by_)
        except Exception:
            pass
    # if we have shield equipment, normal bullets are deflected: reduce bullet threat urgency (still fragments etc matter)
    my_shield = bool(equip and isinstance(equip,dict) and equip.get("kind")=="shield")
    if my_shield and threat and threat[2]=="bullet":
        # shield circle radius maybe ~0.4S; deflection will happen, ignore unless impacts_left<=0
        try:
            if int(equip.get("impacts_left",2))>0: threat=None; threat_ticks=9999
        except Exception: pass

    # projectiles geometric
    proj_threat=None; proj_ticks=9999
    for p in (obs.get("projectiles") or []):
        kind=str(p.get("kind") or "")
        owner=int(p.get("owner",-1))
        if kind=="remote" and owner==my_id: continue
        if kind=="fragment" and not p.get("armed",True): continue
        x=float(p.get("x",0)); y=float(p.get("y",0)); vx=float(p.get("vx",0)); vy=float(p.get("vy",0))
        sp=math.hypot(vx,vy)
        if sp<1e-6: continue
        # closest approach
        rx,ry=px-x,py-y
        tstar=(rx*vx+ry*vy)/(sp*sp)
        if tstar<0 or tstar>40: continue
        cx=x+vx*tstar; cy=y+vy*tstar
        dmin=math.hypot(px-cx,py-cy)
        rad=0.30*S if kind!="fragment" else 0.26*S
        if kind=="homing" and owner==my_id:
            # locked onto us, or we are nearest tank to the missile: treat as threat
            _tgt=p.get("target")
            _nearest_me=True
            for _tt in tanks:
                if not _tt.get("alive") or int(_tt.get("id",-1))==my_id: continue
                if dist(x,y,float(_tt["x"]),float(_tt["y"])) < dist(x,y,px,py)-0.1*S: _nearest_me=False
            if (_tgt==my_id or (_nearest_me and p.get("locked"))) and dist(x,y,px,py)<2.4*S:
                if 10<proj_ticks: proj_ticks=10; proj_threat=(vx,vy,kind,x,y)
            elif dmin<rad and dist(x,y,px,py)<=1.6*S:
                if tstar<proj_ticks: proj_ticks=tstar; proj_threat=(vx,vy,kind,x,y)
            continue
        elif dmin<rad:
            if tstar<proj_ticks: proj_ticks=tstar; proj_threat=(vx,vy,kind,x,y)
        # homing enemy: it steers, if within 2S treat as threat even if current line misses
        if kind=="homing" and owner!=my_id and dist(x,y,px,py)<1.8*S:
            if proj_ticks>12: proj_ticks=12; proj_threat=(vx,vy,kind,x,y)
    if proj_threat and proj_ticks<threat_ticks:
        threat=proj_threat; threat_ticks=proj_ticks

    # lasers enemy active: beam segments near us
    laser_threat=False
    for lz in (obs.get("aimers") or []):
        # enemy laser sight line passing near us: sidestep before it fires
        if int(lz.get("owner",-1))==my_id: continue
        pts=lz.get("points") or []
        for i in range(len(pts)-1):
            d,_,_=seg_point_dist(px,py,pts[i][0],pts[i][1],pts[i+1][0],pts[i+1][1])
            if d<0.30*S: laser_threat=True
    for lz in (obs.get("lasers") or []):
        if int(lz.get("owner",-1))==my_id: continue
        pts=lz.get("points") or []
        for i in range(len(pts)-1):
            d,_,_=seg_point_dist(px,py,pts[i][0],pts[i][1],pts[i+1][0],pts[i+1][1])
            if d<0.32*S: laser_threat=True
    # death ray enemy charging/firing in our direction
    dr_threat=False; dr_charge=False
    for dr in (obs.get("death_rays") or []):
        if int(dr.get("owner",-1))==my_id: continue
        dr_charge=True
        origin=dr.get("origin") or [px,py]; a=float(dr.get("angle",0))
        to_me=ang_of(px-origin[0],py-origin[1])
        if abs(norm180(to_me-a))<35 and dist(px,py,origin[0],origin[1])<8*S:
            # check corridor distance
            ux,uy=dir_vec(a); proj=(px-origin[0])*ux+(py-origin[1])*uy
            if proj>0:
                perp=abs((px-origin[0])*(-uy)+(py-origin[1])*(ux))
                if perp<0.35*S: dr_threat=True
        if dr.get("phase")=="firing":
            end=dr.get("end")
            if end:
                d,_,_=seg_point_dist(px,py,origin[0],origin[1],float(end[0]),float(end[1]))
                if d<0.35*S: dr_threat=True

    # toro enemy charging toward us
    toro_threat=False
    for t in enemies:
        eq=t.get("equipment") or {}
        if eq.get("kind")=="el_toro" and eq.get("phase") in ("charge","running"):
            to_me=ang_of(px-float(t["x"]),py-float(t["y"]))
            if abs(norm180(to_me-float(t.get("angle",0))))<25 and dist(px,py,float(t["x"]),float(t["y"]))<3.5*S:
                toro_threat=True

    urgent_dodge = (threat is not None and threat_ticks<=28) or laser_threat or dr_threat or toro_threat
    if phase in ("frozen","reset"):
        urgent_dodge=False; threat=None

    # control locked / remote missile
    my_rc = me.get("my_rc_missile")
    control_locked = bool(me.get("control_locked"))
    thought=""
    action_fire=False; fwd=back=left=right=False

    # ---------- helper to compute dodge point ----------
    def compute_dodge_point():
        global dodge_point, dodge_until
        pref_perp=None
        # direction sources
        if threat is not None:
            vx,vy,kind = threat[0],threat[1],threat[2]
            sp=math.hypot(vx,vy) or 1.0; ux,uy=vx/sp,vy/sp
            # escape perpendicular to bullet velocity, also away from bullet pos line
            perps=[(-uy,ux),(uy,-ux)]
            pref_perp=None
            if len(threat)>4:
                bx_,by_=threat[3],threat[4]
                # closest point on bullet line to us; away vector = us - closest
                proj=(px-bx_)*ux+(py-by_)*uy
                awayx=px-(bx_+ux*proj); awayy=py-(by_+uy*proj)
                if math.hypot(awayx,awayy)>1e-6:
                    pref_perp=(awayx,awayy)
        elif laser_threat or dr_threat or toro_threat:
            # perpendicular to enemy facing / to nearest enemy
            if enemies:
                ux,uy=dir_vec(float(enemies[0].get("angle",0)))
                # if laser/death beam direction approx enemy->us, use that
                # use vector enemy->us
                ex=float(chosen["x"]) if chosen else px; ey=float(chosen["y"]) if chosen else py
                dx,dy=px-ex,py-ey; L=math.hypot(dx,dy) or 1; ux,uy=dx/L,dy/L
            else:
                ux,uy=1,0
            perps=[(-uy,ux),(uy,-ux)]
        else:
            return None
        best=None; bestsc=-1e18
        hx,hy=dir_vec(ang)
        for (sx_,sy_) in perps:
            for scale_ in (0.85,0.6,1.1):
                tx=px+sx_*scale_*S; ty=py+sy_*scale_*S
                # inside bounds
                if tx<0.15*S or ty<0.15*S or tx>MW*S-0.15*S or ty>MH*S-0.15*S: continue
                if not seg_clear(px,py,tx,ty,0.20*S):
                    continue
                sc=0
                # prefer direction aligned with current heading (can move sooner)
                sc += 0.9*S*max(0.0,(sx_*hx+sy_*hy))
                if pref_perp is not None:
                    _pl=math.hypot(pref_perp[0],pref_perp[1]) or 1.0
                    sc += 2.5*S*((sx_*pref_perp[0]+sy_*pref_perp[1])/_pl)
                # distance to walls via seg_clear margin already; penalize mine proximity
                for (mx_,my_) in mines_mem:
                    if dist(tx,ty,mx_,my_)<0.55*S: sc-=2*S
                # distance to enemy (avoid running into enemy)
                if chosen: sc -= 0.2*dist(tx,ty,float(chosen["x"]),float(chosen["y"]))
                # prefer staying in same / adjacent cell
                sc -= 0.3*dist(px,py,tx,ty)
                if sc>bestsc: bestsc=sc; best=(tx,ty)
        if best is None:
            # fallback: adjacent reachable cell centre maximising distance from threat line
            cc=cell_of(px,py); cand=[]
            for nb in ((cc[0]+1,cc[1]),(cc[0]-1,cc[1]),(cc[0],cc[1]+1),(cc[0],cc[1]-1),cc):
                if not (0<=nb[0]<MW and 0<=nb[1]<MH): continue
                if nb in blocked.get(cc,()): continue
                cand.append(center_of(nb))
            if cand:
                hx,hy=dir_vec(ang)
                best=max(cand, key=lambda p: (p[0]-px)*hx+(p[1]-py)*hy)
        return best

    # ---------- remote missile control ----------
    if my_rc:
        # steer missile
        if chosen:
            mvx=float(my_rc.get("vx",0)); mvy=float(my_rc.get("vy",0))
            mxm=float(my_rc.get("x",px)); mym=float(my_rc.get("y",py))
            evx,evy=get_vel(int(chosen["id"]))
            spd_m=4.5*(S/50.0)
            # aim point with teammate avoidance offset
            aimx=float(chosen["x"])+evx*8; aimy=float(chosen["y"])+evy*8
            for (tid2,tx2,ty2,tvx2,tvy2) in teammates_vel:
                dseg,tt,_len = seg_point_dist(tx2,ty2,mxm,mym,float(chosen["x"]),float(chosen["y"]))
                if dseg<0.35*S and 0.05<tt<0.95:
                    # offset aim perpendicular
                    dx,dy=float(chosen["x"])-mxm,float(chosen["y"])-mym; L=math.hypot(dx,dy) or 1
                    aimx+= -dy/L*0.6*S; aimy+= dx/L*0.6*S
            desired=lead_angle(mxm,mym,float(chosen["x"]),float(chosen["y"]),evx,evy,spd_m)[0]
            cmd=float(my_rc.get("angle",ang))
            dd=norm180(desired-cmd)
            # also consider velocity direction lag: if velocity already beyond desired, brake turn?
            right = dd>6; left = dd<-6
        out.update({"forward":False,"backward":False,"left":left,"right":right,"fire":False,"thought":"遥控中"})
        prev_fire_sent=False
        print(json.dumps(out,ensure_ascii=False),flush=True); continue

    if phase=="aftermath" and not urgent_dodge:
        # survive: stop, dodge handled below if urgent
        out["thought"]="残局待命"
        prev_fire_sent=False
        print(json.dumps(out,ensure_ascii=False),flush=True); continue
    if phase in ("frozen","reset"):
        out["thought"]=""
        print(json.dumps(out,ensure_ascii=False),flush=True); continue

    # ---------- dodge handling ----------
    if urgent_dodge:
        if dodge_point is None or tick>=dodge_until or (dodge_point and dist(px,py,dodge_point[0],dodge_point[1])<0.25*S):
            dp=compute_dodge_point()
            if dp: dodge_point=dp; dodge_until=tick+22
        # probe-based dodge: simulate candidate escapes in sim (enemy stationary, in-flight ordnance modelled)
        if dodge_point and sim_ok:
            try:
                _my_idx=next((i for i,t in enumerate(tanks) if int(t.get("id",-1))==my_id),0)
                _nt=len(tanks)
                _firebit=16 if (weapon=="gatling" and gatling_holding) else 0
                _base_masks=(1|4,1|8,2|4,2|8,4,8,1,2,0) if _nt<=4 else (1|4,1|8,2|4,2|8,4,8,0)
                _masks=[m|_firebit for m in _base_masks]
                _hor=14 if _nt<=4 else 10
                if threat is not None and len(threat)>2 and threat[2]=="homing":
                    _hor=30 if _nt<=4 else 22
                _plans=[]
                for _mk in _masks:
                    _plan=[]
                    for _tt in range(_hor):
                        _row=[0]*_nt; _row[_my_idx]=_mk; _plan.append(_row)
                    _plans.append(_plan)
                _res=sim.probe(_plans,watch=my_id)
                _ddx=dodge_point[0]-px; _ddy=dodge_point[1]-py; _dl=math.hypot(_ddx,_ddy) or 1.0; _ddx/= _dl; _ddy/= _dl
                def _disp_score(_mk):
                    _h=ang; _dx=_dy=0.0
                    for _ in range(5):
                        if _mk&8: _h+=10
                        if _mk&4: _h-=10
                        _ux,_uy=dir_vec(_h)
                        if _mk&1: _sp=4.0*(S/50.0)
                        elif _mk&2: _sp=-2.5*(S/50.0)
                        else: _sp=0.0
                        _dx+=_ux*_sp; _dy+=_uy*_sp
                    return _dx*_ddx+_dy*_ddy
                _best=None; _bestkey=None
                for _i,_r in enumerate(_res):
                    _hit=_r.get("hit_tick")
                    _surv=1 if _hit is None else 0
                    _key=(_surv, _hit if _hit is not None else 99, _disp_score(_masks[_i]))
                    if _bestkey is None or _key>_bestkey: _bestkey=_key; _best=_masks[_i]
                if _best is not None:
                    fwd=bool(_best&1); back=bool(_best&2); left=bool(_best&4); right=bool(_best&8)
                    if tick_abs-just_fired_abs==1 and weapon=="bullet": fwd=False
                    out.update({"forward":fwd,"backward":back,"left":left,"right":right,"fire":bool(_best&16),"thought":"躲弹"})
                    prev_fire_sent=bool(_best&16)
                    print(json.dumps(out,ensure_ascii=False),flush=True); continue
            except Exception:
                pass
        if dodge_point:
            fwd,back,left,right = steer(px,py,ang,dodge_point[0],dodge_point[1],allow_reverse=True,stop_dist=0.18,urgent=True)
            if tick_abs-just_fired_abs==1:
                fwd=False  # never forward tick after a normal bullet shot (turret tip self-hit)
            thought="躲弹"
            _gf = bool(weapon=="gatling" and gatling_holding)
            out.update({"forward":fwd,"backward":back,"left":left,"right":right,"fire":_gf,"thought":thought})
            prev_fire_sent=_gf
            print(json.dumps(out,ensure_ascii=False),flush=True); continue

    # ---------- check stuck ----------
    if stuck_pos is None:
        stuck_pos=(px,py); stuck_since=tick
    elif tick-stuck_since>=12:
        if dist(px,py,stuck_pos[0],stuck_pos[1])<0.12*S:
            # stationary too long (aiming stall / pressed on wall): reverse+turn override later
            unstuck_until=tick+5; unstuck_dir=1 if (tick//12)%2==0 else -1
        stuck_pos=(px,py); stuck_since=tick

    # ---------- crates ----------
    crates=obs.get("crates") or []
    desired_crate=None; crate_path_len=1e18
    my_cell=cell_of(px,py)
    mine_cells=set()
    for (mx_,my_) in mines_mem:
        if dist(px,py,mx_,my_)>0.9*S:
            mine_cells.add(cell_of(mx_,my_))
    for c in crates:
        try: cx_=float(c["x"]); cy_=float(c["y"])
        except Exception: continue
        cw=c.get("weapon"); ce=c.get("equip")
        want=False
        if ce:
            if not equip: want=True
        if cw:
            if weapon=="bullet": want=True
            elif weapon=="mine": want=True
            elif weapon in ("gatling",) and cw in ("laser","death_ray","frag"): want=False
        if not want: continue
        path=bfs_path(my_cell, cell_of(cx_,cy_), mine_cells)
        plen=(len(path)-1)*S + dist(px,py,cx_,cy_)
        if plen<crate_path_len: crate_path_len=plen; desired_crate=(cx_,cy_,path,cw,ce)

    # enemy data
    ex=ey=evx=evy=0.0; edist=9999; enemy_path_len=1e18; enemy_path=None
    if chosen:
        ex=float(chosen["x"]); ey=float(chosen["y"]); evx,evy=get_vel(int(chosen["id"]))
        edist=dist(px,py,ex,ey)
        enemy_path=bfs_path(my_cell, cell_of(ex,ey), mine_cells)
        enemy_path_len=(len(enemy_path)-1)*S+edist

    pred_list=None  # path prediction tested worse than straight extrapolation; disabled
    aggressive = bool(chosen and (tick-last_fire_round_tick>170))

    go_crate=False
    if desired_crate:
        dc=dist(px,py,desired_crate[0],desired_crate[1])
        if dc<1.35*S: go_crate=True
        elif not chosen: go_crate=True
        elif enemy_path_len>crate_path_len+1.0*S and enemy_path_len>2.6*S: go_crate=True
        elif mode=="brawl" and crate_path_len<enemy_path_len and edist>2.5*S: go_crate=True
        elif not los_clear(px,py,ex,ey) and crate_path_len<enemy_path_len: go_crate=True

    # ---------- weapon-specific firing decisions ----------
    fire_now=False; aim_goal=None; move_mode="approach"
    target_id_g = target_id  # for eval_trace bad check
    enemy_shielded=False
    if chosen:
        eqc=chosen.get("equipment") or {}
        if isinstance(eqc,dict) and eqc.get("kind")=="shield": enemy_shielded=True

    # unleash el_toro?
    toro_ready=False
    if not (equip and isinstance(equip,dict) and equip.get("kind")=="el_toro" and equip.get("phase")=="ready"):
        toro_first_tick=-1
    if equip and isinstance(equip,dict) and equip.get("kind")=="el_toro" and equip.get("phase")=="ready" and weapon=="bullet" and chosen:
        if pred_list:
            _tpx,_tpy=pred_list[min(12,len(pred_list)-1)]; lead_ang=ang_of(_tpx-px,_tpy-py)
        else:
            lead_ang,_t = lead_angle(px,py,ex,ey,evx,evy,4.5*(S/50.0))
        _esp=math.hypot(evx,evy)
        _enemy_coming = _esp>0.02*S and abs(norm180(ang_of(px-ex,py-ey)-ang_of(evx,evy)))<30
        _enemy_still = _esp<0.025*S
        if toro_first_tick<0: toro_first_tick=tick
        _toro_stale = (tick-toro_first_tick>35 and abs(norm180(lead_ang-ang))<25 and edist<3.2*S)
        if (abs(norm180(lead_ang-ang))<14 and 0.9*S<edist<2.7*S and (_enemy_coming or _enemy_still or edist<1.6*S)) or _toro_stale:
            # teammate cone check
            bad=False
            for (tid2,tx2,ty2,_,_) in teammates_vel:
                if dist(px,py,tx2,ty2)<3.2*S and abs(norm180(ang_of(tx2-px,ty2-py)-ang))<22: bad=True
            if not bad and ray_wall_dist(px,py,ang)>1.1*S:
                toro_ready=True

    # Broad sweep cache for bullet/frag
    immediate_best=None  # (angle, eval)
    if chosen and weapon in ("bullet","frag") and not go_crate and not toro_ready and sim_ok and not (equip and isinstance(equip,dict) and equip.get("kind")=="el_toro"):
        tgt=(ex,ey,evx,evy)
        cands=[]
        for cand_ang in (ang-10,ang,ang+10):
            ev=eval_trace(cand_ang%360.0,px,py,tgt,teammates_vel,my_id,max_ticks=90,pred_list=pred_list)
            if ev: cands.append((cand_ang%360.0,ev))
        # pick fireable
        fire_threshold = (0.34*S if aggressive else 0.29*S) if weapon=="bullet" else 0.32*S
        best=None
        for ca,ev in cands:
            if ev["bad"]: continue
            if ev["min_dist"]>fire_threshold: continue
            if weapon=="bullet" and ev["k"]>30: continue
            if weapon!="bullet" and ev["k"]>75: continue
            if weapon=="bullet" and ev["k"]>20 and ev["min_dist"]>0.16*S: continue
            if weapon=="bullet" and math.hypot(evx,evy)>0.03*S and ev["k"]>24 and not aggressive: continue
            if weapon!="bullet" and ev["k"]>26 and ev["min_dist"]>0.22*S: continue
            if weapon=="bullet":
                _live=int(me.get("live_bullets",0) or 0)
                if _live>=3 and not (ev["k"]<=18 and ev["min_dist"]<0.16*S): continue
                if _live>=4 and not (ev["k"]<=12 and ev["min_dist"]<0.12*S): continue
            if weapon=="bullet" and enemy_shielded and ev["hit_shield"]: continue
            if weapon=="bullet" and ev["hit_shield"] and ev["hit_tank"]!=target_id:
                # shield deflected trajectory unpredictable wrt moving targets
                if ev["min_dist"]>0.15*S: continue
            if weapon=="bullet" and ev["hit_tank"]!=target_id and ev["k"]*4.5*(S/50.0) > ev.get("first_seg",0.0)+0.15*S and not (aggressive and ev["k"]<=16):
                # speculative bounce intercept vs (likely moving) target: suicide-prone, skip
                continue
            key=(ev["min_dist"],ev["k"])
            if best is None or key<best[0]: best=(key,ca,ev)
        if best: immediate_best=(best[1],best[2])
        # broad sweep periodically if no immediate
        if immediate_best is None and tick%(7 if len(tanks)<=5 else 17)==0 and edist<5.5*S:
            base=round(ang/10.0)*10.0
            bb=None
            for kk in range(-18,18):
                ca=(base+kk*10)%360.0
                # muzzle for broad angles far from current would be different if we turn in place: center same
                ev=eval_trace(ca,px,py,tgt,teammates_vel,my_id,max_ticks=80,pred_list=pred_list)
                if not ev or ev["bad"]: continue
                if ev["min_dist"]>0.28*S: continue
                if weapon=="bullet" and ev["k"]>32: continue
                if weapon=="bullet" and ev["hit_tank"]!=target_id and ev["k"]*4.5*(S/50.0) > ev.get("first_seg",0.0)+0.15*S: continue
                if weapon=="bullet" and enemy_shielded and ev["hit_shield"]: continue
                key=(ev["min_dist"],ev["k"])
                if bb is None or key<bb[0]: bb=(key,ca,ev)
            if bb:
                broad_angle=bb[1]; broad_score=bb[2]["min_dist"]; broad_hit_tick=bb[2]["k"]; broad_until=tick+6

    # Decide firing by weapon
    if control_locked and weapon not in ("remote",):
        # death_ray firing/charging, toro running, etc: allow turn for death_ray charging tracking below
        pass

    if chosen and not go_crate:
        if toro_ready:
            fire_now=True; thought="蛮牛冲锋"; move_mode="hold"
            # rising edge only
            if prev_fire_sent: fire_now=False
        elif weapon=="bullet" and not enemy_shielded or (weapon=="bullet" and enemy_shielded and immediate_best):
            # shielded enemy: don't fire bullet unless trace (immediate_best already filters shield hits for target? keep cautious)
            if enemy_shielded and weapon=="bullet":
                # aim/approach only, maybe fire if immediate hit_tank==target and not hit_shield (eval through shield? bullet would hit shield first so trace would hit_shield)
                pass
            else:
                aim_goal_direct,_ = (lead_angle_pred(px,py,pred_list,4.5*(S/50.0)) if pred_list else lead_angle(px,py,ex,ey,evx,evy,4.5*(S/50.0)))
                aim_goal=aim_goal_direct
                if immediate_best and not prev_fire_sent and tick_abs-last_shot_tick_abs>=2:
                    try:
                        if int(me.get("live_bullets",0)) < int(me.get("max_bullets",5)): fire_now=True
                    except Exception: fire_now=True
                    if fire_now:
                        # choose turn toward immediate angle this tick
                        ca=immediate_best[0]; dd=norm180(ca-ang)
                        left = dd<-4; right=dd>4
                        fwd=back=False
                        thought="开火"; move_mode="hold"
                        last_shot_tick_abs=tick_abs; just_fired_abs=tick_abs
                # aim goal from broad if better and within 120 deg
                if not fire_now and broad_angle is not None and tick<=broad_until and not aggressive:
                    if abs(norm180(broad_angle-ang))<=120 and broad_score<0.20*S:
                        aim_goal=broad_angle
        elif weapon=="frag":
            aim_goal_direct,_t2 = (lead_angle_pred(px,py,pred_list,4.5*(S/50.0)) if pred_list else lead_angle(px,py,ex,ey,evx,evy,4.5*(S/50.0)))
            aim_goal=aim_goal_direct
            myfrag=me.get("my_frag")
            if myfrag:
                # detonate?
                fx=float(myfrag.get("x",0)); fy=float(myfrag.get("y",0))
                d_enemy=dist(fx,fy,ex,ey); d_me=dist(fx,fy,px,py)
                # teammate near frag?
                team_near=False
                for (tid2,tx2,ty2,_,_) in teammates_vel:
                    if dist(fx,fy,tx2,ty2)<d_enemy-0.2*S: team_near=True
                wall_between = not los_clear(fx,fy,px,py)
                if d_enemy<1.05*S and (d_me>2.6*S or (wall_between and d_me>1.2*S)) and not team_near and not prev_fire_sent:
                    fire_now=True; thought="引爆"
                    # move away after? this tick backward if possible to increase distance: backward along facing (frag ahead)
                    back=True; fwd=False
                elif d_me<0.65*S:
                    # move away forward? frag is ahead presumably; back up
                    back=True
                    thought="避破片"
            else:
                if immediate_best and not prev_fire_sent:
                    ca=immediate_best[0]; dd=norm180(ca-ang)
                    left=dd<-4; right=dd>4; fwd=back=False
                    fire_now=True; thought="发射破片"; move_mode="hold"; last_shot_tick_abs=tick_abs
                elif broad_angle is not None and tick<=broad_until and abs(norm180(broad_angle-ang))<=120:
                    aim_goal=broad_angle
        elif weapon=="laser":
            aim_goal_direct=ang_of(ex-px,ey-py); aim_goal=aim_goal_direct
            aimer=me.get("my_aimer")
            if aimer and not prev_fire_sent:
                pts=aimer
                # evaluate
                ok=False
                cum=0.0; enemy_proj=None; enemy_d=1e18
                segs=[]
                for i in range(len(pts)-1):
                    ax_,ay_=pts[i][0],pts[i][1]; bx_,by_=pts[i+1][0],pts[i+1][1]
                    seglen=math.hypot(bx_-ax_,by_-ay_)
                    dseg,tt,along=seg_point_dist(ex,ey,ax_,ay_,bx_,by_)
                    segs.append((cum,ax_,ay_,bx_,by_))
                    if dseg<enemy_d: enemy_d=dseg; enemy_proj=cum+along
                    cum+=seglen
                if enemy_d<0.32*S and enemy_proj is not None:
                    ok=True
                    # teammate before enemy
                    for (tid2,tx2,ty2,_,_) in teammates_vel:
                        for (c0,ax_,ay_,bx_,by_) in segs:
                            dseg,tt,along=seg_point_dist(tx2,ty2,ax_,ay_,bx_,by_)
                            if dseg<0.28*S and c0+along < enemy_proj-0.05*S: ok=False
                    # self bounce segments
                    if ok:
                        for (c0,ax_,ay_,bx_,by_) in segs:
                            if c0<0.5*S: continue
                            dseg,_,_=seg_point_dist(px,py,ax_,ay_,bx_,by_)
                            if dseg<0.28*S: ok=False
                if ok:
                    fire_now=True; thought="激光"; move_mode="hold"; left=right=False; last_shot_tick_abs=tick_abs
        elif weapon=="gatling":
            lead_ang,_ = (lead_angle_pred(px,py,pred_list,5.5*(S/50.0)) if pred_list else lead_angle(px,py,ex,ey,evx,evy,5.5*(S/50.0)))
            aim_goal=lead_ang
            gat=me.get("gatling") or {}
            spinning=bool(gat.get("spinning") or gat.get("active"))
            # teammate cone
            team_cone=False
            for (tid2,tx2,ty2,_,_) in teammates_vel:
                if dist(px,py,tx2,ty2)<edist and abs(norm180(ang_of(tx2-px,ty2-py)-lead_ang))<9: team_cone=True
            front_wall=ray_wall_dist(px,py,ang)
            if gatling_holding or spinning:
                if edist<6.5*S and edist>0.9*S and front_wall>0.55*S and not team_cone:
                    fire_now=True; gatling_holding=True; thought="加特林"
                else:
                    fire_now=False; gatling_holding=False
            else:
                _gat_stale = (tick-last_fire_round_tick>45 and edist<3.8*S and edist>0.8*S and abs(norm180(lead_ang-ang))<55)
                if (edist<4.2*S and edist>1.3*S and abs(norm180(lead_ang-ang))<35 and front_wall>0.9*S and los_clear(px,py,ex,ey) and not team_cone) or (_gat_stale and not team_cone and front_wall>0.35*S):
                    fire_now=True; gatling_holding=True; thought="预热"
            if weapon!="gatling": gatling_holding=False
        elif weapon=="homing":
            lead_ang,_ = (lead_angle_pred(px,py,pred_list,4.5*(S/50.0)) if pred_list else lead_angle(px,py,ex,ey,evx,evy,4.5*(S/50.0)))
            aim_goal=lead_ang
            # fire if roughly aimed; ensure enemy likely nearest to missile at t=50 (straight phase endpoint)
            if not prev_fire_sent and abs(norm180(lead_ang-ang))<25 and edist<5.0*S and edist>1.4*S:
                ok_h=True
                if sim_ok and pred_list:
                    # endpoint approx: enemy predicted pos at 50 vs our pos (we will move away, so require enemy closer to its 50t pos than we are to it by margin, or far engagement)
                    e50=pred_list[min(50,len(pred_list)-1)]
                    if dist(px,py,e50[0],e50[1]) < dist(ex,ey,e50[0],e50[1])+1.2*S and edist<2.5*S:
                        ok_h=False
                if ok_h:
                    fire_now=True; thought="追踪弹"; move_mode="hold"; last_shot_tick_abs=tick_abs
        elif weapon=="remote":
            lead_ang=ang_of(ex-px,ey-py)
            aim_goal=lead_ang
            if not prev_fire_sent and abs(norm180(lead_ang-ang))<16 and edist>1.0*S:
                # teammate in front cone?
                bad=False
                for (tid2,tx2,ty2,_,_) in teammates_vel:
                    if dist(px,py,tx2,ty2)<edist and abs(norm180(ang_of(tx2-px,ty2-py)-ang))<14: bad=True
                if not bad:
                    fire_now=True; thought="遥控发射"; move_mode="hold"; last_shot_tick_abs=tick_abs
        elif weapon=="death_ray":
            # lead for 16 ticks ahead enemy pos (path-predicted)
            if pred_list:
                aimx,aimy=pred_list[min(16,len(pred_list)-1)]
            else:
                aimx=ex+evx*16; aimy=ey+evy*16
            aim_goal=ang_of(aimx-px,aimy-py)
            mydr=me.get("my_death_ray")
            if mydr and mydr.get("phase")=="charging":
                thought="蓄力死光"; move_mode="hold"
                # turn tracking handled by aim_goal below (no move)
            elif not prev_fire_sent and abs(norm180(aim_goal-ang))<10:
                # teammate / other enemy along ray before target?
                ux,uy=dir_vec(ang); bad=False
                # ray to outer bounds
                ray_len=10*S
                for (tid2,tx2,ty2,tvx2,tvy2) in teammates_vel:
                    proj=(tx2-px)*ux+(ty2-py)*uy
                    perp=abs((tx2-px)*(-uy)+(ty2-py)*(ux))
                    if 0<proj<ray_len and perp<0.35*S: bad=True
                # other enemies before chosen along ray are acceptable (beam may bend/hit them, still kill someone) but chosen is primary
                if not bad and edist>0.8*S:
                    fire_now=True; thought="死光蓄力"; move_mode="hold"; death_fired=True; last_shot_tick_abs=tick_abs
        elif weapon=="mine":
            aim_goal=ang_of(ex-px,ey-py)
            # placement handled below after movement decision (need behind enemy)
            pass
        else:
            # bullet but shielded enemy etc.
            if chosen:
                aim_goal,_ = (lead_angle_pred(px,py,pred_list,4.5*(S/50.0)) if pred_list else lead_angle(px,py,ex,ey,evx,evy,4.5*(S/50.0)))

    if weapon!="gatling": gatling_holding=False if not (me.get("gatling") or {}).get("spinning") else gatling_holding

    # ---------- movement ----------
    if fire_now and move_mode=="hold" and not (weapon=="gatling"):
        # for bullet/frag immediate cases we already set turn; for others hold position (turn allowed)
        # keep fwd/back as set (frag detonate back)
        if weapon in ("bullet","frag") and (thought in ("开火","发射破片")):
            pass
        else:
            fwd=False
            # allow turning toward aim_goal below
    elif go_crate and desired_crate:
        # path waypoints
        path=desired_crate[2]
        wp_point=(desired_crate[0],desired_crate[1])
        if len(path)>1:
            # lookahead
            pts=[center_of(c) for c in path[1:]]
            pts.append((desired_crate[0],desired_crate[1]))
            # choose furthest clear within next 4
            chosen_wp=pts[0]
            for cand in pts[:4]:
                if seg_clear(px,py,cand[0],cand[1],0.21*S): chosen_wp=cand
                else: break
            wp_point=chosen_wp
        fwd,back,left,right = steer(px,py,ang,wp_point[0],wp_point[1],allow_reverse=True,stop_dist=0.18)
        # if we can still shoot enemy and aligned very close, immediate_best handled? go_crate suppresses fire except toro. keep moving
        thought="拾箱"
        fire_now=False
    elif weapon=="frag" and me.get("my_frag"):
        # retreat from own frag projectile while it flies (fragments after detonation are lethal in corridor)
        _fx=float(me["my_frag"].get("x",px)); _fy=float(me["my_frag"].get("y",py))
        _dx=px-_fx; _dy=py-_fy; _L=math.hypot(_dx,_dy) or 1.0
        _tx=px+_dx/_L*0.9*S; _ty=py+_dy/_L*0.9*S
        if seg_clear(px,py,_tx,_ty,0.18*S):
            fwd,back,left,right=steer(px,py,ang,_tx,_ty,allow_reverse=True,stop_dist=0.15,urgent=True)
        else:
            back=True
        thought="避破片"
    elif chosen:
        # combat / approach movement
        los = los_clear(px,py,ex,ey)
        # desired aim angle for turning
        if aim_goal is None:
            aim_goal=ang_of(ex-px,ey-py)
        # distance management by weapon
        ideal_min=1.25*S; ideal_max=2.4*S
        if aggressive and weapon in ("bullet","frag"): ideal_min=0.85*S; ideal_max=1.7*S
        if weapon in ("laser","death_ray","gatling"): ideal_min=1.6*S; ideal_max=3.2*S
        if weapon=="frag": ideal_min=1.8*S; ideal_max=3.0*S
        if weapon=="mine": ideal_min=2.0*S
        if equip and equip.get("kind")=="el_toro": ideal_min=1.4*S; ideal_max=2.6*S
        if fire_now and weapon=="gatling":
            # hold mostly, turn toward aim
            l_,r_,_=turn_toward(ang,aim_goal,5); left,right=l_,r_
            fwd=back=False
            if dist(px,py,ex,ey)<ideal_min:
                back=True
        elif fire_now:
            # hold position, turn handled in fire branches (bullet) or aim turning
            if weapon not in ("bullet","frag"):
                l_,r_,_=turn_toward(ang,aim_goal,5); left,right=l_,r_
                fwd=back=False
            # bullet/frag: already set
        else:
            # not firing: either turn to aim (if in combat range & LOS) or move along path
            aim_diff=abs(norm180(aim_goal-ang))
            in_combat_range = edist<3.0*S
            death_charging=False
            if weapon=="death_ray" and me.get("my_death_ray") and me["my_death_ray"].get("phase")=="charging":
                death_charging=True
            if death_charging:
                l_,r_,_=turn_toward(ang,aim_goal,4); left,right=l_,r_; fwd=back=False; thought="蓄力死光"
            elif los and in_combat_range and weapon in ("bullet","frag","laser","death_ray","homing","remote"):
                # turn in place to aim, unless too close/far adjust
                l_,r_,_=turn_toward(ang,aim_goal,5)
                if edist<ideal_min:
                    # back away while turning? move backward (heading toward enemy) retreats straight
                    back=True; left,right=l_,r_
                    # if aim diff large, turning in place while backing is okay
                elif edist>ideal_max and aim_diff<35:
                    # move forward toward enemy while turning slight
                    fwd,back,left,right = steer(px,py,ang,ex+evx*4,ey+evy*4,allow_reverse=True,stop_dist=ideal_min)
                elif aim_diff>25 and edist>=ideal_min:
                    # don't sit still turning while enemy aims at us: arc forward toward enemy
                    fwd,back,left,right = steer(px,py,ang,ex+evx*4,ey+evy*4,allow_reverse=True,stop_dist=ideal_min)
                else:
                    left,right=l_,r_; fwd=back=False
                thought="瞄准" if not thought else thought
            elif los and edist<3.2*S and weapon=="gatling":
                # turn to aim while maybe slight move
                l_,r_,_=turn_toward(ang,aim_goal,5); left,right=l_,r_
                if edist>ideal_max and aim_diff<40: fwd=True
                elif edist<ideal_min: back=True
            else:
                # navigate BFS toward enemy (stop at ideal range if LOS path point)
                path=enemy_path or bfs_path(my_cell, cell_of(ex,ey), mine_cells)
                # build waypoint points: cell centers then enemy pos
                pts=[center_of(c) for c in path[1:]]
                if pts and dist(pts[-1][0],pts[-1][1],ex,ey)<0.6*S: pts[-1]=(ex,ey)
                elif not pts: pts=[(ex,ey)]
                else: pts.append((ex,ey))
                # if LOS and within ideal_max+something, go directly to a point at ideal distance from enemy along line
                wp=pts[0]
                if los and edist<4.5*S:
                    # point toward enemy but stop ideal_min away: steer logic stop_dist dynamic hard; use target point at distance ideal_min from enemy toward us
                    dx,dy=ex-px,ey-py; L=math.hypot(dx,dy) or 1
                    tx_stop=ex-dx/L*ideal_min; ty_stop=ey-dy/L*ideal_min
                    if dist(px,py,tx_stop,ty_stop)>0.25*S:
                        wp=(tx_stop,ty_stop)
                        fwd,back,left,right=steer(px,py,ang,wp[0],wp[1],allow_reverse=True,stop_dist=0.22)
                    else:
                        # at ideal spot: turn to aim
                        l_,r_,_=turn_toward(ang,aim_goal,5); left,right=l_,r_; fwd=back=False
                else:
                    # lookahead furthest clear up to 4 cell centers
                    chosen_wp=pts[0]
                    for cand in pts[:4]:
                        if seg_clear(px,py,cand[0],cand[1],0.21*S): chosen_wp=cand
                        else: break
                    fwd,back,left,right=steer(px,py,ang,chosen_wp[0],chosen_wp[1],allow_reverse=True,stop_dist=0.20)
                thought="追击" if not thought else thought
        # mine placement while moving
        if weapon=="mine" and not prev_fire_sent and not fire_now:
            try: mines_left=int(me.get("mines_left",0))
            except Exception: mines_left=0
            if mines_left>0:
                hx,hy=dir_vec(ang)
                behind_dot=((ex-px)*hx+(ey-py)*hy)
                if behind_dot < -0.2*S and 1.1*S<edist<3.2*S:
                    # drop point behind
                    dxp=px-hx*0.5*S; dyp=py-hy*0.5*S
                    bad=False
                    for (tid2,tx2,ty2,_,_) in teammates_vel:
                        if dist(dxp,dyp,tx2,ty2)<0.8*S: bad=True
                    if not bad:
                        fire_now=True; thought="布雷"
                        # ensure moving forward away next ticks (this tick forward if facing path)
                        fwd=True; back=False
    else:
        # no enemy: wander to center / crate already handled
        if desired_crate:
            path=desired_crate[2]; pts=[center_of(c) for c in path[1:]]+[(desired_crate[0],desired_crate[1])]
            wp=pts[0] if pts else (desired_crate[0],desired_crate[1])
            fwd,back,left,right=steer(px,py,ang,wp[0],wp[1],allow_reverse=True,stop_dist=0.2)
            thought="拾箱"
        else:
            # stay still (aftermath etc handled)
            thought="待机"

    # unstuck override
    if tick<unstuck_until:
        back=True; fwd=False
        left = unstuck_dir<0; right=unstuck_dir>0
        thought="脱困"

    # ---- hard safety rules ----
    # never forward the tick after a bullet shot
    if tick_abs-just_fired_abs==1 and weapon=="bullet":
        fwd=False
        # if we were going to forward into ... allow back/turn as set
    # also if we fired last tick (prev_fire_sent and weapon bullet and last shot recent) - covered
    # avoid reversing onto remembered mine within 0.45S of rear point predicted
    if back and mines_mem:
        hx,hy=dir_vec(ang)
        rearx=px-hx*0.45*S; reary=py-hy*0.45*S
        for (mx_,my_) in mines_mem:
            if dist(rearx,reary,mx_,my_)<0.45*S:
                back=False; break
    if fwd and mines_mem:
        hx,hy=dir_vec(ang)
        frontx=px+hx*0.45*S; fronty=py+hy*0.45*S
        for (mx_,my_) in mines_mem:
            if dist(frontx,fronty,mx_,my_)<0.40*S:
                # stop before mine: cancel forward (turning may still...)
                fwd=False; break
    # don't fire bullet if prev tick fired (latch); last_shot check already done before setting fire_now
    if weapon=="bullet" and fire_now and prev_fire_sent:
        fire_now=False
    # control locked non-remote: suppress movement (except death charge turning)
    if control_locked and not my_rc:
        # allow only turning if death_ray charging
        if weapon=="death_ray" and me.get("my_death_ray") and me["my_death_ray"].get("phase")=="charging":
            fwd=back=False
        elif equip and isinstance(equip,dict) and equip.get("kind")=="el_toro" and equip.get("phase") in ("charge","running"):
            fwd=back=left=right=False; fire_now=False
        else:
            # remote handled; death firing
            if me.get("my_death_ray") and me["my_death_ray"].get("phase")=="firing":
                fwd=back=left=right=False; fire_now=False
            # else leave (gatling not locked)

    if not thought:
        thought="追击" if chosen else "待机"
    out.update({"forward":bool(fwd),"backward":bool(back),"left":bool(left),"right":bool(right),"fire":bool(fire_now),"thought":thought[:8]})
    # record just_fired for bullet only when we actually fire bullet weapon and not toro
    is_toro_fire = bool(equip and isinstance(equip,dict) and equip.get("kind")=="el_toro" and chosen and fire_now and weapon=="bullet" and abs(norm180(ang_of(ex-px,ey-py)-ang))<20 and thought=="蛮牛冲锋")
    if fire_now and weapon=="bullet" and not is_toro_fire:
        just_fired_abs=tick_abs
    # say
    if my_team is not None and chosen and tick-last_say_tick>=18:
        send=False
        if tick-last_say_tick>=50: send=True
        if tick<3: send=True
        if send:
            cx_,cy_=cell_of(ex,ey)
            out["say"]=f"T{target_id}@{cx_},{cy_} {weapon[:4]}"
            last_say_tick=tick
    prev_fire_sent=bool(fire_now)
    if fire_now: last_fire_round_tick=tick
    print(json.dumps(out,ensure_ascii=False),flush=True)
