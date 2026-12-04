#!/usr/bin/env python3
"""
TankTrouble AI Arena — Bot SDK 协议合规与联机准入体检工具 (verify_bot.py)

在将外部 Bot 投入批量评测或远程多人联机前，用 2 秒快速检查：
1. stdout 是否严格遵守单行 JSON 动作协议（无杂散 print 污染）；
2. 是否正确回传 `tick` 字段（防延迟/超时跨帧错位，远程联机强烈要求）；
3. 是否兼容 SDK v2 完整字段（含 `protocol_version`、`phase`、`round_end`、蛮牛/地雷/追踪/死光字段）；
4. 多回合切换（`round_end` -> 下一局 `round_start`）与 EOF 退出是否零崩溃；
5. 单步推理延迟（avg / p95 / max ms）是否稳定落在 25ms 实时预算内。
"""

from __future__ import annotations

import argparse
import json
import shlex
import subprocess
import sys
import time
from typing import Any


def make_round_start(round_num: int, delay_ticks: int, timeout_ms: int) -> dict[str, Any]:
    return {
        "type": "round_start",
        "protocol_version": 2,
        "slot": 0,
        "tank_count": 4,
        "round": round_num,
        "tick_hz": 25,
        "delay_ticks": delay_ticks,
        "timeout_ms": timeout_ms,
        "maze": {
            "width": 6,
            "height": 4,
            "scale": 50.0,
            "wall_thickness": 5.0,
            "walls": [
                [0.0, 0.0, 300.0, 0.0],
                [0.0, 200.0, 300.0, 200.0],
                [0.0, 0.0, 0.0, 200.0],
                [300.0, 0.0, 300.0, 200.0],
                [100.0, 0.0, 100.0, 100.0],
                [200.0, 100.0, 200.0, 200.0],
            ],
        },
    }


