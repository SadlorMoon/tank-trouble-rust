#!/usr/bin/env python3
"""Tank Trouble 纯正 4399 v4.0 全武器大师 Bot (Zero-Dependency Python 3)。

核心架构（纯 Python 单帧 < 2 ms）：
1. 迷宫网格缓存 + O(1) 墙距查询 + Grid-DDA 精确弹道反射（1~2 跳墙体反弹）。
2. BFS 最短路 + 视线拉直平滑导航（零原地抽搐、顺滑前进/倒车切换）。
3. 20 帧多威胁轨迹前瞻与 9 动作推演避险（普通弹/破片/加特林/追踪/遥控/敌方激光瞄准线/死光/可见与记忆地雷）。
4. 全部 10 种 4399 原版武器与装备专项精通，附带简洁中文 `"thought"` 供观战实时展示。
"""

from __future__ import annotations

import json
import math
import sys
from collections import deque
from typing import Any


# ============================ 4399 基础几何工具 ============================

TWO_PI = math.tau
DEG2RAD = math.pi / 180.0
RAD2DEG = 180.0 / math.pi


def angle_to_vec(angle_deg: float) -> tuple[float, float]:
    rad = angle_deg * DEG2RAD
    return math.sin(rad), -math.cos(rad)


def vec_to_angle(dx: float, dy: float) -> float:
    return (math.atan2(dx, -dy) * RAD2DEG) % 360.0


def angle_diff(current_deg: float, target_deg: float) -> float:
    return (target_deg - current_deg + 180.0) % 360.0 - 180.0


def point_seg_dist_sq(
    px: float, py: float, x1: float, y1: float, x2: float, y2: float
) -> float:
    abx = x2 - x1
    aby = y2 - y1
    denom = abx * abx + aby * aby
    if denom <= 1e-12:
        dx = px - x1
        dy = py - y1
        return dx * dx + dy * dy
    t = ((px - x1) * abx + (py - y1) * aby) / denom
    if t < 0.0:
        t = 0.0
    elif t > 1.0:
        t = 1.0
    dx = px - (x1 + t * abx)
    dy = py - (y1 + t * aby)
    return dx * dx + dy * dy


def point_seg_dist(
    px: float, py: float, x1: float, y1: float, x2: float, y2: float
) -> float:
    return math.sqrt(point_seg_dist_sq(px, py, x1, y1, x2, y2))


# ============================ 迷宫网格与高速 DDA ============================

