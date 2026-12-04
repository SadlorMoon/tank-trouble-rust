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


VALID_PING_KINDS = {"focus", "hold_line", "take_crate", "mine_warning", "retreat"}


def make_maze_walls(width: int, height: int, scale: float) -> list[list[float]]:
    walls: list[list[float]] = [
        [0.0, 0.0, width * scale, 0.0],
        [0.0, height * scale, width * scale, height * scale],
        [0.0, 0.0, 0.0, height * scale],
        [width * scale, 0.0, width * scale, height * scale],
    ]
    # 构造接近真实大地图密度的内部墙段（12x8 约 65~75 段）
    for gx in range(1, width):
        for gy in range(height):
            if (gx * 3 + gy * 5) % 4 == 0:
                walls.append([gx * scale, gy * scale, gx * scale, (gy + 1) * scale])
    for gy in range(1, height):
        for gx in range(width):
            if (gx * 7 + gy * 2) % 4 == 1:
                walls.append([gx * scale, gy * scale, (gx + 1) * scale, gy * scale])
    return walls


def make_round_start(
    round_num: int,
    delay_ticks: int,
    timeout_ms: int,
    team_stress: bool = False,
) -> dict[str, Any]:
    w, h, scale, tank_count = (12, 8, 48.0, 8) if team_stress else (6, 4, 50.0, 4)
    return {
        "type": "round_start",
        "protocol_version": 2,
        "slot": 0,
        "tank_count": tank_count,
        "round": round_num,
        "tick_hz": 25,
        "delay_ticks": delay_ticks,
        "timeout_ms": timeout_ms,
        "maze": {
            "width": w,
            "height": h,
            "scale": scale,
            "wall_thickness": 5.0,
            "walls": make_maze_walls(w, h, scale),
        },
    }


