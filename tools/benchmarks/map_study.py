#!/usr/bin/env python3
"""Eight-player map pacing study (stdlib only).

Runs eight built-in Laika bots on several fixed maze sizes, for free-for-all and two
team formations, in classic and brawl crate modes, and prints the elimination pace:
time to the first, fourth and sixth death, the length of the last-two phase, how
often someone picked up an item before the first death, and the share of self-kills.

Laika is a stand-in for real players: compare sizes with it, then confirm the choice
with real replays and play. Results for 2026-12-13 are in docs/八人局地图对比.md.
"""
from __future__ import annotations

import argparse
import itertools
import json
import statistics as st
import subprocess
import sys
import tempfile
from pathlib import Path

if str(Path(__file__).resolve().parent) not in sys.path:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
from _common import configure_utf8_stdio, repo_root, resolve_arena_cmd  # noqa: E402

SIZES = ["10x7", "12x7", "12x8", "14x8", "13x9", "14x9", "16x9"]
FORMS = {"ffa": None, "2x4": "0,0,1,1,2,2,3,3", "4v4": "0,0,0,0,1,1,1,1"}
MODES = ["classic", "brawl"]


def med(xs):
    return round(st.median(xs), 1) if xs else None


def study(arena, size, form, teams, mode, rounds, seed, max_ticks, tmp):
    tel = Path(tmp) / f"ms_{size}_{form}_{mode}.json"
    cmd = arena + ["--bot", "laika"] * 8 + [
        "--maze", size, "--rounds", str(rounds), "--max-ticks", str(max_ticks),
        "--spread-spawns", "--mode", mode, "--seed", str(seed), "--telemetry", str(tel),
    ]
    if teams:
        cmd += ["--teams", teams]
    subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    data = json.loads(tel.read_text(encoding="utf-8"))
    m = {k: [] for k in ["end", "first", "four", "two", "lasttwo"]}
    picked_first = kills = self_kills = capped = 0
    for r in data["round_details"]:
        deaths = sorted(s["first_death"] for s in r["seats"] if s["first_death"] is not None)
        end = r["ticks"]
        m["end"].append(end)
        capped += end >= max_ticks
        if deaths:
            m["first"].append(deaths[0])
        if len(deaths) >= 4:
            m["four"].append(deaths[3])
        if len(deaths) >= 6:
            m["two"].append(deaths[5])
            if form == "ffa":
                m["lasttwo"].append(end - deaths[5])
        picks = [e["tick"] for e in r["events"] if e["kind"] == "pick"]
        picked_first += bool(deaths) and any(p < deaths[0] for p in picks)
        ks = [e for e in r["events"] if e["kind"] == "kill"]
        kills += len(ks)
        self_kills += sum(1 for e in ks if e.get("seat") == e.get("victim"))
    n = len(m["end"])
    return {
        "size": size, "form": form, "mode": mode, "rounds": n,
        "end_med": med(m["end"]), "first_med": med(m["first"]), "four_med": med(m["four"]),
        "two_med": med(m["two"]), "lasttwo_med": med(m["lasttwo"]),
        "pick_before_first": round(picked_first / n, 2) if n else None,
        "self_kill_share": round(self_kills / kills, 2) if kills else None,
        "capped": capped,
    }


def main() -> int:
    configure_utf8_stdio()
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--arena", help="tank_arena binary (default: auto-detect)")
    ap.add_argument("--rounds", type=int, default=100)
    ap.add_argument("--seed", type=int, default=20261213)
    ap.add_argument("--max-ticks", type=int, default=7500)
    ap.add_argument("--sizes", default=",".join(SIZES))
    ap.add_argument("--out", help="write all rows as JSON here")
    args = ap.parse_args()
    arena = resolve_arena_cmd(args.arena, repo_root())
    rows = []
    with tempfile.TemporaryDirectory() as tmp:
        for size, (form, teams), mode in itertools.product(args.sizes.split(","), FORMS.items(), MODES):
            row = study(arena, size, form, teams, mode, args.rounds, args.seed, args.max_ticks, tmp)
            rows.append(row)
            print(json.dumps(row, ensure_ascii=False), flush=True)
    if args.out:
        Path(args.out).write_text(json.dumps(rows, ensure_ascii=False, indent=1), encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
