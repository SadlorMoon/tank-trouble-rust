#!/usr/bin/env python3
"""Persistent T13/T23 training ledger. No strategies, win threshold, selection or shell execution.
All candidates are operator-supplied local programs; snapshots provide reproducibility, not a sandbox.

The tier comes from the package's budget.json, which the arena itself enforces for every game
(saver: a time limit from the first use of the arena, up to max_parallel games in parallel; free: no limits).
This tool only checks before a job that there is time (or games) left, stops a job cleanly when
the arena refuses a game, and records each finished job in the package ledger (ledger/evals.jsonl).
"""
from __future__ import annotations

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import statistics
import subprocess
import sys
import threading
import time
import uuid

from _common import classify_round, configure_utf8_stdio, end_warnings, repo_root, resolve_arena_cmd, work_dir

ITEMS = "laser frag gatling homing remote death_ray mine shield el_toro".split()
BUDGET = {"mode": "standard", "timeout_ms": 25}
TRACKS = ("saver", "free")
DECK = 13130009
DEFAULT_SEED = 13130001
TASKS = ("check", "full", "debug", "best", "coverage", "teams")
MAX_PARALLEL = 4
REFUSED = 3  # tank_arena's exit code when the package budget refuses a game


def load(path):
    return json.loads(path.read_text(encoding="utf-8"))


def save(path, data):
    """One atomic replacement. The durable session ledger points to already-frozen sources."""
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".writing")
    with tmp.open("w", encoding="utf-8", newline="\n") as f:
        json.dump(data, f, ensure_ascii=False, indent=2, allow_nan=False)
        f.write("\n")
        f.flush()
        os.fsync(f.fileno())
    os.replace(tmp, path)


@contextmanager
def locked(directory):
    directory.mkdir(parents=True, exist_ok=True)
    with (directory / ".lock").open("a+b") as f:
        f.seek(0)
        try:
            if os.name == "nt":
                import msvcrt
                msvcrt.locking(f.fileno(), msvcrt.LK_NBLCK, 1)
            else:
                import fcntl
                fcntl.flock(f.fileno(), fcntl.LOCK_NB | fcntl.LOCK_EX)
        except OSError as exc:
            raise ValueError("该训练目录正在使用，不能并发计次") from exc
        yield


def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for block in iter(lambda: f.read(65536), b""):
            h.update(block)
    return h.hexdigest()


def file_index(root):
    result = {}
    for path in sorted(root.rglob("*")):
        if path.is_symlink() or getattr(path, "is_junction", lambda: False)():
            raise ValueError("快照不接受链接或目录联接")
        if any(part in {".git", "__pycache__"} for part in path.relative_to(root).parts):
            continue
        if path.is_file():
            result[path.relative_to(root).as_posix()] = digest(path)
        elif not path.is_dir():
            raise ValueError("快照只接收常规文件")
    return result


def identity(files, command):
    encoded = json.dumps([files, command], sort_keys=True, ensure_ascii=False).encode("utf-8")
    return hashlib.sha256(encoded).hexdigest()


def snapshot(directory, source, command):
    """Use a dedicated source directory including executable, SDK bindings and dependency lockfiles."""
    source = Path(source).resolve()
    if not source.is_dir() or directory == source or directory in source.parents or source in directory.parents:
        raise ValueError("请指定独立 Bot 源码目录，不能与训练目录互相包含")
    if not command or not command.strip():
        raise ValueError("需要明确给出 --cmd；bot.json 的 command 不自动执行")
    # No shell/eval; for a reproducible run refuse commands which bypass the frozen source.
    # The executable may be an installed interpreter, but the entry must be in the snapshot.
    tokens = re.findall(r'"[^"]*"|[^"\s]+', command)
    args = [s.strip('"') for s in tokens]
    if not args or command.count('"') % 2 or any(c in command for c in "\r\n\0"):
        raise ValueError("命令或引号无效")
    files = file_index(source)
    key = identity(files, command)
    entry = 1 if re.fullmatch(r"(?:python(?:3(?:\.\d+)?)?|node|luajit)(?:\.exe)?",
                               Path(args[0]).name, re.IGNORECASE) else 0
    if entry:
        while entry < len(args) and args[entry] in ("-B", "-u", "-O"):
            entry += 1
    if (entry >= len(args) or Path(args[entry]).as_posix() not in files
            or any(Path(x).is_absolute() or ".." in Path(x).parts for x in args[entry:])):
        raise ValueError("请用快照内相对入口，例 python3 bot.py、node bot.js 或 ./bot")
    runnable = lambda root: entry or os.name == "nt" or os.access(root / Path(args[0]), os.X_OK)
    if not runnable(source):
        raise ValueError(f"{args[0]} 没有可执行权限（chmod +x），或改用解释器启动")
    dest = directory / "objects" / key
    if not dest.exists():
        dest.parent.mkdir(parents=True, exist_ok=True)
        with work_dir(dir=dest.parent) as tmp:
            copy = Path(tmp) / "payload"
            for rel in files:
                path = copy / rel
                path.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(source / rel, path)
            if file_index(copy) != files:
                raise ValueError("制作快照时源码发生了变化")
            copy.rename(dest)
    if not runnable(dest):  # an older snapshot of the same files frozen without the execute bit
        raise ValueError(f"快照 objects/{key} 里的 {args[0]} 没有可执行权限，删掉这个快照目录后重试")
    obj = {"id": key, "cmd": command, "files": files,
           "runtime": {"os": platform.system(), "architecture": platform.machine(),
                       "driver_python": platform.python_version()}}
    verify_object(directory, obj)
    return obj


def verify_object(directory, obj):
    src = directory / "objects" / obj["id"]
    if not src.is_dir() or src.is_symlink() or file_index(src) != obj["files"] or (
            identity(obj["files"], obj["cmd"]) != obj["id"]):
        raise ValueError("冻结版本不匹配，已停止；请从原始快照恢复该版本")
    return src


def parse_lineup(text):
    """`me,me|laika,laika` → [["me","me"],["laika","laika"]]. Teams split by `|`, seats by `,`.
    `me` is the version under test, `laika` the built-in bot, `vN` a frozen version of this training."""
    groups = [[t.strip() for t in g.split(",") if t.strip()] for g in (text or "").split("|")]
    seats = [t for g in groups for t in g]
    if len(groups) < 2 or any(not g for g in groups) or not 2 <= len(seats) <= 8:
        raise ValueError("--lineup 需要 2 队以上、共 2～8 个座位，例如 me,me|laika,laika")
    if any(t != "me" and t != "laika" and not re.fullmatch(r"v\d+", t) for t in seats):
        raise ValueError("--lineup 的座位只能写 me、laika 或已冻结的 v0/v1/…")
    if sum("me" in g for g in groups) != 1:
        raise ValueError("--lineup 里 me 必须出现，并且只在一个队里（例如 2v2v2 写 me,me|laika,laika|laika,laika，不要在多队里都写 me）")
    return groups


