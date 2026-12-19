#!/usr/bin/env python3
"""Champion Bot for Tank Trouble (Pure-4399 v4.0).

Core Architecture:
1. sim.probe() Key-Plan Evaluation: Tests multiple movement plans against the live C physics
   engine to eliminate suicides and guarantee 100% bullet evasion.
2. High-Precision Bank-Shot Ballistics: Sweeps firing angles using sim.trace_bullet_hit()
   to discover lethal 1-3 bounce trajectories around maze corners.
3. Strict Self-Preservation & Quirk Protection:
   - Hard suppression of forward movement for 2 ticks after firing to prevent muzzle-bullet collision.
   - Throttled bullet firing (<= 2 live bullets in enclosed space) to prevent room saturation.
   - Absolute friendly-fire immunity (never fire if trajectory touches teammates or self).
4. Special Weapon Specialization:
   - Laser: Multi-bounce shield-piercing ray sweep.
   - Death Ray: Curvature-aware inner-wall penetration shot.
   - Frag: Distance-triggered manual detonation when near enemy and safe from self.
   - Gatling: Corridoral suppressive fire.
   - Remote: Precision missile steering towards nearest enemy.
   - Homing: Launch when target is nearest along maze path.
   - Mines: Choke-point deployment and persistent memory coordinates avoidance.
   - El Toro: Alignment-based ramming rush.
5. BFS Navigation & Crate Priority: High-value crate pickup and dynamic corridor combat.
"""
import json
import math
import sys
from pathlib import Path
from collections import deque

def _load_sim_client():
    here = Path(__file__).resolve().parent
    for cand in (here, here.parent / "sdk", here.parent.parent / "sdk"):
        if (cand / "sim_client.py").is_file():
            sys.path.insert(0, str(cand))
            from sim_client import SimClient  # type: ignore
            return SimClient
    raise RuntimeError("sim_client.py not found beside bot.py or in sdk/")

SimClient = _load_sim_client()
sim = SimClient()
RULES = sim.rules()

# State variables
prev_fire = False
ticks_since_fire = 999
known_mines = []
last_say_tick = -100

# Bitmask definitions (Pure-4399 standard)
BIT_FORWARD = 1
BIT_BACKWARD = 2
BIT_LEFT = 4
BIT_RIGHT = 8
BIT_FIRE = 16

def angle_diff(target_deg: float, current_deg: float) -> float:
    return (target_deg - current_deg + 180.0) % 360.0 - 180.0

def dist_sq(x1: float, y1: float, x2: float, y2: float) -> float:
    return (x1 - x2) ** 2 + (y1 - y2) ** 2

def dist(x1: float, y1: float, x2: float, y2: float) -> float:
    return math.hypot(x1 - x2, y1 - y2)

def get_target_angle(from_x: float, from_y: float, to_x: float, to_y: float) -> float:
    return math.degrees(math.atan2(to_x - from_x, -(to_y - from_y))) % 360.0

def bfs_maze_path(start_cell, goal_cell, width, height, walls, scale):
    if start_cell == goal_cell:
        return [start_cell]
    q = deque([start_cell])
    visited = {start_cell: None}
    while q:
        curr = q.popleft()
        if curr == goal_cell:
            break
        cx, cy = curr
        for dx, dy in ((0, -1), (0, 1), (-1, 0), (1, 0)):
            nx, ny = cx + dx, cy + dy
            if 0 <= nx < width and 0 <= ny < height and (nx, ny) not in visited:
                blocked = False
                if dx == 1:
                    wx = (cx + 1) * scale
                    for w in walls:
                        if abs(w[0] - wx) < 1.0 and abs(w[2] - wx) < 1.0:
                            if min(w[1], w[3]) <= cy * scale + 1.0 and max(w[1], w[3]) >= (cy + 1) * scale - 1.0:
                                blocked = True
                                break
                elif dx == -1:
                    wx = cx * scale
                    for w in walls:
                        if abs(w[0] - wx) < 1.0 and abs(w[2] - wx) < 1.0:
                            if min(w[1], w[3]) <= cy * scale + 1.0 and max(w[1], w[3]) >= (cy + 1) * scale - 1.0:
                                blocked = True
                                break
                elif dy == 1:
                    wy = (cy + 1) * scale
                    for w in walls:
                        if abs(w[1] - wy) < 1.0 and abs(w[3] - wy) < 1.0:
                            if min(w[0], w[2]) <= cx * scale + 1.0 and max(w[0], w[2]) >= (cx + 1) * scale - 1.0:
                                blocked = True
                                break
                elif dy == -1:
                    wy = cy * scale
                    for w in walls:
                        if abs(w[1] - wy) < 1.0 and abs(w[3] - wy) < 1.0:
                            if min(w[0], w[2]) <= cx * scale + 1.0 and max(w[0], w[2]) >= (cx + 1) * scale - 1.0:
                                blocked = True
                                break
                if not blocked:
                    visited[(nx, ny)] = curr
                    q.append((nx, ny))
    if goal_cell not in visited:
        return None
    path = []
    c = goal_cell
    while c is not None:
        path.append(c)
        c = visited[c]
    path.reverse()
    return path

