#!/usr/bin/env python3
"""10-Weapon Mastery Drill Exam for Tank Trouble (Pure-4399) bots.

Runs deterministic per-weapon and per-equipment drills via `tank_arena`,
scores each discipline on a transparent 0..100 scale, and prints a diagnostic
report with actionable failure hints.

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
from typing import Any, Dict, List, Optional, Sequence, Tuple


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
    title_zh: str
    title_en: str
    kind: str  # "weapon" | "mixed" | "equip"
    cases: Tuple[DrillCase, ...]


@dataclass
class CaseResult:
    case: DrillCase
    ok: bool
    error: Optional[str] = None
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


@dataclass
class DrillReport:
    spec: DrillSpec
    cases: List[CaseResult]
    score: float
    grade: str
    win_pts: float
    mastery_pts: float
    safety_pts: float
    wins: int
    losses: int
    draws: int
    kills: int
    target_shots: int
    target_kills: int
    suicides: int
    timeouts: int
    avg_latency_ms: float
    max_latency_ms: float
    hints: List[str]


# ---------------------------------------------------------------------------
# 10 Original 4399 Weapon & Equipment Drills
# ---------------------------------------------------------------------------

DRILL_SPECS: Tuple[DrillSpec, ...] = (
    DrillSpec(
        key="bullet",
        title_zh="普通弹反弹击杀",
        title_en="Ricochet & Duel",
        kind="weapon",
        cases=(
            DrillCase(seed=439901, maze="5x5", opponent="dummy", max_ticks=600, crate_max=0, role="attack", fast_include=True),
            DrillCase(seed=439902, maze="6x5", opponent="laika", max_ticks=600, crate_max=0, role="attack", fast_include=True),
            DrillCase(seed=439903, maze="6x5", opponent="dummy", max_ticks=600, crate_max=0, role="attack", fast_include=False),
            DrillCase(seed=439904, maze="5x5", opponent="laika", max_ticks=600, crate_max=0, role="attack", fast_include=False),
        ),
    ),
    DrillSpec(
        key="laser",
        title_zh="反射激光精准狙击",
        title_en="Laser Aimer Bank-Shot",
        kind="weapon",
        cases=(
            DrillCase(seed=439911, maze="5x5", opponent="dummy", max_ticks=600, crate_max=0, start_weapons=("0:laser",), role="attack", fast_include=True),
            DrillCase(seed=439912, maze="6x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:laser",), role="attack", fast_include=True),
            DrillCase(seed=439913, maze="6x5", opponent="dummy", max_ticks=600, crate_max=0, start_weapons=("0:laser",), role="attack", fast_include=False),
            DrillCase(seed=439914, maze="5x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:laser",), role="attack", fast_include=False),
        ),
    ),
    DrillSpec(
        key="frag",
        title_zh="破片弹二次引爆",
        title_en="Frag Remote Detonation",
        kind="weapon",
        cases=(
            DrillCase(seed=439921, maze="5x5", opponent="dummy", max_ticks=600, crate_max=0, start_weapons=("0:frag",), role="attack", fast_include=True),
            DrillCase(seed=439922, maze="6x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:frag",), role="attack", fast_include=True),
            DrillCase(seed=439923, maze="6x5", opponent="dummy", max_ticks=600, crate_max=0, start_weapons=("0:frag",), role="attack", fast_include=False),
            DrillCase(seed=439924, maze="5x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:frag",), role="attack", fast_include=False),
        ),
    ),
    DrillSpec(
        key="gatling",
        title_zh="加特林持续扫射",
        title_en="Gatling Hold-Fire Spinup & Tracking",
        kind="weapon",
        cases=(
            DrillCase(seed=439931, maze="5x5", opponent="dummy", max_ticks=600, crate_max=0, start_weapons=("0:gatling",), role="attack", fast_include=True),
            DrillCase(seed=439932, maze="6x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:gatling",), role="attack", fast_include=True),
            DrillCase(seed=439933, maze="6x5", opponent="dummy", max_ticks=600, crate_max=0, start_weapons=("0:gatling",), role="attack", fast_include=False),
            DrillCase(seed=439934, maze="5x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:gatling",), role="attack", fast_include=False),
        ),
    ),
    DrillSpec(
        key="homing",
        title_zh="追踪导弹发射与规避",
        title_en="Homing Launch & Dodge",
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
        title_zh="遥控导弹迷宫穿行",
        title_en="RC Missile Maze Steering",
        kind="weapon",
        cases=(
            DrillCase(seed=439951, maze="5x5", opponent="dummy", max_ticks=750, crate_max=0, start_weapons=("0:remote",), role="attack", fast_include=True),
            DrillCase(seed=439952, maze="6x5", opponent="laika", max_ticks=750, crate_max=0, start_weapons=("0:remote",), role="attack", fast_include=True),
            DrillCase(seed=439953, maze="6x5", opponent="dummy", max_ticks=750, crate_max=0, start_weapons=("0:remote",), role="attack", fast_include=False),
            DrillCase(seed=439954, maze="5x5", opponent="laika", max_ticks=750, crate_max=0, start_weapons=("0:remote",), role="attack", fast_include=False),
        ),
    ),
    DrillSpec(
        key="death_ray",
        title_zh="穿墙死光蓄力扫杀",
        title_en="DeathRay Wall-Penetration",
        kind="weapon",
        cases=(
            DrillCase(seed=439961, maze="5x5", opponent="dummy", max_ticks=600, crate_max=0, start_weapons=("0:death_ray",), role="attack", fast_include=True),
            DrillCase(seed=439962, maze="6x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:death_ray",), role="attack", fast_include=True),
            DrillCase(seed=439963, maze="6x5", opponent="dummy", max_ticks=600, crate_max=0, start_weapons=("0:death_ray",), role="attack", fast_include=False),
            DrillCase(seed=439964, maze="5x5", opponent="laika", max_ticks=600, crate_max=0, start_weapons=("0:death_ray",), role="attack", fast_include=False),
        ),
    ),
    DrillSpec(
        key="mine",
        title_zh="隐形地雷布雷与排雷",
        title_en="Mine Trap & Evasion",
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
        title_zh="蛮牛冲锋与反弹",
        title_en="El Toro Charge & Deflect",
        kind="equip",
        cases=(
            DrillCase(seed=439981, maze="5x5", opponent="dummy", max_ticks=600, crate_max=0, start_equips=("0:el_toro",), role="equip", fast_include=True),
            DrillCase(seed=439982, maze="6x5", opponent="laika", max_ticks=600, crate_max=0, start_equips=("0:el_toro",), role="equip", fast_include=True),
            DrillCase(seed=439983, maze="6x5", opponent="dummy", max_ticks=600, crate_max=0, start_equips=("0:el_toro",), role="equip", fast_include=False),
            DrillCase(seed=439984, maze="5x5", opponent="laika", max_ticks=600, crate_max=0, start_equips=("0:el_toro",), role="equip", fast_include=False),
        ),
    ),
    DrillSpec(
        key="shield",
        title_zh="能量护盾顶弹推进",
        title_en="Shield Push-In",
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


def derive_bot_name(bot_spec: str) -> str:
    if bot_spec.startswith("cmd:"):
        tokens = bot_spec[4:].strip().split()
        for tok in reversed(tokens):
            if not tok.startswith("-"):
                stem = Path(tok.strip("\"'")).stem
                if stem:
                    return stem
        return "Candidate"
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

    # Scan backwards for balanced JSON object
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


def find_slot_telemetry(telemetry: Dict[str, Any], slot: int) -> Dict[str, Any]:
    per_slot = telemetry.get("per_slot")
    if isinstance(per_slot, list):
        for entry in per_slot:
            if isinstance(entry, dict) and entry.get("slot") == slot:
                return entry
        if 0 <= slot < len(per_slot) and isinstance(per_slot[slot], dict):
            return per_slot[slot]
    return {}


def run_single_case(
    arena_override: Optional[str],
    root: Path,
    bot_spec: str,
    bot_name: str,
    drill: DrillSpec,
    case: DrillCase,
    timeout_ms: int,
    save_replays_dir: Optional[Path],
    save_replays_mode: str,
) -> CaseResult:
    t0 = time.perf_counter()
    try:
        arena_cmd = resolve_arena_cmd(arena_override, root)
    except Exception as exc:
        return CaseResult(case=case, ok=False, error=str(exc))

    with tempfile.TemporaryDirectory(prefix="tt_drill_") as tmpdir:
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
            "--timeout-ms", str(timeout_ms),
            "--telemetry", str(telemetry_path),
            "--json",
        ]
        for sw in case.start_weapons:
            cmd.extend(["--start-weapon", sw])
        for se in case.start_equips:
            cmd.extend(["--start-equip", se])
        if tmp_replay_path is not None:
            cmd.extend(["--replay", str(tmp_replay_path)])

        # Guard subprocess timeout generously (build + run if cargo fallback)
        is_cargo = bool(arena_cmd and Path(arena_cmd[0]).stem.lower() == "cargo")
        proc_timeout_s = 300 if is_cargo else max(30, int(case.max_ticks * max(timeout_ms, 50) / 1000.0) + 20)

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
            return CaseResult(
                case=case,
                ok=False,
                error=f"tank_arena process timed out after {proc_timeout_s}s",
                elapsed_s=time.perf_counter() - t0,
            )
        except OSError as exc:
            return CaseResult(
                case=case,
                ok=False,
                error=f"failed to launch tank_arena: {exc}",
                elapsed_s=time.perf_counter() - t0,
            )

        elapsed_s = time.perf_counter() - t0
        if proc.returncode != 0:
            err_tail = (proc.stderr or proc.stdout or "").strip().splitlines()
            short_err = err_tail[-1] if err_tail else f"exit code {proc.returncode}"
            return CaseResult(
                case=case,
                ok=False,
                error=f"tank_arena exited {proc.returncode}: {short_err}",
                elapsed_s=elapsed_s,
            )

        telemetry: Optional[Dict[str, Any]] = None
        if telemetry_path.is_file() and telemetry_path.stat().st_size > 0:
            try:
                telemetry = json.loads(telemetry_path.read_text(encoding="utf-8"))
            except json.JSONDecodeError as exc:
                return CaseResult(
                    case=case,
                    ok=False,
                    error=f"invalid telemetry JSON: {exc}",
                    elapsed_s=elapsed_s,
                )
        if telemetry is None:
            telemetry = extract_last_json_object(proc.stdout)
        if telemetry is None:
            return CaseResult(
                case=case,
                ok=False,
                error="tank_arena produced neither telemetry file nor JSON stdout",
                elapsed_s=elapsed_s,
            )

        slot0 = find_slot_telemetry(telemetry, 0)
        scores = telemetry.get("scores") or [0, 0]
        draws = int(telemetry.get("draws", 0))
        s0_score = int(scores[0]) if len(scores) > 0 else int(slot0.get("wins", 0))
        s1_score = int(scores[1]) if len(scores) > 1 else 0

        won = s0_score > s1_score and s0_score > 0
        lost = s1_score > s0_score and s1_score > 0
        draw = (not won and not lost) or (draws > 0 and s0_score == s1_score)

        raw_wshots = slot0.get("weapon_shots") or {}
        raw_wkills = slot0.get("weapon_kills") or {}
        wshots = {str(k): int(v) for k, v in raw_wshots.items()} if isinstance(raw_wshots, dict) else {}
        wkills = {str(k): int(v) for k, v in raw_wkills.items()} if isinstance(raw_wkills, dict) else {}

        res = CaseResult(
            case=case,
            ok=True,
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
# Scoring & Diagnostic Engine
# ---------------------------------------------------------------------------

def score_to_grade(score: float) -> str:
    if score >= 90.0:
        return "S"
    if score >= 80.0:
        return "A"
    if score >= 65.0:
        return "B"
    if score >= 50.0:
        return "C"
    return "D"


def evaluate_drill(drill: DrillSpec, results: List[CaseResult], timeout_ms: int) -> DrillReport:
    n = max(len(results), 1)
    wins = sum(1 for r in results if r.ok and r.won)
    losses = sum(1 for r in results if r.ok and r.lost)
    draws = sum(1 for r in results if r.ok and r.draw)
    errors = [r for r in results if not r.ok]

    kills = sum(r.kills for r in results if r.ok)
    suicides = sum(r.suicides for r in results if r.ok)
    timeouts = sum(r.timeouts for r in results if r.ok)
    target_shots = sum(r.target_shots for r in results if r.ok)
    target_kills = sum(r.target_kills for r in results if r.ok)

    ok_results = [r for r in results if r.ok]
    avg_lat = (
        sum(r.avg_latency_ms for r in ok_results) / len(ok_results)
        if ok_results
        else 0.0
    )
    max_lat = max((r.max_latency_ms for r in ok_results), default=0.0)

    # 1. Win rate component (0..55 pts)
    win_pts = 55.0 * (wins / n)

    # 2. Target weapon usage & kills component (0..30 pts)
    mastery_pts = 0.0
    if drill.kind == "weapon":
        if drill.key == "gatling":
            # Reward sustained fire past 18-tick spinup (3+ gatling shots per case = full usage credit)
            usage_units = sum(
                1.0 if r.target_shots >= 3 else (0.5 if r.target_shots > 0 else 0.0)
                for r in ok_results
            )
            usage_pts = 10.0 * (usage_units / n)
        else:
            cases_with_shot = sum(1 for r in ok_results if r.target_shots > 0)
            usage_pts = 10.0 * (cases_with_shot / n)

        kill_cases = sum(1 for r in ok_results if r.target_kills > 0)
        kill_pts = 20.0 * (kill_cases / n)
        mastery_pts = usage_pts + kill_pts

    elif drill.kind == "mixed":
        atk = [r for r in results if r.case.role == "attack"]
        dfn = [r for r in results if r.case.role == "defend"]
        n_atk = max(len(atk), 1)
        n_def = max(len(dfn), 1)

        atk_usage = sum(1 for r in atk if r.ok and r.target_shots > 0) / n_atk
        atk_tkills = sum(1 for r in atk if r.ok and r.target_kills > 0) / n_atk
        atk_wins = sum(1 for r in atk if r.ok and r.won) / n_atk
        if drill.key == "mine":
            # Mines kill directly OR zone enemy into a winning kill
            atk_pts = 5.0 * atk_usage + 10.0 * (0.5 * atk_tkills + 0.5 * atk_wins)
        else:
            atk_pts = 5.0 * atk_usage + 10.0 * (0.7 * atk_tkills + 0.3 * atk_wins)

        def_survived = sum(1 for r in dfn if r.ok and r.deaths == 0) / n_def
        def_counter = sum(1 for r in dfn if r.ok and r.kills > 0) / n_def
        def_pts = 7.5 * def_survived + 7.5 * def_counter

        mastery_pts = atk_pts + def_pts

    else:  # "equip" (el_toro, shield)
        decisive_kills = sum(1 for r in ok_results if r.kills > 0) / n
        survived = sum(1 for r in ok_results if r.deaths == 0) / n
        engaged = sum(1 for r in ok_results if r.shots_fired > 0 or r.won) / n
        mastery_pts = 20.0 * decisive_kills + 6.0 * survived + 4.0 * engaged

    # 3. Safety & reliability component (0..15 pts)
    if errors:
        safety_pts = 0.0
    else:
        safety_pts = max(0.0, 15.0 - 6.0 * suicides - 3.0 * timeouts)

    total_score = round(max(0.0, min(100.0, win_pts + mastery_pts + safety_pts)), 1)
    grade = score_to_grade(total_score)

    hints = build_diagnostic_hints(
        drill=drill,
        results=results,
        wins=wins,
        n=n,
        target_shots=target_shots,
        target_kills=target_kills,
        suicides=suicides,
        timeouts=timeouts,
        max_lat=max_lat,
        timeout_ms=timeout_ms,
    )

    return DrillReport(
        spec=drill,
        cases=results,
        score=total_score,
        grade=grade,
        win_pts=round(win_pts, 1),
        mastery_pts=round(mastery_pts, 1),
        safety_pts=round(safety_pts, 1),
        wins=wins,
        losses=losses,
        draws=draws,
        kills=kills,
        target_shots=target_shots,
        target_kills=target_kills,
        suicides=suicides,
        timeouts=timeouts,
        avg_latency_ms=round(avg_lat, 2),
        max_latency_ms=round(max_lat, 2),
        hints=hints,
    )


def build_diagnostic_hints(
    drill: DrillSpec,
    results: List[CaseResult],
    wins: int,
    n: int,
    target_shots: int,
    target_kills: int,
    suicides: int,
    timeouts: int,
    max_lat: float,
    timeout_ms: int,
) -> List[str]:
    hints: List[str] = []
    key = drill.key

    for r in results:
        if not r.ok:
            hints.append(f"{key}: seed {r.case.seed} execution error — {r.error}")

    if timeouts > 0:
        hints.append(
            f"{key}: {timeouts} timeout(s) (max {max_lat:.1f}ms vs {timeout_ms}ms limit) — optimize per-tick decision speed"
        )

    if suicides > 0:
        suicide_advice = {
            "remote": "detonate/cancel RC missile or steer clear before hitting self",
            "frag": "keep safe standoff distance before triggering second-press detonation",
            "laser": "trace full laser reflection bounces before firing to avoid self-hit",
            "mine": "track own laid mine positions and avoid stepping onto armed mines",
            "homing": "avoid launching homing missile at point-blank walls",
            "death_ray": "avoid moving into own beam recoil/hazard or mistimed charges",
        }.get(key, "improve self-ricochet and hazard evasion")
        hints.append(f"{key}: {suicides} suicide(s) — {suicide_advice}")

    if not any(r.ok for r in results):
        return hints

    if key == "bullet":
        if target_shots == 0:
            hints.append("bullet: 0 shots fired — bot never fired standard bullets")
        elif wins < n:
            hints.append(f"bullet: {wins}/{n} wins — refine ricochet bank-shot aiming and bullet dodging")

    elif key == "laser":
        if target_shots == 0:
            hints.append("laser: 0 shots fired — bot did not fire laser weapon")
        elif target_kills == 0:
            hints.append(f"laser: 0 laser kills ({target_shots} fired) — align laser aimer bank-shot onto enemy before firing")
        elif wins < n:
            hints.append(f"laser: {wins}/{n} wins ({target_kills} laser kills) — improve angle lock on moving targets")

    elif key == "frag":
        if target_shots == 0:
            hints.append("frag: 0 shots fired — bot did not trigger frag")
        elif target_kills == 0:
            hints.append(f"frag: 0 frag kills ({target_shots} fired) — press fire a second time when frag passes near enemy for shrapnel burst")
        elif wins < n:
            hints.append(f"frag: {wins}/{n} wins ({target_kills} frag kills) — tune remote detonation distance")

    elif key == "gatling":
        if target_shots == 0:
            hints.append("gatling: fired 0 — remember to hold fire during 18-tick spinup")
        elif target_shots < n * 3:
            hints.append(f"gatling: low burst ({target_shots} shots across {n} runs) — keep holding fire past spinup to sustain spray")
        elif target_kills == 0:
            hints.append(f"gatling: 0 gatling kills ({target_shots} shots) — track enemy smoothly while holding trigger")

    elif key == "homing":
        atk = [r for r in results if r.ok and r.case.role == "attack"]
        dfn = [r for r in results if r.ok and r.case.role == "defend"]
        atk_shots = sum(r.target_shots for r in atk)
        atk_tkills = sum(r.target_kills for r in atk)
        def_died = sum(1 for r in dfn if r.deaths > 0)
        if atk and atk_shots == 0:
            hints.append("homing: 0 missiles launched in attack cases — fire homing weapon when ready")
        elif atk and atk_tkills == 0:
            hints.append(f"homing: 0 homing kills in attack cases ({atk_shots} fired) — launch with clear lock-on corridor")
        if dfn and def_died > 0:
            hints.append(f"homing: died in {def_died}/{len(dfn)} defense cases — break homing chase around corners and counter-fire")

    elif key == "remote":
        if target_shots == 0:
            hints.append("remote: 0 RC missiles fired — launch and steer remote missile through maze")
        elif target_kills == 0:
            hints.append(f"remote: 0 RC missile kills ({target_shots} fired) — steer remote missile along shortest maze path to enemy")
        elif wins < n:
            hints.append(f"remote: {wins}/{n} wins ({target_kills} RC kills) — tighten missile steering around corners")

    elif key == "death_ray":
        if target_shots == 0:
            hints.append("death_ray: 0 shots fired — charge and fire DeathRay through maze walls")
        elif target_kills == 0:
            hints.append(f"death_ray: 0 death_ray kills ({target_shots} fired) — aim directly at enemy through walls during charge-up")
        elif wins < n:
            hints.append(f"death_ray: {wins}/{n} wins ({target_kills} death_ray kills) — lead moving target during DeathRay charge")

    elif key == "mine":
        atk = [r for r in results if r.ok and r.case.role == "attack"]
        dfn = [r for r in results if r.ok and r.case.role == "defend"]
        atk_shots = sum(r.target_shots for r in atk)
        def_died = sum(1 for r in dfn if r.deaths > 0)
        if atk and atk_shots == 0:
            hints.append("mine: 0 mines laid in attack cases — deploy mines in corridor choke points")
        if dfn and def_died > 0:
            hints.append(f"mine: died in {def_died}/{len(dfn)} defense cases — remember enemy mine drop spots and detour around traps")
        elif wins < n and not hints:
            hints.append(f"mine: {wins}/{n} wins — herd opponent into laid mines while keeping safe distance")

    elif key == "el_toro":
        if wins < n:
            hints.append(f"el_toro: {wins}/{n} wins — leverage El Toro speed & frontal bullet deflection to close distance aggressively")

    elif key == "shield":
        if wins < n:
            hints.append(f"shield: {wins}/{n} wins vs Laika — push aggressively into Laika's fire while shield absorbs hits")

    return hints


# ---------------------------------------------------------------------------
# Report formatting
# ---------------------------------------------------------------------------

def print_report(
    bot_spec: str,
    bot_name: str,
    arena_label: str,
    reports: List[DrillReport],
    fast_mode: bool,
    timeout_ms: int,
    elapsed_total_s: float,
) -> None:
    overall_score = round(sum(r.score for r in reports) / max(len(reports), 1), 1)
    overall_grade = score_to_grade(overall_score)
    total_wins = sum(r.wins for r in reports)
    total_cases = sum(len(r.cases) for r in reports)
    total_suicides = sum(r.suicides for r in reports)
    total_timeouts = sum(r.timeouts for r in reports)

    sep = "=" * 96
    thin = "-" * 96

    print()
    print(sep)
    print(f"  10-WEAPON MASTERY DRILL EXAM  |  Bot: {bot_name} ({bot_spec})")
    print(f"  Arena: {arena_label}  |  Mode: {'FAST (2 seeds/drill)' if fast_mode else 'FULL (4 seeds/drill)'}  |  Timeout: {timeout_ms}ms")
    print(sep)
    header = (
        f"{'Drill':<11} {'Score':>6} {'Grd':>3}  "
        f"{'W/N':>5} {'Kills':>5} {'WpnK':>4} {'WpnS':>4} {'Suic':>4} {'T/O':>3} {'AvgMs':>6}  {'Discipline'}"
    )
    print(header)
    print(thin)

    for rep in reports:
        n = len(rep.cases)
        wn = f"{rep.wins}/{n}"
        label = f"{rep.spec.title_zh} ({rep.spec.title_en})"
        print(
            f"{rep.spec.key:<11} {rep.score:>6.1f}  {rep.grade:>2}  "
            f"{wn:>5} {rep.kills:>5} {rep.target_kills:>4} {rep.target_shots:>4} "
            f"{rep.suicides:>4} {rep.timeouts:>3} {rep.avg_latency_ms:>6.2f}  {label}"
        )

    print(thin)
    print(
        f"{'OVERALL':<11} {overall_score:>6.1f}  {overall_grade:>2}  "
        f"{f'{total_wins}/{total_cases}':>5} "
        f"{sum(r.kills for r in reports):>5} "
        f"{sum(r.target_kills for r in reports):>4} "
        f"{sum(r.target_shots for r in reports):>4} "
        f"{total_suicides:>4} {total_timeouts:>3}  "
        f"Elapsed: {elapsed_total_s:.1f}s"
    )
    print(sep)

    all_hints: List[str] = []
    for rep in reports:
        all_hints.extend(rep.hints)

    if all_hints:
        print("\nFailure Diagnosis & Improvement Hints:")
        for hint in all_hints:
            print(f"  - {hint}")
    else:
        print("\nAll drills passed cleanly with zero failure diagnostics!")
    print()


def write_json_report(
    out_path: Path,
    bot_spec: str,
    bot_name: str,
    arena_label: str,
    reports: List[DrillReport],
    fast_mode: bool,
    timeout_ms: int,
    elapsed_total_s: float,
) -> None:
    overall_score = round(sum(r.score for r in reports) / max(len(reports), 1), 1)
    payload: Dict[str, Any] = {
        "tool": "weapon_drills",
        "bot_spec": bot_spec,
        "bot_name": bot_name,
        "arena": arena_label,
        "fast_mode": fast_mode,
        "timeout_ms": timeout_ms,
        "elapsed_s": round(elapsed_total_s, 3),
        "overall_score": overall_score,
        "overall_grade": score_to_grade(overall_score),
        "drills": [],
    }
    for rep in reports:
        payload["drills"].append(
            {
                "key": rep.spec.key,
                "title_zh": rep.spec.title_zh,
                "title_en": rep.spec.title_en,
                "kind": rep.spec.kind,
                "score": rep.score,
                "grade": rep.grade,
                "breakdown": {
                    "win_pts": rep.win_pts,
                    "mastery_pts": rep.mastery_pts,
                    "safety_pts": rep.safety_pts,
                },
                "wins": rep.wins,
                "losses": rep.losses,
                "draws": rep.draws,
                "kills": rep.kills,
                "target_shots": rep.target_shots,
                "target_kills": rep.target_kills,
                "suicides": rep.suicides,
                "timeouts": rep.timeouts,
                "avg_latency_ms": rep.avg_latency_ms,
                "max_latency_ms": rep.max_latency_ms,
                "hints": rep.hints,
                "cases": [
                    {
                        "seed": c.case.seed,
                        "maze": c.case.maze,
                        "opponent": c.case.opponent,
                        "role": c.case.role,
                        "start_weapons": list(c.case.start_weapons),
                        "start_equips": list(c.case.start_equips),
                        "ok": c.ok,
                        "error": c.error,
                        "won": c.won,
                        "lost": c.lost,
                        "draw": c.draw,
                        "kills": c.kills,
                        "deaths": c.deaths,
                        "suicides": c.suicides,
                        "shots_fired": c.shots_fired,
                        "target_shots": c.target_shots,
                        "target_kills": c.target_kills,
                        "weapon_shots": c.weapon_shots,
                        "weapon_kills": c.weapon_kills,
                        "timeouts": c.timeouts,
                        "avg_latency_ms": c.avg_latency_ms,
                        "max_latency_ms": c.max_latency_ms,
                        "total_ticks": c.total_ticks,
                        "replay_path": c.replay_path,
                        "elapsed_s": round(c.elapsed_s, 3),
                    }
                    for c in rep.cases
                ],
            }
        )

    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(payload, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


# ---------------------------------------------------------------------------
# CLI Entrypoint
# ---------------------------------------------------------------------------

def parse_args(argv: Optional[Sequence[str]] = None) -> argparse.Namespace:
    valid_keys = ", ".join(d.key for d in DRILL_SPECS)
    parser = argparse.ArgumentParser(
        prog="weapon_drills.py",
        description=(
            "10-Weapon Mastery Exam for Tank Trouble (Pure-4399) bots.\n"
            f"Available drills: {valid_keys}"
        ),
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument(
        "--bot",
        required=True,
        help='Bot spec to test (e.g. "laika" or "cmd:python bots/master_4399_bot.py")',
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
        default=100,
        help="Per-tick bot timeout in milliseconds (default: 100)",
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
        help="Optional path to write structured JSON exam report",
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
    reports: List[DrillReport] = []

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

        rep = evaluate_drill(drill, case_results, timeout_ms=args.timeout_ms)
        reports.append(rep)
        print(
            f"  [{idx:>2}/{len(selected_drills)}] {drill.key:<10} -> "
            f"{rep.score:>5.1f} ({rep.grade})  W:{rep.wins}/{len(cases)}  "
            f"WpnK:{rep.target_kills}  Suic:{rep.suicides}  T/O:{rep.timeouts}",
            flush=True,
        )

    elapsed_total = time.perf_counter() - t_start
    # Re-resolve in case cargo run built the release binary during the first drill
    try:
        final_arena_label = " ".join(resolve_arena_cmd(args.arena, root))
    except FileNotFoundError:
        final_arena_label = arena_label

    print_report(
        bot_spec=args.bot,
        bot_name=bot_name,
        arena_label=final_arena_label,
        reports=reports,
        fast_mode=args.fast,
        timeout_ms=args.timeout_ms,
        elapsed_total_s=elapsed_total,
    )

    if json_out_path is not None:
        write_json_report(
            out_path=json_out_path,
            bot_spec=args.bot,
            bot_name=bot_name,
            arena_label=final_arena_label,
            reports=reports,
            fast_mode=args.fast,
            timeout_ms=args.timeout_ms,
            elapsed_total_s=elapsed_total,
        )
        print(f"JSON exam report written to: {json_out_path}")

    if save_replays_dir is not None:
        saved_count = sum(1 for rep in reports for c in rep.cases if c.replay_path)
        print(f"Saved {saved_count} replay file(s) to: {save_replays_dir}")

    has_exec_error = any(not c.ok for rep in reports for c in rep.cases)
    return 1 if has_exec_error else 0


if __name__ == "__main__":
    raise SystemExit(main())
