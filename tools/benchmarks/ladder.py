#!/usr/bin/env python3
"""T5 本机天梯：池里的 bot 在本机自动循环对战，按模式分榜算积分，每局存录像。

只跑操作者亲自放进 pool/ 的代码。没有沙箱：复制目录只为可复现，不是隔离。
不上传、不联网、不公开；成绩、录像和代码都只留在天梯目录里。

用法（主仓在仓库根运行）：
  python tools/benchmarks/ladder.py init  --dir ladder
  python tools/benchmarks/ladder.py run   --dir ladder [--fixtures N] [--arena PATH]
  python tools/benchmarks/ladder.py scan  --dir ladder
  python tools/benchmarks/ladder.py board --dir ladder

天梯目录：
  ladder.json   设置（全部有默认值，改完下次 run 生效；积分每次按全部历史重算）
  pool/<文件夹>/ 每个 bot 一个文件夹，含 bot.json（name、author、version、command）
  objects/      冻结的源码快照，按内容哈希存放
  matches/      每局一个目录：result.json、telemetry.json、replay.ttrep
  state.json    版本登记；leaderboard.json / leaderboard.md 是当前排行
Python 3.9+，只用标准库。
"""
from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import random
import re
import secrets
import shutil
import subprocess
import sys
import time

from _common import classify_round, configure_utf8_stdio, end_warnings, repo_root, resolve_arena_cmd, work_dir
from train_4399 import file_index, identity, load, locked, save

MODES = {
    "classic": ["--mode", "classic"],
    "brawl": ["--mode", "brawl"],
    "item-same": ["--mode", "item", "--item-mode", "same"],
    "item-different": ["--mode", "item", "--item-mode", "different"],
    "2v2-classic": ["--mode", "classic"],
    "2v2-brawl": ["--mode", "brawl"],
    "3v3-classic": ["--mode", "classic"],
    "3v3-brawl": ["--mode", "brawl"],
    "4v4-classic": ["--mode", "classic"],
    "4v4-brawl": ["--mode", "brawl"],
}
MODE_TEAM_SIZE = {
    "classic": 1,
    "brawl": 1,
    "item-same": 1,
    "item-different": 1,
    "2v2-classic": 2,
    "2v2-brawl": 2,
    "3v3-classic": 3,
    "3v3-brawl": 3,
    "4v4-classic": 4,
    "4v4-brawl": 4,
}
MODE_NAMES = {
    "classic": "经典",
    "brawl": "乱斗",
    "item-same": "道具战·相同",
    "item-different": "道具战·不同",
    "2v2-classic": "2v2 经典",
    "2v2-brawl": "2v2 乱斗",
    "3v3-classic": "3v3 经典",
    "3v3-brawl": "3v3 乱斗",
    "4v4-classic": "4v4 经典",
    "4v4-brawl": "4v4 乱斗",
}
ANCHOR = "laika"
STANDARD_TIMEOUT_MS = 25

# Every value is a default the user may change in ladder.json (user decision 2026-12-13:
# scoring, modes, cadence and version policy are open, so they are settings, not rules).
DEFAULTS = {
    "modes": ["classic"],
    "seeds_per_fixture": 1,
    "fixtures_per_run": None,
    "parallel": None,
    "anchor": {"enabled": True, "rating": 1500},
    "rating": {"initial": 1500, "k": 16, "k_provisional": 32, "provisional_games": 30},
    "new_version": "inherit",
    "timeout_ms": None,
    "keep_replays": None,
    "max_seconds_per_game": 180,
}


# ---------------------------------------------------------------------------
# Settings and pool
# ---------------------------------------------------------------------------

def merged(defaults, override):
    out = dict(defaults)
    for key, value in (override or {}).items():
        if key not in defaults:
            raise ValueError(f"ladder.json 有不认识的设置：{key}")
        if isinstance(defaults[key], dict) and isinstance(value, dict):
            out[key] = merged(defaults[key], value)
        else:
            out[key] = value
    return out


