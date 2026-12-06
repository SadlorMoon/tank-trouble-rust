#!/usr/bin/env python3
"""Parallel 5-Bot Mirrored Gauntlet Evaluator & Death-Autopsy Tool for Pure-4399 Bot Self-Iteration.

Evaluates ANY candidate bot (Rust .exe, C++, Go, Python, etc.) against all 5 built-in
benchmark bots (`Laika`, `Master4399`, `Sniper`, `Rusher`, `Trapper`) in parallel with
fair mirrored P0/P1 slot swaps, then emits:
  1. Crisp per-opponent W/L/D, Win Rate, Suicides, Timeouts, Avg/Max Latency (ms), Weapon Kills
  2. Overall Composite Gauntlet Score (0..100) for objective hill-climbing / self-iteration
  3. Automatic Death Autopsy (top fatal weapons, suicide count, worst-loss pre-death keyframes)
  4. Optional JSON report (`--json-out`) & worst-loss `.ttrep` replay (`--save-worst-replay`)

Zero external dependencies (Python 3.9+ stdlib only).
"""

from __future__ import annotations

import argparse
import concurrent.futures
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple


BENCHMARK_BOTS: Dict[str, Tuple[str, str, float]] = {
    # key: (display_name, tank_arena --bot spec, composite weight)
    "laika": ("Laika", "laika", 0.20),
    "master": ("Master4399", "master", 0.30),
    "sniper": ("Sniper", "sniper", 0.18),
    "rusher": ("Rusher", "rusher", 0.16),
    "trapper": ("Trapper", "trapper", 0.16),
}


def configure_utf8_stdio() -> None:
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            try:
                stream.reconfigure(encoding="utf-8", errors="replace")
            except Exception:
                pass


def repo_root() -> Path:
    return Path(__file__).resolve().parent.parent


def resolve_arena_cmd(arena_override: Optional[str], root: Path) -> List[str]:
    if arena_override:
        p = Path(arena_override)
        if not p.is_absolute():
            p = (root / p).resolve()
        if not p.exists():
            raise FileNotFoundError(f"Arena binary not found: {p}")
        return [str(p)]
    exe_names = ("tank_arena.exe", "tank_arena") if os.name == "nt" else ("tank_arena", "tank_arena.exe")
    for name in exe_names:
        cand = root / "bin" / name
        if cand.is_file():
            return [str(cand)]
    for profile in ("release", "debug"):
        for name in exe_names:
            cand = root / "target" / profile / name
            if cand.is_file():
                return [str(cand)]
    return ["cargo", "run", "--release", "-p", "tank_arena", "--"]


def normalize_bot_spec(raw: str) -> str:
    s = raw.strip()
    if s.lower() in ("laika", "master", "master4399", "sniper", "rusher", "trapper", "dummy") or s.lower().startswith("cmd:"):
        return s
    return f"cmd:{s}"


@dataclass
class LegOutcome:
    opp_key: str
    opp_name: str
    seed: int
    cand_slot: int
    ok: bool
    error: Optional[str] = None
    won: bool = False
    lost: bool = False
    draw: bool = False
    kills: int = 0
    deaths: int = 0
    suicides: int = 0
    timeouts: int = 0
    crates_picked: int = 0
    avg_latency_ms: float = 0.0
    max_latency_ms: float = 0.0
    total_ticks: int = 0
    weapon_kills: Dict[str, int] = field(default_factory=dict)
    cand_deaths: List[Dict[str, Any]] = field(default_factory=list)
    replay_bytes: Optional[bytes] = None


