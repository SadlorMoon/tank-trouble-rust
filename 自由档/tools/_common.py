"""Shared helpers for offline Tank Trouble (Pure-4399) benchmark scripts.

Zero external dependencies (Python 3.9+ stdlib only).
"""

from __future__ import annotations

import contextlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import uuid
from pathlib import Path
from typing import Any, Dict, Iterator, List, Optional, Sequence, Tuple




def configure_utf8_stdio() -> None:
    """Ensure clean UTF-8 output on Windows PowerShell / cmd consoles."""
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            try:
                stream.reconfigure(encoding="utf-8", errors="replace")
            except Exception:
                pass


@contextlib.contextmanager
def work_dir(prefix: str = "tt_", dir: Optional[os.PathLike] = None) -> Iterator[str]:
    """Scratch directory with ordinary permissions, removed afterwards.

    Replaces tempfile.TemporaryDirectory: since Python 3.12.4 on Windows its 0o700
    directory gets an owner-only ACL, which some sandboxes then refuse to open
    ("[WinError 5] 拒绝访问", third blind test). This one inherits the parent's ACL.
    """
    base = Path(dir) if dir is not None else Path(tempfile.gettempdir())
    base.mkdir(parents=True, exist_ok=True)
    while True:
        path = base / f"{prefix}{uuid.uuid4().hex[:12]}"
        try:
            path.mkdir()
            break
        except FileExistsError:
            continue
    try:
        yield str(path)
    finally:
        shutil.rmtree(path, ignore_errors=True)


def repo_root() -> Path:
    """Source uses tools/benchmarks/, a standalone SDK uses tools/."""
    parent = Path(__file__).resolve().parent
    return parent.parent.parent if parent.name == "benchmarks" else parent.parent


def target_dirs(root: Path) -> List[Path]:
    """Cargo build folders to look in, newest-intended first: an explicit
    CARGO_TARGET_DIR (what `cargo build` just wrote), then the repo's own target."""
    dirs: List[Path] = []
    env_target = os.environ.get("CARGO_TARGET_DIR")
    if env_target:
        p = Path(env_target)
        dirs.append(p if p.is_absolute() else (Path.cwd() / p).resolve())
    default = root / "target"
    if default not in dirs:
        dirs.append(default)
    return dirs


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

    for base in target_dirs(root):
        for profile in ("release", "debug"):
            for exe_name in exe_names:
                candidate = base / profile / exe_name
                if candidate.is_file():
                    return [str(candidate)]

    return ["cargo", "run", "--release", "-p", "tank_arena", "--"]


def derive_bot_name(bot_spec: str, fallback: str = "Candidate") -> str:
    """Derive a clean display name from a `--bot` spec string."""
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
    """Look up per-slot telemetry entry by `slot` id (falling back to list index)."""
    per_slot = telemetry.get("per_slot")
    if isinstance(per_slot, list):
        for entry in per_slot:
            if isinstance(entry, dict) and entry.get("slot") == slot:
                return entry
        if 0 <= slot < len(per_slot) and isinstance(per_slot[slot], dict):
            return per_slot[slot]
    return {}


# User decision 2026-12-16: a few timeouts do not decide a game (each one already reuses
# the previous tick's keys). Timeouts make a seat faulty only past 1 % of the game's ticks,
# rounded up; a crash or an invalid reply still does at once.
TIMEOUT_SHARE = 100


