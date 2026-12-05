#!/usr/bin/env python3
"""Pure-4399 Cyber Cricket Tournament Runner & Replay Curator.

Runs a two-stage tournament using `tank_arena`:
  1. Mirrored 1v1 Round-Robin (every pair plays N seeds x 2 swapped sides)
  2. Multi-Bot FFA Melee Showcase (action-packed multi-weapon chaos)

Prints a crisp UTF-8 leaderboard and optionally curates the top 3 most
exciting `.ttrep` replays + `manifest.json` into `sample_replays/`.

Zero external dependencies (Python 3.9+ stdlib only).
"""

from __future__ import annotations

import argparse
import itertools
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


DEFAULT_ROSTER = (
    "Master4399=master,"
    "Sniper=sniper,"
    "Rusher=rusher,"
    "Trapper=trapper,"
    "Laika=laika"
)

NORMAL_WEAPON_KEYS = frozenset({"bullet", "normal", "standard", ""})

WEAPON_LABELS_ZH: Dict[str, str] = {
    "bullet": "普通弹",
    "normal": "普通弹",
    "laser": "激光",
    "frag": "破片弹",
    "frag_bomb": "破片弹",
    "shrapnel": "破片弹",
    "gatling": "加特林",
    "homing": "追踪弹",
    "homing_missile": "追踪弹",
    "remote": "遥控导弹",
    "rc_missile": "遥控导弹",
    "death_ray": "死光",
    "mine": "地雷",
    "el_toro": "蛮牛",
    "shield": "护盾",
}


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

@dataclass(frozen=True)
class RosterEntry:
    name: str
    spec: str


@dataclass
class SlotMatchStats:
    slot: int
    name: str
    won: bool = False
    lost: bool = False
    draw: bool = False
    kills: int = 0
    deaths: int = 0
    suicides: int = 0
    shots_fired: int = 0
    crates_picked: int = 0
    timeouts: int = 0
    avg_latency_ms: float = 0.0
    max_latency_ms: float = 0.0
    weapon_shots: Dict[str, int] = field(default_factory=dict)
    weapon_kills: Dict[str, int] = field(default_factory=dict)

    @property
    def special_kills(self) -> int:
        return sum(c for w, c in self.weapon_kills.items() if w.lower() not in NORMAL_WEAPON_KEYS)

    @property
    def special_shots(self) -> int:
        return sum(c for w, c in self.weapon_shots.items() if w.lower() not in NORMAL_WEAPON_KEYS)


@dataclass
class MatchRecord:
    match_id: int
    stage: str  # "1v1" | "ffa" | "special_clash"
    seed: int
    bot_names: List[str]
    ok: bool
    error: Optional[str] = None
    winner_name: Optional[str] = None
    is_draw: bool = False
    total_ticks: int = 0
    slots: List[SlotMatchStats] = field(default_factory=list)
    elapsed_s: float = 0.0
    excitement_score: float = -1e9
    special_score: float = -1e9
    replay_path: Optional[Path] = None
    note: str = ""

    @property
    def total_kills(self) -> int:
        return sum(s.kills for s in self.slots)

    @property
    def total_suicides(self) -> int:
        return sum(s.suicides for s in self.slots)

    @property
    def special_kills(self) -> int:
        return sum(s.special_kills for s in self.slots)

    @property
    def special_shots(self) -> int:
        return sum(s.special_shots for s in self.slots)

    @property
    def total_crates(self) -> int:
        return sum(s.crates_picked for s in self.slots)

    @property
    def total_timeouts(self) -> int:
        return sum(s.timeouts for s in self.slots)

    @property
    def combined_weapon_kills(self) -> Dict[str, int]:
        agg: Dict[str, int] = {}
        for s in self.slots:
            for w, c in s.weapon_kills.items():
                if c > 0:
                    agg[w] = agg.get(w, 0) + c
        return dict(sorted(agg.items(), key=lambda kv: (-kv[1], kv[0])))


@dataclass
class BotStanding:
    name: str
    spec: str
    w1v1: int = 0
    l1v1: int = 0
    d1v1: int = 0
    ffa_wins: int = 0
    ffa_rounds: int = 0
    kills: int = 0
    deaths: int = 0
    suicides: int = 0
    special_kills: int = 0
    crates_picked: int = 0
    timeouts: int = 0
    latency_sum_ms: float = 0.0
    latency_samples: int = 0
    max_latency_ms: float = 0.0
    weapon_kills: Dict[str, int] = field(default_factory=dict)

    @property
    def rounds_1v1(self) -> int:
        return self.w1v1 + self.l1v1 + self.d1v1

    @property
    def win_rate_pct(self) -> float:
        return (100.0 * self.w1v1 / self.rounds_1v1) if self.rounds_1v1 > 0 else 0.0

    @property
    def kd_ratio(self) -> float:
        return (self.kills / self.deaths) if self.deaths > 0 else float(self.kills)

    @property
    def avg_latency_ms(self) -> float:
        return (self.latency_sum_ms / self.latency_samples) if self.latency_samples > 0 else 0.0