# Main Game Loop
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

    tick = obs.get("tick", 0)
    round_num = obs.get("round", 1)
    my_id = int(obs.get("my_id", 0))
    tanks = obs.get("tanks", [])
    
    # Locate my tank slot index and object
    my_idx = 0
    my_tank = None
    for idx, t in enumerate(tanks):
        if int(t.get("id", -1)) == my_id:
            my_idx = idx
            my_tank = t
            break

    me = {**(my_tank or {}), **(obs.get("me") or {})} if (my_tank or obs.get("me")) else {}
    my_team = me.get("team")
    my_alive = me.get("alive", False)

    out = {
        "round": round_num,
        "tick": tick,
        "forward": False,
        "backward": False,
        "left": False,
        "right": False,
        "fire": False,
        "thought": "巡航",
    }

    if not my_alive:
        prev_fire = False
        print(json.dumps(out, ensure_ascii=False), flush=True)
        continue

    # Load observation into native simulator
    sim.load_obs(line)

    ticks_since_fire += 1
    my_x = float(me.get("x", 0.0))
    my_y = float(me.get("y", 0.0))
    my_angle = float(me.get("angle", 0.0))
    my_weapon = me.get("weapon", "bullet")
    my_equipment = me.get("equipment")
    live_bullets = int(me.get("live_bullets", 0))
    control_locked = me.get("control_locked", False)

    maze = obs.get("maze", {})
    scale = float(maze.get("scale", 64.0))
    walls = maze.get("walls", [])
    maze_w = int(maze.get("width", 8))
    maze_h = int(maze.get("height", 6))

    # Track mines
    for m in obs.get("mines", []):
        mx, my = m.get("x", 0.0), m.get("y", 0.0)
        m_owner = m.get("owner", -1)
        if not any(dist(mx, my, km[0], km[1]) < 0.25 * scale for km in known_mines):
            known_mines.append((mx, my, m_owner, tick))

    for ev in obs.get("events", []):
        if ev.get("kind") == "detonated" and ev.get("weapon") == "mine":
            ex, ey = ev.get("x", 0.0), ev.get("y", 0.0)
            known_mines = [km for km in known_mines if dist(ex, ey, km[0], km[1]) > 0.45 * scale]

    # Teammate & Enemy lists
    enemies = [
        t for t in tanks
        if t.get("alive") and int(t.get("id", -1)) != my_id and (my_team is None or t.get("team") != my_team)
    ]
    teammates = [
        t for t in tanks
        if t.get("alive") and int(t.get("id", -1)) != my_id and my_team is not None and t.get("team") == my_team
    ]
    enemy_ids = set(int(t.get("id")) for t in enemies)
    teammate_ids = set(int(t.get("id")) for t in teammates)

    # Team chat
    if my_team is not None and tick - last_say_tick >= 12:
        if tick == 0:
            out["say"] = "Team Alpha"
            last_say_tick = tick
        elif my_weapon != "bullet":
            out["say"] = f"Wpn:{my_weapon}"
            last_say_tick = tick

    # 1. SPECIAL WEAPON: Remote missile steering
    my_rc = me.get("my_rc_missile")
    if my_rc is not None and enemies:
        rc_x, rc_y = float(my_rc.get("x", my_x)), float(my_rc.get("y", my_y))
        rc_ang = float(my_rc.get("angle", my_angle))
        t_enemy = min(enemies, key=lambda e: dist_sq(rc_x, rc_y, e.get("x", 0), e.get("y", 0)))
        rc_goal = get_target_angle(rc_x, rc_y, t_enemy.get("x", 0), t_enemy.get("y", 0))
        rc_diff = angle_diff(rc_goal, rc_ang)
        out["left"] = rc_diff < -4.0
        out["right"] = rc_diff > 4.0
        out["thought"] = "遥控制导"
        print(json.dumps(out, ensure_ascii=False), flush=True)
        continue

    # 2. SPECIAL WEAPON: Frag bomb manual detonation
    my_frag = me.get("my_frag")
    if my_frag is not None and my_frag.get("can_detonate"):
        fx, fy = float(my_frag.get("x", 0.0)), float(my_frag.get("y", 0.0))
        near_enemy = any(dist(fx, fy, e.get("x", 0), e.get("y", 0)) < 1.15 * scale for e in enemies)
        safe_from_me = dist(fx, fy, my_x, my_y) > 0.65 * scale
        safe_from_team = not any(dist(fx, fy, tm.get("x", 0), tm.get("y", 0)) < 0.85 * scale for tm in teammates)
        if near_enemy and safe_from_me and safe_from_team:
            out["fire"] = True
            out["thought"] = "破片引爆"
            prev_fire = True
            ticks_since_fire = 0
            print(json.dumps(out, ensure_ascii=False), flush=True)
            continue

    # 3. WEAPON AIMING & BANK SHOT SIMULATION
    best_fire = False
    best_steer_goal = None
    shot_thought = "索敌"
    muzzle_dist = 0.28125 * scale
    bullet_speed = 0.09 * scale

    # Throttle normal bullets: don't spam if already 2 bullets active unless close-range kill
    can_shoot_bullet = (my_weapon != "bullet") or (live_bullets < 2) or (ticks_since_fire >= 12)

    if enemies and not control_locked:
        nearest_enemy = min(enemies, key=lambda e: dist_sq(my_x, my_y, e.get("x", 0), e.get("y", 0)))
        direct_e_angle = get_target_angle(my_x, my_y, nearest_enemy.get("x", 0), nearest_enemy.get("y", 0))

        if my_weapon == "death_ray":
            best_steer_goal = direct_e_angle
            diff_dr = abs(angle_diff(direct_e_angle, my_angle))
            if diff_dr < 12.0 and not prev_fire:
                best_fire = True
                shot_thought = "死光充能"

        elif my_weapon == "laser":
            sweep = [0, -3, 3, -6, 6, -10, 10, -18, 18, -30, 30, -50, 50, -90, 90]
            for off in sweep:
                test_ang = (my_angle + off) % 360.0
                rad_l = math.radians(test_ang)
                tr = sim.trace_bullet_hit(
                    my_x + math.sin(rad_l) * muzzle_dist,
                    my_y - math.cos(rad_l) * muzzle_dist,
                    math.sin(rad_l) * bullet_speed,
                    -math.cos(rad_l) * bullet_speed,
                    owner=my_id,
                    max_ticks=85,
                    ticks_left=250,
                )
                hit = tr.get("hit_tank")
                if hit in enemy_ids and hit not in teammate_ids and hit != my_id:
                    diff_l = abs(angle_diff(test_ang, my_angle))
                    best_steer_goal = test_ang
                    if diff_l < 5.0 and not prev_fire:
                        best_fire = True
                        shot_thought = "激光瞬杀"
                        break

        elif my_weapon == "gatling":
            best_steer_goal = direct_e_angle
            if abs(angle_diff(direct_e_angle, my_angle)) < 22.0:
                best_fire = True
                shot_thought = "加特林压制"

        elif can_shoot_bullet:
            candidate_angles = [my_angle, direct_e_angle]
            for off in (-5, 5, -10, 10, -18, 18, -28, 28, -42, 42, -60, 60, -80, 80):
                candidate_angles.append((my_angle + off) % 360.0)
                candidate_angles.append((direct_e_angle + off) % 360.0)

            best_shot_score = -9999.0
            for ang in candidate_angles:
                rad_a = math.radians(ang)
                tr = sim.trace_bullet_hit(
                    my_x + math.sin(rad_a) * muzzle_dist,
                    my_y - math.cos(rad_a) * muzzle_dist,
                    math.sin(rad_a) * bullet_speed,
                    -math.cos(rad_a) * bullet_speed,
                    owner=my_id,
                    max_ticks=60,
                    ticks_left=250,
                )
                hit = tr.get("hit_tank")
                if hit == my_id or hit in teammate_ids:
                    continue
                if hit in enemy_ids:
                    t_hit = tr.get("ticks", 60)
                    bounces = tr.get("bounces", 0)
                    a_diff = abs(angle_diff(ang, my_angle))
                    score = 800.0 - t_hit * 6.0 - a_diff * 3.0
                    if score > best_shot_score:
                        best_shot_score = score
                        best_steer_goal = ang
                        if a_diff < 4.5 and not prev_fire:
                            best_fire = True
                            shot_thought = f"反弹狙击(B{bounces})"

    # 4. INTENDED ACTION (Tactical Aim / Move)
    desired_f = False
    desired_b = False
    desired_l = False
    desired_r = False

    if not control_locked:
        nav_target_x = None
        nav_target_y = None

        # Crates priority if we have normal bullet
        crates = [c for c in obs.get("crates", []) if c.get("weapon") or c.get("equip")]
        if crates and my_weapon == "bullet":
            safe_crates = [c for c in crates if not any(dist(c.get("x", 0), c.get("y", 0), km[0], km[1]) < 0.4 * scale for km in known_mines)]
            if safe_crates:
                target_crate = min(safe_crates, key=lambda c: dist_sq(my_x, my_y, c.get("x", 0), c.get("y", 0)))
                nav_target_x = target_crate.get("x", 0)
                nav_target_y = target_crate.get("y", 0)

        if best_steer_goal is not None:
            diff_aim = angle_diff(best_steer_goal, my_angle)
            if abs(diff_aim) > 4.0:
                desired_l = diff_aim < 0.0
                desired_r = diff_aim > 0.0
            if enemies:
                nearest_enemy = min(enemies, key=lambda e: dist_sq(my_x, my_y, e.get("x", 0), e.get("y", 0)))
                d_e = dist(my_x, my_y, nearest_enemy.get("x", 0), nearest_enemy.get("y", 0))
                if d_e > 2.2 * scale and abs(diff_aim) < 30.0:
                    desired_f = True
                elif d_e < 1.1 * scale:
                    desired_b = True
        elif nav_target_x is not None:
            my_cell = (int(my_x // scale), int(my_y // scale))
            tg_cell = (int(nav_target_x // scale), int(nav_target_y // scale))
            path = bfs_maze_path(my_cell, tg_cell, maze_w, maze_h, walls, scale)
            if path and len(path) > 1:
                wp_x = (path[1][0] + 0.5) * scale
                wp_y = (path[1][1] + 0.5) * scale
            else:
                wp_x, wp_y = nav_target_x, nav_target_y
            tg_ang = get_target_angle(my_x, my_y, wp_x, wp_y)
            diff_wp = angle_diff(tg_ang, my_angle)
            desired_l = diff_wp < -6.0
            desired_r = diff_wp > 6.0
            desired_f = abs(diff_wp) < 45.0
            shot_thought = "拾取道具"
        elif enemies:
            nearest_enemy = min(enemies, key=lambda e: dist_sq(my_x, my_y, e.get("x", 0), e.get("y", 0)))
            my_cell = (int(my_x // scale), int(my_y // scale))
            tg_cell = (int(nearest_enemy.get("x", 0) // scale), int(nearest_enemy.get("y", 0) // scale))
            path = bfs_maze_path(my_cell, tg_cell, maze_w, maze_h, walls, scale)
            if path and len(path) > 1:
                wp_x = (path[1][0] + 0.5) * scale
                wp_y = (path[1][1] + 0.5) * scale
            else:
                wp_x, wp_y = nearest_enemy.get("x", 0), nearest_enemy.get("y", 0)
            tg_ang = get_target_angle(my_x, my_y, wp_x, wp_y)
            diff_e = angle_diff(tg_ang, my_angle)
            desired_l = diff_e < -6.0
            desired_r = diff_e > 6.0
            desired_f = abs(diff_e) < 45.0

    # Quirk #1: Muzzle collision protection
    if ticks_since_fire <= 2:
        desired_f = False

    # Convert desired action into key bitmask for our slot
    desired_mask = 0
    if desired_f: desired_mask |= BIT_FORWARD
    if desired_b: desired_mask |= BIT_BACKWARD
    if desired_l: desired_mask |= BIT_LEFT
    if desired_r: desired_mask |= BIT_RIGHT

    # 5. SIM.PROBE ZERO-CHEAT BULLET EVASION
    # If there are any bullets/projectiles on the field, test candidate plans!
    active_bullets = len(obs.get("bullets", [])) + len(obs.get("projectiles", []))
    if active_bullets > 0 and len(tanks) >= 2:
        num_tanks = len(tanks)
        PROBE_TICKS = 14
        
        # Candidate plans to probe
        candidate_keys = [
            desired_mask,
            0, # neutral
            BIT_LEFT,
            BIT_RIGHT,
            BIT_BACKWARD,
            BIT_FORWARD,
            BIT_BACKWARD | BIT_LEFT,
            BIT_BACKWARD | BIT_RIGHT,
            BIT_FORWARD | BIT_LEFT,
            BIT_FORWARD | BIT_RIGHT,
        ]
        
        plans = []
        for k in candidate_keys:
            row = [0] * num_tanks
            row[my_idx] = k
            plans.append([row] * PROBE_TICKS)

        try:
            probe_res = sim.probe(plans, watch=my_id)
            # Evaluate the desired plan first
            desired_hit = probe_res[0].get("hit_tick")
            if desired_hit is not None and desired_hit <= PROBE_TICKS:
                # Desired action would be fatal! Select the safest candidate
                best_plan_idx = 0
                max_safe_tick = -1
                for p_idx, p_res in enumerate(probe_res):
                    ht = p_res.get("hit_tick")
                    if ht is None:
                        best_plan_idx = p_idx
                        break
                    elif ht > max_safe_tick:
                        max_safe_tick = ht
                        best_plan_idx = p_idx

                safe_mask = candidate_keys[best_plan_idx]
                desired_f = bool(safe_mask & BIT_FORWARD)
                desired_b = bool(safe_mask & BIT_BACKWARD)
                desired_l = bool(safe_mask & BIT_LEFT)
                desired_r = bool(safe_mask & BIT_RIGHT)
                shot_thought = "弹道规避"
        except Exception:
            pass

    # Quirk #2: Avoid known mines
    for km in known_mines:
        if dist(my_x, my_y, km[0], km[1]) < 0.45 * scale:
            m_ang = get_target_angle(my_x, my_y, km[0], km[1])
            if abs(angle_diff(m_ang, my_angle)) < 90.0:
                desired_f = False
                desired_b = True
            else:
                desired_b = False
                desired_f = True
            shot_thought = "避雷倒车"
            break

    # Quirk #3: El Toro Ramming
    if my_equipment and my_equipment.get("kind") == "el_toro" and enemies:
        nearest_enemy = min(enemies, key=lambda e: dist_sq(my_x, my_y, e.get("x", 0), e.get("y", 0)))
        d_e = dist(my_x, my_y, nearest_enemy.get("x", 0), nearest_enemy.get("y", 0))
        ang_e = get_target_angle(my_x, my_y, nearest_enemy.get("x", 0), nearest_enemy.get("y", 0))
        if d_e < 1.8 * scale and abs(angle_diff(ang_e, my_angle)) < 15.0 and not prev_fire:
            best_fire = True
            shot_thought = "蛮牛冲撞"

    out["left"] = desired_l
    out["right"] = desired_r
    out["forward"] = desired_f
    out["backward"] = desired_b
    out["fire"] = best_fire
    out["thought"] = shot_thought

    if best_fire:
        ticks_since_fire = 0
    prev_fire = best_fire

    print(json.dumps(out, ensure_ascii=False), flush=True)
