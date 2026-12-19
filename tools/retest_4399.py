#!/usr/bin/env python3
"""一键复测（T23 第八节）：用现场随机生成、bot 没见过的种子，把一个 bot 从头考一遍。

只给用户用，不进 SDK 包。一次只跑一局；跑的时候电脑上别开别的程序，不然会挤出超时。

用法（在仓库根运行，先 cargo build --release -p tank_arena）：
  python tools/retest_4399.py --bot docs/blind_tests/第4次/完整记录/gpt-6.2-sol__ultra__Codex-CLI__越墙-v4__Node/bot
  python tools/retest_4399.py --bot 某个文件夹 --cmd "python bot.py" --name 小明
  python tools/retest_4399.py --bot 某个文件夹 --scale 0.2          # 每项只跑约五分之一，先试一下
  python tools/retest_4399.py --bot 某个文件夹 --only classic,teams  # 只跑其中几项
  python tools/retest_4399.py --report-only retest/小明-20261215-120000  # 中途停了，按已跑的局重写结果.md

考什么（局数是默认值，--scale 按比例缩放）：
  classic   对 Laika 经典 50 局（25 个种子 × 换边）
  brawl     对 Laika 乱斗 50 局
  items     九种道具：相同、不同两种发法各 9 种子 × 换边，共 36 局，每席九种全拿到
  teams     开队聊各约 20 局：2v2、3v3、4v4、2v2v2、2v2v2v2、混编（1 个 bot + 1 个 Laika 对 2 个 Laika）；
            另有关队聊对照：2v2、4v4 各约 20 局，和开队聊用同一批种子
  ffa       混战：4 人、8 人（1 个 bot + 其余 Laika）各 20 局，bot 轮流坐每个位置
  past      历届 bot（仓库里存档的第 2 次、第 4 次三家），经典各 50 局（25 种子 × 换边）

输出（默认在 retest/<名字>-<时间>/）：
  结果.md          中文成绩表、想法和队聊样本、开关队聊对照
  results.jsonl    每局一行原始记录
  replays/         每局录像；每种队形的第一局另存一份 录像-<队形>.ttrep，方便在网页回放里打开
  stderr/          bot 的报错输出（有输出的局才有）
Python 3.9+，只用标准库。
"""
from __future__ import annotations

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor, as_completed
import json
import math
import random
import secrets
import shlex
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "benchmarks"))
from _common import classify_round, configure_utf8_stdio, repo_root, resolve_arena_cmd  # noqa: E402

PAST_BOTS = [
    ("第2次", "docs/blind_tests/第2次/完整记录/gpt-6.2-sol__ultra__Codex-CLI__R02__Node", "node bot.js"),
    ("第4次 Codex", "docs/blind_tests/第4次/完整记录/gpt-6.2-sol__ultra__Codex-CLI__越墙-v4__Node/bot", None),
    ("第4次 DSH", "docs/blind_tests/第4次/完整记录/DeepSeek-V4.1-Flash-1214__max__DSH__Tide-v1__Node/bot", None),
    ("第4次 Ember", "docs/blind_tests/第4次/完整记录/muse-ember-1.1-free__max__OpenCode__EmberTank-v3__Python/bot", None),
]
FORMATIONS = [
    ("2v2", "me,me|laika,laika"),
    ("3v3", "me,me,me|laika,laika,laika"),
    ("4v4", "me,me,me,me|laika,laika,laika,laika"),
    ("2v2v2", "me,me|laika,laika|laika,laika"),
    ("2v2v2v2", "me,me|laika,laika|laika,laika|laika,laika"),
    ("混编", "me,laika|laika,laika"),
]
CHAT_OFF = ("2v2", "4v4")
SECTIONS = ("classic", "brawl", "items", "teams", "ffa", "past")
COPY_IGNORE = shutil.ignore_patterns(".git", "__pycache__", "logs")
MAX_JOBS = 4


def tier_workers(game: dict, max_jobs: int) -> int:
    """Tiered concurrency: 1v1 up to 4, 3-4 seat games up to 2, 5-8 seat games always 1."""
    seats = len(game["seats"])
    if seats <= 2:
        return max(1, min(max_jobs, 4))
    if seats <= 4:
        return max(1, min(max_jobs, 2))
    return 1