class MazeMap:
    """将 maze["walls"] 解析为网格拓扑，支持 O(1) 墙距查询、BFS 寻路与 Grid-DDA 反射射线。"""

    def __init__(
        self,
        width: int,
        height: int,
        scale: float,
        wall_thickness: float,
        walls: list[list[float]],
    ) -> None:
        self.width = max(1, width)
        self.height = max(1, height)
        self.scale = max(10.0, scale)
        self.inv_scale = 1.0 / self.scale
        self.wall_thickness = max(0.0, wall_thickness)
        self.wall_half = self.wall_thickness * 0.5
        self.world_w = self.width * self.scale
        self.world_h = self.height * self.scale

        # h_walls[r][c]: 行 r (0..height) 上边、列 c (0..width-1) 是否有横墙
        # v_walls[r][c]: 行 r (0..height-1)、列 c (0..width) 左边是否有竖墙
        self.h_walls: list[list[bool]] = [
            [False] * self.width for _ in range(self.height + 1)
        ]
        self.v_walls: list[list[bool]] = [
            [False] * (self.width + 1) for _ in range(self.height)
        ]

        # 强制封闭外边界
        for c in range(self.width):
            self.h_walls[0][c] = True
            self.h_walls[self.height][c] = True
        for r in range(self.height):
            self.v_walls[r][0] = True
            self.v_walls[r][self.width] = True

        for seg in walls:
            if len(seg) < 4:
                continue
            x1, y1, x2, y2 = float(seg[0]), float(seg[1]), float(seg[2]), float(seg[3])
            if abs(y1 - y2) <= 1e-3:
                r = int(round(y1 * self.inv_scale))
                if 0 <= r <= self.height:
                    c0 = max(0, int(round(min(x1, x2) * self.inv_scale)))
                    c1 = min(self.width, int(round(max(x1, x2) * self.inv_scale)))
                    for c in range(c0, c1):
                        self.h_walls[r][c] = True
            elif abs(x1 - x2) <= 1e-3:
                c = int(round(x1 * self.inv_scale))
                if 0 <= c <= self.width:
                    r0 = max(0, int(round(min(y1, y2) * self.inv_scale)))
                    r1 = min(self.height, int(round(max(y1, y2) * self.inv_scale)))
                    for r in range(r0, r1):
                        self.v_walls[r][c] = True

        # 预构建 4 邻接图与节点度数
        n_cells = self.width * self.height
        self.adj: list[list[int]] = [[] for _ in range(n_cells)]
        for r in range(self.height):
            row_off = r * self.width
            for c in range(self.width):
                idx = row_off + c
                if r > 0 and not self.h_walls[r][c]:
                    self.adj[idx].append(idx - self.width)
                if r + 1 < self.height and not self.h_walls[r + 1][c]:
                    self.adj[idx].append(idx + self.width)
                if c > 0 and not self.v_walls[r][c]:
                    self.adj[idx].append(idx - 1)
                if c + 1 < self.width and not self.v_walls[r][c + 1]:
                    self.adj[idx].append(idx + 1)

    def cell_of(self, x: float, y: float) -> tuple[int, int]:
        c = int(x * self.inv_scale)
        r = int(y * self.inv_scale)
        if c < 0:
            c = 0
        elif c >= self.width:
            c = self.width - 1
        if r < 0:
            r = 0
        elif r >= self.height:
            r = self.height - 1
        return c, r

    def cell_idx(self, x: float, y: float) -> int:
        c, r = self.cell_of(x, y)
        return r * self.width + c

    def cell_center(self, idx: int) -> tuple[float, float]:
        r, c = divmod(idx, self.width)
        return (c + 0.5) * self.scale, (r + 0.5) * self.scale

    def bfs_to(self, goal_idx: int) -> tuple[list[int], list[int]]:
        """返回 (dist, next_hop)：从任意格子到 goal_idx 的最短格数与下一步格子。"""
        n = self.width * self.height
        dist = [-1] * n
        nxt = [-1] * n
        dist[goal_idx] = 0
        nxt[goal_idx] = goal_idx
        q: deque[int] = deque([goal_idx])
        adj = self.adj
        while q:
            u = q.popleft()
            du = dist[u] + 1
            for v in adj[u]:
                if dist[v] == -1:
                    dist[v] = du
                    nxt[v] = u
                    q.append(v)
        return dist, nxt

    def point_hits_wall(self, x: float, y: float, pad: float = 0.0) -> bool:
        """O(1) 检查点 (x, y) 是否落入墙体（含半墙厚 + 附加安全半径 pad）。"""
        margin = self.wall_half + pad
        if (
            x <= margin
            or x >= self.world_w - margin
            or y <= margin
            or y >= self.world_h - margin
        ):
            return True
        c, r = self.cell_of(x, y)
        s = self.scale
        lx = x - c * s
        ly = y - r * s

        # 1. 检查本格四边墙
        if lx < margin and self.v_walls[r][c]:
            return True
        if s - lx < margin and self.v_walls[r][c + 1]:
            return True
        if ly < margin and self.h_walls[r][c]:
            return True
        if s - ly < margin and self.h_walls[r + 1][c]:
            return True

        # 2. 检查格角端点（防止贴着开口墙柱端头穿模）
        if lx < margin and ly < margin:
            if (
                (r > 0 and self.v_walls[r - 1][c])
                or (c > 0 and self.h_walls[r][c - 1])
            ):
                if lx * lx + ly * ly < margin * margin:
                    return True
        if s - lx < margin and ly < margin:
            dx = s - lx
            if (
                (r > 0 and self.v_walls[r - 1][c + 1])
                or (c + 1 < self.width and self.h_walls[r][c + 1])
            ):
                if dx * dx + ly * ly < margin * margin:
                    return True
        if lx < margin and s - ly < margin:
            dy = s - ly
            if (
                (r + 1 < self.height and self.v_walls[r + 1][c])
                or (c > 0 and self.h_walls[r + 1][c - 1])
            ):
                if lx * lx + dy * dy < margin * margin:
                    return True
        if s - lx < margin and s - ly < margin:
            dx = s - lx
            dy = s - ly
            if (
                (r + 1 < self.height and self.v_walls[r + 1][c + 1])
                or (c + 1 < self.width and self.h_walls[r + 1][c + 1])
            ):
                if dx * dx + dy * dy < margin * margin:
                    return True
        return False

    def has_los(
        self, x1: float, y1: float, x2: float, y2: float, pad: float = 0.0
    ) -> bool:
        """快速网格步进视线检查。pad=0 时用精确跨格判定，pad>0 时附带端点/角柱检测。"""
        dx = x2 - x1
        dy = y2 - y1
        dist = math.hypot(dx, dy)
        if dist <= 1e-6:
            return not self.point_hits_wall(x1, y1, pad)
        if pad > 0.0:
            # 沿线段以较小步长采样（pad 通常为车体半径，步长 0.22*scale 足够精确且极快）
            step = max(4.0, min(self.scale * 0.22, pad * 0.65))
            n = int(dist / step)
            if n < 1:
                return not self.point_hits_wall(x2, y2, pad)
            inv_n = 1.0 / n
            for i in range(1, n + 1):
                t = i * inv_n
                if self.point_hits_wall(x1 + dx * t, y1 + dy * t, pad):
                    return False
            return True

        # pad == 0: 精确网格 DDA
        s = self.scale
        inv_s = self.inv_scale
        c, r = self.cell_of(x1, y1)
        tc, tr = self.cell_of(x2, y2)
        if c == tc and r == tr:
            return True

        step_c = 1 if dx > 0.0 else (-1 if dx < 0.0 else 0)
        step_r = 1 if dy > 0.0 else (-1 if dy < 0.0 else 0)

        if step_c != 0:
            next_x = (c + (1 if step_c > 0 else 0)) * s
            t_max_x = (next_x - x1) / dx
            t_delta_x = abs(s / dx)
        else:
            t_max_x = 1e30
            t_delta_x = 1e30

        if step_r != 0:
            next_y = (r + (1 if step_r > 0 else 0)) * s
            t_max_y = (next_y - y1) / dy
            t_delta_y = abs(s / dy)
        else:
            t_max_y = 1e30
            t_delta_y = 1e30

        h_walls = self.h_walls
        v_walls = self.v_walls
        for _ in range(self.width + self.height + 4):
            if t_max_x < t_max_y:
                if t_max_x >= 1.0:
                    return True
                edge_c = c + (1 if step_c > 0 else 0)
                if v_walls[r][edge_c]:
                    return False
                c += step_c
                t_max_x += t_delta_x
            else:
                if t_max_y >= 1.0:
                    return True
                edge_r = r + (1 if step_r > 0 else 0)
                if h_walls[edge_r][c]:
                    return False
                r += step_r
                t_max_y += t_delta_y
            if c == tc and r == tr:
                return True
            if c < 0 or c >= self.width or r < 0 or r >= self.height:
                return False
        return False

    def trace_bounce_ray(
        self,
        sx: float,
        sy: float,
        dx: float,
        dy: float,
        max_dist: float,
        max_bounces: int = 2,
    ) -> list[tuple[float, float]]:
        """沿单位方向 (dx, dy) 追踪含墙面反射的折线（最多 max_bounces 次反弹）。"""
        pts: list[tuple[float, float]] = [(sx, sy)]
        x, y = sx, sy
        vx, vy = dx, dy
        rem = max_dist
        s = self.scale
        eps = 1e-4
        wh = self.wall_half + 0.5
        h_walls = self.h_walls
        v_walls = self.v_walls

        for _ in range(max_bounces + 1):
            if rem <= 1.0:
                break
            c, r = self.cell_of(x, y)
            step_c = 1 if vx > 1e-9 else (-1 if vx < -1e-9 else 0)
            step_r = 1 if vy > 1e-9 else (-1 if vy < -1e-9 else 0)
            if step_c == 0 and step_r == 0:
                break

            hit_wall = False
            traveled = 0.0
            for _step in range(self.width + self.height + 4):
                if step_c != 0:
                    edge_c = c + (1 if step_c > 0 else 0)
                    wall_x = edge_c * s - (wh if step_c > 0 and v_walls[r][edge_c] else (-wh if step_c < 0 and v_walls[r][edge_c] else 0.0))
                    tx = (wall_x - x) / vx
                    if tx < 0.0:
                        tx = 0.0
                else:
                    edge_c = c
                    tx = 1e30

                if step_r != 0:
                    edge_r = r + (1 if step_r > 0 else 0)
                    wall_y = edge_r * s - (wh if step_r > 0 and h_walls[edge_r][c] else (-wh if step_r < 0 and h_walls[edge_r][c] else 0.0))
                    ty = (wall_y - y) / vy
                    if ty < 0.0:
                        ty = 0.0
                else:
                    edge_r = r
                    ty = 1e30

                if tx < ty:
                    if traveled + tx >= rem:
                        d_left = rem - traveled
                        pts.append((x + vx * d_left, y + vy * d_left))
                        return pts
                    x += vx * tx
                    y += vy * tx
                    traveled += tx
                    if v_walls[r][edge_c]:
                        pts.append((x, y))
                        vx = -vx
                        x += vx * eps
                        rem -= traveled
                        hit_wall = True
                        break
                    c += step_c
                    if c < 0 or c >= self.width:
                        pts.append((x, y))
                        return pts
                    x += vx * eps
                else:
                    if traveled + ty >= rem:
                        d_left = rem - traveled
                        pts.append((x + vx * d_left, y + vy * d_left))
                        return pts
                    x += vx * ty
                    y += vy * ty
                    traveled += ty
                    if h_walls[edge_r][c]:
                        pts.append((x, y))
                        vy = -vy
                        y += vy * eps
                        rem -= traveled
                        hit_wall = True
                        break
                    r += step_r
                    if r < 0 or r >= self.height:
                        pts.append((x, y))
                        return pts
                    y += vy * eps

            if not hit_wall:
                break
        return pts

    def step_projectile(
        self, x: float, y: float, vx: float, vy: float, bounce: bool = True
    ) -> tuple[float, float, float, float, bool]:
        """按 4399 轴反射规则推演单个弹体 1 tick。"""
        nx = x + vx
        ny = y + vy
        if not self.point_hits_wall(nx, ny, 0.0):
            return nx, ny, vx, vy, False
        if not bounce:
            return x, y, 0.0, 0.0, True
        x_inv = self.point_hits_wall(x - vx, y + vy, 0.0)
        y_inv = self.point_hits_wall(x + vx, y - vy, 0.0)
        if x_inv and not y_inv:
            vy = -vy
        elif y_inv and not x_inv:
            vx = -vx
        else:
            vx = -vx
            vy = -vy
        return x + vx, y + vy, vx, vy, True


# ============================== 全武器大师 Bot ==============================

CRATE_VALUE: dict[str, float] = {
    "death_ray": 100.0,
    "laser": 95.0,
    "gatling": 88.0,
    "shield": 85.0,
    "frag": 78.0,
    "remote": 74.0,
    "homing": 70.0,
    "el_toro": 55.0,
    "mine": 52.0,
}

# 9 组离散机动候选: (move_dir: -1/0/+1, turn_dir: -1/0/+1)
CANDIDATE_MOVES: tuple[tuple[int, int], ...] = (
    (0, 0),
    (1, 0),
    (-1, 0),
    (0, -1),
    (0, 1),
    (1, -1),
    (1, 1),
    (-1, -1),
    (-1, 1),
)


