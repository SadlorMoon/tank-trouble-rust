#!/usr/bin/env python3
"""Tank Trouble 纯正 4399 v4.0 Zero-Dependency 入门教学 Bot 模板。

核心演示：
1. 标准 JSON-Lines 通信循环（读取 stdin -> decide(obs) -> stdout + flush=True）。
2. 4399 角度铁律：0° 朝上 (0, -1)，顺时针递增，atan2(dx, -dy) 求目标角。
3. 基础避墙、基础子弹躲避、上升沿开火脉冲（加特林长按例外）。
4. 全部 10 种原版 4399 武器/装备的清晰可扩展 Hook。
"""

from __future__ import annotations

import json
import math
import sys
from typing import Any


# ============================ 4399 坐标与角度工具 ============================

def angle_to_vec(angle_deg: float) -> tuple[float, float]:
    """4399 角度 -> 单位朝向向量 (0°=(0,-1), 90°=(1,0), 顺时针递增)。"""
    rad = math.radians(angle_deg)
    return math.sin(rad), -math.cos(rad)


def vec_to_angle(dx: float, dy: float) -> float:
    """向量 (dx, dy) -> 4399 目标角 [0, 360)。"""
    return math.degrees(math.atan2(dx, -dy)) % 360.0


def angle_diff(current_deg: float, target_deg: float) -> float:
    """最短有符号角差 (-180, 180]：正值右转，负值左转。"""
    return (target_deg - current_deg + 180.0) % 360.0 - 180.0


def point_seg_dist(px: float, py: float, x1: float, y1: float, x2: float, y2: float) -> float:
    """点到线段的最短距离。"""
    abx, aby = x2 - x1, y2 - y1
    denom = abx * abx + aby * aby
    if denom <= 1e-9:
        return math.hypot(px - x1, py - y1)
    t = max(0.0, min(1.0, ((px - x1) * abx + (py - y1) * aby) / denom))
    return math.hypot(px - (x1 + t * abx), py - (y1 + t * aby))


def segment_hits_any_wall(
    x1: float, y1: float, x2: float, y2: float, walls: list[list[float]], margin: float = 2.0
) -> bool:
    """粗略判断线段是否穿过任意轴对齐迷宫墙体（用于视线/避墙检测）。"""
    min_x, max_x = (x1, x2) if x1 < x2 else (x2, x1)
    min_y, max_y = (y1, y2) if y1 < y2 else (y2, y1)
    dx, dy = x2 - x1, y2 - y1
    for wx1, wy1, wx2, wy2 in walls:
        if abs(wy1 - wy2) < 1e-6:  # 横墙
            wy = wy1
            if max_y + margin < wy or min_y - margin > wy:
                continue
            if abs(dy) < 1e-9:
                if max_x >= min(wx1, wx2) - margin and min_x <= max(wx1, wx2) + margin:
                    return True
            else:
                t = (wy - y1) / dy
                if 0.0 <= t <= 1.0:
                    ix = x1 + t * dx
                    if min(wx1, wx2) - margin <= ix <= max(wx1, wx2) + margin:
                        return True
        else:  # 竖墙
            wx = wx1
            if max_x + margin < wx or min_x - margin > wx:
                continue
            if abs(dx) < 1e-9:
                if max_y >= min(wy1, wy2) - margin and min_y <= max(wy1, wy2) + margin:
                    return True
            else:
                t = (wx - x1) / dx
                if 0.0 <= t <= 1.0:
                    iy = y1 + t * dy
                    if min(wy1, wy2) - margin <= iy <= max(wy1, wy2) + margin:
                        return True
    return False


# ============================== 入门 Bot 主体 ==============================