def run_single_leg(
    arena_cmd: List[str],
    root: Path,
    cand_spec: str,
    cand_name: str,
    opp_key: str,
    opp_name: str,
    opp_spec: str,
    seed: int,
    cand_slot: int,
    max_ticks: int,
    timeout_ms: int,
    crate_max: int,
    brawl_shield: bool,
    maze: Optional[str],
    capture_replay: bool,
) -> LegOutcome:
    with tempfile.TemporaryDirectory(prefix="tt_gauntlet_") as tmpdir:
        tmp = Path(tmpdir)
        tele_path = tmp / "telemetry.json"
        replay_path = tmp / "round.ttrep" if capture_replay else None

        if cand_slot == 0:
            bots = [(cand_spec, cand_name), (opp_spec, opp_name)]
            opp_slot = 1
        else:
            bots = [(opp_spec, opp_name), (cand_spec, cand_name)]
            opp_slot = 0

        cmd = [*arena_cmd]
        for b_spec, b_name in bots:
            cmd.extend(["--bot", b_spec, "--name", b_name])
        cmd.extend([
            "--seed", str(seed),
            "--rounds", "1",
            "--max-ticks", str(max_ticks),
            "--crate-max", str(crate_max),
            "--timeout-ms", str(timeout_ms),
            "--telemetry", str(tele_path),
            "--json",
        ])
        if brawl_shield:
            cmd.extend([
                "--brawl-shield",
                "--start-equip", "0:shield",
                "--start-equip", "1:shield",
                "--spawn-crate-at-start",
            ])
        if maze:
            cmd.extend(["--maze", maze])
        if replay_path is not None:
            cmd.extend(["--replay", str(replay_path)])

        try:
            proc = subprocess.run(
                cmd,
                cwd=str(root),
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=max(60, int(max_ticks * max(timeout_ms, 50) / 1000.0) + 30),
            )
        except Exception as exc:
            return LegOutcome(opp_key=opp_key, opp_name=opp_name, seed=seed, cand_slot=cand_slot, ok=False, error=str(exc))

        if proc.returncode != 0 or not tele_path.is_file():
            err = (proc.stderr or proc.stdout or f"exit {proc.returncode}").strip()[:300]
            return LegOutcome(opp_key=opp_key, opp_name=opp_name, seed=seed, cand_slot=cand_slot, ok=False, error=err)

        try:
            tele = json.loads(tele_path.read_text(encoding="utf-8"))
        except Exception as exc:
            return LegOutcome(opp_key=opp_key, opp_name=opp_name, seed=seed, cand_slot=cand_slot, ok=False, error=str(exc))

        scores = tele.get("scores", [0, 0])
        cand_score = int(scores[cand_slot]) if cand_slot < len(scores) else 0
        opp_score = int(scores[opp_slot]) if opp_slot < len(scores) else 0

        per_slot = tele.get("per_slot", [])
        slot_info = next((s for s in per_slot if s.get("slot") == cand_slot), {})

        cand_deaths: List[Dict[str, Any]] = []
        for dc in tele.get("pre_death_2s", []):
            if dc.get("victim") == cand_slot:
                cand_deaths.append({
                    "opp": opp_name,
                    "seed": seed,
                    "cand_slot": cand_slot,
                    "tick": dc.get("tick"),
                    "weapon": dc.get("weapon"),
                    "suicide": dc.get("killer") == cand_slot,
                    "last_thoughts": dc.get("last_thoughts", []),
                    "tanks_summary": dc.get("tanks_summary", []),
                    "keyframes": dc.get("keyframes", [])[-3:],
                })

        replay_bytes = None
        if replay_path is not None and replay_path.is_file() and cand_score < opp_score:
            replay_bytes = replay_path.read_bytes()

        return LegOutcome(
            opp_key=opp_key,
            opp_name=opp_name,
            seed=seed,
            cand_slot=cand_slot,
            ok=True,
            won=cand_score > opp_score,
            lost=cand_score < opp_score,
            draw=cand_score == opp_score,
            kills=int(slot_info.get("kills", 0)),
            deaths=int(slot_info.get("deaths", 0)),
            suicides=int(slot_info.get("suicides", 0)),
            timeouts=int(slot_info.get("timeouts", 0)),
            crates_picked=int(slot_info.get("crates_picked", 0)),
            avg_latency_ms=float(slot_info.get("avg_latency_ms", 0.0)),
            max_latency_ms=float(slot_info.get("max_latency_ms", 0.0)),
            total_ticks=int(tele.get("total_ticks", 0)),
            weapon_kills={k: int(v) for k, v in (slot_info.get("weapon_kills") or {}).items()},
            cand_deaths=cand_deaths,
            replay_bytes=replay_bytes,
        )


