#!/usr/bin/env python3
"""Persistent T13 training ledger. No strategies, win threshold, selection or shell execution.
All candidates are operator-supplied local programs; snapshots provide reproducibility, not a sandbox.
"""
from __future__ import annotations

import argparse
from collections import Counter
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
import time
import uuid

from _common import classify_round, configure_utf8_stdio, end_warnings, repo_root, resolve_arena_cmd, work_dir

ITEMS = "laser frag gatling homing remote death_ray mine shield el_toro".split()
BUDGET = {"mode": "standard", "timeout_ms": 25}
LIMIT = 4
TRACKS = {"standard": LIMIT, "free": None}
DECK = 13130009
DEFAULT_SEED = 13130001
TASKS = ("check", "full", "debug", "best", "coverage", "teams")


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
    entry = 1 if re.fullmatch(r"(?:python(?:3(?:\.\d+)?)?|node)(?:\.exe)?",
                               Path(args[0]).name, re.IGNORECASE) else 0
    if entry:
        while entry < len(args) and args[entry] in ("-B", "-u", "-O"):
            entry += 1
    if (entry >= len(args) or Path(args[entry]).as_posix() not in files
            or any(Path(x).is_absolute() or ".." in Path(x).parts for x in args[entry:])):
        raise ValueError("请用快照内相对入口，例 python bot.py、node bot.js 或 ./bot")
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


def schedule(kind, number, version, seed, mode="classic"):
    """Slot assignments depend on seed and draw only. Swap programs, never rewards."""
    groups = []
    if kind == "full":
        groups = [("1", "classic", "laika", 7), ("2", "brawl", "laika", 7),
                  ("3a", "same", "laika", 7), ("3b", "different", "laika", 7),
                  ("4", "classic", f"v{number-1}", 7)]
    elif kind == "coverage":
        groups = [("9a", "same", "laika", 9), ("9b", "different", "laika", 9)]
    elif kind == "teams":
        groups = [("say_on", "classic", "laika", 10), ("say_off", "classic", "laika", 10)]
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
                slot_count = 2 if kind == "teams" else 1
                seats = [version]*slot_count + [opponent]*slot_count
                slots = list(range(side*slot_count, (side+1)*slot_count))
                index = (7*(number-1) if kind == "full" else 0) + i
                cases.append(dict(group=group, mode=variant, opponent=opponent, side=side,
                                  seed=seed+i, draw=index if variant in ("same", "different") else None,
                                  seats=seats[::-1] if side else seats,
                                  candidate_slots=slots, chat=group != "say_off"))
    return cases


def command_for(binary, case, working, versions, destination):
    argv = [str(binary), "--seed", str(case["seed"]), "--rounds", "1", "--json",
            "--telemetry", str(destination), "--replay", str(destination.parent / "replay.ttrep")]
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
    if len(case["seats"]) == 4:
        argv += ["--teams", "0,0,1,1"]
    if not case["chat"]:
        argv += ["--no-team-chat"]
    return argv