class Starter4399Bot:
    def __init__(self) -> None:
        self.prev_fire: bool = False
        self.last_round: int = -1

    def decide(self, obs: dict[str, Any]) -> dict[str, Any]:
        rnd = int(obs.get("round", 0))
        if rnd != self.last_round:
            self.last_round = rnd
            self.prev_fire = False

        me = obs.get("me") or {}
        if not me.get("alive", False) or obs.get("phase") not in ("playing", "ending", "aftermath"):
            self.prev_fire = False
            return self._out(False, False, False, False, False, "等待回合")

        maze = obs.get("maze") or {}
        scale = float(maze.get("scale", 80.0))
        walls: list[list[float]] = maze.get("walls") or []
        mx, my, mang = float(me["x"]), float(me["y"]), float(me["angle"])
        weapon = str(me.get("weapon", "bullet"))
        equip = me.get("equipment")
        equip_kind = equip.get("kind") if isinstance(equip, dict) else None
        has_shield = equip_kind == "shield"

        # 寻找最近的存活敌人（支持自定义团队模式，不把队友当敌人）
        my_id = int(obs.get("my_id", me.get("id", 0)))
        my_team = me.get("team")
        enemies = [
            t for t in (obs.get("tanks") or [])
            if t.get("alive")
            and int(t.get("id", -1)) != my_id
            and (my_team is None or t.get("team") != my_team)
        ]
        if not enemies:
            # 4 秒胜利倒计时（aftermath / ending）：保持躲避残余弹幕，绝不原地发呆！
            dodge_angle = self._find_dodge_angle(obs, mx, my, scale, False)
            if dodge_angle is not None:
                fwd, bwd, left, right = self._steer_toward(mx, my, mang, dodge_angle, walls, scale)
                return self._commit(fwd, bwd, left, right, False, "胜利倒计时避弹!")
            return self._commit(False, False, False, False, False, "胜利倒计时戒备")
        enemy = min(enemies, key=lambda t: math.hypot(t["x"] - mx, t["y"] - my))
        ex, ey = float(enemy["x"]), float(enemy["y"])
        dist_enemy = math.hypot(ex - mx, ey - my)
        angle_to_enemy = vec_to_angle(ex - mx, ey - my)
        clear_los = not segment_hits_any_wall(mx, my, ex, ey, walls, margin=3.0)

        # -------------------- 特殊状态优先：遥控导弹控弹 Hook --------------------
        rc = me.get("my_rc_missile")
        if isinstance(rc, dict):
            rx, ry, rang = float(rc["x"]), float(rc["y"]), float(rc["angle"])
            rc_diff = angle_diff(rang, vec_to_angle(ex - rx, ey - ry))
            # 如果导弹离自己过近，紧急按 fire 取消
            cancel = math.hypot(rx - mx, ry - my) < 0.55 * scale and not self.prev_fire
            return self._commit(False, False, rc_diff < -6.0, rc_diff > 6.0, cancel, "遥控追踪中")

        # -------------------- 1. 基础躲弹（护盾可放宽普通弹恐惧） --------------------
        dodge_angle = self._find_dodge_angle(obs, mx, my, scale, has_shield)
        if dodge_angle is not None:
            fwd, bwd, left, right = self._steer_toward(mx, my, mang, dodge_angle, walls, scale)
            return self._commit(fwd, bwd, left, right, False, "紧急避弹")

        # -------------------- 2. 10 种 4399 武器/装备决策 Hook --------------------
        want_fire = False
        hold_fire = False  # 仅加特林需要长按
        aim_angle = angle_to_enemy
        thought = f"寻敌({weapon})"

        if equip_kind == "el_toro":
            # 蛮牛冲锋：无墙直视且准星对齐 -> 冲锋
            if clear_los and abs(angle_diff(mang, angle_to_enemy)) < 12.0 and dist_enemy < 4.0 * scale:
                want_fire = True
                thought = "蛮牛冲锋!"
        elif weapon == "laser":
            # 激光：优先直接检测 my_aimer 折线是否扫中敌人
            aimer = me.get("my_aimer")
            if isinstance(aimer, list) and len(aimer) >= 2:
                for i in range(len(aimer) - 1):
                    if point_seg_dist(ex, ey, aimer[i][0], aimer[i][1], aimer[i + 1][0], aimer[i + 1][1]) < 0.30 * scale:
                        want_fire = True
                        thought = "激光瞄准线命中!"
                        break
        elif weapon == "frag":
            # 破片弹：在飞时靠近敌人且远离自己 -> 二次引爆
            frag = me.get("my_frag")
            if isinstance(frag, dict):
                fx, fy = float(frag["x"]), float(frag["y"])
                if frag.get("can_detonate", True) and math.hypot(fx - ex, fy - ey) < 1.35 * scale and math.hypot(fx - mx, fy - my) > 1.2 * scale:
                    want_fire = True
                    thought = "破片二次引爆!"
            elif clear_los and abs(angle_diff(mang, angle_to_enemy)) < 14.0:
                want_fire = True
                thought = "发射破片母弹"
        elif weapon == "gatling":
            # 加特林：启动后必须连续长按 fire=True，中途松开会作废余弹！
            gat = me.get("gatling") or {}
            if gat.get("active") or gat.get("spinning"):
                want_fire = True
                hold_fire = True
                thought = "加特林连射压制"
            elif clear_los and abs(angle_diff(mang, angle_to_enemy)) < 18.0:
                want_fire = True
                hold_fire = True
                thought = "加特林预热启动"
        elif weapon == "death_ray":
            # 死光：直接无视墙体隔墙瞄准敌人！
            thought = "死光隔墙锁定"
            if abs(angle_diff(mang, angle_to_enemy)) < 7.0:
                want_fire = True
                thought = "死光穿墙发射!"
        elif weapon == "mine":
            # 地雷：距离敌人适中且在移动时布雷
            if int(me.get("mines_left", 0)) > 0 and 1.2 * scale < dist_enemy < 3.5 * scale:
                want_fire = True
                thought = "路口布设地雷"
        elif weapon in ("homing", "remote"):
            # 追踪 / 遥控：前方无贴脸墙即发射
            fx, fy = angle_to_vec(mang)
            if not segment_hits_any_wall(mx, my, mx + fx * 0.75 * scale, my + fy * 0.75 * scale, walls, margin=4.0):
                if abs(angle_diff(mang, angle_to_enemy)) < 30.0 or weapon == "homing":
                    want_fire = True
                    thought = "发射制导导弹"
        else:
            # 普通弹：视线畅通、准星对齐、前方不贴墙反弹自杀
            fx, fy = angle_to_vec(mang)
            muzzle_safe = not segment_hits_any_wall(mx, my, mx + fx * 0.6 * scale, my + fy * 0.6 * scale, walls, margin=3.0)
            if clear_los and muzzle_safe and abs(angle_diff(mang, angle_to_enemy)) < 10.0:
                if int(me.get("live_bullets", 0)) < int(me.get("max_bullets", 5)):
                    want_fire = True
                    thought = "普通炮直瞄射击"

        # -------------------- 3. 移动与抢箱逻辑（严格按纯 4399 拾取规则过滤） --------------------
        target_x, target_y = ex, ey
        landed_crates = []
        for c in (obs.get("crates") or []):
            if not c.get("landed"):
                continue
            if c.get("weapon"):
                if weapon == "bullet" and equip_kind != "el_toro":
                    landed_crates.append(c)
            elif c.get("equip") == "shield":
                if equip_kind is None:
                    landed_crates.append(c)
            elif c.get("equip") == "el_toro":
                if weapon == "bullet" and equip_kind is None:
                    landed_crates.append(c)
        if landed_crates:
            nearest_crate = min(landed_crates, key=lambda c: math.hypot(c["x"] - mx, c["y"] - my))
            if math.hypot(nearest_crate["x"] - mx, nearest_crate["y"] - my) < dist_enemy:
                target_x, target_y = float(nearest_crate["x"]), float(nearest_crate["y"])
                thought = "前往拾取道具箱"

        move_angle = aim_angle if (weapon == "death_ray" or clear_los) else vec_to_angle(target_x - mx, target_y - my)
        fwd, bwd, left, right = self._steer_toward(mx, my, mang, move_angle, walls, scale)

        # 上升沿脉冲控制（除加特林长按外，上一帧按过 fire 本帧必须先松开）
        fire_cmd = want_fire if hold_fire else (want_fire and not self.prev_fire)
        return self._commit(fwd, bwd, left, right, fire_cmd, thought)

    def _find_dodge_angle(
        self, obs: dict[str, Any], mx: float, my: float, scale: float, has_shield: bool
    ) -> float | None:
        # 纯 4399 护盾只反弹普通弹，特殊弹药（加特林/破片/追踪/遥控等）直穿护盾，仍需闪避！
        threats = list(obs.get("projectiles") or [])
        if not has_shield:
            threats = list(obs.get("bullets") or []) + threats
        for b in threats:
            bx, by = float(b["x"]), float(b["y"])
            vx, vy = float(b.get("vx", 0.0)), float(b.get("vy", 0.0))
            spd = math.hypot(vx, vy)
            if spd < 0.5:
                continue
            dx, dy = mx - bx, my - by
            proj = (dx * vx + dy * vy) / spd
            if 0.0 < proj < spd * 14.0:
                perp = abs(dx * vy - dy * vx) / spd
                if perp < 0.42 * scale:
                    # 垂直弹道方向闪避
                    cross = dx * vy - dy * vx
                    nx, ny = (-vy, vx) if cross >= 0.0 else (vy, -vx)
                    return vec_to_angle(nx, ny)
        return None

    def _steer_toward(
        self, mx: float, my: float, mang: float, target_deg: float, walls: list[list[float]], scale: float
    ) -> tuple[bool, bool, bool, bool]:
        diff = angle_diff(mang, target_deg)
        left = diff < -6.0
        right = diff > 6.0
        fx, fy = angle_to_vec(mang)
        wall_ahead = segment_hits_any_wall(mx, my, mx + fx * 0.52 * scale, my + fy * 0.52 * scale, walls, margin=5.0)
        if wall_ahead:
            return False, True, left or (not right), right
        fwd = abs(diff) < 60.0
        bwd = abs(diff) > 135.0
        return fwd, bwd, left, right

    def _commit(
        self, fwd: bool, bwd: bool, left: bool, right: bool, fire: bool, thought: str
    ) -> dict[str, Any]:
        self.prev_fire = fire
        return self._out(fwd, bwd, left, right, fire, thought)

    @staticmethod
    def _out(fwd: bool, bwd: bool, left: bool, right: bool, fire: bool, thought: str) -> dict[str, Any]:
        return {
            "forward": fwd,
            "backward": bwd,
            "left": left,
            "right": right,
            "fire": fire,
            "thought": thought,
        }


def main() -> None:
    for stream in (sys.stdin, sys.stdout):
        if hasattr(stream, "reconfigure"):
            try:
                stream.reconfigure(encoding="utf-8", errors="replace")
            except Exception:
                pass
    bot = Starter4399Bot()
    for raw_line in sys.stdin:
        line = raw_line.strip()
        if not line:
            continue
        obs = json.loads(line)
        msg_type = obs.get("type")
        if msg_type == "end":
            break
        if msg_type != "tick":
            continue
        action = bot.decide(obs)
        print(json.dumps(action, ensure_ascii=False), flush=True)


if __name__ == "__main__":
    main()