def settings(directory):
    path = directory / "ladder.json"
    cfg = merged(DEFAULTS, load(path) if path.is_file() else {})
    if not cfg["modes"] or any(m not in MODES for m in cfg["modes"]) or len(set(cfg["modes"])) != len(cfg["modes"]):
        raise ValueError("modes 只能从 " + "、".join(MODES) + " 里选，至少一个、不重复")
    for key in ("seeds_per_fixture", "max_seconds_per_game"):
        if type(cfg[key]) is not int or cfg[key] < 1:
            raise ValueError(f"{key} 必须是正整数")
    for key in ("fixtures_per_run", "parallel", "keep_replays", "timeout_ms"):
        if cfg[key] is not None and (type(cfg[key]) is not int or cfg[key] < (0 if key == "keep_replays" else 1)):
            raise ValueError(f"{key} 必须是 null 或正整数")
    if cfg["new_version"] not in ("inherit", "reset"):
        raise ValueError("new_version 只能是 inherit（新版本接着旧版本的分）或 reset（从初始分开始）")
    r = cfg["rating"]
    if any(not isinstance(r[k], (int, float)) or r[k] < 0 for k in r) or r["provisional_games"] != int(r["provisional_games"]):
        raise ValueError("rating 里的数值必须是非负数")
    if not isinstance(cfg["anchor"].get("enabled"), bool) or not isinstance(cfg["anchor"].get("rating"), (int, float)):
        raise ValueError("anchor 要写成 {\"enabled\": true/false, \"rating\": 数字}")
    return cfg


def parse_command(raw):
    """bot.json command: a list, or one string split like tank_arena does. No shell."""
    if isinstance(raw, list) and raw and all(isinstance(a, str) and a for a in raw):
        args = list(raw)
    elif isinstance(raw, str) and raw.strip() and raw.count('"') % 2 == 0:
        args = [t.strip('"') for t in re.findall(r'"[^"]*"|[^"\s]+', raw)]
    else:
        raise ValueError("bot.json 缺少 command，例 [\"python\", \"bot.py\"]")
    if any(c in a for a in args for c in '"\r\n\0'):
        raise ValueError("command 里不能有引号或换行")
    return args


def command_text(args):
    return " ".join(f'"{a}"' if any(c.isspace() for c in a) else a for a in args)


def entry_index(args):
    """Index of the program file: after an interpreter and its flags, else the command itself."""
    entry = 1 if re.fullmatch(r"(?:python(?:3(?:\.\d+)?)?|py|node|deno|bun|luajit)(?:\.exe)?",
                               Path(args[0]).name, re.IGNORECASE) else 0
    while entry < len(args) and args[entry].startswith("-"):
        entry += 1
    return entry


def relative(path):
    text = Path(path).as_posix()
    return text[2:] if text.startswith("./") else text


def check_entry(args, files):
    """The entry program must be inside the frozen folder, e.g. python bot.py, node bot.js, ./bot."""
    entry = entry_index(args)
    if (entry >= len(args) or relative(args[entry]) not in files
            or any(Path(a).is_absolute() or ".." in Path(a).parts for a in args[entry:])):
        raise ValueError("入口要用文件夹里的相对路径，例 python bot.py、node bot.js 或 ./bot")
    return entry


def executable_files(root, files):
    """POSIX execute bits are part of a version: chmod +x alone must make a new version."""
    if os.name == "nt":
        return []
    return sorted(rel for rel in files if os.stat(root / rel).st_mode & 0o111)


def version_id(files, cmd, executables):
    if executables is None:  # versions frozen before execute bits were recorded
        return identity(files, cmd)
    return identity({"files": files, "executable": executables}, cmd)


def read_bot(folder):
    manifest = folder / "bot.json"
    if not manifest.is_file() or manifest.is_symlink() or manifest.stat().st_size > 16 * 1024:
        raise ValueError("缺少 bot.json（最多 16 KiB）")
    info = load(manifest)
    if not isinstance(info, dict):
        raise ValueError("bot.json 不是对象")
    args = parse_command(info.get("command"))
    files = file_index(folder)
    entry = check_entry(args, files)
    executables = executable_files(folder, files)
    if entry == 0 and os.name != "nt" and relative(args[0]) not in executables:
        raise ValueError(f"{args[0]} 没有可执行权限（chmod +x），或改用解释器启动")
    cmd = command_text(args)
    text = lambda k: str(info.get(k) or "")[:32]
    return dict(id=version_id(files, cmd, executables), cmd=cmd, files=files, executable=executables,
                name=text("name") or folder.name, author=text("author"), version=text("version"))


