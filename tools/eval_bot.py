#!/usr/bin/env python3
"""
TankTrouble AI Arena — 多 Seed 并发黑盒评测与自我迭代驱动脚本 (eval_bot.py)

零第三方依赖（仅 Python 3 标准库），支持 Windows 与 Linux：
- 模式 1 (vs-laika)：你的 Bot 对战内置 Laika AI（默认）
- 模式 2 (selfplay)：多个你的 Bot 左右互搏
- 模式 3 (ab)：新版 Bot (--bot) 对战旧版 Bot (--opponent)，可选混入 Laika 陪练

特性：
- 多 Seed 并发执行，并自动按 Seed 轮换出生槽位（消除出生点与地图运气偏差）；
- 自动汇总胜率/得分、K/D、自杀率、存活帧、开火数、拾箱数、卡墙率、超时数、进程崩溃与 stderr 报错；
- 自动输出结构化 eval_report.json，可直接喂给 LLM Coding Agent 做定向自我迭代。
"""

from __future__ import annotations

import argparse
import concurrent.futures
import json
import os
import subprocess
import sys
from collections import Counter
from pathlib import Path
from typing import Any


def find_arena_bin(explicit: str | None) -> Path:
    if explicit:
        p = Path(explicit)
        if p.exists():
            return p
        raise FileNotFoundError(f"指定的 tank_arena 不存在: {p}")

    exe = "tank_arena.exe" if os.name == "nt" else "tank_arena"
    script_dir = Path(__file__).resolve().parent
    candidates = [
        script_dir / "bin" / exe,
        script_dir / exe,
    ]
    cargo_target = os.environ.get("CARGO_TARGET_DIR")
    if cargo_target:
        candidates.append(Path(cargo_target) / "release" / exe)
        candidates.append(Path(cargo_target) / "debug" / exe)
    repo_root = script_dir.parent
    candidates.extend(
        [
            repo_root / "target" / "release" / exe,
            repo_root / "target" / "debug" / exe,
            Path("target/release") / exe,
            Path("target/debug") / exe,
        ]
    )
    if os.name == "nt":
        local_app = os.environ.get("LOCALAPPDATA")
        if local_app:
            candidates.append(Path(local_app) / "tank-trouble-arena-target" / "release" / exe)
            candidates.append(Path(local_app) / "tank-trouble-arena-target" / "debug" / exe)
    for c in candidates:
        if c.exists():
            return c
    raise FileNotFoundError(
        "未找到 tank_arena 可执行文件。请先运行 `cargo build --release -p tank_arena` "
        "或通过 `--arena-bin <path>` 指定路径。"
    )