def needs_single_reverify(row: dict) -> bool:
    return row.get("status") != "normal" or (row.get("timeouts") or 0) > 0


def bot_command(folder: Path, given: str | None) -> str:
    if given:
        return given
    manifest = folder / "bot.json"
    if manifest.is_file():
        command = json.loads(manifest.read_text(encoding="utf-8")).get("command")
        if isinstance(command, list) and command:
            return " ".join(shlex.quote(str(part)) for part in command)
        if isinstance(command, str) and command.strip():
            return command
    for entry, command in (("bot.js", "node bot.js"), ("bot.py", "python bot.py")):
        if (folder / entry).is_file():
            return command
    raise SystemExit(f"{folder} 里没有 bot.json 的 command，也没有 bot.js / bot.py，请用 --cmd 指定启动命令")


def plan(scale: float, rng: random.Random, only: set[str], past: list[tuple[str, Path, str]]):
    """Every game: dict(section, label, mode, seats, teams, chat, seed, item...)."""
    def n(count):
        return max(1, round(count * scale))

    def seeds(count):
        return [rng.randrange(1, 2**31) for _ in range(count)]

    games = []

    def duel(section, label, mode, opponent, seed_list, item_mode=None):
        item_seed = rng.randrange(1, 2**31) if item_mode else None
        for i, seed in enumerate(seed_list):
            for side in (0, 1):
                seats = ["me", opponent] if side == 0 else [opponent, "me"]
                games.append(dict(section=section, label=label, mode=mode, item_mode=item_mode,
                                  item_seed=item_seed, item_index=i % 9 if item_mode else None,
                                  seats=seats, teams=None, chat=True, seed=seed))

    if "classic" in only:
        duel("classic", "经典", "classic", "laika", seeds(n(25)))
    if "brawl" in only:
        duel("brawl", "乱斗", "brawl", "laika", seeds(n(25)))
    if "items" in only:
        count = 9 if scale >= 1 else max(1, round(9 * scale))
        duel("items", "道具·相同", "item", "laika", seeds(count), "same")
        duel("items", "道具·不同", "item", "laika", seeds(count), "different")
    if "teams" in only:
        for label, lineup in FORMATIONS:
            groups = [g.split(",") for g in lineup.split("|")]
            seed_list = seeds(n(math.ceil(20 / len(groups))))
            chats = [True, False] if label in CHAT_OFF else [True]
            for chat in chats:
                for seed in seed_list:
                    for turn in range(len(groups)):
                        order = groups[turn:] + groups[:turn]
                        seats = [s for g in order for s in g]
                        teams = [t for t, g in enumerate(order) for _ in g]
                        games.append(dict(section="teams", label=label + ("" if chat else "·关队聊"),
                                          formation=label, mode="classic", seats=seats, teams=teams,
                                          chat=chat, seed=seed))
    if "ffa" in only:
        for size in (4, 8):
            for i, seed in enumerate(seeds(n(20))):
                seats = ["laika"] * size
                seats[i % size] = "me"
                games.append(dict(section="ffa", label=f"{size} 人混战", mode="classic", seats=seats,
                                  teams=None, chat=True, seed=seed))
    if "past" in only:
        for name, folder, command in past:
            duel("past", f"对{name}", "classic", f"past:{name}", seeds(n(25)))
    return games