def allowed_timeouts(telemetry: Dict[str, Any]) -> int:
    ticks = telemetry.get("total_ticks")
    return -(-ticks // TIMEOUT_SHARE) if type(ticks) is int and ticks > 0 else 0


def classify_round(telemetry: Dict[str, Any], seats: int,
                   candidate: Optional[int] = None) -> Tuple[str, List[Dict[str, Any]]]:
    """Assess every seat before scoring. In a symmetric tournament there is no candidate."""
    rows = telemetry.get("per_slot")
    scores = telemetry.get("scores")
    if (not isinstance(rows, list) or len(rows) != seats or
            not isinstance(scores, list) or len(scores) != seats or
            any(type(s) is not int or s < 0 for s in scores) or
            not all(isinstance(r, dict) and type(r.get("slot")) is int for r in rows) or
            {r["slot"] for r in rows} != set(range(seats))):
        return "invalid", [{"error": "missing or malformed seats/scores"}]
    faults = []
    allowed = allowed_timeouts(telemetry)
    for row in rows:
        if ("crashed_at" not in row or
                any(type(row.get(k)) is not int or row[k] < 0
                    for k in ("invalid_replies", "timeouts"))):
            return "invalid", [{"error": "missing or malformed seat health", "slot": row["slot"]}]
        if row["crashed_at"] is not None or row["invalid_replies"] or row["timeouts"] > allowed:
            fault = {k: row.get(k) for k in
                     ("slot", "crashed_at", "invalid_replies", "timeouts", "end_status")}
            if row["timeouts"]:
                # [round, tick, ms until the late reply came or None]: a few ms over the limit
                # points at the bot, hundreds of ms or several seats at once at a busy machine.
                ticks = row.get("first_timeout_ticks") or []
                late = list(row.get("first_timeout_reply_ms") or []) + [None] * len(ticks)
                fault["late_replies"] = [[r, t, ms] for (r, t), ms in zip(ticks[:5], late)]
            faults.append(fault)
    if not faults:
        return "normal", faults
    if len(faults) == 1 and (candidate is None or faults[0]["slot"] == candidate):
        return "forfeit", faults
    return "invalid", faults


def end_warnings(telemetry: Dict[str, Any]) -> List[Dict[str, Any]]:
    """Seats that were slow or broken in the 500 ms end window.

    The round is already decided by then, so this never changes the score; it is
    reported as a warning only (user decision 2026-12-13).
    """
    rows = telemetry.get("per_slot") if isinstance(telemetry, dict) else None
    if not isinstance(rows, list):
        return []
    return [{"slot": r.get("slot"), "end_status": r.get("end_status")} for r in rows
            if isinstance(r, dict) and r.get("end_status") not in (None, "ok")]


def pair_status(pair) -> str:
    if len(pair) != 2 or not all(r.ok for r in pair):
        return "incomplete"
    return "forfeit" if any(r.status == "forfeit" for r in pair) else "normal"


def parse_int_map(raw: Any) -> Dict[str, int]:
    """Convert a JSON weapon-count mapping into `{str: int}` safely."""
    if isinstance(raw, dict):
        return {str(k): int(v) for k, v in raw.items()}
    return {}


def compute_proc_timeout(
    arena_cmd: Sequence[str],
    max_ticks: int,
    timeout_ms: Optional[int],
    min_timeout_s: int = 60,
    pad_s: int = 30,
) -> int:
    """Compute a generous subprocess timeout for a single `tank_arena` run."""
    is_cargo = bool(arena_cmd and Path(arena_cmd[0]).stem.lower() == "cargo")
    if is_cargo:
        return 300
    return max(min_timeout_s, int(max_ticks * max(timeout_ms or 0, 50) / 1000.0) + pad_s)


def run_arena_telemetry(
    cmd: Sequence[str],
    cwd: Path,
    telemetry_path: Path,
    proc_timeout_s: int,
) -> Tuple[Optional[Dict[str, Any]], Optional[str]]:
    """Run a `tank_arena` command and load its telemetry JSON (file or stdout fallback).

    Returns `(telemetry_dict, None)` on success, or `(None, error_message)` on failure.
    """
    try:
        proc = subprocess.run(
            list(cmd),
            cwd=str(cwd),
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=proc_timeout_s,
        )
    except subprocess.TimeoutExpired:
        return None, f"tank_arena timed out after {proc_timeout_s}s"
    except OSError as exc:
        return None, f"failed to launch tank_arena: {exc}"

    if proc.returncode != 0:
        err_tail = (proc.stderr or proc.stdout or "").strip().splitlines()
        short_err = err_tail[-1] if err_tail else f"exit code {proc.returncode}"
        return None, f"tank_arena exited {proc.returncode}: {short_err}"

    telemetry: Optional[Dict[str, Any]] = None
    if telemetry_path.is_file() and telemetry_path.stat().st_size > 0:
        try:
            telemetry = json.loads(telemetry_path.read_text(encoding="utf-8"))
        except json.JSONDecodeError as exc:
            return None, f"invalid telemetry JSON: {exc}"
    if telemetry is None:
        telemetry = extract_last_json_object(proc.stdout)
    if telemetry is None:
        return None, "tank_arena produced neither telemetry file nor JSON stdout"

    return telemetry, None
