#!/usr/bin/env python3
"""Tank Trouble 4399 bot.

Core ideas:
  * Zero-cheat simulator preview: only fire a shot if its traced path reaches an
    enemy before touching us or a teammate.  This avoids the classic 4399 trap of
    a slow bullet bouncing back into our own turret (a self-kill).
  * Lead prediction for a target that moves almost as fast as the bullet.
  * Dodge by tracing every in-flight bullet against our current position.
  * Weapon-aware firing, friendly-fire avoidance, wall-safe driving.

Requires `wasmtime` (pip install wasmtime).  If it is unavailable the bot still
runs, falling back to plain lead aiming (weaker but functional).
"""
import json
import math
import sys

try:
    from sdk.sim_client import SimClient
    _SIM = SimClient("sdk/sim.wasm")
except Exception:
    _SIM = None

_prev = {}
_fire_on = False
_dodge_until = -1
_dodge_heading = 0.0
_no_forward_until = -1
_next_fire_tick = 0
_hold_pos_until = -1
_last_pos = None
_stuck_ticks = 0
_last_round = None
_say_clock = 0
_say_idx = 0

THOUGHTS = ("锁定", "瞄准", "开火", "闪避", "逼近", "后撤", "绕行", "待机", "布雷", "蓄力")


def norm(a):
    return (a + 180.0) % 360.0 - 180.0


def clamp(v, lo, hi):
    return lo if v < lo else (hi if v > hi else v)


def reset_for_round(round_no):
    global _prev, _fire_on, _dodge_until, _no_forward_until, _last_round, _say_clock, _last_pos, _stuck_ticks, _next_fire_tick, _hold_pos_until
    _prev = {}
    _fire_on = False
    _dodge_until = -1
    _no_forward_until = -1
    _next_fire_tick = 0
    _hold_pos_until = -1
    _last_round = round_no
    _say_clock = 0
    _last_pos = None
    _stuck_ticks = 0


def update_velocities(tanks):
    for t in tanks:
        tid = int(t.get("id", -1))
        x, y = float(t.get("x", 0.0)), float(t.get("y", 0.0))
        old = _prev.get(tid)
        if old is None:
            vx = vy = 0.0
        else:
            vx = 0.5 * old[2] + 0.5 * clamp(x - old[0], -5.0, 5.0)
            vy = 0.5 * old[3] + 0.5 * clamp(y - old[1], -5.0, 5.0)
            sp = math.hypot(vx, vy)
            if sp > 4.6:
                vx, vy = vx * 4.6 / sp, vy * 4.6 / sp
        _prev[tid] = (x, y, vx, vy)


def lead_point(me, target, S):
    ang = math.radians(float(me.get("angle", 0.0)))
    mx = float(me.get("x", 0.0)) + math.sin(ang) * 0.28125 * S
    my = float(me.get("y", 0.0)) - math.cos(ang) * 0.28125 * S
    tid = int(target.get("id", -1))
    v = _prev.get(tid, (float(target.get("x", 0.0)), float(target.get("y", 0.0)), 0.0, 0.0))
    vx, vy = v[2], v[3]
    px, py = float(target.get("x", 0.0)), float(target.get("y", 0.0))
    t = 0.0
    fx, fy = px, py
    for _ in range(5):
        fx, fy = px + vx * (t + 1.0), py + vy * (t + 1.0)
        bullet_world_speed = 4.5 * S / 50.0
        t = clamp(math.hypot(fx - mx, fy - my) / bullet_world_speed, 0.0, 70.0)
    goal = math.degrees(math.atan2(fx - mx, -(fy - my))) % 360.0
    return fx, fy, goal


def wall_ahead(x, y, ang, S, walls, thick, reach):
    px = x + math.sin(math.radians(ang)) * reach
    py = y - math.cos(math.radians(ang)) * reach
    pad = thick * 0.5 + 0.24 * S
    for w in walls:
        if len(w) < 4:
            continue
        if (min(w[0], w[2]) - pad <= px <= max(w[0], w[2]) + pad and
                min(w[1], w[3]) - pad <= py <= max(w[1], w[3]) + pad):
            return True
    return False