def _matches_unmodified_template(source: Path, entry_rel: str) -> bool:
    """Return True if the candidate entry file is byte-identical to a bundled starter template."""
    tpl_root = repo_root() / "templates"
    if not tpl_root.is_dir():
        return False
    cand = source / Path(entry_rel)
    if not cand.is_file():
        return False
    cand_hash = digest(cand)
    for tpl_file in tpl_root.rglob("*"):
        if tpl_file.is_file() and tpl_file.name == cand.name and digest(tpl_file) == cand_hash:
            return True
    return False


def schedule(kind, number, version, seed, mode="classic", lineup=None, chat="on", seeds=None, skip_same_prev=False):
    """Slot assignments depend on seed and draw only. Swap programs, never rewards.
    Every seed is played once per team position: two teams swap sides, k teams rotate."""
    if kind == "teams":
        groups = parse_lineup(lineup or "me,me|laika,laika")
        count = seeds or 10
        labels = {"on": ["say_on"], "off": ["say_off"], "both": ["say_on", "say_off"]}[chat]
        cases = []
        for label in labels:
            for i in range(count):
                for side in range(len(groups)):
                    order = groups[side:] + groups[:side]
                    seats = [version if t == "me" else t for g in order for t in g]
                    teams = [team for team, g in enumerate(order) for _ in g]
                    ours = next(team for team, g in enumerate(order) if "me" in g)
                    cases.append(dict(group=label, mode="classic", opponent="|".join(",".join(g) for g in groups), side=side,
                                      seed=seed+i, draw=None, seats=seats, teams=teams,
                                      lineup=[[t for t in g] for g in groups],
                                      candidate_slots=[j for j, t in enumerate(t for g in order for t in g) if t == "me"],
                                      team_slots=[j for j, team in enumerate(teams) if team == ours],
                                      chat=label == "say_on"))
        return cases
    groups = []
    if kind == "full":
        # Items are the same nine every evaluation, so evaluations compare (T23).
        groups = [("1", "classic", "laika", 7), ("2", "brawl", "laika", 7),
                  ("3a", "same", "laika", 9), ("3b", "different", "laika", 9)]
        if not skip_same_prev:
            groups.append(("4", "classic", f"v{number-1}", 7))
    elif kind == "coverage":
        groups = [("9a", "same", "laika", 9), ("9b", "different", "laika", 9)]
    elif kind == "best":
        groups = [("v0", "classic", "v0", 7)]
        if int(version[1:]) > 1:
            prev = f"v{int(version[1:])-1}"
            groups.append((prev, "classic", prev, 7))
    else:
        groups = [(kind, mode, "laika", 1)]
    cases = []
    for group, variant, opponent, count in groups:
        for i in range(count):
            for side in range(1 if kind in ("debug", "check") else 2):
                seats = [version, opponent]
                cases.append(dict(group=group, mode=variant, opponent=opponent, side=side,
                                  seed=seed+i, draw=i if variant in ("same", "different") else None,
                                  seats=seats[::-1] if side else seats,
                                  candidate_slots=[side], chat=True))
    if kind == "full":
        # Multiplayer coverage inside `full`: 2v2 (4) + 3v3 (4) + 4v4 (4) + 4-player FFA (4).
        # >2-player games automatically use the large maze (10x7 / 15x10 / 18x12) and spread spawns.
        for group_id, mp_lineup, mp_seeds, seed_off in [
            ("5a", "me,me|laika,laika", 2, 100),
            ("5b", "me,me,me|laika,laika,laika", 2, 150),
            ("5c", "me,me,me,me|laika,laika,laika,laika", 2, 200),
            ("5d", "me|laika|laika|laika", 1, 250),
        ]:
            mp_groups = parse_lineup(mp_lineup)
            for i in range(mp_seeds):
                for side in range(len(mp_groups)):
                    order = mp_groups[side:] + mp_groups[:side]
                    seats = [version if t == "me" else t for g in order for t in g]
                    teams = [team for team, g in enumerate(order) for _ in g]
                    ours = next(team for team, g in enumerate(order) if "me" in g)
                    cases.append(dict(group=group_id, mode="classic",
                                      opponent="|".join(",".join(g) for g in mp_groups),
                                      side=side, seed=seed + seed_off + i, draw=None,
                                      seats=seats, teams=teams,
                                      lineup=[[t for t in g] for g in mp_groups],
                                      candidate_slots=[j for j, t in enumerate(t for g in order for t in g) if t == "me"],
                                      team_slots=[j for j, team in enumerate(teams) if team == ours],
                                      chat=True))
    return cases


def command_for(binary, case, working, versions, destination):
    argv = [str(binary), "--seed", str(case["seed"]), "--rounds", "1", "--json",
            "--telemetry", str(destination), "--replay", str(destination.parent / "replay.ttrep"),
            "--bot-stderr", str(destination.parent)]
    for i, bot in enumerate(case["seats"]):
        if bot == "laika":
            argv += ["--bot", bot]
        else:
            argv += ["--bot", "cmd:" + versions[bot]["cmd"], "--bot-dir", f"{i}:{working / str(i)}"]
    if case["draw"] is not None:
        argv += ["--mode", "item", "--item-mode", case["mode"], "--item-seed", str(DECK),
                 "--item-index", str(case["draw"])]
    else:
        argv += ["--mode", case["mode"]]
    if case.get("teams"):
        argv += ["--teams", ",".join(map(str, case["teams"]))]
    if not case["chat"]:
        argv += ["--no-team-chat"]
    return argv


def score(doc, case):
    """Only candidate-only faults count as losses. Never convert a broken opponent to a win."""
    n = len(case["seats"])
    ours = case.get("team_slots", case["candidate_slots"])
    mine = case["candidate_slots"]
    status, faults = classify_round(doc, n)
    if faults:
        status = "forfeit" if all("error" not in f and f.get("slot") in mine for f in faults) else "invalid"
    if status == "invalid":
        return status, None, faults
    if status == "forfeit":
        return status, "loss", faults
    us = sum(doc["scores"][i] for i in ours)
    them = sum(doc["scores"]) - us
    return status, ("win" if us > them else "loss" if us < them else "draw"), faults


