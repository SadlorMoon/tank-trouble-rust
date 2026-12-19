#!/usr/bin/env python3
"""Luna v0: original, zero-dependency reactive hunter for the 4399 Bot arena."""
import json
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from sim_client import SimClient

sim = SimClient()
sim.rules()  # load the local, fixed simulator before the first tick
fire_cooldown = 0
prev_fire = False
last_xy = None
stuck = 0
escape_ticks = 0
turn_sign = 1
last_moving = False


def number(obj, key, default=0.0):
    try:
        value = obj.get(key, default)
        return float(default if value is None else value)
    except (TypeError, ValueError, AttributeError):
        return float(default)


def angle_delta(goal, current):
    return (goal - current + 180.0) % 360.0 - 180.0


def enemy_of(tank, my_id, my_team):
    if not tank.get("alive") or int(tank.get("id", -1)) == my_id:
        return False
    return my_team is None or tank.get("team") != my_team


for line in sys.stdin:
    if not line.strip():
        continue
    obs = json.loads(line)
    if obs.get("type") == "end":
        break
    if obs.get("type") != "tick":
        continue

    my_id = int(obs.get("my_id", 0))
    tanks = obs.get("tanks") or []
    own = next((t for t in tanks if int(t.get("id", -1)) == my_id), {})
    me = {**own, **(obs.get("me") or {})}
    my_team = me.get("team")
    out = {
        "round": obs.get("round"),
        "tick": obs.get("tick"),
        "forward": False,
        "backward": False,
        "left": False,
        "right": False,
        "fire": False,
        "thought": "\u89c2\u5bdf",
    }
    if not me.get("alive", own.get("alive", False)):
        fire_cooldown = 0
        prev_fire = False
        last_xy = None
        print(json.dumps(out, ensure_ascii=False), flush=True)
        continue

    # The SDK requires loading the exact current observation before predictions.
    sim.load_obs(line)
    x, y = number(me, "x"), number(me, "y")
    angle = number(me, "angle")
    maze = obs.get("maze") or {}
    scale = number(maze, "scale", 64.0)
    enemies = [t for t in tanks if enemy_of(t, my_id, my_team)]
    target = None
    distance = 1.0e9
    goal = angle
    diff = 0.0

    if enemies:
        scored = []
        for t in enemies:
            d = math.hypot(number(t, "x") - x, number(t, "y") - y)
            # Prefer a reachable, unshielded threat when distances are close.
            score = d + (18.0 if t.get("shield") else 0.0)
            scored.append((score, t, d))
        _, target, distance = min(scored, key=lambda item: item[0])
        speed = max(1.0, 0.09 * scale)
        lead = min(18.0, max(0.0, distance / speed * 0.65))
        tx = number(target, "x") + number(target, "vx") * lead
        ty = number(target, "y") + number(target, "vy") * lead
        goal = math.degrees(math.atan2(tx - x, -(ty - y))) % 360.0
        diff = angle_delta(goal, angle)
        out["left"] = diff < -5.0
        out["right"] = diff > 5.0

        # Close enough to aim and fire; the simulator accounts for walls and bounces.
        weapon = str(me.get("weapon", "bullet"))
        aligned = abs(diff) <= (10.0 if weapon == "bullet" else 8.0)
        safe_hit = False
        if aligned:
            rad = math.radians(angle)
            muzzle = 0.28125 * scale
            bullet_speed = 0.09 * scale
            result = sim.trace_bullet_hit(
                x + math.sin(rad) * muzzle,
                y - math.cos(rad) * muzzle,
                math.sin(rad) * bullet_speed,
                -math.cos(rad) * bullet_speed,
                owner=my_id,
                max_ticks=120,
                ticks_left=250,
            )
            hit = result.get("hit_tank")
            try:
                safe_hit = hit is not None and int(hit) in {int(t.get("id", -1)) for t in enemies}
            except (TypeError, ValueError):
                safe_hit = False

        # Avoid the El Toro fire edge unless almost nose-to-nose; it is a charge, not a shot.
        equipment = str(me.get("equipment", me.get("equip", "none")))
        if equipment == "el_toro":
            can_fire = distance < 70.0 and aligned
        elif weapon == "gatling":
            can_fire = aligned and distance < 520.0 and (safe_hit or prev_fire)
        elif weapon == "death_ray":
            can_fire = aligned and distance < 700.0 and (safe_hit or distance < 220.0)
        else:
            can_fire = aligned and safe_hit
        if weapon == "bullet" and fire_cooldown > 0:
            can_fire = False
        if weapon != "gatling" and prev_fire:
            can_fire = False
        out["fire"] = bool(can_fire)

        # Use range control instead of blindly driving into the nearest tank.
        if distance < 125.0:
            out["backward"] = True
            out["thought"] = "\u62c9\u5f00\u8ddd\u79bb"
        elif abs(diff) < 130.0:
            out["forward"] = True
            out["thought"] = "\u8ffd\u51fb"
        else:
            out["thought"] = "\u8f6c\u5411"

        if abs(diff) < 10.0:
            out["thought"] = "\u7784\u51c6"
        if out["fire"]:
            out["thought"] = "\u5b89\u5168\u5f00\u706b"
    else:
        out["left"] = turn_sign < 0
        out["right"] = turn_sign > 0
        out["forward"] = True
        out["thought"] = "\u641c\u7d22"

    # If repeated motion makes no progress, turn out of the wall/corner instead of grinding.
    if last_xy is not None:
        moved = math.hypot(x - last_xy[0], y - last_xy[1])
        if last_moving and moved < 0.6:
            stuck += 1
        else:
            stuck = max(0, stuck - 1)
        if stuck >= 3 and escape_ticks == 0:
            escape_ticks = 10
            turn_sign *= -1
            stuck = 0
    if escape_ticks > 0:
        out["left"] = turn_sign < 0
        out["right"] = turn_sign > 0
        out["forward"] = fire_cooldown == 0
        if distance < 95.0:
            out["backward"] = True
            out["forward"] = False
        out["thought"] = "\u8131\u79bb\u5899\u89d2"
        escape_ticks -= 1

    # A freshly fired ordinary bullet can kill its owner on the second forward tick.
    # Stay still or reverse for both following ticks; retain ordinary 25 ms budget.
    if fire_cooldown > 0:
        out["forward"] = False
        if distance < 145.0:
            out["backward"] = True
        if out["thought"] == "\u8ffd\u51fb":
            out["thought"] = "\u907f\u514d\u81ea\u4f24"

    if my_team is not None and obs.get("tick") == 0:
        out["say"] = "\u96c6\u4e2d\u706b\u529b"

    fired = bool(out["fire"])
    if fired:
        if str(me.get("weapon", "bullet")) != "gatling":
            fire_cooldown = 2
    elif fire_cooldown > 0:
        fire_cooldown -= 1
    prev_fire = fired
    last_xy = (x, y)
    last_moving = bool(out["forward"] or out["backward"])
    print(json.dumps(out, ensure_ascii=False), flush=True)
