#!/usr/bin/env python3
"""Deterministic per-weapon observations for Tank Trouble bots (stdlib only)."""
from __future__ import annotations

import argparse
import json
import shutil
import sys
import time
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any, Dict, List, Optional, Sequence, Tuple

if str(Path(__file__).resolve().parent) not in sys.path:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
from _common import (
    work_dir,
    classify_round,
    end_warnings,
    compute_proc_timeout,
    configure_utf8_stdio,
    derive_bot_name,
    find_slot_telemetry,
    parse_int_map,
    repo_root,
    resolve_arena_cmd,
    run_arena_telemetry,
)


# ---------------------------------------------------------------------------
# Data models
# ---------------------------------------------------------------------------

WEAPON_KEY_ALIASES: Dict[str, Tuple[str, ...]] = {
    "bullet": ("bullet", "normal", "standard"),
    "laser": ("laser",),
    "frag": ("frag", "frag_bomb", "shrapnel", "frag_shrapnel"),
    "gatling": ("gatling",),
    "homing": ("homing", "homing_missile"),
    "remote": ("remote", "rc_missile", "rc", "remote_missile"),
    "death_ray": ("death_ray", "deathray"),
    "mine": ("mine", "landmine"),
    "el_toro": ("el_toro", "eltoro"),
    "shield": ("shield",),
}


@dataclass(frozen=True)
class DrillCase:
    seed: int
    maze: str
    opponent: str
    max_ticks: int = 600
    crate_max: int = 0
    start_weapons: Tuple[str, ...] = ()
    start_equips: Tuple[str, ...] = ()
    role: str = "attack"  # "attack" | "defend" | "equip"
    fast_include: bool = False


@dataclass(frozen=True)
class DrillSpec:
    key: str
    kind: str  # "weapon" | "mixed" | "equip"
    cases: Tuple[DrillCase, ...]


@dataclass
class CaseResult:
    case: DrillCase
    ok: bool
    error: Optional[str] = None
    status: str = "error"
    faults: List[Dict[str, Any]] = field(default_factory=list)
    end_warnings: List[Dict[str, Any]] = field(default_factory=list)
    thinking_budget: Optional[Dict[str, Any]] = None
    won: bool = False
    lost: bool = False
    draw: bool = False
    kills: int = 0
    deaths: int = 0
    suicides: int = 0
    shots_fired: int = 0
    target_shots: int = 0
    target_kills: int = 0
    weapon_shots: Dict[str, int] = field(default_factory=dict)
    weapon_kills: Dict[str, int] = field(default_factory=dict)
    crates_picked: int = 0
    timeouts: int = 0
    avg_latency_ms: float = 0.0
    max_latency_ms: float = 0.0
    total_ticks: int = 0
    replay_path: Optional[str] = None
    elapsed_s: float = 0.0


