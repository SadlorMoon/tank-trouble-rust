"""Render completed T13 ledger entries as Chinese Markdown evidence tables."""

import argparse
from collections import Counter
import json
from pathlib import Path
from statistics import median
import sys


ITEMS = ("laser", "frag", "gatling", "homing", "remote", "death_ray", "mine", "shield", "el_toro")
GROUPS = {
    "1": "经典", "2": "乱斗", "3a": "道具同项", "3b": "道具异项", "4": "经典旧版对照",
    "9a": "道具同项覆盖", "9b": "道具异项覆盖", "say_on": "2v2 队聊开", "say_off": "2v2 队聊关",
    "check": "运行检查", "debug": "调试",
}
STATUSES = {"normal": "正常", "forfeit": "弃权", "invalid": "无效", "error": "错误"}
ROLES = {"candidate": "候选", "opponent": "对手"}
ITEM_FIELDS = ("grant", "pick", "use", "absorb", "held_death", "kill")
REPLY_FIELDS = ("shots_fired", "kills", "deaths")
KIND_SCORE = {"loss": 0, "draw": 1, "win": 2}


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def table(headings, rows):
    print("| " + " | ".join(headings) + " |")
    print("| " + " | ".join("---" for _ in headings) + " |")
    for row in rows:
        print("| " + " | ".join(str(value) for value in row) + " |")
    print()


def value(number):
    return "—" if number is None else str(number)


def slash(*numbers):
    return "/".join(value(n) for n in numbers)


def wld(stats):
    return "–".join(str(stats[k]) for k in ("wins", "losses", "draws"))


def status_counts(status):
    return "、".join(f"{label} {status.get(key, 0)}" for key, label in STATUSES.items())


def attempts(base, cases):
    for i, case in enumerate(cases, 1):
        for attempt in sorted((base / f"{i:03d}").glob("try-*")):
            result_path = attempt / "result.json"
            if result_path.is_file():
                yield case, read(result_path), attempt
                break


def observed_slots(rows):
    totals = {role: Counter() for role in ROLES}
    for case, record, attempt in rows:
        if "detail" not in record:
            continue
        for slot in read(attempt / "telemetry.json")["per_slot"]:
            role = "candidate" if slot["slot"] in case["candidate_slots"] else "opponent"
            totals[role].update({k: slot[k] for k in REPLY_FIELDS})
            if slot["end_status"] not in (None, "ok"):
                totals[role]["end_faults"] += 1
    return totals


def print_groups(groups, rows_by_group):
    rows = []
    for group, s in groups.items():
        p = s["physical_all"]
        cap = sum(row.get("detail", {}).get("ticks") == 1500 for _, row, _ in rows_by_group[group])
        rows.append((GROUPS.get(group, group), s["opponent"], slash(s["valid"], s["scheduled"]), wld(s),
                     " / ".join(wld(x) if x["scheduled"] else "—" for x in s["sides"]), status_counts(s["status"]),
                     f"{s['seconds']:.3f} / {s['startup_ms']/1000:.3f}",
                     slash(p["samples"], p["median_first_death"], p["no_death"], cap)))
    table(("模式", "对手", "有效/排期", "胜–负–平", "正向/反向胜–负–平", "状态", "墙钟/启动（秒）",
           "有观测/首死中位拍/无人阵亡/达 1500 拍"), rows)


def print_crate_timing(groups):
    rows = []
    for group, stats in groups.items():
        for key, label in (("physical_all", "全体观测"), ("physical_normal", "正常局观测")):
            if key not in stats:
                continue
            physical = stats[key]
            c = physical["coverage"]
            rows.append((GROUPS.get(group, group), label, physical["samples"],
                         value(physical["median_first_death"]), physical["no_death"],
                         *("，".join(slash(*c[f"{kind}_{period}"]) for kind in ("attempt", "spawn", "pick"))
                           for period in ("before", "same_tick", "no_death_to_end"))))
    table(("模式", "样本", "有观测", "首死中位拍", "无人阵亡局", "首死前尝试、生成、拾取（局数）",
           "首死同拍尝试、生成、拾取（局数）", "无人阵亡局至结束尝试、生成、拾取（局数）"), rows)


