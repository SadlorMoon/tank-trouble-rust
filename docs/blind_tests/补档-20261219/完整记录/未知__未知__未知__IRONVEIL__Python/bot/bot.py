#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
铁幕 IRONVEIL v3 — Tank Trouble (Pure-4399 v4.0) 全模式 Bot
=========================================================
接入：stdin/stdout UTF-8 JSON-Lines, 25 Hz, 5 键输入, 0 帧延迟。
物理 100% 委托同源零作弊模拟器 sdk/libtank_sim.so（trace_bullet / trace_bullet_hit / probe）。

核心认知（决定了整个火控架构）：
  普通弹 4.5 单位/拍，坦克全速 4.0 单位/拍 —— 子弹只比坦克快一点点。
  因此"瞄现在的位置"几乎永远打不中，必须做**提前量求解**：
  弹道折线 → 最近接近点 → 飞行时间 t → 目标 t 拍后的预测位置 → 重新解算，
  定点迭代 3 轮收敛，最后用弹道折线到预测点的垂距 < 车身半宽 才认定为命中解。

四层决策：
  L0 感知   : 逐拍跟踪全车速度（指数平滑）、迷宫墙矩形表、余量场
  L1 火控   : 提前量定点迭代 + 折线垂距校验；当前朝向进入误差带即击发
  L2 威胁   : probe() 把 12 套按键计划丢进同源物理，读出"我第几拍被打死/打死谁"
  L3 微操   : 生存评分 × 距离环 × 贴墙余量 × 道具引力 → 5 键
武器适配   : bullet / laser / frag / gatling / homing / remote / death_ray / mine
             / shield / el_toro 各有独立分支；残局(aftermath)一律停火保命。