def run_game(arena: Path, game: dict, me: tuple[Path, str], past: dict, out: Path, index: int):
    replay = out / "replays" / f"{index:04d}.ttrep"
    stderr_dir = out / "stderr" / f"{index:04d}"
    stderr_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="retest-") as temp:
        work = Path(temp)
        telemetry = work / "telemetry.json"
        argv = [str(arena), "--seed", str(game["seed"]), "--rounds", "1", "--json",
                "--telemetry", str(telemetry), "--replay", str(replay), "--bot-stderr", str(stderr_dir)]
        for seat, who in enumerate(game["seats"]):
            if who == "laika":
                argv += ["--bot", "laika"]
                continue
            folder, command = me if who == "me" else past[who[5:]]
            copy = work / f"seat{seat}"
            shutil.copytree(folder, copy, ignore=COPY_IGNORE)
            argv += ["--bot", "cmd:" + command, "--bot-dir", f"{seat}:{copy}"]
        if game["mode"] == "item":
            argv += ["--mode", "item", "--item-mode", game["item_mode"], "--item-seed", str(game["item_seed"]),
                     "--item-index", str(game["item_index"])]
        else:
            argv += ["--mode", game["mode"]]
        if game["teams"]:
            argv += ["--teams", ",".join(map(str, game["teams"]))]
        if not game["chat"]:
            argv += ["--no-team-chat"]
        started = time.monotonic()
        try:
            proc = subprocess.run(argv, cwd=work, capture_output=True, timeout=300)
        except subprocess.TimeoutExpired:
            return dict(status="error", error="竞技场 300 秒没结束，已停掉", seconds=time.monotonic() - started)
        seconds = time.monotonic() - started
        if proc.returncode != 0 or not telemetry.is_file():
            return dict(status="error", error=proc.stderr.decode("utf-8", "replace")[-400:], seconds=seconds)
        try:
            doc = json.loads(telemetry.read_text(encoding="utf-8"))
        except ValueError as exc:
            return dict(status="error", error=f"telemetry 读不出来：{exc}", seconds=seconds)
    if not any(stderr_dir.iterdir()):
        stderr_dir.rmdir()
    return dict(doc=doc, seconds=seconds, replay=str(replay.relative_to(out)))


def score(game: dict, doc: dict):
    seats = game["seats"]
    mine = [i for i, who in enumerate(seats) if who == "me"]
    status, faults = classify_round(doc, len(seats))
    if faults:
        status = "forfeit" if all("error" not in f and f.get("slot") in mine for f in faults) else "invalid"
    scores = doc["scores"]
    if status == "invalid":
        return status, None, faults, mine
    if status == "forfeit":
        return status, "loss", faults, mine
    if game["teams"]:
        ours = game["teams"][mine[0]]
        totals = Counter()
        for slot, team in enumerate(game["teams"]):
            totals[team] += scores[slot]
        best_other = max(v for t, v in totals.items() if t != ours)
        us = totals[ours]
    else:
        us = scores[mine[0]]
        best_other = max(s for i, s in enumerate(scores) if i not in mine)
    return status, ("win" if us > best_other else "loss" if us < best_other else "draw"), faults, mine


def texts(arena: Path, replay: Path, mine: list[int]):
    """The bot seats' thoughts and says, read back from the replay as [slot, text].

    A thought counts only when that seat's text changes; every say counts, since each one is a message.
    """
    proc = subprocess.run([str(arena), "replay", str(replay)], capture_output=True, timeout=120)
    thoughts, says, shown = [], [], {}
    for line in proc.stdout.decode("utf-8", "replace").splitlines():
        frame = json.loads(line)
        if frame.get("type") != "tick":
            continue
        for entry in frame.get("thought") or []:
            slot, text = entry.get("slot"), entry.get("text")
            if slot in mine and text and shown.get(slot) != text:
                shown[slot] = text
                thoughts.append([slot, text])
        for entry in frame.get("say") or []:
            if entry.get("slot") in mine and entry.get("text"):
                says.append([entry["slot"], entry["text"]])
    return thoughts, says


def record(arena, game, result, out):
    row = dict(game, seconds=round(result["seconds"], 2))
    if "doc" not in result:
        row.update(status="error", result=None, faults=[{"error": result.get("error")}])
        return row
    doc = result["doc"]
    status, outcome, faults, mine = score(game, doc)
    seats = doc["round_details"][0]["seats"] if doc.get("round_details") else []
    slots = doc.get("per_slot", [])
    thoughts, says = texts(arena, out / result["replay"], mine)
    row.update(
        status=status, result=outcome, faults=faults, scores=doc["scores"], ticks=doc.get("total_ticks"),
        candidate_slots=mine, replay=result["replay"],
        max_latency_ms=max((slots[i].get("max_latency_ms", 0) for i in mine), default=0),
        timeouts=sum(slots[i].get("timeouts", 0) for i in mine),
        late_replies=[[i, tick, ms] for i in mine for (_, tick), ms in
                      zip(slots[i].get("first_timeout_ticks", []), slots[i].get("first_timeout_reply_ms", []))],
        say_delivered=sum(seats[i].get("say_delivered", 0) for i in mine) if seats else None,
        thoughts=thoughts, says=says,
    )
    return row