def print_roles(groups, rows_by_group):
    rows = []
    for group, stats in groups.items():
        physical = stats["physical_all"]
        slot_totals = observed_slots(rows_by_group[group])
        for role, label in ROLES.items():
            s = physical["totals"][role]
            observed_deaths = [t for t in s["first_death_ticks"] if t is not None]
            seats = len(s["first_death_ticks"])
            combat = slot_totals[role]
            rows.append((GROUPS.get(group, group), label, seats,
                         slash(*(combat[k] if seats else None for k in REPLY_FIELDS), s["suicides"]),
                         slash(median(observed_deaths) if observed_deaths else None, seats - len(observed_deaths)),
                         slash(s["timeouts"], s["invalid_replies"], s["crashes"], combat["end_faults"]),
                         slash(s["friendly_hits"], s["friendly_kills"]),
                         slash(*(s[k] for k in ("say_submitted", "say_sent", "say_delivered", "say_received")))))
    table(("模式", "角色", "有观测座席局", "发射/击杀/阵亡/自杀", "座席首死中位拍/未记录阵亡座席局",
           "回包超时/无效回包/进程崩溃/结算异常", "友伤接触/友杀", "队聊提交/受理/送达/接收"), rows)


def print_items(groups):
    print("候选道具事件顺序为发放/拾取/主动使用/护盾吸收/持有时阵亡/击杀。指标不适用时用 `—`。")
    print()
    columns = []
    for group, stats in groups.items():
        label = GROUPS.get(group, group)
        columns.append((label, stats["physical_all"]))
        if "physical_normal" in stats:
            columns.append((label + "正常局", stats["physical_normal"]))
    rows = []
    for item in ITEMS:
        cells = []
        for _, physical in columns:
            from_item = physical["items"]["candidate"][item]
            cells.append(slash(*(from_item[k] if physical["samples"] else None for k in ITEM_FIELDS)))
        rows.append([item, *cells])
    table(("道具", *(label for label, _ in columns)), rows)
    allocations = []
    for group, stats in groups.items():
        seats = zip(stats.get("draws_by_seat", ()), stats.get("missing_by_seat", ()))
        for seat, (counts, missing) in enumerate(seats):
            allocations.append((GROUPS.get(group, group), seat, len(counts),
                                "、".join(f"{item}×{count}" for item, count in counts.items()) or "—",
                                "、".join(missing) or "无"))
    if allocations:
        print("每席开局抽签只统计每对的正向局，镜像局沿用同一分配。")
        print()
        table(("模式", "物理席", "已观测种数/9", "已观测分配", "未覆盖"),
              [(mode, seat, f"{count}/9", counts, missing)
               for mode, seat, count, counts, missing in allocations])


def initial_control(row):
    detail = row.get("detail")
    if not detail:
        return None
    return (detail["layout_id"], detail["initial_checksum"], detail["opening_items"], row["budget"],
            {k: v for k, v in row["rules"].items() if k != "team_chat"})


def print_chat_pairs(rows_by_group, errors):
    if "say_on" not in rows_by_group or "say_off" not in rows_by_group:
        return
    rows = []
    for group in ("say_on", "say_off"):
        rows.append({(c["seed"], c["side"], tuple(c["candidate_slots"])): r for c, r, _ in rows_by_group[group]})
    failed_seeds = {error[1] for error in errors if len(error) == 3 and error[0] in ("say_on", "say_off", "teams")}
    paired = Counter()
    normal = Counter()
    for seed_side in sorted(rows[0].keys() | rows[1].keys()):
        on, off = (group.get(seed_side, {}) for group in rows)
        if (seed_side[0] in failed_seeds or not initial_control(on) or initial_control(on) != initial_control(off)
                or on.get("result") not in KIND_SCORE or off.get("result") not in KIND_SCORE):
            paired["unusable"] += 1
            continue
        difference = KIND_SCORE[on["result"]] - KIND_SCORE[off["result"]]
        direction = "better" if difference > 0 else "worse" if difference < 0 else "same"
        paired[direction] += 1
        if on["status"] == off["status"] == "normal":
            normal[direction] += 1
    table(("以种子及候选座席配对的队聊开关对照", "开启较优", "结果相同", "开启较差", "不可比较"),
          [("有效计分局（胜 > 平 > 负）", paired["better"], paired["same"], paired["worse"], paired["unusable"]),
           ("两边均为正常局", normal["better"], normal["same"], normal["worse"], "—")])