class Master4399Bot:
    def __init__(self) -> None:
        self.maze: MazeMap | None = None
        self.maze_sig: tuple[int, int, int, float, int] | None = None
        self.last_round: int = -1
        self.prev_fire: bool = False
        self.prev_action: tuple[int, int] = (0, 0)
        self.enemy_prev_pos: dict[int, tuple[float, float]] = {}
        self.enemy_vel: dict[int, tuple[float, float]] = {}
        # 本地记忆已埋隐形地雷: [(x, y, planted_tick), ...]
        self.planted_mines: list[tuple[float, float, int]] = []
        self.last_mine_tick: int = -999
        self.sweep_dir: float = 1.0
        self.stuck_ticks: int = 0
        self.prev_my_pos: tuple[float, float] | None = None

    def _reset_round(self, rnd: int) -> None:
        self.last_round = rnd
        self.prev_fire = False
        self.prev_action = (0, 0)
        self.enemy_prev_pos.clear()
        self.enemy_vel.clear()
        self.planted_mines.clear()
        self.last_mine_tick = -999
        self.stuck_ticks = 0
        self.prev_my_pos = None

    def _ensure_maze(self, obs: dict[str, Any]) -> MazeMap:
        m = obs.get("maze") or {}
        rnd = int(obs.get("round", 0))
        w = int(m.get("width", 7))
        h = int(m.get("height", 5))
        scale = float(m.get("scale", 80.0))
        walls = m.get("walls") or []
        sig = (rnd, w, h, scale, len(walls))
        if self.maze is None or self.maze_sig != sig:
            wt = float(m.get("wall_thickness", scale * 0.08))
            self.maze = MazeMap(w, h, scale, wt, walls)
            self.maze_sig = sig
        return self.maze

    def _update_enemy_velocities(self, enemies: list[dict[str, Any]]) -> None:
        alive_ids = set()
        for e in enemies:
            eid = int(e.get("id", -1))
            alive_ids.add(eid)
            ex, ey = float(e["x"]), float(e["y"])
            prev = self.enemy_prev_pos.get(eid)
            if prev is not None:
                vx = ex - prev[0]
                vy = ey - prev[1]
                # 防止新回合瞬移造成异常速度
                if vx * vx + vy * vy < 900.0:
                    old_vx, old_vy = self.enemy_vel.get(eid, (0.0, 0.0))
                    self.enemy_vel[eid] = (old_vx * 0.4 + vx * 0.6, old_vy * 0.4 + vy * 0.6)
                else:
                    self.enemy_vel[eid] = (0.0, 0.0)
            else:
                self.enemy_vel[eid] = (0.0, 0.0)
            self.enemy_prev_pos[eid] = (ex, ey)
        for stale in list(self.enemy_prev_pos.keys()):
            if stale not in alive_ids:
                self.enemy_prev_pos.pop(stale, None)
                self.enemy_vel.pop(stale, None)

    def _prune_planted_mines(self, obs: dict[str, Any], tick: int, scale: float) -> None:
        if not self.planted_mines:
            return
        # 若某颗记忆雷位置附近出现大量破片，说明它已引爆，移除记忆
        frags = [p for p in (obs.get("projectiles") or []) if p.get("kind") == "fragment"]
        if frags:
            keep = []
            r2 = (0.65 * scale) ** 2
            for mx, my, pt in self.planted_mines:
                burst = sum(1 for f in frags if (float(f["x"]) - mx) ** 2 + (float(f["y"]) - my) ** 2 < r2)
                if burst < 5 and tick - pt < 1500:
                    keep.append((mx, my, pt))
            self.planted_mines = keep

    # ------------------------ 提取特殊武器状态（带兼容回退） ------------------------

    @staticmethod
    def _get_shield_info(me: dict[str, Any], obs: dict[str, Any], my_id: int) -> tuple[bool, float]:
        eq = me.get("equipment")
        if not isinstance(eq, dict):
            for item in obs.get("equipment") or []:
                if isinstance(item, dict) and int(item.get("owner", -1)) == my_id:
                    eq = item
                    break
        if not isinstance(eq, dict) or eq.get("kind") != "shield":
            return False, 0.0
        radius = float(eq.get("radius", 0.0))
        if "impacts_left" in eq:
            active = int(eq["impacts_left"]) > 0 and radius > 12.0
        else:
            impacts = int(eq.get("impacts", 0))
            active = impacts < 2 and radius > 12.0
        return active, radius

    @staticmethod
    def _get_el_toro_phase(me: dict[str, Any], obs: dict[str, Any], my_id: int) -> str | None:
        eq = me.get("equipment")
        if not isinstance(eq, dict):
            for item in obs.get("equipment") or []:
                if isinstance(item, dict) and int(item.get("owner", -1)) == my_id:
                    eq = item
                    break
        if not isinstance(eq, dict) or eq.get("kind") != "el_toro":
            return None
        return str(eq.get("phase", "ready")).lower()

    @staticmethod
    def _get_my_aimer(me: dict[str, Any], obs: dict[str, Any], my_id: int) -> list[list[float]] | None:
        aimer = me.get("my_aimer")
        if isinstance(aimer, list) and len(aimer) >= 2:
            return aimer
        for a in obs.get("aimers") or []:
            if isinstance(a, dict) and int(a.get("owner", -1)) == my_id:
                pts = a.get("points")
                if isinstance(pts, list) and len(pts) >= 2:
                    return pts
        return None

    @staticmethod
    def _get_my_frag(me: dict[str, Any], obs: dict[str, Any], my_id: int) -> dict[str, Any] | None:
        f = me.get("my_frag")
        if isinstance(f, dict):
            return f
        for p in obs.get("projectiles") or []:
            if isinstance(p, dict) and p.get("kind") == "frag" and int(p.get("owner", -1)) == my_id:
                return p
        return None

    @staticmethod
    def _get_my_rc(me: dict[str, Any], obs: dict[str, Any], my_id: int) -> dict[str, Any] | None:
        rc = me.get("my_rc_missile")
        if isinstance(rc, dict):
            return rc
        for p in obs.get("projectiles") or []:
            if isinstance(p, dict) and p.get("kind") == "remote" and int(p.get("owner", -1)) == my_id:
                return p
        return None

    @staticmethod
    def _get_my_death_ray(me: dict[str, Any], obs: dict[str, Any], my_id: int) -> dict[str, Any] | None:
        dr = me.get("my_death_ray")
        if isinstance(dr, dict):
            return dr
        for d in obs.get("death_rays") or []:
            if isinstance(d, dict) and int(d.get("owner", -1)) == my_id:
                return d
        return None

    # ------------------------ 20 帧威胁场构建 ------------------------

    def _build_threats(
        self,
        obs: dict[str, Any],
        maze: MazeMap,
        my_id: int,
        mx: float,
        my: float,
        hull_r: float,
        has_shield: bool,
    ) -> tuple[
        list[list[tuple[float, float, float, float, float, float]]],  # dynamic_by_tick[0..20]: (x0,y0,x1,y1,rad,weight)
        list[tuple[float, float, float, float, float, float]],  # static_lines: (x1,y1,x2,y2,rad,weight)
        list[tuple[float, float, float, float]],  # static_circles: (cx,cy,rad,weight)
    ]:
        scale = maze.scale
        unit = scale * 0.02
        horizon = 20
        dynamic: list[list[tuple[float, float, float, float, float, float]]] = [
            [] for _ in range(horizon)
        ]
        static_lines: list[tuple[float, float, float, float, float, float]] = []
        static_circles: list[tuple[float, float, float, float]] = []

        # 护盾对普通/破片/加特林/导弹的恐惧衰减（结算保命期不放松警惕）
        proj_weight_scale = 0.28 if has_shield else 1.0

        # 1. 普通子弹
        for b in obs.get("bullets") or []:
            bx, by = float(b["x"]), float(b["y"])
            vx, vy = float(b.get("vx", 0.0)), float(b.get("vy", 0.0))
            spd = math.hypot(vx, vy)
            if spd < 0.2:
                continue
            # 粗筛：20 帧内不可能到达我方附近则跳过
            if math.hypot(bx - mx, by - my) > spd * horizon + 3.0 * scale:
                continue
            owner = int(b.get("owner", -1))
            # 刚从自己炮口射出且正在远离的子弹前 4 帧忽略（但若反弹则立刻恢复威胁）
            dx_me, dy_me = mx - bx, my - by
            leaving_me = (
                owner == my_id
                and (dx_me * dx_me + dy_me * dy_me) < (0.85 * scale) ** 2
                and (dx_me * vx + dy_me * vy) < 0.0
            )
            px, py, pvx, pvy = bx, by, vx, vy
            has_bounced = False
            rad = hull_r + 5.5 * unit
            for t in range(horizon):
                nx, ny, pvx, pvy, bnc = maze.step_projectile(px, py, pvx, pvy, bounce=True)
                if bnc:
                    has_bounced = True
                if not (leaving_me and not has_bounced and t < 4):
                    w = (1.0 - t * 0.032) * 140.0 * proj_weight_scale
                    min_x = (px if px < nx else nx) - rad
                    max_x = (nx if px < nx else px) + rad
                    min_y = (py if py < ny else ny) - rad
                    max_y = (ny if py < ny else py) + rad
                    dynamic[t].append((px, py, nx, ny, rad, w, min_x, max_x, min_y, max_y))
                px, py = nx, ny

        # 2. 特殊飞行物（frag / fragment / gatling / homing / remote）
        for p in obs.get("projectiles") or []:
            kind = str(p.get("kind", ""))
            px0, py0 = float(p["x"]), float(p["y"])
            vx, vy = float(p.get("vx", 0.0)), float(p.get("vy", 0.0))
            spd = math.hypot(vx, vy)
            owner = int(p.get("owner", -1))
            if kind == "remote" and owner == my_id:
                # 己方遥控弹在控弹逻辑里专门判断自撞取消
                continue
            if spd < 0.15:
                continue
            max_reach = spd * horizon + 3.0 * scale
            if math.hypot(px0 - mx, py0 - my) > max_reach:
                continue
            bounce = kind != "fragment"
            # 破片母弹额外扩大警戒半径（随时可能被敌人引爆！）
            extra_r = (0.85 * scale) if (kind == "frag" and owner != my_id) else (5.0 * unit)
            rad = hull_r + extra_r
            base_w = 185.0 if kind in ("homing", "remote") else (155.0 if kind == "frag" else 130.0)
            px, py, pvx, pvy = px0, py0, vx, vy
            homing_on_me = kind == "homing" and bool(p.get("locked")) and (
                p.get("target") is None or int(p.get("target", -1)) == my_id
            )
            for t in range(horizon):
                if homing_on_me and t < 14:
                    # 简化的追踪弹微调逼近预测
                    ddx, ddy = mx - px, my - py
                    dd = math.hypot(ddx, ddy) + 1e-6
                    pvx = pvx + (ddx / dd) * 0.25 * unit
                    pvy = pvy + (ddy / dd) * 0.25 * unit
                    ps = math.hypot(pvx, pvy) + 1e-6
                    if ps > spd:
                        pvx = pvx / ps * spd
                        pvy = pvy / ps * spd
                nx, ny, pvx, pvy, bnc = maze.step_projectile(px, py, pvx, pvy, bounce=bounce)
                if not bounce and bnc:
                    break
                w = (1.0 - t * 0.03) * base_w * proj_weight_scale
                min_x = (px if px < nx else nx) - rad
                max_x = (nx if px < nx else px) + rad
                min_y = (py if py < ny else ny) - rad
                max_y = (ny if py < ny else py) + rad
                dynamic[t].append((px, py, nx, ny, rad, w, min_x, max_x, min_y, max_y))
                px, py = nx, ny

        # 3. 敌方激光瞄准线 & 激发光束（高优先级横向闪避）
        for a in obs.get("aimers") or []:
            if int(a.get("owner", -1)) == my_id:
                continue
            pts = a.get("points") or []
            for i in range(len(pts) - 1):
                static_lines.append((
                    float(pts[i][0]), float(pts[i][1]),
                    float(pts[i + 1][0]), float(pts[i + 1][1]),
                    hull_r + 12.0 * unit,
                    160.0 * (0.25 if has_shield else 1.0),
                ))
        for beam in obs.get("lasers") or []:
            pts = beam.get("points") or []
            for i in range(len(pts) - 1):
                static_lines.append((
                    float(pts[i][0]), float(pts[i][1]),
                    float(pts[i + 1][0]), float(pts[i + 1][1]),
                    hull_r + 10.0 * unit,
                    320.0,
                ))

        # 4. 敌方穿墙死光（护盾无法抵挡！无视墙体，必须垂直疾走脱出！）
        for dr in obs.get("death_rays") or []:
            if int(dr.get("owner", -1)) == my_id:
                continue
            origin = dr.get("origin")
            end = dr.get("end")
            pts = dr.get("points")
            ray_w = 420.0 if str(dr.get("phase", "")) == "firing" else 340.0
            ray_rad = hull_r + 16.0 * unit
            if isinstance(pts, list) and len(pts) >= 2:
                step = max(1, len(pts) // 24)
                for i in range(0, len(pts) - step, step):
                    p0, p1 = pts[i], pts[min(len(pts) - 1, i + step)]
                    static_lines.append((
                        float(p0[0]), float(p0[1]), float(p1[0]), float(p1[1]),
                        ray_rad, ray_w,
                    ))
            elif isinstance(origin, list) and len(origin) >= 2:
                ox, oy = float(origin[0]), float(origin[1])
                if isinstance(end, list) and len(end) >= 2:
                    ex, ey = float(end[0]), float(end[1])
                else:
                    ang = float(dr.get("angle", 0.0))
                    dx, dy = angle_to_vec(ang)
                    span = math.hypot(maze.world_w, maze.world_h)
                    ex, ey = ox + dx * span, oy + dy * span
                static_lines.append((ox, oy, ex, ey, ray_rad, ray_w))

        # 5. 可见地雷 & 己方记忆隐形地雷（护盾无法抵挡踩雷！）
        for m in obs.get("mines") or []:
            mx0, my0 = float(m["x"]), float(m["y"])
            trig_r = float(m.get("trigger_radius", 0.14 * scale))
            armed = bool(m.get("armed", False))
            cd = m.get("countdown")
            is_cd = bool(cd) if isinstance(cd, bool) else (cd is not None and int(cd) > 0)
            if is_cd:
                static_circles.append((mx0, my0, 1.35 * scale, 360.0))
            elif armed:
                static_circles.append((mx0, my0, trig_r + hull_r + 0.35 * scale, 260.0))
            else:
                # 刚丢出的地雷 20 帧内不致命，但远离为妙
                static_circles.append((mx0, my0, trig_r + hull_r + 0.25 * scale, 190.0))

        for pmx, pmy, _pt in self.planted_mines:
            static_circles.append((pmx, pmy, hull_r + 0.42 * scale, 185.0))

        return dynamic, static_lines, static_circles

    def _eval_pose_danger(
        self,
        x: float,
        y: float,
        tick_idx: int,
        dynamic: list[list[tuple[float, float, float, float, float, float, float, float, float, float]]],
        static_lines: list[tuple[float, float, float, float, float, float]],
        static_circles: list[tuple[float, float, float, float]],
    ) -> float:
        danger = 0.0
        # 静态线威胁（激光、死光）
        for x1, y1, x2, y2, rad, w in static_lines:
            if (
                x < (x1 if x1 < x2 else x2) - rad
                or x > (x2 if x1 < x2 else x1) + rad
                or y < (y1 if y1 < y2 else y2) - rad
                or y > (y2 if y1 < y2 else y1) + rad
            ):
                continue
            d2 = point_seg_dist_sq(x, y, x1, y1, x2, y2)
            r2 = rad * rad
            if d2 < r2:
                d = math.sqrt(d2)
                danger += w * (1.25 - d / rad)
        # 静态圆威胁（地雷）
        for cx, cy, rad, w in static_circles:
            dx = x - cx
            if dx > rad or dx < -rad:
                continue
            dy = y - cy
            if dy > rad or dy < -rad:
                continue
            d2 = dx * dx + dy * dy
            r2 = rad * rad
            if d2 < r2:
                d = math.sqrt(d2)
                danger += w * (1.2 - d / rad)
        # 动态弹道威胁（带 O(1) AABB 预剔除）
        n_dyn = len(dynamic)
        if tick_idx < n_dyn:
            for x0, y0, x1, y1, rad, w, min_x, max_x, min_y, max_y in dynamic[tick_idx]:
                if x < min_x or x > max_x or y < min_y or y > max_y:
                    continue
                d2 = point_seg_dist_sq(x, y, x0, y0, x1, y1)
                r2 = rad * rad
                if d2 < r2:
                    danger += w * (1.3 - math.sqrt(d2) / rad)
        if tick_idx + 1 < n_dyn:
            for x0, y0, x1, y1, rad, w, min_x, max_x, min_y, max_y in dynamic[tick_idx + 1]:
                if x < min_x or x > max_x or y < min_y or y > max_y:
                    continue
                d2 = point_seg_dist_sq(x, y, x0, y0, x1, y1)
                r2 = rad * rad
                if d2 < r2:
                    danger += w * 0.65 * (1.3 - math.sqrt(d2) / rad)
        return danger

    # ------------------------ 精准射击与反射解算 ------------------------

    def _check_ray_hits_target_safely(
        self,
        maze: MazeMap,
        mx: float,
        my: float,
        angle_deg: float,
        ex: float,
        ey: float,
        enemy_r: float,
        self_r: float,
        max_dist: float,
        max_bounces: int,
        has_shield: bool,
    ) -> tuple[bool, float]:
        """检查从炮口沿 angle_deg 发射的弹道是否安全命中敌人，返回 (命中, 飞行距离)。"""
        dx, dy = angle_to_vec(angle_deg)
        muzzle = 0.28125 * maze.scale
        sx = mx + dx * muzzle
        sy = my + dy * muzzle
        if maze.point_hits_wall(sx, sy, 1.5) or not maze.has_los(mx, my, sx, sy, 0.0):
            return False, 1e9

        pts = maze.trace_bounce_ray(sx, sy, dx, dy, max_dist, max_bounces=max_bounces)
        if len(pts) < 2:
            return False, 1e9

        acc_dist = 0.0
        er2 = enemy_r * enemy_r
        sr2 = self_r * self_r
        for seg_idx in range(len(pts) - 1):
            x0, y0 = pts[seg_idx]
            x1, y1 = pts[seg_idx + 1]
            seg_len = math.hypot(x1 - x0, y1 - y0)
            if seg_len < 1e-6:
                continue

            # 反弹段必须检查是否先折回击中自己（无护盾时严禁自杀弹！）
            hit_self_t = None
            if seg_idx >= 1 and not has_shield:
                if point_seg_dist_sq(mx, my, x0, y0, x1, y1) <= sr2:
                    # 投影参数判断先后顺序
                    hit_self_t = ((mx - x0) * (x1 - x0) + (my - y0) * (y1 - y0)) / (seg_len * seg_len)
                    hit_self_t = max(0.0, min(1.0, hit_self_t))

            if point_seg_dist_sq(ex, ey, x0, y0, x1, y1) <= er2:
                hit_enemy_t = ((ex - x0) * (x1 - x0) + (ey - y0) * (y1 - y0)) / (seg_len * seg_len)
                hit_enemy_t = max(0.0, min(1.0, hit_enemy_t))
                if hit_self_t is not None and hit_self_t <= hit_enemy_t:
                    return False, 1e9
                return True, acc_dist + seg_len * hit_enemy_t

            if hit_self_t is not None and acc_dist + seg_len * hit_self_t < 4.5 * maze.scale:
                return False, 1e9

            acc_dist += seg_len
        return False, 1e9

    def _find_best_shot_angle(
        self,
        maze: MazeMap,
        mx: float,
        my: float,
        mang: float,
        ex: float,
        ey: float,
        evx: float,
        evy: float,
        enemy_r: float,
        self_r: float,
        bullet_spd: float,
        max_dist: float,
        max_bounces: int,
        has_shield: bool,
    ) -> tuple[float | None, float]:
        """利用直瞄 + 墙壁镜像虚像法，极速搜寻最优直瞄或 1~2 跳反弹射击角。"""
        dist = math.hypot(ex - mx, ey - my)
        # 1. 直瞄（含轻度提前量）
        lead_t = min(18.0, dist / max(bullet_spd, 1.0)) * 0.65
        lx = ex + evx * lead_t
        ly = ey + evy * lead_t
        candidates: list[float] = [
            vec_to_angle(lx - mx, ly - my),
            vec_to_angle(ex - mx, ey - my),
        ]

        # 2. 基于双方所在格子的 4 面墙生成镜像虚像角（1 跳反射精确解）
        if max_bounces >= 1:
            s = maze.scale
            mc, mr = maze.cell_of(mx, my)
            ec, er = maze.cell_of(ex, ey)
            wall_xs = {mc * s, (mc + 1) * s, ec * s, (ec + 1) * s}
            wall_ys = {mr * s, (mr + 1) * s, er * s, (er + 1) * s}
            for wx in wall_xs:
                vx_img = 2.0 * wx - ex
                candidates.append(vec_to_angle(vx_img - mx, ey - my))
            for wy in wall_ys:
                vy_img = 2.0 * wy - ey
                candidates.append(vec_to_angle(ex - mx, vy_img - my))
            # 2 跳角反射（同时关于一横一竖墙对称）
            if max_bounces >= 2:
                for wx in (mc * s, (mc + 1) * s):
                    for wy in (mr * s, (mr + 1) * s):
                        candidates.append(vec_to_angle(2.0 * wx - ex - mx, 2.0 * wy - ey - my))

        best_ang: float | None = None
        best_score = 1e18
        best_dist = 1e9
        for cand in candidates:
            ok, ray_d = self._check_ray_hits_target_safely(
                maze, mx, my, cand, ex, ey, enemy_r, self_r, max_dist, max_bounces, has_shield
            )
            if ok:
                # 综合考量弹道飞行距离与所需转向角
                turn_cost = abs(angle_diff(mang, cand)) * 2.2
                sc = ray_d + turn_cost
                if sc < best_score:
                    best_score = sc
                    best_ang = cand
                    best_dist = ray_d
        return best_ang, best_dist

    # ------------------------ 导航路径规划（BFS + 视线拉直） ------------------------

    def _choose_nav_waypoint(
        self,
        maze: MazeMap,
        sx: float,
        sy: float,
        gx: float,
        gy: float,
        pad: float,
    ) -> tuple[float, float, int]:
        """通过 BFS 找最短路，并用带边距的视线拉直选出最远直达航点。"""
        s_idx = maze.cell_idx(sx, sy)
        g_idx = maze.cell_idx(gx, gy)
        if s_idx == g_idx:
            return gx, gy, 0

        dist, nxt = maze.bfs_to(g_idx)
        cell_dist = dist[s_idx]
        if cell_dist < 0:
            return gx, gy, 999

        if maze.has_los(sx, sy, gx, gy, pad=pad):
            return gx, gy, cell_dist

        # 提取前 6 格路径，取最远能带车体边距直视的格心
        chain: list[int] = []
        cur = s_idx
        for _ in range(7):
            nx = nxt[cur]
            if nx < 0 or nx == cur:
                break
            chain.append(nx)
            if nx == g_idx:
                break
            cur = nx

        if not chain:
            return gx, gy, cell_dist

        for idx in reversed(chain):
            wx, wy = maze.cell_center(idx)
            if maze.has_los(sx, sy, wx, wy, pad=pad):
                return wx, wy, cell_dist

        wx, wy = maze.cell_center(chain[0])
        return wx, wy, cell_dist

    # ------------------------ 遥控导弹专项控弹大脑 ------------------------

    def _control_rc_missile(
        self,
        obs: dict[str, Any],
        maze: MazeMap,
        me: dict[str, Any],
        rc: dict[str, Any],
        enemy: dict[str, Any],
        dynamic: list[list[tuple[float, float, float, float, float, float]]],
        static_lines: list[tuple[float, float, float, float, float, float]],
        static_circles: list[tuple[float, float, float, float]],
        hull_r: float,
        has_shield: bool,
    ) -> dict[str, Any]:
        scale = maze.scale
        mx, my = float(me["x"]), float(me["y"])
        rx, ry = float(rc["x"]), float(rc["y"])
        rang = float(rc.get("angle", 0.0))
        rvx, rvy = float(rc.get("vx", 0.0)), float(rc.get("vy", 0.0))
        ex, ey = float(enemy["x"]), float(enemy["y"])

        # 1. 紧急取消判定：本体面临未来 10 帧内的致命危险，或导弹回旋逼近本体
        imminent_self_danger = False
        for t in range(11):
            if self._eval_pose_danger(mx, my, t, dynamic, static_lines, static_circles) > 95.0:
                imminent_self_danger = True
                break
        rc_dist_me = math.hypot(rx - mx, ry - my)
        rc_heading_me = ((mx - rx) * rvx + (my - ry) * rvy) > 0.0
        rc_self_crash = (not has_shield) and rc_dist_me < 0.72 * scale and rc_heading_me

        if imminent_self_danger or rc_self_crash:
            cancel_pulse = not self.prev_fire
            return self._commit(False, False, False, False, cancel_pulse, "遥控紧急取消避险!")

        # 2. 以导弹坐标为起点的迷宫 BFS 追踪敌方坦克
        wp_x, wp_y, _ = self._choose_nav_waypoint(
            maze, rx, ry, ex, ey, pad=max(5.0, maze.wall_half + 0.14 * scale)
        )
        # 结合当前速度方向略微补偿转向惯性（遥控导弹每帧转向 15°）
        desired_ang = vec_to_angle(wp_x - rx, wp_y - ry)
        diff = angle_diff(rang, desired_ang)
        left = diff < -5.5
        right = diff > 5.5
        return self._commit(False, False, left, right, False, "遥控穿迷宫追踪")

    # ------------------------ 9 动作平滑避险与移动规划 ------------------------

    def _select_best_motion(
        self,
        maze: MazeMap,
        mx: float,
        my: float,
        mang: float,
        nav_x: float,
        nav_y: float,
        aim_angle: float | None,
        prefer_stand_aim: bool,
        dynamic: list[list[tuple[float, float, float, float, float, float]]],
        static_lines: list[tuple[float, float, float, float, float, float]],
        static_circles: list[tuple[float, float, float, float]],
        hull_r: float,
    ) -> tuple[bool, bool, bool, bool, float]:
        """评估 9 种基础机动组合，返回 (fwd, bwd, left, right, current_danger)。"""
        scale = maze.scale
        unit = scale * 0.02
        fwd_spd = 4.0 * unit
        bwd_spd = 2.5 * unit
        turn_spd = 10.0

        now_danger = self._eval_pose_danger(mx, my, 0, dynamic, static_lines, static_circles)
        has_any_threat = bool(static_lines or static_circles or any(dynamic))

        nav_dx = nav_x - mx
        nav_dy = nav_y - my
        nav_dist = math.hypot(nav_dx, nav_dy)
        nav_ang = vec_to_angle(nav_dx, nav_dy) if nav_dist > 2.0 else mang

        # 检查是否发生卡墙（连续多帧位移极小）
        if self.prev_my_pos is not None:
            if math.hypot(mx - self.prev_my_pos[0], my - self.prev_my_pos[1]) < 0.35 * unit:
                self.stuck_ticks += 1
            else:
                self.stuck_ticks = 0
        self.prev_my_pos = (mx, my)

        best_move = (0, 0)
        best_cost = 1e18
        wall_pad = hull_r * 0.88

        for mv, tr in CANDIDATE_MOVES:
            sx, sy, sang = mx, my, mang
            cost = 0.0
            bumped = False
            sim_ticks = 6 if has_any_threat else 3
            for t in range(1, sim_ticks + 1):
                sang = (sang + tr * turn_spd) % 360.0
                if mv != 0:
                    vx, vy = angle_to_vec(sang)
                    spd = fwd_spd if mv > 0 else -bwd_spd
                    nx = sx + vx * spd
                    ny = sy + vy * spd
                    if maze.point_hits_wall(nx, ny, wall_pad):
                        bumped = True
                        cost += 22.0
                    else:
                        sx, sy = nx, ny
                if has_any_threat:
                    d_t = self._eval_pose_danger(sx, sy, t, dynamic, static_lines, static_circles)
                    cost += d_t * (1.25 if t <= 3 else 0.75)

            # 延长检查 t=8, 12, 16（假设停驻在终点）防止刚走出一步又撞上弹幕
            if has_any_threat:
                for t in (8, 12, 16):
                    cost += self._eval_pose_danger(sx, sy, t, dynamic, static_lines, static_circles) * 0.45

            # 贴墙微罚：鼓励沿走廊中心丝滑通行
            if maze.point_hits_wall(sx, sy, hull_r * 1.12):
                cost += 6.0

            # 目标推进与瞄准收益
            if prefer_stand_aim and aim_angle is not None:
                ang_err = abs(angle_diff(sang, aim_angle))
                cost += ang_err * 0.55
                if mv != 0:
                    cost += 2.5
            else:
                end_dist = math.hypot(nav_x - sx, nav_y - sy)
                # 距离缩短奖励
                cost += (end_dist - nav_dist) * 1.55
                # 朝向航点（或顺滑倒车：航点在背后 135°~180° 时允许倒车）
                diff_fwd = abs(angle_diff(sang, nav_ang))
                diff_bwd = abs(angle_diff((sang + 180.0) % 360.0, nav_ang))
                if nav_dist < 1.15 * scale and diff_bwd + 18.0 < diff_fwd and not bumped:
                    cost += diff_bwd * 0.22
                else:
                    cost += diff_fwd * 0.28
                    if mv < 0 and now_danger < 20.0:
                        cost += 4.5  # 非避险时偏好更快的前进档
                if aim_angle is not None:
                    cost += abs(angle_diff(sang, aim_angle)) * 0.24

            # 防卡墙脱困偏置
            if self.stuck_ticks > 8 and mv < 0 and not bumped:
                cost -= 10.0

            # 滞回防抖奖励：得分相近时保持上一帧动作，彻底消除抽搐！
            if (mv, tr) == self.prev_action:
                cost -= 2.2
            elif tr == 0 and aim_angle is not None and abs(angle_diff(mang, aim_angle)) < 4.5:
                cost -= 1.5

            if cost < best_cost:
                best_cost = cost
                best_move = (mv, tr)

        self.prev_action = best_move
        mv, tr = best_move
        return mv > 0, mv < 0, tr < 0, tr > 0, now_danger

    # ------------------------ 主决策入口 ------------------------

    def decide(self, obs: dict[str, Any]) -> dict[str, Any]:
        rnd = int(obs.get("round", 0))
        if rnd != self.last_round:
            self._reset_round(rnd)

        me = obs.get("me") or {}
        phase = str(obs.get("phase", "playing"))
        if not me.get("alive", False) or phase not in ("playing", "ending", "aftermath"):
            self.prev_fire = False
            self.prev_action = (0, 0)
            return self._out(False, False, False, False, False, "等待下回合")

        maze = self._ensure_maze(obs)
        scale = maze.scale
        unit = scale * 0.02
        tick = int(obs.get("tick", 0))
        my_id = int(obs.get("my_id", me.get("id", 0)))
        mx, my, mang = float(me["x"]), float(me["y"]), float(me["angle"])
        tank_scale = float(me.get("tank_scale", 0.55 * scale / 100.0))
        hull_r = 44.0 * tank_scale
        enemy_hit_r = 35.0 * tank_scale
        self_hit_r = 46.0 * tank_scale

        weapon = str(me.get("weapon", "bullet"))
        has_shield, _shield_r = self._get_shield_info(me, obs, my_id)
        toro_phase = self._get_el_toro_phase(me, obs, my_id)

        self._prune_planted_mines(obs, tick, scale)

        enemies = [
            t for t in (obs.get("tanks") or [])
            if t.get("alive") and int(t.get("id", -1)) != my_id
        ]
        if not enemies:
            # 4 秒胜利结算倒计时：绝不原地发呆！全力闪避场上残余子弹/破片/地雷确保活到结算！
            dynamic, static_lines, static_circles = self._build_threats(
                obs, maze, my_id, mx, my, hull_r, False
            )
            cx, cy = maze.cell_center(maze.cell_idx(mx, my))
            fwd, bwd, left, right, _ = self._select_best_motion(
                maze, mx, my, mang, cx, cy, None, False, dynamic, static_lines, static_circles, hull_r
            )
            return self._commit(fwd, bwd, left, right, False, "胜利倒计时避弹保命!")

        self._update_enemy_velocities(enemies)

        # 构建 20 帧多威胁场
        dynamic, static_lines, static_circles = self._build_threats(
            obs, maze, my_id, mx, my, hull_r, has_shield
        )

        # 选择最优目标敌人（优先迷宫距离最近）
        my_cell = maze.cell_idx(mx, my)
        best_enemy = enemies[0]
        best_enemy_dist = 1e9
        for e in enemies:
            ed = math.hypot(float(e["x"]) - mx, float(e["y"]) - my)
            if ed < best_enemy_dist:
                best_enemy_dist = ed
                best_enemy = e
        ex, ey = float(best_enemy["x"]), float(best_enemy["y"])
        eid = int(best_enemy.get("id", -1))
        evx, evy = self.enemy_vel.get(eid, (0.0, 0.0))
        dist_enemy = best_enemy_dist
        ang_to_enemy = vec_to_angle(ex - mx, ey - my)
        direct_los = maze.has_los(mx, my, ex, ey, pad=0.0)

        # ============ 最高优先级：遥控导弹飞行中（车体已锁） ============
        rc = self._get_my_rc(me, obs, my_id)
        if rc is not None:
            return self._control_rc_missile(
                obs, maze, me, rc, best_enemy, dynamic, static_lines, static_circles, hull_r, has_shield
            )

        # ============ 锁车演出期（死光/蛮牛冲锋/激光激发） ============
        my_dr = self._get_my_death_ray(me, obs, my_id)
        if my_dr is not None:
            return self._commit(False, False, False, False, False, "死光穿墙打击中")
        if toro_phase in ("charge", "charging", "run", "running"):
            return self._commit(False, False, False, False, False, "蛮牛蓄力冲撞!")
        if bool(me.get("control_locked", False)):
            return self._commit(False, False, False, False, False, "激光激发锁定")

        # ============ 导航目标决策：道具箱优先 vs 护盾压制 vs 追击敌人 ============
        nav_goal_x, nav_goal_y = ex, ey
        thought = "护盾顶弹突进" if has_shield else "战术迂回推进"
        chasing_crate = False

        if weapon == "bullet" and toro_phase is None:
            landed_crates = [c for c in (obs.get("crates") or []) if c.get("landed")]
            if landed_crates:
                best_c_score = -1e9
                best_c = None
                for c in landed_crates:
                    cx, cy = float(c["x"]), float(c["y"])
                    cw = c.get("weapon") or c.get("equip") or ""
                    val = CRATE_VALUE.get(str(cw), 65.0)
                    cd = math.hypot(cx - mx, cy - my)
                    # 只有箱子比追敌更划算时才优先抢箱
                    sc = val - (cd / scale) * 14.0
                    if sc > best_c_score and cd < dist_enemy + 2.4 * scale:
                        best_c_score = sc
                        best_c = (cx, cy)
                if best_c is not None and not (direct_los and dist_enemy < 1.8 * scale):
                    nav_goal_x, nav_goal_y = best_c
                    chasing_crate = True
                    thought = "抢占道具箱"

        wp_x, wp_y, bfs_steps = self._choose_nav_waypoint(
            maze, mx, my, nav_goal_x, nav_goal_y, pad=hull_r * 0.92
        )

        # ============ 10 种 4399 原版武器与装备专项火控大脑 ============
        want_fire = False
        hold_fire = False
        aim_angle: float | None = None
        prefer_stand_aim = False

        # ---------- 装备 9：蛮牛冲锋 (El Toro) ----------
        if toro_phase is not None:
            aim_angle = ang_to_enemy
            fx, fy = angle_to_vec(mang)
            corridor_clear = maze.has_los(
                mx, my, mx + fx * 1.55 * scale, my + fy * 1.55 * scale, pad=hull_r * 0.75
            )
            if direct_los and corridor_clear and dist_enemy < 4.2 * scale:
                prefer_stand_aim = True
                if abs(angle_diff(mang, ang_to_enemy)) < 11.0:
                    want_fire = True
                    thought = "蛮牛直线冲锋!"
                else:
                    thought = "蛮牛对准走廊"
            else:
                thought = "蛮牛寻找冲锋线"

        # ---------- 武器 2：反射激光 (Laser) ----------
        elif weapon == "laser":
            aimer = self._get_my_aimer(me, obs, my_id)
            aimer_hits_enemy = False
            aimer_hits_self = False
            if aimer is not None:
                for i in range(len(aimer) - 1):
                    ax0, ay0 = float(aimer[i][0]), float(aimer[i][1])
                    ax1, ay1 = float(aimer[i + 1][0]), float(aimer[i + 1][1])
                    if i >= 1 and not has_shield:
                        if point_seg_dist(mx, my, ax0, ay0, ax1, ay1) < self_hit_r * 0.95:
                            aimer_hits_self = True
                            break
                    if point_seg_dist(ex, ey, ax0, ay0, ax1, ay1) < enemy_hit_r * 1.05:
                        aimer_hits_enemy = True
                        break

            if aimer_hits_enemy and not aimer_hits_self:
                want_fire = True
                prefer_stand_aim = True
                aim_angle = mang
                thought = "激光瞄准线锁定"
            else:
                # 搜寻直瞄或 1~2 跳精确反射角，同时检测当前枪口是否已在超长反射线命中敌方
                cur_ok, _ = self._check_ray_hits_target_safely(
                    maze, mx, my, mang, ex, ey, enemy_hit_r * 0.95, self_hit_r, 7.5 * scale, 2, has_shield
                )
                if cur_ok:
                    want_fire = True
                    prefer_stand_aim = True
                    aim_angle = mang
                    thought = "激光反射瞬杀!"
                else:
                    shot_ang, _ = self._find_best_shot_angle(
                        maze, mx, my, mang, ex, ey, evx * 0.3, evy * 0.3,
                        enemy_hit_r, self_hit_r, 70.0 * unit, 7.2 * scale, 2, has_shield
                    )
                    if shot_ang is not None:
                        aim_angle = shot_ang
                        prefer_stand_aim = True
                        thought = "激光微调反射角"
                    else:
                        aim_angle = ang_to_enemy
                        thought = "激光切入反射走廊"

        # ---------- 武器 3：破片弹 (Frag) ----------
        elif weapon == "frag":
            my_frag = self._get_my_frag(me, obs, my_id)
            if my_frag is not None:
                fx, fy = float(my_frag["x"]), float(my_frag["y"])
                fvx, fvy = float(my_frag.get("vx", 0.0)), float(my_frag.get("vy", 0.0))
                can_det = bool(my_frag.get("can_detonate", True))
                d_fe = math.hypot(fx - ex, fy - ey)
                d_fm = math.hypot(fx - mx, fy - my)
                los_fe = maze.has_los(fx, fy, ex, ey, pad=0.0)
                los_fm = maze.has_los(fx, fy, mx, my, pad=0.0)
                self_safe = has_shield or (not los_fm) or d_fm > 1.58 * scale
                passing_closest = ((ex - fx) * fvx + (ey - fy) * fvy) <= 0.0

                if can_det and self_safe and los_fe and (
                    d_fe < 1.32 * scale or (passing_closest and d_fe < 2.05 * scale)
                ):
                    want_fire = True
                    thought = "破片近身引爆!"
                else:
                    thought = "追踪破片引爆时机"
            else:
                shot_ang, _ = self._find_best_shot_angle(
                    maze, mx, my, mang, ex, ey, evx, evy,
                    enemy_hit_r * 1.45, self_hit_r, 4.5 * unit, 8.5 * scale, 2, has_shield
                )
                if shot_ang is not None:
                    aim_angle = shot_ang
                    prefer_stand_aim = abs(angle_diff(mang, shot_ang)) < 35.0
                    if abs(angle_diff(mang, shot_ang)) < 9.0:
                        want_fire = True
                        thought = "发射破片母弹"
                elif direct_los:
                    aim_angle = ang_to_enemy

        # ---------- 武器 4：加特林 (Gatling - 必须连续长按!) ----------
        elif weapon == "gatling":
            gat = me.get("gatling") or {}
            gat_active = bool(gat.get("active")) or bool(gat.get("spinning"))
            shot_ang, _ = self._find_best_shot_angle(
                maze, mx, my, mang, ex, ey, evx, evy,
                enemy_hit_r * 1.35, self_hit_r, 5.5 * unit, 6.8 * scale, 1, has_shield
            )
            aim_angle = shot_ang if shot_ang is not None else (ang_to_enemy if direct_los else None)

            fx, fy = angle_to_vec(mang)
            wall_in_face = maze.point_hits_wall(mx + fx * 0.42 * scale, my + fy * 0.42 * scale, 2.0)

            if gat_active:
                # 已预热/开火中：除非贴墙必死自爆，否则死按 fire=True 绝不松手！
                if not (wall_in_face and not has_shield):
                    want_fire = True
                    hold_fire = True
                    prefer_stand_aim = aim_angle is not None
                    thought = "加特林长按倾泻!"
                else:
                    thought = "加特林避墙停火"
            else:
                if shot_ang is not None and not wall_in_face:
                    prefer_stand_aim = True
                    if abs(angle_diff(mang, shot_ang)) < 16.0:
                        want_fire = True
                        hold_fire = True
                        thought = "加特林预热启动"
                    else:
                        thought = "加特林转角压枪"

        # ---------- 武器 5：追踪导弹 (Homing) ----------
        elif weapon == "homing":
            # 确认前方无贴墙且朝向敌人/迷宫通道方向（防止50帧盲飞后回锁自己）
            desired = ang_to_enemy if direct_los else vec_to_angle(wp_x - mx, wp_y - my)
            aim_angle = desired
            fx, fy = angle_to_vec(mang)
            muzzle_clear = maze.has_los(mx, my, mx + fx * 0.95 * scale, my + fy * 0.95 * scale, pad=5.0)
            if muzzle_clear and abs(angle_diff(mang, desired)) < 24.0 and dist_enemy > 0.95 * scale:
                want_fire = True
                thought = "发射追踪导弹"
            else:
                thought = "寻找追踪导弹发射角"

        # ---------- 武器 6：遥控导弹待发射 (Remote) ----------
        elif weapon == "remote":
            desired = ang_to_enemy if direct_los else vec_to_angle(wp_x - mx, wp_y - my)
            aim_angle = desired
            fx, fy = angle_to_vec(mang)
            muzzle_clear = maze.has_los(mx, my, mx + fx * 0.72 * scale, my + fy * 0.72 * scale, pad=5.0)
            safe_to_lock = (
                self._eval_pose_danger(mx, my, 0, dynamic, static_lines, static_circles) < 25.0
                and self._eval_pose_danger(mx, my, 4, dynamic, static_lines, static_circles) < 25.0
            )
            if muzzle_clear and safe_to_lock and abs(angle_diff(mang, desired)) < 32.0:
                want_fire = True
                thought = "发射遥控导弹!"
            else:
                thought = "调整遥控发射位"

        # ---------- 武器 7：穿墙死光 (Death Ray - 无视所有墙体!) ----------
        elif weapon == "death_ray":
            # 轻度提前量估算（15 帧蓄力期间敌方慢速偏移）
            lead_x = ex + evx * 6.0
            lead_y = ey + evy * 6.0
            dr_ang = vec_to_angle(lead_x - mx, lead_y - my)
            aim_angle = dr_ang
            prefer_stand_aim = True
            safe_for_charge = True
            for t in range(0, 12, 2):
                if self._eval_pose_danger(mx, my, t, dynamic, static_lines, static_circles) > 85.0:
                    safe_for_charge = False
                    break
            if safe_for_charge and abs(angle_diff(mang, dr_ang)) < 5.5:
                want_fire = True
                thought = "死光穿墙蓄力!"
            else:
                thought = "死光隔墙锁定中"

        # ---------- 武器 8：隐形地雷 (Mine) ----------
        elif weapon == "mine":
            mines_left = int(me.get("mines_left", 0))
            cell_deg = len(maze.adj[my_cell])
            far_from_old = all(
                math.hypot(mx - pmx, my - pmy) > 1.15 * scale
                for pmx, pmy, _ in self.planted_mines
            )
            # 在通道咽喉/路口或被敌追击时向车尾布雷
            if (
                mines_left > 0
                and tick - self.last_mine_tick >= 18
                and far_from_old
                and 1.1 * scale < dist_enemy < 4.5 * scale
                and (cell_deg >= 2 or bfs_steps <= 3)
            ):
                want_fire = True
                thought = "咽喉路口布雷"
            else:
                thought = "寻机部署隐形地雷"

        # ---------- 武器 1：普通弹 (Bullet) ----------
        else:
            live_b = int(me.get("live_bullets", 0))
            max_b = int(me.get("max_bullets", 5))
            if live_b < max_b:
                # 先检查当前枪口是否恰好有一发安全命中（含 1~2 跳反弹）
                cur_hit, _ = self._check_ray_hits_target_safely(
                    maze, mx, my, mang, ex, ey, enemy_hit_r * 1.05, self_hit_r, 7.5 * scale, 2, has_shield
                )
                if cur_hit:
                    want_fire = True
                    thought = "护盾近身强杀!" if has_shield else ("反弹弹道狙击!" if not direct_los else "普通炮精确命中")
                else:
                    shot_ang, _ = self._find_best_shot_angle(
                        maze, mx, my, mang, ex, ey, evx, evy,
                        enemy_hit_r, self_hit_r, 4.5 * unit, 7.2 * scale, 2, has_shield
                    )
                    if shot_ang is not None:
                        if not chasing_crate or dist_enemy < 2.6 * scale:
                            aim_angle = shot_ang
                            if abs(angle_diff(mang, shot_ang)) < 7.5:
                                want_fire = True
                                thought = "反弹弹道狙击!" if not direct_los else "普通炮直瞄开火"
                            elif direct_los and dist_enemy < 3.5 * scale:
                                prefer_stand_aim = True
                                thought = "护盾压枪锁敌" if has_shield else "瞄准敌方坦克"

        # ============ 9 动作避险与平滑移动求解 ============
        fwd, bwd, left, right, now_danger = self._select_best_motion(
            maze,
            mx,
            my,
            mang,
            wp_x,
            wp_y,
            aim_angle,
            prefer_stand_aim and (
                self._eval_pose_danger(mx, my, 1, dynamic, static_lines, static_circles) < 40.0
            ),
            dynamic,
            static_lines,
            static_circles,
            hull_r,
        )

        if now_danger > 55.0 and not want_fire:
            thought = "高压弹幕闪避"

        # ============ 上升沿开火与地雷落点记忆 ============
        fire_cmd = want_fire if hold_fire else (want_fire and not self.prev_fire)
        if fire_cmd and weapon == "mine":
            # 地雷向车尾弹出，记录大致落点防自己误踩潜伏雷
            fx, fy = angle_to_vec(mang)
            drop_x = max(maze.wall_half + 4.0, min(maze.world_w - maze.wall_half - 4.0, mx - fx * 0.38 * scale))
            drop_y = max(maze.wall_half + 4.0, min(maze.world_h - maze.wall_half - 4.0, my - fy * 0.38 * scale))
            self.planted_mines.append((drop_x, drop_y, tick))
            self.last_mine_tick = tick

        return self._commit(fwd, bwd, left, right, fire_cmd, thought)

    def _commit(
        self, fwd: bool, bwd: bool, left: bool, right: bool, fire: bool, thought: str
    ) -> dict[str, Any]:
        self.prev_fire = fire
        return self._out(fwd, bwd, left, right, fire, thought)

    @staticmethod
    def _out(
        fwd: bool, bwd: bool, left: bool, right: bool, fire: bool, thought: str
    ) -> dict[str, Any]:
        return {
            "forward": fwd,
            "backward": bwd,
            "left": left,
            "right": right,
            "fire": fire,
            "thought": thought,
        }


def main() -> None:
    bot = Master4399Bot()
    stdin = sys.stdin
    stdout = sys.stdout
    loads = json.loads
    dumps = json.dumps
    for raw_line in stdin:
        line = raw_line.strip()
        if not line:
            continue
        obs = loads(line)
        msg_type = obs.get("type")
        if msg_type == "end":
            break
        if msg_type != "tick":
            continue
        action = bot.decide(obs)
        stdout.write(dumps(action, ensure_ascii=False) + "\n")
        stdout.flush()


if __name__ == "__main__":
    main()