def tally(rows):
    w = sum(r["result"] == "win" for r in rows)
    l = sum(r["result"] == "loss" for r in rows)
    d = sum(r["result"] == "draw" for r in rows)
    bad = sum(r["status"] != "normal" for r in rows)
    counted = w + l + d
    rate = f"{100 * w / counted:.1f}%" if counted else "—"
    slowest = max((r.get("max_latency_ms") or 0 for r in rows), default=0)
    timeouts = sum(r.get("timeouts") or 0 for r in rows)
    return w, l, d, rate, bad, slowest, timeouts


def top(counter: Counter, k=10):
    def short(text):
        return text if len(text) <= 40 else text[:39] + "…"
    return "；".join(f"“{short(text)}” {count} 次" for text, count in counter.most_common(k)) or "（没有）"


def stall_runs(rows):
    """Group each game's timeouts into stalls: consecutive ticks of one seat are one stall."""
    stalls, waited = [], []
    for index, row in enumerate(rows):
        last = {}
        for entry in row.get("late_replies") or []:
            slot, tick, ms = entry if isinstance(entry, list) else (None, None, entry)
            if tick is not None and last.get(slot) == tick - 1:
                last[slot] = tick
                continue
            last[slot] = tick
            stalls.append((index, slot, tick))
            if ms is not None:
                waited.append(ms)
    return stalls, waited


def seat_games(rows):
    return max(1, sum(len(r.get("candidate_slots") or []) for r in rows))