DRILL_SPECS: Tuple[DrillSpec, ...] = (
    DrillSpec(
        key="bullet",
        kind="weapon",
        cases=(
            DrillCase(seed=439901, maze="5x5", opponent="laika", max_ticks=600, crate_max=0, role="attack", fast_include=True),
            DrillCase(seed=439902, maze="6x5", opponent="laika", max_ticks=600, crate_max=0, role="attack", fast_include=True),
            DrillCase(seed=439903, maze="6x5", opponent="laika", max_ticks=600, crate_max=0, role="attack", fast_include=False),
            DrillCase(seed=439904, maze="5x5", opponent="laika", max_ticks=600, crate_max=0, role="attack", fast_include=False),
        ),
    ),
    DrillSpec(
        key="laser",
        kind="weapon",
        cases=(
            DrillCase(seed=439911, maze="5x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:laser",), role="attack", fast_include=True),
            DrillCase(seed=439912, maze="6x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:laser",), role="attack", fast_include=True),
            DrillCase(seed=439913, maze="6x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:laser",), role="attack", fast_include=False),
            DrillCase(seed=439914, maze="5x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:laser",), role="attack", fast_include=False),
        ),
    ),
    DrillSpec(
        key="frag",
        kind="weapon",
        cases=(
            DrillCase(seed=439921, maze="5x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:frag",), role="attack", fast_include=True),
            DrillCase(seed=439922, maze="6x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:frag",), role="attack", fast_include=True),
            DrillCase(seed=439923, maze="6x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:frag",), role="attack", fast_include=False),
            DrillCase(seed=439924, maze="5x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:frag",), role="attack", fast_include=False),
        ),
    ),
    DrillSpec(
        key="gatling",
        kind="weapon",
        cases=(
            DrillCase(seed=439931, maze="5x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:gatling",), role="attack", fast_include=True),
            DrillCase(seed=439932, maze="6x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:gatling",), role="attack", fast_include=True),
            DrillCase(seed=439933, maze="6x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:gatling",), role="attack", fast_include=False),
            DrillCase(seed=439934, maze="5x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:gatling",), role="attack", fast_include=False),
        ),
    ),
    DrillSpec(
        key="homing",
        kind="mixed",
        cases=(
            DrillCase(seed=439941, maze="6x5", opponent="laika", max_ticks=750, crate_max=0, start_weapons=("0:homing",), role="attack", fast_include=True),
            DrillCase(seed=439942, maze="6x5", opponent="laika", max_ticks=750, crate_max=0, start_weapons=("1:homing",), role="defend", fast_include=True),
            DrillCase(seed=439943, maze="5x5", opponent="laika", max_ticks=750, crate_max=0, start_weapons=("0:homing",), role="attack", fast_include=False),
            DrillCase(seed=439944, maze="5x5", opponent="laika", max_ticks=750, crate_max=0, start_weapons=("1:homing",), role="defend", fast_include=False),
        ),
    ),
    DrillSpec(
        key="remote",
        kind="weapon",
        cases=(
            DrillCase(seed=439951, maze="5x5", opponent="laika", max_ticks=750, crate_max=0, start_weapons=("0:remote",), role="attack", fast_include=True),
            DrillCase(seed=439952, maze="6x5", opponent="laika", max_ticks=750, crate_max=0, start_weapons=("0:remote",), role="attack", fast_include=True),
            DrillCase(seed=439953, maze="6x5", opponent="laika", max_ticks=750, crate_max=0, start_weapons=("0:remote",), role="attack", fast_include=False),
            DrillCase(seed=439954, maze="5x5", opponent="laika", max_ticks=750, crate_max=0, start_weapons=("0:remote",), role="attack", fast_include=False),
        ),
    ),
    DrillSpec(
        key="death_ray",
        kind="weapon",
        cases=(
            DrillCase(seed=439961, maze="5x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:death_ray",), role="attack", fast_include=True),
            DrillCase(seed=439962, maze="6x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:death_ray",), role="attack", fast_include=True),
            DrillCase(seed=439963, maze="6x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:death_ray",), role="attack", fast_include=False),
            DrillCase(seed=439964, maze="5x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:death_ray",), role="attack", fast_include=False),
        ),
    ),
    DrillSpec(
        key="mine",
        kind="mixed",
        cases=(
            DrillCase(seed=439971, maze="5x5", opponent="laika", max_ticks=750, crate_max=0, start_weapons=("0:mine",), role="attack", fast_include=True),
            DrillCase(seed=439972, maze="5x5", opponent="laika", max_ticks=750, crate_max=0, start_weapons=("1:mine",), role="defend", fast_include=True),
            DrillCase(seed=439973, maze="6x5", opponent="laika", max_ticks=750, crate_max=0, start_weapons=("0:mine",), role="attack", fast_include=False),
            DrillCase(seed=439974, maze="6x5", opponent="laika", max_ticks=750, crate_max=0, start_weapons=("1:mine",), role="defend", fast_include=False),
        ),
    ),
    DrillSpec(
        key="el_toro",
        kind="equip",
        cases=(
            DrillCase(seed=439981, maze="5x5", opponent="laika", max_ticks=600, crate_max=0, start_equips=("0:el_toro",), role="equip", fast_include=True),
            DrillCase(seed=439982, maze="6x5", opponent="laika", max_ticks=600, crate_max=0, start_equips=("0:el_toro",), role="equip", fast_include=True),
            DrillCase(seed=439983, maze="6x5", opponent="laika", max_ticks=600, crate_max=0, start_equips=("0:el_toro",), role="equip", fast_include=False),
            DrillCase(seed=439984, maze="5x5", opponent="laika", max_ticks=600, crate_max=0, start_equips=("0:el_toro",), role="equip", fast_include=False),
        ),
    ),
    DrillSpec(
        key="shield",
        kind="equip",
        cases=(
            DrillCase(seed=439991, maze="5x5", opponent="laika", max_ticks=600, crate_max=0, start_equips=("0:shield",), role="equip", fast_include=True),
            DrillCase(seed=439992, maze="6x5", opponent="laika", max_ticks=600, crate_max=0, start_equips=("0:shield",), role="equip", fast_include=True),
            DrillCase(seed=439993, maze="5x5", opponent="laika", max_ticks=600, crate_max=0, start_equips=("0:shield",), role="equip", fast_include=False),
            DrillCase(seed=439994, maze="6x5", opponent="laika", max_ticks=600, crate_max=0, start_equips=("0:shield",), role="equip", fast_include=False),
        ),
    ),
)