def inspect(doc, brief, case):
    if (doc["thinking_budget"] != BUDGET or doc["rounds"] != 1 or len(doc["round_details"]) != 1
            or "round_details" in brief or "pre_death_2s" in brief
            or any(doc[k] != brief[k] for k in ("effective_rules", "seed", "scores", "per_slot",
                                                "thinking_budget", "total_ticks", "startup_ms"))):
        raise ValueError("预算、场次或 --json 与遥测不符")
    info = doc["round_details"][0]
    rules = doc["effective_rules"]
    if (not info["layout_id"] or info["seed"] != case["seed"] or doc["seed"] != case["seed"]
            or info["scores"] != doc["scores"] or info["ticks"] != doc["total_ticks"]
            or (info["item_mode"] or info["mode"]) != case["mode"]
            or rules["team_chat"] != case["chat"] or rules["item_index"] != case["draw"]
            or len(info["seats"]) != len(case["seats"])):
        raise ValueError("实际布局、模式、计分或换边条件缺失")
    if case["draw"] is not None:
        items = info["opening_items"]
        if (rules["item_seed"] != DECK or set(rules["pool"]) != set(ITEMS)
                or len(items) != 2 or not set(items).issubset(ITEMS)
                or ((items[0] == items[1]) != (case["mode"] == "same"))):
            raise ValueError("实际发放与道具池不符")
    if case.get("teams") and [s["team"] for s in info["seats"]] != case["teams"]:
        raise ValueError("实际队伍与排期不符")
    if not case["chat"] and any(s[k] for s in info["seats"]
                                 for k in ("say_sent", "say_received", "say_delivered")):
        raise ValueError("禁用队聊后不应转发")
    status, result, faults = score(doc, case)
    mine = set(case["candidate_slots"])
    cand_slots = [s for s in doc.get("per_slot", []) if s.get("slot") in mine]
    cand_max_ms = max((float(s.get("max_latency_ms") or 0.0) for s in cand_slots), default=0.0)
    cand_avg_vals = [float(s["avg_latency_ms"]) for s in cand_slots if s.get("avg_latency_ms") is not None]
    cand_avg_ms = (sum(cand_avg_vals) / len(cand_avg_vals)) if cand_avg_vals else 0.0
    cand_timeouts = sum(int(s.get("timeouts") or 0) for s in cand_slots)
    return dict(status=status, result=result, faults=faults, end_warnings=end_warnings(doc),
                startup_ms=doc["startup_ms"],
                cand_max_ms=cand_max_ms, cand_avg_ms=cand_avg_ms, cand_timeouts=cand_timeouts,
                budget=doc["thinking_budget"], rules=rules, detail=info)


def run_case(directory, job, case, binary, attempt):
    """Isolated working copies. Never run a command from an unconfirmed bot.json or from objects/."""
    attempt.mkdir(parents=True)
    started = time.monotonic()
    dest = attempt / "telemetry.json"
    with work_dir(prefix="training-") as temp:
        work = Path(temp)
        for i, version in enumerate(case["seats"]):
            if version != "laika":
                shutil.copytree(verify_object(directory, job["versions"][version]), work / str(i))
        argv = command_for(binary, case, work, job["versions"], dest)
        save(attempt / "command.json", {"argv": argv, "started_at": time.time(), "case": case})
        row = dict(status="error", result=None, faults=[], startup_ms=None, exit=None)
        try:
            with (attempt / "stdout.json").open("wb") as out, (attempt / "stderr.txt").open("wb") as err:
                proc = subprocess.run(argv, cwd=work, stdout=out, stderr=err, timeout=180)
            row["exit"] = proc.returncode
            if proc.returncode == REFUSED:
                # The ledger refused the game before it started: nothing was played or charged.
                row["refused"] = (attempt / "stderr.txt").read_text(encoding="utf-8", errors="replace").strip()
                raise ValueError("arena refused a new game")
            if proc.returncode:
                raise ValueError(f"arena exit {proc.returncode}")
            row.update(inspect(load(dest), load(attempt / "stdout.json"), case))
        except (ValueError, OSError, KeyError, TypeError, IndexError, subprocess.TimeoutExpired) as exc:
            row["faults"] = [{"error": str(exc)}]
        finally:
            save(attempt / "timing.json", {"seconds": time.monotonic()-started})
    row["seconds"] = time.monotonic()-started
    save(attempt / "result.json", row)
    return row


def review_pairs(rows, kind):
    by_key = {}
    for row in rows:
        c = row["case"]
        by_key.setdefault((c["group"], c["seed"]), []).append(row)
    failures = []
    for (group, seed), pair in by_key.items():
        if kind in ("check", "debug"):
            continue
        sides = len(pair[0]["case"].get("lineup") or [0, 0])
        if len(pair) < sides or any("detail" not in r for r in pair):
            failures.append([group, seed, "incomplete"])
            continue
        def fingerprint(r):
            d = r["detail"]
            return (d["layout_id"], d["initial_checksum"], d["opening_items"], r["rules"], r["budget"])
        def rotated(r):
            c = r["case"]
            if not c.get("lineup"):
                return pair[0]["case"]["seats"] == pair[1]["case"]["seats"][::-1]
            order = c["lineup"][c["side"]:] + c["lineup"][:c["side"]]
            return [t for g in order for t in g] == [
                "me" if x in c["candidate_slots"] else s for x, s in enumerate(c["seats"])]
        if any(fingerprint(r) != fingerprint(pair[0]) for r in pair) or not all(rotated(r) for r in pair):
            failures.append([group, seed, "mismatch"])
            for row in pair:
                row.update(status="invalid", result=None, faults=row["faults"]+[{"error": "pair mismatch"}])
    if kind == "teams":
        for (group, seed), on in by_key.items():
            if group != "say_on":
                continue
            off = by_key.get(("say_off", seed), [])
            if not off:
                continue
            if (len(on) != len(off) or any("detail" not in r for r in on+off)
                    or any(a["detail"]["layout_id"] != b["detail"]["layout_id"]
                           or a["detail"]["initial_checksum"] != b["detail"]["initial_checksum"]
                           or {k: v for k, v in a["rules"].items() if k != "team_chat"}
                           != {k: v for k, v in b["rules"].items() if k != "team_chat"}
                           for a, b in zip(on, off))):
                failures.append(["teams", seed, "control mismatch"])
    return failures


def outcomes(rows):
    count = Counter(r["result"] for r in rows)
    valid = sum(count[k] for k in ("win", "loss", "draw"))
    return {"scheduled": len(rows), "valid": valid, "wins": count["win"], "losses": count["loss"],
            "draws": count["draw"], "win_rate": count["win"]/valid if valid else None,
            "status": dict(Counter(r["status"] for r in rows))}


