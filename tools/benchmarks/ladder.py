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
}
MODE_NAMES = {"classic": "经典", "brawl": "乱斗", "item-same": "道具战·相同",
              "item-different": "道具战·不同"}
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


def check_entry(args, files):
    """The entry program must be inside the frozen folder, e.g. python bot.py, node bot.js, ./bot."""
    entry = 1 if re.fullmatch(r"(?:python(?:3(?:\.\d+)?)?|py|node|deno|bun)(?:\.exe)?",
                               Path(args[0]).name, re.IGNORECASE) else 0
    while entry < len(args) and args[entry].startswith("-"):
        entry += 1
    if (entry >= len(args) or Path(args[entry]).as_posix().removeprefix("./") not in files
            or any(Path(a).is_absolute() or ".." in Path(a).parts for a in args[entry:])):
        raise ValueError("入口要用文件夹里的相对路径，例 python bot.py、node bot.js 或 ./bot")


def read_bot(folder):
    manifest = folder / "bot.json"
    if not manifest.is_file() or manifest.is_symlink() or manifest.stat().st_size > 16 * 1024:
        raise ValueError("缺少 bot.json（最多 16 KiB）")
    info = load(manifest)
    if not isinstance(info, dict):
        raise ValueError("bot.json 不是对象")
    args = parse_command(info.get("command"))
    files = file_index(folder)
    check_entry(args, files)
    cmd = command_text(args)
    text = lambda k: str(info.get(k) or "")[:32]
    return dict(id=identity(files, cmd), cmd=cmd, files=files,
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
        if file_index(copy) != bot["files"]:
            raise ValueError("复制时文件变了，请等改完再运行")
        copy.rename(dest)


def frozen(directory, entry):
    src = directory / "objects" / entry["id"]
    if not src.is_dir() or file_index(src) != entry["files"] or identity(entry["files"], entry["cmd"]) != entry["id"]:
        raise ValueError(f"{entry['key']} 的冻结快照被改动过，已停止")
    return src


def blank_state():
    return {"format": 1, "bots": {}, "versions": {}, "next_match": 1}


def scan(directory, state):
    """Register new or changed folders as new versions; a missing folder retires its bot."""
    pool = directory / "pool"
    pool.mkdir(parents=True, exist_ok=True)
    report = []
    seen = set()
    for folder in sorted(p for p in pool.iterdir() if p.is_dir() and not p.name.startswith(".")):
        name = folder.name
        if name.lower() == ANCHOR or not re.fullmatch(r"[A-Za-z0-9_\-]{1,40}", name):
            report.append((name, "跳过", "文件夹名只用字母、数字、_、-，且不能叫 laika"))
            continue
        seen.add(name)
        try:
            bot = read_bot(folder)
        except (ValueError, OSError, json.JSONDecodeError) as exc:
            report.append((name, "跳过", str(exc)))
            continue
        record = state["bots"].setdefault(name, {"current": None, "versions": []})
        current = state["versions"].get(record["current"]) if record["current"] else None
        if current and current["id"] == bot["id"]:
            if not current["active"]:
                current["active"] = True
                report.append((name, "恢复", current["key"]))
            continue
        freeze(directory, folder, bot)
        n = len(record["versions"]) + 1
        key = f"{name}@{n}"
        if current:
            current["active"] = False
        state["versions"][key] = dict(bot, key=key, bot=name, n=n, active=True,
                                      previous=record["current"], added_at=int(time.time()))
        record["versions"].append(key)
        record["current"] = key
        report.append((name, "新版本" if current else "新加入", f"{key}  {bot['cmd']}"))
    for name, record in state["bots"].items():
        current = state["versions"].get(record["current"]) if record["current"] else None
        if name not in seen and current and current["active"]:
            current["active"] = False
            report.append((name, "退出", "pool 里没有这个文件夹了，成绩保留"))
    return report


# ---------------------------------------------------------------------------
# Matches
# ---------------------------------------------------------------------------

def results(directory):
    rows = []
    for path in sorted((directory / "matches").glob("*/result.json")):
        try:
            rows.append(load(path))
        except (OSError, json.JSONDecodeError):
            continue
    return sorted(rows, key=lambda r: r["id"])


def clear_unfinished(directory):
    for path in (directory / "matches").glob("*"):
        if path.is_dir() and not (path / "result.json").is_file():
            shutil.rmtree(path, ignore_errors=True)


def entrants(state, cfg):
    keys = sorted(k for k, v in state["versions"].items() if v["active"])
    return keys + ([ANCHOR] if cfg["anchor"]["enabled"] else [])


def plan(state, cfg, history, limit, rng):
    """Fewest games between the pair in that mode go first, so every pair keeps up."""
    players = entrants(state, cfg)
    played = {}
    for row in history:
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
            seed = secrets.randbits(48)
            games.append(dict(mode=mode, seed=seed, seats=[a, b]))
            games.append(dict(mode=mode, seed=seed, seats=[b, a]))
    return games


def arena_argv(binary, game, work, versions, cfg, telemetry, replay):
    argv = list(binary) + ["--seed", str(game["seed"]), "--rounds", "1", "--json",
                           "--telemetry", str(telemetry), "--replay", str(replay)] + MODES[game["mode"]]
    for slot, key in enumerate(game["seats"]):
        if key == ANCHOR:
            argv += ["--bot", ANCHOR]
        else:
            argv += ["--bot", "cmd:" + versions[key]["cmd"], "--bot-dir", f"{slot}:{work / str(slot)}"]
    if cfg["timeout_ms"] is not None:
        argv += ["--timeout-ms", str(cfg["timeout_ms"])]
    return argv


def check_telemetry(doc, game, cfg):
    rules = doc["effective_rules"]
    mode = MODES[game["mode"]]
    wanted_item = mode[3] if len(mode) > 2 else None
    budget = cfg["timeout_ms"] or STANDARD_TIMEOUT_MS
    if (doc["seed"] != game["seed"] or doc["rounds"] != 1 or len(doc["scores"]) != 2
            or rules["mode"] != mode[1] or rules["item_mode"] != wanted_item
            or doc["thinking_budget"].get("timeout_ms") != budget):
        raise ValueError("遥测里的种子、模式、局数或思考时间和安排不符")


def play(directory, binary, game, versions, cfg):
    folder = directory / "matches" / f"{game['id']:06d}"
    folder.mkdir(parents=True)
    telemetry = folder / "telemetry.json"
    replay = folder / "replay.ttrep"
    row = dict(game, status="error", winner=None, scores=None, faults=[], end_warnings=[],
               ticks=None, budget_ms=cfg["timeout_ms"] or STANDARD_TIMEOUT_MS)
    started = time.monotonic()
    try:
        with work_dir(prefix="ladder-") as tmp:
            work = Path(tmp)
            for slot, key in enumerate(game["seats"]):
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
        status, faults = classify_round(doc, 2)
        row.update(status=status, faults=faults, scores=doc["scores"], ticks=doc["total_ticks"],
                   end_warnings=end_warnings(doc))
        if status == "forfeit":
            row["winner"] = 1 - faults[0]["slot"]
        elif status == "normal" and doc["scores"][0] != doc["scores"][1]:
            row["winner"] = 0 if doc["scores"][0] > doc["scores"][1] else 1
    except subprocess.TimeoutExpired:
        row["faults"] = [{"error": f"超过 {cfg['max_seconds_per_game']} 秒没打完"}]
    except (ValueError, OSError, KeyError, TypeError, IndexError, json.JSONDecodeError) as exc:
        row["faults"] = [{"error": str(exc)}]
    row["seconds"] = round(time.monotonic() - started, 3)
    row["finished_at"] = int(time.time())
    save(folder / "result.json", row)
    return row


def prune_replays(directory, keep):
    if keep is None:
        return
    replays = sorted((directory / "matches").glob("*/replay.ttrep"))
    for path in replays[:max(0, len(replays) - keep)]:
        path.unlink(missing_ok=True)
        (path.parent / "telemetry.json").unlink(missing_ok=True)


# ---------------------------------------------------------------------------
# Ratings
# ---------------------------------------------------------------------------

def blank_line(rating):
    return {"rating": float(rating), "games": 0, "wins": 0, "draws": 0, "losses": 0,
            "forfeit_losses": 0, "invalid": 0, "end_warnings": 0}


def ratings(state, cfg, history):
    """Elo per mode, recomputed from the whole history in match order, so settings apply retroactively."""
    r = cfg["rating"]
    anchor_fixed = cfg["anchor"]["enabled"]
    boards = {mode: {} for mode in MODES}

    def line(board, key):
        if key not in board:
            start = cfg["anchor"]["rating"] if key == ANCHOR else r["initial"]
            prev = state["versions"].get(key, {}).get("previous")
            while prev and cfg["new_version"] == "inherit":
                if prev in board:
                    start = board[prev]["rating"]
                    break
                prev = state["versions"].get(prev, {}).get("previous")
            board[key] = blank_line(start)
        return board[key]

    for row in history:
        board = boards.setdefault(row["mode"], {})
        a, b = (line(board, k) for k in row["seats"])
        if row["status"] not in ("normal", "forfeit"):
            a["invalid"] += 1
            b["invalid"] += 1
            continue
        for warning in row.get("end_warnings") or []:
            if warning.get("slot") in (0, 1):
                (a, b)[warning["slot"]]["end_warnings"] += 1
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
    return {mode: board for mode, board in boards.items() if board}


def leaderboard(directory, state, cfg, history):
    boards = ratings(state, cfg, history)
    out = {"generated_at": int(time.time()), "settings": cfg, "modes": {}}
    lines = ["# 本机天梯排行", ""]
    if cfg["timeout_ms"] is not None:
        lines += [f"注意：思考时间设成了 {cfg['timeout_ms']} ms，不是标准的 {STANDARD_TIMEOUT_MS} ms。", ""]
    for mode in cfg["modes"]:
        board = boards.get(mode, {})
        rows = []
        for key, item in board.items():
            info = state["versions"].get(key, {})
            if not (cfg["anchor"]["enabled"] if key == ANCHOR else info.get("active")):
                continue
            rows.append(dict(item, key=key, name=info.get("name", "Laika"), author=info.get("author", "内置"),
                             version=info.get("version", ""), rating=round(item["rating"], 1)))
        for key in entrants(state, cfg):
            if key not in board:
                info = state["versions"].get(key, {})
                rows.append(dict(blank_line(cfg["anchor"]["rating"] if key == ANCHOR else cfg["rating"]["initial"]),
                                 key=key, name=info.get("name", "Laika"), author=info.get("author", "内置"),
                                 version=info.get("version", "")))
        rows.sort(key=lambda x: (-x["rating"], x["key"]))
        retired = sorted((dict(v, key=k, rating=round(v["rating"], 1)) for k, v in board.items()
                          if k != ANCHOR and not state["versions"].get(k, {}).get("active")),
                         key=lambda x: -x["rating"])
        out["modes"][mode] = {"active": rows, "retired": retired}
        lines += [f"## {MODE_NAMES[mode]}", "",
                  "| 名次 | 名字 | 作者 | 版本 | 编号 | 积分 | 局数 | 胜 | 平 | 负 | 弃权负 | 无效 |",
                  "|---|---|---|---|---|---|---|---|---|---|---|---|"]
        for i, x in enumerate(rows, 1):
            new = x["key"] != ANCHOR and x["games"] < cfg["rating"]["provisional_games"]
            lines.append(f"| {i} | {x['name']} | {x['author'] or '—'} | {x['version'] or '—'} | {x['key']} | "
                         f"{x['rating']:.1f}{'（局数少）' if new else ''} | {x['games']} | "
                         f"{x['wins']} | {x['draws']} | {x['losses']} | {x['forfeit_losses']} | {x['invalid']} |")
        lines.append("")
    save(directory / "leaderboard.json", out)
    (directory / "leaderboard.md").write_text("\n".join(lines), encoding="utf-8", newline="\n")
    return lines


# ---------------------------------------------------------------------------
# Commands
# ---------------------------------------------------------------------------

def load_state(directory):
    path = directory / "state.json"
    return load(path) if path.is_file() else blank_state()


def print_scan(report):
    for name, what, detail in report:
        print(f"  [{what}] {name}：{detail}")


def run(directory, binary, cfg, limit, rng):
    state = load_state(directory)
    print_scan(scan(directory, state))
    save(directory / "state.json", state)
    clear_unfinished(directory)
    history = results(directory)
    if len(entrants(state, cfg)) < 2:
        print("池里少于 2 个参赛者（含 Laika），没有可打的对局。")
        return 0
    games = plan(state, cfg, history, limit if limit is not None else cfg["fixtures_per_run"], rng)
    first = max([state["next_match"]] + [row["id"] + 1 for row in history])
    for i, game in enumerate(games):
        game["id"] = first + i
    state["next_match"] = first + len(games)
    save(directory / "state.json", state)
    workers = cfg["parallel"] or max(1, (os.cpu_count() or 2) // 3)
    print(f"开打 {len(games)} 局（{len(games)//2} 组，每组换边各一局），同时 {workers} 局。")
    done = []
    with ThreadPoolExecutor(max_workers=workers) as pool:
        for row in pool.map(lambda g: play(directory, binary, g, state["versions"], cfg), games):
            done.append(row)
            mark = {"normal": "", "forfeit": "（弃权）"}.get(row["status"], "（无效：" + (row["faults"][0].get("error", "异常") if row["faults"] else "异常") + "）")
            who = "平" if row["winner"] is None else row["seats"][row["winner"]] + " 胜"
            print(f"  #{row['id']} {MODE_NAMES[row['mode']]} {row['seats'][0]} vs {row['seats'][1]}："
                  f"{who if row['status'] in ('normal', 'forfeit') else ''}{mark}")
    prune_replays(directory, cfg["keep_replays"])
    print("\n".join(leaderboard(directory, state, cfg, results(directory))))
    bad = sum(r["status"] not in ("normal", "forfeit") for r in done)
    if bad:
        print(f"{bad} 局无效（工具或双方出错），没计分，详情在 matches/<编号>/result.json。")
    return 0 if not bad else 1


def main(argv=None):
    configure_utf8_stdio()
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("task", choices=("init", "scan", "run", "board"))
    ap.add_argument("--dir", required=True, type=Path, help="天梯目录")
    ap.add_argument("--fixtures", type=int, help="这次最多打几组（每组换边两局）；默认用 ladder.json")
    ap.add_argument("--arena", help="已编译的 tank_arena；默认自动找 target/release")
    ap.add_argument("--rng-seed", type=int, help=argparse.SUPPRESS)
    args = ap.parse_args(argv)
    directory = args.dir.resolve()
    try:
        if args.fixtures is not None and args.fixtures < 1:
            raise ValueError("--fixtures 必须是正整数")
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
                print_scan(scan(directory, state) or [("pool", "无变化", "")])
                save(directory / "state.json", state)
                return 0
            if args.task == "board":
                state = load_state(directory)
                print("\n".join(leaderboard(directory, state, cfg, results(directory))))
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
        print("已中断。打完的局已记下，没打完的下次 run 会清掉重排。", file=sys.stderr)
        return 130


if __name__ == "__main__":
    raise SystemExit(main())
