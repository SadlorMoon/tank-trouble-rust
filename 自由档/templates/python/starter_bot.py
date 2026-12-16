#!/usr/bin/env python3
"""Minimal community Bot template for Pure 4399 TankTrouble (Bot SDK v1)."""
import json, math, sys

prev_fire = False
for line in sys.stdin:
    if not line.strip():
        continue
    obs = json.loads(line)
    if obs.get("type") == "end":
        break
    # mode defaults to classic; item_mode and opening_items are optional, never future draws.
    me = obs.get("me") or {}
    my_id, my_team = int(obs.get("my_id", 0)), me.get("team")
    enemies = [t for t in (obs.get("tanks") or []) if t.get("alive") and int(t.get("id", -1)) != my_id and (my_team is None or t.get("team") != my_team)]
    if not me.get("alive") or not enemies:
        prev_fire = False
        print(json.dumps({"round": obs.get("round"), "tick": obs.get("tick"), "forward": False, "backward": False, "left": False, "right": False, "fire": False, "thought": ""}), flush=True)
        continue
    target = min(enemies, key=lambda t: math.hypot(t["x"] - me["x"], t["y"] - me["y"]))
    goal = math.degrees(math.atan2(target["x"] - me["x"], -(target["y"] - me["y"]))) % 360.0
    diff = (goal - float(me["angle"]) + 180.0) % 360.0 - 180.0
    want_fire = abs(diff) < 14.0 and not prev_fire
    prev_fire = want_fire
    # Team-only transport example, not a strategy. None = no send.
    say = "ready" if my_team is not None and obs.get("tick") == 0 else None
    inbox = obs.get("team_msgs", [])  # teammates only, never thought or bot.json
    print(json.dumps({"round": obs.get("round"), "tick": obs.get("tick"), "say": say, "forward": abs(diff) < 45.0, "backward": False, "left": diff < -6.0, "right": diff > 6.0, "fire": want_fire, "thought": f"aim{diff:+.0f}"}), flush=True)
