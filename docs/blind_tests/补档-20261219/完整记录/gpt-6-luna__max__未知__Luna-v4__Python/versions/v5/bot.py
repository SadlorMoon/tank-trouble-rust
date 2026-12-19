#!/usr/bin/env python3
"""Luna v1: maze-aware hunter with direct-shot filtering and short-horizon dodging."""
import json
import math
import sys
from collections import deque
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from sim_client import SimClient

sim = SimClient()
sim.rules()
fire_cooldown = 0
prev_fire = False
last_xy = None
stuck = 0
escape_ticks = 0
turn_sign = 1
last_moving = False
previous_positions = {}


def number(obj, key, default=0.0):
    try:
        value = obj.get(key, default)
        return float(default if value is None else value)
    except (TypeError, ValueError, AttributeError):
        return float(default)


def angle_delta(goal, current):
    return (goal - current + 180.0) % 360.0 - 180.0


def cell_of(x, y, width, height, scale):
    c = max(0, min(width - 1, int(x / scale)))
    r = max(0, min(height - 1, int(y / scale)))
    return (c, r)


def maze_route(maze, sx, sy, tx, ty):
    """BFS through open cell edges reconstructed from the observation's wall segments."""
    try:
        width = int(maze.get("width", 0))
        height = int(maze.get("height", 0))
        scale = float(maze.get("scale", 0))
        walls = maze.get("walls") or []
        if width < 1 or height < 1 or scale <= 0:
            return [], None, None
        vertical, horizontal = set(), set()
        for seg in walls:
            if len(seg) != 4:
                continue
            x1, y1, x2, y2 = (float(v) for v in seg)
            if abs(x1 - x2) <= scale * 0.01:
                gx = round(((x1 + x2) * 0.5) / scale)
                low, high = sorted((round(y1 / scale), round(y2 / scale)))
                for rr in range(max(0, low), min(height, high)):
                    vertical.add((gx, rr))
            elif abs(y1 - y2) <= scale * 0.01:
                gy = round(((y1 + y2) * 0.5) / scale)
                low, high = sorted((round(x1 / scale), round(x2 / scale)))
                for cc in range(max(0, low), min(width, high)):
                    horizontal.add((cc, gy))
        start = cell_of(sx, sy, width, height, scale)
        goal = cell_of(tx, ty, width, height, scale)
        queue = deque([start])
        parent = {start: None}
        while queue:
            c, r = queue.popleft()
            if (c, r) == goal:
                break
            choices = []
            if c + 1 < width and (c + 1, r) not in vertical:
                choices.append((c + 1, r))
            if c > 0 and (c, r) not in vertical:
                choices.append((c - 1, r))
            if r + 1 < height and (c, r + 1) not in horizontal:
                choices.append((c, r + 1))
            if r > 0 and (c, r) not in horizontal:
                choices.append((c, r - 1))
            for nxt in choices:
                if nxt not in parent:
                    parent[nxt] = (c, r)
                    queue.append(nxt)
        if goal not in parent:
            return [], start, goal
        path = []
        cur = goal
        while cur is not None:
            path.append(cur)
            cur = parent[cur]
        path.reverse()
        return path, start, goal
    except (TypeError, ValueError, KeyError, OverflowError):
        return [], None, None


def enemy_of(tank, my_id, my_team):
    if not tank.get("alive") or int(tank.get("id", -1)) == my_id:
        return False
    return my_team is None or tank.get("team") != my_team


def bullet_threatens(bullets, x, y):
    for b in bullets or []:
        try:
            rx, ry = float(b["x"]) - x, float(b["y"]) - y
            vx, vy = float(b.get("vx", 0)), float(b.get("vy", 0))
            vv = vx * vx + vy * vy
            if vv < 1.0:
                continue
            t = max(0.0, min(7.0, -(rx * vx + ry * vy) / vv))
            if t <= 7.0 and math.hypot(rx + vx * t, ry + vy * t) < 28.0:
                return True
        except (TypeError, ValueError, KeyError):
            continue
    return False


def mask_from(out):
    return ((1 if out.get("forward") else 0)
            | (2 if out.get("backward") else 0)
            | (4 if out.get("left") else 0)
            | (8 if out.get("right") else 0))