# ---------------------------------------------------------------------------
# Helpers: repo / arena / roster parsing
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
    search_bases: List[Path] = [root / "target"]
    env_target = os.environ.get("CARGO_TARGET_DIR")
    if env_target:
        search_bases.append(Path(env_target))

    for base in search_bases:
        for profile in ("release", "debug"):
            for exe_name in exe_names:
                candidate = base / profile / exe_name
                if candidate.is_file():
                    return [str(candidate)]

    return ["cargo", "run", "--release", "-p", "tank_arena", "--"]


def parse_roster(raw: str) -> List[RosterEntry]:
    """Parse `Name=spec,Name2=spec2` into a validated list of roster entries."""
    entries: List[RosterEntry] = []
    seen_names: set[str] = set()
    for chunk in raw.split(","):
        item = chunk.strip()
        if not item:
            continue
        if "=" not in item:
            raise ValueError(f"Invalid roster entry '{item}': expected 'Name=spec'")
        name, spec = item.split("=", 1)
        name = name.strip()
        spec = spec.strip()
        if not name or not spec:
            raise ValueError(f"Invalid roster entry '{item}': both Name and spec must be non-empty")
        if name.lower() in seen_names:
            raise ValueError(f"Duplicate bot name in roster: '{name}'")
        seen_names.add(name.lower())
        entries.append(RosterEntry(name=name, spec=spec))
    if len(entries) < 2:
        raise ValueError("Roster must contain at least 2 bots (e.g. 'Master4399=cmd:...,Laika=laika')")
    return entries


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


def compute_scores(rec: MatchRecord) -> Tuple[float, float]:
    """Compute (excitement_score, special_weapon_score) for replay curation."""
    if not rec.ok:
        return (-1e9, -1e9)

    ex = 0.0
    ex += 45.0 * rec.special_kills
    ex += 20.0 * rec.total_kills
    if len(rec.bot_names) >= 3 and rec.total_kills >= 2:
        ex += 25.0
    if rec.total_suicides == 0:
        ex += 20.0
    else:
        ex -= 40.0 * rec.total_suicides

    if 120 <= rec.total_ticks <= 900:
        ex += 25.0
    elif 60 <= rec.total_ticks < 120 or rec.total_ticks > 900:
        ex += 10.0
    else:
        ex -= 10.0

    ex += 12.0 * min(rec.total_crates, 6)
    ex += 6.0 * min(rec.special_shots, 6)
    active_shooters = sum(1 for s in rec.slots if s.shots_fired > 0)
    if active_shooters >= 2:
        ex += 12.0
    if rec.winner_name is not None and not rec.is_draw:
        ex += 35.0
    ex -= 30.0 * rec.total_timeouts

    sp = 0.0
    sp += 80.0 * rec.special_kills
    sp += 18.0 * min(rec.special_shots, 8)
    sp += 15.0 * min(rec.total_crates, 6)
    sp += 12.0 * rec.total_kills
    if rec.total_suicides == 0:
        sp += 15.0
    else:
        sp -= 35.0 * rec.total_suicides
    if 100 <= rec.total_ticks <= 900:
        sp += 20.0
    elif 50 <= rec.total_ticks < 100 or rec.total_ticks > 900:
        sp += 8.0
    if rec.winner_name is not None and not rec.is_draw:
        sp += 35.0
    sp -= 30.0 * rec.total_timeouts

    return (round(ex, 2), round(sp, 2))


def format_weapon_summary_zh(weapon_kills: Dict[str, int]) -> str:
    if not weapon_kills:
        return "无击杀"
    parts: List[str] = []
    for key, count in weapon_kills.items():
        label = WEAPON_LABELS_ZH.get(key.lower(), key)
        parts.append(f"{label}×{count}")
    return " / ".join(parts)


# ---------------------------------------------------------------------------
# Arena round runner
# ---------------------------------------------------------------------------