def score(doc, case):
    """Only candidate-only faults count as losses. Never convert a broken opponent to a win."""
    n = len(case["seats"])
    ours = case["candidate_slots"]
    status, faults = classify_round(doc, n)
    if faults:
        status = "forfeit" if all("error" not in f and f.get("slot") in ours for f in faults) else "invalid"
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
    if len(case["seats"]) == 4 and [s["team"] for s in info["seats"]] != [0, 0, 1, 1]:
        raise ValueError("2v2 队伍不符")
    if not case["chat"] and any(s[k] for s in info["seats"]
                                 for k in ("say_sent", "say_received", "say_delivered")):
        raise ValueError("禁用队聊后不应转发")
    status, result, faults = score(doc, case)
    return dict(status=status, result=result, faults=faults, end_warnings=end_warnings(doc),
                startup_ms=doc["startup_ms"],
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
        if len(pair) < 2 or any("detail" not in r for r in pair):
            failures.append([group, seed, "incomplete"])
            continue
        def fingerprint(r):
            d = r["detail"]
            return (d["layout_id"], d["initial_checksum"], d["opening_items"], r["rules"], r["budget"])
        if fingerprint(pair[0]) != fingerprint(pair[1]) or pair[0]["case"]["seats"] != pair[1]["case"]["seats"][::-1]:
            failures.append([group, seed, "mismatch"])
            for row in pair:
                row.update(status="invalid", result=None, faults=row["faults"]+[{"error": "pair mismatch"}])
    if kind == "teams":
        for (group, seed), on in by_key.items():
            if group != "say_on":
                continue
            off = by_key.get(("say_off", seed), [])
            if (len(on) != 2 or len(off) != 2 or any("detail" not in r for r in on+off)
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
        selected = [r for r in rows if r["case"]["group"] == group]
        opponent = selected[0]["case"]["opponent"]
        actual = measurements(selected)
        stats = {**outcomes(selected), "opponent": opponent, "physical_all": actual,
                 "seconds": sum(r["seconds"] for r in selected),
                 "startup_ms": sum(r["startup_ms"] or 0 for r in selected),
                 "sides": [outcomes([r for r in selected if r["case"]["side"] == side]) for side in (0, 1)]}
        if opponent != "laika":
            stats["same_version"] = job["versions"][opponent]["id"] == job["versions"][job["version"]]["id"]
        if stats["status"].get("normal", 0) != len(selected):
            stats["physical_normal"] = measurements([r for r in selected if r["status"] == "normal"])
        if group in ("3a", "3b", "9a", "9b"):
            side0 = [r["detail"]["opening_items"] for r in selected if r["case"]["side"] == 0 and "detail" in r]
            exposures = [Counter(items[i] for items in side0) for i in range(2)]
            stats["draws_by_seat"] = exposures
            stats["missing_by_seat"] = [sorted(set(ITEMS)-set(c)) for c in exposures]
            if any(len(c) != (9 if group.startswith("9") else 7) for c in exposures):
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
    if result["pair_and_draw_errors"]:
        lines.append("配对/覆盖异常: " + str(result["pair_and_draw_errors"]))
    return "\n".join(lines)


def init(directory, track, binary):
    ledger = directory / "training.json"
    if ledger.exists():
        state = load(ledger)
        if track and track != state["track"]:
            raise ValueError("不能更改已有训练的档位")
        if state["arena_sha256"] != digest(binary):
            raise ValueError("竞技场版本发生变化，请使用原始版本")
        return state
    if set(p.name for p in directory.iterdir()) - {".lock", "training.writing"}:
        raise ValueError("已存在训练数据却缺少 training.json；请恢复账本，不能重置计次")
    state = {"training_id": uuid.uuid4().hex, "track": track or "standard",
             "arena_sha256": digest(binary), "full_count": 0, "versions": {}, "jobs": [],
             "active": None, "best": None}
    save(ledger, state)
    return state


def start(directory, state, kind, version, obj, seed, mode):
    if state["active"] is not None:
        raise ValueError("有未完成评测，请使用 --resume 恢复")
    if kind == "full":
        limit = TRACKS[state["track"]]
        if limit is not None and state["full_count"] >= limit:
            raise ValueError(f"标准档完整评测上限 {limit} 次；调试、复核和专项仍可运行")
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
    plan = schedule(kind, state["full_count"], version, seed, mode)
    versions = {v: obj if v == version and obj else state["versions"][v]
                for c in plan for v in c["seats"] if v != "laika"}
    job = {"id": f"{seq:03d}-{kind}", "kind": kind, "version": version,
           "number": state["full_count"] if kind == "full" else None, "versions": versions,
           "cases": plan, "began": time.time(), "model_usage": None,
           "previous": (f"v{int(version[1:])-1}" if kind == "best" and int(version[1:]) > 1 else None)}
    state["jobs"].append(job)
    state["active"] = job["id"]
    # Charge before the very first process launch. The immutable plan survives a crash.
    save(directory / "training.json", state)
    return job


def execute(directory, state, binary):
    job = state["jobs"][-1]
    if state["active"] != job["id"]:
        raise ValueError("没有可恢复的考核")
    base = directory / job["id"]
    base.mkdir(exist_ok=True)
    for obj in job["versions"].values():
        verify_object(directory, obj)
    if not (base / "notes.json").exists():
        save(base / "notes.json", dict.fromkeys(("goal", "changes", "evidence", "effect", "discarded",
                                                "video", "doc_gaps", "cost", "model_usage")))
    rows = []
    interrupted = []
    for i, case in enumerate(job["cases"], start=1):
        folder = base / f"{i:03d}"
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
        if finished is None:
            attempt = folder / f"try-{len(previous)+1:03d}"
            finished = run_case(directory, job, case, binary, attempt)
        rows.append({"case": case, **finished})
    result = summarize(rows, job)
    result["interrupted"] = interrupted
    result["seconds"] = sum(row["seconds"] for row in rows) + sum(x["seconds"] or 0 for x in interrupted)
    result["actual_launches"] = len(rows)+len(interrupted)
    result["reported_games"] = sum("detail" in row for row in rows)
    result["unknown_interruption_seconds"] = sum(x["seconds"] is None for x in interrupted)
    result["version"] = job["version"]
    result["previous"] = job["previous"]
    result["classification"] = "measured; operator selects best, no threshold"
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
    print(job["id"], job["version"], "=>", base / "summary.json")
    print(table(result), flush=True)
    return result["ok"]


def totals(directory, state):
    result = {"training_id": state["training_id"], "track": state["track"], "full_count": state["full_count"],
              "active": state["active"], "best": state["best"], "jobs": []}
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
    ap.add_argument("--track", choices=TRACKS, help="首次默认 standard 4 次；另选 free 不限")
    ap.add_argument("--source", type=Path, help="独立 Bot 目录，含依赖与锁文件，不含秘钥或无关文件")
    ap.add_argument("--cmd", help="明确授权的启动命令，例如 python bot.py；不从 bot.json 执行")
    ap.add_argument("--version", help="已冻结版本，例 v1；best 必须手选")
    ap.add_argument("--arena", help="指定已构建的竞技场文件；时限默认由 arena 决定")
    ap.add_argument("--resume", action="store_true", help="只继续同一份冻结候选")
    ap.add_argument("--seed", type=int, help="单项调试种子")
    ap.add_argument("--mode", choices=("classic", "brawl", "same", "different"), help="单项调试模式")
    args = ap.parse_args(argv)
    directory = args.run.resolve()
    try:
        arena = resolve_arena_cmd(args.arena, repo_root())
        if len(arena) != 1 or not Path(arena[0]).is_file():
            raise ValueError("请使用含 bin 的发行包或 --arena 指向已编译文件")
        binary = Path(arena[0]).resolve()
        with locked(directory):
            state = init(directory, args.track, binary)
            if args.task != "debug" and (args.mode or args.seed is not None):
                raise ValueError("仅 debug 可改变模式与种子")
            if args.task == "report":
                ok = state["active"] is None
            elif args.resume:
                if any((args.source, args.cmd, args.version, args.mode, args.seed is not None)):
                    raise ValueError("恢复不得更换候选、命令或计划；只传 task --run … --resume")
                if not state["active"] or state["jobs"][-1]["kind"] != args.task:
                    raise ValueError("任务与未完成编号不符")
                ok = execute(directory, state, binary)
            else:
                if state["active"]:
                    raise ValueError("已有未完成任务，请恢复 "+state["active"]+" (--resume)")
                if (args.task == "full" and TRACKS[state["track"]] is not None
                        and state["full_count"] >= TRACKS[state["track"]]):
                    raise ValueError("标准档完整评测上限 4 次；调试、复核和专项仍可运行")
                if args.task in ("check", "full", "debug") and not args.version:
                    if args.source is None or not args.cmd:
                        raise ValueError("请给出 --source 与 --cmd")
                    obj = snapshot(directory, args.source, args.cmd)
                elif args.task in ("best", "teams", "coverage", "debug") and args.version and not (args.source or args.cmd):
                    obj = None
                else:
                    raise ValueError("请使用 --version 指定冻结版本，或按需使用 --source 和 --cmd")
                if args.task == "full" and "v0" not in state["versions"]:
                    start(directory, state, "check", None, obj, DEFAULT_SEED-1, "classic")
                    if not execute(directory, state, binary):
                        totals(directory, state)
                        return 1
                seed = {"coverage": DEFAULT_SEED+1000, "teams": DEFAULT_SEED+2000,
                        "debug": DEFAULT_SEED+3000, "check": DEFAULT_SEED-1}.get(args.task, DEFAULT_SEED)
                if args.seed is not None:
                    seed = args.seed
                start(directory, state, args.task, args.version, obj, seed, args.mode or "classic")
                ok = execute(directory, state, binary)
            data = totals(directory, state)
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
