#!/usr/bin/env python3
"""Tank Trouble 纯正 4399 v4.0 全武器大师 Bot (Zero-Dependency Python 3)。

核心架构（纯 Python 单帧 < 2 ms）：
1. 迷宫网格缓存 + O(1) 墙距查询 + Grid-DDA 精确弹道反射（1~2 跳墙体反弹）。
2. BFS 最短路 + 视线拉直平滑导航（零原地抽搐、顺滑前进/倒车切换）。
3. 20 帧多威胁轨迹前瞻与 9 动作推演避险（普通弹/破片/加特林/追踪/遥控/敌方激光瞄准线/死光/可见与记忆地雷）。
4. 全部 10 种 4399 原版武器与装备专项精通，附带简洁中文 `"thought"` 供观战实时展示。
"""

from __future__ import annotations

from collections import deque
import json
import math
import sys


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
        self.deg: list[int] = [len(nb) for nb in self.adj]
        self.trap_score: list[float] = [0.0] * n_cells
        for idx in range(n_cells):
            d = self.deg[idx]
            if d >= 4:
                self.trap_score[idx] = 3.0
            elif d == 3:
                self.trap_score[idx] = 2.4
            elif d == 2:
                near_hub = any(self.deg[nb] >= 3 for nb in self.adj[idx])
                self.trap_score[idx] = 1.45 if near_hub else 0.9
            else:
                self.trap_score[idx] = -2.0
        self._bfs_cache: dict[int, tuple[list[int], list[int]]] = {}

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
        """返回 (dist, next_hop)：从任意格子到 goal_idx 的最短格数与下一步格子（带回合内缓存）。"""
        cached = self._bfs_cache.get(goal_idx)
        if cached is not None:
            return cached
        n = self.width * self.height
        dist = [-1] * n
        nxt = [-1] * n
        dist[goal_idx] = 0
        nxt[goal_idx] = goal_idx
        q: list[int] = [goal_idx]
        head = 0
        adj = self.adj
        while head < len(q):
            u = q[head]
            head += 1
            du = dist[u] + 1
            for v in adj[u]:
                if dist[v] == -1:
                    dist[v] = du
                    nxt[v] = u
                    q.append(v)
        res = (dist, nxt)
        self._bfs_cache[goal_idx] = res
        return res

    def bfs_to_avoiding(
        self, goal_idx: int, avoid_cells: set[int]
    ) -> tuple[list[int], list[int]]:
        """绕开已知地雷格子的 BFS；若避不开则返回普通 BFS。"""
        if not avoid_cells:
            return self.bfs_to(goal_idx)
        n = self.width * self.height
        dist = [-1] * n
        nxt = [-1] * n
        dist[goal_idx] = 0
        nxt[goal_idx] = goal_idx
        q: list[int] = [goal_idx]
        head = 0
        adj = self.adj
        while head < len(q):
            u = q[head]
            head += 1
            du = dist[u] + 1
            for v in adj[u]:
                if dist[v] == -1 and v not in avoid_cells:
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
        """按 4399 轴反射规则推演单个弹体 1 tick（防薄墙穿模：精确检测跨格墙面）。"""
        s = self.scale
        wh = self.wall_half
        c, r = self.cell_of(x, y)
        nx = x + vx
        ny = y + vy
        bounced = False

        if vx > 0.0:
            bx = (c + 1) * s - wh
            if nx >= bx and self.v_walls[r][c + 1]:
                if not bounce:
                    return bx, ny, 0.0, 0.0, True
                nx = min(bx - 0.1, bx - (nx - bx))
                vx = -vx
                bounced = True
        elif vx < 0.0:
            bx = c * s + wh
            if nx <= bx and self.v_walls[r][c]:
                if not bounce:
                    return bx, ny, 0.0, 0.0, True
                nx = max(bx + 0.1, bx + (bx - nx))
                vx = -vx
                bounced = True

        if vy > 0.0:
            by = (r + 1) * s - wh
            if ny >= by and self.h_walls[r + 1][c]:
                if not bounce:
                    return nx, by, 0.0, 0.0, True
                ny = min(by - 0.1, by - (ny - by))
                vy = -vy
                bounced = True
        elif vy < 0.0:
            by = r * s + wh
            if ny <= by and self.h_walls[r][c]:
                if not bounce:
                    return nx, by, 0.0, 0.0, True
                ny = max(by + 0.1, by + (by - ny))
                vy = -vy
                bounced = True

        if not bounced and self.point_hits_wall(nx, ny, 0.0):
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
            nx = x + vx
            ny = y + vy
            bounced = True

        lo = wh + 0.1
        if nx < lo:
            nx = lo
        elif nx > self.world_w - lo:
            nx = self.world_w - lo
        if ny < lo:
            ny = lo
        elif ny > self.world_h - lo:
            ny = self.world_h - lo
        return nx, ny, vx, vy, bounced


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


PERSONAS: dict[str, dict[str, Any]] = {
    "master": {
        "idle": "待机观察",
        "shield_nav": "护盾控距保盾",
        "default_nav": "战术迂回推进",
        "crate_bonus": {},
        "aggro_ticks": 90,
        "crate_dist_penalty": 12.0,
    },
    "sniper": {
        "idle": "校准几何瞄具",
        "shield_nav": "护盾游走狙击",
        "default_nav": "寻找几何狙击位",
        "crate_bonus": {"laser": 28.0, "death_ray": 22.0, "remote": 16.0, "homing": 10.0},
        "aggro_ticks": 90,
        "crate_dist_penalty": 10.5,
    },
    "rusher": {
        "idle": "引擎轰鸣待命",
        "shield_nav": "护盾强势压进!",
        "default_nav": "狂暴贴脸压迫!",
        "crate_bonus": {"el_toro": 36.0, "gatling": 28.0, "shield": 24.0, "frag": 18.0},
        "aggro_ticks": 60,
        "crate_dist_penalty": 14.5,
    },
    "trapper": {
        "idle": "幽灵隐匿待命",
        "shield_nav": "护盾控场布雷",
        "default_nav": "幽灵绕角伏击",
        "crate_bonus": {"mine": 42.0, "remote": 24.0, "homing": 18.0, "frag": 14.0},
        "aggro_ticks": 95,
        "crate_dist_penalty": 11.0,
    },
}


