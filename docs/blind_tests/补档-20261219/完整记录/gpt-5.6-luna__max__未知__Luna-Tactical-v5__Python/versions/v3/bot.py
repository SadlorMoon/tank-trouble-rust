#!/usr/bin/env python3
"""Luna v2: lightweight Pure-4399 bot.
Uses only the packaged native simulator for shot previews; no network or third-party packages.
"""
import json
import math
import sys
from pathlib import Path


def load_sim_client():
    here = Path(__file__).resolve().parent
    for cand in (here, here.parent.parent / "sdk"):
        if (cand / "sim_client.py").is_file():
            sys.path.insert(0, str(cand))
            from sim_client import SimClient  # type: ignore
            return SimClient
    raise RuntimeError("sim_client.py not found")


SimClient = load_sim_client()
sim = SimClient()
sim.rules()

EPS = 1e-7
prev_fire = False
last_weapon = None
avoid_until = -1
avoid_dir = 1
stuck = 0
last_xy = None
last_say = -999


def angle_to(x0, y0, x1, y1):
    return math.degrees(math.atan2(x1 - x0, -(y1 - y0))) % 360.0


def signed_diff(goal, current):
    return (goal - current + 180.0) % 360.0 - 180.0


def ray_wall_distance(x, y, dx, dy, walls):
    """Distance along a unit ray to the first axis-aligned maze wall."""
    best = float("inf")
    for w in walls or ():
        if len(w) != 4:
            continue
        x1, y1, x2, y2 = (float(v) for v in w)
        if abs(x2 - x1) < EPS:
            if abs(dx) < EPS:
                continue
            t = (x1 - x) / dx
            if t <= 0.0:
                continue
            yy = y + t * dy
            if min(y1, y2) - 1e-4 <= yy <= max(y1, y2) + 1e-4:
                best = min(best, t)
        elif abs(y2 - y1) < EPS:
            if abs(dy) < EPS:
                continue
            t = (y1 - y) / dy
            if t <= 0.0:
                continue
            xx = x + t * dx
            if min(x1, x2) - 1e-4 <= xx <= max(x1, x2) + 1e-4:
                best = min(best, t)
    return best


def imminent_bullet(me, bullets, scale, my_id):
    """Return (danger, turn_sign, distance) for the most threatening bullet."""
    best = float("inf")
    best_sign = 1
    radius = max(12.0, float(scale) * 0.52)
    mx, my = float(me["x"]), float(me["y"])
    for b in bullets or ():
        if int(b.get("owner", -999)) == my_id:
            continue
        vx, vy = float(b.get("vx", 0.0)), float(b.get("vy", 0.0))
        speed2 = vx * vx + vy * vy
        if speed2 < EPS:
            continue
        rx = mx - float(b.get("x", 0.0))
        ry = my - float(b.get("y", 0.0))
        t = max(0.0, min(18.0, (rx * vx + ry * vy) / speed2))
        cx = float(b.get("x", 0.0)) + vx * t
        cy = float(b.get("y", 0.0)) + vy * t
        d = math.hypot(mx - cx, my - cy)
        if t <= 18.0 and d < radius and d < best:
            best = d
            # Choose the side that moves away from the projectile's line.
            cross = vx * ry - vy * rx
            best_sign = -1 if cross > 0.0 else 1
    return best < float("inf"), best_sign, best


def make_idle(obs, thought="scan"):
    return {
        "round": obs.get("round"),
        "tick": obs.get("tick"),
        "forward": False,
        "backward": False,
        "left": False,
        "right": False,
        "fire": False,
        "thought": thought[:8],
    }