def build_seat_plan(
    mode: str,
    tanks: int,
    bot_cmd: str,
    opponent_cmd: str | None,
    bot_copies: int,
    seed_index: int,
    ally_cmd: str | None = None,
    ally_copies: int = 0,
) -> tuple[list[tuple[str, str | None]], list[int], list[int], list[int], list[int]]:
    """
    返回 (slots, candidate_slots, opponent_slots, primary_bot_slots, ally_slots)。
    slots[i] = (role_label, cmd_or_none_for_laika)，按 seed_index 轮换槽位消除出生点偏差。
    """
    raw: list[tuple[str, str | None]] = []
    if mode == "selfplay":
        for i in range(tanks):
            raw.append((f"candidate_{i + 1}", bot_cmd))
    elif mode == "ab":
        if not opponent_cmd:
            raise ValueError("ab 模式必须提供 --opponent <cmd>")
        c_count = max(1, min(bot_copies, tanks - 1))
        o_count = min(c_count, tanks - c_count)
        for i in range(c_count):
            raw.append((f"candidate_{i + 1}", bot_cmd))
        for i in range(o_count):
            raw.append((f"opponent_{i + 1}", opponent_cmd))
        while len(raw) < tanks:
            raw.append(("laika", None))
    else:  # vs-laika (supports optional --ally teammates)
        c_count = max(1, min(bot_copies, tanks - 1))
        for i in range(c_count):
            raw.append((f"candidate_{i + 1}", bot_cmd))
        if ally_cmd and ally_copies > 0:
            a_count = min(ally_copies, max(0, tanks - len(raw)))
            for i in range(a_count):
                raw.append((f"candidate_ally_{i + 1}", ally_cmd))
        while len(raw) < tanks:
            raw.append(("laika", None))

    if mode == "ab" and seed_index % 2 == 1:
        cands = [x for x in raw if x[0].startswith("candidate")]
        opps = [x for x in raw if x[0].startswith("opponent")]
        laikas = [x for x in raw if x[0] == "laika"]
        raw = opps + cands + laikas

    cand_slots = [idx for idx, (role, _) in enumerate(raw) if role.startswith("candidate")]
    primary_slots = [idx for idx, (role, _) in enumerate(raw) if role.startswith("candidate_") and not role.startswith("candidate_ally_")]
    ally_slots = [idx for idx, (role, _) in enumerate(raw) if role.startswith("candidate_ally_")]
    opp_slots = [idx for idx, (role, _) in enumerate(raw) if not role.startswith("candidate")]
    return raw, cand_slots, opp_slots, primary_slots, ally_slots


def run_single_seed(
    arena_bin: Path,
    seed: int,
    seed_index: int,
    args: argparse.Namespace,
    out_dir: Path,
) -> dict[str, Any]:
    slots, cand_slots, opp_slots, primary_slots, ally_slots = build_seat_plan(
        args.mode,
        args.tanks,
        args.bot,
        args.opponent,
        args.copies,
        seed_index,
        ally_cmd=args.ally,
        ally_copies=args.ally_copies,
    )
    tel_path = out_dir / f"seed_{seed}.telemetry.json"
    rep_path = out_dir / f"seed_{seed}.ttrep" if args.save_replays else None

    cmd = [
        str(arena_bin),
        "--tanks",
        str(args.tanks),
        "--rounds",
        str(args.rounds),
        "--seed",
        str(seed),
        "--delay",
        str(args.delay),
        "--timeout-ms",
        str(args.timeout_ms),
        "--telemetry",
        str(tel_path),
    ]
    if args.teams:
        cmd.extend(["--teams", args.teams])
    if rep_path is not None:
        cmd.extend(["--replay", str(rep_path)])
    for _role, bot_cmd in slots:
        if bot_cmd is not None:
            cmd.extend(["--bot", bot_cmd])

    proc = subprocess.run(cmd, capture_output=True, text=True)
    if proc.returncode != 0:
        return {
            "seed": seed,
            "ok": False,
            "error": f"tank_arena exited with {proc.returncode}: {proc.stderr.strip() or proc.stdout.strip()}",
        }

    data = json.loads(tel_path.read_text(encoding="utf-8"))
    return {
        "seed": seed,
        "ok": True,
        "cand_slots": cand_slots,
        "primary_slots": primary_slots,
        "ally_slots": ally_slots,
        "opp_slots": opp_slots,
        "replay": str(rep_path) if rep_path else None,
        "telemetry_path": str(tel_path),
        "telemetry": data,
    }


