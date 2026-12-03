#!/usr/bin/env python3
"""
示例外部战斗程序 #2：DodgerBot（稳健生存/风筝型）
仅依赖 Python 3 标准库，通过 stdin/stdout JSON-Line 与 TankTrouble Arena 通信。
策略：
1. 更大范围扫描周围所有普通子弹与特殊投射物，采用势场排斥向量主动走位躲弹；
2. 与敌人保持中距离风筝，绝不贴墙盲射避免全友伤反弹自杀；
3. 角度极准时点射。
"""

import json
import math
import sys


def wrap_deg(deg: float) -> float:
    while deg > 180.0:
        deg -= 360.0
    while deg < -180.0:
        deg += 360.0
    return deg


def decide(obs: dict) -> dict:
    me_id = obs.get("self_id", 0)
    tanks = obs.get("tanks", [])
    me = next((t for t in tanks if t.get("id") == me_id), None)
    if not me or not me.get("alive", False) or obs.get("frozen", False):
        return {"f": 0, "b": 0, "l": 0, "r": 0, "s": 0}

    mx, my, mang = me["x"], me["y"], me["angle"]

    # 1. 计算来自子弹和特殊投射物的斥力向量
    rx, ry = 0.0, 0.0
    hazards = list(obs.get("bullets", [])) + list(obs.get("projectiles", []))
    for h in hazards:
        dx = mx - h["x"]
        dy = my - h["y"]
        dist = math.hypot(dx, dy)
        if 1e-3 < dist < 95.0:
            vx, vy = h.get("vx", 0.0), h.get("vy", 0.0)
            # 只有靠近或逼近的飞行物施加高权重斥力
            approaching = (dx * vx + dy * vy) > 0.0
            weight = (2.2 if approaching else 0.7) / (dist * dist)
            rx += dx * weight
            ry += dy * weight

    if math.hypot(rx, ry) > 0.0006:
        escape_ang = math.degrees(math.atan2(rx, -ry))
        diff = wrap_deg(escape_ang - mang)
        return {
            "f": 1 if abs(diff) < 75.0 else 0,
            "b": 1 if abs(diff) >= 110.0 else 0,
            "l": 1 if diff < -8.0 else 0,
            "r": 1 if diff > 8.0 else 0,
            "s": 0,
        }

    # 2. 中距离瞄准最近敌人风筝点射
    enemies = [t for t in tanks if t.get("id") != me_id and t.get("alive", False)]
    if not enemies:
        return {"f": 0, "b": 0, "l": 0, "r": 0, "s": 0}

    target = min(enemies, key=lambda e: math.hypot(e["x"] - mx, e["y"] - my))
    dist = math.hypot(target["x"] - mx, target["y"] - my)
    desired = math.degrees(math.atan2(target["x"] - mx, -(target["y"] - my)))
    diff = wrap_deg(desired - mang)

    # 保持 90~150px 理想距离
    forward = 1 if (dist > 140.0 and abs(diff) < 50.0) else 0
    backward = 1 if (dist < 85.0 and abs(diff) < 60.0) else 0
    left = 1 if diff < -6.0 else 0
    right = 1 if diff > 6.0 else 0
    fire = 1 if (abs(diff) < 9.0 and dist > 45.0 and me.get("live_bullets", 0) < 3 and obs.get("tick", 0) % 7 == 0) else 0

    return {"f": forward, "b": backward, "l": left, "r": right, "s": fire}


def main() -> None:
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            msg = json.loads(line)
        except json.JSONDecodeError:
            continue
        if msg.get("type") == "tick":
            act = decide(msg)
            sys.stdout.write(json.dumps(act) + "\n")
            sys.stdout.flush()


if __name__ == "__main__":
    main()