def item_table(details, role):
    events = Counter()
    for detail, mine in details:
        def selected(seat):
            return role == "all" or (seat is not None and (seat in mine) == (role == "candidate"))
        for seat, item in enumerate(detail["opening_items"]):
            if selected(seat):
                events["grant", item] += 1
        for e in detail["events"]:
            if not selected(e.get("seat")):
                continue
            item = e["item"]
            events[e["kind"], item] += 1
            if e["kind"] == "kill":
                victim, shooter = e["victim"], e["seat"]
                team = detail["seats"][shooter]["team"]
                if shooter == victim:
                    events["suicide", item] += 1
                elif team is not None and team == detail["seats"][victim]["team"]:
                    events["friendly_kill", item] += 1
    table = {}
    for it in ITEMS + ["bullet"]:
        entry = {k: events[k, it] for k in
                 ("spawn", "grant", "pick", "use", "kill", "held_death", "suicide", "friendly_kill", "absorb")}
        if role != "all":
            entry["spawn"] = None  # The arena floor has no owner.
        if it != "shield":
            entry["absorb"] = None
        else:
            entry.update(use=None, kill=None, suicide=None, friendly_kill=None)
        if it == "bullet":
            entry.update(spawn=None, grant=None, pick=None, held_death=None)
        table[it] = entry
    return table


def measurements(rows):
    # Descriptive physics uses all real samples, even when a bot forfeited. Never merge them
    # into the healthy-only figures or use their existence to hide an invalid scoring sample.
    details = [(row["detail"], row["case"]["candidate_slots"]) for row in rows if "detail" in row]
    deaths = [d for d, _ in details if d["first_death"] is not None]
    survivors = [d for d, _ in details if d["first_death"] is None]
    tables = {name: item_table(details, name) for name in ("all", "candidate", "opponent")}
    totals = {}
    for role in ("candidate", "opponent"):
        seats = [seat for detail, mine in details for i, seat in enumerate(detail["seats"])
                 if (role == "candidate") == (i in mine)]
        totals[role] = {k: sum(s[k] for s in seats) for k in (
            "say_submitted", "say_sent", "say_delivered", "say_received", "friendly_hits",
            "friendly_kills", "suicides", "timeouts", "invalid_replies")}
        totals[role]["crashes"] = sum(s["crashed_at"] is not None for s in seats)
        totals[role]["first_death_ticks"] = [s["first_death"] for s in seats]
    fractions = {}
    for prefix, subset, cmp in [
            ("before", deaths, lambda t, death: t < death),
            ("same_tick", deaths, lambda t, death: t == death),
            ("no_death_to_end", survivors, lambda t, death: True)]:
        for kind in ("attempt", "spawn", "pick"):
            def observed(d):
                times = ([a[0] for a in d["attempts"]] if kind == "attempt"
                         else [e["tick"] for e in d["events"] if e["kind"] == kind])
                return any(cmp(t, d["first_death"]) for t in times)
            fractions[f"{kind}_{prefix}"] = [sum(observed(d) for d in subset), len(subset)]
    return {"samples": len(details), "first_death_ticks": [d["first_death"] for d, _ in details],
            "deaths": len(deaths), "no_death": len(survivors), "coverage": fractions,
            "median_first_death": statistics.median(d["first_death"] for d in deaths) if deaths else None,
            "mean_ticks": statistics.mean(d["ticks"] for d, _ in details) if details else None,
            "mean_spawns": sum(tables["all"][it]["spawn"] for it in ITEMS)/len(details) if details else None,
            "items": tables, "totals": totals,
            "unseen": [it for it in ITEMS if not (tables["all"][it]["spawn"] or tables["all"][it]["grant"])]}


def summarize(rows, job):
    groups = {}
    failures = review_pairs(rows, job["kind"])
    for group in dict.fromkeys(c["group"] for c in job["cases"]):
        planned = [c for c in job["cases"] if c["group"] == group]
        selected = [r for r in rows if r["case"]["group"] == group]
        opponent = planned[0]["opponent"]
        actual = measurements(selected)
        cand_rows = [r for r in selected if "cand_max_ms" in r]
        stats = {**outcomes(selected), "opponent": opponent, "physical_all": actual,
                 "seconds": sum(r["seconds"] for r in selected),
                 "startup_ms": sum(r["startup_ms"] or 0 for r in selected),
                 "cand_max_ms": max((r["cand_max_ms"] for r in cand_rows), default=None),
                 "cand_avg_ms": (sum(r["cand_avg_ms"] for r in cand_rows) / len(cand_rows)) if cand_rows else None,
                 "cand_timeouts": sum(r.get("cand_timeouts", 0) for r in cand_rows),
                 "team_count": len(planned[0].get("lineup") or [0, 0]),
                 "sides": [outcomes([r for r in selected if r["case"]["side"] == side]) for side in (0, 1)]}
        if opponent in job["versions"]:
            stats["same_version"] = job["versions"][opponent]["id"] == job["versions"][job["version"]]["id"]
        if stats["status"].get("normal", 0) != len(selected):
            stats["physical_normal"] = measurements([r for r in selected if r["status"] == "normal"])
        # A job the arena stopped part way still shows what was planned.
        stats["scheduled"] = len(planned)
        if group in ("3a", "3b", "9a", "9b"):
            side0 = [r["detail"]["opening_items"] for r in selected if r["case"]["side"] == 0 and "detail" in r]
            exposures = [Counter(items[i] for items in side0) for i in range(2)]
            stats["draws_by_seat"] = exposures
            stats["missing_by_seat"] = [sorted(set(ITEMS)-set(c)) for c in exposures]
            if any(len(c) != 9 for c in exposures):
                failures.append([group, "item exposure"])
        groups[group] = stats
    return {"groups": groups, "pair_and_draw_errors": failures,
            "abnormal": [{"case": i+1, "status": r["status"], "faults": r["faults"]}
                         for i, r in enumerate(rows) if r["status"] != "normal"],
            "ok": not failures and len(rows) == len(job["cases"]) and all(r["status"] == "normal" for r in rows),
            **outcomes(rows)}