class Master4399Bot:
    def __init__(self, persona: str = "master") -> None:
        self.persona: str = persona if persona in PERSONAS else "master"
        self.cfg: dict[str, Any] = PERSONAS[self.persona]
        self.maze: MazeMap | None = None
        self.maze_sig: tuple[int, int, int, float, int] | None = None
        self.last_round: int = -1
        self.prev_fire: bool = False
        self.prev_action: tuple[int, int] = (0, 0)
        self.enemy_prev_pos: dict[int, tuple[float, float]] = {}
        self.enemy_vel: dict[int, tuple[float, float]] = {}
        # 本地记忆全部隐形地雷（含己方与曾可见的敌方地雷）: [(x, y, seen_tick, owner), ...]
        self.remembered_mines: list[tuple[float, float, int, int]] = []
        self.last_mine_tick: int = -999
        self.last_bullet_tick: int = -999
        self.homing_launch_tick: int = -999
        self.homing_wake_pos: tuple[float, float] | None = None
        self.sweep_dir: float = 1.0
        self.stuck_ticks: int = 0
        self.no_combat_ticks: int = 0
        self.prev_my_pos: tuple[float, float] | None = None
        self.pos_history: deque[tuple[float, float]] = deque(maxlen=16)
        self.aim_hold_ticks: int = 0
        self.sep_latch_ticks: int = 0
        self.sep_target: tuple[float, float] | None = None
        self.unstuck_latch_ticks: int = 0
        self.unstuck_target: tuple[float, float] | None = None

    def _reset_round(self, rnd: int) -> None:
        self.last_round = rnd
        self.prev_fire = False
        self.prev_action = (0, 0)
        self.enemy_prev_pos.clear()
        self.enemy_vel.clear()
        self.remembered_mines.clear()
        self.last_mine_tick = -999
        self.last_bullet_tick = -999
        self.homing_launch_tick = -999
        self.homing_wake_pos = None
        self.stuck_ticks = 0
        self.no_combat_ticks = 0
        self.prev_my_pos = None
        self.pos_history.clear()
        self.aim_hold_ticks = 0
        self.sep_latch_ticks = 0
        self.sep_target = None
        self.unstuck_latch_ticks = 0
        self.unstuck_target = None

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

    def _sync_remembered_mines(self, obs: dict[str, Any], tick: int, scale: float) -> None:
        # 1. 记录所有当前可见地雷（敌我均记，防止敌雷隐身后踩雷！）
        merge_r2 = (0.48 * scale) ** 2
        for m in obs.get("mines") or []:
            mx0, my0 = float(m["x"]), float(m["y"])
            owner = int(m.get("owner", -1))
            updated = False
            for idx, (rx, ry, _rt, ro) in enumerate(self.remembered_mines):
                if ro == owner and (rx - mx0) ** 2 + (ry - my0) ** 2 < merge_r2:
                    self.remembered_mines[idx] = (mx0, my0, tick, owner)
                    updated = True
                    break
            if not updated:
                self.remembered_mines.append((mx0, my0, tick, owner))

        if not self.remembered_mines:
            return
        # 2. 清理过期记忆雷，若某颗记忆雷位置附近出现大量破片说明已引爆，移除记忆
        frags = [
            p for p in (obs.get("projectiles") or [])
            if p.get("kind") == "fragment" and p.get("armed", True)
        ]
        keep = []
        r2 = (0.70 * scale) ** 2
        for mx0, my0, pt, owner in self.remembered_mines:
            if tick - pt >= 1500:
                continue
            if frags:
                burst = sum(
                    1 for f in frags
                    if (float(f["x"]) - mx0) ** 2 + (float(f["y"]) - my0) ** 2 < r2
                )
                if burst >= 4:
                    continue
            keep.append((mx0, my0, pt, owner))
        self.remembered_mines = keep

    # ------------------------ 提取特殊武器状态（带兼容回退） ------------------------

    @staticmethod
    def _tank_has_shield(tank: dict[str, Any], obs: dict[str, Any]) -> bool:
        eq = tank.get("equipment")
        if not isinstance(eq, dict):
            tid = int(tank.get("id", -1))
            for item in obs.get("equipment") or []:
                if isinstance(item, dict) and int(item.get("owner", -1)) == tid:
                    eq = item
                    break
        if not isinstance(eq, dict) or eq.get("kind") != "shield":
            return False
        radius = float(eq.get("radius", 0.0))
        if "impacts_left" in eq:
            left = max(0, int(eq["impacts_left"]))
        else:
            left = max(0, 2 - int(eq.get("impacts", 0)))
        return left > 0 and radius > 12.0

    @staticmethod
    def _ray_hits_ally_first(
        pts: list[tuple[float, float]] | list[list[float]],
        allies: list[dict[str, Any]] | None,
        ally_r: float,
        stop_dist: float | None = None,
    ) -> bool:
        """检查折线射线是否在到达 stop_dist 之前先命中任一队友（allies 为空时零开销）。"""
        if not allies or len(pts) < 2:
            return False
        ar2 = ally_r * ally_r
        acc_dist = 0.0
        for seg_idx in range(len(pts) - 1):
            if stop_dist is not None and acc_dist > stop_dist:
                break
            x0, y0 = float(pts[seg_idx][0]), float(pts[seg_idx][1])
            x1, y1 = float(pts[seg_idx + 1][0]), float(pts[seg_idx + 1][1])
            seg_len = math.hypot(x1 - x0, y1 - y0)
            if seg_len < 1e-6:
                continue
            inv_l2 = 1.0 / (seg_len * seg_len)
            for a in allies:
                ax, ay = float(a["x"]), float(a["y"])
                if point_seg_dist_sq(ax, ay, x0, y0, x1, y1) <= ar2:
                    t = ((ax - x0) * (x1 - x0) + (ay - y0) * (y1 - y0)) * inv_l2
                    t = 0.0 if t < 0.0 else (1.0 if t > 1.0 else t)
                    if stop_dist is None or acc_dist + seg_len * t <= stop_dist:
                        return True
            acc_dist += seg_len
        return False

    @staticmethod
    def _line_hits_ally(
        x0: float,
        y0: float,
        x1: float,
        y1: float,
        allies: list[dict[str, Any]] | None,
        ally_r: float,
    ) -> bool:
        """检查直线段 (x0,y0)->(x1,y1) 是否穿过任一队友（用于穿墙死光/直瞄遮挡/蛮牛冲锋校验）。"""
        if not allies:
            return False
        ar2 = ally_r * ally_r
        for a in allies:
            if point_seg_dist_sq(float(a["x"]), float(a["y"]), x0, y0, x1, y1) <= ar2:
                return True
        return False

    @staticmethod
    def _angle_hits_ally_first(
        maze: MazeMap,
        mx: float,
        my: float,
        angle_deg: float,
        enemies: list[dict[str, Any]],
        enemy_r: float,
        allies: list[dict[str, Any]] | None,
        ally_r: float,
        max_dist: float,
        max_bounces: int,
    ) -> bool:
        """从炮口沿 angle_deg 追踪弹道，检查是否会在命中任何敌人之前先误伤队友。"""
        if not allies:
            return False
        dx, dy = angle_to_vec(angle_deg)
        muzzle = 0.28125 * maze.scale
        sx = mx + dx * muzzle
        sy = my + dy * muzzle
        # 也检查贴脸炮口到起点之间是否正对队友
        if Master4399Bot._line_hits_ally(mx, my, sx, sy, allies, ally_r):
            return True
        pts = maze.trace_bounce_ray(sx, sy, dx, dy, max_dist, max_bounces=max_bounces)
        if len(pts) < 2:
            return False
        er2 = enemy_r * enemy_r
        ar2 = ally_r * ally_r
        acc_dist = 0.0
        for seg_idx in range(len(pts) - 1):
            x0, y0 = pts[seg_idx]
            x1, y1 = pts[seg_idx + 1]
            seg_len = math.hypot(x1 - x0, y1 - y0)
            if seg_len < 1e-6:
                continue
            inv_l2 = 1.0 / (seg_len * seg_len)
            best_ally_t: float | None = None
            for a in allies:
                ax, ay = float(a["x"]), float(a["y"])
                if point_seg_dist_sq(ax, ay, x0, y0, x1, y1) <= ar2:
                    t = ((ax - x0) * (x1 - x0) + (ay - y0) * (y1 - y0)) * inv_l2
                    t = 0.0 if t < 0.0 else (1.0 if t > 1.0 else t)
                    if best_ally_t is None or t < best_ally_t:
                        best_ally_t = t
            best_enemy_t: float | None = None
            for e in enemies:
                ex0, ey0 = float(e["x"]), float(e["y"])
                if point_seg_dist_sq(ex0, ey0, x0, y0, x1, y1) <= er2:
                    t = ((ex0 - x0) * (x1 - x0) + (ey0 - y0) * (y1 - y0)) * inv_l2
                    t = 0.0 if t < 0.0 else (1.0 if t > 1.0 else t)
                    if best_enemy_t is None or t < best_enemy_t:
                        best_enemy_t = t
            if best_ally_t is not None and (best_enemy_t is None or best_ally_t <= best_enemy_t):
                return True
            if best_enemy_t is not None:
                return False
            acc_dist += seg_len
        return False

    @staticmethod
    def _get_shield_info(me: dict[str, Any], obs: dict[str, Any], my_id: int) -> tuple[bool, float, int]:
        eq = me.get("equipment")
        if not isinstance(eq, dict):
            for item in obs.get("equipment") or []:
                if isinstance(item, dict) and int(item.get("owner", -1)) == my_id:
                    eq = item
                    break
        if not isinstance(eq, dict) or eq.get("kind") != "shield":
            return False, 0.0, 0
        radius = float(eq.get("radius", 0.0))
        if "impacts_left" in eq:
            impacts_left = max(0, int(eq["impacts_left"]))
        else:
            impacts_left = max(0, 2 - int(eq.get("impacts", 0)))
        active = impacts_left > 0 and radius > 16.0
        return active, radius, impacts_left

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
        shield_impacts: int,
        horizon: int = 20,
        shield_r: float = 0.0,
    ) -> tuple[
        list[list[tuple[float, float, float, float, float, float, float, float, float, float]]],
        list[tuple[float, float, float, float, float, float]],
        list[tuple[float, float, float, float]],
    ]:
        scale = maze.scale
        unit = scale * 0.02
        dynamic: list[list[tuple[float, float, float, float, float, float, float, float, float, float]]] = [
            [] for _ in range(horizon)
        ]
        static_lines: list[tuple[float, float, float, float, float, float]] = []
        static_circles: list[tuple[float, float, float, float]] = []

        # 持盾仍主动避弹保盾！纯 4399 护盾仅反弹普通弹（不挡遥控/追踪/加特林/破片/激光/死光/地雷）。
        bullet_w_scale = 0.80 if shield_impacts >= 2 else (0.92 if shield_impacts == 1 else 1.0)
        remote_w_scale = 1.0
        use_shield_rim = shield_impacts > 0
        eff_shield_r = (shield_r if shield_r > hull_r + 0.04 * scale else 0.68 * scale) if use_shield_rim else 0.0
        rim_rad = eff_shield_r + 2.0 * unit
        rim_w_scale = 0.38 if shield_impacts >= 2 else 0.48

        # 1. 普通子弹
        for b in obs.get("bullets") or []:
            bx, by = float(b["x"]), float(b["y"])
            vx, vy = float(b.get("vx", 0.0)), float(b.get("vy", 0.0))
            spd = math.hypot(vx, vy)
            if spd < 0.2:
                continue
            if math.hypot(bx - mx, by - my) > spd * horizon + 2.8 * scale:
                continue
            owner = int(b.get("owner", -1))
            b_weight_scale = 1.15 if owner == my_id else bullet_w_scale
            dx_me, dy_me = mx - bx, my - by
            leaving_me = (
                owner == my_id
                and (dx_me * dx_me + dy_me * dy_me) < (0.85 * scale) ** 2
                and (dx_me * vx + dy_me * vy) < 0.0
            )
            px, py, pvx, pvy = bx, by, vx, vy
            has_bounced = False
            rad = hull_r + 6.0 * unit
            own_rad = 0.238 * scale
            for t in range(horizon):
                nx, ny, pvx, pvy, bnc = maze.step_projectile(px, py, pvx, pvy, bounce=True)
                if bnc:
                    has_bounced = True
                cur_rad = own_rad if (leaving_me and not has_bounced and t < 4) else rad
                w = (1.0 - t * 0.028) * 145.0 * b_weight_scale
                min_x = (px if px < nx else nx) - cur_rad
                max_x = (nx if px < nx else px) + cur_rad
                min_y = (py if py < ny else ny) - cur_rad
                max_y = (ny if py < ny else py) + cur_rad
                dynamic[t].append((px, py, nx, ny, cur_rad, w, min_x, max_x, min_y, max_y))
                if use_shield_rim and rim_rad > cur_rad:
                    add_rim = (owner != my_id) or (
                        has_bounced or (not leaving_me and (mx - px) * pvx + (my - py) * pvy > 0.0)
                    )
                    if add_rim:
                        rim_w = (1.0 - t * 0.028) * 145.0 * rim_w_scale
                        rmin_x = (px if px < nx else nx) - rim_rad
                        rmax_x = (nx if px < nx else px) + rim_rad
                        rmin_y = (py if py < ny else ny) - rim_rad
                        rmax_y = (ny if py < ny else py) + rim_rad
                        dynamic[t].append((px, py, nx, ny, rim_rad, rim_w, rmin_x, rmax_x, rmin_y, rmax_y))
                px, py = nx, ny

        # 2. 特殊飞行物（frag / fragment / gatling / homing / remote）
        for p in obs.get("projectiles") or []:
            kind = str(p.get("kind", ""))
            # 停在墙里淡出的死破片无杀伤力，直接跳过
            if kind == "fragment" and not p.get("armed", True):
                continue
            px0, py0 = float(p["x"]), float(p["y"])
            vx, vy = float(p.get("vx", 0.0)), float(p.get("vy", 0.0))
            spd = math.hypot(vx, vy)
            owner = int(p.get("owner", -1))
            if kind == "remote" and owner == my_id:
                continue
            if spd < 0.15:
                continue
            # 破片不反弹：背向我方或偏离过远的破片 O(1) 剪枝，防止 40 破片爆发造成单帧超时！
            if kind == "fragment":
                dx_m, dy_m = mx - px0, my - py0
                if dx_m * vx + dy_m * vy < -0.25 * scale * spd:
                    continue
                perp = abs(dx_m * vy - dy_m * vx) / spd
                if perp > 1.5 * scale:
                    continue
            sim_h = 12 if kind == "fragment" else horizon
            max_reach = spd * sim_h + 2.8 * scale
            if math.hypot(px0 - mx, py0 - my) > max_reach:
                continue
            bounce = kind != "fragment"
            # 敌方破片母弹随时引爆；己方破片母弹若回弹或逼近也按高危躲避
            if kind == "frag" and owner != my_id:
                extra_r = 0.85 * scale
            elif kind == "gatling":
                extra_r = 6.5 * unit
            else:
                extra_r = 5.5 * unit
            rad = hull_r + extra_r
            w_scale = remote_w_scale if kind == "remote" else 1.0
            base_w = (
                195.0 if kind in ("homing", "remote")
                else (170.0 if kind == "frag" else (165.0 if kind == "gatling" else 145.0))
            )
            rim_eligible = False  # 纯 4399 护盾不反弹特殊弹药，仅普通弹触发外圈护盾碰撞
            dx_me, dy_me = mx - px0, my - py0
            leaving_me = (
                owner == my_id
                and kind in ("gatling", "frag", "homing")
                and (dx_me * dx_me + dy_me * dy_me) < (0.85 * scale) ** 2
                and (dx_me * vx + dy_me * vy) < 0.0
            )
            px, py, pvx, pvy = px0, py0, vx, vy
            has_bounced = False
            own_rad = 0.238 * scale
            homing_on_me = kind == "homing" and bool(p.get("locked")) and (
                p.get("target") is None or int(p.get("target", -1)) == my_id
            )
            for t in range(sim_h):
                if homing_on_me and t < 16:
                    ddx, ddy = mx - px, my - py
                    dd = math.hypot(ddx, ddy) + 1e-6
                    pvx = pvx + (ddx / dd) * 0.25 * unit
                    pvy = pvy + (ddy / dd) * 0.25 * unit
                    ps = math.hypot(pvx, pvy) + 1e-6
                    if ps > spd:
                        pvx = pvx / ps * spd
                        pvy = pvy / ps * spd
                nx, ny, pvx, pvy, bnc = maze.step_projectile(px, py, pvx, pvy, bounce=bounce)
                if bnc:
                    has_bounced = True
                if not bounce and bnc:
                    # 破片最后撞墙这段仍具杀伤力，记入后结束
                    w = (1.0 - t * 0.028) * base_w * w_scale
                    min_x = (px if px < nx else nx) - rad
                    max_x = (nx if px < nx else px) + rad
                    min_y = (py if py < ny else ny) - rad
                    max_y = (ny if py < ny else py) + rad
                    dynamic[t].append((px, py, nx, ny, rad, w, min_x, max_x, min_y, max_y))
                    break
                cur_rad = own_rad if (leaving_me and not has_bounced and t < 4) else rad
                w = (1.0 - t * 0.028) * base_w * w_scale
                min_x = (px if px < nx else nx) - cur_rad
                max_x = (nx if px < nx else px) + cur_rad
                min_y = (py if py < ny else ny) - cur_rad
                max_y = (ny if py < ny else py) + cur_rad
                dynamic[t].append((px, py, nx, ny, cur_rad, w, min_x, max_x, min_y, max_y))
                if rim_eligible and rim_rad > cur_rad:
                    add_rim = (owner != my_id) or (
                        has_bounced or (not leaving_me and (mx - px) * pvx + (my - py) * pvy > 0.0)
                    )
                    if add_rim:
                        rim_w = (1.0 - t * 0.028) * base_w * rim_w_scale
                        rmin_x = (px if px < nx else nx) - rim_rad
                        rmax_x = (nx if px < nx else px) + rim_rad
                        rmin_y = (py if py < ny else ny) - rim_rad
                        rmax_y = (ny if py < ny else py) + rim_rad
                        dynamic[t].append((px, py, nx, ny, rim_rad, rim_w, rmin_x, rmax_x, rmin_y, rmax_y))
                px, py = nx, ny

        # 3. 敌方激光瞄准线 & 激发光束（护盾不挡激光！）
        for a in obs.get("aimers") or []:
            if int(a.get("owner", -1)) == my_id:
                continue
            pts = a.get("points") or []
            for i in range(len(pts) - 1):
                static_lines.append((
                    float(pts[i][0]), float(pts[i][1]),
                    float(pts[i + 1][0]), float(pts[i + 1][1]),
                    hull_r + 12.0 * unit,
                    175.0,
                ))
        for beam in obs.get("lasers") or []:
            pts = beam.get("points") or []
            for i in range(len(pts) - 1):
                static_lines.append((
                    float(pts[i][0]), float(pts[i][1]),
                    float(pts[i + 1][0]), float(pts[i + 1][1]),
                    hull_r + 10.0 * unit,
                    340.0,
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

        # 5. 可见地雷 & 敌我记忆隐形地雷（护盾无法抵挡踩雷！）
        vis_mine_pts: list[tuple[float, float]] = []
        for m in obs.get("mines") or []:
            mx0, my0 = float(m["x"]), float(m["y"])
            vis_mine_pts.append((mx0, my0))
            trig_r = float(m.get("trigger_radius", 0.14 * scale))
            armed = bool(m.get("armed", False))
            cd = m.get("countdown")
            is_cd = bool(cd) if isinstance(cd, bool) else (cd is not None and int(cd) > 0)
            if is_cd:
                static_circles.append((mx0, my0, 1.50 * scale, 520.0))
            elif armed:
                static_circles.append((mx0, my0, trig_r + hull_r + 0.45 * scale, 480.0))
            else:
                static_circles.append((mx0, my0, trig_r + hull_r + 0.34 * scale, 260.0))

        dup_r2 = (0.30 * scale) ** 2
        cur_tick = int(obs.get("tick", 0))
        no_active_fire = (not static_lines) and (not any(dynamic))
        for pmx, pmy, pt, _owner in self.remembered_mines:
            if any((pmx - vx0) ** 2 + (pmy - vy0) ** 2 < dup_r2 for vx0, vy0 in vis_mine_pts):
                continue
            if self.stuck_ticks >= 20 and no_active_fire and (cur_tick - pt > 500):
                static_circles.append((pmx, pmy, hull_r + 0.30 * scale, 180.0))
            else:
                static_circles.append((pmx, pmy, hull_r + 0.48 * scale, 420.0))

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

    def _is_angle_safe_from_self_ricochet(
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
        shield_blocks: bool,
        min_perp_wall: float = 0.60,
        after_enemy_self_dist: float = 2.0,
        allies: list[dict[str, Any]] | None = None,
        ally_r: float = 0.0,
    ) -> bool:
        """严格校验按实际朝向 angle_deg 开火是否会近距离反弹误伤自己或误伤队友。"""
        dx, dy = angle_to_vec(angle_deg)
        scale = maze.scale
        muzzle = 0.28125 * scale
        sx = mx + dx * muzzle
        sy = my + dy * muzzle
        if maze.point_hits_wall(sx, sy, 2.0) or not maze.has_los(mx, my, sx, sy, 0.0):
            return False

        pts = maze.trace_bounce_ray(sx, sy, dx, dy, max_dist, max_bounces=max_bounces)
        if len(pts) < 2:
            return False

        # 第 0 段极短且直接垂直折返 -> 必自杀！
        x0, y0 = pts[0]
        x1, y1 = pts[1]
        seg0_len = math.hypot(x1 - x0, y1 - y0)
        if seg0_len < 0.14 * scale:
            return False
        if not shield_blocks and len(pts) >= 3 and seg0_len < min_perp_wall * scale:
            x2, y2 = pts[2]
            seg1_len = math.hypot(x2 - x1, y2 - y1)
            if seg1_len > 1e-6:
                dot_back = ((x1 - x0) * (x2 - x1) + (y1 - y0) * (y2 - y1)) / (seg0_len * seg1_len)
                if dot_back < -0.55:
                    return False

        if shield_blocks and not allies:
            return True

        acc_dist = 0.0
        er2 = (enemy_r * 0.92) ** 2
        sr_before2 = (self_r * 1.25) ** 2
        sr_after2 = (self_r * 1.15) ** 2
        enemy_hit_dist: float | None = None

        for seg_idx in range(len(pts) - 1):
            ax, ay = pts[seg_idx]
            bx, by = pts[seg_idx + 1]
            seg_len = math.hypot(bx - ax, by - ay)
            if seg_len < 1e-6:
                continue

            if enemy_hit_dist is None and point_seg_dist_sq(ex, ey, ax, ay, bx, by) <= er2:
                ht = ((ex - ax) * (bx - ax) + (ey - ay) * (by - ay)) / (seg_len * seg_len)
                ht = max(0.0, min(1.0, ht))
                enemy_hit_dist = acc_dist + seg_len * ht

            if not shield_blocks and seg_idx >= 1:
                d_self2 = point_seg_dist_sq(mx, my, ax, ay, bx, by)
                if d_self2 <= sr_before2:
                    st = ((mx - ax) * (bx - ax) + (my - ay) * (by - ay)) / (seg_len * seg_len)
                    st = max(0.0, min(1.0, st))
                    self_dist = acc_dist + seg_len * st
                    # 敌方未先被命中，或即使穿透/敌方闪开后短距离折返击中自己 -> 严禁开火！
                    if enemy_hit_dist is None or self_dist <= enemy_hit_dist + 0.15 * scale:
                        if self_dist < 4.5 * scale:
                            return False
                    elif d_self2 <= sr_after2 and self_dist < after_enemy_self_dist * scale:
                        return False

            acc_dist += seg_len

        if allies and ally_r > 0.0:
            stop_d = enemy_hit_dist if enemy_hit_dist is not None else min(max_dist, 4.5 * scale)
            if self._ray_hits_ally_first(pts, allies, ally_r, stop_dist=stop_d):
                return False
        return True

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
        shield_blocks: bool,
        after_enemy_self_dist: float = 1.9,
        allies: list[dict[str, Any]] | None = None,
        ally_r: float = 0.0,
    ) -> tuple[bool, float]:
        """检查从炮口沿 angle_deg 发射的弹道是否安全命中敌人且不误伤队友，返回 (命中, 飞行距离)。"""
        dx, dy = angle_to_vec(angle_deg)
        scale = maze.scale
        muzzle = 0.28125 * scale
        sx = mx + dx * muzzle
        sy = my + dy * muzzle
        if maze.point_hits_wall(sx, sy, 2.0) or not maze.has_los(mx, my, sx, sy, 0.0):
            return False, 1e9

        pts = maze.trace_bounce_ray(sx, sy, dx, dy, max_dist, max_bounces=max(max_bounces, 3))
        if len(pts) < 2:
            return False, 1e9

        seg0_len = math.hypot(pts[1][0] - pts[0][0], pts[1][1] - pts[0][1])
        if seg0_len < 0.14 * scale:
            return False, 1e9
        if not shield_blocks and len(pts) >= 3 and seg0_len < 0.52 * scale:
            seg1_len = math.hypot(pts[2][0] - pts[1][0], pts[2][1] - pts[1][1])
            if seg1_len > 1e-6:
                dot_back = (
                    (pts[1][0] - pts[0][0]) * (pts[2][0] - pts[1][0])
                    + (pts[1][1] - pts[0][1]) * (pts[2][1] - pts[1][1])
                ) / (seg0_len * seg1_len)
                if dot_back < -0.55:
                    return False, 1e9

        acc_dist = 0.0
        er2 = enemy_r * enemy_r
        sr2 = (self_r * 1.22) ** 2
        hit_enemy_dist: float | None = None

        for seg_idx in range(len(pts) - 1):
            x0, y0 = pts[seg_idx]
            x1, y1 = pts[seg_idx + 1]
            seg_len = math.hypot(x1 - x0, y1 - y0)
            if seg_len < 1e-6:
                continue

            hit_self_dist: float | None = None
            if seg_idx >= 1 and not shield_blocks:
                if point_seg_dist_sq(mx, my, x0, y0, x1, y1) <= sr2:
                    hit_self_t = ((mx - x0) * (x1 - x0) + (my - y0) * (y1 - y0)) / (seg_len * seg_len)
                    hit_self_t = max(0.0, min(1.0, hit_self_t))
                    hit_self_dist = acc_dist + seg_len * hit_self_t

            if hit_enemy_dist is None and seg_idx <= max_bounces:
                if point_seg_dist_sq(ex, ey, x0, y0, x1, y1) <= er2:
                    hit_enemy_t = ((ex - x0) * (x1 - x0) + (ey - y0) * (y1 - y0)) / (seg_len * seg_len)
                    hit_enemy_t = max(0.0, min(1.0, hit_enemy_t))
                    cand_d = acc_dist + seg_len * hit_enemy_t
                    if hit_self_dist is not None and hit_self_dist <= cand_d:
                        return False, 1e9
                    hit_enemy_dist = cand_d

            if hit_self_dist is not None:
                if hit_enemy_dist is None and hit_self_dist < 4.5 * scale:
                    return False, 1e9
                if hit_enemy_dist is not None and hit_self_dist < after_enemy_self_dist * scale:
                    return False, 1e9

            acc_dist += seg_len

        if hit_enemy_dist is not None:
            if allies and ally_r > 0.0:
                if self._line_hits_ally(mx, my, sx, sy, allies, ally_r) or self._ray_hits_ally_first(
                    pts, allies, ally_r, stop_dist=hit_enemy_dist
                ):
                    return False, 1e9
            return True, hit_enemy_dist
        return False, 1e9

    def _sim_homing_50(
        self,
        maze: MazeMap,
        mx: float,
        my: float,
        angle_deg: float,
        self_r: float,
        allies: list[dict[str, Any]] | None = None,
        ally_r: float = 0.0,
    ) -> tuple[float, float, int] | None:
        """精确推演追踪导弹 50 帧盲飞弹道，返回唤醒点 (wx, wy, cell_idx)；若盲飞期自伤或撞队友返回 None。"""
        dx, dy = angle_to_vec(angle_deg)
        scale = maze.scale
        unit = scale * 0.02
        muzzle = 0.28125 * scale
        px = mx + dx * muzzle
        py = my + dy * muzzle
        if maze.point_hits_wall(px, py, 2.0) or not maze.has_los(mx, my, px, py, 0.0):
            return None
        if allies and ally_r > 0.0 and self._line_hits_ally(mx, my, px, py, allies, ally_r):
            return None
        spd = 4.5 * unit
        vx, vy = dx * spd, dy * spd
        sr2 = (self_r * 1.35) ** 2
        ar2 = ally_r * ally_r
        bounced = False
        for t in range(50):
            nx, ny, vx, vy, bnc = maze.step_projectile(px, py, vx, vy, bounce=True)
            if bnc:
                bounced = True
            if (t >= 2 or bounced) and point_seg_dist_sq(mx, my, px, py, nx, ny) <= sr2:
                return None
            if allies and ally_r > 0.0:
                for a in allies:
                    if point_seg_dist_sq(float(a["x"]), float(a["y"]), px, py, nx, ny) <= ar2:
                        return None
            px, py = nx, ny
        return px, py, maze.cell_idx(px, py)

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
        after_enemy_self_dist: float = 1.9,
        allies: list[dict[str, Any]] | None = None,
        ally_r: float = 0.0,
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
                maze, mx, my, cand, ex, ey, enemy_r, self_r, max_dist, max_bounces,
                has_shield, after_enemy_self_dist=after_enemy_self_dist,
                allies=allies, ally_r=ally_r,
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

    @staticmethod
    def _pick_homing_escape_cell(
        maze: MazeMap,
        my_cell: int,
        hx: float,
        hy: float,
        avoid_cells: set[int] | None = None,
    ) -> tuple[float, float] | None:
        """按迷宫 BFS 距离与连通度选择甩开追踪导弹的最优逃逸邻格（绝不钻死胡同！）。"""
        h_cell = maze.cell_idx(hx, hy)
        h_dist, _ = maze.bfs_to(h_cell)
        best_pt: tuple[float, float] | None = None
        best_sc = -1e18
        avoid = avoid_cells or set()
        for nb in maze.adj[my_cell]:
            if nb in avoid:
                continue
            d1 = h_dist[nb]
            if d1 < 0:
                continue
            d2 = max(
                (h_dist[n2] for n2 in maze.adj[nb] if n2 != my_cell and n2 not in avoid),
                default=d1 - 1,
            )
            deg = len(maze.adj[nb])
            deadend_pen = -5.5 if deg <= 1 else (0.7 if deg >= 3 else 0.0)
            ncx, ncy = maze.cell_center(nb)
            corner_bonus = 1.6 if not maze.has_los(hx, hy, ncx, ncy, pad=0.0) else 0.0
            sc = d1 * 2.4 + d2 * 1.6 + corner_bonus + deadend_pen
            if sc > best_sc:
                best_sc = sc
                best_pt = (ncx, ncy)
        return best_pt

    # ------------------------ 导航路径规划（BFS + 视线拉直） ------------------------

    def _choose_nav_waypoint(
        self,
        maze: MazeMap,
        sx: float,
        sy: float,
        gx: float,
        gy: float,
        pad: float,
        avoid_cells: set[int] | None = None,
    ) -> tuple[float, float, int]:
        """通过 BFS 找最短路（可选绕开已知地雷格），并用带边距的视线拉直选出最远直达航点。"""
        s_idx = maze.cell_idx(sx, sy)
        g_idx = maze.cell_idx(gx, gy)
        if s_idx == g_idx:
            return gx, gy, 0

        if avoid_cells:
            dist, nxt = maze.bfs_to_avoiding(g_idx, avoid_cells)
            if dist[s_idx] < 0:
                dist, nxt = maze.bfs_to(g_idx)
        else:
            dist, nxt = maze.bfs_to(g_idx)
        cell_dist = dist[s_idx]
        if cell_dist < 0:
            return gx, gy, 999

        if not avoid_cells and maze.has_los(sx, sy, gx, gy, pad=pad):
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
                if not avoid_cells or all(c not in avoid_cells for c in chain[: chain.index(idx) + 1]):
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
        allies: list[dict[str, Any]] | None = None,
    ) -> dict[str, Any]:
        scale = maze.scale
        mx, my = float(me["x"]), float(me["y"])
        rx, ry = float(rc["x"]), float(rc["y"])
        rang = float(rc.get("angle", 0.0))
        rvx, rvy = float(rc.get("vx", 0.0)), float(rc.get("vy", 0.0))
        ex, ey = float(enemy["x"]), float(enemy["y"])

        # 1. 紧急取消判定：本体面临未来 10 帧内的致命危险，或导弹回旋逼近本体/队友
        imminent_self_danger = False
        for t in range(11):
            if self._eval_pose_danger(mx, my, t, dynamic, static_lines, static_circles) > 95.0:
                imminent_self_danger = True
                break
        rc_dist_me = math.hypot(rx - mx, ry - my)
        rc_heading_me = ((mx - rx) * rvx + (my - ry) * rvy) > 0.0
        rc_self_crash = rc_dist_me < 0.72 * scale and rc_heading_me

        if imminent_self_danger or rc_self_crash:
            cancel_pulse = not self.prev_fire
            return self._commit(False, False, False, False, cancel_pulse, "遥控紧急取消避险!")

        if allies:
            for a in allies:
                ax, ay = float(a["x"]), float(a["y"])
                d_ra = math.hypot(rx - ax, ry - ay)
                heading_ally = ((ax - rx) * rvx + (ay - ry) * rvy) > 0.0
                if d_ra < 0.45 * scale or (d_ra < 0.74 * scale and heading_ally):
                    cancel_pulse = not self.prev_fire
                    return self._commit(False, False, False, False, cancel_pulse, "避让队友火力")

        # 2. 以导弹坐标为起点的迷宫 BFS 追踪敌方坦克（2v2 绕开队友所在格与身体）
        rc_avoid: set[int] | None = None
        if allies:
            rc_c = maze.cell_idx(rx, ry)
            en_c = maze.cell_idx(ex, ey)
            rc_avoid = set()
            for a in allies:
                ac = maze.cell_idx(float(a["x"]), float(a["y"]))
                if ac != rc_c and ac != en_c:
                    rc_avoid.add(ac)
        wp_x, wp_y, _ = self._choose_nav_waypoint(
            maze, rx, ry, ex, ey, pad=max(5.0, maze.wall_half + 0.14 * scale), avoid_cells=rc_avoid
        )
        # 若直飞航点线段擦过队友，侧偏绕开队友
        if allies:
            ally_rc_r = hull_r * 1.30
            for a in allies:
                ax, ay = float(a["x"]), float(a["y"])
                if point_seg_dist(ax, ay, rx, ry, wp_x, wp_y) < ally_rc_r:
                    vx_w, vy_w = wp_x - rx, wp_y - ry
                    wl = math.hypot(vx_w, vy_w) + 1e-6
                    nx_p, ny_p = -vy_w / wl, vx_w / wl
                    side = 1.0 if ((ax - rx) * nx_p + (ay - ry) * ny_p) < 0.0 else -1.0
                    cand_x = ax + side * nx_p * (ally_rc_r + 0.25 * scale)
                    cand_y = ay + side * ny_p * (ally_rc_r + 0.25 * scale)
                    if not maze.point_hits_wall(cand_x, cand_y, 6.0):
                        wp_x, wp_y = cand_x, cand_y
                    elif math.hypot(rx - ax, ry - ay) < 0.90 * scale:
                        cancel_pulse = not self.prev_fire
                        return self._commit(False, False, False, False, cancel_pulse, "避让队友火力")
                    break
        # 结合当前速度方向略微补偿转向惯性（遥控导弹每帧转向 15°）
        desired_ang = vec_to_angle(wp_x - rx, wp_y - ry)
        diff = angle_diff(rang, desired_ang)
        left = diff < -5.5
        right = diff > 5.5
        return self._commit(False, False, left, right, False, "遥控穿迷宫追踪")

    # ------------------------ 9 动作平滑避险与移动规划 ------------------------

    @staticmethod
    def _own_ahead_fwd_penalty(
        obs: dict[str, Any],
        my_id: int,
        mx: float,
        my: float,
        mang: float,
        scale: float,
        shield_protects_bullet: bool,
    ) -> float:
        fx, fy = angle_to_vec(mang)
        max_pen = 0.0
        if not shield_protects_bullet:
            for b in obs.get("bullets") or []:
                if int(b.get("owner", -1)) != my_id:
                    continue
                rx = float(b["x"]) - mx
                ry = float(b["y"]) - my
                fwd_d = rx * fx + ry * fy
                if 0.0 < fwd_d < 0.44 * scale:
                    side_d = abs(rx * (-fy) + ry * fx)
                    if side_d < 0.26 * scale:
                        vx, vy = float(b.get("vx", 0.0)), float(b.get("vy", 0.0))
                        if vx * fx + vy * fy > 0.0:
                            if 160.0 > max_pen:
                                max_pen = 160.0
        for p in obs.get("projectiles") or []:
            if int(p.get("owner", -1)) != my_id:
                continue
            kind = str(p.get("kind", ""))
            if kind not in ("frag", "gatling", "homing"):
                continue
            rx = float(p["x"]) - mx
            ry = float(p["y"]) - my
            fwd_d = rx * fx + ry * fy
            clear_d = 0.48 * scale if kind == "homing" else 0.44 * scale
            if 0.0 < fwd_d < clear_d:
                side_d = abs(rx * (-fy) + ry * fx)
                if side_d < 0.26 * scale:
                    vx, vy = float(p.get("vx", 0.0)), float(p.get("vy", 0.0))
                    if vx * fx + vy * fy > 0.0:
                        if 175.0 > max_pen:
                            max_pen = 175.0
        return max_pen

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
        dynamic: list[list[tuple[float, float, float, float, float, float, float, float, float, float]]],
        static_lines: list[tuple[float, float, float, float, float, float]],
        static_circles: list[tuple[float, float, float, float]],
        hull_r: float,
        prefer_reverse_aim: bool = False,
        allies: list[dict[str, Any]] | None = None,
        own_ahead_pen: float = 0.0,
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

        # 检查是否发生卡墙或原地/短距振荡（仅在无弹幕威胁时累计，避免把正常闪避弹幕误判为卡墙！）
        holding_for_aim = (prefer_stand_aim or prefer_reverse_aim) and (aim_angle is not None)
        if holding_for_aim:
            self.aim_hold_ticks += 1
        else:
            self.aim_hold_ticks = 0
        self.pos_history.append((mx, my))
        step_d = (
            math.hypot(mx - self.prev_my_pos[0], my - self.prev_my_pos[1])
            if self.prev_my_pos is not None
            else 999.0
        )
        osc_stalled = False
        net_d = 999.0
        if len(self.pos_history) >= 14:
            ox, oy = self.pos_history[0]
            net_d = math.hypot(mx - ox, my - oy)
            span_d = max(math.hypot(px - mx, py - my) for px, py in self.pos_history)
            if span_d < 0.28 * scale and net_d < 0.20 * scale:
                osc_stalled = True
        if now_danger >= 18.0:
            self.stuck_ticks = max(0, self.stuck_ticks - 1)
        elif step_d < 0.35 * unit or osc_stalled:
            if (not holding_for_aim) or self.aim_hold_ticks >= 18 or self.no_combat_ticks >= 45:
                self.stuck_ticks += 1
        elif net_d >= 0.45 * scale or step_d >= 1.5 * unit:
            self.stuck_ticks = 0
        else:
            self.stuck_ticks = max(0, self.stuck_ticks - 2)
        self.prev_my_pos = (mx, my)

        if self.stuck_ticks >= 14 and now_danger < 18.0:
            holding_for_aim = False
            prefer_stand_aim = False
            prefer_reverse_aim = False

        best_move = (0, 0)
        best_cost = 1e18
        # 正常走廊保持 hull_r*0.88 车头防刮角；一旦贴壁滑入 (< 38.7*tank_scale)，立刻切为严格小于半宽的 28.5*tank_scale + 回格心零罚，彻底杜绝贴墙瘫痪！
        norm_wall_pad = hull_r * 0.88
        tight_wall_pad = hull_r * (28.5 / 44.0)
        hard_wall_pad = hull_r * (12.0 / 44.0)
        start_in_wall = maze.point_hits_wall(mx, my, norm_wall_pad)
        ccx, ccy = maze.cell_center(maze.cell_idx(mx, my))
        n_dyn = len(dynamic)
        extra_ticks = (8, 11, 14, 18, 22) if n_dyn > 20 else (8, 12, 16)
        unstuck_active = (self.stuck_ticks >= 14) and (not holding_for_aim) and (now_danger < 18.0)
        hard_unstuck = (self.stuck_ticks >= 22) and unstuck_active and (now_danger < 12.0)
        nav_diff_now = angle_diff(mang, nav_ang)
        want_turn_nav = 1 if nav_diff_now >= 0.0 else -1
        unstuck_pair: tuple[int, int] | None = None
        if hard_unstuck:
            u_phase = ((self.stuck_ticks - 22) // 8) % 4
            if u_phase == 0:
                unstuck_pair = (1, want_turn_nav)
            elif u_phase == 1:
                unstuck_pair = (-1, want_turn_nav)
            elif u_phase == 2:
                unstuck_pair = (1, -want_turn_nav)
            else:
                unstuck_pair = (-1, -want_turn_nav)
        bump_pen = 6.0 if hard_unstuck else 22.0

        for mv, tr in CANDIDATE_MOVES:
            sx, sy, sang = mx, my, mang
            ang1 = (mang + tr * turn_spd) % 360.0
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
                    if start_in_wall:
                        moving_to_center = (
                            (nx - ccx) * (nx - ccx) + (ny - ccy) * (ny - ccy)
                            < (sx - ccx) * (sx - ccx) + (sy - ccy) * (sy - ccy)
                        )
                        if moving_to_center:
                            hits_wall = maze.point_hits_wall(nx, ny, hard_wall_pad)
                        elif self.stuck_ticks >= 4:
                            hits_wall = maze.point_hits_wall(nx, ny, tight_wall_pad)
                        else:
                            hits_wall = maze.point_hits_wall(nx, ny, norm_wall_pad)
                    else:
                        hits_wall = maze.point_hits_wall(nx, ny, norm_wall_pad)
                    if hits_wall:
                        bumped = True
                        cost += bump_pen
                    else:
                        sx, sy = nx, ny
                if has_any_threat:
                    d_t = self._eval_pose_danger(sx, sy, t - 1, dynamic, static_lines, static_circles)
                    cost += d_t * (1.30 if t <= 3 else 0.80)

            if own_ahead_pen > 0.0 and mv > 0:
                cost += own_ahead_pen

            # 延长检查（假设停驻在终点）防止刚走出一步又撞上弹幕
            if has_any_threat:
                for t in extra_ticks:
                    if t < n_dyn:
                        cost += self._eval_pose_danger(sx, sy, t, dynamic, static_lines, static_circles) * 0.48

            # 贴墙微罚：鼓励沿走廊中心丝滑通行（起点已在墙边时仅惩罚远离格心）
            if maze.point_hits_wall(sx, sy, hull_r * 1.12):
                if not start_in_wall or (
                    (sx - ccx) * (sx - ccx) + (sy - ccy) * (sy - ccy)
                    >= (mx - ccx) * (mx - ccx) + (my - ccy) * (my - ccy)
                ):
                    cost += 6.0

            # 2v2 协同间距微调（FFA 时 allies 为空零开销）：避免与队友挤在同一格互相卡位
            if allies and now_danger < 45.0:
                min_space = 0.92 * scale
                for a in allies:
                    d_a = math.hypot(sx - float(a["x"]), sy - float(a["y"]))
                    if d_a < min_space:
                        cost += (min_space - d_a) * 0.45

            # 目标推进与瞄准收益（核心修正：瞄准角使用 1-tick 转向后朝向 ang1，彻底消除 30° 过冲锁死！）
            if (prefer_stand_aim or prefer_reverse_aim) and aim_angle is not None:
                ang_err = abs(angle_diff(ang1, aim_angle))
                cost += ang_err * 1.65
                if prefer_reverse_aim:
                    # 边保持炮口锁定敌方，边倒车撤离回弹通道（用于加特林安全扫射）
                    if mv == -1 and not bumped:
                        cost -= 5.5
                    elif mv == 1:
                        cost += 6.0
                elif mv != 0:
                    cost += 3.2
            else:
                end_dist = math.hypot(nav_x - sx, nav_y - sy)
                # 距离缩短奖励
                cost += (end_dist - nav_dist) * 1.55
                # 朝向航点（1-tick 朝向对齐，允许近距离顺滑倒车）
                diff_fwd = abs(angle_diff(ang1, nav_ang))
                diff_bwd = abs(angle_diff((ang1 + 180.0) % 360.0, nav_ang))
                if nav_dist < 1.15 * scale and diff_bwd + 18.0 < diff_fwd and not bumped:
                    cost += diff_bwd * 0.25
                else:
                    cost += diff_fwd * 0.34
                    if mv < 0 and now_danger < 20.0:
                        cost += 4.5  # 非避险时偏好更快的前进档
                if aim_angle is not None:
                    cost += abs(angle_diff(ang1, aim_angle)) * 0.36

            # 防卡墙/死角/振荡脱困系统（严格让位于弹幕避险）
            if self.stuck_ticks > 10 and (not holding_for_aim) and now_danger < 18.0 and mv != 0 and not bumped:
                cost -= 8.0
            if unstuck_active:
                if mv == 0 and tr == 0:
                    cost += 36.0
                if mv == 0 and tr != 0 and self.prev_action[0] == 0 and tr == -self.prev_action[1]:
                    cost += 35.0
                if abs(nav_diff_now) > 15.0 and mv == 0 and tr == want_turn_nav:
                    cost -= 14.0
                if unstuck_pair is not None and (mv, tr) == unstuck_pair and not bumped:
                    cost -= 28.0
                elif unstuck_pair is not None and (mv, tr) == unstuck_pair:
                    cost -= 10.0

            # 滞回防抖奖励（精准瞄准期缩小滞回，防止卡在 6° 误差拒不微调！）
            if (mv, tr) == self.prev_action:
                cost -= 0.45 if (prefer_stand_aim and aim_angle is not None) else 1.8
            elif tr == 0 and aim_angle is not None and abs(angle_diff(mang, aim_angle)) < 4.5:
                cost -= 1.2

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
        ally_hit_r = hull_r * 1.18

        weapon = str(me.get("weapon", "bullet"))
        has_shield, shield_r, shield_impacts = self._get_shield_info(me, obs, my_id)
        shield_blocks_bullet = has_shield and shield_impacts >= 2
        toro_phase = self._get_el_toro_phase(me, obs, my_id)

        self._sync_remembered_mines(obs, tick, scale)

        my_team = me.get("team")
        tanks = obs.get("tanks") or []
        allies = (
            [
                t for t in tanks
                if t.get("alive") and int(t.get("id", -1)) != my_id and t.get("team") == my_team
            ]
            if my_team is not None
            else []
        )
        enemies = [
            t for t in tanks
            if t.get("alive")
            and int(t.get("id", -1)) != my_id
            and (my_team is None or t.get("team") != my_team)
        ]
        if not enemies:
            # 4 秒胜利结算倒计时：绝不原地发呆！26 帧前瞻主动逃离弹幕与追踪导弹确保活到结算！
            dynamic, static_lines, static_circles = self._build_threats(
                obs, maze, my_id, mx, my, hull_r, 0, horizon=26
            )
            my_c = maze.cell_idx(mx, my)
            # 若结算期仍有追踪导弹追击，优先按迷宫 BFS 绕角风筝！
            aftermath_homing = None
            for p in obs.get("projectiles") or []:
                if p.get("kind") == "homing" and bool(p.get("locked")):
                    aftermath_homing = p
                    break
            if aftermath_homing is not None:
                esc = self._pick_homing_escape_cell(
                    maze, my_c, float(aftermath_homing["x"]), float(aftermath_homing["y"])
                )
                best_cx, best_cy = esc if esc is not None else maze.cell_center(my_c)
            else:
                # 评估当前格及 1~2 跳邻格：优先选路口（deg>=2/3）并严禁钻死胡同（deg==1）防弹幕封杀！
                cand_set = {my_c}
                for nb in maze.adj[my_c]:
                    cand_set.add(nb)
                    for nb2 in maze.adj[nb]:
                        cand_set.add(nb2)
                best_cx, best_cy = maze.cell_center(my_c)
                best_c_score = 1e18
                has_live_frags = any(
                    p.get("kind") == "fragment" and p.get("armed", True)
                    for p in (obs.get("projectiles") or [])
                )
                for c_idx in cand_set:
                    ccx, ccy = maze.cell_center(c_idx)
                    cd = 0.0
                    for t_chk in (0, 2, 4, 8, 12, 16, 20, 24):
                        cd += self._eval_pose_danger(ccx, ccy, t_chk, dynamic, static_lines, static_circles)
                    deg = len(maze.adj[c_idx])
                    if has_live_frags and cd < 1.0:
                        deg_pen = 0.0
                    else:
                        deg_pen = 140.0 if deg <= 1 else (-28.0 if deg >= 3 else 0.0)
                    dist_pen = math.hypot(ccx - mx, ccy - my) * 0.08
                    sc = cd + deg_pen + dist_pen
                    if sc < best_c_score:
                        best_c_score = sc
                        best_cx, best_cy = ccx, ccy
                # 若最优格是 2 跳远，通过 BFS 导航到其第一步航点
                if best_cx != mx or best_cy != my:
                    best_cx, best_cy, _ = self._choose_nav_waypoint(
                        maze, mx, my, best_cx, best_cy, pad=hull_r * 0.90
                    )
            own_ahead_pen = self._own_ahead_fwd_penalty(obs, my_id, mx, my, mang, scale, False)
            fwd, bwd, left, right, _ = self._select_best_motion(
                maze, mx, my, mang, best_cx, best_cy, None, False, dynamic, static_lines, static_circles, hull_r,
                allies=allies, own_ahead_pen=own_ahead_pen,
            )
            return self._commit(fwd, bwd, left, right, False, "胜利倒计时避弹保命!")

        unshielded_allies = (
            [a for a in allies if not self._tank_has_shield(a, obs)] if allies else []
        )

        self._update_enemy_velocities(enemies)

        # 构建 20 帧多威胁场
        dynamic, static_lines, static_circles = self._build_threats(
            obs, maze, my_id, mx, my, hull_r, shield_impacts, horizon=20, shield_r=shield_r
        )

        # 选择最优目标敌人（FFA 纯选最近；2v2 略优先不被队友遮挡射线的敌人形成交叉火力）
        my_cell = maze.cell_idx(mx, my)
        best_enemy = enemies[0]
        best_enemy_score = 1e18
        for e in enemies:
            e_x0, e_y0 = float(e["x"]), float(e["y"])
            ed = math.hypot(e_x0 - mx, e_y0 - my)
            sc = ed
            if allies and len(enemies) > 1:
                if self._line_hits_ally(mx, my, e_x0, e_y0, allies, ally_hit_r):
                    sc += 1.2 * scale
            if sc < best_enemy_score:
                best_enemy_score = sc
                best_enemy = e
        ex, ey = float(best_enemy["x"]), float(best_enemy["y"])
        eid = int(best_enemy.get("id", -1))
        evx, evy = self.enemy_vel.get(eid, (0.0, 0.0))
        dist_enemy = math.hypot(ex - mx, ey - my)
        ang_to_enemy = vec_to_angle(ex - mx, ey - my)
        direct_los = maze.has_los(mx, my, ex, ey, pad=0.0)
        ally_blocks_direct = bool(
            allies and direct_los and self._line_hits_ally(mx, my, ex, ey, allies, ally_hit_r)
        )

        # ============ 最高优先级：遥控导弹飞行中（车体已锁） ============
        rc = self._get_my_rc(me, obs, my_id)
        if rc is not None:
            return self._control_rc_missile(
                obs, maze, me, rc, best_enemy, dynamic, static_lines, static_circles, hull_r, shield_blocks_bullet,
                allies=allies,
            )

        # ============ 锁车演出期（死光/蛮牛冲锋/激光激发） ============
        my_dr = self._get_my_death_ray(me, obs, my_id)
        if my_dr is not None:
            return self._commit(False, False, False, False, False, "死光穿墙打击中")
        if toro_phase in ("charge", "charging", "run", "running"):
            return self._commit(False, False, False, False, False, "蛮牛蓄力冲撞!")
        if bool(me.get("control_locked", False)):
            return self._commit(False, False, False, False, False, "激光激发锁定")

        # 记忆地雷避让格集合（供导航绕路，不封锁当前脚下格；卡住时忽略 20s 以上陈旧记忆雷）
        avoid_mine_cells: set[int] = set()
        for pmx, pmy, pt, _ow in self.remembered_mines:
            if self.stuck_ticks >= 20 and (tick - pt > 500):
                continue
            if math.hypot(mx - pmx, my - pmy) > 0.55 * scale:
                c_idx = maze.cell_idx(pmx, pmy)
                if c_idx != my_cell:
                    avoid_mine_cells.add(c_idx)

        # ============ 导航目标决策：超时主动破局 > 性格站位 > 道具箱优先 > 追击敌人 ============
        aggressive_hunt = self.no_combat_ticks >= int(self.cfg["aggro_ticks"])
        nav_goal_x, nav_goal_y = ex, ey
        if aggressive_hunt:
            thought = "主动破局压进!"
        elif self.persona == "sniper":
            nav_goal_x, nav_goal_y, is_kiting = self._pick_sniper_vantage(
                maze, mx, my, ex, ey, has_shield
            )
            thought = "拉扯控距中" if is_kiting else (self.cfg["shield_nav"] if has_shield else self.cfg["default_nav"])
        elif self.persona == "trapper":
            mines_left = int(me.get("mines_left", me.get("ammo", 0)))
            nav_goal_x, nav_goal_y, thought = self._pick_trapper_tactical_goal(
                maze, my_id, mx, my, ex, ey, weapon, mines_left, has_shield
            )
        else:
            thought = self.cfg["shield_nav"] if has_shield else self.cfg["default_nav"]
        chasing_crate = False

        # 检测追踪导弹态势（被追击 / 己方盲飞中 / 己方已锁敌）
        chasing_homing: dict[str, object] | None = None
        my_blind_homing: dict[str, object] | None = None
        my_locked_homing: dict[str, object] | None = None
        for p in obs.get("projectiles") or []:
            if p.get("kind") == "homing":
                locked = bool(p.get("locked"))
                tgt = p.get("target")
                if locked and (tgt is None or int(tgt) == my_id):
                    chasing_homing = p
                elif int(p.get("owner", -1)) == my_id:
                    if locked:
                        my_locked_homing = p
                    else:
                        my_blind_homing = p

        live_b_now = int(me.get("live_bullets", 0))
        max_b_now = int(me.get("max_bullets", 5))
        mag_empty = (weapon == "bullet") and (live_b_now >= max_b_now) and (toro_phase is None)

        can_pick_any_crate = (weapon == "bullet" and toro_phase is None) or (not has_shield and toro_phase is None)
        if can_pick_any_crate and chasing_homing is None and (not aggressive_hunt or mag_empty):
            landed_crates = [c for c in (obs.get("crates") or []) if c.get("landed")]
            if landed_crates:
                best_c_score = -1e9
                best_c = None
                for c in landed_crates:
                    c_weap = c.get("weapon")
                    c_equip = c.get("equip")
                    if c_weap:
                        if weapon != "bullet" or toro_phase is not None:
                            continue
                    elif c_equip == "shield":
                        if has_shield or toro_phase is not None:
                            continue
                    elif c_equip == "el_toro":
                        if weapon != "bullet" or has_shield or toro_phase is not None:
                            continue
                    else:
                        continue
                    cx, cy = float(c["x"]), float(c["y"])
                    cw = c_weap or c_equip or ""
                    val = CRATE_VALUE.get(str(cw), 70.0) + float(self.cfg["crate_bonus"].get(str(cw), 0.0))
                    cd = math.hypot(cx - mx, cy - my)
                    sc = val - (cd / scale) * float(self.cfg["crate_dist_penalty"])
                    max_cd = 4.5 * scale if mag_empty else (dist_enemy + 2.6 * scale)
                    if sc > best_c_score and cd < max_cd:
                        best_c_score = sc
                        best_c = (cx, cy)
                if best_c is not None and (mag_empty or not (direct_los and dist_enemy < 1.7 * scale)):
                    nav_goal_x, nav_goal_y = best_c
                    chasing_crate = True
                    thought = "抢占道具箱"

        wp_x, wp_y, bfs_steps = self._choose_nav_waypoint(
            maze, mx, my, nav_goal_x, nav_goal_y, pad=hull_r * 0.90, avoid_cells=avoid_mine_cells
        )

        # 2v2 队友遮挡直视线时主动侧移拉出交叉火力枪线（避免排队卡死）
        if ally_blocks_direct and not chasing_crate and weapon != "mine":
            best_flank: tuple[float, float] | None = None
            best_flank_sc = -1e18
            for nb in maze.adj[my_cell]:
                if nb in avoid_mine_cells:
                    continue
                ncx, ncy = maze.cell_center(nb)
                clear_los = (
                    maze.has_los(ncx, ncy, ex, ey, pad=0.0)
                    and not self._line_hits_ally(ncx, ncy, ex, ey, allies, ally_hit_r)
                )
                d_ally = min(math.hypot(ncx - float(a["x"]), ncy - float(a["y"])) for a in allies)
                d_en = math.hypot(ncx - ex, ncy - ey)
                sc = (2.2 * scale if clear_los else 0.0) + min(d_ally, 2.0 * scale) * 0.8 - d_en * 0.25
                if sc > best_flank_sc:
                    best_flank_sc = sc
                    best_flank = (ncx, ncy)
            if best_flank is not None:
                wp_x, wp_y = best_flank
                thought = "掩护队友走位"

        # 防贴身重叠死锁与满弹夹拉扯（带滞回锁存，杜绝 0.52*scale 边界前后抽搐与满弹夹贴脸发呆！）
        sep_enter = 0.54 * scale if shield_blocks_bullet else 0.58 * scale
        sep_exit = 1.18 * scale
        if self.sep_latch_ticks > 0:
            self.sep_latch_ticks -= 1
            if dist_enemy >= sep_exit or chasing_crate or toro_phase is not None or weapon == "mine":
                self.sep_latch_ticks = 0
                self.sep_target = None
        need_sep = (
            toro_phase is None
            and weapon != "mine"
            and not chasing_crate
            and (dist_enemy < sep_enter or (mag_empty and dist_enemy < 1.15 * scale))
        )
        if need_sep and (self.sep_latch_ticks <= 0 or self.sep_target is None):
            best_sep: tuple[float, float] | None = None
            best_sep_sc = -1e18
            for nb in maze.adj[my_cell]:
                if nb in avoid_mine_cells:
                    continue
                ncx, ncy = maze.cell_center(nb)
                d_ne = math.hypot(ncx - ex, ncy - ey)
                has_l = maze.has_los(ncx, ncy, ex, ey, pad=0.0)
                deg_b = 0.75 * scale if len(maze.adj[nb]) >= 2 else -0.95 * scale
                if mag_empty:
                    los_b = -0.25 * scale if has_l else 0.35 * scale
                else:
                    los_b = 0.55 * scale if has_l else 0.0
                sc = d_ne + deg_b + los_b
                if sc > best_sep_sc:
                    best_sep_sc = sc
                    best_sep = (ncx, ncy)
            if best_sep is not None:
                self.sep_target = best_sep
                self.sep_latch_ticks = 10 if mag_empty else 14
        if self.sep_latch_ticks > 0 and self.sep_target is not None:
            wp_x, wp_y = self.sep_target
            thought = "满弹拉扯换位" if mag_empty else "拉开炮口射距!"

        # 卡顿滚动窗口脱困选格：仅在无弹幕威胁且连续卡顿 >= 16 帧时切向开阔邻格，绝不冲进弹幕自杀！
        safe_for_unstuck = (
            self._eval_pose_danger(mx, my, 0, dynamic, static_lines, static_circles) < 18.0
            and self._eval_pose_danger(mx, my, 2, dynamic, static_lines, static_circles) < 25.0
        )
        if self.unstuck_latch_ticks > 0:
            self.unstuck_latch_ticks -= 1
            if (
                not safe_for_unstuck
                or (self.unstuck_target is not None and math.hypot(mx - self.unstuck_target[0], my - self.unstuck_target[1]) < 0.35 * scale)
            ):
                self.unstuck_latch_ticks = 0
                self.unstuck_target = None
                self.stuck_ticks = 0
        if self.stuck_ticks >= 16 and safe_for_unstuck and chasing_homing is None:
            if self.unstuck_latch_ticks <= 0 or self.unstuck_target is None:
                cands = [nb for nb in maze.adj[my_cell] if nb not in avoid_mine_cells] or list(maze.adj[my_cell])
                if cands:
                    cands.sort(
                        key=lambda nb: (
                            len(maze.adj[nb]) >= 2,
                            math.hypot(maze.cell_center(nb)[0] - mx, maze.cell_center(nb)[1] - my),
                        ),
                        reverse=True,
                    )
                    pick = cands[((self.stuck_ticks - 16) // 14) % len(cands)]
                    self.unstuck_target = maze.cell_center(pick)
                    self.unstuck_latch_ticks = 12
        if self.unstuck_latch_ticks > 0 and self.unstuck_target is not None and safe_for_unstuck and chasing_homing is None:
            wp_x, wp_y = self.unstuck_target
            thought = "脱困绕道破局!"

        # 若被锁定追踪弹追击，按迷宫 BFS 远距离绕角风筝（绝不钻死胡同！同时下面火控仍可反杀对手！）
        if chasing_homing is not None:
            hx, hy = float(chasing_homing["x"]), float(chasing_homing["y"])
            esc = self._pick_homing_escape_cell(maze, my_cell, hx, hy, avoid_mine_cells)
            if esc is not None:
                wp_x, wp_y = esc
                thought = "迷宫绕角风筝追踪弹!"
        elif my_blind_homing is not None and self.homing_wake_pos is not None:
            # 我方追踪弹盲飞期：主动远离预计唤醒点并借掩体避敌炮火，确保第 50 帧唤醒时敌方严格更近！
            wx0, wy0 = self.homing_wake_pos
            w_cell = maze.cell_idx(wx0, wy0)
            w_dist, _ = maze.bfs_to(w_cell)
            best_ret = None
            best_ret_sc = -1e18
            for nb in maze.adj[my_cell]:
                if nb in avoid_mine_cells:
                    continue
                ncx, ncy = maze.cell_center(nb)
                cover_e = 2.8 if not maze.has_los(ex, ey, ncx, ncy, pad=0.0) else 0.0
                deg_b = -3.0 if len(maze.adj[nb]) <= 1 else 0.4
                sc = w_dist[nb] * 2.2 + cover_e + deg_b
                if sc > best_ret_sc:
                    best_ret_sc = sc
                    best_ret = (ncx, ncy)
            if best_ret is not None:
                wp_x, wp_y = best_ret
                thought = "掩体拉开保追踪锁敌"
        elif my_locked_homing is not None and direct_los and dist_enemy < 2.8 * scale:
            # 己方追踪导弹已锁死敌方：稳健退入掩体防与敌方互换同归于尽！
            for nb in maze.adj[my_cell]:
                if nb in avoid_mine_cells:
                    continue
                ncx, ncy = maze.cell_center(nb)
                if not maze.has_los(ex, ey, ncx, ncy, pad=0.0):
                    wp_x, wp_y = ncx, ncy
                    thought = "追踪已锁敌稳健避战"
                    break

        # ============ 10 种 4399 原版武器与装备专项火控大脑 ============
        want_fire = False
        hold_fire = False
        aim_angle: float | None = None
        prefer_stand_aim = False
        prefer_reverse_aim = False

        # ---------- 装备 9：蛮牛冲锋 (El Toro - 冲锋解锁主炮并利用高速突进) ----------
        if toro_phase is not None:
            desired_toro = ang_to_enemy if direct_los else vec_to_angle(wp_x - mx, wp_y - my)
            aim_angle = desired_toro
            fx, fy = angle_to_vec(mang)
            long_clear = maze.has_los(
                mx, my, mx + fx * 1.15 * scale, my + fy * 1.15 * scale, pad=hull_r * 0.72
            )
            short_clear = maze.has_los(
                mx, my, mx + fx * 0.72 * scale, my + fy * 0.72 * scale, pad=hull_r * 0.70
            )
            ally_in_charge = bool(
                allies and self._line_hits_ally(
                    mx, my, mx + fx * min(dist_enemy, 2.2 * scale), my + fy * min(dist_enemy, 2.2 * scale),
                    allies, ally_hit_r,
                )
            )
            charge_safe = not ally_in_charge
            for t_chk in (0, 3, 6, 9):
                if self._eval_pose_danger(mx, my, t_chk, dynamic, static_lines, static_circles) > 95.0:
                    charge_safe = False
                    break
            if ally_in_charge:
                thought = "掩护队友走位"
            elif charge_safe and (
                (long_clear and abs(angle_diff(mang, desired_toro)) < 22.0)
                or (short_clear and dist_enemy < 2.4 * scale and abs(angle_diff(mang, desired_toro)) < 28.0)
            ):
                want_fire = True
                thought = "蛮牛高速冲锋!"
            elif direct_los and long_clear and dist_enemy < 3.6 * scale:
                prefer_stand_aim = True
                thought = "蛮牛对准走廊"
            else:
                thought = "蛮牛寻找冲锋线"

        # ---------- 武器 2：反射激光 (Laser - 护盾不挡激光!) ----------
        elif weapon == "laser":
            aimer = self._get_my_aimer(me, obs, my_id)
            aimer_hits_enemy = False
            aimer_hits_self = False
            aimer_hits_ally = False
            ex_lead = ex + evx * 2.0
            ey_lead = ey + evy * 2.0
            if aimer is not None:
                for i in range(len(aimer) - 1):
                    ax0, ay0 = float(aimer[i][0]), float(aimer[i][1])
                    ax1, ay1 = float(aimer[i + 1][0]), float(aimer[i + 1][1])
                    seg_len = math.hypot(ax1 - ax0, ay1 - ay0)
                    inv_l2 = (1.0 / (seg_len * seg_len)) if seg_len > 1e-6 else 0.0
                    if i >= 1:
                        if point_seg_dist(mx, my, ax0, ay0, ax1, ay1) < self_hit_r * 1.05:
                            aimer_hits_self = True
                            break
                    ally_t: float | None = None
                    if allies:
                        for a in allies:
                            a_x, a_y = float(a["x"]), float(a["y"])
                            if point_seg_dist(a_x, a_y, ax0, ay0, ax1, ay1) < ally_hit_r:
                                t = max(0.0, min(1.0, ((a_x - ax0) * (ax1 - ax0) + (a_y - ay0) * (ay1 - ay0)) * inv_l2))
                                if ally_t is None or t < ally_t:
                                    ally_t = t
                    enemy_t: float | None = None
                    if (
                        point_seg_dist(ex, ey, ax0, ay0, ax1, ay1) < enemy_hit_r * 1.02
                        or point_seg_dist(ex_lead, ey_lead, ax0, ay0, ax1, ay1) < enemy_hit_r * 0.95
                    ):
                        enemy_t = max(0.0, min(1.0, ((ex - ax0) * (ax1 - ax0) + (ey - ay0) * (ay1 - ay0)) * inv_l2))
                    if ally_t is not None and (enemy_t is None or ally_t <= enemy_t):
                        aimer_hits_ally = True
                        break
                    if enemy_t is not None:
                        aimer_hits_enemy = True
                        break

            if aimer_hits_enemy and not aimer_hits_self and not aimer_hits_ally:
                want_fire = True
                prefer_stand_aim = True
                aim_angle = mang
                thought = "激光瞄准线锁定!"
            else:
                cur_ok, _ = self._check_ray_hits_target_safely(
                    maze, mx, my, mang, ex, ey, enemy_hit_r * 0.95, self_hit_r, 9.5 * scale, 3, False, 2.2,
                    allies=allies, ally_r=ally_hit_r,
                )
                if cur_ok and not aimer_hits_self and not aimer_hits_ally:
                    want_fire = True
                    prefer_stand_aim = True
                    aim_angle = mang
                    thought = "激光反射瞬杀!"
                else:
                    shot_ang, _ = self._find_best_shot_angle(
                        maze, mx, my, mang, ex, ey, evx * 0.25, evy * 0.25,
                        enemy_hit_r, self_hit_r, 70.0 * unit, 9.0 * scale, 2, False,
                        allies=allies, ally_r=ally_hit_r,
                    )
                    if shot_ang is not None:
                        aim_angle = shot_ang
                        # 若已处在 10° 步进最近档位仍未扫中，微移车体打破角度量化死区！
                        if abs(angle_diff(mang, shot_ang)) <= 5.2:
                            prefer_stand_aim = False
                            thought = "激光微移校准反射"
                        else:
                            prefer_stand_aim = True
                            thought = "激光微调反射角"
                    elif aimer_hits_ally or ally_blocks_direct:
                        thought = "避让队友火力"
                    else:
                        aim_angle = ang_to_enemy
                        thought = "激光切入反射走廊"

        # ---------- 武器 3：破片弹 (Frag - 40 破片直线不反弹；直击也会爆破片，必须隔墙/掩体发!) ----------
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
                # 严铁律：护盾不挡破片！必须隔墙（not los_fm）或超远（>3.6*scale）才可二次引爆！
                self_safe = (not los_fm) or d_fm > 3.6 * scale
                # 团队防误伤：纯 4399 护盾不挡破片！引爆前确认所有存活队友均在破片安全区外（隔墙或 > 2.2*scale）
                allies_safe = True
                if allies:
                    for a in allies:
                        ax, ay = float(a["x"]), float(a["y"])
                        if math.hypot(fx - ax, fy - ay) <= 2.2 * scale and maze.has_los(fx, fy, ax, ay, pad=0.0):
                            allies_safe = False
                            break
                passing_closest = ((ex - fx) * fvx + (ey - fy) * fvy) <= 0.0
                enemy_in_blast = los_fe and (
                    d_fe < 1.75 * scale or (passing_closest and d_fe < 2.60 * scale)
                )

                if can_det and self_safe and allies_safe and enemy_in_blast:
                    want_fire = True
                    thought = "隔墙破片安全引爆!"
                elif can_det and self_safe and enemy_in_blast and not allies_safe:
                    thought = "避让队友火力"
                else:
                    # 仍在破片或敌方直视线内（直击也会炸 40 破片！）：立刻闪入最近掩体格打破视线！
                    if los_fm or (direct_los and d_fe < 1.5 * scale):
                        best_cover = None
                        best_cover_sc = -1e9
                        for nb in maze.adj[my_cell]:
                            if nb in avoid_mine_cells:
                                continue
                            ncx, ncy = maze.cell_center(nb)
                            breaks_f = 4.5 * scale if not maze.has_los(fx, fy, ncx, ncy, pad=0.0) else 0.0
                            breaks_e = 2.5 * scale if not maze.has_los(ex, ey, ncx, ncy, pad=0.0) else 0.0
                            sc = breaks_f + breaks_e + math.hypot(ncx - fx, ncy - fy)
                            if sc > best_cover_sc:
                                best_cover_sc = sc
                                best_cover = (ncx, ncy)
                        if best_cover is not None:
                            wp_x, wp_y = best_cover
                            thought = "闪入掩体避破片!"
                        else:
                            thought = "拉开距离追踪破片"
                    else:
                        thought = "掩体后等待破片近敌"
            else:
                # 破片弹命中敌方即炸，不穿透回弹（after_enemy_self_dist=0.0），但直视近距发必先确认有掩体可躲！
                shot_ang, _ = self._find_best_shot_angle(
                    maze, mx, my, mang, ex, ey, evx, evy,
                    enemy_hit_r * 1.65, self_hit_r, 4.5 * unit, 9.0 * scale, 2, False,
                    after_enemy_self_dist=0.0,
                    allies=allies, ally_r=ally_hit_r,
                )
                # 查找 1 步可达且能隔墙遮蔽敌方爆炸点的掩体格
                cover_cell_pt: tuple[float, float] | None = None
                cover_dist = 1e9
                for nb in maze.adj[my_cell]:
                    if nb in avoid_mine_cells:
                        continue
                    ncx, ncy = maze.cell_center(nb)
                    if not maze.has_los(ex, ey, ncx, ncy, pad=0.0):
                        dc = math.hypot(ncx - mx, ncy - my)
                        if dc < cover_dist:
                            cover_dist = dc
                            cover_cell_pt = (ncx, ncy)

                safe_direct_launch = (
                    (not direct_los)
                    or dist_enemy >= 2.75 * scale
                    or (cover_cell_pt is not None and cover_dist < dist_enemy * 0.72)
                )

                if shot_ang is not None and safe_direct_launch:
                    aim_angle = shot_ang
                    diff_s = abs(angle_diff(mang, shot_ang))
                    prefer_stand_aim = diff_s < 48.0
                    if diff_s < 8.0 and self._is_angle_safe_from_self_ricochet(
                        maze, mx, my, mang, ex, ey, enemy_hit_r, self_hit_r,
                        5.5 * scale, 2, False, min_perp_wall=0.50, after_enemy_self_dist=0.0,
                        allies=allies, ally_r=ally_hit_r,
                    ):
                        want_fire = True
                        thought = "隔墙/掩体破片发射!"
                elif ally_blocks_direct:
                    thought = "避让队友火力"
                elif direct_los and not safe_direct_launch:
                    # 近距离无掩体直视：先拉回拐角处再反弹发射，绝不贴脸炸死自己！
                    if cover_cell_pt is not None:
                        wp_x, wp_y = cover_cell_pt
                    else:
                        esc = self._pick_homing_escape_cell(maze, my_cell, ex, ey, avoid_mine_cells)
                        if esc is not None:
                            wp_x, wp_y = esc
                    thought = "退往拐角寻反弹破片"
                elif not direct_los and bfs_steps <= 4:
                    # 隔墙多弯通道：只要前方顺通道畅通且不垂直折返，也可沿走廊送入破片并二次引爆！
                    corr_ang = vec_to_angle(wp_x - mx, wp_y - my)
                    fx0, fy0 = angle_to_vec(mang)
                    if (
                        abs(angle_diff(mang, corr_ang)) < 12.0
                        and maze.has_los(mx, my, mx + fx0 * 1.15 * scale, my + fy0 * 1.15 * scale, pad=4.0)
                        and self._is_angle_safe_from_self_ricochet(
                            maze, mx, my, mang, ex, ey, enemy_hit_r, self_hit_r,
                            4.5 * scale, 2, False, min_perp_wall=0.65, after_enemy_self_dist=0.0,
                            allies=allies, ally_r=ally_hit_r,
                        )
                    ):
                        want_fire = True
                        thought = "走廊送入破片母弹!"
                    else:
                        aim_angle = corr_ang
                        thought = "寻隔墙破片射界"
                elif direct_los:
                    aim_angle = ang_to_enemy

        # ---------- 武器 4：加特林 (Gatling - 锁定倒车点射：命中敌方且不造弹海自杀!) ----------
        elif weapon == "gatling":
            gat = me.get("gatling") or {}
            gat_spinning = bool(gat.get("spinning"))
            gat_active = bool(gat.get("active")) or gat_spinning
            warmup_left = int(gat.get("warmup_left", 0))
            shots_left = int(gat.get("shots_left", 20))
            gat_spindown = (shots_left <= 0) or (gat_active and (not gat_spinning) and warmup_left == 0)
            gat_ally_r = ally_hit_r * 1.12
            shot_ang, _ = self._find_best_shot_angle(
                maze, mx, my, mang, ex, ey, evx, evy,
                enemy_hit_r * 1.40, self_hit_r, 5.5 * unit, 7.2 * scale, 1, False,
                after_enemy_self_dist=1.15,
                allies=allies, ally_r=gat_ally_r,
            )
            aim_angle = shot_ang if shot_ang is not None else (ang_to_enemy if (direct_los and not ally_blocks_direct) else None)

            gat_ally_blocked = bool(
                allies and (
                    self._angle_hits_ally_first(maze, mx, my, mang, enemies, enemy_hit_r, allies, gat_ally_r, 6.2 * scale, 1)
                    or self._angle_hits_ally_first(maze, mx, my, (mang - 6.0) % 360.0, enemies, enemy_hit_r, allies, ally_hit_r, 4.5 * scale, 0)
                    or self._angle_hits_ally_first(maze, mx, my, (mang + 6.0) % 360.0, enemies, enemy_hit_r, allies, ally_hit_r, 4.5 * scale, 0)
                )
            )
            gat_safe_start = (not gat_ally_blocked) and self._is_angle_safe_from_self_ricochet(
                maze, mx, my, mang, ex, ey, enemy_hit_r, self_hit_r,
                5.0 * scale, 2, False, min_perp_wall=0.72, after_enemy_self_dist=1.20,
                allies=allies, ally_r=gat_ally_r,
            )
            fx, fy = angle_to_vec(mang)
            wall_close = not maze.has_los(mx, my, mx + fx * 0.58 * scale, my + fy * 0.58 * scale, pad=2.5)
            rear_clear_gat = maze.has_los(mx, my, mx - fx * 0.55 * scale, my - fy * 0.55 * scale, pad=hull_r * 0.55)
            now_d0 = self._eval_pose_danger(mx, my, 0, dynamic, static_lines, static_circles)
            now_d2 = self._eval_pose_danger(mx, my, 2, dynamic, static_lines, static_circles)

            if gat_spindown:
                # 停转冷却期（shots_left==0）：立即松火、自由侧移/避弹，绝不空转僵直！
                want_fire = False
                hold_fire = False
                prefer_stand_aim = False
                prefer_reverse_aim = False
                if max(now_d0, now_d2) > 35.0:
                    best_ss = None
                    best_ss_sc = -1e9
                    for nb in maze.adj[my_cell]:
                        if nb in avoid_mine_cells:
                            continue
                        ncx, ncy = maze.cell_center(nb)
                        dot_f = ((ncx - mx) * fx + (ncy - my) * fy) / (math.hypot(ncx - mx, ncy - my) + 1e-6)
                        deg_b = -1.5 if len(maze.adj[nb]) <= 1 else 0.5
                        if -dot_f + deg_b > best_ss_sc:
                            best_ss_sc = -dot_f + deg_b
                            best_ss = (ncx, ncy)
                    if best_ss is not None:
                        wp_x, wp_y = best_ss
                    thought = "加特林停火避回弹"
                else:
                    thought = "加特林冷却侧移换位"
            elif gat_active:
                if gat_ally_blocked:
                    want_fire = False
                    hold_fire = False
                    thought = "避让队友火力"
                elif warmup_left > 0:
                    if not wall_close and now_d0 < 85.0:
                        want_fire = True
                        hold_fire = True
                        prefer_stand_aim = aim_angle is not None
                        thought = "加特林预热锁敌"
                    else:
                        thought = "加特林预热避险中断"
                else:
                    # 倾泻期：保持炮口紧盯敌方打出 6 发致死点射（后墙空旷时优雅倒车，顶墙则侧移），随后主动松手！
                    if shots_left > 14 and not wall_close and max(now_d0, now_d2) < 65.0:
                        want_fire = True
                        hold_fire = True
                        if aim_angle is not None:
                            if shots_left <= 17 and rear_clear_gat:
                                prefer_reverse_aim = True
                            elif shots_left <= 17 and not rear_clear_gat:
                                # 后方顶墙：改走侧向开阔邻格，绝不死顶后墙！
                                best_lat = None
                                best_lat_sc = -1e9
                                for nb in maze.adj[my_cell]:
                                    if nb in avoid_mine_cells:
                                        continue
                                    ncx, ncy = maze.cell_center(nb)
                                    lat = abs((ncx - mx) * (-fy) + (ncy - my) * fx) / (math.hypot(ncx - mx, ncy - my) + 1e-6)
                                    deg_b = 0.6 if len(maze.adj[nb]) >= 2 else -1.0
                                    if lat + deg_b > best_lat_sc:
                                        best_lat_sc = lat + deg_b
                                        best_lat = (ncx, ncy)
                                if best_lat is not None:
                                    wp_x, wp_y = best_lat
                            else:
                                prefer_stand_aim = True
                        thought = "加特林锁定点射!"
                    else:
                        want_fire = False
                        hold_fire = False
                        # 松手后主动撤向远离正面走廊且非死胡同的邻格避开回弹
                        best_ss = None
                        best_ss_sc = -1e9
                        for nb in maze.adj[my_cell]:
                            if nb in avoid_mine_cells:
                                continue
                            ncx, ncy = maze.cell_center(nb)
                            dot_f = ((ncx - mx) * fx + (ncy - my) * fy) / (math.hypot(ncx - mx, ncy - my) + 1e-6)
                            deg_b = -1.5 if len(maze.adj[nb]) <= 1 else 0.4
                            if -dot_f + deg_b > best_ss_sc:
                                best_ss_sc = -dot_f + deg_b
                                best_ss = (ncx, ncy)
                        if best_ss is not None:
                            wp_x, wp_y = best_ss
                        thought = "加特林停火避回弹"
            else:
                if shot_ang is not None:
                    diff_g = abs(angle_diff(mang, shot_ang))
                    # 先检验 shot_ang 是否在安全射界，再转向瞄准；切忌未转向时用当前 mang 误判而拒绝转向！
                    shot_safe = self._is_angle_safe_from_self_ricochet(
                        maze, mx, my, shot_ang, ex, ey, enemy_hit_r, self_hit_r,
                        5.0 * scale, 2, False, min_perp_wall=0.68, after_enemy_self_dist=1.15,
                        allies=allies, ally_r=gat_ally_r,
                    )
                    if shot_safe:
                        prefer_stand_aim = diff_g < 55.0
                        if diff_g < 14.0 and gat_safe_start:
                            want_fire = True
                            hold_fire = True
                            thought = "加特林预热启动!"
                        elif gat_ally_blocked and diff_g < 14.0:
                            thought = "避让队友火力"
                        else:
                            thought = "加特林转角压枪"
                    else:
                        thought = "加特林拉出安全射界"
                elif ally_blocks_direct or gat_ally_blocked:
                    thought = "避让队友火力"

        # ---------- 武器 5：追踪导弹 (Homing - 精确 50 帧盲飞唤醒点解算!) ----------
        elif weapon == "homing":
            if my_blind_homing is not None:
                thought = "追踪弹盲飞中拉开距离"
            else:
                enemy_cell = maze.cell_idx(ex, ey)
                dist_e, _ = maze.bfs_to(enemy_cell)
                dist_m, _ = maze.bfs_to(my_cell)
                ally_dists = [maze.bfs_to(maze.cell_idx(float(a["x"]), float(a["y"])))[0] for a in allies] if allies else []
                cand_angs: list[float] = [
                    mang,
                    ang_to_enemy,
                    vec_to_angle(wp_x - mx, wp_y - my),
                ]
                for k in range(12):
                    cand_angs.append(k * 30.0)

                best_h_ang: float | None = None
                best_h_score = -1e9
                best_h_wake: tuple[float, float] | None = None
                cur_h_margin = -999
                cur_h_wake: tuple[float, float] | None = None
                cur_h_ok = False

                for idx_c, c_ang in enumerate(cand_angs):
                    sim = self._sim_homing_50(maze, mx, my, c_ang, self_hit_r, allies=allies, ally_r=ally_hit_r)
                    if sim is None:
                        continue
                    wx0, wy0, wcell = sim
                    de = dist_e[wcell]
                    dm = dist_m[wcell]
                    if de < 0 or dm < 0:
                        continue
                    # 2v2 严防追踪弹唤醒后锁到更近的队友！
                    if ally_dists and any(0 <= da[wcell] <= de for da in ally_dists):
                        continue
                    margin = dm - de
                    d_we = math.hypot(wx0 - ex, wy0 - ey)
                    d_wm = math.hypot(wx0 - mx, wy0 - my)
                    ok_lock = margin >= 1 or (margin == 0 and d_we + 0.15 * scale < d_wm)
                    if idx_c == 0:
                        cur_h_margin = margin
                        cur_h_wake = (wx0, wy0)
                        cur_h_ok = ok_lock
                    if ok_lock:
                        sc = margin * 40.0 - de * 8.0 + (d_wm - d_we) * 0.08 - abs(angle_diff(mang, c_ang)) * 0.12
                        if sc > best_h_score:
                            best_h_score = sc
                            best_h_ang = c_ang
                            best_h_wake = (wx0, wy0)

                if cur_h_ok and (cur_h_margin >= 1 or best_h_ang is None or abs(angle_diff(mang, best_h_ang)) < 14.0):
                    want_fire = True
                    self.homing_wake_pos = cur_h_wake
                    self.homing_launch_tick = tick
                    thought = "精准盲飞追踪发射!"
                elif best_h_ang is not None:
                    aim_angle = best_h_ang
                    prefer_stand_aim = abs(angle_diff(mang, best_h_ang)) < 55.0
                    thought = "对准追踪唤醒通道"
                elif ally_blocks_direct:
                    thought = "避让队友火力"
                else:
                    thought = "拉近寻追踪发射位"

        # ---------- 武器 6：遥控导弹待发射 (Remote) ----------
        elif weapon == "remote":
            desired = ang_to_enemy if (direct_los and not ally_blocks_direct) else vec_to_angle(wp_x - mx, wp_y - my)
            aim_angle = desired
            fx, fy = angle_to_vec(mang)
            muzzle_clear = maze.has_los(mx, my, mx + fx * 0.72 * scale, my + fy * 0.72 * scale, pad=5.0)
            ally_blocks_rc = bool(
                allies and self._angle_hits_ally_first(
                    maze, mx, my, mang, enemies, enemy_hit_r, allies, ally_hit_r, 2.2 * scale, 1
                )
            )
            safe_to_lock = (
                (not ally_blocks_rc)
                and self._eval_pose_danger(mx, my, 0, dynamic, static_lines, static_circles) < 25.0
                and self._eval_pose_danger(mx, my, 4, dynamic, static_lines, static_circles) < 25.0
            )
            if ally_blocks_rc:
                thought = "避让队友火力"
            elif muzzle_clear and safe_to_lock and abs(angle_diff(mang, desired)) < 32.0:
                want_fire = True
                thought = "发射遥控导弹!"
            else:
                thought = "调整遥控发射位"

        # ---------- 武器 7：穿墙死光 (Death Ray - 无视所有墙体且自动微弧跟踪!) ----------
        elif weapon == "death_ray":
            # 15 帧蓄力后瞬发且自带微弧跟踪，适度提前 6.5 帧防止敌方拐角过冲
            pad_b = maze.wall_half + hull_r
            lead_x = max(pad_b, min(maze.world_w - pad_b, ex + evx * 6.5))
            lead_y = max(pad_b, min(maze.world_h - pad_b, ey + evy * 6.5))
            dr_ang = vec_to_angle(lead_x - mx, lead_y - my)
            aim_angle = dr_ang
            dr_ally_blocked = False
            if allies:
                span = math.hypot(maze.world_w, maze.world_h)
                dr_r = hull_r * 1.35
                dx_d, dy_d = angle_to_vec(dr_ang)
                dx_m, dy_m = angle_to_vec(mang)
                if self._line_hits_ally(mx, my, mx + dx_d * span, my + dy_d * span, allies, dr_r) or (
                    abs(angle_diff(mang, dr_ang)) < 12.0
                    and self._line_hits_ally(mx, my, mx + dx_m * span, my + dy_m * span, allies, dr_r)
                ):
                    dr_ally_blocked = True
            prefer_stand_aim = not dr_ally_blocked
            safe_for_charge = not dr_ally_blocked
            if safe_for_charge:
                for t_chk in range(0, 15, 2):
                    if self._eval_pose_danger(mx, my, t_chk, dynamic, static_lines, static_circles) > 75.0:
                        safe_for_charge = False
                        break
            if dr_ally_blocked:
                thought = "避让队友火力"
            elif safe_for_charge and abs(angle_diff(mang, dr_ang)) < 6.0:
                want_fire = True
                thought = "死光穿墙蓄力!"
            else:
                thought = "死光隔墙锁定中"

        # ---------- 武器 8：隐形地雷 (Mine - 车尾有空间且前进时连布 3 雷，防车尾反弹自踩!) ----------
        elif weapon == "mine":
            mines_left = int(me.get("mines_left", 0))
            far_from_old = all(
                math.hypot(mx - pmx, my - pmy) > 0.92 * scale
                for pmx, pmy, _pt, _ow in self.remembered_mines
            )
            far_from_allies = (not allies) or all(
                math.hypot(mx - float(a["x"]), my - float(a["y"])) > 0.95 * scale for a in allies
            )
            # 尚有余雷时无法开炮：绝不顶着敌方直视裸冲！优先借掩体安全布完 3 雷切回主炮！
            if direct_los and dist_enemy < 3.4 * scale:
                for nb in maze.adj[my_cell]:
                    if nb in avoid_mine_cells:
                        continue
                    ncx, ncy = maze.cell_center(nb)
                    if not maze.has_los(ex, ey, ncx, ncy, pad=0.0):
                        wp_x, wp_y = ncx, ncy
                        break
            fx_m, fy_m = angle_to_vec(mang)
            # 严防地雷向车尾弹出后撞后墙反弹回自己车底！且只在前进方向对齐时布雷，确保立刻驶离！
            rear_clear = maze.has_los(
                mx, my, mx - fx_m * 0.58 * scale, my - fy_m * 0.58 * scale, pad=3.0
            )
            wp_ang_m = vec_to_angle(wp_x - mx, wp_y - my)
            moving_away = abs(angle_diff(mang, wp_ang_m)) < 62.0
            if (
                mines_left > 0
                and len(maze.adj[my_cell]) >= 2
                and tick - self.last_mine_tick >= 12
                and far_from_old
                and far_from_allies
                and rear_clear
                and moving_away
                and (bfs_steps <= 6 or dist_enemy < 5.5 * scale or tick > 25)
            ):
                want_fire = True
                thought = f"通道布设隐形雷(余{mines_left})"
            elif not far_from_allies:
                thought = "掩护队友走位"
            else:
                thought = "借掩体布雷解锁主炮"

        # ---------- 武器 1：普通弹 (Bullet - 严密防回弹自杀 + 1~2 跳反弹狙击 + 破盾节奏点射) ----------
        else:
            live_b = int(me.get("live_bullets", 0))
            max_b = int(me.get("max_bullets", 5))
            enemy_has_sh = self._tank_has_shield(best_enemy, obs)
            # 纯 4399 护盾无无敌帧，2 发即破盾、第 3 发击杀，无需拖慢射速
            min_gap = 5
            cadence_ok = (
                live_b == 0
                or tick - self.last_bullet_tick >= min_gap
                or dist_enemy < 1.65 * scale
                or (shield_blocks_bullet and dist_enemy < 2.6 * scale)
            )
            if live_b < max_b and cadence_ok:
                cur_hit, _ = self._check_ray_hits_target_safely(
                    maze, mx, my, mang, ex, ey, enemy_hit_r * 1.05, self_hit_r,
                    7.5 * scale, 2, False, after_enemy_self_dist=1.85,
                    allies=allies, ally_r=ally_hit_r,
                )
                if cur_hit and self._is_angle_safe_from_self_ricochet(
                    maze, mx, my, mang, ex, ey, enemy_hit_r, self_hit_r,
                    6.0 * scale, 3, False, min_perp_wall=0.55, after_enemy_self_dist=1.85,
                    allies=allies, ally_r=ally_hit_r,
                ):
                    want_fire = True
                    thought = (
                        "护盾压枪强杀!" if (shield_blocks_bullet and not enemy_has_sh)
                        else ("反弹弹道狙击!" if not direct_los else "普通炮精确命中")
                    )
                else:
                    shot_ang, _ = self._find_best_shot_angle(
                        maze, mx, my, mang, ex, ey, evx, evy,
                        enemy_hit_r, self_hit_r, 4.5 * unit, 7.2 * scale, 2, False,
                        allies=allies, ally_r=ally_hit_r,
                    )
                    if shot_ang is not None:
                        if not chasing_crate or dist_enemy < 2.6 * scale:
                            aim_angle = shot_ang
                            if abs(angle_diff(mang, shot_ang)) < 6.5 and self._is_angle_safe_from_self_ricochet(
                                maze, mx, my, mang, ex, ey, enemy_hit_r, self_hit_r,
                                6.0 * scale, 3, False, min_perp_wall=0.55, after_enemy_self_dist=1.85,
                                allies=allies, ally_r=ally_hit_r,
                            ):
                                want_fire = True
                                thought = "反弹弹道狙击!" if not direct_los else "普通炮直瞄开火"
                            elif direct_los and dist_enemy < 3.6 * scale:
                                prefer_stand_aim = True
                                thought = "护盾控距锁敌" if has_shield else "瞄准敌方坦克"
                    elif ally_blocks_direct:
                        thought = "避让队友火力"

        # 2v2 最终友军火力安全兜底（FFA 时 allies 为空零开销）
        if want_fire and allies and toro_phase is None and weapon not in ("mine", "death_ray"):
            if not (weapon == "frag" and self._get_my_frag(me, obs, my_id) is not None):
                if allies and self._angle_hits_ally_first(
                    maze, mx, my, mang, enemies, enemy_hit_r, allies, ally_hit_r, 7.5 * scale, 2
                ):
                    want_fire = False
                    hold_fire = False
                    thought = "避让队友火力"

        # ============ 9 动作避险与平滑移动求解 ============
        low_danger_1 = self._eval_pose_danger(mx, my, 0, dynamic, static_lines, static_circles) < 40.0
        own_ahead_pen = self._own_ahead_fwd_penalty(obs, my_id, mx, my, mang, scale, False)
        fwd, bwd, left, right, now_danger = self._select_best_motion(
            maze,
            mx,
            my,
            mang,
            wp_x,
            wp_y,
            aim_angle,
            prefer_stand_aim and low_danger_1,
            dynamic,
            static_lines,
            static_circles,
            hull_r,
            prefer_reverse_aim=prefer_reverse_aim and low_danger_1,
            allies=allies,
            own_ahead_pen=own_ahead_pen,
        )

        if now_danger > 55.0 and not want_fire:
            thought = "走位护盾避弹" if has_shield else "高压弹幕闪避"

        # ============ 上升沿开火与地雷/子弹节拍记录 ============
        fire_cmd = want_fire if hold_fire else (want_fire and not self.prev_fire)
        # 发弹当帧物理护栏：tank.advance 先于 Bullet::fire 执行，绝不边前进边射弹追撞炮口（即使有护盾也不浪费盾格）！
        if fire_cmd and toro_phase is None:
            is_frag_det = weapon == "frag" and self._get_my_frag(me, obs, my_id) is not None
            if weapon == "laser":
                if now_danger <= 50.0:
                    fwd = False
                    bwd = False
                    left = False
                    right = False
            elif weapon in ("bullet", "frag", "homing") and not is_frag_det:
                if now_danger <= 50.0:
                    fwd = False
                    if now_danger <= 35.0 and weapon == "bullet":
                        left = False
                        right = False
                elif fwd:
                    fire_cmd = False
        if fire_cmd:
            if weapon == "mine":
                fx, fy = angle_to_vec(mang)
                drop_x = max(maze.wall_half + 4.0, min(maze.world_w - maze.wall_half - 4.0, mx - fx * 0.35 * scale))
                drop_y = max(maze.wall_half + 4.0, min(maze.world_h - maze.wall_half - 4.0, my - fy * 0.35 * scale))
                self.remembered_mines.append((drop_x, drop_y, tick, my_id))
                self.last_mine_tick = tick
            elif weapon == "bullet" and toro_phase is None:
                self.last_bullet_tick = tick

        if fire_cmd and weapon != "mine":
            self.no_combat_ticks = 0
        else:
            self.no_combat_ticks += 1

        return self._commit(fwd, bwd, left, right, fire_cmd, thought)

    def _pick_sniper_vantage(
        self,
        maze: MazeMap,
        mx: float,
        my: float,
        ex: float,
        ey: float,
        has_shield: bool,
    ) -> tuple[float, float, bool]:
        scale = maze.scale
        my_idx = maze.cell_idx(mx, my)
        en_idx = maze.cell_idx(ex, ey)
        dist_from_en, _ = maze.bfs_to(en_idx)
        dist_from_me, _ = maze.bfs_to(my_idx)
        cur_en_d = dist_from_en[my_idx]
        euclid_cells = math.hypot(ex - mx, ey - my) / scale

        ideal_min = 2.1 if has_shield else 2.5
        ideal_max = 3.8 if has_shield else 4.5
        kiting = (euclid_cells < (1.85 if has_shield else 2.25)) or (cur_en_d <= (1 if has_shield else 2))

        best_idx = my_idx
        best_score = -1e18
        n_cells = maze.width * maze.height
        ec_c, ec_r = maze.cell_of(ex, ey)
        for idx in range(n_cells):
            d_me = dist_from_me[idx]
            d_en = dist_from_en[idx]
            if d_me < 0 or d_en < 0 or d_me > 6:
                continue
            cx, cy = maze.cell_center(idx)
            mine_pen = 0.0
            for kx, ky, _kt, _ko in self.remembered_mines:
                if (cx - kx) ** 2 + (cy - ky) ** 2 < (0.85 * scale) ** 2:
                    mine_pen += 90.0
            ec = math.hypot(cx - ex, cy - ey) / scale
            if ideal_min <= ec <= ideal_max:
                dist_sc = 45.0 - abs(ec - (ideal_min + ideal_max) * 0.5) * 6.0
            elif ec < ideal_min:
                dist_sc = -30.0 * (ideal_min - ec)
            else:
                dist_sc = -14.0 * (ec - ideal_max)
            deg_bonus = 8.0 if maze.deg[idx] >= 2 else -18.0
            los_bonus = 24.0 if maze.has_los(cx, cy, ex, ey, pad=0.0) else 0.0
            rc_r, rc_c = divmod(idx, maze.width)
            axis_bonus = 10.0 if (rc_r == ec_r or rc_c == ec_c) else 0.0
            sc = dist_sc + deg_bonus + los_bonus + axis_bonus - d_me * 4.5 - mine_pen
            if sc > best_score:
                best_score = sc
                best_idx = idx
        gx, gy = maze.cell_center(best_idx)
        return gx, gy, kiting

    def _pick_trapper_tactical_goal(
        self,
        maze: MazeMap,
        my_id: int,
        mx: float,
        my: float,
        ex: float,
        ey: float,
        weapon: str,
        mines_left: int,
        has_shield: bool,
    ) -> tuple[float, float, str]:
        scale = maze.scale
        my_idx = maze.cell_idx(mx, my)
        en_idx = maze.cell_idx(ex, ey)
        dist_en, _ = maze.bfs_to(en_idx)
        dist_me, _ = maze.bfs_to(my_idx)
        n_cells = maze.width * maze.height
        euclid_cells = math.hypot(ex - mx, ey - my) / scale
        own_mines = [(kx, ky) for kx, ky, _kt, ko in self.remembered_mines if ko == my_id]

        if weapon == "mine" and mines_left > 0:
            best_idx = -1
            best_sc = -1e18
            for idx in range(n_cells):
                dm = dist_me[idx]
                de = dist_en[idx]
                if dm < 0 or de < 0 or dm > 5 or maze.deg[idx] < 2:
                    continue
                cx, cy = maze.cell_center(idx)
                if any((cx - kx) ** 2 + (cy - ky) ** 2 < (1.05 * scale) ** 2 for kx, ky, _, _ in self.remembered_mines):
                    continue
                sc = maze.trap_score[idx] * 26.0 - dm * 8.5 - abs(de - 2.5) * 7.0
                if sc > best_sc:
                    best_sc = sc
                    best_idx = idx
            if best_idx >= 0:
                gx, gy = maze.cell_center(best_idx)
                return gx, gy, "路口暗埋隐形雷"

        if own_mines and weapon in ("bullet", "mine", "frag", "homing", "remote") and euclid_cells < (3.8 if has_shield else 4.2):
            best_idx = -1
            best_sc = -1e18
            for idx in range(n_cells):
                dm = dist_me[idx]
                de = dist_en[idx]
                if dm < 0 or de < 0 or dm > 4 or maze.deg[idx] < 2:
                    continue
                cx, cy = maze.cell_center(idx)
                if any((cx - kx) ** 2 + (cy - ky) ** 2 < (0.95 * scale) ** 2 for kx, ky, _, _ in self.remembered_mines):
                    continue
                lure_bonus = 0.0
                for omx, omy in own_mines:
                    d_em = math.hypot(omx - ex, omy - ey)
                    d_mc = math.hypot(cx - omx, cy - omy)
                    d_ec = math.hypot(cx - ex, cy - ey) + 1e-6
                    if d_em < d_ec and (d_em + d_mc) < d_ec + 0.85 * scale:
                        lure_bonus += 48.0
                if lure_bonus > 0.0:
                    sc = lure_bonus + maze.deg[idx] * 6.0 - dm * 6.5 - abs(de - 2.6) * 6.0
                    if sc > best_sc:
                        best_sc = sc
                        best_idx = idx
            if best_idx >= 0:
                gx, gy = maze.cell_center(best_idx)
                return gx, gy, "诱敌入雷区"

        if euclid_cells < (1.45 if has_shield else 1.85) and weapon != "gatling":
            best_idx = my_idx
            best_sc = -1e18
            for idx in range(n_cells):
                dm = dist_me[idx]
                de = dist_en[idx]
                if dm < 0 or de < 0 or dm > 4:
                    continue
                cx, cy = maze.cell_center(idx)
                if any((cx - kx) ** 2 + (cy - ky) ** 2 < (0.92 * scale) ** 2 for kx, ky, _, _ in self.remembered_mines):
                    continue
                cover_bonus = 16.0 if not maze.has_los(cx, cy, ex, ey, pad=0.0) else 0.0
                deg_sc = 14.0 if maze.deg[idx] >= 3 else (6.0 if maze.deg[idx] == 2 else -30.0)
                sc = de * 14.0 + cover_bonus + deg_sc - dm * 5.5
                if sc > best_sc:
                    best_sc = sc
                    best_idx = idx
            gx, gy = maze.cell_center(best_idx)
            return gx, gy, "风筝拉扯中"

        return ex, ey, (self.cfg["shield_nav"] if has_shield else self.cfg["default_nav"])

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


def run_bot(persona: str = "master") -> None:
    for stream in (sys.stdin, sys.stdout):
        if hasattr(stream, "reconfigure"):
            try:
                stream.reconfigure(encoding="utf-8", errors="replace")
            except Exception:
                pass
    bot = Master4399Bot(persona=persona)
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


def main() -> None:
    persona = "master"
    for arg in sys.argv[1:]:
        if arg in PERSONAS:
            persona = arg
            break
    run_bot(persona)


if __name__ == "__main__":
    main()