def freeze(directory, folder, bot):
    dest = directory / "objects" / bot["id"]
    if dest.is_dir():
        return
    dest.parent.mkdir(parents=True, exist_ok=True)
    with work_dir(dir=dest.parent) as tmp:
        copy = Path(tmp) / "payload"
        for rel in bot["files"]:
            (copy / rel).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(folder / rel, copy / rel)
        if file_index(copy) != bot["files"] or executable_files(copy, bot["files"]) != bot["executable"]:
            raise ValueError("复制时文件变了，请等改完再运行")
        copy.rename(dest)


def frozen(directory, entry):
    src = directory / "objects" / entry["id"]
    executables = entry.get("executable")
    if (not src.is_dir() or file_index(src) != entry["files"]
            or (executables is not None and executable_files(src, entry["files"]) != executables)
            or version_id(entry["files"], entry["cmd"], executables) != entry["id"]):
        raise ValueError(f"{entry['key']} 的冻结快照被改动过，已停止")
    return src


def blank_state():
    return {"format": 2, "bots": {}, "versions": {}, "games": {}, "next_match": 1, "next_fixture": 1}


def scan(directory, state):
    """Register new or changed folders as new versions.

    A folder that can't be read is paused: it plays no game until it is fixed, and its record stays.
    A missing folder retires its bot. Returns (bot, what, detail) rows; what is one of
    新加入 / 新版本 / 恢复 / 暂停 / 跳过 / 退出.
    """
    pool = directory / "pool"
    pool.mkdir(parents=True, exist_ok=True)
    report = []
    seen = set()
    for folder in sorted(p for p in pool.iterdir() if p.is_dir() and not p.name.startswith(".")):
        name = folder.name
        if name.lower() == ANCHOR or not re.fullmatch(r"[A-Za-z0-9_\-]{1,40}", name):
            report.append((name, "跳过", "文件夹名只用字母、数字、_、-，且不能叫 laika；没有参赛"))
            continue
        seen.add(name)
        record = state["bots"].get(name)
        current = state["versions"].get(record["current"]) if record and record["current"] else None
        try:
            bot = read_bot(folder)
        except (ValueError, OSError, json.JSONDecodeError) as exc:
            if current:
                current["active"] = False
                current["paused"] = str(exc)
                report.append((name, "暂停", f"{exc}；{current['key']} 这次不参赛，成绩保留，改好后自动恢复"))
            else:
                report.append((name, "跳过", f"{exc}；没有参赛"))
            continue
        if current and current["id"] == bot["id"]:
            if not current["active"]:
                current["active"] = True
                current.pop("paused", None)
                report.append((name, "恢复", current["key"]))
            continue
        old = next((state["versions"][k] for k in (record or {}).get("versions", [])
                    if state["versions"][k]["id"] == bot["id"]), None)
        freeze(directory, folder, bot)
        if current:
            current["active"] = False
            current.pop("paused", None)
        record = state["bots"].setdefault(name, {"current": None, "versions": []})
        if old:  # went back to an earlier version: reuse it instead of minting a copy
            old["active"] = True
            old.pop("paused", None)
            record["current"] = old["key"]
            report.append((name, "恢复", f"{old['key']}（换回旧版本）"))
            continue
        n = len(record["versions"]) + 1
        key = f"{name}@{n}"
        state["versions"][key] = dict(bot, key=key, bot=name, n=n, active=True,
                                      previous=record["current"], added_at=int(time.time()))
        record["versions"].append(key)
        record["current"] = key
        report.append((name, "新版本" if current else "新加入", f"{key}  {bot['cmd']}"))
    for name, record in state["bots"].items():
        current = state["versions"].get(record["current"]) if record["current"] else None
        if name not in seen and current and (current["active"] or current.get("paused")):
            current["active"] = False
            current.pop("paused", None)
            report.append((name, "退出", "pool 里没有这个文件夹了，成绩保留"))
    return report


# ---------------------------------------------------------------------------
# Matches. Only games this ladder scheduled (state["games"]) are ever read or cleaned;
# anything else under matches/ is left alone.
# ---------------------------------------------------------------------------

GAME_FILES = ("result.json", "result.writing", "telemetry.json", "replay.ttrep")
RATED = ("normal", "forfeit")


