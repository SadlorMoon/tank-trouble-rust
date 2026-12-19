#!/usr/bin/env python3
"""ApexTank v6 - probe dodge + trace snipe + BFS nav + weapon master."""
import json, math, sys
from pathlib import Path
from collections import deque
def _load_sim():
    here = Path(__file__).resolve().parent
    for cand in (here, here.parent / "sdk", Path("sdk")):
        if (cand / "sim_client.py").is_file():
            if str(cand) not in sys.path: sys.path.insert(0, str(cand))
            from sim_client import SimClient
            return SimClient
    for cand in (Path("/tmp/tank-sdk/saver/sdk"), Path("./mybot")):
        if (cand / "sim_client.py").is_file():
            if str(cand) not in sys.path: sys.path.insert(0, str(cand))
            from sim_client import SimClient
            return SimClient
    raise RuntimeError("sim_client not found")
SimClient = _load_sim()
try:
    sim = SimClient()
    sim.rules()
    try:
        sim.load_obs({"maze": {"width": 3, "height": 3, "walls": []}, "tanks": [{"id": 0, "x": 192, "y": 192, "angle": 0, "alive": True}, {"id": 1, "x": 320, "y": 320, "angle": 0, "alive": True}]})
        sim.trace_bullet_hit(192, 100, 0, -8.0, owner=0, max_ticks=10, ticks_left=250)
        sim.probe([[[0, 0]] * 5], watch=0)
    except Exception: pass
except Exception as e:
    print(f"sim init failed: {e}", file=sys.stderr)
    sim = None
F,B,L,R,FIRE = 1,2,4,8,16
def ang_diff(a,b): return (a-b+180.0)%360.0-180.0
def dist2(ax,ay,bx,by):
    dx=ax-bx; dy=ay-by; return dx*dx+dy*dy
def point_seg_dist(px,py,x1,y1,x2,y2):
    dx=x2-x1; dy=y2-y1
    if dx==0 and dy==0: return math.hypot(px-x1,py-y1)
    t=((px-x1)*dx+(py-y1)*dy)/(dx*dx+dy*dy); t=max(0.0,min(1.0,t))
    return math.hypot(px-(x1+t*dx),py-(y1+t*dy))
def angle_to(sx,sy,tx,ty): return (math.degrees(math.atan2(tx-sx,-(ty-sy)))%360.0)
prev_fire=False; fire_cooldown=99; last_positions=deque(maxlen=20); last_say_tick=-100; inbox_memory={}
_cached_blocked=None; _cached_whs=None
_mine_mem=[]; _mine_mem_round=None
def cell_of(x,y,S):
    try: return (int(math.floor(x/S)), int(math.floor(y/S)))
    except Exception: return (0,0)
def build_blocked_edges(maze):
    try:
        w=int(maze.get("width",5)); h=int(maze.get("height",5)); S=float(maze.get("scale",96.0)); walls=maze.get("walls",[]) or []
    except Exception: return set(),5,5,96.0
    horiz=[]; vert=[]
    for seg in walls:
        try: x1,y1,x2,y2=float(seg[0]),float(seg[1]),float(seg[2]),float(seg[3])
        except Exception: continue
        if abs(y2-y1)<abs(x2-x1): y=(y1+y2)*0.5; xa,xb=(x1,x2) if x1<=x2 else (x2,x1); horiz.append((y,xa,xb))
        else: x=(x1+x2)*0.5; ya,yb=(y1,y2) if y1<=y2 else (y2,y1); vert.append((x,ya,yb))
    blocked=set()
    for cy in range(h):
        for cx in range(w):
            if cx+1<w:
                ex=(cx+1)*S; ya,yb=cy*S,(cy+1)*S; hit=False
                for (x,wy1,wy2) in vert:
                    if abs(x-ex)<S*0.25 and not (wy2<ya+S*0.1 or wy1>yb-S*0.1): hit=True; break
                if hit: blocked.add(((cx,cy),(cx+1,cy))); blocked.add(((cx+1,cy),(cx,cy)))
            if cy+1<h:
                ey=(cy+1)*S; xa,xb=cx*S,(cx+1)*S; hit=False
                for (y,wx1,wx2) in horiz:
                    if abs(y-ey)<S*0.25 and not (wx2<xa+S*0.1 or wx1>xb-S*0.1): hit=True; break
                if hit: blocked.add(((cx,cy),(cx,cy+1))); blocked.add(((cx,cy+1),(cx,cy)))
    return blocked,w,h,S
def bfs_next_waypoint(maze,sx,sy,tx,ty):
    global _cached_blocked, _cached_whs
    try:
        try: _key=(int(maze.get("width",5)),int(maze.get("height",5)),float(maze.get("scale",96.0)),len(maze.get("walls",[]) or []))
        except Exception: _key=None
        if _key is not None and _key==_cached_whs and _cached_blocked is not None:
            blocked,w,h,S=_cached_blocked
        else:
            blocked,w,h,S=build_blocked_edges(maze)
            _cached_whs=_key; _cached_blocked=(blocked,w,h,S)
        sc=(max(0,min(w-1,cell_of(sx,sy,S)[0])),max(0,min(h-1,cell_of(sx,sy,S)[1])))
        tc=(max(0,min(w-1,cell_of(tx,ty,S)[0])),max(0,min(h-1,cell_of(tx,ty,S)[1])))
        if sc==tc: return (tx,ty)
        from collections import deque as dq
        q=dq([sc]); prev={sc:None}
        while q:
            cur=q.popleft()
            if cur==tc: break
            cx,cy=cur
            for dx,dy in ((1,0),(-1,0),(0,1),(0,-1)):
                nb=(cx+dx,cy+dy)
                if not (0<=nb[0]<w and 0<=nb[1]<h): continue
                if nb in prev: continue
                if (cur,nb) in blocked: continue
                prev[nb]=cur; q.append(nb)
        if tc not in prev: return None
        cur=tc
        while prev[cur] is not None and prev[cur]!=sc: cur=prev[cur]
        return ((cur[0]+0.5)*S,(cur[1]+0.5)*S)
    except Exception: return None
