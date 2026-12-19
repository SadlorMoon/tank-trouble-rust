#!/usr/bin/env python3
"""Strong TankTrouble bot: BFS maze nav, predictive aim with bounce trace,
bullet/fragment/laser dodging, full special-weapon handling, team say/thought."""
import json, math, sys
from collections import deque

def norm(a):
    a = (a + 180.0) % 360.0 - 180.0
    return a
def ang_to(x1,y1,x2,y2):
    return math.degrees(math.atan2(x2-x1, -(y2-y1))) % 360.0
def dirv(a):
    r = math.radians(a); return math.sin(r), -math.cos(r)

class Bot:
    def reset_round(self, rnd):
        self.round = rnd; self.prev_pos = {}; self.vel = {}
        self.prev_fire = False; self.since_fire = 99; self.fire_tick = -99
        self.target_id = None; self.preferred = None
        self.my_mines = []; self.stuck_ref = None; self.stuck_n = 0; self.unstick = 0; self.unstick_dir = 1; self.last_move_cmd = False
        self.last_say = -99; self.said_weapon = None; self.crate_goal = None
        self.dodge_until = -1; self.dodge_pt = None
        self.bfs_cache_tick = -99; self.bfs_dist = {}; self.bfs_prev = {}
        self.gatling_release_until = -1; self.toro_fired = -99; self.bullet_cooldown = 0
        self.combat_phase = 'strafe'; self.combat_t = 0; self.strafe_side = 1
        self.tick = 0

    def __init__(self):
        self.round = -1; self.prev_fire = False
        self.reset_round(-1)

    # ---------- geometry ----------
    def build_wall_rects(self, obs):
        mz = obs.get("maze") or {}
        self.S = float(mz.get("scale") or 128.0)
        self.W = int(mz.get("width") or 3); self.H = int(mz.get("height") or 3)
        wt = float(mz.get("wall_thickness") or (2*math.floor(self.S/16.0)))
        self.hh = wt/2.0
        self.rects = []  # (x1,y1,x2,y2)
        self.walls = []
        for w in (mz.get("walls") or []):
            try: x1,y1,x2,y2 = [float(v) for v in w[:4]]
            except Exception: continue
            self.walls.append((x1,y1,x2,y2))
            self.rects.append((min(x1,x2)-self.hh, min(y1,y2)-self.hh, max(x1,x2)+self.hh, max(y1,y2)+self.hh))
        # blocked edges set: (cx,cy,dir) dir 0=N 1=E 2=S 3=W blocked from cell
        self.blocked = set()
        S = self.S
        for (x1,y1,x2,y2) in self.walls:
            if abs(y1-y2) < 1e-6 and abs(x1-x2) > 1e-6:  # horizontal wall at y
                gy = int(round(y1/S))
                if 1 <= gy <= self.H-1:
                    for cx in range(self.W):
                        cx0, cx1 = cx*S, (cx+1)*S
                        if min(x2,cx1) - max(x1,cx0) > 1e-6:
                            self.blocked.add((cx, gy-1, 2)); self.blocked.add((cx, gy, 0))
            elif abs(x1-x2) < 1e-6 and abs(y1-y2) > 1e-6:  # vertical
                gx = int(round(x1/S))
                if 1 <= gx <= self.W-1:
                    for cy in range(self.H):
                        cy0, cy1 = cy*S, (cy+1)*S
                        if min(y2,cy1) - max(y1,cy0) > 1e-6:
                            self.blocked.add((gx-1, cy, 1)); self.blocked.add((gx, cy, 3))

    def cell_of(self, x, y):
        cx = min(self.W-1, max(0, int(x//self.S))); cy = min(self.H-1, max(0, int(y//self.S)))
        return cx, cy
    def cell_center(self, c):
        return ((c[0]+0.5)*self.S, (c[1]+0.5)*self.S)

    def bfs(self, start):
        dist = {start:0}; prev = {start:None}; q = deque([start])
        dirs = [(0,-1,0),(1,0,1),(0,1,2),(-1,0,3)]
        while q:
            c = q.popleft()
            for dx,dy,d in dirs:
                if (c[0],c[1],d) in self.blocked: continue
                n = (c[0]+dx, c[1]+dy)
                if 0 <= n[0] < self.W and 0 <= n[1] < self.H and n not in dist:
                    dist[n] = dist[c]+1; prev[n] = c; q.append(n)
        return dist, prev

    def path_waypoints(self, prev, start, goal):
        if goal not in prev: return None
        path = []; c = goal
        while c is not None:
            path.append(c); c = prev.get(c)
        path.reverse()
        if not path or path[0] != start: return None
        return [self.cell_center(c) for c in path[1:]]

    def raycast(self, x, y, dx, dy, maxlen):
        """Nearest wall-rect hit along ray. Returns (t, nx, ny, hx, hy) or None. dx,dy unit."""
        best = None
        for (x1,y1,x2,y2) in self.rects:
            tmin, tmax, axis = -1e18, 1e18, -1
            ok = True
            if abs(dx) < 1e-12:
                if x < x1 or x > x2: continue
            else:
                ta = (x1-x)/dx; tb = (x2-x)/dx
                lo, hi = (ta,tb) if ta<tb else (tb,ta)
                if lo > tmin: tmin, axis = lo, 0
                if hi < tmax: tmax = hi
            if abs(dy) < 1e-12:
                if y < y1 or y > y2: continue
            else:
                ta = (y1-y)/dy; tb = (y2-y)/dy
                lo, hi = (ta,tb) if ta<tb else (tb,ta)
                if lo > tmin: tmin, axis = lo, 1
                if hi < tmax: tmax = hi
            if tmax < max(tmin,0.0) or tmin < 1e-4 or tmin > maxlen: continue
            if best is None or tmin < best[0]:
                if axis == 0: nx, ny = (-1.0 if dx>0 else 1.0), 0.0
                else: nx, ny = 0.0, (-1.0 if dy>0 else 1.0)
                best = (tmin, nx, ny, x+dx*tmin, y+dy*tmin)
        return best

    def los_clear(self, x1,y1, x2,y2):
        dx, dy = x2-x1, y2-y1; L = math.hypot(dx,dy)
        if L < 1e-6: return True
        dx/=L; dy/=L
        hit = self.raycast(x1+dx*1.0, y1+dy*1.0, dx, dy, L-2.0)
        return hit is None

    def in_tank(self, px, py, tank, pad=0.0):
        """Rotated-rect approx: hull + turret barrel. tank angle deg."""
        S = self.S
        dx, dy = px-tank["x"], py-tank["y"]
        a = math.radians(float(tank.get("angle",0.0)))
        # local: forward = -y local. world offset -> local (right, down)
        lx = dx*math.cos(a) - dy*math.sin(a)   # check orientation below via right vector
        # right vector = (cos a, sin a); down vector = (sin a, -cos a)? use: forward=(sin,-cos), right=(cos,sin)
        fx, fy = math.sin(a), -math.cos(a); rx, ry = math.cos(a), math.sin(a)
        lx = dx*rx + dy*ry; ly = -(dx*fx + dy*fy)  # ly: negative forward? ly>0 means behind
        # hull: |lx|<=0.168S, |ly|<=0.223S ; barrel: |lx|<=0.05S, -0.31S<=ly<=0.13S
        hw = 0.168*S+pad; hl = 0.223*S+pad
        if abs(lx) <= hw and abs(ly) <= hl: return True
        if abs(lx) <= 0.055*S+pad and -0.31*S-pad <= ly <= 0.14*S+pad: return True
        return False

    def trace_fire(self, ox, oy, angle_deg, tanks, max_ticks, speed_units, predict_vel=None, exclude_owner_protect=None):
        """Simulate bullet from (ox,oy) along angle with wall bounces & stationary/predicted tanks.
        Returns (hit_id, hit_tick, dist_to_target?) first tank hit or (None,...). speed per tick world."""
        S = self.S; unit = S/50.0
        dx, dy = dirv(angle_deg)
        step = speed_units*unit
        sample_step = min(step, 0.12*S)
        maxlen = step*max_ticks
        x, y = ox, oy; traveled = 0.0; tick = 0
        # segment walk bounce by bounce, sampling each tick along the way
        while traveled < maxlen-1e-9:
            hit = self.raycast(x+dx*1e-3, y+dy*1e-3, dx, dy, maxlen-traveled)
            seg_end = hit[0] if hit else (maxlen-traveled)
            # sample at tick boundaries within this segment
            pos = traveled
            while pos < traveled+seg_end-1e-9:
                nxt = min(traveled+seg_end, (self._next_tick_boundary(pos, sample_step)))
                if nxt <= pos+1e-9: nxt = pos+sample_step*0.5
                px, py = self._point_at(x, y, dx, dy, min(nxt-traveled, seg_end))
                t_tick = int((nxt-1e-9)/step)+1
                for tk in tanks:
                    if not tk.get("alive", True): continue
                    is_owner = exclude_owner_protect is not None and tk.get("id")==exclude_owner_protect
                    # owner: protected tick1 only; if bullet returns to my predicted spot before hitting enemy, veto (return first hit)
                    if is_owner and t_tick<=1: continue
                    tx, ty = tk["x"], tk["y"]
                    if predict_vel and tk.get("id") in predict_vel:
                        vx, vy = predict_vel[tk["id"]]
                        tx += vx*t_tick; ty += vy*t_tick
                    tmp = dict(tk); tmp["x"]=tx; tmp["y"]=ty
                    if self.in_tank(px, py, tmp, pad=sample_step*0.35):
                        return (tk.get("id"), t_tick)
                pos = nxt
                if pos >= traveled+seg_end-1e-9: break
            if not hit: break
            traveled += seg_end
            x = hit[3]+dx*0.5; y = hit[4]+dy*0.5  # nudge off wall (dx,dy still old dir)
            # point exactly at bounce then reflect
            bx, by = hit[3], hit[4]
            nx, ny = hit[1], hit[2]
            dot = dx*nx+dy*ny
            dx, dy = dx-2*dot*nx, dy-2*dot*ny
            x, y = bx+dx*0.6, by+dy*0.6
            if traveled >= maxlen: break
        return (None, None)
    def _next_tick_boundary(self, pos, step):
        return (math.floor(pos/step)+1)*step
    def _seg_offset(self, x,y,dx,dy,d, ox,oy,tr):
        return d
    def _point_at(self, x,y,dx,dy,d):
        return x+dx*d, y+dy*d

    def trace_path_points(self, x, y, vx, vy, ticks, speed_per_tick):
        """Points at each tick (approx) for a moving bullet with bounces. Returns list of (px,py,tick)."""
        pts = []; L = math.hypot(vx,vy)
        if L < 1e-9: return pts
        dx, dy = vx/L, vy/L
        total = speed_per_tick*ticks
        cx, cy = x, y; traveled = 0.0
        while traveled < total-1e-9:
            hit = self.raycast(cx+dx*1e-3, cy+dy*1e-3, dx, dy, total-traveled)
            seg = hit[0] if hit else (total-traveled)
            # tick points
            t0 = traveled
            k = math.ceil(t0/speed_per_tick)
            while k*speed_per_tick < traveled+seg-1e-9 and k <= ticks:
                d = k*speed_per_tick - traveled
                pts.append((cx+dx*d, cy+dy*d, k)); k += 1
            traveled += seg
            if not hit: break
            bx, by = hit[3], hit[4]; nx, ny = hit[1], hit[2]
            dot = dx*nx+dy*ny; dx, dy = dx-2*dot*nx, dy-2*dot*ny
            cx, cy = bx+dx*0.6, by+dy*0.6
        return pts

    # ---------- steering ----------
    def steer(self, me, gx, gy, allow_fast=True):
        dx = gx-me["x"]; dy = gy-me["y"]; dist = math.hypot(dx,dy)
        desired = ang_to(me["x"],me["y"],gx,gy)
        diff = norm(desired - float(me["angle"]))
        left = diff < -4.0; right = diff > 4.0
        fwd = abs(diff) < 55.0 and dist > 2.0
        return dict(left=left, right=right, forward=fwd, backward=False, diff=diff, dist=dist, desired=desired)

    def act(self, obs):
        rnd = obs.get("round",0); tick = int(obs.get("tick",0))
        if rnd != self.round: self.reset_round(rnd)
        self.tick = tick
        me = obs.get("me") or {}; my_id = int(obs.get("my_id", me.get("id",0)))
        my_team = me.get("team")
        tanks = obs.get("tanks") or []
        if not me.get("alive", True):
            self.prev_fire = False
            return {"round":rnd,"tick":tick,"forward":False,"backward":False,"left":False,"right":False,"fire":False,"thought":""}
        enemies = [t for t in tanks if t.get("alive") and int(t.get("id",-1))!=my_id and (my_team is None or t.get("team")!=my_team)]
        friends = [t for t in tanks if t.get("alive") and int(t.get("id",-1))!=my_id and my_team is not None and t.get("team")==my_team]
        if obs.get("phase") == "aftermath" and not enemies:
            self.prev_fire = False
            return {"round":rnd,"tick":tick,"forward":False,"backward":False,"left":False,"right":False,"fire":False,"thought":"稳住"}
        self.build_wall_rects(obs)
        S = self.S; unit = S/50.0
        mx, my = float(me["x"]), float(me["y"]); mang = float(me["angle"])
        # velocity tracking + angle stability (for fire gating)
        if not hasattr(self,"angle_stable") or self.angle_stable is None: self.angle_stable = {}; self.prev_angle = {}
        for t in tanks:
            tid = int(t.get("id",-1))
            if t.get("alive"):
                pa = self.prev_angle.get(tid)
                ca = float(t.get("angle",0.0))
                if pa is not None and abs(norm(ca-pa)) < 1.0:
                    self.angle_stable[tid] = self.angle_stable.get(tid,0)+1
                else:
                    self.angle_stable[tid] = 0
                self.prev_angle[tid] = ca
            if tid in self.prev_pos and t.get("alive"):
                px,py = self.prev_pos[tid]
                vx, vy = float(t["x"])-px, float(t["y"])-py
                if math.hypot(vx,vy) < 2*S:  # sanity
                    ov = self.vel.get(tid,(0.0,0.0))
                    self.vel[tid] = (ov[0]*0.6+vx*0.4, ov[1]*0.6+vy*0.4)
            if t.get("alive"): self.prev_pos[tid] = (float(t["x"]), float(t["y"]))
        # team preferred target
        for m in (obs.get("team_msgs") or []):
            txt = str(m.get("text",""))
            if txt.startswith("攻击"):
                try: self.preferred = int(txt[2:].strip())
                except Exception: pass
        # remember own mines
        for mn in (obs.get("mines") or []):
            if mn.get("owner")==my_id:
                if not any(math.hypot(mn["x"]-a, mn["y"]-b)<5 for a,b in self.my_mines):
                    self.my_mines.append((float(mn["x"]), float(mn["y"])))
        for e in (obs.get("events") or []):
            if e.get("kind")=="weapon_fired" and e.get("owner")==my_id and e.get("weapon")=="mine":
                self.my_mines.append((float(e.get("x",mx)), float(e.get("y",my))))

        weapon = me.get("weapon") or "bullet"
        equip = me.get("equipment") or {}
        shielded_me = isinstance(equip,dict) and equip.get("kind")=="shield"
        toro = isinstance(equip,dict) and equip.get("kind")=="el_toro"

        # BFS distances (refresh if stale or every 8 ticks)
        mycell = self.cell_of(mx,my)
        if tick - self.bfs_cache_tick >= 8 or not self.bfs_dist:
            self.bfs_dist, self.bfs_prev = self.bfs(mycell); self.bfs_cache_tick = tick

        def located_goal(tx,ty):
            gc = self.cell_of(tx,ty)
            if gc in self.bfs_dist and self.bfs_prev:
                wps = self.path_waypoints(self.bfs_prev, mycell, gc)
                return wps, self.bfs_dist.get(gc,999)
            return None, 999

        # choose target enemy: preferred if alive, else min BFS dist (euclid tiebreak)
        target = None
        if enemies:
            cand = sorted(enemies, key=lambda t: (self.bfs_dist.get(self.cell_of(float(t["x"]),float(t["y"])),999), math.hypot(float(t["x"])-mx,float(t["y"])-my)))
            target = cand[0]
            if self.preferred is not None:
                for t in enemies:
                    if int(t.get("id",-1))==self.preferred: target = t; break
        # crate decision
        crates = obs.get("crates") or []
        crate_goal = None
        if crates and target is not None:
            bestc = min(crates, key=lambda c: self.bfs_dist.get(self.cell_of(float(c["x"]),float(c["y"])),999))
            cd, _ = self.bfs_dist.get(self.cell_of(float(bestc["x"]),float(bestc["y"])),999), 0
            td = self.bfs_dist.get(self.cell_of(float(target["x"]),float(target["y"])),999) if target else 999
            if cd <= 5 and cd < td:
                crate_goal = bestc
        elif crates and target is None and crates:
            crate_goal = min(crates, key=lambda c: math.hypot(float(c["x"])-mx,float(c["y"])-my))

        # ----- remote missile steering (tank locked) -----
        rc = me.get("my_rc_missile")
        if rc and target is not None:
            m_ang = ang_to(0,0,float(rc.get("vx",0)),float(rc.get("vy",-1))) if math.hypot(float(rc.get("vx",0)),float(rc.get("vy",0)))>1e-6 else float(rc.get("angle",mang))
            tvx,tvy = self.vel.get(int(target["id"]),(0,0))
            gx = float(target["x"])+tvx*4; gy = float(target["y"])+tvy*4
            des = ang_to(float(rc["x"]),float(rc["y"]),gx,gy)
            if math.hypot(float(rc["x"])-mx,float(rc["y"])-my) < 1.2*self.S:
                des = ang_to(float(rc["x"]),float(rc["y"]), float(rc["x"])+(float(rc["x"])-mx), float(rc["y"])+(float(rc["y"])-my))
            d = norm(des-m_ang)
            return self.finish(obs, left=d<-6, right=d>6, forward=False, backward=False, fire=False, thought="遥控中", target=target, my_team=my_team)
        if rc:
            return self.finish(obs, left=False,right=False,forward=False,backward=False,fire=False,thought="遥控中",target=None,my_team=my_team)

        # ----- danger assessment (incoming bullets/projectiles/lasers/mines) -----
        _ready = False
        if target is not None:
            try:
                _ready = self.los_clear(mx,my,float(target["x"]),float(target["y"])) and abs(norm(ang_to(mx,my,float(target["x"]),float(target["y"]))-mang))<12.0
            except Exception:
                _ready = False
        danger_pt = self.find_danger(obs, me, tanks, my_id, my_team, suppress_gunline=_ready)
        # death ray firing on me / laser beam on me handled inside find_danger via segments

        # objective point
        thought = "追敌"
        goal_pt = None; goal_is_enemy = False; los = False; dist_e = 1e18; pred_pt = None; aim_angle = None
        if target is not None:
            tx, ty = float(target["x"]), float(target["y"])
            tvx, tvy = self.vel.get(int(target["id"]),(0.0,0.0))
            dist_e = math.hypot(tx-mx, ty-my)
            los = self.los_clear(mx,my,tx,ty)
            # intercept prediction for bullet speed
            bs = 4.5*unit
            t_est = dist_e/bs if bs>0 else 0
            pred_pt = (tx+tvx*t_est*0.9, ty+tvy*t_est*0.9)
            aim_angle = ang_to(mx,my,pred_pt[0],pred_pt[1])
            goal_is_enemy = True
        if crate_goal is not None and danger_pt is None:
            goal_pt = (float(crate_goal["x"]), float(crate_goal["y"])); goal_is_enemy=False; thought="捡箱"
        elif danger_pt is not None:
            # steer via BFS waypoint toward escape cell (direct line may hit a wall corner)
            _wps, _dd = located_goal(danger_pt[0], danger_pt[1])
            if _wps:
                goal_pt = _wps[0]
                for _w in _wps:
                    if math.hypot(_w[0]-mx,_w[1]-my) > 0.22*S: goal_pt = _w; break
                if math.hypot(goal_pt[0]-mx,goal_pt[1]-my) < 0.22*S: goal_pt = danger_pt
            else:
                goal_pt = danger_pt
            thought="躲弹"; goal_is_enemy=False
        elif target is not None:
            # if LOS and close: head to predicted but stop-approach at firing range handled in fire logic; still approach if far
            if los and dist_e < 1.6*S:
                goal_pt = pred_pt
            else:
                # waypoint via BFS towards enemy cell
                wps, _d = located_goal(float(target["x"]), float(target["y"]))
                if wps:
                    # pick first waypoint at least 0.4S away, else last
                    goal_pt = wps[0]
                    for w in wps:
                        if math.hypot(w[0]-mx,w[1]-my) > 0.35*S: goal_pt = w; break
                    goal_pt = wps[-1] if len(wps)==1 else goal_pt
                    # use direct enemy pos if same cell
                    if self.cell_of(float(target["x"]),float(target["y"]))==mycell:
                        goal_pt = pred_pt
                else:
                    goal_pt = pred_pt
        elif crate_goal is not None:
            goal_pt = (float(crate_goal["x"]), float(crate_goal["y"]))
        else:
            goal_pt = (mx,my)

        # ----- combat / weapon logic -----
        fire = False; move_override = None; thought_w = None
        # helper closures
        def spawn_angle(cur_left, cur_right):
            a = mang + (10.0 if cur_right else 0.0) - (10.0 if cur_left else 0.0)
            return a % 360.0
        def muzzle(a_deg):
            dx,dy = dirv(a_deg); return mx+dx*0.28125*S, my+dy*0.28125*S
        def trace_hit_enemy(a_deg, max_ticks=140, speed=4.5):
            ox,oy = muzzle(a_deg)
            hid, ht = self.trace_fire(ox,oy,a_deg, tanks, max_ticks, speed, predict_vel=self.vel, exclude_owner_protect=(my_id if speed<20 else None))
            return hid, ht
        def enemy_ids(): return {int(t["id"]) for t in enemies}
        def friend_ahead(a_deg, maxd):
            # teammate within cone and closer than maxd
            for f in friends:
                d = math.hypot(float(f["x"])-mx,float(f["y"])-my)
                if d < maxd and abs(norm(ang_to(mx,my,float(f["x"]),float(f["y"]))-a_deg)) < 14.0:
                    return True
            return False

        # default steering towards goal (may be overridden)
        st = self.steer(me, goal_pt[0], goal_pt[1])
        left, right, fwd, back = st["left"], st["right"], st["forward"], False
        desired_aim = aim_angle if aim_angle is not None else st["desired"]
        aim_diff = norm(desired_aim - mang) if target is not None else 0.0

        # combat positioning: strafe/aim state machine when LOS and close (bullet/laser/frag/gatling).
        # Moving diagonally during strafe phases makes enemy shots aimed at our old position miss.
        if target is not None and los and danger_pt is None and crate_goal is None:
            if weapon in ("bullet","laser","frag") and dist_e < 3.2*S and not toro:
                self.combat_t += 1
                if self.combat_phase == 'strafe':
                    des_h = aim_angle + self.strafe_side*55.0
                    d = norm(des_h - mang)
                    left = d < -4.0; right = d > 4.0
                    fwd = abs(d) < 35.0; back = False
                    if my_team is not None and dist_e < 1.6*S: fwd = False  # team fights: keep range, don't trade lives
                    thought_w = "走位"
                    if self.combat_t >= 7:
                        self.combat_phase = 'aim'; self.combat_t = 0
                else:  # aim
                    if abs(aim_diff) > 4.0:
                        left = aim_diff < -4.0; right = aim_diff > 4.0
                    else:
                        left = right = False
                    fwd = False; back = dist_e < (1.3*S if my_team is not None else 0.85*S)
                    thought_w = "瞄准"
                    if self.combat_t >= 6:
                        self.combat_phase = 'strafe'; self.combat_t = 0; self.strafe_side *= -1
            else:
                self.combat_phase = 'strafe'; self.combat_t = 0
                if abs(aim_diff) > 4.0:
                    left = aim_diff < -4.0; right = aim_diff > 4.0
                thought_w = thought_w or "瞄准"
                if dist_e > 2.2*S:
                    fwd = abs(aim_diff) < 40.0
                elif dist_e > 1.1*S:
                    fwd = abs(aim_diff) > 25.0
                    back = (abs(aim_diff) <= 25.0 and tick % 8 < 3 and dist_e < 1.7*S)
                else:
                    back = dist_e < 0.9*S; fwd = False
                if abs(aim_diff) > 60.0:
                    fwd=False; back=False

        # stuck detection: only if we actually commanded motion for >=14 ticks and barely moved
        if self.unstick <= 0:
            if self.stuck_ref is None:
                self.stuck_ref=(mx,my); self.stuck_n=tick
            elif tick-self.stuck_n>=14:
                if math.hypot(mx-self.stuck_ref[0], my-self.stuck_ref[1]) < 0.09*S and getattr(self,"last_move_cmd",False):
                    self.unstick = 16
                    self.unstick_dir = 1 if (tick//14)%2==0 else -1
                self.stuck_ref=(mx,my); self.stuck_n=tick
        if self.unstick>0:
            self.unstick-=1
            # 8 ticks reverse+turn one way, then 8 ticks forward+same turn (consistent direction)
            left = self.unstick_dir<0; right = self.unstick_dir>0
            if self.unstick>=8: fwd=False; back=True
            else: fwd=True; back=False

        # ----- weapons -----
        # control locked (death ray charge/fire, remote already)
        if me.get("control_locked"):
            return self.finish(obs, left=False,right=False,forward=False,backward=False,fire=False,thought="蓄力",target=target,my_team=my_team,weapon=weapon)

        # el_toro charge/running: drive forward toward enemy
        if toro and isinstance(equip,dict) and equip.get("phase") in ("charge","running"):
            des = aim_angle if aim_angle is not None else mang
            d = norm(des-mang)
            return self.finish(obs, left=d<-5,right=d>5,forward=True,backward=False,fire=False,thought="冲锋",target=target,my_team=my_team,weapon=weapon)

        self.since_fire += 1
        fire_pressed = False

        if weapon == "bullet":
            if toro and target is not None and los and 0.8*S < dist_e < 2.6*S and abs(aim_diff) < 12.0 and not friend_ahead(mang, dist_e) and not self.prev_fire and tick-self.toro_fired>40:
                fire_pressed = True; self.toro_fired = tick; thought_w="冲锋"
            elif target is not None and not self.prev_fire:
                # decide firing based on spawn angle after this tick's turn
                s_ang = spawn_angle(left,right)
                # only consider if roughly aimed at predicted
                if abs(norm(s_ang-desired_aim)) < 9.0:
                    # enemy shield deflects bullets: don't shoot shielded target head-on unless trace goes around
                    tgt_shield = isinstance(target.get("equipment"),dict) and target["equipment"].get("kind")=="shield"
                    live = me.get("live_bullets",0); mxb = me.get("max_bullets",5)
                    if live < mxb:
                        hid, ht = trace_hit_enemy(s_ang)
                        if hid is not None and int(hid) in enemy_ids():
                            _ht = ht or 0
                            _ev = self.vel.get(int(hid),(0.0,0.0))
                            _fast = math.hypot(_ev[0],_ev[1]) > 2.4*unit
                            if tgt_shield:
                                pass
                            elif _ht > 28 and _fast:
                                pass  # long flight vs fast target: likely miss, bullet may bounce back to us
                            else:
                                fire_pressed = True; thought_w="开火"
                        elif hid is None and los and dist_e < 2.5*S and abs(norm(s_ang-desired_aim))<4.0:
                            # moving enemy may still be hit; occasional shot
                            fire_pressed = True; thought_w="开火"
            # hold fire false otherwise (resets latch)
        elif weapon == "laser":
            if target is not None and not self.prev_fire:
                s_ang = spawn_angle(left,right)
                if abs(norm(s_ang-desired_aim)) < 7.0 and not friend_ahead(s_ang, dist_e+0.3*S):
                    hid, ht = trace_hit_enemy(s_ang, max_ticks=60, speed=70.0)
                    # laser hits: also direct polyline check via trace result (speed huge -> samples sparse) fallback:
                    if hid is not None and int(hid) in enemy_ids():
                        fire_pressed=True; thought_w="激光"
                    elif los and dist_e < 6*S and abs(norm(s_ang-desired_aim))<4.0 and not friend_ahead(s_ang, dist_e):
                        fire_pressed=True; thought_w="激光"
            # while beam active weapon stays laser; don't spam
        elif weapon == "frag":
            mf = me.get("my_frag")
            if mf:
                # detonate?
                fx, fy = float(mf["x"]), float(mf["y"])
                d_en = min([math.hypot(fx-float(t["x"]),fy-float(t["y"])) for t in enemies], default=1e18)
                d_me = math.hypot(fx-mx,fy-my)
                d_fr = min([math.hypot(fx-float(t["x"]),fy-float(t["y"])) for t in friends], default=1e18)
                wall_between_me = not self.los_clear(fx,fy,mx,my)
                if d_en < 1.1*S and d_me > 1.2*S and d_fr > 1.1*S and not self.prev_fire and (wall_between_me or d_me > 2.4*S):
                    fire_pressed=True; thought_w="引爆"
                # movement continues (steering already)
                if thought_w is None: thought_w="破片弹"
            else:
                if target is not None and not self.prev_fire and abs(norm(spawn_angle(left,right)-desired_aim))<8.0:
                    hid,ht = trace_hit_enemy(spawn_angle(left,right))
                    if (hid is not None and int(hid) in enemy_ids()) or (los and dist_e<5*S):
                        if not friend_ahead(spawn_angle(left,right), dist_e):
                            fire_pressed=True; thought_w="破片弹"
        elif weapon == "gatling":
            g = me.get("gatling") or {}
            spinning = bool(g.get("spinning") or g.get("active") or g.get("warmup_left",0) or g.get("shots_left",0)<20)
            tol = 38.0 if spinning else 22.0
            # hold fire continuously to warm up and keep firing; don't let strafe interrupt
            if target is not None and los and abs(aim_diff) < tol and dist_e < 7*S and not friend_ahead(mang, dist_e):
                fire_pressed=True; thought_w="加特林"
            else:
                fire_pressed=False
            if g.get("shots_left",0)==0 and not g.get("spinning") and not g.get("active"):
                fire_pressed=False
        elif weapon == "homing":
            if target is not None and not self.prev_fire and not me.get("my_homing"):
                # fire if not pointing at friend/self wall immediate: simply if roughly aimed or any enemy exists and no friend ahead
                if not friend_ahead(mang, 2.5*S):
                    # check my_homing projectile ownership via projectiles
                    mine_flying = any(p.get("kind")=="homing" and p.get("owner")==my_id for p in (obs.get("projectiles") or []))
                    if not mine_flying:
                        # steer toward enemy first ticks: only fire when aim_diff<30
                        if abs(aim_diff)<30.0:
                            fire_pressed=True; thought_w="追踪弹"
                # keep moving/dodging
            elif target is not None:
                thought_w="追踪弹"
        elif weapon == "remote":
            if not rc and target is not None and not self.prev_fire:
                if abs(aim_diff)<35.0 and not friend_ahead(mang, min(dist_e,3*S)):
                    fire_pressed=True; thought_w="遥控弹"
            # after launch handled at top next tick
        elif weapon == "death_ray":
            dr = me.get("my_death_ray")
            if dr:
                return self.finish(obs, left=False,right=False,forward=False,backward=False,fire=False,thought="蓄力",target=target,my_team=my_team,weapon=weapon)
            if target is not None and not self.prev_fire and abs(aim_diff)<22.0 and dist_e<5.5*S and not friend_ahead(mang, dist_e):
                fire_pressed=True; thought_w="死光"
        elif weapon == "mine":
            mines_left = me.get("mines_left",0)
            # drop when enemy close (any direction within 2S) or approaching from behind within 3.5S; cooldown 18t between drops
            if mines_left>0 and target is not None and not self.prev_fire and tick-getattr(self,"last_mine_tick",-99)>=18:
                behind = abs(norm(ang_to(mx,my,float(target["x"]),float(target["y"]))-mang))>90.0
                if dist_e<2.0*S or (behind and dist_e<3.5*S):
                    fire_pressed=True; thought_w="放雷"; self.last_mine_tick=tick
        else:
            # unknown weapon: treat like bullet aim fire
            if target is not None and not self.prev_fire and abs(aim_diff)<8.0:
                fire_pressed=True; thought_w="开火"

        # self-kill guard: after bullet fired, no forward for 2 ticks
        if getattr(self,"bullet_cooldown",0)>0:
            self.bullet_cooldown-=1
            if self.bullet_cooldown>=0:
                fwd=False
        # if firing bullet this tick, next 2 ticks no forward: set cooldown=2 (decremented at start of next ticks? simple)
        if weapon=="mine" and tick-getattr(self,"last_mine_tick",-99)<15:
            back=False  # mine settles behind us; don't reverse onto it
        fired_bullet_now = bool(fire_pressed and weapon=="bullet" and not toro)
        if fired_bullet_now:
            self.bullet_cooldown = 2
            self.since_fire = 0
            self.combat_phase = 'strafe'; self.combat_t = 0; self.strafe_side *= -1

        if danger_pt is not None:
            # steering already toward danger_pt via goal; but ensure forward toward it if aligned
            thought_w = "躲弹"
            # don't fire bullet while dodging unless aligned opportunistically (keep fire_pressed as computed only if aim good)
            if weapon=="bullet" and abs(norm(spawn_angle(left,right)-desired_aim))>=9.0:
                fire_pressed=False

        # mine danger steering override handled in find_danger (returns pt)

        thought_final = thought_w or thought
        return self.finish(obs, left=left,right=right,forward=fwd,backward=back,fire=fire_pressed,thought=thought_final,target=target,my_team=my_team,weapon=weapon, crate_goal=crate_goal)

    bullet_cooldown = 0

    def find_danger(self, obs, me, tanks, my_id, my_team, suppress_gunline=False):
        mx,my = float(me["x"]),float(me["y"]); S=self.S; unit=S/50.0
        threats = []  # (time_to_close, px,py, vx,vy)
        # bullets
        for b in (obs.get("bullets") or []):
            vx,vy = float(b.get("vx",0)),float(b.get("vy",0)); sp=math.hypot(vx,vy)
            if sp<1e-6: continue
            ticks_left = int(b.get("ticks_left",250) or 250)
            pts = self.trace_path_points(float(b["x"]),float(b["y"]),vx,vy, min(42,ticks_left), sp)
            for px,py,tk in pts:
                d = math.hypot(px-mx,py-my)
                if d < 0.32*S:
                    threats.append((tk,px,py,vx,vy)); break
        for p in (obs.get("projectiles") or []):
            if p.get("owner")==my_id and p.get("kind") not in ("fragment",):
                # own frag/gatling etc: fragments from own explosion can kill; homing own can track me after 50t (locked)
                if p.get("kind")=="homing" and not p.get("locked"):
                    pass
                else:
                    # still dangerous if heading to me
                    pass
            vx,vy = float(p.get("vx",0)),float(p.get("vy",0)); sp=math.hypot(vx,vy)
            if sp<1e-6: continue
            horizon = 22
            pts = self.trace_path_points(float(p["x"]),float(p["y"]),vx,vy,horizon,sp)
            for px,py,tk in pts:
                d = math.hypot(px-mx,py-my)
                thr = 0.30*S
                if p.get("kind")=="homing": thr=0.34*S
                if d < thr:
                    threats.append((tk,px,py,vx,vy)); break
            # homing locked onto me: flee perpendicular-ish away
            if p.get("kind")=="homing" and p.get("target")==my_id:
                d = math.hypot(float(p["x"])-mx,float(p["y"])-my)
                threats.append((max(1,int(d/(4.5*unit))), float(p["x"]),float(p["y"]),vx,vy))
            # my own homing missile (not yet locked) will track nearest-by-path tank; if I'm closest to it, get clear
            if p.get("kind")=="homing" and p.get("owner")==my_id and not p.get("locked"):
                dm = math.hypot(float(p["x"])-mx,float(p["y"])-my)
                dens = min([math.hypot(float(p["x"])-float(t["x"]),float(p["y"])-float(t["y"])) for t in tanks if t.get("alive") and int(t.get("id",-1))!=my_id and (my_team is None or t.get("team")!=my_team)], default=1e18)
                if dm < dens and dm < 3.0*S:
                    threats.append((4,float(p["x"]),float(p["y"]),vx,vy))
        # lasers beams + aimers of enemies
        segs = []
        for L in (obs.get("lasers") or []):
            if L.get("owner")==my_id: continue
            pts = L.get("points") or []
            for i in range(len(pts)-1): segs.append((pts[i],pts[i+1]))
        for A in (obs.get("aimers") or []):
            if A.get("owner")==my_id: continue
            pts = A.get("points") or []
            for i in range(len(pts)-1): segs.append((pts[i],pts[i+1]))
        for (a,b) in segs:
            # distance point to segment
            ax,ay=a; bx,by=b; dx,dy=bx-ax,by-ay; L2=dx*dx+dy*dy
            if L2<1e-9: continue
            t = max(0,min(1,((mx-ax)*dx+(my-ay)*dy)/L2))
            px,py = ax+t*dx, ay+t*dy
            if math.hypot(mx-px,my-py) < 0.28*S:
                threats.append((1,px,py,dx,dy)); break
        # enemy death rays firing
        for dr in (obs.get("death_rays") or []):
            if dr.get("owner")==my_id: continue
            if dr.get("phase")=="firing":
                o=dr.get("origin"); e=dr.get("end")
                if o and e:
                    ax,ay=o; bx,by=e; dx,dy=bx-ax,by-ay; L2=dx*dx+dy*dy
                    if L2>1e-9:
                        t=max(0,min(1,((mx-ax)*dx+(my-ay)*dy)/L2))
                        if math.hypot(mx-(ax+t*dx),my-(ay+t*dy))<0.32*S:
                            threats.append((1,ax,ay,dx,dy))
        # visible mines (others + own remembered not needed if visible included)
        for mn in (obs.get("mines") or []):
            if float(mn.get("opacity",1.0))<=0.0: continue
            d = math.hypot(float(mn["x"])-mx,float(mn["y"])-my)
            if d < 0.72*S:
                # mine triggers when body covers probe; get away, direction away from mine
                vx,vy = mx-float(mn["x"]), my-float(mn["y"])
                threats.append((1,float(mn["x"]),float(mn["y"]),vx,vy))
        # remembered own mines (now invisible): steer clear
        for (mnx,mny) in getattr(self,"my_mines",[]):
            d = math.hypot(mnx-mx,mny-my)
            if d < 0.72*S:
                threats.append((1,mnx,mny,mx-mnx,my-mny))
        # gunline pre-emption: enemy within 2.6S aiming at me with LOS and I'm not ready to fire first
        _shield_me = isinstance(me.get("equipment"),dict) and me["equipment"].get("kind")=="shield"
        if not suppress_gunline and not _shield_me:
            for t in tanks:
                if not t.get("alive") or int(t.get("id",-1))==my_id: continue
                if my_team is not None and t.get("team")==my_team: continue
                ex,ey = float(t["x"]),float(t["y"])
                d = math.hypot(ex-mx,ey-my)
                if d < 0.3*S or d > 0.0*S: continue  # gunline pre-dodge tested & rejected (see training notes); range 0 = disabled
                if abs(norm(ang_to(ex,ey,mx,my)-float(t.get("angle",0.0)))) > 18.0: continue
                if not self.los_clear(ex,ey,mx,my): continue
                ux,uy = (mx-ex)/d, (my-ey)/d
                threats.append((3,ex,ey,ux*10,uy*10))
                break
        if not threats:
            return None
        threats.sort(key=lambda z:z[0])
        tk,px,py,vx,vy = threats[0]
        sp = math.hypot(vx,vy) or 1.0
        # perpendicular escape: choose side away from threat origin/line, prefer cell with BFS reachability & away from wall
        ux,uy = vx/sp, vy/sp
        perpx, perpy = -uy, ux
        # side: point away from closest point on threat line
        side = 1
        # vector from threat point to me
        relx, rely = mx-px, my-py
        if relx*perpx+rely*perpy < 0: side=-1
        # candidate escape points: perp both sides, and away-from-threat direction
        cands = []
        for sgn in (side,-side):
            cands.append((mx+perpx*sgn*S*1.1, my+perpy*sgn*S*1.1))
        cands.append((mx+relx*0.5, my+rely*0.5))  # back away
        # score candidates: inside maze, not inside wall, BFS same component, distance to threat line larger
        best=None; bestscore=-1e18
        Wpx, Hpx = self.W*S, self.H*S
        mycell=self.cell_of(mx,my)
        # reuse bfs_dist if available (computed before danger? in act bfs computed before find_danger yes)
        for cx,cy in cands:
            if not (0.15*S < cx < Wpx-0.15*S and 0.15*S < cy < Hpx-0.15*S): continue
            if self.point_in_wall(cx,cy): continue
            cell=self.cell_of(cx,cy)
            if cell not in getattr(self,"bfs_dist",{}): continue
            # distance from threat line / point
            score = math.hypot(cx-px,cy-py) - 0.3*self.bfs_dist.get(cell,9)*S
            if score>bestscore: bestscore=score; best=(cx,cy)
        if best is None:
            best=(mx+perpx*side*S, my+perpy*side*S)
        # clamp inside
        best=(min(max(best[0],0.2*S),Wpx-0.2*S), min(max(best[1],0.2*S),Hpx-0.2*S))
        return best

    def point_in_wall(self,x,y):
        for (x1,y1,x2,y2) in self.rects:
            if x1<=x<=x2 and y1<=y<=y2: return True
        return False

    def finish(self, obs, left, right, forward, backward, fire, thought, target=None, my_team=None, weapon=None, crate_goal=None):
        tick = int(obs.get("tick",0))
        say = None
        if my_team is not None:
            if tick==0 and self.last_say<0:
                say="ready开打"
            elif target is not None and int(target.get("id",-999))!=self.target_id and tick-self.last_say>=25:
                say=f"攻击{int(target['id'])}"
            elif crate_goal is not None and tick-self.last_say>=25 and self.prev_fire is False:
                # avoid spam: only occasionally, handled by last_say
                say="我去捡箱"
            elif weapon and weapon!="bullet" and self.said_weapon!=weapon and tick-self.last_say>=25:
                cn={"laser":"激光","frag":"破片弹","gatling":"加特林","homing":"追踪弹","remote":"遥控弹","death_ray":"死光","mine":"地雷"}.get(weapon,weapon)
                say=f"我有{cn}"; self.said_weapon=weapon
            if say is not None: self.last_say=tick
        if target is not None: self.target_id=int(target.get("id",-999))
        self.prev_fire = bool(fire); self.last_move_cmd = bool(forward or backward)
        th = (thought or "")[:8]
        return {"round":obs.get("round"),"tick":tick,"forward":bool(forward),"backward":bool(backward),"left":bool(left),"right":bool(right),"fire":bool(fire),"thought":th,"say":say}

def main():
    bot = Bot()
    out = sys.stdout
    for line in sys.stdin:
        if not line.strip(): continue
        try: obs = json.loads(line)
        except Exception: continue
        if obs.get("type")=="end": break
        try:
            a = bot.act(obs)
        except Exception as e:
            # never crash: safe idle (stderr for debugging)
            print(f"bot error: {e}", file=sys.stderr, flush=True)
            a = {"round":obs.get("round"),"tick":obs.get("tick"),"forward":False,"backward":False,"left":False,"right":False,"fire":False,"thought":""}
        out.write(json.dumps(a, ensure_ascii=False)+"\n"); out.flush()

if __name__=="__main__":
    main()