def game_dir(directory, game_id):
    return directory / "matches" / f"{int(game_id):06d}"


def adopt_format1(directory, state):
    """Ladders made by the first version kept no game list: adopt their own numbered results."""
    if "games" in state:
        return
    state["games"] = {}
    state.setdefault("next_fixture", 1)
    for path in sorted((directory / "matches").glob("*/result.json")):
        if not re.fullmatch(r"\d{6}", path.parent.name):
            continue
        try:
            row = load(path)
        except (OSError, json.JSONDecodeError):
            continue
        if isinstance(row, dict) and row.get("id") == int(path.parent.name):
            state["games"][str(row["id"])] = dict(id=row["id"], fixture=None, mode=row["mode"],
                                                  seed=row["seed"], seats=row["seats"], state="done")
    state["format"] = 2


def results(directory, state):
    rows = []
    for key, game in state["games"].items():
        if game["state"] != "done":
            continue
        try:
            row = load(game_dir(directory, key) / "result.json")
        except (OSError, json.JSONDecodeError):
            continue
        if isinstance(row, dict) and row.get("id") == game["id"]:
            rows.append(row)
    return sorted(rows, key=lambda r: r["id"])


def tidy_game_dir(folder):
    """Remove only the files a game writes; keep the folder if anything else is in it."""
    for name in GAME_FILES:
        (folder / name).unlink(missing_ok=True)
    try:
        folder.rmdir()
    except OSError:
        return folder.exists()
    return False


def resume_pending(directory, state, report):
    """Unfinished games from an interrupted run: keep any that did finish, replay the rest
    with the same seed and seats so each pair of sides stays complete."""
    again = []
    for key, game in sorted(state["games"].items(), key=lambda kv: kv[1]["id"]):
        if game["state"] != "pending":
            continue
        folder = game_dir(directory, key)
        if (folder / "result.json").is_file():
            game["state"] = "done"
            continue
        if folder.exists() and tidy_game_dir(folder):
            report.append((folder.name, "留下", "这局没打完，目录里有不认识的文件，没有删"))
        game["state"] = "dropped"
        if all(k == ANCHOR or state["versions"].get(k, {}).get("active") for k in game["seats"]):
            again.append({k: game[k] for k in ("fixture", "mode", "seed", "seats")})
    return again


def entrants(state, cfg):
    keys = sorted(k for k, v in state["versions"].items() if v["active"])
    return keys + ([ANCHOR] if cfg["anchor"]["enabled"] else [])


def plan(state, cfg, history, limit, rng):
    """Fewest rated games between the pair in that mode go first, so every pair keeps up."""
    players = entrants(state, cfg)
    played = {}
    for row in history:
        if row["status"] in RATED:
            pair = (row["mode"],) + tuple(sorted(row["seats"]))
            played[pair] = played.get(pair, 0) + 1
    fixtures = []
    for mode in cfg["modes"]:
        for i, a in enumerate(players):
            for b in players[i + 1:]:
                fixtures.append((played.get((mode,) + tuple(sorted((a, b))), 0), rng.random(), mode, a, b))
    fixtures.sort()
    if limit is not None:
        fixtures = fixtures[:limit]
    games = []
    for _, _, mode, a, b in fixtures:
        for _ in range(cfg["seeds_per_fixture"]):
            fixture = state["next_fixture"]
            state["next_fixture"] += 1
            seed = secrets.randbits(48)
            games.append(dict(fixture=fixture, mode=mode, seed=seed, seats=[a, b]))
            games.append(dict(fixture=fixture, mode=mode, seed=seed, seats=[b, a]))
    return games


def assign_ids(directory, state, games):
    """Ids never reuse a folder that already exists, whoever made it."""
    next_id = max([state["next_match"]] + [g["id"] + 1 for g in state["games"].values()])
    for game in games:
        while game_dir(directory, next_id).exists():
            next_id += 1
        game["id"] = next_id
        state["games"][str(next_id)] = dict(game, state="pending")
        next_id += 1
    state["next_match"] = next_id


def expanded_seats(game):
    """Expand [team0_key, team1_key] into per-slot keys for 1v1 / 2v2 / 3v3 / 4v4."""
    k = MODE_TEAM_SIZE.get(game["mode"], 1)
    return [game["seats"][0]] * k + [game["seats"][1]] * k