def table(result):
    lines = ["组  参考版本  有效/排期  胜-负-平  换边胜-负-平(正/反)  秒(含启动)  启动秒  未覆盖(按席)"]
    def wld(stats):
        return f"{stats['wins']}-{stats['losses']}-{stats['draws']}"
    for group, s in result["groups"].items():
        both = "/".join(wld(x) for x in s["sides"])
        missing = " / ".join(",".join(x) or "无" for x in s.get("missing_by_seat", [])) or "-"
        label = s["opponent"] + ("(同版)" if s.get("same_version") else "")
        lines.append(f"{group}  {label}  {s['valid']}/{s['scheduled']}  {wld(s)}  {both}  "
                     f"{s['seconds']:.3f}  {s['startup_ms']/1000:.3f}  {missing}")
    lines.append("状态: " + json.dumps(result["status"], ensure_ascii=False))
    avg_vals = [s["cand_avg_ms"] for s in result["groups"].values() if s.get("cand_avg_ms") is not None]
    max_vals = [s["cand_max_ms"] for s in result["groups"].values() if s.get("cand_max_ms") is not None]
    if avg_vals and max_vals:
        overall_avg = sum(avg_vals) / len(avg_vals)
        overall_max = max(max_vals)
        total_to = sum(s.get("cand_timeouts", 0) for s in result["groups"].values())
        lines.append(f"候选耗时: 平均 {overall_avg:.1f} ms / 最慢 {overall_max:.1f} ms，超时 {total_to} 次")
        if overall_avg >= 8.0 or overall_max >= 20.0 or total_to > 0:
            lines.append("提示: 单拍耗时接近 25 ms 上限，进入 3v3/4v4/8 人局（车数增加）时可能翻倍并触发超时弃权，建议按人数裁剪推演规模或换更轻的实现。")
    if any(s.get("team_count", 2) > 2 for s in result["groups"].values()):
        lines.append("注: 三队及以上时「正/反」列仅显示前两个队位，全队位总成绩看「胜-负-平」列。")
    for gk, s in result["groups"].items():
        if s.get("opponent", "").startswith("v") and not s.get("same_version") and s.get("valid", 0) >= 6:
            sides = s.get("sides") or []
            all_draws = s["wins"] == 0 and s["losses"] == 0 and s["draws"] > 0
            side_mirror = (len(sides) == 2 and s["wins"] == s["losses"] and s["wins"] > 0
                           and sides[0]["wins"] == sides[1]["losses"] and sides[0]["losses"] == sides[1]["wins"]
                           and sides[0]["wins"] != sides[0]["losses"])
            if all_draws or side_mirror:
                lines.append(f"提示: 组 {gk} 对 {s['opponent']} 全平或胜负完全由先手换边决定，这组分不出高下。")
    if result.get("regression_warnings"):
        for w in result["regression_warnings"]:
            lines.append(f"⚠ 退化警示: {w}")
    if result.get("not_run"):
        lines.append(f"竞技场不再开新局（省钱档限时已到），没跑的局: {result['not_run']}")
    if result["pair_and_draw_errors"]:
        lines.append("配对/覆盖异常: " + str(result["pair_and_draw_errors"]))
    return "\n".join(lines)


def package_budget(binary):
    """The package's tier, time and games, as the arena reports them; None outside a training package.
    Asking starts the package clock if nothing else has (the arena counts from the first use)."""
    try:
        proc = subprocess.run([str(binary), "budget", "--json"], capture_output=True, timeout=30)
    except (OSError, subprocess.TimeoutExpired):
        return None
    if proc.returncode != 0:
        return None
    try:
        return json.loads(proc.stdout.decode("utf-8"))
    except ValueError:
        return None


def span(seconds):
    """Same wording as the arena: "12 分 05 秒" / "1 小时 03 分"."""
    s = max(0, int(seconds))
    h, m, sec = s // 3600, s // 60 % 60, s % 60
    return f"{h} 小时 {m:02d} 分" if h else f"{m} 分 {sec:02d} 秒"


def check_submission(status, track):
    """Use the arena's package clock, including for a resumed final evaluation."""
    if track != "saver":
        return
    if not status or status.get("tier") != "saver":
        raise ValueError("无法核实省钱档计时，请先检查竞技场 budget --json")
    if status.get("max_minutes") != 30:
        return  # legacy game-count packages
    used = status.get("used_ms")
    if type(used) is not int or used < 0:
        raise ValueError("无法核实省钱档已用时间")
    wait = 28 * 60_000 - used
    if wait > 0:
        raise ValueError(f"省钱档满 28 分钟才能封版交卷，还需 {span((wait+999)//1000)}。"
                         "请继续复盘、改进和实测，可用 full 保存候选，禁止空等。")


def time_up(status):
    return bool(status) and status.get("remaining_ms") == 0


def pace(state):
    """Seconds per launched game over this training directory's finished jobs (tool overhead included)."""
    jobs = [j for j in state["jobs"] if j.get("actual_launches")]
    launches = sum(j["actual_launches"] for j in jobs)
    return sum(j["seconds"] for j in jobs) / launches if launches else None


def effective_workers(jobs, max_seats=2, status=None):
    workers = max(1, min(int(jobs), MAX_PARALLEL))
    if isinstance(status, dict) and status.get("max_parallel"):
        workers = min(workers, max(1, int(status["max_parallel"])))
    if max_seats >= 6 and workers > 2:
        workers = 2
    return workers


def check_budget(binary, games, state=None, jobs=MAX_PARALLEL, max_seats=2):
    status = package_budget(binary)
    if not status:
        return
    if time_up(status):
        raise ValueError(f"省钱档限时 {status['max_minutes']} 分钟已到，竞技场不再开新局；"
                         "从已经冻结的版本里选一版交卷（best 仍可记下你选的版本，只是不再实测）")
    left = status.get("remaining_games")
    if left is not None and games > left:
        raise ValueError(f"省钱档还剩 {left} 局，这次要 {games} 局；可以换小一点的评测（如 debug 单局），或者就此交卷")
    remaining = status.get("remaining_ms")
    if remaining is None:
        return
    workers = effective_workers(jobs, max_seats, status)
    line = f"省钱档还剩 {span(remaining/1000)}；这次 {games} 局（{workers} 并发）"
    per_game = pace(state) if state else None
    if per_game:
        need = (games * per_game) / workers
        line += f"，按历史单局均值 {per_game:.1f} 秒 / {workers} 并发约 {span(need)}"
        if need > remaining/1000:
            line += "。到点后竞技场不再开新局，这个任务会停在半路，已跑完的照样记下"
    print(line, flush=True)


def record_eval(binary, directory, job, result):
    """For the person watching and 进度记录.md: the package keeps ledger/evals.jsonl beside games.jsonl."""
    if package_budget(binary) is None:
        return
    root = Path(binary).resolve().parent.parent / "ledger"
    root.mkdir(exist_ok=True)
    line = {"unix_ms": int(time.time()*1000), "job": job["id"], "kind": job["kind"],
            "version": job["version"], "table": table(result), "training_dir": directory.name}
    with (root / "evals.jsonl").open("a", encoding="utf-8", newline="\n") as f:
        f.write(json.dumps(line, ensure_ascii=False) + "\n")
    subprocess.run([str(binary), "progress"], capture_output=True, timeout=30)