DRILL_BY_KEY: Dict[str, DrillSpec] = {d.key: d for d in DRILL_SPECS}


# ---------------------------------------------------------------------------
# Arena execution helpers
# ---------------------------------------------------------------------------

def sum_weapon_metric(mapping: Dict[str, Any], target_key: str) -> int:
    if not isinstance(mapping, dict):
        return 0
    aliases = WEAPON_KEY_ALIASES.get(target_key, (target_key,))
    total = 0
    for k, v in mapping.items():
        if str(k).strip().lower() in aliases:
            try:
                total += int(v)
            except (TypeError, ValueError):
                pass
    return total


def run_single_case(
    arena_override: Optional[str],
    root: Path,
    bot_spec: str,
    bot_name: str,
    drill: DrillSpec,
    case: DrillCase,
    timeout_ms: Optional[int],
    save_replays_dir: Optional[Path],
    save_replays_mode: str,
) -> CaseResult:
    t0 = time.perf_counter()
    try:
        arena_cmd = resolve_arena_cmd(arena_override, root)
    except Exception as exc:
        return CaseResult(case=case, ok=False, error=str(exc))

    with work_dir(prefix="tt_drill_") as tmpdir:
        tmp_path = Path(tmpdir)
        telemetry_path = tmp_path / "telemetry.json"
        tmp_replay_path: Optional[Path] = None
        if save_replays_dir is not None:
            tmp_replay_path = tmp_path / "replay.ttrep"

        opp_name = derive_bot_name(case.opponent)
        cmd: List[str] = [
            *arena_cmd,
            "--bot", bot_spec,
            "--name", bot_name,
            "--bot", case.opponent,
            "--name", opp_name,
            "--seed", str(case.seed),
            "--rounds", "1",
            "--max-ticks", str(case.max_ticks),
            "--maze", case.maze,
            "--crate-max", str(case.crate_max),
            "--telemetry", str(telemetry_path),
            "--json",
        ]
        if timeout_ms is not None:
            cmd.extend(["--timeout-ms", str(timeout_ms)])
        for sw in case.start_weapons:
            cmd.extend(["--start-weapon", sw])
        for se in case.start_equips:
            cmd.extend(["--start-equip", se])
        if tmp_replay_path is not None:
            cmd.extend(["--replay", str(tmp_replay_path)])

        # Guard subprocess timeout generously (build + run if cargo fallback)
        proc_timeout_s = compute_proc_timeout(arena_cmd, case.max_ticks, timeout_ms, min_timeout_s=30, pad_s=20)
        telemetry, err = run_arena_telemetry(cmd, root, telemetry_path, proc_timeout_s)
        elapsed_s = time.perf_counter() - t0
        if err is not None or telemetry is None:
            return CaseResult(
                case=case,
                ok=False,
                error=err or "unknown error",
                elapsed_s=elapsed_s,
            )

        status, faults = classify_round(telemetry, 2, 0)
        budget = telemetry.get("thinking_budget")
        if status == "invalid":
            return CaseResult(case=case, ok=False, error=f"{status}: {faults}",
                            status=status, faults=faults, thinking_budget=budget, elapsed_s=elapsed_s)
        slot0 = find_slot_telemetry(telemetry, 0)
        scores = telemetry.get("scores") or [0, 0]
        draws = int(telemetry.get("draws", 0))
        s0_score = int(scores[0]) if len(scores) > 0 else int(slot0.get("wins", 0))
        s1_score = int(scores[1]) if len(scores) > 1 else 0

        won = s0_score > s1_score and s0_score > 0
        lost = s1_score > s0_score and s1_score > 0
        draw = (not won and not lost) or (draws > 0 and s0_score == s1_score)

        if status == "forfeit":
            won, lost, draw = False, True, False

        wshots = parse_int_map(slot0.get("weapon_shots"))
        wkills = parse_int_map(slot0.get("weapon_kills"))

        res = CaseResult(
            case=case,
            ok=True, status=status, faults=faults, thinking_budget=budget,
            end_warnings=end_warnings(telemetry),
            won=won,
            lost=lost,
            draw=draw,
            kills=int(slot0.get("kills", 0)),
            deaths=int(slot0.get("deaths", 0)),
            suicides=int(slot0.get("suicides", 0)),
            shots_fired=int(slot0.get("shots_fired", 0)),
            target_shots=sum_weapon_metric(wshots, drill.key),
            target_kills=sum_weapon_metric(wkills, drill.key),
            weapon_shots=wshots,
            weapon_kills=wkills,
            crates_picked=int(slot0.get("crates_picked", 0)),
            timeouts=int(slot0.get("timeouts", 0)),
            avg_latency_ms=float(slot0.get("avg_latency_ms", 0.0)),
            max_latency_ms=float(slot0.get("max_latency_ms", 0.0)),
            total_ticks=int(telemetry.get("total_ticks", 0)),
            elapsed_s=elapsed_s,
        )

        # Save replay if requested and matching mode
        if save_replays_dir is not None and tmp_replay_path is not None and tmp_replay_path.is_file():
            is_failed = (not res.won) or (res.suicides > 0) or (res.timeouts > 0)
            if save_replays_mode == "all" or is_failed:
                save_replays_dir.mkdir(parents=True, exist_ok=True)
                status_tag = "win" if res.won else ("draw" if res.draw else "loss")
                filename = f"{drill.key}_{case.role}_s{case.seed}_vs_{opp_name.lower()}_{status_tag}.ttrep"
                dest = save_replays_dir / filename
                shutil.copy2(tmp_replay_path, dest)
                res.replay_path = str(dest)

        return res