def make_tick(round_num: int, tick: int, team_stress: bool = False) -> dict[str, Any]:
    if not team_stress:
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
            "team_pings": [],
        }

    # Phase 2: 12x8 8-tank 4v4 stress frame with 12 bullets + teammate TeamPings
    tanks = []
    for i in range(8):
        team = 1 if i < 4 else 2
        tanks.append(
            {
                "id": i,
                "team": team,
                "x": 60.0 + (i % 4) * 120.0 + ((tick + i * 3) % 8) * 1.5,
                "y": 60.0 + (i // 4) * 240.0,
                "angle": ((tick * 10 + i * 45) % 360) * 1.0,
                "alive": True,
                "weapon": "laser" if i == 4 else ("frag" if i == 1 else "bullet"),
                "live_bullets": 2 if i < 6 else 0,
                "locked": False,
                "score": 1 if team == 1 else 0,
            }
        )
    bullets = [
        {
            "owner": i % 8,
            "x": 100.0 + (i * 37 + tick * 3) % 420,
            "y": 80.0 + (i * 29 + tick * 2) % 240,
            "vx": 3.2 if i % 2 == 0 else -3.2,
            "vy": 2.4 if i % 3 == 0 else -2.4,
        }
        for i in range(12)
    ]
    return {
        "type": "tick",
        "tick": tick,
        "round": round_num,
        "self_id": 0,
        "phase": "playing",
        "frozen": False,
        "tanks": tanks,
        "bullets": bullets,
        "projectiles": [
            {
                "kind": "homing",
                "owner": 5,
                "x": 280.0,
                "y": 200.0,
                "vx": -2.5,
                "vy": -1.5,
                "angle": -60.0,
                "homing_active": True,
                "homing_target": 0,
            }
        ],
        "crates": [
            {"x": 240.0, "y": 144.0, "landed": True, "weapon": "laser"},
            {"x": 400.0, "y": 240.0, "landed": True, "weapon": "mine"},
        ],
        "mines": [
            {
                "owner": 1,
                "x": 160.0,
                "y": 140.0,
                "armed": True,
                "detonation_left": None,
                "trigger_radius": 28.0,
            }
        ],
        "equipment": [
            {"owner": 0, "kind": "shield", "radius": 24.5, "impacts_left": 2},
            {"owner": 6, "kind": "el_toro", "phase": "running", "ticks_left": 7, "impacts_left": 4},
        ],
        "aimers": [{"owner": 4, "points": [[60.0, 300.0], [180.0, 180.0], [260.0, 260.0]]}],
        "lasers": [],
        "death_rays": [],
        "team_pings": [
            {"sender": 1, "tick": max(0, tick - 1), "kind": "focus", "target": 4, "x": 60.0, "y": 300.0},
            {"sender": 2, "tick": max(0, tick - 2), "kind": "mine_warning", "x": 160.0, "y": 140.0},
            {"sender": 3, "tick": max(0, tick - 1), "kind": "take_crate", "x": 240.0, "y": 144.0},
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
    invalid_pings = 0
    valid_pings = 0
    total_ticks = 0
    steady_over_budget = 0
    crashed = False

    def send_and_recv(round_num: int, tick_num: int, team_stress: bool) -> bool:
        nonlocal total_ticks, steady_over_budget, invalid_lines, invalid_pings, valid_pings, echoed_ticks, crashed
        total_ticks += 1
        payload = json.dumps(make_tick(round_num, tick_num, team_stress=team_stress)) + "\n"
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
        if len(latencies_ms) > 1 and dt_ms > args.timeout_ms:
            steady_over_budget += 1
        try:
            obj = json.loads(reply)
            if not isinstance(obj, dict):
                invalid_lines += 1
            else:
                if obj.get("tick") == tick_num:
                    echoed_ticks += 1
                ping = obj.get("ping")
                if ping is not None:
                    if (
                        isinstance(ping, dict)
                        and ping.get("kind") in VALID_PING_KINDS
                        and isinstance(ping.get("x"), (int, float))
                        and isinstance(ping.get("y"), (int, float))
                        and (ping.get("kind") != "focus" or isinstance(ping.get("target"), int))
                    ):
                        valid_pings += 1
                    else:
                        invalid_pings += 1
        except json.JSONDecodeError:
            invalid_lines += 1
            print(f"[FAIL] stdout 出现非 JSON 杂散输出 (tick {tick_num}): {reply.strip()[:120]}")
        return True

    try:
        # Round 1: FFA 6x4 protocol compliance
        try:
            proc.stdin.write(json.dumps(make_round_start(1, args.delay, args.timeout_ms, team_stress=False)) + "\n")
            proc.stdin.flush()
        except OSError:
            crashed = True
            print("[FAIL] Bot 在发送 Round 1 round_start 时已退出")

        if not crashed:
            for t in range(1, args.ticks + 1):
                if not send_and_recv(1, t, False):
                    break

        # Round end + Round 2: 12x8 8-tank 4v4 TeamPing stress test
        if not crashed:
            try:
                proc.stdin.write(
                    json.dumps(
                        {"type": "round_end", "round": 1, "tick": args.ticks, "scores": [1, 0, 0, 0]}
                    )
                    + "\n"
                )
                proc.stdin.write(
                    json.dumps(make_round_start(2, args.delay, args.timeout_ms, team_stress=True)) + "\n"
                )
                proc.stdin.flush()
            except OSError:
                crashed = True
                print("[FAIL] Bot 在切换 Round 2 时已退出")

        if not crashed:
            for t in range(args.ticks + 1, args.ticks + 41):
                if not send_and_recv(2, t, True):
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
    # 先跳过第 1 帧（Python/JVM 进程冷启动），再统计稳态延迟分位数
    cold_ms = latencies_ms[0] if latencies_ms else 0.0
    steady = sorted(latencies_ms[1:]) if len(latencies_ms) > 1 else list(latencies_ms)
    avg_ms = sum(steady) / max(1, len(steady))
    p95_ms = steady[min(len(steady) - 1, int(len(steady) * 0.95))] if steady else 0.0
    steady_max_ms = steady[-1] if steady else 0.0

    print("=" * 64)
    print(f"Bot SDK 联机合规体检: {args.bot}")
    print(f"完成帧数 : {len(latencies_ms)}/{total_ticks} (R1 FFA 6x4 + R2 团队 12x8 8车压测)")
    print(f"非法输出 : {invalid_lines} 行 | tick 回传: {echoed_ticks}/{len(latencies_ms)} | 发出 ping: {valid_pings} 有效 / {invalid_pings} 无效")
    print(
        f"稳态延迟 : avg={avg_ms:.2f}ms | p95={p95_ms:.2f}ms | "
        f"steady_max={steady_max_ms:.2f}ms (稳态超时>{args.timeout_ms}ms: {steady_over_budget} 次; 冷启动首帧: {cold_ms:.2f}ms)"
    )
    if stderr_text:
        print("stderr 尾部:")
        for line in stderr_text.splitlines()[-5:]:
            print(f"  {line}")

    ok = len(latencies_ms) == total_ticks and invalid_lines == 0 and invalid_pings == 0
    if echoed_ticks < len(latencies_ms):
        print("[WARN] 未在所有回复中回传 `tick` 字段；远程联机与延迟对战强烈建议回传 `{\"tick\": t, ...}` 防串帧。")
    if steady_max_ms > args.timeout_ms:
        print(f"[WARN] 稳态峰值耗时 {steady_max_ms:.2f}ms 超过 {args.timeout_ms}ms 联机实时预算，可能导致丢帧降级。")
    print("体检结论 :", "PASS (可接入本地与远程联机)" if ok else "FAIL")
    print("=" * 64)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