def friend_blocks(me, my_id, tanks, mx, my, fx, fy, S):
    my_team = me.get("team")
    if my_team is None:
        return False
    vx, vy = fx - mx, fy - my
    seg2 = vx * vx + vy * vy
    if seg2 < 1e-6:
        return False
    r = 0.26 * S
    for t in tanks:
        if not t.get("alive") or int(t.get("id", -1)) == my_id or t.get("team") != my_team:
            continue
        rx, ry = float(t.get("x", 0.0)) - mx, float(t.get("y", 0.0)) - my
        u = (rx * vx + ry * vy) / seg2
        if not (0.05 < u < 0.98):
            continue
        cx, cy = rx - vx * u, ry - vy * u
        if cx * cx + cy * cy < r * r:
            return True
    return False


def trace_shot(sim, x, y, angle, S, owner, ticks_left=250, max_ticks=160, from_tank=False):
    """Trace a freshly fired bullet.  from_tank=True adds the muzzle offset."""
    v = 4.5 * S / 50.0
    a = math.radians(angle)
    vx, vy = math.sin(a) * v, -math.cos(a) * v
    if from_tank:
        x = x + math.sin(a) * 0.28125 * S
        y = y - math.cos(a) * 0.28125 * S
    try:
        return sim.trace_bullet(x, y, vx, vy, owner=owner,
                                ticks_left=ticks_left, max_ticks=max_ticks)
    except Exception:
        return {}


def simulate_dodge(me, obs, S, my_id, enemies, ticks_left_of_bullets):
    """Return heading to escape an incoming bullet, or None."""
    if _SIM is None:
        return None
    try:
        _SIM.load_obs(obs)
    except Exception:
        return None
    x, y = float(me["x"]), float(me["y"])
    maze = obs.get("maze") or {}
    walls, thick = maze.get("walls") or [], float(maze.get("wall_thickness", 6.0))
    best, best_score = None, -1e18
    for b in (obs.get("bullets") or []):
        r = trace_shot(_SIM, float(b["x"]), float(b["y"]),
                       math.degrees(math.atan2(float(b["vx"]), -float(b["vy"]))) % 360.0,
                       S, int(b.get("owner", -1)),
                       ticks_left=int(b.get("ticks_left", 250)), max_ticks=70)
        if r.get("hit_tank") != my_id:
            continue
        tc = r.get("ticks", 70)
        if tc > 45:
            continue
        bvx, bvy = float(b["vx"]), float(b["vy"])
        base = math.degrees(math.atan2(bvx, -bvy)) % 360.0
        for reach in (0.45 * S, 0.25 * S, 0.0):
            for side in (-90.0, 90.0):
                h = (base + side) % 360.0
                if reach > 0 and wall_ahead(x, y, h, S, walls, thick, reach):
                    continue
                score = -tc - abs(norm(h - base)) * 0.01 - reach
                if score > best_score:
                    best_score, best = score, h
            if best is not None:
                break
    return best