# ---------------------------------------------------------------------------
def parse_args(argv: Optional[Sequence[str]] = None) -> argparse.Namespace:
    valid_keys = ", ".join(d.key for d in DRILL_SPECS)
    parser = argparse.ArgumentParser(
        prog="weapon_drills.py",
        description=(
            "Weapon statistics for Tank Trouble (Pure-4399) bots.\n"
            f"Available drills: {valid_keys}"
        ),
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument(
        "--bot",
        required=True,
        help='Bot spec to test (e.g. "laika" or "cmd:python templates/python/starter_bot.py")',
    )
    parser.add_argument(
        "--bot-name",
        default=None,
        help="Optional display name for the candidate bot",
    )
    parser.add_argument(
        "--arena",
        default=None,
        help="Optional override path to tank_arena executable",
    )
    parser.add_argument(
        "--only",
        default=None,
        help=f"Comma-separated subset of drills to run (valid: {valid_keys})",
    )
    parser.add_argument(
        "--fast",
        action="store_true",
        help="Quick smoke check: run 2 deterministic seeds per drill instead of 4",
    )
    parser.add_argument(
        "--timeout-ms",
        type=int,
        default=None,
        help="Override arena timeout in ms (default: arena)",
    )
    parser.add_argument(
        "--save-replays",
        default=None,
        help="Directory to save .ttrep replays for inspection",
    )
    parser.add_argument(
        "--save-replays-mode",
        choices=("all", "failed"),
        default="all",
        help="Which drill replays to keep when --save-replays is set (default: all)",
    )
    parser.add_argument(
        "--json-out",
        default=None,
        help="Optional path to write structured JSON report",
    )
    return parser.parse_args(argv)


def main(argv: Optional[Sequence[str]] = None) -> int:
    configure_utf8_stdio()
    args = parse_args(argv)

    root = repo_root()
    bot_name = args.bot_name or derive_bot_name(args.bot)

    # Select drills
    if args.only:
        requested = [tok.strip().lower() for tok in args.only.split(",") if tok.strip()]
        unknown = [k for k in requested if k not in DRILL_BY_KEY]
        if unknown:
            valid = ", ".join(DRILL_BY_KEY.keys())
            print(f"Error: unknown drill key(s): {', '.join(unknown)}. Valid keys: {valid}", file=sys.stderr)
            return 2
        selected_drills = [DRILL_BY_KEY[k] for k in dict.fromkeys(requested)]
    else:
        selected_drills = list(DRILL_SPECS)

    # Resolve user paths against CWD before changing subprocess cwd to repo_root
    save_replays_dir: Optional[Path] = None
    if args.save_replays:
        save_replays_dir = Path(args.save_replays).expanduser().resolve()

    json_out_path: Optional[Path] = None
    if args.json_out:
        json_out_path = Path(args.json_out).expanduser().resolve()

    try:
        initial_arena_cmd = resolve_arena_cmd(args.arena, root)
    except FileNotFoundError as exc:
        print(f"Error: {exc}", file=sys.stderr)
        return 2
    arena_label = " ".join(initial_arena_cmd)

    t_start = time.perf_counter()
    reports = []
    failed = False

    print(f"Running {len(selected_drills)} weapon drill(s) for '{bot_name}'...")
    for idx, drill in enumerate(selected_drills, start=1):
        cases = [c for c in drill.cases if c.fast_include] if args.fast else list(drill.cases)
        case_results: List[CaseResult] = []
        for case in cases:
            res = run_single_case(
                arena_override=args.arena,
                root=root,
                bot_spec=args.bot,
                bot_name=bot_name,
                drill=drill,
                case=case,
                timeout_ms=args.timeout_ms,
                save_replays_dir=save_replays_dir,
                save_replays_mode=args.save_replays_mode,
            )
            case_results.append(res)

            if res.status != "normal":
                failed = True
                print(f"  seed={case.seed} {res.status}: {res.error or res.faults}", file=sys.stderr)

        valid = [r for r in case_results if r.ok]
        summary = {k: sum(getattr(r, k) for r in valid) for k in
                   ("kills", "target_shots", "target_kills", "suicides", "timeouts")}
        summary.update(wins=sum(r.won for r in valid), losses=sum(r.lost for r in valid),
                       draws=sum(r.draw for r in valid), valid=len(valid),
                       forfeits=sum(r.status == "forfeit" for r in case_results),
                       invalid=sum(r.status == "invalid" for r in case_results),
                       errors=sum(r.status == "error" for r in case_results))
        report = {"key": drill.key, **summary, "cases": [asdict(r) for r in case_results]}
        reports.append(report)
        budgets = sorted({json.dumps(r.thinking_budget, sort_keys=True) for r in case_results})
        print(f"  [{idx}/{len(selected_drills)}] {drill.key} {summary} thinking_budget={budgets}")

    if json_out_path is not None:
        data = {"tool": "weapon_drills", "bot": args.bot, "arena": arena_label,
                "elapsed_s": round(time.perf_counter() - t_start, 3), "drills": reports}
        json_out_path.parent.mkdir(parents=True, exist_ok=True)
        json_out_path.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    return 1 if failed or not reports else 0


if __name__ == "__main__":
    raise SystemExit(main())