def summarize_group(results: list[dict[str, Any]], key: str) -> dict[str, Any]:
    score = team_round_wins = kills = friendly_kills = deaths = suicides = pings_sent = alive_ticks = 0
    shots = crates = idle_ticks = timeouts = crashes = 0
    lat_avgs: list[float] = []
    lat_p95s: list[float] = []
    lat_maxs: list[float] = []
    stderr_samples: list[str] = []
    death_weapons: Counter[str] = Counter()
    death_threats: Counter[str] = Counter()
    slot_entries = 0

    for res in results:
        if not res.get("ok"):
            continue
        tel = res["telemetry"]
        bots = tel.get("bots", [])
        target_slots = set(res[key])
        slot_entries += len(target_slots)
        # 按队去重计算真实回合胜场：同队每名队员每赢一局都会 +1，因此每个队伍只取 1 名代表分数累加。
        seen_teams: set[int] = set()
        for b in bots:
            if b.get("slot") not in target_slots:
                continue
            b_score = int(b.get("score", 0))
            score += b_score
            b_team = b.get("team")
            if b_team is None:
                team_round_wins += b_score
            elif b_team not in seen_teams:
                seen_teams.add(b_team)
                team_round_wins += b_score
            kills += int(b.get("kills", 0))
            friendly_kills += int(b.get("friendly_kills", 0))
            deaths += int(b.get("deaths", 0))
            suicides += int(b.get("suicides", 0))
            pings_sent += int(b.get("pings_sent", 0))
            alive_ticks += int(b.get("alive_ticks", 0))
            shots += int(b.get("shots_fired", 0))
            crates += int(b.get("crates_picked", 0))
            idle_ticks += int(b.get("idle_ticks", 0))
            timeouts += int(b.get("timeouts", 0))
            lat = b.get("latency_ms")
            if isinstance(lat, dict):
                if isinstance(lat.get("avg"), (int, float)):
                    lat_avgs.append(float(lat["avg"]))
                if isinstance(lat.get("p95"), (int, float)):
                    lat_p95s.append(float(lat["p95"]))
                if isinstance(lat.get("max"), (int, float)):
                    lat_maxs.append(float(lat["max"]))
            if b.get("exit_code") is not None:
                crashes += 1
            for line in b.get("stderr_tail", []):
                if len(stderr_samples) < 10 and line not in stderr_samples:
                    stderr_samples.append(line)

        for ev in tel.get("events", []):
            if ev.get("victim") in target_slots:
                death_weapons[str(ev.get("killer_weapon", "unknown"))] += 1
                death_threats[str(ev.get("nearest_threat_kind", "unknown"))] += 1

    kd = round(kills / max(1, deaths), 3)
    suicide_rate = round(suicides / max(1, deaths), 3)
    friendly_fire_rate = round(friendly_kills / max(1, kills + friendly_kills), 3)
    idle_rate = round(idle_ticks / max(1, alive_ticks), 3)
    latency_summary = (
        {
            "avg": round(sum(lat_avgs) / len(lat_avgs), 2),
            "p95": round(max(lat_p95s), 2),
            "max": round(max(lat_maxs), 2),
        }
        if lat_avgs
        else None
    )
    return {
        "entries": slot_entries,
        "score": score,
        "round_wins": team_round_wins,
        "kills": kills,
        "friendly_kills": friendly_kills,
        "friendly_fire_rate": friendly_fire_rate,
        "deaths": deaths,
        "suicides": suicides,
        "pings_sent": pings_sent,
        "kd": kd,
        "suicide_rate": suicide_rate,
        "alive_ticks": alive_ticks,
        "shots_fired": shots,
        "crates_picked": crates,
        "idle_ticks": idle_ticks,
        "idle_rate": idle_rate,
        "timeouts": timeouts,
        "latency_ms": latency_summary,
        "crashes": crashes,
        "stderr_samples": stderr_samples,
        "death_by_weapon": dict(death_weapons.most_common(6)),
        "death_by_threat": dict(death_threats.most_common(6)),
    }