def report(rows, meta) -> str:
    lines = [f"# 复测结果：{meta['name']}", ""]
    jobs = meta.get("jobs", 1)
    if jobs <= 1:
        mode_note = "一次只跑一局"
    else:
        reverified = meta.get("single_reverified", 0)
        mode_note = (f"分级并发（1v1 {min(jobs, 4)} / 4人局 {min(jobs, 2)} / 6～8人局 1；"
                     f"超时或异常单核复验 {reverified} 局）")
    lines += [f"- bot 文件夹：`{meta['bot']}`，启动命令：`{meta['cmd']}`",
              f"- 种子：现场随机，起点 {meta['seed']}（用 `--seed {meta['seed']}` 能原样再跑一遍）",
              f"- 一共 {len(rows)} 局，用时 {meta['minutes']:.1f} 分钟，{mode_note}",
              f"- 竞技场：`{meta['arena']}`", ""]
    lines += ["## 成绩", "", "胜–负–平按 bot 这一方算；组队按整队算；混战是拿到第一才算胜。"
              "“异常”是崩溃、无效回复，或超时次数超过本局拍数 1%（向上取整）的局"
              "（bot 自己出问题算负，别人出问题不计入胜负）；没超过的零星超时只记在“超时次数”里，不影响胜负。"
              "“最慢一拍”不含每回合第 0 拍（第 0 拍最多等 1 秒）。", "",
              "| 项目 | 局数 | 胜–负–平 | 胜率 | 异常 | 最慢一拍 | 超时次数 |", "|---|---|---|---|---|---|---|"]
    labels = list(dict.fromkeys(r["label"] for r in rows))
    for label in labels:
        group = [r for r in rows if r["label"] == label]
        w, l, d, rate, bad, slowest, timeouts = tally(group)
        lines.append(f"| {label} | {len(group)} | {w}–{l}–{d} | {rate} | {bad} | {slowest:.1f} ms | {timeouts} |")
    on_off = []
    for label in CHAT_OFF:
        on = [r for r in rows if r["label"] == label]
        off = [r for r in rows if r["label"] == label + "·关队聊"]
        if on and off:
            a, b = tally(on), tally(off)
            on_off.append(f"| {label} | {a[0]}–{a[1]}–{a[2]}（{a[3]}） | {b[0]}–{b[1]}–{b[2]}（{b[3]}） |")
    if on_off:
        lines += ["", "## 开队聊 / 关队聊对照（同一批种子）", "", "| 队形 | 开队聊 | 关队聊 |", "|---|---|---|"] + on_off
    played = [r for r in rows if "thoughts" in r]
    if played:
        thoughts = Counter(text for r in played for _, text in r["thoughts"])
        changes = sum(len(r["thoughts"]) for r in played)
        lines += ["", "## 想法（头顶名牌里的字）", "",
                  f"- 每个 bot 座位每局平均换 {changes / seat_games(played):.1f} 次想法（同一句重发不算），"
                  f"一共 {len(thoughts)} 种不同的字，{sum(1 for r in played if r['thoughts'])} / {len(played)} 局有想法",
                  f"- 出现最多的 10 条（按换到这句的次数）：{top(thoughts)}"]
        team_rows = [r for r in played if r["teams"] and r["chat"]]
        if team_rows:
            says = Counter(text for r in team_rows for _, text in r["says"])
            heads = Counter(text.split()[0] for r in team_rows for _, text in r["says"] if text.split())
            sent = sum(len(r["says"]) for r in team_rows)
            delivered = [r["say_delivered"] for r in team_rows if r.get("say_delivered") is not None]
            lines += ["", "## 队聊（迷宫角上的字，只算开队聊的组队局）", "",
                      f"- 每个 bot 座位每局平均发 {sent / seat_games(team_rows):.1f} 条；"
                      f"一条送到几个队友就算几人次，每局平均送到 {sum(delivered) / max(1, len(delivered)):.1f} 人次；"
                      f"一共 {len(says)} 种不同的字",
                      f"- 最常见的 10 条：{top(says)}",
                      f"- 按第一个词归类（暗号式的消息看这一行）：{top(heads)}"]
    keep = [r for r in rows if r.get("keep_replay")]
    if keep:
        lines += ["", "## 录像（每种队形一局）", "", "在网页里点“回放”，选这些文件就能看到头顶想法和角上队聊。", ""]
        lines += [f"- {r['label']}：`{r['keep_replay']}`" for r in keep]
    errors = [(i, r) for i, r in enumerate(rows, start=1) if r["status"] == "error"]
    if errors:
        lines += ["", "## 没跑完的局", "", "竞技场本身出错（不是 bot 输了），这些局不计胜负：", ""]
        lines += [f"- 第 {i} 局 {r['label']} 种子 {r['seed']}：{(r['faults'][0].get('error') or '').strip()[:200]}"
                  for i, r in errors[:10]]
    stalls, waited = stall_runs(rows)
    if stalls:
        lines += ["", "## 超时是怎么来的", "",
                  f"bot 一共超时 {sum(r.get('timeouts') or 0 for r in rows)} 次，来自 {len(stalls)} 次卡顿。"
                  "连续几拍都超时算一次卡顿：卡住一下，后面几拍的回复也跟着晚到。"]
        if waited:
            lines.append(f"每次卡顿第一拍的回复最快 {min(waited):.1f} ms、最慢 {max(waited):.1f} ms 才到（时限 25 ms）。"
                         "晚几毫秒多半是 bot 自己算得慢；晚几百毫秒多半是电脑当时忙。")
    return "\n".join(lines) + "\n"


def shown(path: Path, root: Path) -> str:
    """仓库里的路径写成相对路径，结果.md 里就不带本机目录。"""
    try:
        return path.relative_to(root).as_posix()
    except ValueError:
        return str(path)


def redo_report(out: Path) -> int:
    rows = [json.loads(line) for line in (out / "results.jsonl").read_text(encoding="utf-8").splitlines() if line]
    meta = json.loads((out / "meta.json").read_text(encoding="utf-8"))
    meta.setdefault("minutes", sum(r.get("seconds") or 0 for r in rows) / 60)
    text = report(rows, meta)
    if len(rows) < meta.get("games", len(rows)):
        text = text.replace("\n\n", f"\n\n> 只跑完 {len(rows)} / {meta['games']} 局。\n\n", 1)
    (out / "结果.md").write_text(text, encoding="utf-8")
    print(text)
    return 0


