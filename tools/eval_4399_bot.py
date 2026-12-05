#!/usr/bin/env python3
"""Mirrored Multi-Seed Benchmark Evaluator for Tank Trouble (Pure-4399) bots.

Evaluates a candidate bot against built-in `Laika` (or another bot spec) across
fair mirrored matchups: every seed is played twice with slot 0 and slot 1
swapped so spawn/maze asymmetry cancels out 100%.

Zero external dependencies (Python 3.9+ stdlib only).
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Dict, List, Optional, Sequence


def configure_utf8_stdio() -> None:
    """Ensure clean UTF-8 output on Windows PowerShell / cmd consoles."""
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            try:
                stream.reconfigure(encoding="utf-8", errors="replace")
            except Exception:
                pass


# ---------------------------------------------------------------------------
# Data models
# ---------------------------------------------------------------------------

@dataclass
class LegResult:
    seed: int
    candidate_slot: int  # 0 or 1
    ok: bool
    error: Optional[str] = None
    won: bool = False
    lost: bool = False
    draw: bool = False
    kills: int = 0
    deaths: int = 0
    suicides: int = 0
    shots_fired: int = 0
    opp_shots_fired: int = 0
    weapon_shots: Dict[str, int] = field(default_factory=dict)
    weapon_kills: Dict[str, int] = field(default_factory=dict)
    crates_picked: int = 0
    timeouts: int = 0
    avg_latency_ms: float = 0.0
    max_latency_ms: float = 0.0
    total_ticks: int = 0
    excitement_score: float = 0.0
    elapsed_s: float = 0.0


# ---------------------------------------------------------------------------
# Arena resolution & execution helpers
# ---------------------------------------------------------------------------

def repo_root() -> Path:
    return Path(__file__).resolve().parent.parent


def resolve_arena_cmd(arena_override: Optional[str], root: Path) -> List[str]:
    """Auto-detect `tank_arena` binary or fall back to `cargo run`."""
    if arena_override:
        p = Path(arena_override)
        if not p.is_absolute():
            cwd_candidate = (Path.cwd() / p).resolve()
            root_candidate = (root / p).resolve()
            p = cwd_candidate if cwd_candidate.exists() else root_candidate
        if not p.exists():
            raise FileNotFoundError(f"Specified --arena path does not exist: {p}")
        return [str(p)]

    exe_names = ("tank_arena.exe", "tank_arena") if os.name == "nt" else ("tank_arena", "tank_arena.exe")
    for exe_name in exe_names:
        candidate = root / "bin" / exe_name
        if candidate.is_file():
            return [str(candidate)]
    for profile in ("release", "debug"):
        for exe_name in exe_names:
            candidate = root / "target" / profile / exe_name
            if candidate.is_file():
                return [str(candidate)]

    return ["cargo", "run", "--release", "-p", "tank_arena", "--"]


def derive_bot_name(bot_spec: str, fallback: str) -> str:
    if bot_spec.startswith("cmd:"):
        tokens = bot_spec[4:].strip().split()
        for tok in reversed(tokens):
            if not tok.startswith("-"):
                stem = Path(tok.strip("\"'")).stem
                if stem:
                    return stem
        return fallback
    return bot_spec.capitalize()


def extract_last_json_object(text: str) -> Optional[Dict[str, Any]]:
    """Best-effort extraction of a JSON object from stdout (handles cargo logs)."""
    text = text.strip()
    if not text:
        return None
    try:
        parsed = json.loads(text)
        if isinstance(parsed, dict):
            return parsed
    except json.JSONDecodeError:
        pass

    end = text.rfind("}")
    while end != -1:
        start = text.rfind("{", 0, end)
        while start != -1:
            snippet = text[start : end + 1]
            try:
                parsed = json.loads(snippet)
                if isinstance(parsed, dict) and ("per_slot" in parsed or "scores" in parsed):
                    return parsed
            except json.JSONDecodeError:
                pass
            start = text.rfind("{", 0, start)
        end = text.rfind("}", 0, end)
    return None


def find_slot_telemetry(telemetry: Dict[str, Any], slot: int) -> Dict[str, Any]:
    per_slot = telemetry.get("per_slot")
    if isinstance(per_slot, list):
        for entry in per_slot:
            if isinstance(entry, dict) and entry.get("slot") == slot:
                return entry
        if 0 <= slot < len(per_slot) and isinstance(per_slot[slot], dict):
            return per_slot[slot]
    return {}


def compute_excitement_score(res: LegResult) -> float:
    """Rank winning rounds to pick the most exciting replay."""
    if not res.ok or not res.won:
        return -1e9
    score = 0.0
    if res.suicides == 0:
        score += 20.0
    else:
        score -= 50.0 * res.suicides

    special_kills = sum(
        count for weapon, count in res.weapon_kills.items()
        if weapon.lower() not in ("bullet", "normal", "standard")
    )
    score += 40.0 * special_kills
    score += 15.0 * min(res.crates_picked, 4)
    score += 2.0 * min(res.shots_fired, 15)
    if res.opp_shots_fired > 0:
        score += 20.0
    if 120 <= res.total_ticks <= 900:
        score += 15.0
    elif 0 < res.total_ticks < 120:
        score += 5.0
    score -= 20.0 * res.timeouts
    return round(score, 2)


def run_mirrored_leg(
    arena_override: Optional[str],
    root: Path,
    candidate_spec: str,
    candidate_name: str,
    opponent_spec: str,
    opponent_name: str,
    seed: int,
    candidate_slot: int,
    max_ticks: int,
    timeout_ms: int,
    crate_max: int,
    maze: Optional[str],
    replay_out: Optional[Path],
) -> LegResult:
    t0 = time.perf_counter()
    try:
        arena_cmd = resolve_arena_cmd(arena_override, root)
    except Exception as exc:
        return LegResult(seed=seed, candidate_slot=candidate_slot, ok=False, error=str(exc))

    with tempfile.TemporaryDirectory(prefix="tt_eval_") as tmpdir:
        tmp_path = Path(tmpdir)
        telemetry_path = tmp_path / "telemetry.json"

        if candidate_slot == 0:
            bots = [(candidate_spec, candidate_name), (opponent_spec, opponent_name)]
            opp_slot = 1
        else:
            bots = [(opponent_spec, opponent_name), (candidate_spec, candidate_name)]
            opp_slot = 0

        cmd: List[str] = [*arena_cmd]
        for b_spec, b_name in bots:
            cmd.extend(["--bot", b_spec, "--name", b_name])

        cmd.extend(
            [
                "--seed", str(seed),
                "--rounds", "1",
                "--max-ticks", str(max_ticks),
                "--crate-max", str(crate_max),
                "--timeout-ms", str(timeout_ms),
                "--telemetry", str(telemetry_path),
                "--json",
            ]
        )
        if maze:
            cmd.extend(["--maze", maze])
        if replay_out is not None:
            cmd.extend(["--replay", str(replay_out)])

        is_cargo = bool(arena_cmd and Path(arena_cmd[0]).stem.lower() == "cargo")
        proc_timeout_s = 300 if is_cargo else max(45, int(max_ticks * max(timeout_ms, 50) / 1000.0) + 30)

        try:
            proc = subprocess.run(
                cmd,
                cwd=str(root),
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=proc_timeout_s,
            )
        except subprocess.TimeoutExpired:
            return LegResult(
                seed=seed,
                candidate_slot=candidate_slot,
                ok=False,
                error=f"tank_arena process timed out after {proc_timeout_s}s",
                elapsed_s=time.perf_counter() - t0,
            )
        except OSError as exc:
            return LegResult(
                seed=seed,
                candidate_slot=candidate_slot,
                ok=False,
                error=f"failed to launch tank_arena: {exc}",
                elapsed_s=time.perf_counter() - t0,
            )

        elapsed_s = time.perf_counter() - t0
        if proc.returncode != 0:
            err_tail = (proc.stderr or proc.stdout or "").strip().splitlines()
            short_err = err_tail[-1] if err_tail else f"exit code {proc.returncode}"
            return LegResult(
                seed=seed,
                candidate_slot=candidate_slot,
                ok=False,
                error=f"tank_arena exited {proc.returncode}: {short_err}",
                elapsed_s=elapsed_s,
            )

        telemetry: Optional[Dict[str, Any]] = None
        if telemetry_path.is_file() and telemetry_path.stat().st_size > 0:
            try:
                telemetry = json.loads(telemetry_path.read_text(encoding="utf-8"))
            except json.JSONDecodeError as exc:
                return LegResult(
                    seed=seed,
                    candidate_slot=candidate_slot,
                    ok=False,
                    error=f"invalid telemetry JSON: {exc}",
                    elapsed_s=elapsed_s,
                )
        if telemetry is None:
            telemetry = extract_last_json_object(proc.stdout)
        if telemetry is None:
            return LegResult(
                seed=seed,
                candidate_slot=candidate_slot,
                ok=False,
                error="tank_arena produced neither telemetry file nor JSON stdout",
                elapsed_s=elapsed_s,
            )

        cand_slot_data = find_slot_telemetry(telemetry, candidate_slot)
        opp_slot_data = find_slot_telemetry(telemetry, opp_slot)
        scores = telemetry.get("scores") or [0, 0]
        draws = int(telemetry.get("draws", 0))

        cand_score = int(scores[candidate_slot]) if len(scores) > candidate_slot else int(cand_slot_data.get("wins", 0))
        opp_score = int(scores[opp_slot]) if len(scores) > opp_slot else int(opp_slot_data.get("wins", 0))

        won = cand_score > opp_score and cand_score > 0
        lost = opp_score > cand_score and opp_score > 0
        draw = (not won and not lost) or (draws > 0 and cand_score == opp_score)

        raw_wshots = cand_slot_data.get("weapon_shots") or {}
        raw_wkills = cand_slot_data.get("weapon_kills") or {}
        wshots = {str(k): int(v) for k, v in raw_wshots.items()} if isinstance(raw_wshots, dict) else {}
        wkills = {str(k): int(v) for k, v in raw_wkills.items()} if isinstance(raw_wkills, dict) else {}

        res = LegResult(
            seed=seed,
            candidate_slot=candidate_slot,
            ok=True,
            won=won,
            lost=lost,
            draw=draw,
            kills=int(cand_slot_data.get("kills", 0)),
            deaths=int(cand_slot_data.get("deaths", 0)),
            suicides=int(cand_slot_data.get("suicides", 0)),
            shots_fired=int(cand_slot_data.get("shots_fired", 0)),
            opp_shots_fired=int(opp_slot_data.get("shots_fired", 0)),
            weapon_shots=wshots,
            weapon_kills=wkills,
            crates_picked=int(cand_slot_data.get("crates_picked", 0)),
            timeouts=int(cand_slot_data.get("timeouts", 0)),
            avg_latency_ms=float(cand_slot_data.get("avg_latency_ms", 0.0)),
            max_latency_ms=float(cand_slot_data.get("max_latency_ms", 0.0)),
            total_ticks=int(telemetry.get("total_ticks", 0)),
            elapsed_s=elapsed_s,
        )
        res.excitement_score = compute_excitement_score(res)
        return res


# ---------------------------------------------------------------------------
# Aggregation & Reporting
# ---------------------------------------------------------------------------

def outcome_char(res: LegResult) -> str:
    if not res.ok:
        return "ERR"
    if res.won:
        return "WIN"
    if res.lost:
        return "LOSS"
    return "DRAW"


def aggregate_stats(
    legs: List[LegResult],
    pass_win_rate: float,
) -> Dict[str, Any]:
    total = len(legs)
    ok_legs = [r for r in legs if r.ok]
    errors = total - len(ok_legs)

    wins = sum(1 for r in ok_legs if r.won)
    losses = sum(1 for r in ok_legs if r.lost)
    draws = sum(1 for r in ok_legs if r.draw)

    s0_legs = [r for r in ok_legs if r.candidate_slot == 0]
    s1_legs = [r for r in ok_legs if r.candidate_slot == 1]
    s0_wins = sum(1 for r in s0_legs if r.won)
    s1_wins = sum(1 for r in s1_legs if r.won)

    win_rate = (100.0 * wins / total) if total > 0 else 0.0
    s0_win_rate = (100.0 * s0_wins / len(s0_legs)) if s0_legs else 0.0
    s1_win_rate = (100.0 * s1_wins / len(s1_legs)) if s1_legs else 0.0

    kills = sum(r.kills for r in ok_legs)
    deaths = sum(r.deaths for r in ok_legs)
    suicides = sum(r.suicides for r in ok_legs)
    shots_fired = sum(r.shots_fired for r in ok_legs)
    crates_picked = sum(r.crates_picked for r in ok_legs)
    timeouts = sum(r.timeouts for r in ok_legs)

    avg_lat = (sum(r.avg_latency_ms for r in ok_legs) / len(ok_legs)) if ok_legs else 0.0
    max_lat = max((r.max_latency_ms for r in ok_legs), default=0.0)
    avg_ticks = (sum(r.total_ticks for r in ok_legs) / len(ok_legs)) if ok_legs else 0.0

    weapon_kills: Dict[str, int] = {}
    weapon_shots: Dict[str, int] = {}
    for r in ok_legs:
        for k, v in r.weapon_kills.items():
            weapon_kills[k] = weapon_kills.get(k, 0) + v
        for k, v in r.weapon_shots.items():
            weapon_shots[k] = weapon_shots.get(k, 0) + v

    weapon_kills_sorted = dict(sorted(weapon_kills.items(), key=lambda kv: (-kv[1], kv[0])))
    weapon_shots_sorted = dict(sorted(weapon_shots.items(), key=lambda kv: (-kv[1], kv[0])))

    passed = (errors == 0) and (timeouts == 0) and (win_rate >= pass_win_rate)
    if errors > 0:
        badge = "FAIL (EXECUTION ERROR)"
    elif timeouts > 0 and win_rate >= pass_win_rate:
        badge = "FAIL (TIMEOUTS)"
    elif passed:
        badge = "PASS"
    else:
        badge = "FAIL"

    return {
        "total_rounds": total,
        "completed_rounds": len(ok_legs),
        "errors": errors,
        "wins": wins,
        "losses": losses,
        "draws": draws,
        "win_rate_pct": round(win_rate, 2),
        "side0_wins": s0_wins,
        "side0_rounds": len(s0_legs),
        "side0_win_rate_pct": round(s0_win_rate, 2),
        "side1_wins": s1_wins,
        "side1_rounds": len(s1_legs),
        "side1_win_rate_pct": round(s1_win_rate, 2),
        "kills": kills,
        "deaths": deaths,
        "suicides": suicides,
        "kd_ratio": round(kills / deaths, 2) if deaths > 0 else float(kills),
        "shots_fired": shots_fired,
        "crates_picked": crates_picked,
        "timeouts": timeouts,
        "avg_latency_ms": round(avg_lat, 2),
        "max_latency_ms": round(max_lat, 2),
        "avg_round_ticks": round(avg_ticks, 1),
        "weapon_kills": weapon_kills_sorted,
        "weapon_shots": weapon_shots_sorted,
        "pass_threshold_pct": pass_win_rate,
        "passed": passed,
        "badge": badge,
    }


def print_summary(
    candidate_name: str,
    candidate_spec: str,
    opponent_name: str,
    opponent_spec: str,
    arena_label: str,
    seeds: int,
    base_seed: int,
    max_ticks: int,
    timeout_ms: int,
    crate_max: int,
    maze: Optional[str],
    legs: List[LegResult],
    stats: Dict[str, Any],
    best_replay_saved: Optional[Path],
    best_replay_leg: Optional[LegResult],
    elapsed_total_s: float,
) -> None:
    sep = "=" * 88
    thin = "-" * 88
    print()
    print(sep)
    print(f"  MIRRORED 4399 BENCHMARK  |  {candidate_name} vs {opponent_name}")
    print(f"  Candidate : {candidate_spec}")
    print(f"  Opponent  : {opponent_spec}")
    print(f"  Arena     : {arena_label}")
    maze_str = maze if maze else "default"
    print(
        f"  Config    : {seeds} seeds x 2 sides = {2 * seeds} rounds (base={base_seed}, "
        f"maze={maze_str}, crates={crate_max}, max_ticks={max_ticks}, timeout={timeout_ms}ms)"
    )
    print(sep)
    print(f"  Result    : {stats['wins']}W / {stats['losses']}L / {stats['draws']}D  "
          f"(Win Rate: {stats['win_rate_pct']:.1f}%  |  Side 0: {stats['side0_win_rate_pct']:.1f}%  "
          f"|  Side 1: {stats['side1_win_rate_pct']:.1f}%)")
    print(f"  Combat    : Kills {stats['kills']}  |  Deaths {stats['deaths']}  |  "
          f"Suicides {stats['suicides']}  |  K/D {stats['kd_ratio']:.2f}  |  Crates {stats['crates_picked']}")
    print(f"  Timing    : Avg {stats['avg_latency_ms']:.2f}ms  |  Max {stats['max_latency_ms']:.2f}ms  |  "
          f"Timeouts {stats['timeouts']}  |  Avg Ticks {stats['avg_round_ticks']:.1f}  |  Wall {elapsed_total_s:.1f}s")

    wk: Dict[str, int] = stats["weapon_kills"]
    if wk:
        wk_str = ", ".join(f"{w}: {c}" for w, c in wk.items())
    else:
        wk_str = "(none)"
    print(f"  Wpn Kills : {wk_str}")

    if best_replay_saved is not None and best_replay_leg is not None:
        print(
            f"  Best Win  : seed {best_replay_leg.seed} (slot {best_replay_leg.candidate_slot}, "
            f"score={best_replay_leg.excitement_score:.1f}) -> {best_replay_saved}"
        )

    print(thin)
    print(f"  VERDICT   : [{stats['badge']}]  (threshold >= {stats['pass_threshold_pct']:.1f}% win rate, 0 timeouts)")
    print(sep)

    # Print any execution errors cleanly
    err_legs = [r for r in legs if not r.ok]
    if err_legs:
        print("\nExecution Errors:")
        for r in err_legs:
            print(f"  - seed {r.seed} (slot {r.candidate_slot}): {r.error}")
    print()


# ---------------------------------------------------------------------------
# CLI Entrypoint
# ---------------------------------------------------------------------------

def parse_args(argv: Optional[Sequence[str]] = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        prog="eval_4399_bot.py",
        description=(
            "Mirrored multi-seed benchmark evaluator for Tank Trouble (Pure-4399) bots.\n"
            "Runs each seed twice (candidate in slot 0, then slot 1) to cancel spawn asymmetry."
        ),
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument(
        "--bot",
        required=True,
        help='Candidate bot spec (e.g. "cmd:python bots/master_4399_bot.py" or "laika")',
    )
    parser.add_argument(
        "--bot-name",
        default=None,
        help="Optional display name for candidate bot",
    )
    parser.add_argument(
        "--opponent",
        default="laika",
        help='Opponent bot spec (default: "laika")',
    )
    parser.add_argument(
        "--opponent-name",
        default=None,
        help="Optional display name for opponent bot",
    )
    parser.add_argument(
        "--seeds",
        type=int,
        default=10,
        help="Number of seeds; plays N seeds x 2 mirrored sides = 2N rounds (default: 10)",
    )
    parser.add_argument(
        "--base-seed",
        type=int,
        default=439900,
        help="Starting deterministic seed (default: 439900)",
    )
    parser.add_argument(
        "--max-ticks",
        type=int,
        default=1500,
        help="Maximum ticks per round (default: 1500)",
    )
    parser.add_argument(
        "--timeout-ms",
        type=int,
        default=100,
        help="Per-tick bot timeout in milliseconds (default: 100)",
    )
    parser.add_argument(
        "--crate-max",
        type=int,
        default=3,
        help="Maximum active weapon crates on map (default: 3)",
    )
    parser.add_argument(
        "--maze",
        default=None,
        help="Optional fixed maze size <W>x<H> (e.g. 6x5); omit for arena default",
    )
    parser.add_argument(
        "--arena",
        default=None,
        help="Optional override path to tank_arena executable",
    )
    parser.add_argument(
        "--save-best-replay",
        default=None,
        help="Optional path (.ttrep) to save the most exciting winning round",
    )
    parser.add_argument(
        "--json-out",
        default=None,
        help="Optional path to write structured JSON benchmark report",
    )
    parser.add_argument(
        "--pass-win-rate",
        type=float,
        default=50.0,
        help="Minimum win rate percentage required for [PASS] badge (default: 50.0)",
    )
    return parser.parse_args(argv)


def main(argv: Optional[Sequence[str]] = None) -> int:
    configure_utf8_stdio()
    args = parse_args(argv)

    if args.seeds <= 0:
        print("Error: --seeds must be >= 1", file=sys.stderr)
        return 2

    root = repo_root()
    candidate_name = args.bot_name or derive_bot_name(args.bot, "Candidate")
    opponent_name = args.opponent_name or derive_bot_name(args.opponent, "Opponent")

    save_best_path: Optional[Path] = None
    if args.save_best_replay:
        save_best_path = Path(args.save_best_replay).expanduser().resolve()

    json_out_path: Optional[Path] = None
    if args.json_out:
        json_out_path = Path(args.json_out).expanduser().resolve()

    try:
        initial_arena_cmd = resolve_arena_cmd(args.arena, root)
    except FileNotFoundError as exc:
        print(f"Error: {exc}", file=sys.stderr)
        return 2
    arena_label = " ".join(initial_arena_cmd)

    print(
        f"Evaluating '{candidate_name}' vs '{opponent_name}' across "
        f"{args.seeds} mirrored seeds ({2 * args.seeds} rounds)..."
    )
    print(f"  {'Seed':<8} {'Side0':<6} {'Side1':<6} {'K/D/S':<9} {'Ticks':>6} {'AvgMs':>6}  {'Weapon Kills'}")

    t_start = time.perf_counter()
    legs: List[LegResult] = []
    best_leg: Optional[LegResult] = None
    best_replay_saved: Optional[Path] = None

    with tempfile.TemporaryDirectory(prefix="tt_best_replay_") as best_tmp:
        best_tmp_path = Path(best_tmp)
        staged_best = best_tmp_path / "best_win.ttrep"

        for i in range(args.seeds):
            seed = args.base_seed + i
            pair: List[LegResult] = []
            for slot in (0, 1):
                leg_replay = (best_tmp_path / f"leg_s{seed}_slot{slot}.ttrep") if save_best_path is not None else None
                res = run_mirrored_leg(
                    arena_override=args.arena,
                    root=root,
                    candidate_spec=args.bot,
                    candidate_name=candidate_name,
                    opponent_spec=args.opponent,
                    opponent_name=opponent_name,
                    seed=seed,
                    candidate_slot=slot,
                    max_ticks=args.max_ticks,
                    timeout_ms=args.timeout_ms,
                    crate_max=args.crate_max,
                    maze=args.maze,
                    replay_out=leg_replay,
                )
                legs.append(res)
                pair.append(res)

                if (
                    save_best_path is not None
                    and leg_replay is not None
                    and leg_replay.is_file()
                    and res.ok
                    and res.won
                ):
                    if best_leg is None or res.excitement_score > best_leg.excitement_score:
                        best_leg = res
                        shutil.copy2(leg_replay, staged_best)
                if leg_replay is not None and leg_replay.exists():
                    try:
                        leg_replay.unlink()
                    except OSError:
                        pass

            r0, r1 = pair[0], pair[1]
            pair_k = (r0.kills if r0.ok else 0) + (r1.kills if r1.ok else 0)
            pair_d = (r0.deaths if r0.ok else 0) + (r1.deaths if r1.ok else 0)
            pair_s = (r0.suicides if r0.ok else 0) + (r1.suicides if r1.ok else 0)
            pair_ticks = int(round(((r0.total_ticks if r0.ok else 0) + (r1.total_ticks if r1.ok else 0)) / 2.0))
            ok_pair = [r for r in pair if r.ok]
            pair_ms = (sum(r.avg_latency_ms for r in ok_pair) / len(ok_pair)) if ok_pair else 0.0

            pair_wk: Dict[str, int] = {}
            for r in ok_pair:
                for k, v in r.weapon_kills.items():
                    pair_wk[k] = pair_wk.get(k, 0) + v
            wk_text = ", ".join(f"{k}:{v}" for k, v in sorted(pair_wk.items())) if pair_wk else "-"

            print(
                f"  {seed:<8} {outcome_char(r0):<6} {outcome_char(r1):<6} "
                f"{f'{pair_k}/{pair_d}/{pair_s}':<9} {pair_ticks:>6} {pair_ms:>6.2f}  {wk_text}",
                flush=True,
            )

        if save_best_path is not None and best_leg is not None and staged_best.is_file():
            save_best_path.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(staged_best, save_best_path)
            best_replay_saved = save_best_path

    elapsed_total = time.perf_counter() - t_start
    try:
        final_arena_label = " ".join(resolve_arena_cmd(args.arena, root))
    except FileNotFoundError:
        final_arena_label = arena_label

    stats = aggregate_stats(legs, pass_win_rate=args.pass_win_rate)

    print_summary(
        candidate_name=candidate_name,
        candidate_spec=args.bot,
        opponent_name=opponent_name,
        opponent_spec=args.opponent,
        arena_label=final_arena_label,
        seeds=args.seeds,
        base_seed=args.base_seed,
        max_ticks=args.max_ticks,
        timeout_ms=args.timeout_ms,
        crate_max=args.crate_max,
        maze=args.maze,
        legs=legs,
        stats=stats,
        best_replay_saved=best_replay_saved,
        best_replay_leg=best_leg,
        elapsed_total_s=elapsed_total,
    )

    if save_best_path is not None and best_replay_saved is None:
        print(f"Note: --save-best-replay was requested ({save_best_path}), but candidate won 0 rounds.")

    if json_out_path is not None:
        payload: Dict[str, Any] = {
            "tool": "eval_4399_bot",
            "candidate_spec": args.bot,
            "candidate_name": candidate_name,
            "opponent_spec": args.opponent,
            "opponent_name": opponent_name,
            "arena": final_arena_label,
            "config": {
                "seeds": args.seeds,
                "base_seed": args.base_seed,
                "max_ticks": args.max_ticks,
                "timeout_ms": args.timeout_ms,
                "crate_max": args.crate_max,
                "maze": args.maze,
                "pass_win_rate": args.pass_win_rate,
            },
            "elapsed_s": round(elapsed_total, 3),
            "summary": stats,
            "best_replay": (
                {
                    "path": str(best_replay_saved),
                    "seed": best_leg.seed,
                    "candidate_slot": best_leg.candidate_slot,
                    "excitement_score": best_leg.excitement_score,
                    "weapon_kills": best_leg.weapon_kills,
                    "total_ticks": best_leg.total_ticks,
                }
                if best_replay_saved is not None and best_leg is not None
                else None
            ),
            "rounds": [
                {
                    "seed": r.seed,
                    "candidate_slot": r.candidate_slot,
                    "ok": r.ok,
                    "error": r.error,
                    "outcome": outcome_char(r),
                    "kills": r.kills,
                    "deaths": r.deaths,
                    "suicides": r.suicides,
                    "shots_fired": r.shots_fired,
                    "weapon_shots": r.weapon_shots,
                    "weapon_kills": r.weapon_kills,
                    "crates_picked": r.crates_picked,
                    "timeouts": r.timeouts,
                    "avg_latency_ms": r.avg_latency_ms,
                    "max_latency_ms": r.max_latency_ms,
                    "total_ticks": r.total_ticks,
                    "excitement_score": r.excitement_score,
                    "elapsed_s": round(r.elapsed_s, 3),
                }
                for r in legs
            ],
        }
        json_out_path.parent.mkdir(parents=True, exist_ok=True)
        json_out_path.write_text(json.dumps(payload, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        print(f"JSON benchmark report written to: {json_out_path}")

    return 0 if stats["errors"] == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