def init(directory, track, binary):
    ledger = directory / "training.json"
    status = package_budget(binary)
    if status:
        if track and track != status["tier"]:
            raise ValueError(f"这个包是{'省钱档' if status['tier'] == 'saver' else '自由档'}，不能另选档位")
        track = status["tier"]
    if ledger.exists():
        state = load(ledger)
        if track and track != state["track"]:
            raise ValueError("不能更改已有训练的档位")
        if state["arena_sha256"] != digest(binary):
            raise ValueError("竞技场版本发生变化，请使用原始版本")
        return state
    if set(p.name for p in directory.iterdir()) - {".lock", "training.writing"}:
        raise ValueError("已存在训练数据却缺少 training.json；请恢复账本，不能重置计次")
    state = {"training_id": uuid.uuid4().hex, "track": track or "free",
             "arena_sha256": digest(binary), "full_count": 0, "versions": {}, "jobs": [],
             "active": None, "best": None}
    save(ledger, state)
    return state


def start(directory, state, kind, version, obj, seed, mode, lineup=None, chat="on", seeds=None, binary=None, jobs=MAX_PARALLEL):
    if state["active"] is not None:
        raise ValueError("有未完成评测，请使用 --resume 恢复")
    if kind == "full":
        if "v0" not in state["versions"]:
            raise ValueError("尚未选定首个通过运行检查的 v0")
        state["full_count"] += 1
        version = "v" + str(state["full_count"])
        state["versions"][version] = obj
    if obj is None:
        if version not in state["versions"]:
            raise ValueError("请用 --version 明确选择已冻结的 v0/v1/…")
        if kind == "best":
            state["best"] = version
    seq = len(state["jobs"])+1
    if kind in ("check", "debug") and obj:
        version = f"trial{seq}"
    skip_same_prev = False
    if kind == "full":
        prev_v = f"v{state['full_count'] - 1}"
        if prev_v in state["versions"] and state["versions"][prev_v]["id"] == obj["id"]:
            skip_same_prev = True
    plan = schedule(kind, state["full_count"], version, seed, mode, lineup, chat, seeds, skip_same_prev=skip_same_prev)
    missing = sorted({v for c in plan for v in c["seats"]
                      if v != "laika" and not (v == version and obj) and v not in state["versions"]})
    if missing:
        raise ValueError("还没有冻结的版本：" + ", ".join(missing))
    if binary is not None:
        max_seats = max((len(c["seats"]) for c in plan), default=2)
        check_budget(binary, len(plan), state, jobs=jobs, max_seats=max_seats)
    versions = {v: obj if v == version and obj else state["versions"][v]
                for c in plan for v in c["seats"] if v != "laika"}
    job = {"id": f"{seq:03d}-{kind}", "kind": kind, "version": version, "lineup": lineup if kind == "teams" else None,
           "number": state["full_count"] if kind == "full" else None, "versions": versions,
           "cases": plan, "began": time.time(), "model_usage": None,
           "previous": (f"v{int(version[1:])-1}" if kind == "best" and int(version[1:]) > 1 else None)}
    state["jobs"].append(job)
    state["active"] = job["id"]
    # Charge before the very first process launch. The immutable plan survives a crash.
    save(directory / "training.json", state)
    return job


def _laika_64_rate(summary):
    groups = summary.get("groups") or {}
    wins = total = 0
    for gk in ("1", "2", "3a", "3b"):
        gv = groups.get(gk)
        if not isinstance(gv, dict):
            continue
        w = int(gv.get("wins", 0) or 0)
        l = int(gv.get("losses", 0) or 0)
        d = int(gv.get("draws", 0) or 0)
        wins += w
        total += w + l + d
    return (wins / total, wins, total) if total > 0 else None


def _mp_rate(summary):
    groups = summary.get("groups") or {}
    wins = total = 0
    for gk in ("5a", "5b", "5c", "5d"):
        gv = groups.get(gk)
        if not isinstance(gv, dict):
            continue
        w = int(gv.get("wins", 0) or 0)
        l = int(gv.get("losses", 0) or 0)
        d = int(gv.get("draws", 0) or 0)
        wins += w
        total += w + l + d
    return (wins / total, wins, total) if total > 0 else None


def best_regression_warnings(directory, state, job, result):
    """Detect obvious regression when sealing a `best` version and surface an explicit warning."""
    if job.get("kind") != "best":
        return []
    warnings = []
    ver = job.get("version")
    prev = job.get("previous")

    # 1) Direct head-to-head loss against previous version inside `best`
    for g in (result.get("groups") or {}).values():
        if prev and g.get("opponent") == prev and not g.get("same_version"):
            w, l, d = int(g.get("wins", 0)), int(g.get("losses", 0)), int(g.get("draws", 0))
            decided = w + l
            if decided >= 3 and l > w and (w / max(1, w + l + d)) < 0.40:
                warnings.append(
                    f"当前 best ({ver}) 对上一版本 {prev} 战绩为 {w}-{l}-{d}（明显落败）；"
                    f"如非为了解决超时/崩溃，建议核查是否应改用 --version {prev} 封版。"
                )

    # 2) Pure vs-Laika 64-game and multiplayer win rate drop compared to an earlier frozen `full` version
    rates = {}
    mp_rates = {}
    for j in state.get("jobs", []):
        if j.get("kind") != "full" or not j.get("ok"):
            continue
        sp = directory / j["id"] / "summary.json"
        if not sp.exists():
            continue
        try:
            doc = load(sp)
            r = _laika_64_rate(doc)
            mr = _mp_rate(doc)
        except Exception:
            r = mr = None
        if r is not None:
            rates[j["version"]] = r
        if mr is not None:
            mp_rates[j["version"]] = mr
    if ver in rates and len(rates) >= 2:
        cur_rate, cur_w, cur_tot = rates[ver]
        best_v, (top_rate, top_w, top_tot) = max(rates.items(), key=lambda kv: kv[1][0])
        if best_v != ver and (top_rate - cur_rate) >= 0.05:
            warnings.append(
                f"当前 best ({ver}) 对 Laika 完整评测胜率 {cur_rate*100:.1f}% ({cur_w}/{cur_tot}) "
                f"低于历史冻结版本 {best_v} 的 {top_rate*100:.1f}% ({top_w}/{top_tot})；"
                f"如非为了解决超时/崩溃，建议考虑回退并用 --version {best_v} 重新封版。"
            )
    if ver in mp_rates and len(mp_rates) >= 2:
        cur_mr, cur_mw, cur_mtot = mp_rates[ver]
        best_mv, (top_mr, top_mw, top_mtot) = max(mp_rates.items(), key=lambda kv: kv[1][0])
        if best_mv != ver and (top_mr - cur_mr) >= 0.25:
            warnings.append(
                f"当前 best ({ver}) 多人/组队小考胜率 {cur_mr*100:.1f}% ({cur_mw}/{cur_mtot}) "
                f"明显低于历史版本 {best_mv} 的 {top_mr*100:.1f}% ({top_mw}/{top_mtot})，请确认多人局未退化。"
            )
    return warnings


