#!/usr/bin/env python3
"""
示例外部战斗程序 #1：HunterBot（主动猎手型）
仅依赖 Python 3 标准库，通过 stdin/stdout JSON-Line 与 TankTrouble Arena 通信。
策略：
1. 优先规避近距离朝自己飞来的子弹；
2. 锁定时追踪最近存活对手，对准角度且距离安全时开火；
3. 附近有已落地道具箱时顺路拾取。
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

    # 1. 检测近距离逼近威胁子弹，优先侧移/倒车闪避
    danger = None
    best_t = 18.0
    for b in obs.get("bullets", []):
        dx = mx - b["x"]
        dy = my - b["y"]
        vx, vy = b["vx"], b["vy"]
        speed2 = vx * vx + vy * vy
        if speed2 < 1e-4:
            continue
        t = (dx * vx + dy * vy) / speed2
        if 0.0 < t < best_t:
            px = b["x"] + vx * t
            py = b["y"] + vy * t
            if math.hypot(mx - px, my - py) < 22.0:
                best_t = t
                danger = (vx, vy)

    if danger is not None:
        # 垂直于来弹方向转向并加速撤离
        bullet_ang = math.degrees(math.atan2(danger[0], -danger[1]))
        escape_ang = bullet_ang + 90.0
        diff = wrap_deg(escape_ang - mang)
        return {
            "f": 1 if abs(diff) < 80.0 else 0,
            "b": 1 if abs(diff) >= 80.0 else 0,
            "l": 1 if diff < -8.0 else 0,
            "r": 1 if diff > 8.0 else 0,
            "s": 0,
        }

    # 2. 寻找最近敌人或顺路道具箱
    enemies = [t for t in tanks if t.get("id") != me_id and t.get("alive", False)]
    if not enemies:
        return {"f": 0, "b": 0, "l": 0, "r": 0, "s": 0}

    target = min(enemies, key=lambda e: math.hypot(e["x"] - mx, e["y"] - my))
    dist = math.hypot(target["x"] - mx, target["y"] - my)

    # 若当前只是普通子弹且附近 120px 内有已落地道具箱，先去吃箱子
    tx, ty = target["x"], target["y"]
    chasing_crate = False
    if me.get("weapon") == "bullet":
        crates = [c for c in obs.get("crates", []) if c.get("landed")]
        if crates:
            c = min(crates, key=lambda c: math.hypot(c["x"] - mx, c["y"] - my))
            if math.hypot(c["x"] - mx, c["y"] - my) < min(120.0, dist * 0.7):
                tx, ty = c["x"], c["y"]
                chasing_crate = True

    desired = math.degrees(math.atan2(tx - mx, -(ty - my)))
    diff = wrap_deg(desired - mang)

    left = 1 if diff < -6.0 else 0
    right = 1 if diff > 6.0 else 0
    forward = 1 if (abs(diff) < 55.0 and (chasing_crate or dist > 55.0)) else 0
    backward = 1 if (not chasing_crate and dist < 35.0 and abs(diff) < 40.0) else 0

    # 对准敌人、有剩余弹容且节奏间隔开火
    can_shoot = (
        not chasing_crate
        and abs(diff) < 12.0
        and me.get("live_bullets", 0) < 4
        and (obs.get("tick", 0) % 5 == 0)
    )
    return {"f": forward, "b": backward, "l": left, "r": right, "s": 1 if can_shoot else 0}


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