for line in sys.stdin:
    if not line.strip(): continue
    try: obs=json.loads(line)
    except Exception: continue
    if obs.get("type")=="end": break
    if obs.get("type")!="tick": continue
    try:
        rnd=obs.get("round"); tick=obs.get("tick",0); my_id=int(obs.get("my_id",0))
        tanks=obs.get("tanks") or []; me_obs=obs.get("me") or {}
        my_tank=next((t for t in tanks if int(t.get("id",-1))==my_id),None)
        if my_tank is None: my_tank={}
        me={}; me.update(my_tank); me.update(me_obs); me["id"]=my_id
        alive=bool(me.get("alive",False))
        out={"round":rnd,"tick":tick,"forward":False,"backward":False,"left":False,"right":False,"fire":False,"thought":""}
        if not alive:
            prev_fire=False
            if isinstance(fire_cooldown,int) and fire_cooldown<90: fire_cooldown+=1
            print(json.dumps(out,ensure_ascii=False),flush=True); continue
        my_idx=0
        for i,t in enumerate(tanks):
            if int(t.get("id",-1))==my_id: my_idx=i; break
        n_tanks=len(tanks); my_team=me.get("team")
        teammates=[]; enemies=[]
        for t in tanks:
            if int(t.get("id",-1))==my_id: continue
            if not t.get("alive"): continue
            if my_team is not None:
                if t.get("team")==my_team: teammates.append(t)
                else: enemies.append(t)
            else: enemies.append(t)
        maze=obs.get("maze") or {}; S=float(maze.get("scale",96.0))
        mx,my=float(me.get("x",0)),float(me.get("y",0)); mang=float(me.get("angle",0))%360.0
        weapon=str(me.get("weapon","bullet")); equip=me.get("equipment")
        equip_kind=None; toro_phase=None
        if isinstance(equip,dict): equip_kind=equip.get("kind"); toro_phase=equip.get("phase")
        control_locked=bool(me.get("control_locked",False))
        gat=me.get("gatling") or {}; gat_active=bool(gat.get("active",False))
        my_frag=me.get("my_frag"); my_rc=me.get("my_rc_missile"); my_aimer=me.get("my_aimer"); my_ray=me.get("my_death_ray")
        mines_left=int(me.get("mines_left",0) or 0); live_bullets=int(me.get("live_bullets",0) or 0); max_bullets=int(me.get("max_bullets",5) or 5)
        phase=str(obs.get("phase","playing")); mode=str(obs.get("mode","classic"))
        bullets=obs.get("bullets") or []; projectiles=obs.get("projectiles") or []; mines=obs.get("mines") or []
        lasers=obs.get("lasers") or []; aimers=obs.get("aimers") or []; crates=obs.get("crates") or []; death_rays=obs.get("death_rays") or []
        team_msgs=obs.get("team_msgs") or []
        for m in team_msgs:
            try: inbox_memory[int(m.get("from",-1))]=(int(m.get("tick",0)),str(m.get("text","")))
            except Exception: pass
        last_positions.append((mx,my))
        # mine memory: remember all visible mines forever per round (to avoid cloaked ones)
        try:
            if tick==0:
                _mine_mem.clear()
                # also clear maze cache? maze changes per round, cache key handles, but clear stuck?
                last_positions.clear()
                last_positions.append((mx,my))
            for _mm in mines:
                try:
                    _mx=float(_mm.get("x",0)); _my=float(_mm.get("y",0)); _ow=int(_mm.get("owner",-1))
                    # avoid duplicates within 0.3S
                    _dup=False
                    for (_ox,_oy,_oo) in _mine_mem:
                        if _oo==_ow and abs(_ox-_mx)<0.3*S and abs(_oy-_my)<0.3*S:
                            _dup=True; break
                    if not _dup:
                        _mine_mem.append((_mx,_my,_ow))
                        if len(_mine_mem)>40: _mine_mem.pop(0)
                except Exception: pass
        except Exception: pass
        if sim is not None:
            try: sim.load_obs(line)
            except Exception:
                try: sim.load_obs(obs)
                except Exception: pass
        if control_locked:
            if my_rc is not None and isinstance(my_rc,dict):
                try: mrx=float(my_rc.get("x",mx)); mry=float(my_rc.get("y",my)); mang_m=float(my_rc.get("angle",0))%360.0
                except Exception: mrx,mry,mang_m=mx,my,mang
                tgt=None; bestd=1e18
                for e in enemies:
                    try: d=dist2(mrx,mry,float(e.get("x",0)),float(e.get("y",0)))
                    except Exception: continue
                    if d<bestd: bestd=d; tgt=e
                if tgt is not None:
                    ga=angle_to(mrx,mry,float(tgt.get("x",0)),float(tgt.get("y",0))); dd=ang_diff(ga,mang_m)
                    out["left"]=dd<-4; out["right"]=dd>4; out["thought"]="遥控追击"
                else: out["thought"]="遥控巡航"
                out["fire"]=False; prev_fire=False
                print(json.dumps(out,ensure_ascii=False),flush=True); continue
            elif my_ray is not None:
                out["thought"]="死光发射"; out["fire"]=False; prev_fire=False
                print(json.dumps(out,ensure_ascii=False),flush=True); continue
            else:
                out["thought"]="锁定等待"; out["fire"]=False; prev_fire=False
                print(json.dumps(out,ensure_ascii=False),flush=True); continue
        is_aftermath=(phase=="aftermath")
        enemies_alive=[e for e in enemies if e.get("alive")]
        nearest_enemy=None; nearest_enemy_d2=1e18
        for e in enemies_alive:
            try: d2=dist2(mx,my,float(e.get("x",0)),float(e.get("y",0)))
            except Exception: continue
            if d2<nearest_enemy_d2: nearest_enemy_d2=d2; nearest_enemy=e
        nearest_crate=None; nearest_crate_d2=1e18
        for c in crates:
            try: cx,cy=float(c.get("x",0)),float(c.get("y",0))
            except Exception: continue
            d2=dist2(mx,my,cx,cy); contested=False
            for tm in teammates:
                try:
                    td2=dist2(float(tm.get("x",0)),float(tm.get("y",0)),cx,cy)
                    if td2<d2*0.6: contested=True; break
                except Exception: pass
            if contested: d2*=1.8
            if d2<nearest_crate_d2: nearest_crate_d2=d2; nearest_crate=c
        # team focus: if teammate reported enemy recently, prioritize it (focus fire)
        try:
            _rep=None
            for _fid,(_ft,_txt) in list(inbox_memory.items()):
                if tick-_ft<=50 and isinstance(_txt,str) and _txt.startswith("E"):
                    _pp=_txt[1:].strip().split()
                    if len(_pp)>=2:
                        try: _rep=(float(_pp[0]),float(_pp[1]))
                        except Exception: pass
            if _rep is not None and my_team is not None and enemies_alive:
                _best=None; _bd=1e18
                for _e in enemies_alive:
                    try: _d=(float(_e.get("x",0))-_rep[0])**2+(float(_e.get("y",0))-_rep[1])**2
                    except Exception: continue
                    if _d<_bd: _bd=_d; _best=_e
                # if reported enemy within 120 world units of report, focus it
                if _best is not None and _bd<(120**2):
                    nearest_enemy=_best
                    try: nearest_enemy_d2=dist2(mx,my,float(_best.get("x",0)),float(_best.get("y",0)))
                    except Exception: pass
        except Exception: pass
        # multi-team detection: count distinct alive teams
        try:
            _alive_teams=set()
            for _tt in tanks:
                if _tt.get("alive"):
                    _tm=_tt.get("team")
                    _alive_teams.add(_tm if _tm is not None else f"solo_{_tt.get('id')}")
            _n_teams=len(_alive_teams)
        except Exception: _n_teams=2
        try: _is_multi_team=(_n_teams>=3)
        except Exception: _is_multi_team=False
        danger_close=False
        for b in bullets:
            try:
                bx,by=float(b.get("x",0)),float(b.get("y",0))
                if dist2(mx,my,bx,by)<(50*S/50)**2: danger_close=True; break
            except Exception: pass
        def trace_shot_at(angle_deg,speed_world,max_ticks=70):
            try:
                rad=math.radians(angle_deg); muzzle=0.28125*S
                sx=mx+math.sin(rad)*muzzle; sy=my-math.cos(rad)*muzzle
                vx=math.sin(rad)*speed_world; vy=-math.cos(rad)*speed_world
                return sim.trace_bullet_hit(sx,sy,vx,vy,owner=my_id,max_ticks=max_ticks,ticks_left=250)
            except Exception: return {}
        def is_enemy_hit(hid):
            if hid is None: return False
            try: hid=int(hid)
            except Exception: return False
            if hid==my_id: return False
            for e in enemies_alive:
                if int(e.get("id",-999))==hid: return True
            return False
        def is_friendly_hit(hid):
            if hid is None: return False
            try: hid=int(hid)
            except Exception: return False
            if hid==my_id: return True
            for tm in teammates:
                if int(tm.get("id",-999))==hid: return True
            return False
        want_fire=False; fire_thought=""
        el_toro_ready=(equip_kind=="el_toro" and toro_phase=="ready")
        el_toro_charging=(equip_kind=="el_toro" and toro_phase in ("charge","running"))
        if is_aftermath: want_fire=False; fire_thought="残局保命"
        elif el_toro_ready:
            if nearest_enemy is not None:
                try:
                    ex,ey=float(nearest_enemy.get("x",0)),float(nearest_enemy.get("y",0))
                    ga=angle_to(mx,my,ex,ey); dd=abs(ang_diff(ga,mang)); d=math.sqrt(nearest_enemy_d2); d_units=d/(S/50.0) if S else d
                    if dd<18 and d_units<90:
                        block=False
                        for tm in teammates:
                            try:
                                tx,ty=float(tm.get("x",0)),float(tm.get("y",0)); ta=angle_to(mx,my,tx,ty)
                                if abs(ang_diff(ta,mang))<15 and dist2(mx,my,tx,ty)<nearest_enemy_d2: block=True; break
                            except Exception: pass
                        if not block and not prev_fire: want_fire=True; fire_thought="蛮牛冲锋"
                    else: want_fire=False
                except Exception: want_fire=False
            else: want_fire=False
        elif el_toro_charging: want_fire=False; fire_thought="蛮牛冲刺"
        elif weapon=="bullet":
            # count total flying bullets for aggression control
            try: _total_fly=len(bullets)+len(projectiles)
            except Exception: _total_fly=0
            try: _ffa_mode=(my_team is None and len([x for x in tanks if x.get("alive")])>2)
            except Exception: _ffa_mode=False
            if nearest_enemy is not None and not prev_fire and sim is not None:
                cur_tr=trace_shot_at(mang,0.09*S,max_ticks=80); cur_hit=cur_tr.get("hit_tank")
                if is_enemy_hit(cur_hit):
                    try:
                        _b=int(cur_tr.get("bounces",0) or 0); _th=int(cur_tr.get("ticks",99) or 99)
                    except Exception: _b=0; _th=99
                    # FFA/crowded: require clean shot
                    if _ffa_mode or _is_multi_team or _total_fly>=6:
                        if _b<=1 and _th<50: want_fire=True; fire_thought="试射命中"
                        else: want_fire=False
                    else: want_fire=True; fire_thought="试射命中"
                elif is_friendly_hit(cur_hit): want_fire=False
                else:
                    if live_bullets<max_bullets:
                        found=None; found_ang=None
                        for off in [0,12,-12,24,-24,36,-36,60,-60,90,-90,135,-135,180]:
                            aa=(mang+off)%360.0; tr=trace_shot_at(aa,0.09*S,max_ticks=70); hid=tr.get("hit_tank")
                            if is_enemy_hit(hid):
                                try: bounces=int(tr.get("bounces",99) or 99); th=int(tr.get("ticks",999) or 999)
                                except Exception: bounces=99; th=999
                                if (bounces<=1 and th<55 if (_total_fly>=5 or _ffa_mode or _is_multi_team) else (bounces<=2 and th<65)): found=tr; found_ang=aa; break
                        if found is not None: want_fire=False; fire_thought=f"转向{int(found_ang)}"
                        else: want_fire=False
                    else: want_fire=False
            else: want_fire=False
        elif weapon=="laser":
            fired=False
            if my_aimer is not None and isinstance(my_aimer,list) and len(my_aimer)>=2 and nearest_enemy is not None:
                try:
                    pts=my_aimer; ex,ey=float(nearest_enemy.get("x",0)),float(nearest_enemy.get("y",0))
                    min_d=1e9
                    for i in range(len(pts)-1):
                        x1,y1=float(pts[i][0]),float(pts[i][1]); x2,y2=float(pts[i+1][0]),float(pts[i+1][1])
                        d=point_seg_dist(ex,ey,x1,y1,x2,y2)
                        if d<min_d: min_d=d
                    if min_d<0.28*S:
                        block=False
                        for tm in teammates:
                            try:
                                tx,ty=float(tm.get("x",0)),float(tm.get("y",0))
                                first_tm=None; first_en=None
                                for i in range(len(pts)-1):
                                    x1,y1=float(pts[i][0]),float(pts[i][1]); x2,y2=float(pts[i+1][0]),float(pts[i+1][1])
                                    if first_tm is None and point_seg_dist(tx,ty,x1,y1,x2,y2)<0.28*S: first_tm=i
                                    if first_en is None and point_seg_dist(ex,ey,x1,y1,x2,y2)<0.28*S: first_en=i
                                if first_tm is not None and (first_en is None or first_tm<=first_en): block=True; break
                            except Exception: pass
                        if not block and not prev_fire: want_fire=True; fire_thought="激光发射"; fired=True
                    if not fired: want_fire=False
                except Exception: want_fire=False
            else:
                if nearest_enemy is not None and not prev_fire:
                    try:
                        ex,ey=float(nearest_enemy.get("x",0)),float(nearest_enemy.get("y",0)); ga=angle_to(mx,my,ex,ey); dd=abs(ang_diff(ga,mang)); d=math.sqrt(nearest_enemy_d2); d_units=d/(S/50.0) if S else d
                        if dd<10 and d_units<220:
                            block=False
                            for tm in teammates:
                                try:
                                    tx,ty=float(tm.get("x",0)),float(tm.get("y",0)); ta=angle_to(mx,my,tx,ty)
                                    if abs(ang_diff(ta,mang))<8 and dist2(mx,my,tx,ty)<nearest_enemy_d2: block=True; break
                                except Exception: pass
                            if not block: want_fire=True; fire_thought="激光直射"
                    except Exception: pass
        elif weapon=="frag":
            if my_frag is None:
                if nearest_enemy is not None and not prev_fire and sim is not None:
                    tr=trace_shot_at(mang,0.09*S,max_ticks=70); hid=tr.get("hit_tank"); is_en=is_enemy_hit(hid)
                    try:
                        ex,ey=float(nearest_enemy.get("x",0)),float(nearest_enemy.get("y",0)); ga=angle_to(mx,my,ex,ey); dd=abs(ang_diff(ga,mang)); d=math.sqrt(nearest_enemy_d2); d_units=d/(S/50.0) if S else d
                        if is_en or (dd<20 and d_units<120):
                            if not is_friendly_hit(hid): want_fire=True; fire_thought="破片发射"
                    except Exception: pass
            else:
                try:
                    fx=float(my_frag.get("x",0)); fy=float(my_frag.get("y",0)); can=bool(my_frag.get("can_detonate",True))
                    if can and not prev_fire:
                        best_ed=1e18
                        for e in enemies_alive: best_ed=min(best_ed,dist2(fx,fy,float(e.get("x",0)),float(e.get("y",0))))
                        best_ed=math.sqrt(best_ed) if best_ed<1e17 else 1e9; best_units=best_ed/(S/50.0) if S else best_ed
                        self_d=math.hypot(fx-mx,fy-my); self_units=self_d/(S/50.0) if S else self_d
                        min_team=1e9
                        for tm in teammates:
                            try: td=math.hypot(fx-float(tm.get("x",0)),fy-float(tm.get("y",0))); min_team=min(min_team,td)
                            except Exception: pass
                        min_team_units=min_team/(S/50.0) if S else 1e9
                        if best_units<34 and self_units>36 and min_team_units>36: want_fire=True; fire_thought="破片引爆"
                        else: want_fire=False
                    else:
                        want_fire=False
                        if not can: fire_thought="破片飞行"
                except Exception: want_fire=False
        elif weapon=="gatling":
            if nearest_enemy is not None and sim is not None:
                tr=trace_shot_at(mang,0.11*S,max_ticks=60); hid=tr.get("hit_tank"); is_en=is_enemy_hit(hid); is_fr=is_friendly_hit(hid)
                if is_en and not is_fr: want_fire=True; fire_thought="加特林压制"
                else:
                    try:
                        ex,ey=float(nearest_enemy.get("x",0)),float(nearest_enemy.get("y",0)); ga=angle_to(mx,my,ex,ey)
                        if abs(ang_diff(ga,mang))<12 and not is_fr: want_fire=True; fire_thought="加特林预热"
                        else: want_fire=False
                    except Exception: want_fire=False
            else: want_fire=False
        elif weapon in ("homing","tracking","missile"):
            if nearest_enemy is not None and not prev_fire and my_frag is None and sim is not None:
                try:
                    d=math.sqrt(nearest_enemy_d2); d_units=d/(S/50.0) if S else d
                    if d_units<160:
                        tr=trace_shot_at(mang,0.09*S,max_ticks=50); hid=tr.get("hit_tank")
                        if not is_friendly_hit(hid): want_fire=True; fire_thought="追踪发射"
                except Exception: pass
        elif weapon in ("remote","rc_missile"):
            if my_rc is None:
                if nearest_enemy is not None and not prev_fire and sim is not None:
                    try:
                        ex,ey=float(nearest_enemy.get("x",0)),float(nearest_enemy.get("y",0)); ga=angle_to(mx,my,ex,ey); dd=abs(ang_diff(ga,mang)); d=math.sqrt(nearest_enemy_d2); d_units=d/(S/50.0) if S else d
                        if dd<25 and 45<d_units<180:
                            tr=trace_shot_at(mang,0.09*S,max_ticks=40); hid=tr.get("hit_tank")
                            if not is_friendly_hit(hid): want_fire=True; fire_thought="遥控发射"
                    except Exception: pass
            else: want_fire=False
        elif weapon=="death_ray":
            try: _nen2=len(enemies_alive)
            except Exception: _nen2=1
            try: _ffa2=(my_team is None and len([x for x in tanks if x.get("alive")])>2)
            except Exception: _ffa2=False
            # in FFA/multi, only fire death ray when single enemy left or very safe
            _allow_ray=True
            if (_ffa2 and _nen2>1): _allow_ray=False
            elif _nen2>=3: _allow_ray=False
            if my_ray is None and not prev_fire and nearest_enemy is not None and _allow_ray:
                try:
                    ex,ey=float(nearest_enemy.get("x",0)),float(nearest_enemy.get("y",0)); ga=angle_to(mx,my,ex,ey); dd=abs(ang_diff(ga,mang)); d=math.sqrt(nearest_enemy_d2); d_units=d/(S/50.0) if S else d
                    if dd<22 and d_units<280:
                        block=False
                        for tm in teammates:
                            try:
                                tx,ty=float(tm.get("x",0)),float(tm.get("y",0)); ta=angle_to(mx,my,tx,ty)
                                if abs(ang_diff(ta,mang))<18 and dist2(mx,my,tx,ty)<nearest_enemy_d2*1.2: block=True; break
                            except Exception: pass
                        if not block and d_units>35: want_fire=True; fire_thought="死光蓄力"
                except Exception: pass
            elif my_ray is not None: want_fire=False; fire_thought="死光发射"
        elif weapon=="mine":
            if mines_left>0 and not prev_fire and nearest_enemy is not None:
                try:
                    d=math.sqrt(nearest_enemy_d2); d_units=d/(S/50.0) if S else d
                    near_own=False
                    for mm in mines:
                        try:
                            if int(mm.get("owner",-1))==my_id:
                                md=math.hypot(float(mm.get("x",0))-mx,float(mm.get("y",0))-my)
                                if md<0.8*S: near_own=True; break
                        except Exception: pass
                    tm_near=False
                    for tm in teammates:
                        try:
                            if math.hypot(float(tm.get("x",0))-mx,float(tm.get("y",0))-my)<0.6*S: tm_near=True; break
                        except Exception: pass
                    if 35<d_units<115 and not near_own and not tm_near: want_fire=True; fire_thought="布雷设伏"
                except Exception: pass
        else:
            if nearest_enemy is not None and not prev_fire and sim is not None:
                try:
                    tr=trace_shot_at(mang,0.09*S,max_ticks=60); hid=tr.get("hit_tank")
                    if is_enemy_hit(hid): want_fire=True; fire_thought="开火"
                except Exception: pass
        if weapon!="gatling":
            if prev_fire and want_fire: want_fire=False
        goal_x,goal_y=None,None; goal_kind="enemy"
        crate_desire=False
        try: _ffa_all=(my_team is None and len([x for x in tanks if x.get("alive")])>2)
        except Exception: _ffa_all=False
        if nearest_crate is not None and not is_aftermath:
            try:
                cd=math.sqrt(nearest_crate_d2); cd_units=cd/(S/50.0) if S else cd
                ed_units=math.sqrt(nearest_enemy_d2)/(S/50.0) if nearest_enemy is not None and S else 999
                if cd_units<90: crate_desire=True
                elif weapon=="bullet" and cd_units<160 and ed_units>70 and not want_fire: crate_desire=True
                elif mode in ("brawl","item") and cd_units<130 and not want_fire: crate_desire=True
                if mode=="item" and cd_units<180 and not want_fire: crate_desire=True
            except Exception: pass
        if crate_desire and nearest_crate is not None:
            try: goal_x,goal_y=float(nearest_crate.get("x",0)),float(nearest_crate.get("y",0)); goal_kind="crate"
            except Exception: goal_x,goal_y=None,None
        if goal_x is None and nearest_enemy is not None:
            try: goal_x,goal_y=float(nearest_enemy.get("x",0)),float(nearest_enemy.get("y",0)); goal_kind="enemy"
            except Exception: pass
        if goal_x is None and nearest_crate is not None:
            try: goal_x,goal_y=float(nearest_crate.get("x",0)),float(nearest_crate.get("y",0)); goal_kind="crate"
            except Exception: pass
        if goal_x is None:
            try: w=int(maze.get("width",5)); h=int(maze.get("height",5)); goal_x,goal_y=w*S*0.5,h*S*0.5; goal_kind="center"
            except Exception: goal_x,goal_y=mx,my; goal_kind="stay"
        # standoff vs mine enemies: don't dive into minefield, keep range
        try:
            if nearest_enemy is not None and str(nearest_enemy.get("weapon",""))=="mine" and goal_kind=="enemy":
                _d_en=math.sqrt(nearest_enemy_d2) if nearest_enemy_d2<1e17 else 1e9
                if _d_en<1.1*S:
                    # too close to miner, back off: waypoint away from enemy
                    _away=angle_to(float(nearest_enemy.get("x",0)),float(nearest_enemy.get("y",0)),mx,my)
                    goal_x=mx+math.sin(math.radians(_away))*S*1.2; goal_y=my-math.cos(math.radians(_away))*S*1.2
                    goal_kind="mine_standoff"
        except Exception: pass
        # multi-team regroup: stay with teammate, avoid isolation
        try:
            if _is_multi_team and teammates:
                # find nearest alive teammate
                _tm_near=None; _tm_d2=1e18
                for _tm in teammates:
                    try: _d2=dist2(mx,my,float(_tm.get("x",0)),float(_tm.get("y",0)))
                    except Exception: continue
                    if _d2<_tm_d2: _tm_d2=_d2; _tm_near=_tm
                if _tm_near is not None:
                    _tm_d=(_tm_d2**0.5) if _tm_d2<1e17 else 1e9
                    # if far (>1.8S) and early game (tick<250) or very far (>2.5S) anytime, go to teammate
                    if (_tm_d>1.8*S and tick<300) or _tm_d>2.8*S:
                        try:
                            goal_x,goal_y=float(_tm_near.get("x",0)),float(_tm_near.get("y",0)); goal_kind="regroup"
                        except Exception: pass
                    # crossfire check: two nearest enemies from different teams on opposite sides
                    try:
                        if len(enemies_alive)>=2 and goal_kind!="regroup":
                            # sort by distance
                            _sorted=sorted(enemies_alive, key=lambda e: dist2(mx,my,float(e.get("x",0)),float(e.get("y",0))))[:3]
                            if len(_sorted)>=2:
                                _e0=_sorted[0]; _e1=_sorted[1]
                                # check different teams (or solo)
                                _t0=_e0.get("team"); _t1=_e1.get("team")
                                _diff_team=(_t0!=_t1) or (my_team is None)
                                if _diff_team:
                                    _a0=angle_to(mx,my,float(_e0.get("x",0)),float(_e0.get("y",0)))
                                    _a1=angle_to(mx,my,float(_e1.get("x",0)),float(_e1.get("y",0)))
                                    _sep=abs(ang_diff(_a0,_a1))
                                    _d0=(dist2(mx,my,float(_e0.get("x",0)),float(_e0.get("y",0)))**0.5)
                                    _d1=(dist2(mx,my,float(_e1.get("x",0)),float(_e1.get("y",0)))**0.5)
                                    if _sep>70 and _d0<2.0*S and _d1<2.2*S:
                                        # in crossfire, retreat away from midpoint
                                        _mid_ang=angle_to(float(_e0.get("x",0))+float(_e1.get("x",0)), float(_e0.get("y",0))+float(_e1.get("y",0)), mx*2, my*2)
                                        # actually angle from midpoint to us
                                        _mx_mid=(float(_e0.get("x",0))+float(_e1.get("x",0)))/2; _my_mid=(float(_e0.get("y",0))+float(_e1.get("y",0)))/2
                                        _away2=angle_to(_mx_mid,_my_mid,mx,my)
                                        goal_x=mx+__import__("math").sin(__import__("math").radians(_away2))*S*1.2
                                        goal_y=my-__import__("math").cos(__import__("math").radians(_away2))*S*1.2
                                        goal_kind="crossfire_retreat"
                            # standoff vs mine already handled, but multi-team also keep range
                            if goal_kind=="enemy":
                                _d_en=(nearest_enemy_d2**0.5) if nearest_enemy_d2<1e17 else 1e9
                                if _d_en<0.9*S:
                                    # too close in multi-team, back off slightly
                                    try:
                                        _away3=angle_to(float(nearest_enemy.get("x",0)),float(nearest_enemy.get("y",0)),mx,my)
                                        goal_x=mx+__import__("math").sin(__import__("math").radians(_away3))*S*1.0
                                        goal_y=my-__import__("math").cos(__import__("math").radians(_away3))*S*1.0
                                        goal_kind="multi_standoff"
                                    except Exception: pass
                    except Exception: pass
        except Exception: pass
        waypoint=None
        if goal_x is not None:
            try:
                d_goal=math.hypot(goal_x-mx,goal_y-my)
                if d_goal>0.7*S: waypoint=bfs_next_waypoint(maze,mx,my,goal_x,goal_y)
                else: waypoint=(goal_x,goal_y)
            except Exception: waypoint=None
        if waypoint is None: waypoint=(goal_x,goal_y) if goal_x is not None else (mx,my)
        wx,wy=waypoint
        # build avoid list: visible mines + remembered (cloaked) mines
        try: _avoid_list=[(float(mm.get("x",0)),float(mm.get("y",0))) for mm in mines]
        except Exception: _avoid_list=[]
        try:
            for (_amx,_amy,_ao) in _mine_mem:
                # add if not already close to visible one
                _dup2=False
                for (_vx,_vy) in _avoid_list:
                    if abs(_vx-_amx)<0.3*S and abs(_vy-_amy)<0.3*S: _dup2=True; break
                if not _dup2: _avoid_list.append((_amx,_amy))
        except Exception: pass
        try:
            for (mmx,mmy) in _avoid_list:
                try:
                    danger_r=0.65*S
                    d_to_me=math.hypot(mx-mmx,my-mmy)
                    if d_to_me<danger_r*1.4:
                        ang_away=angle_to(mmx,mmy,mx,my); wx=mx+math.sin(math.radians(ang_away))*S*0.8; wy=my-math.cos(math.radians(ang_away))*S*0.8; break
                    d_to_wp=math.hypot(wx-mmx,wy-mmy)
                    if d_to_wp<danger_r:
                        base_ang=angle_to(mx,my,wx,wy); mine_ang=angle_to(mx,my,mmx,mmy); diff=ang_diff(mine_ang,base_ang)
                        if abs(diff)<35:
                            turn=60 if diff>0 else -60; new_ang=(base_ang+turn)%360.0; wx=mx+math.sin(math.radians(new_ang))*S; wy=my-math.cos(math.radians(new_ang))*S
                except Exception: pass
        except Exception: pass
        preempt_threat=False; preempt_angle=None
        # decide if preempt applies: skip 1v1 bullet-vs-bullet to stay aggressive (rely on probe)
        try: _is_1v1=(len(enemies_alive)==1 and my_team is None and len([x for x in tanks if x.get("alive")])==2)
        except Exception: _is_1v1=False
        try: _my_w=str(me.get("weapon","bullet"))
        except Exception: _my_w="bullet"
        try:
            for _e in enemies_alive:
                try:
                    _ex=float(_e.get("x",0)); _ey=float(_e.get("y",0)); _ea=float(_e.get("angle",0))%360.0
                    _ang_to_me=angle_to(_ex,_ey,mx,my)
                    _dd=abs(ang_diff(_ang_to_me,_ea))
                    _d=math.hypot(_ex-mx,_ey-my); _du=_d/(S/50.0) if S else _d
                    _ew=str(_e.get("weapon","bullet"))
                    # in 1v1 bullet vs bullet, skip preempt (stay aggressive)
                    if _is_1v1 and _ew=="bullet" and _my_w=="bullet":
                        continue
                    _thr=14 if _ew in ("laser","death_ray","gatling") else (12 if _ew in ("frag","homing","remote","rc_missile") else 10)
                    _rng=220 if _ew in ("laser","death_ray") else (150 if _ew in ("homing","remote","rc_missile","gatling") else 120)
                    if _dd<_thr and _du<_rng:
                        # if we have immediate kill shot, don't dodge, take it
                        try:
                            if want_fire: continue
                        except Exception: pass
                        preempt_threat=True; preempt_angle=_ang_to_me; break
                    try:
                        _eq=_e.get("equipment")
                        if isinstance(_eq,dict) and _eq.get("kind")=="el_toro" and _eq.get("phase") in ("charge","running") and _du<110 and _dd<20:
                            preempt_threat=True; preempt_angle=_ang_to_me; break
                    except Exception: pass
                except Exception: pass
            if not preempt_threat:
                for _pr in projectiles:
                    try:
                        _k=str(_pr.get("kind","")); _ox=int(_pr.get("owner",-1))
                        if _ox==my_id: continue
                        _px=float(_pr.get("x",0)); _py=float(_pr.get("y",0))
                        _d=math.hypot(_px-mx,_py-my); _du=_d/(S/50.0) if S else _d
                        if _k=="frag" and _du<70: preempt_threat=True; preempt_angle=angle_to(_px,_py,mx,my); break
                        if _k in ("homing",) and _du<110:
                            try:
                                if int(_pr.get("target",-999))==my_id or bool(_pr.get("locked",False)): preempt_threat=True; preempt_angle=angle_to(_px,_py,mx,my); break
                            except Exception: preempt_threat=True; preempt_angle=angle_to(_px,_py,mx,my); break
                        if _k in ("remote",) and _du<90: preempt_threat=True; preempt_angle=angle_to(_px,_py,mx,my); break
                    except Exception: pass
        except Exception: pass
        strafe_dodge=None
        try:
            all_lines=[]
            for a in aimers:
                try:
                    if int(a.get("owner",-1))==my_id: continue
                    pts=a.get("points") or []
                    if len(pts)>=2: all_lines.append(pts)
                except Exception: pass
            for lz in lasers:
                try:
                    if int(lz.get("owner",-1))==my_id: continue
                    pts=lz.get("points") or []
                    if len(pts)>=2: all_lines.append(pts)
                except Exception: pass
            for pts in all_lines:
                for i in range(len(pts)-1):
                    try:
                        x1,y1=float(pts[i][0]),float(pts[i][1]); x2,y2=float(pts[i+1][0]),float(pts[i+1][1])
                        d=point_seg_dist(mx,my,x1,y1,x2,y2)
                        if d<0.30*S: strafe_dodge=(math.degrees(math.atan2(x2-x1,-(y2-y1)))%360.0); break
                    except Exception: pass
                if strafe_dodge is not None: break
            for dr in death_rays:
                try:
                    if int(dr.get("owner",-1))==my_id: continue
                    o=dr.get("origin") or [0,0]; e=dr.get("end") or [0,0]
                    d=point_seg_dist(mx,my,float(o[0]),float(o[1]),float(e[0]),float(e[1]))
                    if d<0.35*S: strafe_dodge=(math.degrees(math.atan2(float(e[0])-float(o[0]),-(float(e[1])-float(o[1]))))%360.0); break
                except Exception: pass
        except Exception: pass
        if strafe_dodge is not None:
            try:
                perp1=(strafe_dodge+90)%360.0; perp2=(strafe_dodge-90)%360.0
                d1=abs(ang_diff(perp1,mang)); d2=abs(ang_diff(perp2,mang)); chosen=perp1 if d1<d2 else perp2
                wx=mx+math.sin(math.radians(chosen))*S*1.0; wy=my-math.cos(math.radians(chosen))*S*1.0; goal_kind="dodge_laser"
            except Exception: pass
        if preempt_threat and strafe_dodge is None:
            try:
                _threat_ang=preempt_angle if preempt_angle is not None else mang
                _p1=(_threat_ang+90)%360.0; _p2=(_threat_ang-90)%360.0
                _d1=abs(ang_diff(_p1,mang)); _d2=abs(ang_diff(_p2,mang))
                _ch=_p1 if _d1<_d2 else _p2
                wx=mx+math.sin(math.radians(_ch))*S*0.9; wy=my-math.cos(math.radians(_ch))*S*0.9
                if goal_kind not in ("dodge_laser",): goal_kind="preempt_dodge"
            except Exception: pass
        cands=[(0,False,False,False,False),(F,True,False,False,False),(B,False,True,False,False),(L,False,False,True,False),(R,False,False,False,True),(F|L,True,False,True,False),(F|R,True,False,False,True),(B|L,False,True,True,False),(B|R,False,True,False,True)]
        forbid_forward=(fire_cooldown in (1,2) and weapon in ("bullet","frag","homing","tracking","missile"))
        # FFA extra caution: forbid forward 3 ticks after fire when many enemies
        try:
            _n_en=len(enemies_alive)
        except Exception: _n_en=1
        if _n_en>=3 and fire_cooldown==3 and weapon in ("bullet","frag"): forbid_forward=True
        filtered=[]
        for (mask,ff,bb,ll,rr) in cands:
            if forbid_forward and ff: continue
            filtered.append((mask,ff,bb,ll,rr))
        if not filtered: filtered=[(0,False,False,False,False)]
        best_move=filtered[0]; best_score=-1e18; probe_results=None
        try:
            if sim is not None and n_tanks>=2:
                try: _nt=n_tanks
                except Exception: _nt=2
                if _nt<=4: PT=16
                elif _nt<=6: PT=12
                else: PT=10
                plans=[]
                for (mask,_,_,_,_) in filtered:
                    row=[0]*n_tanks; row[my_idx]=mask; plans.append([list(row) for _ in range(PT)])
                probe_results=sim.probe(plans,watch=my_id)
        except Exception: probe_results=None
        try: desired=angle_to(mx,my,wx,wy)
        except Exception: desired=mang
        is_stuck=False
        try:
            if len(last_positions)>=18:
                x0,y0=last_positions[0]; x1,y1=last_positions[-1]
                if math.hypot(x1-x0,y1-y0)<0.25*S: is_stuck=True
        except Exception: pass
        flee_mine=False
        try:
            for mm in mines:
                try:
                    if int(mm.get("owner",-1))==my_id and math.hypot(float(mm.get("x",0))-mx,float(mm.get("y",0))-my)<1.6*S: flee_mine=True; break
                except Exception: pass
        except Exception: pass
        for idx,(mask,ff,bb,ll,rr) in enumerate(filtered):
            score=0.0; hit_tick=None
            if probe_results is not None and idx<len(probe_results):
                try: hit_tick=probe_results[idx].get("hit_tick")
                except Exception: hit_tick=None
            if hit_tick is None: score+=10000.0
            else:
                try:
                    ht=int(hit_tick)
                    if ht<=4: score+=-8000.0-(4-ht)*2000.0
                    elif ht<=8: score+=-3000.0-(8-ht)*500.0
                    else: score+=ht*100.0
                except Exception: score+=-5000.0
            next_ang=mang
            if ll and not rr: next_ang=(mang-10)%360.0
            elif rr and not ll: next_ang=(mang+10)%360.0
            move_ang=None; move_speed=0
            if ff and not bb: move_ang=(mang+(-5 if ll else (5 if rr else 0)))%360.0; move_speed=4.0
            elif bb and not ff: move_ang=(mang+180+(5 if ll else (-5 if rr else 0)))%360.0; move_speed=2.5
            else: move_ang=None; move_speed=0
            if move_ang is not None:
                diff_move=abs(ang_diff(desired,move_ang)); score+=(180.0-diff_move)*4.0
                if diff_move<40: score+=move_speed*12.0
                elif diff_move>110: score+=-250.0
                if flee_mine and ff: score+=600.0
                # post-fire caution: own new bullet nearby, discourage forward for 5 ticks
                try:
                    if fire_cooldown in (1,2,3,4) and ff: score+=-350.0
                except Exception: pass
            else:
                diff_cur=abs(ang_diff(desired,mang)); improvement=diff_cur-abs(ang_diff(desired,next_ang)); score+=improvement*18.0; score+=-60.0
                if goal_kind=="dodge_laser": score+=improvement*30.0
                if goal_kind=="preempt_dodge": score+=improvement*22.0
            if is_stuck:
                if (ll or rr) and not (ff and not (ll or rr)): score+=800.0
                if ff and not (ll or rr): score+=-900.0
                if (tick//20)%2==0:
                    if rr: score+=200.0
                else:
                    if ll: score+=200.0
            try:
                for tm in teammates:
                    tx,ty=float(tm.get("x",0)),float(tm.get("y",0)); d_tm=math.hypot(tx-mx,ty-my)
                    if d_tm<0.6*S:
                        away_ang=angle_to(tx,ty,mx,my)
                        if move_ang is not None: dd=abs(ang_diff(move_ang,away_ang)); score+=(180.0-dd)*1.5
                        if mask==0: score+=-300.0
                        break
            except Exception: pass
            # remembered mine penalty: discourage moving towards cloaked mines
            try:
                for (_amx,_amy,_ao) in _mine_mem:
                    _dmem=math.hypot(_amx-mx,_amy-my)
                    if _dmem<1.2*S:
                        _ang_to_mine=angle_to(mx,my,_amx,_amy)
                        if move_ang is not None:
                            _ddm=abs(ang_diff(move_ang,_ang_to_mine))
                            if _ddm<40: score+=-500.0
                            elif _ddm<70: score+=-200.0
                        else:
                            # staying near mine is bad
                            if mask==0: score+=-400.0
                        break
            except Exception: pass
            if is_aftermath and mask==0 and hit_tick is None: score+=200.0
            if score>best_score: best_score=score; best_move=(mask,ff,bb,ll,rr)
        _,b_ff,b_bb,b_ll,b_rr=best_move
        out["forward"]=bool(b_ff); out["backward"]=bool(b_bb); out["left"]=bool(b_ll); out["right"]=bool(b_rr)
        if want_fire and weapon=="death_ray": out["forward"]=False; out["backward"]=False; out["left"]=False; out["right"]=False
        if want_fire and weapon=="mine" and nearest_enemy is not None:
            try:
                # mine slides behind us, so escape sideways/forward, not directly away (which runs into mine)
                ex,ey=float(nearest_enemy.get("x",0)),float(nearest_enemy.get("y",0))
                # perpendicular escape: 90deg from enemy direction
                _to_en=angle_to(mx,my,ex,ey)
                _esc1=(_to_en+90)%360.0; _esc2=(_to_en-90)%360.0
                _d1=abs(ang_diff(_esc1,mang)); _d2=abs(ang_diff(_esc2,mang))
                _esc=_esc1 if _d1<_d2 else _esc2
                _dd=ang_diff(_esc,mang)
                out["left"]=_dd<-8; out["right"]=_dd>8; out["forward"]=abs(_dd)<75; out["backward"]=False
            except Exception: pass
        out["fire"]=bool(want_fire)
        th=""
        if is_aftermath: th="残局保命"
        elif el_toro_ready and want_fire: th="蛮牛冲锋"
        elif el_toro_ready: th="蛮牛待机"
        elif fire_thought and want_fire: th=fire_thought[:8]
        elif fire_thought and fire_thought.startswith("转向"): th="瞄准机动"
        elif goal_kind=="dodge_laser": th="躲激光"
        elif goal_kind=="preempt_dodge": th="预判走位"
        elif goal_kind=="mine_standoff": th="拉扯打雷"
        elif goal_kind=="regroup": th="抱团集合"
        elif goal_kind=="crossfire_retreat": th="脱离包夹"
        elif goal_kind=="multi_standoff": th="多队拉扯"
        elif danger_close and best_score<5000: th="紧急躲避"
        elif goal_kind=="crate": th="捡箱发育"
        elif goal_kind=="enemy":
            if want_fire: th=fire_thought[:8] if fire_thought else "开火"
            else:
                try:
                    if nearest_enemy is not None:
                        ex,ey=float(nearest_enemy.get("x",0)),float(nearest_enemy.get("y",0)); ga=angle_to(mx,my,ex,ey)
                        th="转向接敌" if abs(ang_diff(ga,mang))>25 else "追击压制"
                    else: th="巡逻警戒"
                except Exception: th="接敌"
        else: th="机动走位"
        out["thought"]=th
        if my_team is not None and nearest_enemy is not None:
            try:
                if tick-last_say_tick>=15:
                    ex,ey=float(nearest_enemy.get("x",0)),float(nearest_enemy.get("y",0)); out["say"]=f"E {int(ex)} {int(ey)}"; last_say_tick=tick
            except Exception: pass
        if out["fire"]: fire_cooldown=1
        else:
            if isinstance(fire_cooldown,int) and fire_cooldown>=1:
                fire_cooldown+=1
                if fire_cooldown>6: fire_cooldown=99
        prev_fire=bool(out["fire"])
        print(json.dumps(out,ensure_ascii=False),flush=True)
    except Exception as e:
        try:
            print(json.dumps({"round":obs.get("round") if 'obs' in locals() else 1,"tick":obs.get("tick") if 'obs' in locals() else 0,"forward":False,"backward":True,"left":False,"right":True,"fire":False,"thought":"容错机动"},ensure_ascii=False),flush=True)
            print(f"bot error: {e}",file=sys.stderr)
            try: prev_fire=False
            except Exception: pass
        except Exception:
            try: print(json.dumps({"forward":False,"backward":False,"left":True,"right":False,"fire":False}),flush=True)
            except Exception: pass