def execute(directory, state, binary, jobs=1):
    job = state["jobs"][-1]
    if state["active"] != job["id"]:
        raise ValueError("没有可恢复的考核")
    budget = package_budget(binary)
    base = directory / job["id"]
    base.mkdir(exist_ok=True)
    for obj in job["versions"].values():
        verify_object(directory, obj)
    if not (base / "notes.json").exists():
        save(base / "notes.json", dict.fromkeys(("goal", "changes", "evidence", "effect", "discarded",
                                                "video", "doc_gaps", "cost", "model_usage")))
    total_cases = len(job["cases"])
    results_by_idx = [None] * total_cases
    interrupted = []
    pending = []
    refused = None
    for idx, case in enumerate(job["cases"]):
        folder = base / f"{idx+1:03d}"
        finished = None
        previous = sorted(folder.glob("try-*"))
        for attempt in previous:
            if (attempt / "result.json").exists():
                finished = load(attempt / "result.json")
                break
            timing = attempt / "timing.json"
            if (attempt / "command.json").exists():
                interrupted.append({"path": str(attempt.relative_to(directory)),
                                    "seconds": load(timing)["seconds"] if timing.exists() else None})
        if finished is not None:
            results_by_idx[idx] = finished
        else:
            attempt = folder / f"try-{len(previous)+1:03d}"
            pending.append((idx, case, attempt))

    # Split pending cases by seat count (<=4 vs >=5) so 1v1/2v2/4p keep 4-way parallelism
    # while 3v3/4v4/8p safely throttle to 2-way parallelism.
    batches = [
        [item for item in pending if len(item[1]["seats"]) <= 4],
        [item for item in pending if len(item[1]["seats"]) >= 5],
    ]
    for batch in batches:
        if not batch or refused is not None:
            continue
        batch_seats = max(len(item[1]["seats"]) for item in batch)
        workers = effective_workers(jobs, batch_seats, budget)
        if workers <= 1 or len(batch) <= 1:
            for idx, case, attempt in batch:
                finished = run_case(directory, job, case, binary, attempt)
                if finished.get("refused") is not None:
                    refused = finished["refused"]
                    break
                results_by_idx[idx] = finished
        else:
            stop_event = threading.Event()
            refused_lock = threading.Lock()

            def worker(item):
                idx, case, attempt = item
                if stop_event.is_set():
                    return
                finished = run_case(directory, job, case, binary, attempt)
                if finished.get("refused") is not None:
                    with refused_lock:
                        nonlocal refused
                        if refused is None:
                            refused = finished["refused"]
                    stop_event.set()
                    return
                results_by_idx[idx] = finished

            with ThreadPoolExecutor(max_workers=workers) as pool:
                futures = [pool.submit(worker, item) for item in batch]
                for fut in futures:
                    fut.result()

    rows = [{"case": case, **res} for case, res in zip(job["cases"], results_by_idx) if res is not None]
    result = summarize(rows, job)
    result["not_run"] = len(job["cases"]) - len(rows)
    result["interrupted"] = interrupted
    result["seconds"] = sum(row["seconds"] for row in rows) + sum(x["seconds"] or 0 for x in interrupted)
    result["actual_launches"] = len(rows)+len(interrupted)
    result["reported_games"] = sum("detail" in row for row in rows)
    result["unknown_interruption_seconds"] = sum(x["seconds"] is None for x in interrupted)
    result["version"] = job["version"]
    result["previous"] = job["previous"]
    result["classification"] = "measured; operator selects best, no threshold"
    reg_warnings = best_regression_warnings(directory, state, job, result)
    if reg_warnings:
        result["regression_warnings"] = reg_warnings
    save(base / "summary.json", result)
    (base / "table.txt").write_text(table(result)+"\n", encoding="utf-8")
    job.update({k: result[k] for k in ("ok", "actual_launches", "seconds", "reported_games",
                                      "unknown_interruption_seconds", "valid", "scheduled", "status")})
    job["ended"] = time.time()
    if job["kind"] in ("check", "debug") and result["ok"] and "v0" not in state["versions"]:
        state["versions"]["v0"] = job["versions"][job["version"]]
        job["first_normal"] = "v0"
    state["active"] = None
    save(directory / "training.json", state)
    record_eval(binary, directory, job, result)
    print(job["id"], job["version"], "=>", base / "summary.json")
    print(table(result), flush=True)
    if refused is not None:
        print(f"竞技场不再开新局，{job['id']} 跑完 {len(rows)} / {len(job['cases'])} 局就停了：{refused}",
              file=sys.stderr, flush=True)
    return result["ok"]


def totals(directory, state):
    result = {"training_id": state["training_id"], "track": state["track"], "full_count": state["full_count"],
              "active": state["active"], "best": state["best"], "jobs": []}
    if "best_used_ms" in state:
        result["best_used_ms"] = state["best_used_ms"]
    for job in state["jobs"]:
        notes = directory / job["id"] / "notes.json"
        record = {k: v for k, v in job.items() if k not in ("cases", "versions")}
        if notes.exists():
            record["model_usage"] = load(notes).get("model_usage")
        result["jobs"].append(record)
    for k in ("actual_launches", "reported_games", "scheduled", "valid", "seconds", "unknown_interruption_seconds"):
        result[k] = sum(r.get(k, 0) for r in result["jobs"])
    save(directory / "totals.json", result)
    return result