"""
import json
import math
import sys
import time
from pathlib import Path


# ---------------------------------------------------------------- SDK 接入
def _load_sim_client():
    here = Path(__file__).resolve().parent
    for cand in (here, here.parent.parent / "sdk"):
        if (cand / "sim_client.py").is_file():
            sys.path.insert(0, str(cand))
            from sim_client import SimClient  # type: ignore
            return SimClient
    raise RuntimeError("sim_client.py not found beside bot.py or in ../../sdk/")


SimClient = _load_sim_client()
sim = SimClient()
RULES = sim.rules()

FWD, BWD, LEFT, RIGHT, FIRE = 1, 2, 4, 8, 16
PIERCING = {"laser", "frag", "gatling", "homing", "remote", "death_ray", "mine"}


# ---------------------------------------------------------------- 几何
class World:
    """迷宫墙 -> 厚矩形表；射线求距、净余量、视线判定。"""

    def __init__(self, maze):
        self.scale = float(maze.get("scale", 64.0))
        self.unit = self.scale / 50.0
        t = float(maze.get("wall_thickness", 2.0 * math.floor(self.scale / 16.0)))
        half = t * 0.5
        rects = []
        for w in (maze.get("walls") or []):
            x1, y1, x2, y2 = (float(v) for v in w[:4])
            rects.append((min(x1, x2) - half, min(y1, y2) - half,
                          max(x1, x2) + half, max(y1, y2) + half))
        self.rects = rects
        self.muzzle = 0.28125 * self.scale
        self.bullet_speed = 0.09 * self.scale       # 4.5 * (scale/50)
        self.tank_speed = 0.08 * self.scale         # 4.0 * (scale/50)
        ts = 0.55 * self.scale / 100.0
        self.half_w = 30.5 * ts
        self.half_h = 40.5 * ts
        self.hit_tol = self.half_w * 1.25 + 0.5 * self.unit

    def ray(self, x, y, dx, dy, maxd):
        tmin = 0.0
        for (x0, y0, x1, y1) in self.rects:
            lo, hi = tmin, maxd
            if abs(dx) < 1e-9:
                if x < x0 or x > x1:
                    continue
            else:
                ta = (x0 - x) / dx
                tb = (x1 - x) / dx
                if ta > tb:
                    ta, tb = tb, ta
                if ta > lo:
                    lo = ta
                if tb < hi:
                    hi = tb
                if lo > hi:
                    continue
            if abs(dy) < 1e-9:
                if y < y0 or y > y1:
                    continue
            else:
                ta = (y0 - y) / dy
                tb = (y1 - y) / dy
                if ta > tb:
                    ta, tb = tb, ta
                if ta > lo:
                    lo = ta
                if tb < hi:
                    hi = tb
                if lo > hi:
                    continue
            if lo < tmin:
                continue
            tmin = lo
            if tmin > maxd:
                return maxd
        return tmin

    def clearance(self, x, y, heading_deg, phi_deg, pad=0.0):
        rad = math.radians(heading_deg + phi_deg)
        dx, dy = math.sin(rad), -math.cos(rad)
        d = self.ray(x, y, dx, dy, self.scale * 5.0)
        p = math.radians(phi_deg)
        extent = self.half_h * abs(math.cos(p)) + self.half_w * abs(math.sin(p))
        return d - extent - pad

    def los(self, x1, y1, x2, y2):
        dx, dy = x2 - x1, y2 - y1
        d = math.hypot(dx, dy)
        if d < 1e-6:
            return True
        return self.ray(x1, y1, dx / d, dy / d, d + 1.0) >= d - 1.0


def bearing(x1, y1, x2, y2):
    return math.degrees(math.atan2(x2 - x1, -(y2 - y1))) % 360.0


def angdiff(a, b):
    return (a - b + 180.0) % 360.0 - 180.0


def poly_closest(pts, px, py):
    """弹道折线上离预测点最近的点 -> (弧长, 垂距)。"""
    best = None
    arc = 0.0
    for i in range(len(pts) - 1):
        x1, y1 = float(pts[i][0]), float(pts[i][1])
        x2, y2 = float(pts[i + 1][0]), float(pts[i + 1][1])
        dx, dy = x2 - x1, y2 - y1
        L2 = dx * dx + dy * dy
        if L2 < 1e-12:
            continue
        seg = math.sqrt(L2)
        t = ((px - x1) * dx + (py - y1) * dy) / L2
        if t < 0.0:
            t = 0.0
        elif t > 1.0:
            t = 1.0
        d = math.hypot(px - (x1 + t * dx), py - (y1 + t * dy))
        if best is None or d < best[1]:
            best = (arc + seg * t, d)
        arc += seg
    return best


# ---------------------------------------------------------------- 状态
W = None
SCALE = -1.0
MY_ID = 0
MY_IDX = 0
TEAM = None
LAST = {}
VEL = {}
prev_fire = False
ticks_since_fire = 99
say_cd = 99
last_round = -1


# ---------------------------------------------------------------- 弹道
def trace_poly(x, y, ang, owner, ticks_left=250, max_ticks=130):
    r = math.radians(ang)
    dx, dy = math.sin(r), -math.cos(r)
    sp = W.bullet_speed
    try:
        return sim.trace_bullet(x + dx * W.muzzle, y + dy * W.muzzle,
                                dx * sp, dy * sp, int(owner), int(max_ticks),
                                int(ticks_left))
    except Exception:
        return {}


def trace_scalar(x, y, ang, owner, ticks_left=250, max_ticks=130):
    r = math.radians(ang)
    dx, dy = math.sin(r), -math.cos(r)
    sp = W.bullet_speed
    try:
        return sim.trace_bullet_hit(x + dx * W.muzzle, y + dy * W.muzzle,
                                    dx * sp, dy * sp, int(owner), int(max_ticks),
                                    int(ticks_left))
    except Exception:
        return {}


# ---------------------------------------------------------------- 提前量火控
def lead_solve(mx, my, ex, ey, evx, evy, owner, iters=3):
    """定点迭代解算提前量。返回 (瞄准角, 预测点x, 预测点y, 飞行拍数, 垂距)。"""
    px, py = ex, ey
    ang = bearing(mx, my, px, py)
    out = None
    for _ in range(iters):
        tr = trace_poly(mx, my, ang, owner)
        pts = tr.get("points") or []
        if len(pts) < 2:
            return out
        pc = poly_closest(pts, px, py)
        if pc is None:
            return out
        t = pc[0] / W.bullet_speed
        if t < 0.0 or t > 95.0:
            return out
        npx, npy = ex + evx * t, ey + evy * t
        if math.hypot(npx - ex, npy - ey) > W.scale * 7.0:
            return out          # 发散：目标正在逃离，解不可信
        px, py = npx, npy
        ang = bearing(mx, my, px, py)
        out = (ang, px, py, t, pc[1])
    tr = trace_poly(mx, my, ang, owner)
    pts = tr.get("points") or []
    if len(pts) >= 2:
        pc = poly_closest(pts, px, py)
        if pc is not None and pc[1] <= W.hit_tol:
            return (ang, px, py, pc[0] / W.bullet_speed, pc[1])
    return None


def on_target(mx, my, ang, sol, owner):
    """当前朝向是否已进入解的误差带。"""
    if sol is None:
        return False
    tr = trace_poly(mx, my, ang, owner)
    pts = tr.get("points") or []
    if len(pts) < 2:
        return False
    pc = poly_closest(pts, sol[1], sol[2])
    return pc is not None and pc[1] <= W.hit_tol


# ---------------------------------------------------------------- probe 生存仲裁
PLANS = [
    FWD, FWD | LEFT, FWD | RIGHT,
    BWD, BWD | LEFT, BWD | RIGHT,
    LEFT, RIGHT, 0,
    FWD | LEFT | RIGHT, BWD | LEFT | RIGHT, LEFT | RIGHT,
]


def probe_survival(my_idx, n, horizon=12):
    plans = []
    for keys in PLANS:
        row = [0] * n
        if 0 <= my_idx < n:
            row[my_idx] = keys
        plans.append([row] * horizon)
    try:
        res = sim.probe(plans, MY_ID)
    except Exception:
        return None
    return res if isinstance(res, list) and len(res) == len(PLANS) else None


# ---------------------------------------------------------------- 主决策
def decide(obs):
    global W, SCALE, MY_ID, MY_IDX, TEAM, LAST, VEL
    global prev_fire, ticks_since_fire, say_cd, last_round

    tanks = obs.get("tanks") or []
    me_raw = obs.get("me") or {}
    tick = int(obs.get("tick", 0))
    rnd = int(obs.get("round", 0))
    MY_ID = int(obs.get("my_id", me_raw.get("id", 0)))
    my_tank = next((t for t in tanks if int(t.get("id", -1)) == MY_ID), None)
    me = {**(my_tank or {}), **me_raw}

    if not tanks or not me.get("alive"):
        prev_fire = False
        return {"forward": False, "backward": False, "left": False,
                "right": False, "fire": False, "thought": "待援"}

    # ---- 迷宫缓存
    mz = obs.get("maze") or {}
    if W is None or rnd != last_round or tick <= 1 or SCALE != float(mz.get("scale", -1)):
        W = World(mz)
        SCALE = W.scale
        LAST, VEL = {}, {}
        last_round = rnd

    MY_IDX = next((i for i, t in enumerate(tanks) if int(t.get("id", -1)) == MY_ID), 0)
    TEAM = me.get("team")
    cell = W.scale
    unit = W.unit

    # ---- 速度估计（提前量的根基）
    now = {}
    for t in tanks:
        tid = int(t.get("id", -1))
        if tid < 0:
            continue
        pv = LAST.get(tid)
        if pv is not None and tick > pv[2]:
            dt = float(tick - pv[2])
            vx = (float(t["x"]) - pv[0]) / dt
            vy = (float(t["y"]) - pv[1]) / dt
            ov = VEL.get(tid)
            if ov is not None:
                vx = ov[0] * 0.4 + vx * 0.6
                vy = ov[1] * 0.4 + vy * 0.6
            VEL[tid] = (vx, vy)
        now[tid] = (float(t["x"]), float(t["y"]), tick)
    LAST = now

    # ---- 阵营划分
    enemies = []
    ally_ids = set()
    for t in tanks:
        if not t.get("alive"):
            continue
        tid = int(t.get("id", -1))
        if tid == MY_ID:
            continue
        if TEAM is not None and t.get("team") == TEAM:
            ally_ids.add(tid)
            continue
        d = math.hypot(float(t["x"]) - float(me["x"]), float(t["y"]) - float(me["y"]))
        # 预测速度：观测速度与"沿当前车头全速前进"的加权融合（比纯位移外推稳得多）
        ovx, ovy = VEL.get(tid, (0.0, 0.0))
        ar = math.radians(float(t.get("angle", 0.0)))
        fx, fy = math.sin(ar), -math.cos(ar)
        ospd = math.hypot(ovx, ovy)
        if ospd < 0.25 * W.tank_speed:
            pvx, pvy = ovx * 0.3, ovy * 0.3          # 原地转向 / 静止
        else:
            pvx = ovx * 0.55 + fx * W.tank_speed * 0.45
            pvy = ovy * 0.55 + fy * W.tank_speed * 0.45
        enemies.append({"id": tid, "x": float(t["x"]), "y": float(t["y"]),
                        "angle": ar, "d": d, "v": (pvx, pvy)})
    enemies.sort(key=lambda e: e["d"])

    x, y = float(me["x"]), float(me["y"])
    ang = float(me["angle"])
    weapon = me.get("weapon") or "bullet"
    equip = me.get("equipment")
    ctrl_locked = bool(me.get("control_locked"))
    has_toro = bool(equip and equip.get("kind") == "el_toro")
    mx = x + math.sin(math.radians(ang)) * W.muzzle
    my = y - math.cos(math.radians(ang)) * W.muzzle

    out = {"round": obs.get("round"), "tick": obs.get("tick"),
           "forward": False, "backward": False, "left": False,
           "right": False, "fire": False, "thought": ""}

    # ---- L1 火控：提前量解
    sols = []
    for e in enemies[:3]:
        s = lead_solve(mx, my, e["x"], e["y"], e["v"][0], e["v"][1], MY_ID)
        if s is not None:
            sols.append((s, e))
    best = None
    if sols:
        # 优先：来得快、打得准、目标近
        best = min(sols, key=lambda z: (z[0][3] * 1.0 + z[1]["d"] / (W.bullet_speed * 6.0)
                                        + z[0][4] * 0.35))
    live = on_target(mx, my, ang, best[0], MY_ID) if best else False

    want_angle = best[0][0] if best else (
        bearing(mx, my, enemies[0]["x"], enemies[0]["y"]) if enemies else ang)

    # ---- L2 威胁：probe 生存仲裁
    fwd_ok = W.clearance(x, y, ang, 0.0, pad=unit * 1.2) > 0.0
    back_ok = W.clearance(x, y, ang, 180.0, pad=unit * 1.0) > 0.0
    plan_keys = 0
    if not ctrl_locked and len(tanks) >= 2:
        scored = probe_survival(MY_IDX, len(tanks))
        if scored:
            best_i, best_s = None, -1e18
            for i, r in enumerate(scored):
                hit_tick = r.get("hit_tick")
                s = 140.0 if hit_tick is None else (-500.0 + float(hit_tick) * 7.0)
                for hitem in (r.get("hits") or []):
                    vic = int(hitem.get("victim", -1))
                    own = int(hitem.get("owner", -1))
                    if vic == MY_ID:
                        s -= 400.0
                    elif own == MY_ID and vic not in ally_ids:
                        s += 320.0
                    elif vic in ally_ids:
                        s -= 90.0
                    else:
                        s += 70.0
                keys = PLANS[i]
                if live and (keys & (LEFT | RIGHT)):
                    s -= 45.0            # 已进入命中解：稳住炮塔
                if enemies:
                    d = enemies[0]["d"]
                    if d > cell * 1.9 and (keys & FWD):
                        s += 30.0     # 压到 2 格内：飞行时间短，提前量才准
                    if d < cell * 0.85 and (keys & BWD):
                        s += 30.0
                if (keys & FWD) and not fwd_ok:
                    s -= 220.0
                if (keys & BWD) and not back_ok:
                    s -= 70.0
                crates = obs.get("crates") or []
                if crates and hit_tick is None:
                    c = min(crates, key=lambda c: math.hypot(c["x"] - x, c["y"] - y))
                    if math.hypot(c["x"] - x, c["y"] - y) < cell * 4.0:
                        towards = math.cos(math.radians(
                            angdiff(bearing(x, y, c["x"], c["y"]), ang)))
                        if (keys & FWD and towards > 0.3) or (keys & BWD and towards < -0.3):
                            s += 26.0
                s += (i % 3) * 0.01
                if s > best_s:
                    best_s, best_i = s, i
            if best_i is not None:
                plan_keys = PLANS[best_i]

    # ---- L3 微操：兜底启发
    if not plan_keys and not ctrl_locked:
        if enemies:
            d = enemies[0]["d"]
            if d > cell * 1.8 and fwd_ok:
                plan_keys |= FWD
            elif d < cell * 0.85 and back_ok:
                plan_keys |= BWD
        if (plan_keys & FWD) and not fwd_ok:
            plan_keys &= ~FWD
            plan_keys |= LEFT if W.clearance(x, y, ang, -55.0) > W.clearance(x, y, ang, 55.0) else RIGHT

    keys = 0 if ctrl_locked else plan_keys

    # ---- 转向（10°/拍，3° 死区）
    if not ctrl_locked and enemies:
        d = angdiff(want_angle, ang)
        if d > 3.0:
            keys |= RIGHT
            keys &= ~LEFT
        elif d < -3.0:
            keys |= LEFT
            keys &= ~RIGHT
        else:
            keys &= ~(LEFT | RIGHT)

    # ---- 武器分支
    note = "点射"
    fire = False
    bear = abs(angdiff(bearing(x, y, enemies[0]["x"], enemies[0]["y"]), ang)) if enemies else 999.0
    dist_t = enemies[0]["d"] if enemies else 1e9

    if weapon == "bullet":
        if has_toro:
            if equip.get("phase") == "ready" and dist_t < cell * 2.6 and bear < 60.0:
                fire = not prev_fire
                note = "蛮牛冲锋"
            else:
                note = "待冲锋"
        elif live:
            fire = True
            note = "提前量解"
    elif weapon == "laser":
        if (live and bear < 25.0) or (bear < 6.0 and dist_t < unit * 500):
            fire = not prev_fire
            note = "激光"
    elif weapon == "death_ray":
        safe = True
        for b in (obs.get("bullets") or []):
            if int(b.get("owner", -1)) != MY_ID and \
                    math.hypot(float(b["x"]) - x, float(b["y"]) - y) < cell * 1.6:
                safe = False
                break
        if safe and (live or bear < 15.0) and dist_t < unit * 1000:
            fire = not prev_fire
            note = "死光蓄力"
    elif weapon == "frag":
        mf = me.get("my_frag")
        if mf is None:
            if live or bear < 12.0:
                fire = not prev_fire
                note = "破片弹"
        else:
            near = None
            for e in enemies:
                dd = math.hypot(e["x"] - float(mf["x"]), e["y"] - float(mf["y"]))
                near = dd if near is None else min(near, dd)
            if mf.get("can_detonate") and near is not None and near < unit * 32.0:
                fire = not prev_fire
                note = "引爆"
    elif weapon == "gatling":
        if live and bear < 20.0:
            fire = True
            note = "加特林"
    elif weapon == "homing":
        if live or bear < 18.0:
            fire = not prev_fire
            note = "追踪弹"
    elif weapon == "remote":
        rc = me.get("my_rc_missile")
        if rc is None:
            if live or (bear < 10.0 and dist_t > cell):
                fire = not prev_fire
                note = "遥控弹"
        else:
            note = "遥控引导"
            if enemies:
                want = bearing(float(rc["x"]), float(rc["y"]), enemies[0]["x"], enemies[0]["y"])
                dd = angdiff(want, float(rc.get("angle", 0.0)))
                keys = RIGHT if dd > 7.0 else (LEFT if dd < -7.0 else 0)
    elif weapon == "mine":
        left = int(me.get("mines_left") or 0)
        if left > 0 and enemies:
            if dist_t < cell * 2.0 and bear > 120.0:
                fire = not prev_fire
                note = "布雷"
            elif tick % 160 == 0:
                fire = not prev_fire
                note = "布雷"

    # ---- 开火纪律
    if not enemies:
        fire = False                    # 残局：活着才得分
    if fire:
        tr = trace_scalar(x, y, ang, MY_ID, max_ticks=250)
        ht = tr.get("hit_tank")
        if ht is not None and int(ht) == MY_ID:
            fire = False                # 这一炮会飞回来打到自己
        elif ht is None and float(tr.get("ticks") or 0) < 3.0:
            fire = False                # 贴墙即弹回，离膛保护当场取消
    if fire and weapon == "bullet" and not has_toro:
        if int(me.get("live_bullets") or 0) >= 3 or ticks_since_fire < 1:
            fire = False                # 控弹密度，减少回旋误伤

    # ---- 开火后两拍禁止前进（炮口自撞保命）
    if ticks_since_fire < 3:
        keys &= ~FWD
        if not (keys & (BWD | LEFT | RIGHT)):
            keys |= BWD if back_ok else LEFT
    if not fwd_ok:
        keys &= ~FWD

    # ---- 上升沿与计时
    if weapon not in ("bullet", "gatling") and fire and prev_fire:
        fire = False
    if fire:
        ticks_since_fire = 0
    else:
        ticks_since_fire += 1
    prev_fire = fire

    out["forward"] = bool(keys & FWD)
    out["backward"] = bool(keys & BWD)
    out["left"] = bool(keys & LEFT)
    out["right"] = bool(keys & RIGHT)
    out["fire"] = bool(fire)

    # ---- thought / say
    if not enemies:
        thought = "残局守活"
    elif fire:
        thought = note
    elif not fwd_ok:
        thought = "脱墙"
    elif live:
        thought = "校射"
    elif dist_t < cell * 1.2:
        thought = "脱离"
    elif obs.get("crates"):
        thought = "抢箱"
    else:
        thought = "机动"
    out["thought"] = thought[:8]

    if TEAM is not None:
        say_cd += 1
        if obs.get("team_msgs") and say_cd > 6:
            out["say"] = "收到"
            say_cd = 0
        elif enemies and say_cd > 40:
            out["say"] = "集火 " + str(enemies[0]["id"])
            say_cd = 0
    return out


def main():
    for line in sys.stdin:
        if not line.strip():
            continue
        try:
            obs = json.loads(line)
        except Exception:
            continue
        if obs.get("type") == "end":
            break
        if obs.get("type") != "tick":
            continue
        t0 = time.perf_counter()
        try:
            sim.load_obs(line)
            out = decide(obs)
        except Exception as exc:
            print("IRONVEIL-ERR %s" % exc, file=sys.stderr)
            out = {"round": obs.get("round"), "tick": obs.get("tick"),
                   "forward": False, "backward": False, "left": False,
                   "right": False, "fire": False, "thought": "异常"}
        _ = time.perf_counter() - t0
        print(json.dumps(out, ensure_ascii=False), flush=True)


if __name__ == "__main__":
    main()