def arena_argv(binary, game, work, versions, cfg, telemetry, replay):
    k = MODE_TEAM_SIZE.get(game["mode"], 1)
    argv = list(binary) + ["--seed", str(game["seed"]), "--rounds", "1", "--json",
                           "--telemetry", str(telemetry), "--replay", str(replay)] + MODES[game["mode"]]
    for slot, key in enumerate(expanded_seats(game)):
        if key == ANCHOR:
            argv += ["--bot", ANCHOR]
        else:
            argv += ["--bot", "cmd:" + versions[key]["cmd"], "--bot-dir", f"{slot}:{work / str(slot)}"]
    if k > 1:
        teams = ",".join(["0"] * k + ["1"] * k)
        argv += ["--teams", teams, "--spread-spawns"]
    if cfg["timeout_ms"] is not None:
        argv += ["--timeout-ms", str(cfg["timeout_ms"])]
    return argv


def check_telemetry(doc, game, cfg):
    rules = doc["effective_rules"]
    mode = MODES[game["mode"]]
    k = MODE_TEAM_SIZE.get(game["mode"], 1)
    wanted_item = mode[3] if len(mode) > 2 else None
    budget = cfg["timeout_ms"] or STANDARD_TIMEOUT_MS
    if (doc["seed"] != game["seed"] or doc["rounds"] != 1 or len(doc["scores"]) != 2 * k
            or rules["mode"] != mode[1] or rules["item_mode"] != wanted_item
            or doc["thinking_budget"].get("timeout_ms") != budget):
        raise ValueError("遥测里的种子、模式、局数或思考时间和安排不符")


def resolve_team_outcome(status, faults, scores, k):
    """Map per-slot faults/scores to team-level (status, winner) for 1v1/2v2/3v3/4v4.

    If multiple slots on the *same* team fault (e.g. 2+ cars on team 1 time out in 4v4),
    that team forfeits rather than escaping via `invalid`. Only faults on both teams
    (or unattributed system faults) invalidate the game.
    """
    if faults:
        if all(isinstance(f, dict) and isinstance(f.get("slot"), int) and "error" not in f for f in faults):
            bad_teams = {0 if f["slot"] < k else 1 for f in faults}
            if len(bad_teams) == 1:
                return "forfeit", 1 - next(iter(bad_teams))
        return "invalid", None
    if status == "normal":
        s0 = sum(scores[:k])
        s1 = sum(scores[k:])
        if s0 != s1:
            return "normal", (0 if s0 > s1 else 1)
        return "normal", None
    return status, None


def play(directory, binary, game, versions, cfg):
    folder = game_dir(directory, game["id"])
    folder.mkdir(parents=True)
    telemetry = folder / "telemetry.json"
    replay = folder / "replay.ttrep"
    k = MODE_TEAM_SIZE.get(game["mode"], 1)
    slots = expanded_seats(game)
    row = dict(game, status="error", winner=None, scores=None, faults=[], end_warnings=[],
               ticks=None, budget_ms=cfg["timeout_ms"] or STANDARD_TIMEOUT_MS)
    started = time.monotonic()
    try:
        with work_dir(prefix="ladder-") as tmp:
            work = Path(tmp)
            for slot, key in enumerate(slots):
                if key != ANCHOR:
                    shutil.copytree(frozen(directory, versions[key]), work / str(slot))
            argv = arena_argv(binary, game, work, versions, cfg, telemetry, replay)
            proc = subprocess.run(argv, cwd=work, capture_output=True, text=True, encoding="utf-8",
                                  errors="replace", timeout=cfg["max_seconds_per_game"])
        if proc.returncode:
            tail = (proc.stderr or proc.stdout or "").strip().splitlines()
            raise ValueError(f"tank_arena 退出码 {proc.returncode}：{tail[-1] if tail else ''}")
        doc = load(telemetry)
        check_telemetry(doc, game, cfg)
        status, faults = classify_round(doc, 2 * k)
        resolved_status, winner = resolve_team_outcome(status, faults, doc["scores"], k)
        row.update(status=resolved_status, winner=winner, faults=faults, scores=doc["scores"],
                   ticks=doc["total_ticks"], end_warnings=end_warnings(doc))
    except subprocess.TimeoutExpired:
        row["faults"] = [{"error": f"超过 {cfg['max_seconds_per_game']} 秒没打完"}]
    except (ValueError, OSError, KeyError, TypeError, IndexError, json.JSONDecodeError) as exc:
        row["faults"] = [{"error": str(exc)}]
    row["seconds"] = round(time.monotonic() - started, 3)
    row["finished_at"] = int(time.time())
    save(folder / "result.json", row)
    return row