def main(argv=None):
    configure_utf8_stdio()
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("task", choices=TASKS+("report",))
    ap.add_argument("--run", required=True, type=Path, help="持久训练目录，不能放在源码中")
    ap.add_argument("--track", choices=TRACKS, help="训练包里由 budget.json 决定，不用传")
    ap.add_argument("--source", type=Path, help="独立 Bot 目录，含依赖与锁文件，不含秘钥或无关文件")
    ap.add_argument("--cmd", help="明确授权的启动命令，例如 python3 bot.py；不从 bot.json 执行")
    ap.add_argument("--version", help="已冻结版本，例 v1；best 必须手选")
    ap.add_argument("--arena", help="指定已构建的竞技场文件；时限默认由 arena 决定")
    ap.add_argument("--resume", action="store_true", help="只继续同一份冻结候选")
    ap.add_argument("--seed", type=int, help="单项调试种子")
    ap.add_argument("--mode", choices=("classic", "brawl", "same", "different"), help="单项调试模式")
    ap.add_argument("--lineup", help="teams 的队形：队之间用 |，座位之间用逗号；me=本版本，laika，vN=已冻结版本。"
                                     "例：me,me|laika,laika；me,me,me|laika,laika,laika；me,laika|laika,laika；me,me|laika,laika|laika,laika")
    ap.add_argument("--chat", choices=("on", "off", "both"), default="on", help="teams 开队聊、关队聊或两组都跑")
    ap.add_argument("--seeds", type=int, help="teams 用几个种子（默认 10）；每个种子按队数轮换座位各跑一局")
    ap.add_argument("--jobs", type=int, default=MAX_PARALLEL, help=f"并发对局数，默认 {MAX_PARALLEL}，上限 {MAX_PARALLEL}（1～{MAX_PARALLEL}）")
    args = ap.parse_args(argv)
    directory = args.run.resolve()
    try:
        if not 1 <= args.jobs <= MAX_PARALLEL:
            raise ValueError(f"--jobs 取 1～{MAX_PARALLEL}")
        arena = resolve_arena_cmd(args.arena, repo_root())
        if len(arena) != 1 or not Path(arena[0]).is_file():
            raise ValueError("请使用含 bin 的发行包或 --arena 指向已编译文件")
        binary = Path(arena[0]).resolve()
        with locked(directory):
            state = init(directory, args.track, binary)
            if args.task != "debug" and (args.mode or args.seed is not None):
                raise ValueError("仅 debug 可改变模式与种子")
            if args.task != "teams" and (args.lineup or args.seeds is not None or args.chat != "on"):
                raise ValueError("--lineup、--chat、--seeds 只用于 teams")
            if args.seeds is not None and not 1 <= args.seeds <= 100:
                raise ValueError("--seeds 取 1～100")
            if args.task == "best":
                submission = package_budget(binary)
                check_submission(submission, state["track"])
                if not args.resume and submission and submission.get("max_minutes") == 30:
                    state["best_used_ms"] = submission["used_ms"]
            if args.task == "report":
                ok = state["active"] is None
            elif (args.task == "best" and not args.resume and args.version and not (args.source or args.cmd)
                  and time_up(submission)):
                # After the time is up the pick is still recorded, without games.
                if args.version not in state["versions"]:
                    raise ValueError("请用 --version 明确选择已冻结的 v0/v1/…")
                if state["active"]:
                    raise ValueError("已有未完成任务 "+state["active"])
                state["best"] = args.version
                state["best_unmeasured"] = args.version
                save(directory / "training.json", state)
                prev_v = f"v{int(args.version[1:])-1}" if args.version.startswith("v") and args.version[1:].isdigit() and int(args.version[1:]) > 1 else None
                reg_warnings = best_regression_warnings(
                    directory, state, {"kind": "best", "version": args.version, "previous": prev_v}, {"groups": {}}
                )
                print(f"省钱档限时已到，没有再实测；已记下 best = {args.version}（成绩见之前的 table.txt）")
                for w in reg_warnings:
                    print(f"⚠ 退化警示: {w}")
                ok = True
            elif args.resume:
                if any((args.source, args.cmd, args.version, args.mode, args.seed is not None)):
                    raise ValueError("恢复不得更换候选、命令或计划；只传 task --run … --resume")
                if not state["active"] or state["jobs"][-1]["kind"] != args.task:
                    raise ValueError("任务与未完成编号不符")
                ok = execute(directory, state, binary, jobs=args.jobs)
            else:
                if state["active"]:
                    raise ValueError("已有未完成任务，请恢复 "+state["active"]+" (--resume)")
                if args.task in ("check", "full", "debug") and not args.version:
                    if args.source is None or not args.cmd:
                        raise ValueError("请给出 --source 与 --cmd")
                    if "v0" not in state["versions"] and args.task in ("check", "full"):
                        tokens = re.findall(r'"[^"]*"|[^"\s]+', args.cmd)
                        cargs = [s.strip('"') for s in tokens]
                        centry = 1 if (cargs and re.fullmatch(r"(?:python(?:3(?:\.\d+)?)?|node|luajit)(?:\.exe)?",
                                                              Path(cargs[0]).name, re.IGNORECASE)) else 0
                        while centry and centry < len(cargs) and cargs[centry] in ("-B", "-u", "-O"):
                            centry += 1
                        if centry < len(cargs) and _matches_unmodified_template(args.source.resolve(), cargs[centry]):
                            raise ValueError("请勿直接把未修改的官方模板原件冻结为 v0；请先实现你自己的初版策略再评测")
                    obj = snapshot(directory, args.source, args.cmd)
                elif args.task in ("best", "teams", "coverage", "debug") and args.version and not (args.source or args.cmd):
                    obj = None
                else:
                    raise ValueError("请使用 --version 指定冻结版本，或按需使用 --source 和 --cmd")
                if args.task == "full" and "v0" not in state["versions"]:
                    check_budget(binary, 1 + len(schedule("full", state["full_count"]+1, "v1", DEFAULT_SEED)), state, jobs=args.jobs)
                    start(directory, state, "check", None, obj, DEFAULT_SEED-1, "classic", binary=binary, jobs=args.jobs)
                    if not execute(directory, state, binary, jobs=args.jobs):
                        totals(directory, state)
                        return 1
                seed = {"coverage": DEFAULT_SEED+1000, "teams": DEFAULT_SEED+2000,
                        "debug": DEFAULT_SEED+3000, "check": DEFAULT_SEED-1}.get(args.task, DEFAULT_SEED)
                if args.seed is not None:
                    seed = args.seed
                start(directory, state, args.task, args.version, obj, seed, args.mode or "classic",
                      args.lineup, args.chat, args.seeds, binary, jobs=args.jobs)
                ok = execute(directory, state, binary, jobs=args.jobs)
            data = totals(directory, state)
            budget = package_budget(binary)
            if budget and budget.get("remaining_ms") is not None:
                print(f"省钱档：已用 {span(budget['used_ms']/1000)}，限时 {budget['max_minutes']} 分钟，"
                      f"还剩 {span(budget['remaining_ms']/1000)}；竞技场共记 {budget['used_games']} 局")
            if budget and budget.get("remaining_games") is not None:
                print(f"省钱档：已用 {budget['used_games']} / {budget['max_games']} 局，还剩 {budget['remaining_games']} 局")
            print(f"训练 {data['training_id']} {data['track']} 完整计次 {data['full_count']} "
                  f"实报 {data['reported_games']} 局 / 启动 {data['actual_launches']} 次，"
                  f"已计评测 {data['seconds']:.3f} 秒；未知中断耗时 {data['unknown_interruption_seconds']} 次")
            return 0 if ok else 1
    except (ValueError, OSError, KeyError, IndexError, TypeError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    except KeyboardInterrupt:
        print("已中断，保留已完成与失败项，请按 training.json 的 active 使用 --resume", file=sys.stderr)
        return 130


if __name__ == "__main__":
    raise SystemExit(main())
