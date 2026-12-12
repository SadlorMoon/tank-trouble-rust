"""T6.11: same documented JSON-lines responder for Arena, external bridge and room ModBot."""
import json
import sys
from pathlib import Path

asked_at = None
pending = None
for line in sys.stdin:
    obs = json.loads(line)
    if obs.get("type") == "end":
        break
    assert not {"thought", "display", "profile", "bot_json"}.intersection(obs)
    t, slot = obs["tick"], obs["my_id"]
    if asked_at is None or obs.get("team_msgs"):
        with Path(__file__).with_name(f"obs-{slot}.jsonl").open("a", encoding="utf8") as trace:
            trace.write(json.dumps(obs.get("team_msgs", [])) + "\n")
    for msg in obs.get("team_msgs", []):
        if msg["text"] in ("Q1", "Q2"):
            pending = f"A{slot}:" + msg["text"]
    reply = {"round": obs["round"], "tick": t}
    if asked_at is None and t >= 8:
        reply["thought"] = f"S{slot}你好世界🍎💡额外"
        reply["say"] = "private-other-team" if slot == 3 else f"Q{slot}"
        asked_at = t
    elif pending and asked_at is not None and t >= asked_at + 9:
        reply["say"], pending = pending, None
    print(json.dumps(reply), flush=True)