def prune_replays(directory, state, keep):
    """keep_replays counts this ladder's own finished games, newest first. A game's replay and
    telemetry go together; result.json is always kept."""
    if keep is None:
        return
    done = sorted((g["id"] for g in state["games"].values() if g["state"] == "done"), reverse=True)
    for game_id in done[keep:]:
        folder = game_dir(directory, game_id)
        (folder / "replay.ttrep").unlink(missing_ok=True)
        (folder / "telemetry.json").unlink(missing_ok=True)


# ---------------------------------------------------------------------------
# Ratings
# ---------------------------------------------------------------------------

def blank_line(rating):
    return {"rating": float(rating), "games": 0, "wins": 0, "draws": 0, "losses": 0,
            "forfeit_losses": 0, "invalid": 0, "end_warnings": 0}


def rating_line(state, cfg, board, key):
    """The one place a version's starting rating is decided, whether or not it has played."""
    if key not in board:
        start = cfg["anchor"]["rating"] if key == ANCHOR else cfg["rating"]["initial"]
        prev = state["versions"].get(key, {}).get("previous")
        while prev and cfg["new_version"] == "inherit":
            if prev in board:
                start = board[prev]["rating"]
                break
            prev = state["versions"].get(prev, {}).get("previous")
        board[key] = blank_line(start)
    return board[key]


def ratings(state, cfg, history):
    """Elo per mode, recomputed from the whole history in match order, so settings apply retroactively."""
    r = cfg["rating"]
    anchor_fixed = cfg["anchor"]["enabled"]
    boards = {}
    for row in history:
        board = boards.setdefault(row["mode"], {})
        a, b = (rating_line(state, cfg, board, k) for k in row["seats"])
        if row["status"] not in RATED:
            a["invalid"] += 1
            b["invalid"] += 1
            continue
        k_team = MODE_TEAM_SIZE.get(row["mode"], 1)
        for warning in row.get("end_warnings") or []:
            slot = warning.get("slot")
            if isinstance(slot, int) and 0 <= slot < 2 * k_team:
                (a, b)[0 if slot < k_team else 1]["end_warnings"] += 1
        score_a = 0.5 if row["winner"] is None else (1.0 if row["winner"] == 0 else 0.0)
        expect_a = 1.0 / (1.0 + 10 ** ((b["rating"] - a["rating"]) / 400.0))
        deltas = []
        for me, key, score, expect in ((a, row["seats"][0], score_a, expect_a),
                                       (b, row["seats"][1], 1 - score_a, 1 - expect_a)):
            fixed = key == ANCHOR and anchor_fixed
            k = r["k_provisional"] if me["games"] < r["provisional_games"] else r["k"]
            deltas.append(0.0 if fixed else k * (score - expect))
        for me, score, delta in ((a, score_a, deltas[0]), (b, 1 - score_a, deltas[1])):
            me["rating"] += delta
            me["games"] += 1
            me["wins" if score == 1 else "losses" if score == 0 else "draws"] += 1
        if row["status"] == "forfeit":
            (a if row["winner"] == 1 else b)["forfeit_losses"] += 1
    return boards


def mode_summary(rows):
    """Budget mix and pairing health of one mode's history."""
    budgets = {}
    fixtures = {}
    invalid = 0
    for row in rows:
        if row["status"] not in RATED:
            invalid += 1
            continue
        label = str(row["budget_ms"]) if row.get("budget_ms") is not None else "未知"
        budgets[label] = budgets.get(label, 0) + 1
        key = row.get("fixture") or (row["seed"], tuple(sorted(row["seats"])))
        fixtures[key] = fixtures.get(key, 0) + 1
    return {"budgets_ms": budgets, "rated": sum(budgets.values()), "invalid": invalid,
            "pairs": sum(1 for n in fixtures.values() if n >= 2),
            "single_legs": sum(1 for n in fixtures.values() if n == 1)}