def run_single_round(
    match_id: int,
    stage: str,
    arena_override: Optional[str],
    root: Path,
    entrants: Sequence[RosterEntry],
    seed: int,
    max_ticks: int,
    timeout_ms: int,
    crate_max: int,
    crate_interval: Optional[float] = None,
    spawn_crate_at_start: bool = False,
    start_weapons: Sequence[str] = (),
    start_equips: Sequence[str] = (),
    replay_out: Optional[Path] = None,
    note: str = "",
) -> MatchRecord:
    t0 = time.perf_counter()
    bot_names = [e.name for e in entrants]
    try:
        arena_cmd = resolve_arena_cmd(arena_override, root)
    except Exception as exc:
        return MatchRecord(
            match_id=match_id,
            stage=stage,
            seed=seed,
            bot_names=bot_names,
            ok=False,
            error=str(exc),
            note=note,
        )

    with tempfile.TemporaryDirectory(prefix="tt_cricket_") as tmpdir:
        telemetry_path = Path(tmpdir) / "telemetry.json"
        cmd: List[str] = [*arena_cmd]
        for entry in entrants:
            cmd.extend(["--bot", entry.spec, "--name", entry.name])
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
        if crate_interval is not None:
            cmd.extend(["--crate-interval", f"{crate_interval:.2f}"])
        if spawn_crate_at_start:
            cmd.append("--spawn-crate-at-start")
        for sw in start_weapons:
            cmd.extend(["--start-weapon", sw])
        for se in start_equips:
            cmd.extend(["--start-equip", se])
        if replay_out is not None:
            cmd.extend(["--replay", str(replay_out)])

        is_cargo = bool(arena_cmd and Path(arena_cmd[0]).stem.lower() == "cargo")
        proc_timeout_s = 300 if is_cargo else max(60, int(max_ticks * max(timeout_ms, 50) / 1000.0) + 30)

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
            return MatchRecord(
                match_id=match_id,
                stage=stage,
                seed=seed,
                bot_names=bot_names,
                ok=False,
                error=f"tank_arena timed out after {proc_timeout_s}s",
                elapsed_s=time.perf_counter() - t0,
                note=note,
            )
        except OSError as exc:
            return MatchRecord(
                match_id=match_id,
                stage=stage,
                seed=seed,
                bot_names=bot_names,
                ok=False,
                error=f"failed to launch tank_arena: {exc}",
                elapsed_s=time.perf_counter() - t0,
                note=note,
            )

        elapsed_s = time.perf_counter() - t0
        if proc.returncode != 0:
            err_tail = (proc.stderr or proc.stdout or "").strip().splitlines()
            short_err = err_tail[-1] if err_tail else f"exit code {proc.returncode}"
            return MatchRecord(
                match_id=match_id,
                stage=stage,
                seed=seed,
                bot_names=bot_names,
                ok=False,
                error=f"tank_arena exited {proc.returncode}: {short_err}",
                elapsed_s=elapsed_s,
                note=note,
            )

        telemetry: Optional[Dict[str, Any]] = None
        if telemetry_path.is_file() and telemetry_path.stat().st_size > 0:
            try:
                telemetry = json.loads(telemetry_path.read_text(encoding="utf-8"))
            except json.JSONDecodeError as exc:
                return MatchRecord(
                    match_id=match_id,
                    stage=stage,
                    seed=seed,
                    bot_names=bot_names,
                    ok=False,
                    error=f"invalid telemetry JSON: {exc}",
                    elapsed_s=elapsed_s,
                    note=note,
                )
        if telemetry is None:
            telemetry = extract_last_json_object(proc.stdout)
        if telemetry is None:
            return MatchRecord(
                match_id=match_id,
                stage=stage,
                seed=seed,
                bot_names=bot_names,
                ok=False,
                error="tank_arena produced neither telemetry file nor JSON stdout",
                elapsed_s=elapsed_s,
                note=note,
            )

        scores = [int(x) for x in (telemetry.get("scores") or [])]
        draws = int(telemetry.get("draws", 0))
        total_ticks = int(telemetry.get("total_ticks", 0))

        # Determine winner
        winner_slot: Optional[int] = None
        if scores and len(scores) >= len(entrants):
            max_s = max(scores[: len(entrants)])
            if max_s > 0 and scores[: len(entrants)].count(max_s) == 1:
                winner_slot = scores[: len(entrants)].index(max_s)

        is_draw = (winner_slot is None) or (draws > 0 and winner_slot is None)
        winner_name = entrants[winner_slot].name if winner_slot is not None else None

        slots: List[SlotMatchStats] = []
        for idx, entry in enumerate(entrants):
            sdata = find_slot_telemetry(telemetry, idx)
            raw_ws = sdata.get("weapon_shots") or {}
            raw_wk = sdata.get("weapon_kills") or {}
            ws = {str(k): int(v) for k, v in raw_ws.items()} if isinstance(raw_ws, dict) else {}
            wk = {str(k): int(v) for k, v in raw_wk.items()} if isinstance(raw_wk, dict) else {}

            won = winner_slot == idx
            lost = (winner_slot is not None) and (winner_slot != idx)
            slots.append(
                SlotMatchStats(
                    slot=idx,
                    name=entry.name,
                    won=won,
                    lost=lost,
                    draw=is_draw,
                    kills=int(sdata.get("kills", 0)),
                    deaths=int(sdata.get("deaths", 0)),
                    suicides=int(sdata.get("suicides", 0)),
                    shots_fired=int(sdata.get("shots_fired", 0)),
                    crates_picked=int(sdata.get("crates_picked", 0)),
                    timeouts=int(sdata.get("timeouts", 0)),
                    avg_latency_ms=float(sdata.get("avg_latency_ms", 0.0)),
                    max_latency_ms=float(sdata.get("max_latency_ms", 0.0)),
                    weapon_shots=ws,
                    weapon_kills=wk,
                )
            )

        saved_replay = replay_out if (replay_out is not None and replay_out.is_file()) else None
        rec = MatchRecord(
            match_id=match_id,
            stage=stage,
            seed=seed,
            bot_names=bot_names,
            ok=True,
            winner_name=winner_name,
            is_draw=is_draw,
            total_ticks=total_ticks,
            slots=slots,
            elapsed_s=elapsed_s,
            replay_path=saved_replay,
            note=note,
        )
        rec.excitement_score, rec.special_score = compute_scores(rec)
        return rec