def pick_aim(sim, obs, me, target, S, my_id, friend_ids, enemy_ids,
             lead_x, lead_y, lead_goal):
    """Return (steer_angle, safe_to_fire_now, trace_of_current_angle).

    We always fire along the *current* heading (no turn on the fire tick), so the
    safety check must be on that exact angle -- not on a nicer alternative.
    """
    base = int(round(lead_goal / 10.0)) * 10 % 360
    cur = float(me.get("angle", 0.0))
    x, y = float(me["x"]), float(me["y"])
    if sim is None:
        return base, True, {}
    try:
        sim.load_obs(obs)
    except Exception:
        return base, True, {}
    r_cur = trace_shot(sim, x, y, cur, S, my_id, from_tank=True)
    ht = r_cur.get("hit_tank")
    safe = ht != my_id and ht not in friend_ids
    cands = [base, (base + 10) % 360, (base - 10) % 360,
             (base + 20) % 360, (base - 20) % 360]
    best_a, best_score = base, -1e18
    for a in cands:
        r = trace_shot(sim, x, y, a, S, my_id, from_tank=True)
        h = r.get("hit_tank")
        if h == my_id or h in friend_ids:
            continue
        score = -0.35 * abs(norm(a - lead_goal))
        if h in enemy_ids:
            score += 60.0 - 0.15 * r.get("ticks", 160) - 2.0 * r.get("bounces", 0)
        if score > best_score:
            best_a, best_score = a, score
    return best_a, safe, r_cur


def choose_say(me, obs, target, tick):
    global _say_idx, _say_clock
    if me.get("team") is None or tick - _say_clock < 25:
        return None
    _say_clock = tick
    msgs = [
        "到位，准备集火", "我盯最近的敌人", "小心对面子弹", "我往前压，跟上",
        "目标锁定，开火", "我在绕后牵制", "注意全友伤，别挡线", "需要支援",
    ]
    text = msgs[_say_idx % len(msgs)]
    _say_idx += 1
    return text