def budget_text(budgets):
    if not budgets:
        return ""
    if set(budgets) == {str(STANDARD_TIMEOUT_MS)}:
        return ""
    parts = "；".join(f"{k} ms × {v}" if k != "未知" else f"未知 × {v}" for k, v in sorted(budgets.items()))
    mixed = "（混合，分数不完全可比）" if len(budgets) > 1 else f"（不是标准的 {STANDARD_TIMEOUT_MS} ms）"
    return f"思考时间：{parts}{mixed}"


def write_text(path, text):
    """Atomic like save(); Path.write_text(newline=...) needs Python 3.10."""
    tmp = path.with_suffix(".writing")
    with tmp.open("w", encoding="utf-8", newline="\n") as f:
        f.write(text)
        f.flush()
        os.fsync(f.fileno())
    os.replace(tmp, path)


def describe(state, key):
    info = state["versions"].get(key, {})
    return dict(name=info.get("name", "Laika"), author=info.get("author", "内置"), version=info.get("version", ""))


def leaderboard(directory, state, cfg, history):
    boards = ratings(state, cfg, history)
    out = {"generated_at": int(time.time()), "settings": cfg, "modes": {}}
    lines = ["# 本机天梯排行", ""]
    paused = sorted(k for k, v in state["versions"].items() if v.get("paused"))
    if paused:
        lines += ["暂停（文件有问题，这次没参赛，成绩保留）：" + "、".join(
            f"{k}（{state['versions'][k]['paused']}）" for k in paused), ""]
    for mode in cfg["modes"]:
        board = boards.setdefault(mode, {})
        players = entrants(state, cfg)
        for key in players:
            rating_line(state, cfg, board, key)
        rows = [dict(board[k], key=k, rating=round(board[k]["rating"], 1), **describe(state, k)) for k in players]
        rows.sort(key=lambda x: (-x["rating"], x["key"]))
        retired = sorted((dict(v, key=k, rating=round(v["rating"], 1), **describe(state, k))
                          for k, v in board.items() if k not in players and k != ANCHOR),
                         key=lambda x: -x["rating"])
        summary = mode_summary([row for row in history if row["mode"] == mode])
        out["modes"][mode] = {"active": rows, "retired": retired, "summary": summary}
        lines += [f"## {MODE_NAMES[mode]}", ""]
        note = budget_text(summary["budgets_ms"])
        if note:
            lines += [note, ""]
        lines += [f"计分 {summary['rated']} 局（成对 {summary['pairs']} 组，只打了一边 {summary['single_legs']} 组），"
                  f"无效 {summary['invalid']} 局。", "",
                  "| 名次 | 名字 | 作者 | 版本 | 编号 | 积分 | 局数 | 胜 | 平 | 负 | 弃权负 | 无效 |",
                  "|---|---|---|---|---|---|---|---|---|---|---|---|"]
        for i, x in enumerate(rows, 1):
            new = x["key"] != ANCHOR and x["games"] < cfg["rating"]["provisional_games"]
            lines.append(f"| {i} | {x['name']} | {x['author'] or '—'} | {x['version'] or '—'} | {x['key']} | "
                         f"{x['rating']:.1f}{'（局数少）' if new else ''} | {x['games']} | "
                         f"{x['wins']} | {x['draws']} | {x['losses']} | {x['forfeit_losses']} | {x['invalid']} |")
        lines.append("")
    save(directory / "leaderboard.json", out)
    write_text(directory / "leaderboard.md", "\n".join(lines))
    return lines


# ---------------------------------------------------------------------------
# Commands
# ---------------------------------------------------------------------------

def load_state(directory):
    path = directory / "state.json"
    state = load(path) if path.is_file() else blank_state()
    adopt_format1(directory, state)
    return state


def print_scan(report):
    for name, what, detail in report:
        print(f"  [{what}] {name}：{detail}")


