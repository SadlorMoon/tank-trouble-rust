#!/usr/bin/env python3
"""Zero-dependency Python Bot Starter wired to sdk/tank_sim.dll (Tank Trouble Pure-4399 SDK v1).

Run directly : ./bin/tank_arena.exe --bot "cmd:python templates/python/starter_bot.py" --bot laika --rounds 5
When freezing: copy sdk/tank_sim.dll and sdk/sim_client.py into your bot directory alongside bot.py.
"""
import json
import math
import sys
from pathlib import Path


def _load_sim_client():
    here = Path(__file__).resolve().parent
    for cand in (here, here.parent.parent / "sdk"):
        if (cand / "sim_client.py").is_file():
            sys.path.insert(0, str(cand))
            from sim_client import SimClient  # type: ignore
            return SimClient
    raise RuntimeError("sim_client.py not found beside starter_bot.py or in ../../sdk/")


SimClient = _load_sim_client()
# Load & warm up the native simulator once at startup (ctypes -> tank_sim.dll, zero pip packages).
sim = SimClient()
sim.rules()

prev_fire = False
for line in sys.stdin:
    if not line.strip():
        continue
    obs = json.loads(line)
    if obs.get("type") == "end":
        break
    if obs.get("type") != "tick":
        continue

    # Private self-only fields (live_bullets, my_frag, gatling, my_rc_missile, etc.) live in obs["me"].
    my_id = int(obs.get("my_id", 0))
    my_tank = next((t for t in (obs.get("tanks") or []) if int(t.get("id", -1)) == my_id), None)
    me = {**(my_tank or {}), **(obs.get("me") or {})} if (my_tank or obs.get("me")) else {}
    my_team = me.get("team")

    out = {
        "round": obs.get("round"),
        "tick": obs.get("tick"),
        "forward": False,
        "backward": False,
        "left": False,
        "right": False,
        "fire": False,
        "thought": "",
    }
    if not me.get("alive"):
        prev_fire = False
        print(json.dumps(out, ensure_ascii=False), flush=True)
        continue

    # Load visible observation into the simulator (supports trace_bullet / probe / step_n).
    sim.load_obs(line)

    # Optional team chat (teammates only; max 64 chars, >= 5 ticks cooldown).
    if my_team is not None and obs.get("tick") == 0:
        out["say"] = "ready"
    _inbox = obs.get("team_msgs", [])

    # Minimal placeholder movement (not a strategy): turn toward nearest enemy & safety-check shot.
    enemies = [
        t for t in (obs.get("tanks") or [])
        if t.get("alive") and int(t.get("id", -1)) != my_id and (my_team is None or t.get("team") != my_team)
    ]
    if enemies:
        target = min(enemies, key=lambda t: math.hypot(t["x"] - me["x"], t["y"] - me["y"]))
        # Pure-4399 angle: 0 deg = up (0, -1), clockwise positive.
        goal = math.degrees(math.atan2(target["x"] - me["x"], -(target["y"] - me["y"]))) % 360.0
        angle = float(me["angle"])
        diff = (goal - angle + 180.0) % 360.0 - 180.0
        out["left"] = diff < -6.0
        out["right"] = diff > 6.0
        out["forward"] = abs(diff) < 40.0

        safe_shot = False
        if abs(diff) < 12.0 and not prev_fire:
            scale = float((obs.get("maze") or {}).get("scale", 64.0))
            rad = math.radians(angle)
            muzzle = 0.28125 * scale
            speed = 0.09 * scale
            # trace_bullet_hit models normal bullets (bounced by shields -> hit_shield); special weapons pierce shields.
            tr = sim.trace_bullet_hit(
                me["x"] + math.sin(rad) * muzzle,
                me["y"] - math.cos(rad) * muzzle,
                math.sin(rad) * speed,
                -math.cos(rad) * speed,
                owner=my_id,
                max_ticks=60,
                ticks_left=250,
            )
            safe_shot = tr.get("hit_tank") != my_id
        out["fire"] = safe_shot
        out["thought"] = "试射" if safe_shot else "接敌"
        prev_fire = safe_shot
    else:
        prev_fire = False

    print(json.dumps(out, ensure_ascii=False), flush=True)