# ---------------------------------------------------------------------------
# Standings & Leaderboard
# ---------------------------------------------------------------------------

def build_standings(
    roster: Sequence[RosterEntry],
    matches_1v1: Sequence[MatchRecord],
    matches_ffa: Sequence[MatchRecord],
) -> List[BotStanding]:
    table: Dict[str, BotStanding] = {
        e.name: BotStanding(name=e.name, spec=e.spec) for e in roster
    }

    for rec in matches_1v1:
        if not rec.ok:
            continue
        for s in rec.slots:
            st = table.get(s.name)
            if st is None:
                continue
            if s.won:
                st.w1v1 += 1
            elif s.lost:
                st.l1v1 += 1
            else:
                st.d1v1 += 1
            st.kills += s.kills
            st.deaths += s.deaths
            st.suicides += s.suicides
            st.special_kills += s.special_kills
            st.crates_picked += s.crates_picked
            st.timeouts += s.timeouts
            st.latency_sum_ms += s.avg_latency_ms
            st.latency_samples += 1
            st.max_latency_ms = max(st.max_latency_ms, s.max_latency_ms)
            for w, c in s.weapon_kills.items():
                st.weapon_kills[w] = st.weapon_kills.get(w, 0) + c

    for rec in matches_ffa:
        if not rec.ok:
            continue
        for s in rec.slots:
            st = table.get(s.name)
            if st is None:
                continue
            st.ffa_rounds += 1
            if s.won:
                st.ffa_wins += 1
            st.kills += s.kills
            st.deaths += s.deaths
            st.suicides += s.suicides
            st.special_kills += s.special_kills
            st.crates_picked += s.crates_picked
            st.timeouts += s.timeouts
            st.latency_sum_ms += s.avg_latency_ms
            st.latency_samples += 1
            st.max_latency_ms = max(st.max_latency_ms, s.max_latency_ms)
            for w, c in s.weapon_kills.items():
                st.weapon_kills[w] = st.weapon_kills.get(w, 0) + c

    standings = list(table.values())
    standings.sort(
        key=lambda st: (
            -st.win_rate_pct,
            -st.w1v1,
            -st.ffa_wins,
            -st.kd_ratio,
            -st.special_kills,
            st.suicides,
            st.name.lower(),
        )
    )
    return standings


def print_leaderboard(
    standings: Sequence[BotStanding],
    matches_1v1: Sequence[MatchRecord],
    matches_ffa: Sequence[MatchRecord],
    arena_label: str,
    elapsed_total_s: float,
) -> None:
    sep = "=" * 108
    thin = "-" * 108
    print()
    print(sep)
    print("  PURE-4399 CYBER CRICKET TOURNAMENT LEADERBOARD  (1v1 Mirrored Round-Robin + Multi-Bot FFA)")
    print(f"  Arena   : {arena_label}")
    print(
        f"  Matches : {len(matches_1v1)} x 1v1 rounds  |  {len(matches_ffa)} x FFA rounds  |  "
        f"Wall time: {elapsed_total_s:.1f}s"
    )
    print(sep)
    header = (
        f"  {'Rank':<4} {'Bot Name':<16} {'1v1 W-L-D':<11} {'Win%':>6} "
        f"{'Kills':>6} {'Deaths':>6} {'Suic':>5} {'K/D':>6} "
        f"{'SpecK':>6} {'AvgMs':>7} {'TO':>4} {'FFA W':>6}"
    )
    print(header)
    print(thin)
    for rank, st in enumerate(standings, start=1):
        wld = f"{st.w1v1}-{st.l1v1}-{st.d1v1}"
        ffa_str = f"{st.ffa_wins}/{st.ffa_rounds}" if st.ffa_rounds > 0 else "-"
        print(
            f"  #{rank:<3} {st.name:<16} {wld:<11} {st.win_rate_pct:>5.1f}% "
            f"{st.kills:>6} {st.deaths:>6} {st.suicides:>5} {st.kd_ratio:>6.2f} "
            f"{st.special_kills:>6} {st.avg_latency_ms:>7.2f} {st.timeouts:>4} {ffa_str:>6}"
        )
    print(sep)

    # Weapon kill breakdown per bot
    print("  Weapon Kills Breakdown:")
    for st in standings:
        if st.weapon_kills:
            wk_sorted = sorted(st.weapon_kills.items(), key=lambda kv: (-kv[1], kv[0]))
            wk_str = ", ".join(f"{w}:{c}" for w, c in wk_sorted)
        else:
            wk_str = "(none)"
        print(f"    - {st.name:<14}: {wk_str}")
    print()