def print_issues(result):
    for issue in result["pair_and_draw_errors"]:
        print(f"- 换边或抽签校验 {json.dumps(issue, ensure_ascii=False)}")
    for issue in result["abnormal"]:
        print(f"- 第 {issue['case']:03d} 局为{STATUSES[issue['status']]}。"
              f"原始诊断 `{json.dumps(issue['faults'], ensure_ascii=False)}`。")
    for attempt in result["interrupted"]:
        elapsed = "未知" if attempt["seconds"] is None else f"{attempt['seconds']:.3f} 秒"
        print(f"- 中断尝试 `{attempt['path']}`，用时 {elapsed}。")
    if any(result[k] for k in ("pair_and_draw_errors", "abnormal", "interrupted")):
        print()


def print_job(base, job):
    result = read(base / "summary.json")
    notes = read(base / "notes.json")
    rows_by_group = {group: [] for group in result["groups"]}
    for case, record, attempt in attempts(base, job["cases"]):
        rows_by_group[case["group"]].append((case, record, attempt))
    version = job.get("first_normal", result["version"])
    usage = json.dumps(notes.get("model_usage"), ensure_ascii=False)
    print(f"### {job['id']} · {version}\n")
    print(f"有效 {result['valid']}/{result['scheduled']} 局，胜–负–平 {wld(result)}。"
          f"实报 {result['reported_games']} 局，启动 {result['actual_launches']} 次，"
          f"已计墙钟 {result['seconds']:.3f} 秒，未知中断耗时 {result['unknown_interruption_seconds']} 次。"
          f"模型用量 `{usage}`。\n")
    print_groups(result["groups"], rows_by_group)
    print_crate_timing(result["groups"])
    print_roles(result["groups"], rows_by_group)
    print_items(result["groups"])
    print_chat_pairs(rows_by_group, result["pair_and_draw_errors"])
    print_issues(result)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--run", type=Path, required=True, help="读取已有 T13 训练目录")
    parser.add_argument("--job", action="append", help="只输出指定任务，可重复使用")
    args = parser.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")
    training = read(args.run / "training.json")
    totals = read(args.run / "totals.json")
    jobs = training["jobs"]
    if args.job:
        unknown = set(args.job) - {job["id"] for job in jobs}
        if unknown:
            parser.error("未知任务 " + "、".join(sorted(unknown)))
        jobs = [job for job in jobs if job["id"] in args.job]
    print("## 评测数据\n")
    print(f"账本 `{training['training_id']}`，{training['track']} 档完整评测计次 {training['full_count']}，"
          f"当前冻结最佳 `{training['best'] or '待选'}`。已登记实报 {totals['reported_games']} 局、"
          f"启动 {totals['actual_launches']} 次、墙钟 {totals['seconds']:.3f} 秒，"
          f"未知中断耗时 {totals['unknown_interruption_seconds']} 次。\n")
    print("墙钟含启动。物理和席位数据取有遥测的游戏。首死按 25 拍/秒记时，分母为零的比例不作推断。\n")
    for job in jobs:
        base = args.run / job["id"]
        if (base / "summary.json").is_file():
            print_job(base, job)
        else:
            print(f"### {job['id']} · {job['version']}\n\n正在评测，完整汇总待生成。\n")


if __name__ == "__main__":
    main()