def apply_mask(out, mask):
    out["forward"] = bool(mask & 1)
    out["backward"] = bool(mask & 2)
    out["left"] = bool(mask & 4)
    out["right"] = bool(mask & 8)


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

    sim.load_obs(line)
    x, y = number(me, "x"), number(me, "y")
    angle = number(me, "angle")
    maze = obs.get("maze") or {}
    scale = number(maze, "scale", 64.0)
    enemies = [t for t in tanks if enemy_of(t, my_id, my_team)]
    enemy_ids = {int(t.get("id", -1)) for t in enemies}
    tick_number = int(obs.get("tick", 0))
    if tick_number == 0:
        previous_positions.clear()
    enemy_velocity = {}
    current_positions = {}
    for tank in tanks:
        if not tank.get("alive"):
            continue
        tid = int(tank.get("id", -1))
        px, py = number(tank, "x"), number(tank, "y")
        old = previous_positions.get(tid)
        if old is not None and old[0] == tick_number - 1:
            vx = max(-6.0, min(6.0, px - old[1]))
            vy = max(-6.0, min(6.0, py - old[2]))
        else:
            vx = vy = 0.0
        enemy_velocity[tid] = (vx, vy)
        current_positions[tid] = (tick_number, px, py)
    previous_positions = current_positions
    target = None
    distance = 1.0e9
    route = []
    aim_diff = 0.0
    route_diff = 0.0

    if enemies:
        team_members = [
            t for t in tanks
            if my_team is not None and t.get("alive") and t.get("team") == my_team
        ]
        scored = []
        for t in enemies:
            tx, ty = number(t, "x"), number(t, "y")
            d = math.hypot(tx - x, ty - y)
            path, start_cell, goal_cell = maze_route(maze, x, y, tx, ty)
            path_cost = (max(0, len(path) - 1) * scale + d * 0.30) if path else d + 500.0
            if team_members:
                # All teammates see the same positions, so choose one deterministic focus target.
                team_distance = sum(
                    math.hypot(tx - number(a, "x"), ty - number(a, "y")) for a in team_members
                ) / len(team_members)
                score = team_distance + (22.0 if t.get("shield") else 0.0)
            else:
                score = path_cost + (22.0 if t.get("shield") else 0.0)
            scored.append((score, t, d, path))
        _, target, distance, route = min(
            scored, key=lambda item: (item[0], int(item[1].get("id", -1)))
        )
        tx, ty = number(target, "x"), number(target, "y")
        speed = max(1.0, 0.09 * scale)
        target_vx, target_vy = enemy_velocity.get(int(target.get("id", -1)), (0.0, 0.0))
        lead = min(18.0, max(0.0, distance / speed * 0.75))
        aim_x = tx + target_vx * lead
        aim_y = ty + target_vy * lead
        aim_angle = math.degrees(math.atan2(aim_x - x, -(aim_y - y))) % 360.0
        aim_diff = angle_delta(aim_angle, angle)

        # Follow a maze route. In crowded free-for-all, first move away from the enemy centroid.
        move_route = route
        move_goal_x, move_goal_y = tx, ty
        crowd_escape = my_team is None and sum(1 for t in tanks if t.get("alive")) >= 4
        if crowd_escape:
            center_x = sum(number(t, "x") for t in enemies) / len(enemies)
            center_y = sum(number(t, "y") for t in enemies) / len(enemies)
            away_x, away_y = x - center_x, y - center_y
            away_len = math.hypot(away_x, away_y)
            if away_len < 1.0:
                away_x, away_y = x - tx, y - ty
                away_len = max(1.0, math.hypot(away_x, away_y))
            reach = 2.0 * scale
            safe_x = x + away_x / away_len * reach
            safe_y = y + away_y / away_len * reach
            max_x = max(18.0, number(maze, "width", 1.0) * scale - 18.0)
            max_y = max(18.0, number(maze, "height", 1.0) * scale - 18.0)
            move_goal_x = max(18.0, min(max_x, safe_x))
            move_goal_y = max(18.0, min(max_y, safe_y))
            move_route, _, _ = maze_route(maze, x, y, move_goal_x, move_goal_y)

        if move_route and len(move_route) > 1:
            wc, wr = move_route[1]
            move_x, move_y = (wc + 0.5) * scale, (wr + 0.5) * scale
        else:
            move_x, move_y = move_goal_x, move_goal_y
        move_angle = math.degrees(math.atan2(move_x - x, -(move_y - y))) % 360.0
        route_diff = angle_delta(move_angle, angle)
        out["left"] = route_diff < -5.0
        out["right"] = route_diff > 5.0

        # Fire only at a nearby direct hit. Long ricochet paths miss moving targets and can return.
        rad = math.radians(angle)
        muzzle = 0.28125 * scale
        bullet_speed = 0.09 * scale
        # Lead a moving target by one observed velocity sample, then restore the exact observation.
        if abs(target_vx) + abs(target_vy) > 0.35:
            future_obs = dict(obs)
            future_tanks = [dict(t) for t in tanks]
            max_x = max(18.0, number(maze, "width", 1.0) * scale - 18.0)
            max_y = max(18.0, number(maze, "height", 1.0) * scale - 18.0)
            for future_tank in future_tanks:
                if int(future_tank.get("id", -1)) == int(target.get("id", -2)):
                    future_tank["x"] = max(18.0, min(max_x, aim_x))
                    future_tank["y"] = max(18.0, min(max_y, aim_y))
            future_obs["tanks"] = future_tanks
            sim.load_obs(json.dumps(future_obs, ensure_ascii=False, separators=(",", ":")))
        trace = sim.trace_bullet_hit(
            x + math.sin(rad) * muzzle,
            y - math.cos(rad) * muzzle,
            math.sin(rad) * bullet_speed,
            -math.cos(rad) * bullet_speed,
            owner=my_id,
            max_ticks=120,
            ticks_left=250,
        )
        sim.load_obs(line)
        hit = trace.get("hit_tank")
        try:
            safe_hit = (
                hit is not None
                and int(hit) in enemy_ids
                and int(trace.get("bounces", 999)) == 0
                and int(trace.get("ticks", 999)) <= 34
                and not trace.get("hit_shield", False)
            )
        except (TypeError, ValueError):
            safe_hit = False
        weapon = str(me.get("weapon", "bullet"))
        equipment = str(me.get("equipment", me.get("equip", "none")))
        if equipment == "el_toro":
            can_fire = safe_hit and distance < 75.0 and abs(aim_diff) < 8.0
        elif weapon == "death_ray":
            can_fire = distance < 560.0 and abs(aim_diff) < 5.0
        elif weapon == "gatling":
            can_fire = distance < 480.0 and (safe_hit or prev_fire) and abs(aim_diff) < 12.0
        else:
            can_fire = safe_hit
        if weapon == "bullet" and fire_cooldown > 0:
            can_fire = False
        if weapon != "gatling" and prev_fire:
            can_fire = False
        out["fire"] = bool(can_fire)

        if distance < 120.0:
            out["backward"] = True
            out["thought"] = "\u62c9\u5f00\u8ddd\u79bb"
        elif abs(route_diff) < 125.0:
            out["forward"] = True
            out["thought"] = "\u8fdc\u79bb\u4eba\u7fa4" if crowd_escape else "\u6cbf\u901a\u9053\u63a8\u8fdb"
        else:
            out["thought"] = "\u8f6c\u5411"
        if abs(aim_diff) < 10.0:
            out["thought"] = "\u7784\u51c6"
        if out["fire"]:
            out["thought"] = "\u76f4\u7ebf\u5c04\u51fb"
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
        if distance < 90.0:
            out["backward"] = True
            out["forward"] = False
        out["thought"] = "\u8131\u79bb\u5899\u89d2"
        escape_ticks -= 1

    # Check the next few ticks only when an enemy bullet is on a collision course.
    danger = bullet_threatens(obs.get("bullets"), x, y)
    if danger:
        idx = next((i for i, t in enumerate(tanks) if int(t.get("id", -1)) == my_id), None)
        if idx is not None:
            preferred = mask_from(out)
            candidates = []
            for m in (preferred, 1, 2, 4, 8, 5, 9, 6, 10, 0):
                if m not in candidates:
                    candidates.append(m)
            plans = []
            for m in candidates:
                row = [0] * len(tanks)
                row[idx] = m
                plans.append([row[:] for _ in range(8)])
            try:
                predictions = sim.probe(plans, watch=my_id)
                safe = [
                    (m, pred) for m, pred in zip(candidates, predictions)
                    if pred.get("hit_tick") is None
                ]
                if safe:
                    best = min(
                        safe,
                        key=lambda item: (
                            0 if item[0] == preferred else 1,
                            0 if item[0] != 0 else 0.2,
                        ),
                    )[0]
                elif predictions:
                    best = max(
                        zip(candidates, predictions),
                        key=lambda item: (
                            int(item[1].get("hit_tick") or 0),
                            item[0] == preferred,
                        ),
                    )[0]
                else:
                    best = preferred
                apply_mask(out, best)
                out["fire"] = False
                out["thought"] = "\u63d0\u524d\u907f\u5f39"
            except (ValueError, RuntimeError, TypeError):
                pass

    # Stay clear of our own new bullet while it leaves the muzzle.
    if fire_cooldown > 0:
        out["forward"] = False
        if distance < 140.0:
            out["backward"] = True
        if out["thought"] == "\u6cbf\u901a\u9053\u63a8\u8fdb":
            out["thought"] = "\u5b89\u5168\u540e\u64a4"

    if my_team is not None and obs.get("tick") == 0:
        focus_id = int(target.get("id", -1)) if target else -1
        out["say"] = "\u96c6\u706bT%d" % focus_id

    fired = bool(out["fire"])
    if fired:
        if str(me.get("weapon", "bullet")) != "gatling":
            fire_cooldown = 2
        out["forward"] = False
    elif fire_cooldown > 0:
        fire_cooldown -= 1
    prev_fire = fired
    last_xy = (x, y)
    last_moving = bool(out["forward"] or out["backward"])
    print(json.dumps(out, ensure_ascii=False), flush=True)