def main() -> int:
    configure_utf8_stdio()
    parser = argparse.ArgumentParser(
        description="Parallel 5-Bot Mirrored Gauntlet Evaluator for Tank Trouble (Pure-4399) Bot Self-Iteration"
    )
    parser.add_argument("--bot", required=True, help="Candidate bot command (e.g. 'python templates/python/starter_bot.py' or 'templates/rust/target/release/my_4399_bot.exe')")
    parser.add_argument("--name", default="Candidate", help="Display name for candidate bot")
    parser.add_argument("--opponents", default="laika,master,sniper,rusher,trapper", help="Comma-separated subset of: laika,master,sniper,rusher,trapper")
    parser.add_argument("--seeds", type=int, default=6, help="Seeds per opponent (each seed runs 2 mirrored legs P0+P1; default 6 = 12 rounds/bot)")
    parser.add_argument("--seed-start", type=int, default=4399, help="Base seed (default: 4399)")
    parser.add_argument("--max-ticks", type=int, default=1500, help="Max ticks per round at 25Hz (default: 1500)")
    parser.add_argument("--timeout-ms", type=int, default=80, help="Per-tick bot timeout in ms (default: 80)")
    parser.add_argument("--crate-max", type=int, default=3, help="Max crates on field (default: 3)")
    parser.add_argument("--brawl-shield", action="store_true", help="Evaluate in Brawl Shield mode (both start with 2-hit omnidirectional Shield)")
    parser.add_argument("--maze", default=None, help="Optional fixed maze WxH, e.g. 7x5 or 10x7")
    parser.add_argument("--workers", type=int, default=min(4, max(1, os.cpu_count() or 2)), help="Parallel worker threads")
    parser.add_argument("--arena", default=None, help="Optional override path to tank_arena binary")
    parser.add_argument("--json-out", default=None, help="Write full machine-readable JSON report to this path")
    parser.add_argument("--save-worst-replay", default=None, help="Save candidate's fastest/worst loss .ttrep replay to this path")
    args = parser.parse_args()

    root = repo_root()
    arena_cmd = resolve_arena_cmd(args.arena, root)
    cand_spec = normalize_bot_spec(args.bot)

    opp_keys = [k.strip().lower() for k in args.opponents.split(",") if k.strip()]
    for k in opp_keys:
        if k not in BENCHMARK_BOTS:
            print(f"error: unknown opponent `{k}` (valid: {', '.join(BENCHMARK_BOTS.keys())})", file=sys.stderr)
            return 2

    jobs: List[Tuple[str, str, str, int, int]] = []
    for opp_key in opp_keys:
        opp_name, opp_spec, _ = BENCHMARK_BOTS[opp_key]
        for s_idx in range(args.seeds):
            seed = args.seed_start + s_idx * 17
            jobs.append((opp_key, opp_name, opp_spec, seed, 0))
            jobs.append((opp_key, opp_name, opp_spec, seed, 1))

    mode_label = "Brawl Shield 1v1" if args.brawl_shield else "Classic 4399 1v1"
    print(f"=== Pure-4399 5-Bot Gauntlet [{mode_label}] ===")
    print(f"Candidate : {args.name} ({cand_spec})")
    print(f"Arena     : {' '.join(arena_cmd)}")
    print(f"Matches   : {len(opp_keys)} opponents x {args.seeds} mirrored seeds = {len(jobs)} rounds (workers={args.workers})")

    t0 = time.perf_counter()
    outcomes: List[LegOutcome] = []
    capture_replay = bool(args.save_worst_replay)
    with concurrent.futures.ThreadPoolExecutor(max_workers=max(1, args.workers)) as pool:
        futs = [
            pool.submit(
                run_single_leg,
                arena_cmd,
                root,
                cand_spec,
                args.name,
                opp_key,
                opp_name,
                opp_spec,
                seed,
                slot,
                args.max_ticks,
                args.timeout_ms,
                args.crate_max,
                args.brawl_shield,
                args.maze,
                capture_replay,
            )
            for (opp_key, opp_name, opp_spec, seed, slot) in jobs
        ]
        for fut in concurrent.futures.as_completed(futs):
            outcomes.append(fut.result())

    elapsed = time.perf_counter() - t0

    # Aggregate per opponent
    per_opp_summary: Dict[str, Any] = {}
    fatal_weapons: Counter[str] = Counter()
    all_deaths: List[Dict[str, Any]] = []
    worst_loss: Optional[LegOutcome] = None

    total_w = total_l = total_d = total_suicides = total_timeouts = total_errors = 0
    lat_sum = 0.0
    lat_n = 0
    lat_max = 0.0
    weighted_score_num = 0.0
    weighted_score_den = 0.0

    print("\nOpponent     | W-L-D    | WinRate | Score% | Suic | TO  | AvgMs | MaxMs | WeaponKills")
    print("-" * 92)

    for opp_key in opp_keys:
        opp_name, _, weight = BENCHMARK_BOTS[opp_key]
        rows = [o for o in outcomes if o.opp_key == opp_key]
        ok_rows = [o for o in rows if o.ok]
        errs = len(rows) - len(ok_rows)
        w = sum(1 for o in ok_rows if o.won)
        l = sum(1 for o in ok_rows if o.lost)
        d = sum(1 for o in ok_rows if o.draw)
        suic = sum(o.suicides for o in ok_rows)
        to = sum(o.timeouts for o in ok_rows)
        n = max(1, len(ok_rows))
        wr = 100.0 * w / n
        pts_pct = 100.0 * (w + 0.5 * d) / n
        avg_ms = sum(o.avg_latency_ms for o in ok_rows) / n
        max_ms = max((o.max_latency_ms for o in ok_rows), default=0.0)
        wk: Counter[str] = Counter()
        for o in ok_rows:
            wk.update(o.weapon_kills)
            for dc in o.cand_deaths:
                all_deaths.append(dc)
                fatal_weapons["SUICIDE:" + str(dc.get("weapon")) if dc.get("suicide") else str(dc.get("weapon"))] += 1
            if o.lost and o.replay_bytes:
                if worst_loss is None or o.total_ticks < worst_loss.total_ticks:
                    worst_loss = o

        wk_str = ", ".join(f"{k}:{v}" for k, v in wk.most_common(4)) or "-"
        print(f"{opp_name:<12} | {w:2d}-{l:2d}-{d:2d} | {wr:6.1f}% | {pts_pct:5.1f}% | {suic:4d} | {to:3d} | {avg_ms:5.2f} | {max_ms:5.2f} | {wk_str}")

        total_w += w
        total_l += l
        total_d += d
        total_suicides += suic
        total_timeouts += to
        total_errors += errs
        lat_sum += sum(o.avg_latency_ms for o in ok_rows)
        lat_n += len(ok_rows)
        lat_max = max(lat_max, max_ms)
        weighted_score_num += pts_pct * weight
        weighted_score_den += weight

        per_opp_summary[opp_key] = {
            "name": opp_name,
            "wins": w,
            "losses": l,
            "draws": d,
            "errors": errs,
            "win_rate_pct": round(wr, 2),
            "points_pct": round(pts_pct, 2),
            "suicides": suic,
            "timeouts": to,
            "avg_latency_ms": round(avg_ms, 3),
            "max_latency_ms": round(max_ms, 3),
            "weapon_kills": dict(wk),
        }

    total_games = max(1, total_w + total_l + total_d)
    overall_wr = 100.0 * total_w / total_games
    overall_pts = 100.0 * (total_w + 0.5 * total_d) / total_games
    weighted_pts = weighted_score_num / max(1e-9, weighted_score_den)
    # Composite fitness penalizes suicides and timeouts slightly so bots stay clean & fast
    suicide_penalty = min(10.0, (total_suicides / total_games) * 20.0)
    timeout_penalty = min(10.0, (total_timeouts / total_games) * 10.0)
    composite_score = max(0.0, round(weighted_pts - suicide_penalty - timeout_penalty, 2))
    overall_avg_ms = lat_sum / max(1, lat_n)

    print("-" * 92)
    print(
        f"OVERALL      | {total_w:2d}-{total_l:2d}-{total_d:2d} | {overall_wr:6.1f}% | {overall_pts:5.1f}% | "
        f"{total_suicides:4d} | {total_timeouts:3d} | {overall_avg_ms:5.2f} | {lat_max:5.2f} | "
        f"Composite={composite_score:.2f}/100 ({elapsed:.1f}s)"
    )

    if fatal_weapons:
        top_causes = ", ".join(f"{k}({v})" for k, v in fatal_weapons.most_common(6))
        print(f"Death Autopsy: {top_causes}")
    if total_errors > 0:
        first_err = next((o.error for o in outcomes if not o.ok), "unknown")
        print(f"WARNING: {total_errors} rounds failed (first error: {first_err})")

    saved_replay_str = None
    if args.save_worst_replay and worst_loss and worst_loss.replay_bytes:
        rp = Path(args.save_worst_replay)
        rp.parent.mkdir(parents=True, exist_ok=True)
        rp.write_bytes(worst_loss.replay_bytes)
        saved_replay_str = str(rp)
        print(f"Worst-Loss Replay: {saved_replay_str} (vs {worst_loss.opp_name}, seed={worst_loss.seed}, ticks={worst_loss.total_ticks})")

    report = {
        "candidate": args.name,
        "bot_spec": cand_spec,
        "mode": "brawl_shield" if args.brawl_shield else "classic",
        "seeds_per_opponent": args.seeds,
        "elapsed_s": round(elapsed, 2),
        "overall": {
            "wins": total_w,
            "losses": total_l,
            "draws": total_d,
            "errors": total_errors,
            "win_rate_pct": round(overall_wr, 2),
            "points_pct": round(overall_pts, 2),
            "weighted_points_pct": round(weighted_pts, 2),
            "composite_score": composite_score,
            "suicides": total_suicides,
            "timeouts": total_timeouts,
            "avg_latency_ms": round(overall_avg_ms, 3),
            "max_latency_ms": round(lat_max, 3),
        },
        "per_opponent": per_opp_summary,
        "death_autopsy": {
            "fatal_weapon_counts": dict(fatal_weapons.most_common()),
            "sample_deaths": all_deaths[:8],
            "worst_loss_replay": saved_replay_str,
        },
    }

    if args.json_out:
        out_p = Path(args.json_out)
        out_p.parent.mkdir(parents=True, exist_ok=True)
        out_p.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
        print(f"JSON Report  : {out_p}")

    return 0 if total_errors == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