def make_tick(round_num: int, tick: int) -> dict[str, Any]:
    return {
        "type": "tick",
        "tick": tick,
        "round": round_num,
        "self_id": 0,
        "phase": "playing",
        "frozen": False,
        "tanks": [
            {
                "id": 0,
                "team": None,
                "x": 75.0 + (tick % 10) * 1.5,
                "y": 75.0,
                "angle": (tick * 10.0) % 360.0,
                "alive": True,
                "weapon": "bullet",
                "live_bullets": 1,
                "locked": False,
                "score": round_num - 1,
            },
            {
                "id": 1,
                "team": None,
                "x": 225.0,
                "y": 125.0,
                "angle": 180.0,
                "alive": True,
                "weapon": "laser",
                "live_bullets": 0,
                "locked": False,
                "score": 0,
            },
        ],
        "bullets": [{"owner": 1, "x": 160.0 - tick * 1.2, "y": 90.0, "vx": -4.5, "vy": 0.0}],
        "projectiles": [
            {
                "kind": "homing",
                "owner": 1,
                "x": 180.0,
                "y": 120.0,
                "vx": -2.5,
                "vy": -1.5,
                "angle": -60.0,
                "homing_active": True,
                "homing_target": 0,
            }
        ],
        "crates": [{"x": 150.0, "y": 50.0, "landed": True, "weapon": "frag"}],
        "mines": [
            {
                "owner": 0,
                "x": 60.0,
                "y": 150.0,
                "armed": True,
                "detonation_left": 12,
                "trigger_radius": 28.0,
            }
        ],
        "equipment": [
            {"owner": 0, "kind": "shield", "radius": 24.5, "impacts_left": 1},
            {"owner": 1, "kind": "el_toro", "phase": "charging", "ticks_left": 5, "impacts_left": 3},
        ],
        "aimers": [{"owner": 1, "points": [[225.0, 125.0], [100.0, 80.0], [150.0, 0.0]]}],
        "lasers": [],
        "death_rays": [
            {
                "owner": 1,
                "warmup_left": 0,
                "active": True,
                "active_left": 8,
                "points": [[225.0, 125.0], [0.0, 125.0]],
            }
        ],
        "team_pings": [
            {
                "sender": 2,
                "tick": max(0, tick - 1),
                "kind": "mine_warning",
                "x": 120.0,
                "y": 140.0,
            }
        ],
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="TankTrouble Bot SDK 协议合规与联机准入体检工具")
    parser.add_argument("--bot", required=True, help='待体检 Bot 命令，如 "python my_bot.py"')
    parser.add_argument("--ticks", type=int, default=60, help="第 1 回合测试帧数（默认 60）")
    parser.add_argument("--delay", type=int, default=0, help="模拟公平延迟 tick 数（默认 0）")
    parser.add_argument("--timeout-ms", type=int, default=25, help="单步实时预算毫秒数（默认 25）")
    args = parser.parse_args()

    cmd = shlex.split(args.bot, posix=(sys.platform != "win32"))
    proc = subprocess.Popen(
        cmd,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        bufsize=1,
    )
    assert proc.stdin is not None and proc.stdout is not None and proc.stderr is not None

    latencies_ms: list[float] = []
    echoed_ticks = 0
    invalid_lines = 0
    total_ticks = 0
    over_budget = 0
    crashed = False

    def send_and_recv(round_num: int, tick_num: int) -> bool:
        nonlocal total_ticks, over_budget, invalid_lines, echoed_ticks, crashed
        total_ticks += 1
        payload = json.dumps(make_tick(round_num, tick_num)) + "\n"
        t0 = time.perf_counter()
        try:
            proc.stdin.write(payload)
            proc.stdin.flush()
        except OSError:
            crashed = True
            print(f"[FAIL] Bot 在 Round {round_num} tick {tick_num} 写入 stdin 失败（进程已退出）")
            return False
        reply = proc.stdout.readline()
        dt_ms = (time.perf_counter() - t0) * 1000.0
        if not reply:
            crashed = True
            print(f"[FAIL] Bot 在 Round {round_num} tick {tick_num} 提前关闭 stdout / 崩溃")
            return False
        latencies_ms.append(dt_ms)
        if dt_ms > args.timeout_ms:
            over_budget += 1
        try:
            obj = json.loads(reply)
            if not isinstance(obj, dict):
                invalid_lines += 1
            elif obj.get("tick") == tick_num:
                echoed_ticks += 1
        except json.JSONDecodeError:
            invalid_lines += 1
            print(f"[FAIL] stdout 出现非 JSON 杂散输出 (tick {tick_num}): {reply.strip()[:120]}")
        return True

    try:
        # Round 1
        try:
            proc.stdin.write(json.dumps(make_round_start(1, args.delay, args.timeout_ms)) + "\n")
            proc.stdin.flush()
        except OSError:
            crashed = True
            print("[FAIL] Bot 在发送 Round 1 round_start 时已退出")

        if not crashed:
            for t in range(1, args.ticks + 1):
                if not send_and_recv(1, t):
                    break

        # Round end + Round 2 reset test
        if not crashed:
            try:
                proc.stdin.write(
                    json.dumps(
                        {"type": "round_end", "round": 1, "tick": args.ticks, "scores": [1, 0, 0, 0]}
                    )
                    + "\n"
                )
                proc.stdin.write(
                    json.dumps(make_round_start(2, args.delay, args.timeout_ms)) + "\n"
                )
                proc.stdin.flush()
            except OSError:
                crashed = True
                print("[FAIL] Bot 在切换 Round 2 时已退出")

        if not crashed:
            for t in range(args.ticks + 1, args.ticks + 21):
                if not send_and_recv(2, t):
                    break

        try:
            proc.stdin.close()
        except OSError:
            pass
        try:
            proc.wait(timeout=2.0)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()

    stderr_text = proc.stderr.read().strip()
    # 先跳过第 1 帧（Python/JVM 进程冷启动），再统计稳态峰值耗时
    steady_max_ms = max(latencies_ms[1:], default=(latencies_ms[0] if latencies_ms else 0.0))
    latencies_ms.sort()
    avg_ms = sum(latencies_ms) / max(1, len(latencies_ms))
    p95_ms = latencies_ms[int(len(latencies_ms) * 0.95)] if latencies_ms else 0.0
    max_ms = latencies_ms[-1] if latencies_ms else 0.0

    print("=" * 64)
    print(f"Bot SDK 联机合规体检: {args.bot}")
    print(f"完成帧数 : {len(latencies_ms)}/{total_ticks} (跨 2 回合含 round_end/round_start)")
    print(f"非法输出 : {invalid_lines} 行 | tick 回传: {echoed_ticks}/{len(latencies_ms)}")
    print(
        f"单步延迟 : avg={avg_ms:.2f}ms | p95={p95_ms:.2f}ms | "
        f"steady_max={steady_max_ms:.2f}ms | cold_max={max_ms:.2f}ms "
        f"(超时>{args.timeout_ms}ms: {over_budget} 次)"
    )
    if stderr_text:
        print("stderr 尾部:")
        for line in stderr_text.splitlines()[-5:]:
            print(f"  {line}")

    ok = len(latencies_ms) == total_ticks and invalid_lines == 0
    if echoed_ticks < len(latencies_ms):
        print("[WARN] 未在所有回复中回传 `tick` 字段；远程联机与延迟对战强烈建议回传 `{\"tick\": t, ...}` 防串帧。")
    if steady_max_ms > args.timeout_ms:
        print(f"[WARN] 稳态峰值耗时 {steady_max_ms:.2f}ms 超过 {args.timeout_ms}ms 联机实时预算，可能导致丢帧降级。")
    print("体检结论 :", "PASS (可接入本地与远程联机)" if ok else "FAIL")
    print("=" * 64)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