def main(argv=None):
    configure_utf8_stdio()
    ap = argparse.ArgumentParser(description="一键复测：现场随机种子，一次一局")
    ap.add_argument("--bot", type=Path, help="bot 文件夹")
    ap.add_argument("--report-only", type=Path, metavar="DIR",
                    help="不跑局，只按 DIR 里的 results.jsonl 重新写 结果.md（比如中途停了以后）")
    ap.add_argument("--cmd", help="启动命令；不给就读 bot.json 的 command，或按 bot.js / bot.py 猜")
    ap.add_argument("--name", help="名字，用在输出文件夹和结果标题里；默认用文件夹名")
    ap.add_argument("--out", type=Path, help="输出文件夹，默认 retest/<名字>-<时间>")
    ap.add_argument("--arena", help="竞技场程序，默认 target/release/tank_arena")
    ap.add_argument("--only", help="只跑这几项，逗号分开：" + ",".join(SECTIONS))
    ap.add_argument("--scale", type=float, default=1.0, help="局数比例，0.2 = 每项约五分之一")
    ap.add_argument("--seed", type=int, help="种子起点；不给就现场随机")
    ap.add_argument("--no-past", action="store_true", help="不跑历届 bot")
    ap.add_argument("--jobs", type=int, default=MAX_JOBS,
                    help=f"分级并发上限（1～{MAX_JOBS}，默认 {MAX_JOBS}：1v1 最多 {MAX_JOBS}、4人局最多 2、6～8人局固定 1；并发出现超时或异常会自动单核复验）")
    args = ap.parse_args(argv)
    if args.report_only:
        return redo_report(args.report_only.resolve())
    if not args.bot:
        ap.error("要给 --bot（或者用 --report-only 重写结果）")
    if not 1 <= args.jobs <= MAX_JOBS:
        raise SystemExit(f"--jobs 取 1～{MAX_JOBS}")

    root = repo_root()
    folder = args.bot.resolve()
    if not folder.is_dir():
        raise SystemExit(f"找不到 bot 文件夹 {folder}")
    command = bot_command(folder, args.cmd)
    name = args.name or folder.name
    arena = resolve_arena_cmd(args.arena, root)
    if len(arena) != 1 or not Path(arena[0]).is_file():
        raise SystemExit("先运行 cargo build --release -p tank_arena，或用 --arena 指定竞技场程序")
    arena = Path(arena[0]).resolve()
    only = set(SECTIONS) if not args.only else {s.strip() for s in args.only.split(",")}
    if args.no_past:
        only.discard("past")
    unknown = only - set(SECTIONS)
    if unknown or not 0 < args.scale <= 5:
        raise SystemExit(f"--only 只能是 {','.join(SECTIONS)}；--scale 取 0～5")
    past = []
    for label, path, given in PAST_BOTS:
        where = (root / path).resolve()
        if where.is_dir() and where != folder:
            past.append((label, where, bot_command(where, given)))
    seed = args.seed if args.seed is not None else secrets.randbelow(2**31 - 1) + 1
    games = plan(args.scale, random.Random(seed), only, past)
    stamp = time.strftime("%Y%m%d-%H%M%S")
    out = (args.out or root / "retest" / f"{name}-{stamp}").resolve()
    (out / "replays").mkdir(parents=True, exist_ok=False)
    meta = dict(name=name, bot=shown(folder, root), cmd=command, seed=seed, arena=shown(arena, root),
                games=len(games), jobs=args.jobs, single_reverified=0)
    (out / "meta.json").write_text(json.dumps(meta, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")

    if args.jobs <= 1:
        print(f"复测 {name}：{len(games)} 局，一次一局。跑的时候电脑上别开别的程序，不然会挤出超时。")
    else:
        print(f"复测 {name}：{len(games)} 局，分级并发（1v1 {min(args.jobs, 4)} / 4人局 {min(args.jobs, 2)} / 6～8人局 1；"
              "并发出现超时或异常自动单核复验）。跑的时候电脑上别开别的重负载程序。")
    print(f"输出在 {out}")
    me = (folder, command)
    past_map = {label: (where, cmd) for label, where, cmd in past}
    rows_by_index: dict[int, dict] = {}
    started = time.monotonic()
    stopped = False
    done_count = 0
    reverified = 0

    def execute_one(index: int, game: dict) -> dict:
        result = run_game(arena, game, me, past_map, out, index)
        return record(arena, game, result, out)

    indexed = list(enumerate(games, start=1))
    # Group into tier-ordered batches so 4-way, 2-way and 1-way never contend with each other.
    batches: list[tuple[int, list[tuple[int, dict]]]] = []
    for w_target in sorted({tier_workers(g, args.jobs) for _, g in indexed}, reverse=True):
        group = [(idx, g) for idx, g in indexed if tier_workers(g, args.jobs) == w_target]
        if group:
            batches.append((w_target, group))

    try:
        for workers, batch in batches:
            if workers <= 1 or len(batch) <= 1:
                for index, game in batch:
                    row = execute_one(index, game)
                    rows_by_index[index] = row
                    done_count += 1
                    mark = {"win": "胜", "loss": "负", "draw": "平"}.get(row.get("result"), row["status"])
                    print(f"[{done_count}/{len(games)}] {row['label']} 种子 {game['seed']}：{mark}"
                          f"（{row['seconds']:.1f} 秒）", flush=True)
            else:
                to_reverify: list[tuple[int, dict]] = []
                with ThreadPoolExecutor(max_workers=workers) as pool:
                    futs = {pool.submit(execute_one, index, game): (index, game) for index, game in batch}
                    for fut in as_completed(futs):
                        index, game = futs[fut]
                        row = fut.result()
                        rows_by_index[index] = row
                        done_count += 1
                        mark = {"win": "胜", "loss": "负", "draw": "平"}.get(row.get("result"), row["status"])
                        extra = " [待单核复验]" if needs_single_reverify(row) else ""
                        print(f"[{done_count}/{len(games)}] {row['label']} 种子 {game['seed']}：{mark}"
                              f"（{row['seconds']:.1f} 秒，{workers}并发）{extra}", flush=True)
                        if needs_single_reverify(row):
                            to_reverify.append((index, game))
                for index, game in sorted(to_reverify, key=lambda x: x[0]):
                    prev_row = rows_by_index.get(index)
                    row = execute_one(index, game)
                    row["single_reverified"] = True
                    if prev_row is not None:
                        row["parallel_attempt"] = {
                            "workers": workers,
                            "status": prev_row.get("status"),
                            "result": prev_row.get("result"),
                            "timeouts": prev_row.get("timeouts", 0),
                            "max_ms": prev_row.get("max_ms"),
                            "seconds": prev_row.get("seconds"),
                            "faults": prev_row.get("faults"),
                        }
                    rows_by_index[index] = row
                    reverified += 1
                    mark = {"win": "胜", "loss": "负", "draw": "平"}.get(row.get("result"), row["status"])
                    print(f"  [单核复验 #{index}] {row['label']} 种子 {game['seed']}：{mark}"
                          f"（{row['seconds']:.1f} 秒，超时 {row.get('timeouts', 0)} 次）", flush=True)
    except KeyboardInterrupt:
        stopped = True
        print(f"\n中途停了：只跑完 {len(rows_by_index)} / {len(games)} 局，结果.md 只算这些局。")

    rows, kept = [], set()
    with (out / "results.jsonl").open("w", encoding="utf-8") as sink:
        for index, game in indexed:
            row = rows_by_index.get(index)
            if row is None:
                continue
            key = game.get("formation") or game["label"]
            if row.get("replay") and key not in kept and game["section"] in ("teams", "ffa"):
                kept.add(key)
                copy = out / f"录像-{key}.ttrep"
                shutil.copyfile(out / row["replay"], copy)
                row["keep_replay"] = copy.name
            rows.append(row)
            sink.write(json.dumps(row, ensure_ascii=False) + "\n")
    meta["minutes"] = (time.monotonic() - started) / 60
    meta["single_reverified"] = reverified
    (out / "meta.json").write_text(json.dumps(meta, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    text = report(rows, meta)
    if stopped:
        text = text.replace("\n\n", f"\n\n> 中途停了，只跑完 {len(rows)} / {len(games)} 局。\n\n", 1)
    (out / "结果.md").write_text(text, encoding="utf-8")
    print()
    print(text)
    return 130 if stopped else 0


if __name__ == "__main__":
    sys.exit(main())