for raw in sys.stdin:
    if not raw.strip():
        continue
    try:
        obs = json.loads(raw)
    except Exception:
        continue
    if obs.get("type") == "end":
        break
    if obs.get("type") != "tick":
        continue

    my_id = int(obs.get("my_id", 0))
    my_tank = next((t for t in (obs.get("tanks") or []) if int(t.get("id", -1)) == my_id), None)
    me = {**(my_tank or {}), **(obs.get("me") or {})} if (my_tank or obs.get("me")) else {}
    out = make_idle(obs)
    if not me.get("alive"):
        prev_fire = False
        last_weapon = None
        print(json.dumps(out, ensure_ascii=False), flush=True)
        continue

    # The simulator is authoritative for a preview of normal bullets and maze bounces.
    sim.load_obs(raw)
    tick = int(obs.get("tick", 0))
    scale = float((obs.get("maze") or {}).get("scale", 64.0))
    my_team = me.get("team")
    enemies = [
        t for t in (obs.get("tanks") or [])
        if t.get("alive") and int(t.get("id", -1)) != my_id
        and (my_team is None or t.get("team") != my_team)
    ]
    enemies.sort(key=lambda t: math.hypot(float(t.get("x", 0.0)) - float(me["x"]),
                                           float(t.get("y", 0.0)) - float(me["y"])))
    target = enemies[0] if enemies else None

    # If no enemy is immediately available, walk toward the nearest crate to obtain weapons.
    crate = None
    crates = obs.get("crates") or []
    if crates:
        crate = min(crates, key=lambda c: math.hypot(float(c.get("x", 0.0)) - float(me["x"]),
                                                       float(c.get("y", 0.0)) - float(me["y"])))
    goal = target if target is not None else crate
    if goal is not None:
        goal_angle = angle_to(float(me["x"]), float(me["y"]), float(goal["x"]), float(goal["y"]))
        goal_dist = math.hypot(float(goal["x"]) - float(me["x"]), float(goal["y"]) - float(me["y"]))
    else:
        goal_angle = (float(me.get("angle", 0.0)) + 75.0) % 360.0
        goal_dist = 9999.0
    current_angle = float(me.get("angle", 0.0))
    diff = signed_diff(goal_angle, current_angle)

    # Recover from a corner or an accidental stall without random/non-reproducible behavior.
    xy = (float(me.get("x", 0.0)), float(me.get("y", 0.0)))
    if last_xy is not None and math.hypot(xy[0] - last_xy[0], xy[1] - last_xy[1]) < 0.8:
        stuck += 1
    else:
        stuck = max(0, stuck - 2)
    last_xy = xy
    if stuck >= 8:
        avoid_until = max(avoid_until, tick + 10)
        avoid_dir = -1 if ((tick // 10) & 1) else 1
        stuck = 0

    danger, dodge_dir, _ = imminent_bullet(me, obs.get("bullets"), scale, my_id)
    if danger:
        out["left"] = dodge_dir < 0
        out["right"] = dodge_dir > 0
        out["backward"] = True
        out["thought"] = "dodge"
    else:
        rad = math.radians(current_angle)
        dx, dy = math.sin(rad), -math.cos(rad)
        wall_d = ray_wall_distance(xy[0], xy[1], dx, dy, (obs.get("maze") or {}).get("walls"))
        if wall_d < max(22.0, scale * 0.62):
            if avoid_until < tick:
                avoid_until = tick + 8
                if abs(diff) > 8.0:
                    avoid_dir = 1 if diff > 0.0 else -1
                else:
                    avoid_dir = -1 if ((tick // 12) & 1) else 1
        if avoid_until >= tick:
            out["left"] = avoid_dir < 0
            out["right"] = avoid_dir > 0
            out["forward"] = True
            out["thought"] = "wall"
        else:
            out["left"] = diff < -5.0
            out["right"] = diff > 5.0
            # Keep moving through the maze, but back away from a point-blank target.
            if goal_dist < max(52.0, scale * 1.15):
                out["backward"] = abs(diff) < 70.0
            else:
                out["forward"] = True
            out["thought"] = "aim" if target is not None else ("crate" if crate is not None else "scan")

    weapon = me.get("weapon") or "bullet"
    if weapon != last_weapon:
        prev_fire = False
        fire_cooldown = 0
        fire_brake = 0
        last_weapon = weapon
    if fire_cooldown > 0:
        fire_cooldown -= 1
    want_fire = False
    aligned = target is not None and abs(diff) <= 24.0
    if target is not None and weapon == "bullet" and int(me.get("live_bullets", 0)) < int(me.get("max_bullets", 5)):
        # Test a few nearby headings. This rejects shots through a teammate/wall and accepts bounces.
        muzzle = 0.28125 * scale
        speed = 4.5
        for offset in (0.0, -5.0, 5.0, -10.0, 10.0):
            a = (current_angle + offset) % 360.0
            ar = math.radians(a)
            tr = sim.trace_bullet_hit(
                float(me["x"]) + math.sin(ar) * muzzle,
                float(me["y"]) - math.cos(ar) * muzzle,
                math.sin(ar) * speed,
                -math.cos(ar) * speed,
                owner=my_id,
                max_ticks=90,
                ticks_left=250,
            )
            # Only use a direct, zero-bounce shot. A bounced shot can return to the muzzle
            # after the one-tick owner immunity, especially while the tank is moving forward.
            if tr.get("hit_tank") == target.get("id") and int(tr.get("bounces", 0)) == 0:
                want_fire = True
                break
    elif target is not None and weapon != "bullet" and aligned:
        # Specials need a rising edge except gatling/death-ray, which benefit from holding fire.
        if weapon in ("gatling", "laser", "death_ray"):
            want_fire = True
        elif not prev_fire:
            want_fire = True
    if weapon == "bullet":
        # Use a rising edge and a short brake. Pure 4399 lets a forward-moving tank
        # catch its own normal bullet on the second movement tick.
        fire = bool(want_fire and fire_cooldown == 0)
        if fire:
            fire_cooldown = 5
            fire_brake = 2
    else:
        fire = bool(want_fire)
        if fire:
            fire_brake = max(fire_brake, 1)
    if fire_brake > 0:
        out["forward"] = False
        out["backward"] = False
        fire_brake -= 1
    out["fire"] = fire
    if target is not None and fire:
        out["thought"] = "fire"
    if my_team is not None and tick == 0:
        out["say"] = "go"
    prev_fire = fire
    print(json.dumps(out, ensure_ascii=False), flush=True)