def main() -> int:
    parser = argparse.ArgumentParser(
        description="TankTrouble AI Arena — 多 Seed 并发黑盒评测与自我迭代驱动脚本"
    )
    parser.add_argument("--bot", required=True, help='待测 Bot 启动命令，例如 "python3 my_bot.py"')
    parser.add_argument("--opponent", default=None, help="ab 模式下的旧版/对手 Bot 启动命令")
    parser.add_argument(
        "--mode",
        choices=["vs-laika", "selfplay", "ab"],
        default="vs-laika",
        help="评测模式（默认 vs-laika）",
    )
    parser.add_argument("--tanks", type=int, default=4, help="每局总坦克数 2~16（默认 4）")
    parser.add_argument("--copies", type=int, default=1, help="待测 Bot 在单局中占用的席位数（默认 1）")
    parser.add_argument("--ally", default=None, help="可选：与待测 Bot 同队协作的另一款外部 Bot 启动命令")
    parser.add_argument("--ally-copies", type=int, default=0, help="同队协作 Bot 占用的席位数（默认 0）")
    parser.add_argument(
        "--teams",
        default=None,
        help="可选：逗号分隔的队伍分配（如 1,1,1,1,1,1,2,2；0 表示 FFA）。槽位顺序固定为 [--bot x copies, --ally x ally-copies, Laika x 其余]",
    )
    parser.add_argument("--rounds", type=int, default=10, help="每个 seed 跑多少回合（默认 10）")
    parser.add_argument(
        "--seeds",
        default="101,202,303,404,505",
        help="逗号分隔的随机种子列表（默认 101,202,303,404,505）",
    )
    parser.add_argument("--delay", type=int, default=0, help="外部 Bot 观测延迟 tick 数（默认 0）")
    parser.add_argument("--timeout-ms", type=int, default=25, help="单帧硬超时毫秒数（默认 25）")
    parser.add_argument(
        "--jobs",
        type=int,
        default=None,
        help="并发 seed 进程数（留空时自动按 CPU 核数与单局外部 Bot 总数限流，避免多子进程超卖导致调度超时）",
    )
    parser.add_argument("--arena-bin", default=None, help="tank_arena 可执行文件路径（留空自动查找）")
    parser.add_argument("--out", default="eval_out", help="输出目录（默认 eval_out）")
    parser.add_argument("--save-replays", action="store_true", help="同时保存每个 seed 的 .ttrep 回放")
    args = parser.parse_args()

    arena_bin = find_arena_bin(args.arena_bin)
    seeds = [int(s.strip()) for s in args.seeds.split(",") if s.strip()]
    out_dir = Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)

    bots_per_match = (
        args.tanks
        if args.mode == "selfplay"
        else max(1, args.copies + (args.ally_copies if args.ally else 0) + (args.copies if args.mode == "ab" else 0))
    )
    cpu_cnt = os.cpu_count() or 2
    jobs = args.jobs if args.jobs is not None else max(1, cpu_cnt // max(2, bots_per_match))

    results: list[dict[str, Any]] = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=max(1, jobs)) as pool:
        futs = [
            pool.submit(run_single_seed, arena_bin, seed, idx, args, out_dir)
            for idx, seed in enumerate(seeds)
        ]
        for fut in concurrent.futures.as_completed(futs):
            results.append(fut.result())

    results.sort(key=lambda r: r["seed"])
    errors = [r for r in results if not r.get("ok")]
    ok_results = [r for r in results if r.get("ok")]

    cand_summary = summarize_group(ok_results, "cand_slots")
    primary_summary = summarize_group(ok_results, "primary_slots") if args.ally and args.ally_copies > 0 else None
    ally_summary = summarize_group(ok_results, "ally_slots") if args.ally and args.ally_copies > 0 else None
    opp_summary = summarize_group(ok_results, "opp_slots") if args.mode != "selfplay" else None

    total_rounds = len(ok_results) * args.rounds
    cand_win_rate = round(cand_summary["round_wins"] / max(1, total_rounds), 3)

    report = {
        "mode": args.mode,
        "bot": args.bot,
        "ally": args.ally,
        "opponent": args.opponent,
        "tanks": args.tanks,
        "copies": args.copies,
        "ally_copies": args.ally_copies,
        "teams": args.teams,
        "jobs": jobs,
        "rounds_per_seed": args.rounds,
        "seeds": seeds,
        "total_rounds": total_rounds,
        "candidate_win_rate": cand_win_rate,
        "candidate": cand_summary,
        "primary_bot": primary_summary,
        "ally_bot": ally_summary,
        "opponents": opp_summary,
        "runner_errors": errors,
        "per_seed": [
            {
                "seed": r["seed"],
                "telemetry_path": r.get("telemetry_path"),
                "replay": r.get("replay"),
                "candidate_score": sum(
                    b.get("score", 0)
                    for b in r["telemetry"].get("bots", [])
                    if b.get("slot") in r["cand_slots"]
                ),
            }
            for r in ok_results
        ],
    }

    report_path = out_dir / "eval_report.json"
    report_path.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")

    print("=" * 64)
    print(
        f"Eval [{args.mode}] | {len(ok_results)}/{len(seeds)} seeds x {args.rounds} rounds "
        f"({total_rounds} rounds total, {args.tanks} tanks)"
    )
    print(
        f"Candidate: round_wins={cand_summary['round_wins']}/{total_rounds} (win_rate={cand_win_rate:.1%}, raw_score={cand_summary['score']}) "
        f"K/D={cand_summary['kills']}/{cand_summary['deaths']} ({cand_summary['kd']}) "
        f"ff={cand_summary['friendly_kills']} ({cand_summary['friendly_fire_rate']:.1%}) "
        f"suicides={cand_summary['suicides']} ({cand_summary['suicide_rate']:.1%}) "
        f"pings={cand_summary['pings_sent']}"
    )
    lat_str = (
        f" | latency avg={cand_summary['latency_ms']['avg']}ms p95={cand_summary['latency_ms']['p95']}ms max={cand_summary['latency_ms']['max']}ms"
        if cand_summary.get("latency_ms")
        else ""
    )
    print(
        f"Activity : shots={cand_summary['shots_fired']} crates={cand_summary['crates_picked']} "
        f"idle_rate={cand_summary['idle_rate']:.1%} timeouts={cand_summary['timeouts']} "
        f"crashes={cand_summary['crashes']}{lat_str}"
    )
    if primary_summary and ally_summary:
        print(
            f"  Primary: K/D={primary_summary['kills']}/{primary_summary['deaths']} ({primary_summary['kd']}) "
            f"ff={primary_summary['friendly_kills']} suicides={primary_summary['suicides']} "
            f"pings={primary_summary['pings_sent']} timeouts={primary_summary['timeouts']}"
        )
        print(
            f"  Ally   : K/D={ally_summary['kills']}/{ally_summary['deaths']} ({ally_summary['kd']}) "
            f"ff={ally_summary['friendly_kills']} suicides={ally_summary['suicides']} "
            f"pings={ally_summary['pings_sent']} timeouts={ally_summary['timeouts']}"
        )
    if cand_summary["death_by_threat"]:
        print(f"Deaths by threat: {cand_summary['death_by_threat']}")
    if cand_summary["stderr_samples"]:
        print("Bot stderr samples:")
        for line in cand_summary["stderr_samples"][:5]:
            print(f"  ! {line}")
    if opp_summary:
        opp_win_rate = round(opp_summary["round_wins"] / max(1, total_rounds), 3)
        print(
            f"Opponents: round_wins={opp_summary['round_wins']}/{total_rounds} (win_rate={opp_win_rate:.1%}, raw_score={opp_summary['score']}) "
            f"K/D={opp_summary['kills']}/{opp_summary['deaths']} ({opp_summary['kd']}) "
            f"ff={opp_summary['friendly_kills']} suicides={opp_summary['suicides']} "
            f"pings={opp_summary['pings_sent']}"
        )
    if errors:
        print(f"Runner errors ({len(errors)}):")
        for e in errors[:3]:
            print(f"  ! seed {e['seed']}: {e['error']}")
    print(f"Report saved to: {report_path}")
    print("=" * 64)
    return 0 if not errors else 1


if __name__ == "__main__":
    sys.exit(main())