# ---------------------------------------------------------------------------
# Top-3 Exciting Replay Curation
# ---------------------------------------------------------------------------

def curate_top3_replays(
    curate_dir: Path,
    roster: Sequence[RosterEntry],
    matches_1v1: Sequence[MatchRecord],
    matches_ffa: Sequence[MatchRecord],
    arena_override: Optional[str],
    root: Path,
    base_seed: int,
    max_ticks: int,
    timeout_ms: int,
    stage_tmp_dir: Path,
    next_match_id: int,
) -> List[Dict[str, Any]]:
    curate_dir.mkdir(parents=True, exist_ok=True)
    used_ids: set[int] = set()
    manifest_entries: List[Dict[str, Any]] = []

    def has_replay(r: MatchRecord) -> bool:
        return r.ok and r.replay_path is not None and r.replay_path.is_file()

    # 1) 01_master_vs_laika.ttrep — Best Master4399 vs Laika 1v1 (or best 1v1)
    duel_candidates = [r for r in matches_1v1 if has_replay(r)]
    featured_duels = [
        r for r in duel_candidates
        if {n.lower() for n in r.bot_names} == {"master4399", "laika"}
    ]
    pool_01 = featured_duels if featured_duels else duel_candidates
    best_01: Optional[MatchRecord] = max(pool_01, key=lambda r: r.excitement_score) if pool_01 else None

    if best_01 is not None and best_01.replay_path is not None:
        used_ids.add(best_01.match_id)
        dst_01 = curate_dir / "01_master_vs_laika.ttrep"
        shutil.copy2(best_01.replay_path, dst_01)
        a_name, b_name = best_01.bot_names[0], best_01.bot_names[1]
        if {a_name.lower(), b_name.lower()} == {"master4399", "laika"}:
            title_01 = "巅峰单挑: Master4399 vs Laika"
        else:
            title_01 = f"巅峰单挑: {a_name} vs {b_name}"
        winner_label = best_01.winner_name or "平局"
        wk_zh = format_weapon_summary_zh(best_01.combined_weapon_kills)
        subtitle_01 = (
            f"1v1 镜像赛精选 · 胜者: {winner_label} · 击杀: {best_01.total_kills} ({wk_zh})"
        )
        manifest_entries.append(
            {
                "file": dst_01.name,
                "title": title_01,
                "subtitle": subtitle_01,
                "seed": best_01.seed,
                "ticks": best_01.total_ticks,
            }
        )

    # 2) 02_three_way_melee.ttrep — Best multi-bot FFA melee
    ffa_candidates = [r for r in matches_ffa if has_replay(r) and r.match_id not in used_ids]
    best_02: Optional[MatchRecord] = max(ffa_candidates, key=lambda r: r.excitement_score) if ffa_candidates else None

    if best_02 is not None and best_02.replay_path is not None:
        used_ids.add(best_02.match_id)
        dst_02 = curate_dir / "02_three_way_melee.ttrep"
        shutil.copy2(best_02.replay_path, dst_02)
        n_bots = len(best_02.bot_names)
        title_02 = (
            "三方混战: Master4399 vs Laika vs Starter4399"
            if n_bots == 3 and {n.lower() for n in best_02.bot_names} == {"master4399", "laika", "starter4399"}
            else f"{n_bots}方大乱斗: {' vs '.join(best_02.bot_names)}"
        )
        winner_label = best_02.winner_name or "平局"
        wk_zh = format_weapon_summary_zh(best_02.combined_weapon_kills)
        subtitle_02 = (
            f"多人混战精选 · 胜者: {winner_label} · 击杀: {best_02.total_kills} ({wk_zh})"
        )
        manifest_entries.append(
            {
                "file": dst_02.name,
                "title": title_02,
                "subtitle": subtitle_02,
                "seed": best_02.seed,
                "ticks": best_02.total_ticks,
            }
        )

    # 3) 03_special_weapons_clash.ttrep — Highest special-weapon action round (or curated duel!)
    remaining = [
        r for r in (*matches_1v1, *matches_ffa)
        if has_replay(r) and r.match_id not in used_ids
    ]
    best_03: Optional[MatchRecord] = max(remaining, key=lambda r: r.special_score) if remaining else None

    if best_03 is None or best_03.special_kills == 0:
        print("\n[Curator] Running curated 4399 Special Weapons Clash showcase for 03_special_weapons_clash.ttrep...")
        roster_by_lower = {e.name.lower(): e for e in roster}
        if "master4399" in roster_by_lower and "laika" in roster_by_lower:
            duelists = [roster_by_lower["master4399"], roster_by_lower["laika"]]
        else:
            duelists = list(roster[:2])

        special_presets = [
            (
                base_seed + 9001,
                ("0:laser", "1:homing"),
                ("1:shield",),
                "激光 vs 追踪导弹+护盾",
            ),
            (
                base_seed + 9002,
                ("0:death_ray", "1:frag"),
                ("0:shield",),
                "死光+护盾 vs 破片手雷",
            ),
            (
                base_seed + 9003,
                ("0:homing", "1:gatling"),
                (),
                "追踪导弹 vs 加特林",
            ),
        ]
        special_candidates: List[MatchRecord] = []
        if best_03 is not None:
            special_candidates.append(best_03)

        for idx, (s_seed, s_wpns, s_eqs, s_note) in enumerate(special_presets):
            rep_tmp = stage_tmp_dir / f"special_clash_{idx}.ttrep"
            rec = run_single_round(
                match_id=next_match_id + idx,
                stage="special_clash",
                arena_override=arena_override,
                root=root,
                entrants=duelists,
                seed=s_seed,
                max_ticks=max_ticks,
                timeout_ms=timeout_ms,
                crate_max=4,
                crate_interval=0.5,
                spawn_crate_at_start=True,
                start_weapons=s_wpns,
                start_equips=s_eqs,
                replay_out=rep_tmp,
                note=s_note,
            )
            if has_replay(rec):
                special_candidates.append(rec)
                print(
                    f"  [Special #{idx + 1}] seed={s_seed} ({s_note}) -> "
                    f"winner={rec.winner_name or 'DRAW'} ticks={rec.total_ticks} "
                    f"specKills={rec.special_kills} score={rec.special_score:.1f}",
                    flush=True,
                )

        if special_candidates:
            best_03 = max(special_candidates, key=lambda r: r.special_score)

    if best_03 is not None and best_03.replay_path is not None:
        dst_03 = curate_dir / "03_special_weapons_clash.ttrep"
        shutil.copy2(best_03.replay_path, dst_03)
        winner_label = best_03.winner_name or "平局"
        wk_zh = format_weapon_summary_zh(best_03.combined_weapon_kills)
        title_03 = (
            f"特殊武器决战: {best_03.note}"
            if best_03.note
            else f"特殊武器决战: {' vs '.join(best_03.bot_names)}"
        )
        subtitle_03 = (
            f"4399 经典道具狂欢 · 胜者: {winner_label} · 击杀: {best_03.total_kills} ({wk_zh})"
        )
        manifest_entries.append(
            {
                "file": dst_03.name,
                "title": title_03,
                "subtitle": subtitle_03,
                "seed": best_03.seed,
                "ticks": best_03.total_ticks,
            }
        )

    manifest_path = curate_dir / "manifest.json"
    manifest_payload = {"replays": manifest_entries}
    manifest_path.write_text(
        json.dumps(manifest_payload, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
    )

    print(f"\n[Curator] Curated {len(manifest_entries)} showcase replays into: {curate_dir}")
    for entry in manifest_entries:
        print(
            f"  - {entry['file']} (seed={entry['seed']}, ticks={entry['ticks']}) : "
            f"{entry['title']} | {entry['subtitle']}"
        )
    print(f"  - Manifest written: {manifest_path}")
    return manifest_entries


# ---------------------------------------------------------------------------
# CLI Entrypoint
# ---------------------------------------------------------------------------

def parse_args(argv: Optional[Sequence[str]] = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        prog="cricket_tournament.py",
        description=(
            "Pure-4399 Cyber Cricket Tournament Runner & Top-3 Replay Curator.\n"
            "Stage 1: Mirrored 1v1 Round-Robin (N seeds x 2 swapped sides per pair).\n"
            "Stage 2: Multi-Bot FFA Melee Showcase with rapid weapon crates.\n"
            "Curates the top 3 most exciting `.ttrep` replays + `manifest.json`."
        ),
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument(
        "--roster",
        default=DEFAULT_ROSTER,
        help=(
            "Comma-separated Name=spec bot roster "
            f"(default: {DEFAULT_ROSTER})"
        ),
    )
    parser.add_argument(
        "--rounds-per-pair",
        type=int,
        default=3,
        help="Mirrored seeds per 1v1 pair (plays N seeds x 2 swapped sides; default: 3)",
    )
    parser.add_argument(
        "--ffa-rounds",
        type=int,
        default=4,
        help="Number of multi-bot FFA melee showcase rounds (default: 4)",
    )
    parser.add_argument(
        "--base-seed",
        type=int,
        default=439950,
        help="Deterministic starting RNG seed (default: 439950)",
    )
    parser.add_argument(
        "--max-ticks",
        type=int,
        default=1200,
        help="Maximum ticks per round at 25Hz (default: 1200)",
    )
    parser.add_argument(
        "--timeout-ms",
        type=int,
        default=100,
        help="Per-tick bot subprocess timeout in ms (default: 100)",
    )
    parser.add_argument(
        "--arena",
        default=None,
        help="Optional override path to tank_arena executable",
    )
    parser.add_argument(
        "--curate-dir",
        default="sample_replays",
        help="Output directory for curated top-3 `.ttrep` replays & manifest.json (default: sample_replays)",
    )
    parser.add_argument(
        "--curate",
        action="store_true",
        help="Enable replay curation into --curate-dir (enabled by default unless --no-curate)",
    )
    parser.add_argument(
        "--no-curate",
        action="store_true",
        help="Disable automatic top-3 replay curation",
    )
    parser.add_argument(
        "--json-out",
        default=None,
        help="Optional path to write full JSON tournament report",
    )
    return parser.parse_args(argv)


def main(argv: Optional[Sequence[str]] = None) -> int:
    configure_utf8_stdio()
    args = parse_args(argv)

    if args.rounds_per_pair < 0 or args.ffa_rounds < 0:
        print("Error: --rounds-per-pair and --ffa-rounds must be >= 0", file=sys.stderr)
        return 2
    if args.rounds_per_pair == 0 and args.ffa_rounds == 0:
        print("Error: at least one of --rounds-per-pair or --ffa-rounds must be > 0", file=sys.stderr)
        return 2

    try:
        roster = parse_roster(args.roster)
    except ValueError as exc:
        print(f"Error: {exc}", file=sys.stderr)
        return 2

    root = repo_root()
    try:
        arena_cmd = resolve_arena_cmd(args.arena, root)
    except FileNotFoundError as exc:
        print(f"Error: {exc}", file=sys.stderr)
        return 2
    arena_label = " ".join(arena_cmd)

    do_curate = not args.no_curate and bool(args.curate_dir)
    curate_dir_path: Optional[Path] = None
    if do_curate:
        raw_cd = Path(args.curate_dir)
        curate_dir_path = raw_cd if raw_cd.is_absolute() else (root / raw_cd)

    pairs = list(itertools.combinations(roster, 2))
    total_1v1 = len(pairs) * args.rounds_per_pair * 2
    ffa_entrants_base = roster[:8]

    print("=" * 88)
    print("  PURE-4399 CYBER CRICKET TOURNAMENT")
    print("=" * 88)
    print(f"  Arena   : {arena_label}")
    print(f"  Roster  : {', '.join(f'{e.name} ({e.spec})' for e in roster)}")
    print(
        f"  Plan    : Stage 1 = {len(pairs)} pairs x {args.rounds_per_pair} seeds x 2 sides "
        f"({total_1v1} rounds) | Stage 2 = {args.ffa_rounds} FFA rounds"
    )
    print(f"  Curation: {'ENABLED -> ' + str(curate_dir_path) if curate_dir_path else 'DISABLED'}")
    print("=" * 88, flush=True)

    t_start = time.perf_counter()
    matches_1v1: List[MatchRecord] = []
    matches_ffa: List[MatchRecord] = []
    curated_manifest: List[Dict[str, Any]] = []
    match_counter = 1

    with tempfile.TemporaryDirectory(prefix="tt_tournament_replays_") as stage_tmp:
        stage_tmp_path = Path(stage_tmp)

        # ------------------------------------------------------------------
        # Stage 1: Mirrored 1v1 Round-Robin
        # ------------------------------------------------------------------
        if args.rounds_per_pair > 0:
            print("\n[Stage 1] Mirrored 1v1 Round-Robin (--crate-max 3)")
            for pair_idx, (a, b) in enumerate(pairs):
                print(f"  Pair {pair_idx + 1}/{len(pairs)}: {a.name} vs {b.name}")
                for s_idx in range(args.rounds_per_pair):
                    seed = args.base_seed + pair_idx * 100 + s_idx
                    for side, duo in enumerate(((a, b), (b, a))):
                        rep_out = (stage_tmp_path / f"m{match_counter:04d}_1v1.ttrep") if do_curate else None
                        rec = run_single_round(
                            match_id=match_counter,
                            stage="1v1",
                            arena_override=args.arena,
                            root=root,
                            entrants=duo,
                            seed=seed,
                            max_ticks=args.max_ticks,
                            timeout_ms=args.timeout_ms,
                            crate_max=3,
                            replay_out=rep_out,
                        )
                        match_counter += 1
                        matches_1v1.append(rec)
                        if rec.ok:
                            wk = ", ".join(f"{k}:{v}" for k, v in rec.combined_weapon_kills.items()) or "-"
                            print(
                                f"    seed={seed} side={side} ({duo[0].name} vs {duo[1].name}) -> "
                                f"winner={rec.winner_name or 'DRAW':<12} ticks={rec.total_ticks:>4} "
                                f"crates={rec.total_crates} kills=[{wk}]",
                                flush=True,
                            )
                        else:
                            print(
                                f"    seed={seed} side={side} -> ERROR: {rec.error}",
                                flush=True,
                            )

        # ------------------------------------------------------------------
        # Stage 2: Multi-Bot FFA Melee Showcase
        # ------------------------------------------------------------------
        if args.ffa_rounds > 0:
            print(
                f"\n[Stage 2] {len(ffa_entrants_base)}-Way FFA Melee Showcase "
                f"(--crate-max 4 --crate-interval 0.75)"
            )
            n_ffa = len(ffa_entrants_base)
            for ffa_idx in range(args.ffa_rounds):
                seed = args.base_seed + 1000 + ffa_idx
                shift = ffa_idx % n_ffa
                rotated = ffa_entrants_base[shift:] + ffa_entrants_base[:shift]
                rep_out = (stage_tmp_path / f"m{match_counter:04d}_ffa.ttrep") if do_curate else None
                rec = run_single_round(
                    match_id=match_counter,
                    stage="ffa",
                    arena_override=args.arena,
                    root=root,
                    entrants=rotated,
                    seed=seed,
                    max_ticks=args.max_ticks,
                    timeout_ms=args.timeout_ms,
                    crate_max=4,
                    crate_interval=0.75,
                    spawn_crate_at_start=True,
                    replay_out=rep_out,
                )
                match_counter += 1
                matches_ffa.append(rec)
                if rec.ok:
                    wk = ", ".join(f"{k}:{v}" for k, v in rec.combined_weapon_kills.items()) or "-"
                    print(
                        f"    FFA #{ffa_idx + 1}/{args.ffa_rounds} seed={seed} -> "
                        f"winner={rec.winner_name or 'DRAW':<12} ticks={rec.total_ticks:>4} "
                        f"crates={rec.total_crates} kills=[{wk}]",
                        flush=True,
                    )
                else:
                    print(f"    FFA #{ffa_idx + 1}/{args.ffa_rounds} seed={seed} -> ERROR: {rec.error}", flush=True)

        # ------------------------------------------------------------------
        # Leaderboard & Curation
        # ------------------------------------------------------------------
        elapsed_total = time.perf_counter() - t_start
        standings = build_standings(roster, matches_1v1, matches_ffa)
        print_leaderboard(
            standings=standings,
            matches_1v1=matches_1v1,
            matches_ffa=matches_ffa,
            arena_label=arena_label,
            elapsed_total_s=elapsed_total,
        )

        if do_curate and curate_dir_path is not None:
            curated_manifest = curate_top3_replays(
                curate_dir=curate_dir_path,
                roster=roster,
                matches_1v1=matches_1v1,
                matches_ffa=matches_ffa,
                arena_override=args.arena,
                root=root,
                base_seed=args.base_seed,
                max_ticks=args.max_ticks,
                timeout_ms=args.timeout_ms,
                stage_tmp_dir=stage_tmp_path,
                next_match_id=match_counter,
            )

    if args.json_out:
        json_out_path = Path(args.json_out).expanduser().resolve()
        json_out_path.parent.mkdir(parents=True, exist_ok=True)
        payload: Dict[str, Any] = {
            "tool": "cricket_tournament",
            "arena": arena_label,
            "config": {
                "roster": [{"name": e.name, "spec": e.spec} for e in roster],
                "rounds_per_pair": args.rounds_per_pair,
                "ffa_rounds": args.ffa_rounds,
                "base_seed": args.base_seed,
                "max_ticks": args.max_ticks,
                "timeout_ms": args.timeout_ms,
                "curate_dir": str(curate_dir_path) if curate_dir_path else None,
            },
            "elapsed_s": round(time.perf_counter() - t_start, 3),
            "leaderboard": [
                {
                    "rank": idx,
                    "name": st.name,
                    "spec": st.spec,
                    "w1v1": st.w1v1,
                    "l1v1": st.l1v1,
                    "d1v1": st.d1v1,
                    "win_rate_pct": round(st.win_rate_pct, 2),
                    "ffa_wins": st.ffa_wins,
                    "ffa_rounds": st.ffa_rounds,
                    "kills": st.kills,
                    "deaths": st.deaths,
                    "suicides": st.suicides,
                    "kd_ratio": round(st.kd_ratio, 2),
                    "special_kills": st.special_kills,
                    "crates_picked": st.crates_picked,
                    "avg_latency_ms": round(st.avg_latency_ms, 2),
                    "max_latency_ms": round(st.max_latency_ms, 2),
                    "timeouts": st.timeouts,
                    "weapon_kills": st.weapon_kills,
                }
                for idx, st in enumerate(standings, start=1)
            ],
            "curated_replays": curated_manifest,
            "matches": [
                {
                    "match_id": m.match_id,
                    "stage": m.stage,
                    "seed": m.seed,
                    "bots": m.bot_names,
                    "ok": m.ok,
                    "error": m.error,
                    "winner": m.winner_name,
                    "is_draw": m.is_draw,
                    "total_ticks": m.total_ticks,
                    "total_kills": m.total_kills,
                    "special_kills": m.special_kills,
                    "crates_picked": m.total_crates,
                    "excitement_score": m.excitement_score,
                    "special_score": m.special_score,
                    "weapon_kills": m.combined_weapon_kills,
                    "elapsed_s": round(m.elapsed_s, 3),
                }
                for m in (*matches_1v1, *matches_ffa)
            ],
        }
        json_out_path.write_text(
            json.dumps(payload, indent=2, ensure_ascii=False) + "\n",
            encoding="utf-8",
        )
        print(f"\nJSON tournament report written to: {json_out_path}")

    errors = sum(1 for m in (*matches_1v1, *matches_ffa) if not m.ok)
    return 0 if errors == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