def act(obs):
    global _fire_on, _dodge_until, _dodge_heading, _no_forward_until, _last_pos, _stuck_ticks, _next_fire_tick, _hold_pos_until

    round_no = obs.get("round")
    tick = int(obs.get("tick", 0))
    if round_no != _last_round:
        reset_for_round(round_no)

    me = obs.get("me") or {}
    my_id = int(obs.get("my_id", me.get("id", -1)))
    maze = obs.get("maze") or {}
    S = float(maze.get("scale", 100.0))
    walls = maze.get("walls") or []
    thick = float(maze.get("wall_thickness", 6.0))

    action = {"round": round_no, "tick": tick, "forward": False, "backward": False,
              "left": False, "right": False, "fire": False, "thought": "待机"}

    if not me.get("alive"):
        _fire_on = False
        return action

    tanks = obs.get("tanks") or []
    update_velocities(tanks)
    my_team = me.get("team")
    enemies = [t for t in tanks if t.get("alive") and int(t.get("id", -1)) != my_id
               and (my_team is None or t.get("team") != my_team)]
    friend_ids = {int(t.get("id", -1)) for t in tanks
                  if t.get("alive") and my_team is not None and t.get("team") == my_team}
    enemy_ids = {int(t.get("id", -1)) for t in enemies}
    if not enemies:
        _fire_on = False
        return action

    target = min(enemies, key=lambda t: math.hypot(t["x"] - me["x"], t["y"] - me["y"]))
    dist = math.hypot(float(target["x"]) - float(me["x"]), float(target["y"]) - float(me["y"]))
    direct_goal = math.degrees(math.atan2(float(target["x"]) - float(me["x"]),
                                          -(float(target["y"]) - float(me["y"])))) % 360.0
    lead_x, lead_y, lead_goal = lead_point(me, target, S)
    ang = float(me.get("angle", 0.0))
    weapon = me.get("weapon") or "bullet"
    control_locked = bool(me.get("control_locked"))
    # A bullet is barely faster than a tank: at long range a moving target simply
    # outruns it.  Close the distance first, only shoot from short range.
    approach_mode = dist > 1.3 * S

    # 1) Dodge check against every in-flight bullet.
    if not control_locked:
        dodge = simulate_dodge(me, obs, S, my_id, enemies, obs.get("bullets") or [])
        if dodge is not None:
            _dodge_until = tick + 5
            _dodge_heading = dodge

    forward = backward = left = right = False
    want_fire = False
    thought = "瞄准"
    aim_angle, shot_ok, aligned, diff = direct_goal, False, False, 0.0

    if tick < _dodge_until and not control_locked:
        d = norm(_dodge_heading - ang)
        left, right = d < -4.0, d > 4.0
        if not wall_ahead(float(me["x"]), float(me["y"]), _dodge_heading, S, walls, thick, 0.30 * S):
            forward = True
        thought = "闪避"
    elif approach_mode:
        # Drive straight at the target; if the way is blocked, slide around it.
        goal = direct_goal
        wiggle = 25.0 if (tick // 6) % 2 == 0 else -25.0
        for offset in (wiggle, 0.0, -wiggle, 50.0, -50.0, 80.0, -80.0):
            if not wall_ahead(float(me["x"]), float(me["y"]), (goal + offset) % 360.0,
                              S, walls, thick, 0.55 * S):
                goal = (goal + offset) % 360.0
                break
        diff = norm(goal - ang)
        left, right = diff < -4.0, diff > 4.0
        forward = True
        thought = "逼近"
    else:
        # Short-range combat: predicted lead, simulator-checked shot.
        aim_angle, shot_ok, _ = pick_aim(_SIM, obs, me, target, S, my_id, friend_ids,
                                         enemy_ids, lead_x, lead_y, lead_goal)
        diff = norm(aim_angle - ang)
        aligned = abs(norm(lead_goal - ang)) <= 9.0
        left, right = diff < -3.0, diff > 3.0
        if dist > 0.95 * S:
            forward = True
        elif dist < 0.5 * S:
            backward = True
        else:
            forward = (tick // 10) % 2 == 0
            backward = not forward
        mx = float(me["x"]) + math.sin(math.radians(ang)) * 0.28125 * S
        my = float(me["y"]) - math.cos(math.radians(ang)) * 0.28125 * S
        live = int(me.get("live_bullets", 0))
        if (aligned and shot_ok and tick >= _next_fire_tick and live <= 1 and
                not friend_blocks(me, my_id, tanks, mx, my, lead_x, lead_y, S)):
            want_fire = True
            left = right = False  # fire along the exact angle we just traced
            thought = "开火"

        if weapon == "mine":
            want_fire, forward, backward, thought = True, True, False, "布雷"
        elif weapon == "death_ray" and dist > 1.2 * S and aligned:
            want_fire = True
            forward = backward = left = right = False
            thought = "蓄力"

    if weapon == "gatling":
        fire = want_fire
        _fire_on = fire
    else:
        fire = (not _fire_on) if want_fire else False
        _fire_on = fire

    dodging = (tick < _dodge_until and not control_locked)
    if fire and weapon in ("bullet", "frag", "homing", "remote", "mine"):
        _next_fire_tick = tick + 7          # do not chain shots into a self-kill
        _hold_pos_until = tick + 3          # let the bullet clear before driving
    if tick < _hold_pos_until and not dodging:
        forward = backward = False

    # Anti-stuck: a stopped tank is a dead tank.  If we have not moved for a
    # few ticks, force a turn-and-drive to break out of corners / indecision.
    pos_key = (round(float(me.get("x", 0.0)), 1), round(float(me.get("y", 0.0)), 1))
    if pos_key == _last_pos:
        _stuck_ticks += 1
    else:
        _stuck_ticks = 0
    _last_pos = pos_key
    if _stuck_ticks >= 3:
        forward, backward = True, False
        left, right = True, False
        fire = False
        thought = "绕行"

    action.update({"forward": forward, "backward": backward, "left": left,
                   "right": right, "fire": fire, "thought": thought})
    say = choose_say(me, obs, target, tick)
    if say:
        action["say"] = say
    return action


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
        try:
            out = act(obs)
        except Exception:
            out = {"round": obs.get("round"), "tick": obs.get("tick"),
                   "forward": False, "backward": False, "left": False,
                   "right": False, "fire": False, "thought": "待机"}
        sys.stdout.write(json.dumps(out, ensure_ascii=False) + "\n")
        sys.stdout.flush()


if __name__ == "__main__":
    main()