def run(directory, binary, cfg, limit, rng):
    state = load_state(directory)
    report = scan(directory, state)
    again = resume_pending(directory, state, report)
    print_scan(report)
    problems = sum(what in ("暂停", "跳过", "留下") for _, what, _ in report)
    save(directory / "state.json", state)
    if len(entrants(state, cfg)) < 2:
        print("池里少于 2 个参赛者（含 Laika），没有可打的对局。")
        print("\n".join(leaderboard(directory, state, cfg, results(directory, state))))
        return 1 if problems else 0
    games = [g for g in again if g["mode"] in cfg["modes"]]
    if games:
        print(f"补打上次没打完的 {len(games)} 局（同种子、同座位）。")
    games += plan(state, cfg, results(directory, state), limit if limit is not None else cfg["fixtures_per_run"], rng)
    assign_ids(directory, state, games)
    save(directory / "state.json", state)
    workers = cfg["parallel"] or max(1, (os.cpu_count() or 2) // 3)
    print(f"开打 {len(games)} 局（同一组种子换边各一局），同时 {workers} 局。")
    bad = 0
    with ThreadPoolExecutor(max_workers=workers) as pool:
        for row in pool.map(lambda g: play(directory, binary, g, state["versions"], cfg), games):
            state["games"][str(row["id"])]["state"] = "done"
            save(directory / "state.json", state)
            bad += row["status"] not in RATED
            mark = {"normal": "", "forfeit": "（弃权）"}.get(row["status"], "（无效：" + (row["faults"][0].get("error", "异常") if row["faults"] else "异常") + "）")
            who = "平" if row["winner"] is None else row["seats"][row["winner"]] + " 胜"
            print(f"  #{row['id']} {MODE_NAMES[row['mode']]} {row['seats'][0]} vs {row['seats'][1]}："
                  f"{who if row['status'] in RATED else ''}{mark}")
    prune_replays(directory, state, cfg["keep_replays"])
    print("\n".join(leaderboard(directory, state, cfg, results(directory, state))))
    if bad:
        print(f"{bad} 局无效（工具或双方出错），没计分，详情在 matches/<编号>/result.json。")
    if problems:
        print(f"{problems} 个文件夹有问题（见上面的暂停、跳过、留下），它们这次没参赛。")
    return 0 if not (bad or problems) else 1


def main(argv=None):
    configure_utf8_stdio()
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("task", choices=("init", "scan", "run", "board"))
    ap.add_argument("--dir", required=True, type=Path, help="天梯目录")
    ap.add_argument("--fixtures", type=int, help="这次最多打几组新对局（每组换边两局，0 = 只补打上次没打完的）；默认用 ladder.json")
    ap.add_argument("--arena", help="已编译的 tank_arena；默认自动找 target/release")
    ap.add_argument("--rng-seed", type=int, help=argparse.SUPPRESS)
    args = ap.parse_args(argv)
    directory = args.dir.resolve()
    try:
        if args.fixtures is not None and args.fixtures < 0:
            raise ValueError("--fixtures 必须是非负整数（0 = 只补打上次没打完的）")
        with locked(directory):
            if args.task == "init":
                if not (directory / "ladder.json").exists():
                    save(directory / "ladder.json", DEFAULTS)
                (directory / "pool").mkdir(exist_ok=True)
                print(f"天梯目录已就绪：{directory}\n把审过的 bot 文件夹放进 pool/，每个带 bot.json 的 command，再运行 run。")
                return 0
            cfg = settings(directory)
            if args.task == "scan":
                state = load_state(directory)
                report = scan(directory, state)
                print_scan(report or [("pool", "无变化", "")])
                save(directory / "state.json", state)
                return 1 if any(what in ("暂停", "跳过") for _, what, _ in report) else 0
            if args.task == "board":
                state = load_state(directory)
                print("\n".join(leaderboard(directory, state, cfg, results(directory, state))))
                return 0
            binary = resolve_arena_cmd(args.arena, repo_root())
            if len(binary) != 1 or not Path(binary[0]).is_file():
                raise ValueError("先编译 tank_arena（cargo build --release -p tank_arena），或用 --arena 指定")
            binary = [str(Path(binary[0]).resolve())]
            return run(directory, binary, cfg, args.fixtures, random.Random(args.rng_seed))
    except (ValueError, OSError, KeyError, TypeError, json.JSONDecodeError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    except KeyboardInterrupt:
        print("已中断。打完的局已记下，没打完的下次 run 用同一种子、同一座位补打。", file=sys.stderr)
        return 130


if __name__ == "__main__":
    raise SystemExit(main())
