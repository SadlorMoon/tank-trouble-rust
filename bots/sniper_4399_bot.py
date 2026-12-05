#!/usr/bin/env python3
"""Tank Trouble 纯正 4399 v4.0 — 「几何狙击手」 (Sniper4399Bot)

风格定位（零依赖 Python 3，单帧 < 2.0 ms）：
- 偏好中远距离走廊拉扯（2.5 ~ 4.5 格），被突脸时优雅后撤控距。
- 优先抢夺 激光 (Laser) / 死光 (DeathRay) / 破片 (Frag) 道具箱。
- 强化 1~2 跳墙体镜像虚像 + Grid-DDA 反弹解算，零抽搐精准瞄准。
- 全面精通全部 10 种 4399 原版武器与装备，并在胜利倒计时持续避弹。
"""

from __future__ import annotations

import json
import math
import sys
from collections import deque
from typing import Any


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


class MazeMap:
    """缓存迷宫拓扑，提供 O(1) 墙距查询、BFS 最短路与 Grid-DDA 反弹射线。"""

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

        self.h_walls: list[list[bool]] = [
            [False] * self.width for _ in range(self.height + 1)
        ]
        self.v_walls: list[list[bool]] = [
            [False] * (self.width + 1) for _ in range(self.height)
        ]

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
        cached = self._bfs_cache.get(goal_idx)
        if cached is not None:
            return cached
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
        res = (dist, nxt)
        self._bfs_cache[goal_idx] = res
        return res

    def bfs_to_avoiding(
        self, goal_idx: int, avoid_cells: set[int]
    ) -> tuple[list[int], list[int]]:
        if not avoid_cells:
            return self.bfs_to(goal_idx)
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
                if dist[v] == -1 and v not in avoid_cells:
                    dist[v] = du
                    nxt[v] = u
                    q.append(v)
        return dist, nxt

    def point_hits_wall(self, x: float, y: float, pad: float = 0.0) -> bool:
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

        if lx < margin and self.v_walls[r][c]:
            return True
        if s - lx < margin and self.v_walls[r][c + 1]:
            return True
        if ly < margin and self.h_walls[r][c]:
            return True
        if s - ly < margin and self.h_walls[r + 1][c]:
            return True

        m2 = margin * margin
        if lx < margin and ly < margin:
            if (r > 0 and self.v_walls[r - 1][c]) or (c > 0 and self.h_walls[r][c - 1]):
                if lx * lx + ly * ly < m2:
                    return True
        if s - lx < margin and ly < margin:
            dx = s - lx
            if (r > 0 and self.v_walls[r - 1][c + 1]) or (
                c + 1 < self.width and self.h_walls[r][c + 1]
            ):
                if dx * dx + ly * ly < m2:
                    return True
        if lx < margin and s - ly < margin:
            dy = s - ly
            if (r + 1 < self.height and self.v_walls[r + 1][c]) or (
                c > 0 and self.h_walls[r + 1][c - 1]
            ):
                if lx * lx + dy * dy < m2:
                    return True
        if s - lx < margin and s - ly < margin:
            dx = s - lx
            dy = s - ly
            if (r + 1 < self.height and self.v_walls[r + 1][c + 1]) or (
                c + 1 < self.width and self.h_walls[r + 1][c + 1]
            ):
                if dx * dx + dy * dy < m2:
                    return True
        return False

    def has_los(
        self, x1: float, y1: float, x2: float, y2: float, pad: float = 0.0
    ) -> bool:
        dx = x2 - x1
        dy = y2 - y1
        dist = math.hypot(dx, dy)
        if dist <= 1e-6:
            return not self.point_hits_wall(x1, y1, pad)
        if pad > 0.0:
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

        s = self.scale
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
                    wall_x = edge_c * s - (
                        wh if step_c > 0 and v_walls[r][edge_c]
                        else (-wh if step_c < 0 and v_walls[r][edge_c] else 0.0)
                    )
                    tx = (wall_x - x) / vx
                    if tx < 0.0:
                        tx = 0.0
                else:
                    edge_c = c
                    tx = 1e30

                if step_r != 0:
                    edge_r = r + (1 if step_r > 0 else 0)
                    wall_y = edge_r * s - (
                        wh if step_r > 0 and h_walls[edge_r][c]
                        else (-wh if step_r < 0 and h_walls[edge_r][c] else 0.0)
                    )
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


# 几何狙击手专属道具优先级：钟爱激光、死光、破片，偏好远程精确武器
SNIPER_CRATE_VALUE: dict[str, float] = {
    "laser": 122.0,
    "death_ray": 118.0,
    "frag": 98.0,
    "shield": 86.0,
    "remote": 76.0,
    "homing": 72.0,
    "gatling": 64.0,
    "mine": 48.0,
    "el_toro": 42.0,
}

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


class Sniper4399Bot:
    """「几何狙击手」— 远程拉扯控距 + 1~2 跳镜像几何反弹 + 激光/死光专家。"""

    def __init__(self) -> None:
        self.maze: MazeMap | None = None
        self.maze_sig: tuple[int, int, int, float, int] | None = None
        self.last_round: int = -1
        self.prev_fire: bool = False
        self.prev_action: tuple[int, int] = (0, 0)
        self.enemy_prev_pos: dict[int, tuple[float, float]] = {}
        self.enemy_vel: dict[int, tuple[float, float]] = {}
        # 本地记忆全部隐形地雷（含己方与曾可见的敌方地雷）: [(x, y, tick, owner), ...]
        self.known_mines: list[tuple[float, float, int, int]] = []
        self.last_mine_tick: int = -999
        self.last_bullet_tick: int = -999
        self.stuck_ticks: int = 0
        self.no_combat_ticks: int = 0
        self.prev_my_pos: tuple[float, float] | None = None
        self.gatling_holding: bool = False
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
        self.known_mines.clear()
        self.last_mine_tick = -999
        self.last_bullet_tick = -999
        self.stuck_ticks = 0
        self.no_combat_ticks = 0
        self.prev_my_pos = None
        self.gatling_holding = False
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
                if vx * vx + vy * vy < 900.0:
                    old_vx, old_vy = self.enemy_vel.get(eid, (0.0, 0.0))
                    self.enemy_vel[eid] = (old_vx * 0.35 + vx * 0.65, old_vy * 0.35 + vy * 0.65)
                else:
                    self.enemy_vel[eid] = (0.0, 0.0)
            else:
                self.enemy_vel[eid] = (0.0, 0.0)
            self.enemy_prev_pos[eid] = (ex, ey)
        for stale in list(self.enemy_prev_pos.keys()):
            if stale not in alive_ids:
                self.enemy_prev_pos.pop(stale, None)
                self.enemy_vel.pop(stale, None)

    def _update_known_mines(self, obs: dict[str, Any], tick: int, scale: float) -> None:
        # 记录场上所有可见地雷（敌方地雷潜伏前也会显形约 20 帧）
        merge_r2 = (0.52 * scale) ** 2
        for m in obs.get("mines") or []:
            mx0, my0 = float(m["x"]), float(m["y"])
            owner = int(m.get("owner", -1))
            found = False
            for i, (kx, ky, _kt, ko) in enumerate(self.known_mines):
                if (kx - mx0) ** 2 + (ky - my0) ** 2 < merge_r2:
                    self.known_mines[i] = (mx0, my0, tick, owner)
                    found = True
                    break
            if not found:
                self.known_mines.append((mx0, my0, tick, owner))

        if not self.known_mines:
            return
        frags = [p for p in (obs.get("projectiles") or []) if p.get("kind") == "fragment"]
        r2 = (0.65 * scale) ** 2
        keep: list[tuple[float, float, int, int]] = []
        for kx, ky, kt, ko in self.known_mines:
            if tick - kt > 1500:
                continue
            if frags:
                burst = sum(1 for f in frags if (float(f["x"]) - kx) ** 2 + (float(f["y"]) - ky) ** 2 < r2)
                if burst >= 5:
                    continue
            keep.append((kx, ky, kt, ko))
        self.known_mines = keep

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
        if not allies:
            return False
        dx, dy = angle_to_vec(angle_deg)
        muzzle = 0.28125 * maze.scale
        sx = mx + dx * muzzle
        sy = my + dy * muzzle
        if Sniper4399Bot._line_hits_ally(mx, my, sx, sy, allies, ally_r):
            return True
        pts = maze.trace_bounce_ray(sx, sy, dx, dy, max_dist, max_bounces=max_bounces)
        if len(pts) < 2:
            return False
        er2 = enemy_r * enemy_r
        ar2 = ally_r * ally_r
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
            left = int(eq["impacts_left"])
        else:
            left = max(0, 2 - int(eq.get("impacts", 0)))
        active = left > 0 and radius > 12.0
        return active, radius, left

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

    # ------------------------ 20 帧威胁场构建（带破片极速剪枝） ------------------------

    def _build_threats(
        self,
        obs: dict[str, Any],
        maze: MazeMap,
        my_id: int,
        mx: float,
        my: float,
        hull_r: float,
        has_shield: bool,
        shield_hits_left: int = 0,
        shield_r: float = 0.0,
    ) -> tuple[
        list[list[tuple[float, float, float, float, float, float, float, float, float, float]]],
        list[tuple[float, float, float, float, float, float]],
        list[tuple[float, float, float, float]],
    ]:
        scale = maze.scale
        unit = scale * 0.02
        horizon = 20
        dynamic: list[list[tuple[float, float, float, float, float, float, float, float, float, float]]] = [
            [] for _ in range(horizon)
        ]
        static_lines: list[tuple[float, float, float, float, float, float]] = []
        static_circles: list[tuple[float, float, float, float]] = []

        # 狙击手谨慎保盾：持盾也保持高权重主动闪避，并叠加外圈护盾边缘保盾斥力，绝不白挨弹破盾！
        enemy_bullet_scale = (0.82 if shield_hits_left >= 2 else 0.94) if has_shield else 1.15
        remote_w_scale = (0.88 if shield_hits_left >= 2 else 0.96) if has_shield else 1.15
        enemy_lethal_scale = 1.05 if has_shield else 1.15
        use_shield_rim = has_shield and shield_hits_left > 0
        eff_shield_r = (shield_r if shield_r > hull_r + 0.04 * scale else 0.68 * scale) if use_shield_rim else 0.0
        rim_rad = eff_shield_r + 2.0 * unit
        rim_w_scale = 0.40 if shield_hits_left >= 2 else 0.50

        for b in obs.get("bullets") or []:
            bx, by = float(b["x"]), float(b["y"])
            vx, vy = float(b.get("vx", 0.0)), float(b.get("vy", 0.0))
            spd = math.hypot(vx, vy)
            if spd < 0.2:
                continue
            if math.hypot(bx - mx, by - my) > spd * horizon + 3.0 * scale:
                continue
            owner = int(b.get("owner", -1))
            b_weight_scale = 1.15 if owner == my_id else enemy_bullet_scale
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
                w = (1.0 - t * 0.03) * 150.0 * b_weight_scale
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
                        rim_w = (1.0 - t * 0.03) * 150.0 * rim_w_scale
                        rmin_x = (px if px < nx else nx) - rim_rad
                        rmax_x = (nx if px < nx else px) + rim_rad
                        rmin_y = (py if py < ny else ny) - rim_rad
                        rmax_y = (ny if py < ny else py) + rim_rad
                        dynamic[t].append((px, py, nx, ny, rim_rad, rim_w, rmin_x, rmax_x, rmin_y, rmax_y))
                px, py = nx, ny

        for p in obs.get("projectiles") or []:
            kind = str(p.get("kind", ""))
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

            # 破片不反弹：背向我方飞行的破片直接 O(1) 跳过，确保 40 破片爆发时单帧 < 1.5 ms
            if kind == "fragment":
                dx_m, dy_m = mx - px0, my - py0
                if dx_m * vx + dy_m * vy < -0.25 * scale * spd:
                    continue
                perp = abs(dx_m * vy - dy_m * vx) / spd
                if perp > 1.5 * scale:
                    continue

            sim_h = 12 if kind == "fragment" else horizon
            if math.hypot(px0 - mx, py0 - my) > spd * sim_h + 2.8 * scale:
                continue
            bounce = kind != "fragment"
            extra_r = (0.85 * scale) if (kind == "frag" and owner != my_id) else (7.5 * unit if kind == "homing" else 5.5 * unit)
            rad = hull_r + extra_r
            base_w = 235.0 if kind in ("homing", "remote") else (160.0 if kind == "frag" else 135.0)
            p_weight_scale = 1.15 if owner == my_id else (remote_w_scale if kind == "remote" else enemy_lethal_scale)
            rim_eligible = use_shield_rim and kind in ("homing", "remote", "gatling")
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
                if homing_on_me and t < 14:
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
                    w = (1.0 - t * 0.03) * base_w * p_weight_scale
                    min_x = (px if px < nx else nx) - rad
                    max_x = (nx if px < nx else px) + rad
                    min_y = (py if py < ny else ny) - rad
                    max_y = (ny if py < ny else py) + rad
                    dynamic[t].append((px, py, nx, ny, rad, w, min_x, max_x, min_y, max_y))
                    break
                cur_rad = own_rad if (leaving_me and not has_bounced and t < 4) else rad
                w = (1.0 - t * 0.03) * base_w * p_weight_scale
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
                        rim_w = (1.0 - t * 0.03) * base_w * rim_w_scale
                        rmin_x = (px if px < nx else nx) - rim_rad
                        rmax_x = (nx if px < nx else px) + rim_rad
                        rmin_y = (py if py < ny else ny) - rim_rad
                        rmax_y = (ny if py < ny else py) + rim_rad
                        dynamic[t].append((px, py, nx, ny, rim_rad, rim_w, rmin_x, rmax_x, rmin_y, rmax_y))
                px, py = nx, ny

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

        for dr in obs.get("death_rays") or []:
            if int(dr.get("owner", -1)) == my_id:
                continue
            origin = dr.get("origin")
            end = dr.get("end")
            pts = dr.get("points")
            ray_w = 430.0 if str(dr.get("phase", "")) == "firing" else 350.0
            ray_rad = hull_r + 17.0 * unit
            if isinstance(pts, list) and len(pts) >= 2:
                step = max(1, len(pts) // 20)
                for i in range(0, len(pts) - step, step):
                    p0, p1 = pts[i], pts[min(len(pts) - 1, i + step)]
                    static_lines.append((
                        float(p0[0]), float(p0[1]), float(p1[0]), float(p1[1]),
                        ray_rad, ray_w,
                    ))
            elif isinstance(origin, list) and len(origin) >= 2:
                ox, oy = float(origin[0]), float(origin[1])
                if isinstance(end, list) and len(end) >= 2:
                    ex0, ey0 = float(end[0]), float(end[1])
                else:
                    dx, dy = angle_to_vec(float(dr.get("angle", 0.0)))
                    span = math.hypot(maze.world_w, maze.world_h)
                    ex0, ey0 = ox + dx * span, oy + dy * span
                static_lines.append((ox, oy, ex0, ey0, ray_rad, ray_w))

        vis_mine_pts: list[tuple[float, float]] = []
        for m in obs.get("mines") or []:
            mx0, my0 = float(m["x"]), float(m["y"])
            vis_mine_pts.append((mx0, my0))
            trig_r = float(m.get("trigger_radius", 0.14 * scale))
            armed = bool(m.get("armed", False))
            cd = m.get("countdown")
            is_cd = bool(cd) if isinstance(cd, bool) else (cd is not None and int(cd) > 0)
            if is_cd:
                static_circles.append((mx0, my0, 1.38 * scale, 380.0))
            elif armed:
                static_circles.append((mx0, my0, trig_r + hull_r + 0.36 * scale, 270.0))
            else:
                static_circles.append((mx0, my0, trig_r + hull_r + 0.25 * scale, 195.0))

        dup_r2 = (0.30 * scale) ** 2
        cur_tick = int(obs.get("tick", 0))
        no_active_fire = (not static_lines) and (not any(dynamic))
        for kx, ky, kt, _ko in self.known_mines:
            if any((kx - vx0) ** 2 + (ky - vy0) ** 2 < dup_r2 for vx0, vy0 in vis_mine_pts):
                continue
            if self.stuck_ticks >= 20 and no_active_fire and (cur_tick - kt > 500):
                static_circles.append((kx, ky, hull_r + 0.28 * scale, 95.0))
            else:
                static_circles.append((kx, ky, hull_r + 0.44 * scale, 210.0))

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
        for x1, y1, x2, y2, rad, w in static_lines:
            if (
                x < (x1 if x1 < x2 else x2) - rad
                or x > (x2 if x1 < x2 else x1) + rad
                or y < (y1 if y1 < y2 else y2) - rad
                or y > (y2 if y1 < y2 else y1) + rad
            ):
                continue
            d2 = point_seg_dist_sq(x, y, x1, y1, x2, y2)
            if d2 < rad * rad:
                danger += w * (1.25 - math.sqrt(d2) / rad)
        for cx, cy, rad, w in static_circles:
            dx = x - cx
            if dx > rad or dx < -rad:
                continue
            dy = y - cy
            if dy > rad or dy < -rad:
                continue
            d2 = dx * dx + dy * dy
            if d2 < rad * rad:
                danger += w * (1.22 - math.sqrt(d2) / rad)
        n_dyn = len(dynamic)
        if tick_idx < n_dyn:
            for x0, y0, x1, y1, rad, w, min_x, max_x, min_y, max_y in dynamic[tick_idx]:
                if x < min_x or x > max_x or y < min_y or y > max_y:
                    continue
                d2 = point_seg_dist_sq(x, y, x0, y0, x1, y1)
                if d2 < rad * rad:
                    danger += w * (1.3 - math.sqrt(d2) / rad)
        if tick_idx + 1 < n_dyn:
            for x0, y0, x1, y1, rad, w, min_x, max_x, min_y, max_y in dynamic[tick_idx + 1]:
                if x < min_x or x > max_x or y < min_y or y > max_y:
                    continue
                d2 = point_seg_dist_sq(x, y, x0, y0, x1, y1)
                if d2 < rad * rad:
                    danger += w * 0.65 * (1.3 - math.sqrt(d2) / rad)
        return danger

    # ------------------------ 几何狙击手核心：增强 1~2 跳镜像反弹解算 ------------------------

    def _check_ray_hits_enemies_safely(
        self,
        maze: MazeMap,
        mx: float,
        my: float,
        angle_deg: float,
        enemies: list[dict[str, Any]],
        enemy_r: float,
        self_r: float,
        max_dist: float,
        max_bounces: int,
        has_shield: bool,
        allies: list[dict[str, Any]] | None = None,
        ally_r: float = 0.0,
    ) -> tuple[bool, float, int]:
        """检查弹道是否安全命中任一存活敌人且不误伤队友，返回 (命中, 飞行距离, 反弹次数)。"""
        dx, dy = angle_to_vec(angle_deg)
        muzzle = 0.28125 * maze.scale
        sx = mx + dx * muzzle
        sy = my + dy * muzzle
        if maze.point_hits_wall(sx, sy, 1.5) or not maze.has_los(mx, my, sx, sy, 0.0):
            return False, 1e9, 0
        if allies and ally_r > 0.0 and self._line_hits_ally(mx, my, sx, sy, allies, ally_r):
            return False, 1e9, 0

        pts = maze.trace_bounce_ray(sx, sy, dx, dy, max_dist, max_bounces=max_bounces)
        if len(pts) < 2:
            return False, 1e9, 0
        seg0_len = math.hypot(pts[1][0] - pts[0][0], pts[1][1] - pts[0][1])
        if seg0_len < 0.14 * maze.scale:
            return False, 1e9, 0
        if not has_shield and len(pts) >= 3 and seg0_len < 0.50 * maze.scale:
            seg1_len = math.hypot(pts[2][0] - pts[1][0], pts[2][1] - pts[1][1])
            if seg1_len > 1e-6:
                dot_back = (
                    (pts[1][0] - pts[0][0]) * (pts[2][0] - pts[1][0])
                    + (pts[1][1] - pts[0][1]) * (pts[2][1] - pts[1][1])
                ) / (seg0_len * seg1_len)
                if dot_back < -0.55:
                    return False, 1e9, 0

        acc_dist = 0.0
        er2 = enemy_r * enemy_r
        sr2 = self_r * self_r
        for seg_idx in range(len(pts) - 1):
            x0, y0 = pts[seg_idx]
            x1, y1 = pts[seg_idx + 1]
            seg_len = math.hypot(x1 - x0, y1 - y0)
            if seg_len < 1e-6:
                continue
            inv_l2 = 1.0 / (seg_len * seg_len)

            hit_self_t = None
            if seg_idx >= 1:
                if point_seg_dist_sq(mx, my, x0, y0, x1, y1) <= sr2:
                    t = ((mx - x0) * (x1 - x0) + (my - y0) * (y1 - y0)) * inv_l2
                    hit_self_t = 0.0 if t < 0.0 else (1.0 if t > 1.0 else t)

            best_hit_t = None
            for e in enemies:
                ex, ey = float(e["x"]), float(e["y"])
                if point_seg_dist_sq(ex, ey, x0, y0, x1, y1) <= er2:
                    t = ((ex - x0) * (x1 - x0) + (ey - y0) * (y1 - y0)) * inv_l2
                    t = 0.0 if t < 0.0 else (1.0 if t > 1.0 else t)
                    if best_hit_t is None or t < best_hit_t:
                        best_hit_t = t

            if best_hit_t is not None:
                if hit_self_t is not None and hit_self_t <= best_hit_t:
                    return False, 1e9, 0
                hit_d = acc_dist + seg_len * best_hit_t
                if allies and ally_r > 0.0 and self._ray_hits_ally_first(pts, allies, ally_r, stop_dist=hit_d):
                    return False, 1e9, 0
                return True, hit_d, seg_idx

            if hit_self_t is not None and acc_dist + seg_len * hit_self_t < 5.0 * maze.scale:
                return False, 1e9, 0

            acc_dist += seg_len
        return False, 1e9, 0

    def _find_geometric_shot(
        self,
        maze: MazeMap,
        mx: float,
        my: float,
        mang: float,
        target_enemy: dict[str, Any],
        enemies: list[dict[str, Any]],
        evx: float,
        evy: float,
        enemy_r: float,
        self_r: float,
        bullet_spd: float,
        max_dist: float,
        max_bounces: int,
        has_shield: bool,
        allies: list[dict[str, Any]] | None = None,
        ally_r: float = 0.0,
    ) -> tuple[float | None, float, int]:
        """镜像虚像法 + 走廊相邻反射面搜索最优直瞄或 1~2 跳反弹角。"""
        ex, ey = float(target_enemy["x"]), float(target_enemy["y"])
        dist = math.hypot(ex - mx, ey - my)
        lead_t = min(20.0, dist / max(bullet_spd, 1.0)) * 0.72
        lx = max(maze.wall_half + 4.0, min(maze.world_w - maze.wall_half - 4.0, ex + evx * lead_t))
        ly = max(maze.wall_half + 4.0, min(maze.world_h - maze.wall_half - 4.0, ey + evy * lead_t))

        raw_cands: list[float] = [
            vec_to_angle(lx - mx, ly - my),
            vec_to_angle(ex - mx, ey - my),
        ]

        if max_bounces >= 1:
            s = maze.scale
            mc, mr = maze.cell_of(mx, my)
            ec, er = maze.cell_of(ex, ey)
            # 双方本格及相邻一格的潜在反射墙面
            wall_xs: set[float] = set()
            for c_idx in (mc, mc + 1, ec, ec + 1, mc - 1, mc + 2):
                if 0 <= c_idx <= maze.width:
                    wall_xs.add(c_idx * s)
            wall_ys: set[float] = set()
            for r_idx in (mr, mr + 1, er, er + 1, mr - 1, mr + 2):
                if 0 <= r_idx <= maze.height:
                    wall_ys.add(r_idx * s)

            # 1 跳精确镜像虚像（静止 + 轻度提前量）
            for wx in wall_xs:
                raw_cands.append(vec_to_angle(2.0 * wx - ex - mx, ey - my))
                if abs(evx) + abs(evy) > 0.4:
                    raw_cands.append(vec_to_angle(2.0 * wx - lx - mx, ly - my))
            for wy in wall_ys:
                raw_cands.append(vec_to_angle(ex - mx, 2.0 * wy - ey - my))
                if abs(evx) + abs(evy) > 0.4:
                    raw_cands.append(vec_to_angle(lx - mx, 2.0 * wy - ly - my))

            # 2 跳角反射（正交墙面 + 走廊平行双跳）
            if max_bounces >= 2:
                local_xs = (mc * s, (mc + 1) * s)
                local_ys = (mr * s, (mr + 1) * s)
                for wx in local_xs:
                    for wy in local_ys:
                        raw_cands.append(vec_to_angle(2.0 * wx - ex - mx, 2.0 * wy - ey - my))
                # 平行双反弹（如穿过长廊两侧反射）
                if mc == ec:
                    raw_cands.append(vec_to_angle(ex - 2.0 * s - mx, ey - my))
                    raw_cands.append(vec_to_angle(ex + 2.0 * s - mx, ey - my))
                if mr == er:
                    raw_cands.append(vec_to_angle(ex - mx, ey - 2.0 * s - my))
                    raw_cands.append(vec_to_angle(ex - mx, ey + 2.0 * s - my))

        # 角度桶去重（1.2° 精度），既保证精确又保持超快速度
        seen_buckets: set[int] = set()
        candidates: list[float] = []
        for a in raw_cands:
            bkt = int(a * 0.85)
            if bkt not in seen_buckets:
                seen_buckets.add(bkt)
                candidates.append(a)

        best_ang: float | None = None
        best_score = 1e18
        best_dist = 1e9
        best_bounces = 0
        for cand in candidates:
            ok, ray_d, bnc = self._check_ray_hits_enemies_safely(
                maze, mx, my, cand, enemies, enemy_r, self_r, max_dist, max_bounces, has_shield,
                allies=allies, ally_r=ally_r,
            )
            if ok:
                turn_cost = abs(angle_diff(mang, cand)) * 2.0
                # 狙击手略微偏好干净的 0/1 跳短行程高命中弹道
                sc = ray_d + turn_cost + bnc * 16.0
                if sc < best_score:
                    best_score = sc
                    best_ang = cand
                    best_dist = ray_d
                    best_bounces = bnc
        return best_ang, best_dist, best_bounces

    # ------------------------ BFS 导航与狙击控距选点 ------------------------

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

    def _pick_sniper_vantage(
        self,
        maze: MazeMap,
        mx: float,
        my: float,
        ex: float,
        ey: float,
        has_shield: bool,
    ) -> tuple[float, float, bool]:
        """狙击手站位挑选：维持 2.5~4.5 格中远距走廊，被贴脸时顺滑后撤拉扯。"""
        scale = maze.scale
        my_idx = maze.cell_idx(mx, my)
        en_idx = maze.cell_idx(ex, ey)
        dist_from_en, _ = maze.bfs_to(en_idx)
        dist_from_me, _ = maze.bfs_to(my_idx)
        cur_en_d = dist_from_en[my_idx]
        euclid_cells = math.hypot(ex - mx, ey - my) / scale

        # 持盾时也谨慎护盾游走拉扯，绝不贸然贴脸换盾！
        ideal_min = 2.1 if has_shield else 2.5
        ideal_max = 3.8 if has_shield else 4.5
        kiting = (euclid_cells < (1.85 if has_shield else 2.25)) or (cur_en_d <= (1 if has_shield else 2))

        best_idx = my_idx
        best_score = -1e18
        n_cells = maze.width * maze.height
        for idx in range(n_cells):
            d_me = dist_from_me[idx]
            d_en = dist_from_en[idx]
            if d_me < 0 or d_en < 0 or d_me > 6:
                continue
            cx, cy = maze.cell_center(idx)
            # 远离已知雷区
            mine_pen = 0.0
            for kx, ky, _kt, _ko in self.known_mines:
                if (cx - kx) ** 2 + (cy - ky) ** 2 < (0.85 * scale) ** 2:
                    mine_pen += 90.0

            ec = math.hypot(cx - ex, cy - ey) / scale
            # 距离评分：落在 [ideal_min, ideal_max] 最高
            if ideal_min <= ec <= ideal_max:
                dist_sc = 45.0 - abs(ec - (ideal_min + ideal_max) * 0.5) * 6.0
            elif ec < ideal_min:
                dist_sc = -30.0 * (ideal_min - ec)
            else:
                dist_sc = -14.0 * (ec - ideal_max)

            # 狙击手偏好有长视线或与敌人同行/同列的走廊点，且不喜欢死胡同
            deg = len(maze.adj[idx])
            deg_bonus = 8.0 if deg >= 2 else -18.0
            los_bonus = 24.0 if maze.has_los(cx, cy, ex, ey, pad=0.0) else 0.0
            # 行或列对齐有利于走廊 1 跳切角
            rc_r, rc_c = divmod(idx, maze.width)
            ec_c, ec_r = maze.cell_of(ex, ey)
            axis_bonus = 10.0 if (rc_r == ec_r or rc_c == ec_c) else 0.0

            sc = dist_sc + deg_bonus + los_bonus + axis_bonus - d_me * 4.5 - mine_pen
            if sc > best_score:
                best_score = sc
                best_idx = idx

        gx, gy = maze.cell_center(best_idx)
        return gx, gy, kiting

    def _pick_safe_sanctuary(
        self,
        maze: MazeMap,
        mx: float,
        my: float,
        dynamic: list[list[tuple[float, float, float, float, float, float, float, float, float, float]]],
        static_lines: list[tuple[float, float, float, float, float, float]],
        static_circles: list[tuple[float, float, float, float]],
        avoid_los_pt: tuple[float, float] | None = None,
    ) -> tuple[float, float]:
        """寻找 2 步内最安全的掩体/避难格（用于胜利倒计时避开加特林残弹与破片起爆前藏墙）。"""
        my_idx = maze.cell_idx(mx, my)
        dist_me, _ = maze.bfs_to(my_idx)
        best_x, best_y = maze.cell_center(my_idx)
        best_cost = 1e18
        for idx, d in enumerate(dist_me):
            if d < 0 or d > 2:
                continue
            cx, cy = maze.cell_center(idx)
            c = d * 18.0
            for t in (2, 5, 9, 14):
                c += self._eval_pose_danger(cx, cy, t, dynamic, static_lines, static_circles) * 0.9
            if avoid_los_pt is not None:
                ax, ay = avoid_los_pt
                if maze.has_los(cx, cy, ax, ay, pad=0.0):
                    c += 260.0 - math.hypot(cx - ax, cy - ay) * 0.6
            if c < best_cost:
                best_cost = c
                best_x, best_y = cx, cy
        return best_x, best_y

    # ------------------------ 遥控导弹精准控弹 ------------------------

    def _control_rc_missile(
        self,
        maze: MazeMap,
        me: dict[str, Any],
        rc: dict[str, Any],
        enemy: dict[str, Any],
        dynamic: list[list[tuple[float, float, float, float, float, float, float, float, float, float]]],
        static_lines: list[tuple[float, float, float, float, float, float]],
        static_circles: list[tuple[float, float, float, float]],
        has_shield: bool,
        hull_r: float = 0.0,
        allies: list[dict[str, Any]] | None = None,
    ) -> dict[str, Any]:
        scale = maze.scale
        mx, my = float(me["x"]), float(me["y"])
        rx, ry = float(rc["x"]), float(rc["y"])
        rang = float(rc.get("angle", 0.0))
        rvx, rvy = float(rc.get("vx", 0.0)), float(rc.get("vy", 0.0))
        ex, ey = float(enemy["x"]), float(enemy["y"])

        imminent_self_danger = False
        for t in range(11):
            if self._eval_pose_danger(mx, my, t, dynamic, static_lines, static_circles) > 90.0:
                imminent_self_danger = True
                break
        rc_dist_me = math.hypot(rx - mx, ry - my)
        rc_heading_me = ((mx - rx) * rvx + (my - ry) * rvy) > 0.0
        rc_self_crash = rc_dist_me < 0.72 * scale and rc_heading_me

        if imminent_self_danger or rc_self_crash:
            cancel_pulse = not self.prev_fire
            return self._commit(False, False, False, False, cancel_pulse, "遥控取消保命!")

        if allies:
            for a in allies:
                ax, ay = float(a["x"]), float(a["y"])
                d_ra = math.hypot(rx - ax, ry - ay)
                heading_ally = ((ax - rx) * rvx + (ay - ry) * rvy) > 0.0
                if d_ra < 0.45 * scale or (d_ra < 0.74 * scale and heading_ally):
                    cancel_pulse = not self.prev_fire
                    return self._commit(False, False, False, False, cancel_pulse, "避让队友火力")

        pad = max(5.0, maze.wall_half + 0.13 * scale)
        rc_avoid: set[int] | None = None
        if allies:
            rc_c = maze.cell_idx(rx, ry)
            en_c = maze.cell_idx(ex, ey)
            rc_avoid = {
                maze.cell_idx(float(a["x"]), float(a["y"]))
                for a in allies
                if maze.cell_idx(float(a["x"]), float(a["y"])) not in (rc_c, en_c)
            }
        ally_rc_r = (hull_r if hull_r > 0.0 else 0.24 * scale) * 1.30
        if not allies and maze.has_los(rx, ry, ex, ey, pad=pad):
            wp_x, wp_y = ex, ey
        elif allies and maze.has_los(rx, ry, ex, ey, pad=pad) and not self._line_hits_ally(rx, ry, ex, ey, allies, ally_rc_r):
            wp_x, wp_y = ex, ey
        else:
            wp_x, wp_y, _ = self._choose_nav_waypoint(maze, rx, ry, ex, ey, pad=pad, avoid_cells=rc_avoid)

        if allies:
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

        desired_ang = vec_to_angle(wp_x - rx, wp_y - ry)
        diff = angle_diff(rang, desired_ang)
        return self._commit(False, False, diff < -5.0, diff > 5.0, False, "遥控精导穿墙")

    # ------------------------ 9 动作稳态求解（零抽搐狙击手感） ------------------------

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
                if 0.0 < fwd_d < 0.65 * scale:
                    side_d = abs(rx * (-fy) + ry * fx)
                    if side_d < 0.30 * scale:
                        vx, vy = float(b.get("vx", 0.0)), float(b.get("vy", 0.0))
                        if vx * fx + vy * fy > 0.0:
                            pen = 260.0 if fwd_d < 0.45 * scale else 95.0
                            if pen > max_pen:
                                max_pen = pen
        for p in obs.get("projectiles") or []:
            if int(p.get("owner", -1)) != my_id:
                continue
            kind = str(p.get("kind", ""))
            if kind not in ("frag", "gatling", "homing"):
                continue
            rx = float(p["x"]) - mx
            ry = float(p["y"]) - my
            fwd_d = rx * fx + ry * fy
            if 0.0 < fwd_d < 0.65 * scale:
                side_d = abs(rx * (-fy) + ry * fx)
                if side_d < 0.30 * scale:
                    vx, vy = float(p.get("vx", 0.0)), float(p.get("vy", 0.0))
                    if vx * fx + vy * fy > 0.0:
                        pen = 280.0 if fwd_d < 0.48 * scale else 110.0
                        if pen > max_pen:
                            max_pen = pen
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
        allies: list[dict[str, Any]] | None = None,
        own_ahead_pen: float = 0.0,
    ) -> tuple[bool, bool, bool, bool, float]:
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

        holding_for_aim = prefer_stand_aim and (aim_angle is not None)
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
            if (not holding_for_aim) or self.aim_hold_ticks >= 18 or self.prev_action == (0, 0) or self.no_combat_ticks >= 45:
                self.stuck_ticks += 1
        elif net_d >= 0.45 * scale or step_d >= 1.5 * unit:
            self.stuck_ticks = 0
        else:
            self.stuck_ticks = max(0, self.stuck_ticks - 2)
        self.prev_my_pos = (mx, my)

        if self.stuck_ticks >= 14 and now_danger < 18.0:
            holding_for_aim = False
            prefer_stand_aim = False

        best_move = (0, 0)
        best_cost = 1e18
        wall_pad = hull_r * (28.5 / 44.0)
        hard_wall_pad = hull_r * (12.0 / 44.0)
        start_in_wall = maze.point_hits_wall(mx, my, wall_pad)
        ccx, ccy = maze.cell_center(maze.cell_idx(mx, my))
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
        bump_pen = 6.0 if hard_unstuck else 24.0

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
                        hits_wall = maze.point_hits_wall(
                            nx, ny, hard_wall_pad if moving_to_center else wall_pad
                        )
                    else:
                        hits_wall = maze.point_hits_wall(nx, ny, wall_pad)
                    if hits_wall:
                        bumped = True
                        cost += bump_pen
                    else:
                        sx, sy = nx, ny
                if has_any_threat:
                    d_t = self._eval_pose_danger(sx, sy, t - 1, dynamic, static_lines, static_circles)
                    cost += d_t * (1.3 if t <= 3 else 0.78)

            if own_ahead_pen > 0.0 and mv > 0:
                cost += own_ahead_pen

            if has_any_threat:
                n_dyn = len(dynamic)
                for t in (7, 11, 15):
                    if t < n_dyn:
                        cost += self._eval_pose_danger(sx, sy, t, dynamic, static_lines, static_circles) * 0.45

            if maze.point_hits_wall(sx, sy, hull_r * 0.86):
                if not start_in_wall or (
                    (sx - ccx) * (sx - ccx) + (sy - ccy) * (sy - ccy)
                    >= (mx - ccx) * (mx - ccx) + (my - ccy) * (my - ccy)
                ):
                    cost += 5.0

            if allies and now_danger < 45.0:
                min_space = 0.92 * scale
                for a in allies:
                    d_a = math.hypot(sx - float(a["x"]), sy - float(a["y"]))
                    if d_a < min_space:
                        cost += (min_space - d_a) * 0.45

            if prefer_stand_aim and aim_angle is not None:
                ang_err = abs(angle_diff(ang1, aim_angle))
                # 狙击手精准稳态瞄准：使用 1-tick 朝向 ang1 彻底消除 60° 过冲锁死！
                cost += ang_err * 1.45
                if mv != 0:
                    cost += 3.2
                if tr == 0 and abs(angle_diff(mang, aim_angle)) < 4.5:
                    cost -= 2.2
            else:
                end_dist = math.hypot(nav_x - sx, nav_y - sy)
                cost += (end_dist - nav_dist) * 1.50
                diff_fwd = abs(angle_diff(ang1, nav_ang))
                diff_bwd = abs(angle_diff((ang1 + 180.0) % 360.0, nav_ang))
                # 狙击手擅长边倒车拉扯边保持炮口朝前
                if nav_dist < 1.65 * scale and diff_bwd + 12.0 < diff_fwd and not bumped:
                    cost += diff_bwd * 0.24
                else:
                    cost += diff_fwd * 0.34
                    if mv < 0 and now_danger < 20.0:
                        cost += 3.5
                if aim_angle is not None:
                    cost += abs(angle_diff(ang1, aim_angle)) * 0.34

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

            # 滞回死区：精准瞄准期缩小滞回防止卡在 6° 误差拒不微调
            if (mv, tr) == self.prev_action:
                cost -= 0.55 if holding_for_aim else 2.2
            elif tr == 0 and aim_angle is not None and abs(angle_diff(mang, aim_angle)) < 4.5:
                cost -= 1.6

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
            self.gatling_holding = False
            return self._out(False, False, False, False, False, "校准几何瞄具")

        maze = self._ensure_maze(obs)
        scale = maze.scale
        unit = scale * 0.02
        tick = int(obs.get("tick", 0))
        my_id = int(obs.get("my_id", me.get("id", 0)))
        mx, my, mang = float(me["x"]), float(me["y"]), float(me["angle"])
        tank_scale = float(me.get("tank_scale", 0.55 * scale / 100.0))
        hull_r = 44.0 * tank_scale
        enemy_hit_r = 35.0 * tank_scale
        self_hit_r = 47.0 * tank_scale
        ally_hit_r = hull_r * 1.18

        weapon = str(me.get("weapon", "bullet"))
        if weapon != "gatling":
            self.gatling_holding = False
        has_shield, shield_r, shield_left = self._get_shield_info(me, obs, my_id)
        toro_phase = self._get_el_toro_phase(me, obs, my_id)

        self._update_known_mines(obs, tick, scale)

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
            # 胜利结算 4 秒倒计时：逃离残弹密集区，前往最安全避难格优雅避弹！
            dynamic, static_lines, static_circles = self._build_threats(
                obs, maze, my_id, mx, my, hull_r, False, 0
            )
            sx, sy = self._pick_safe_sanctuary(maze, mx, my, dynamic, static_lines, static_circles)
            wp_sx, wp_sy, _ = self._choose_nav_waypoint(maze, mx, my, sx, sy, pad=hull_r * 0.88)
            own_ahead_pen = self._own_ahead_fwd_penalty(obs, my_id, mx, my, mang, scale, False)
            fwd, bwd, left, right, _ = self._select_best_motion(
                maze, mx, my, mang, wp_sx, wp_sy, None, False, dynamic, static_lines, static_circles, hull_r,
                allies=allies, own_ahead_pen=own_ahead_pen,
            )
            return self._commit(fwd, bwd, left, right, False, "优雅避弹")

        unshielded_allies = (
            [a for a in allies if not self._tank_has_shield(a, obs)] if allies else []
        )

        self._update_enemy_velocities(enemies)
        dynamic, static_lines, static_circles = self._build_threats(
            obs, maze, my_id, mx, my, hull_r, has_shield, shield_left, shield_r=shield_r
        )

        # 选定主目标敌人（FFA 优先最近威胁；2v2 略优先不被队友遮挡的敌人）
        best_enemy = min(
            enemies,
            key=lambda e: math.hypot(float(e["x"]) - mx, float(e["y"]) - my)
            + (
                1.2 * scale
                if (allies and len(enemies) > 1 and self._line_hits_ally(mx, my, float(e["x"]), float(e["y"]), allies, ally_hit_r))
                else 0.0
            ),
        )
        ex, ey = float(best_enemy["x"]), float(best_enemy["y"])
        eid = int(best_enemy.get("id", -1))
        evx, evy = self.enemy_vel.get(eid, (0.0, 0.0))
        dist_enemy = math.hypot(ex - mx, ey - my)
        ang_to_enemy = vec_to_angle(ex - mx, ey - my)
        direct_los = maze.has_los(mx, my, ex, ey, pad=0.0)
        ally_blocks_direct = bool(
            allies and direct_los and self._line_hits_ally(mx, my, ex, ey, allies, ally_hit_r)
        )

        # 遥控导弹飞行中（车体锁定）
        rc = self._get_my_rc(me, obs, my_id)
        if rc is not None:
            return self._control_rc_missile(
                maze, me, rc, best_enemy, dynamic, static_lines, static_circles, has_shield,
                hull_r=hull_r, allies=allies,
            )

        # 锁车演出期
        if self._get_my_death_ray(me, obs, my_id) is not None:
            return self._commit(False, False, False, False, False, "死光隔墙狙杀")
        if toro_phase in ("charge", "charging", "run", "running"):
            return self._commit(False, False, False, False, False, "蛮牛反制冲锋")
        if bool(me.get("control_locked", False)):
            return self._commit(False, False, False, False, False, "激光精准切角")

        # 记忆地雷避让格集合（供导航绕开雷区，不封锁当前脚下格）
        my_cell = maze.cell_idx(mx, my)
        avoid_mine_cells: set[int] = set()
        for kx, ky, kt, _ko in self.known_mines:
            if self.stuck_ticks >= 20 and (tick - kt > 500):
                continue
            if math.hypot(mx - kx, my - ky) > 0.55 * scale:
                c_idx = maze.cell_idx(kx, ky)
                if c_idx != my_cell:
                    avoid_mine_cells.add(c_idx)

        # ============ 狙击手导航策略：超时主动破局 > 优先抢箱 > 拉扯控距 ============
        aggressive_hunt = self.no_combat_ticks >= 90
        if aggressive_hunt:
            nav_goal_x, nav_goal_y = ex, ey
            is_kiting = False
            thought = "主动破局压进!"
        else:
            nav_goal_x, nav_goal_y, is_kiting = self._pick_sniper_vantage(
                maze, mx, my, ex, ey, has_shield
            )
            thought = "拉扯控距中" if is_kiting else ("护盾游走狙击" if has_shield else "寻找几何狙击位")
        chasing_crate = False

        live_b_now = int(me.get("live_bullets", 0))
        max_b_now = int(me.get("max_bullets", 5))
        mag_empty = (weapon == "bullet") and (live_b_now >= max_b_now) and (toro_phase is None)

        landed_crates = [c for c in (obs.get("crates") or []) if c.get("landed")]
        if landed_crates and (not aggressive_hunt or mag_empty):
            best_c_score = -1e9
            best_c = None
            for c in landed_crates:
                cw = str(c.get("weapon") or c.get("equip") or "")
                is_equip = bool(c.get("equip"))
                # 若已有强力远程武器，只顺路捡护盾箱
                if weapon != "bullet" and not (is_equip and cw == "shield" and not has_shield):
                    continue
                if toro_phase is not None and not is_equip:
                    continue
                val = SNIPER_CRATE_VALUE.get(cw, 60.0)
                cx, cy = float(c["x"]), float(c["y"])
                cd = math.hypot(cx - mx, cy - my)
                sc = val - (cd / scale) * 13.5
                max_cd = 4.5 * scale if mag_empty else (dist_enemy + 3.0 * scale)
                if sc > best_c_score and cd < max_cd:
                    best_c_score = sc
                    best_c = (cx, cy, cw)
            if best_c is not None and (mag_empty or not (direct_los and dist_enemy < 1.6 * scale)):
                nav_goal_x, nav_goal_y = best_c[0], best_c[1]
                chasing_crate = True
                thought = f"抢夺狙击箱" if best_c[2] in ("laser", "death_ray", "frag") else "收集战术补给"

        # 特殊近战装备/武器需要贴近一点才能发挥
        if toro_phase is not None or weapon == "gatling":
            nav_goal_x, nav_goal_y = ex, ey
            is_kiting = False

        wp_x, wp_y, bfs_steps = self._choose_nav_waypoint(
            maze, mx, my, nav_goal_x, nav_goal_y, pad=hull_r * 0.72, avoid_cells=avoid_mine_cells
        )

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
                sc = (2.2 * scale if clear_los else 0.0) + min(d_ally, 2.0 * scale) * 0.8
                if sc > best_flank_sc:
                    best_flank_sc = sc
                    best_flank = (ncx, ncy)
            if best_flank is not None:
                wp_x, wp_y = best_flank
                thought = "掩护队友走位"

        # 防贴身重叠死锁与满弹夹拉扯（带滞回锁存，杜绝控距边界前后抽搐与顶墙倒车）
        sep_enter = 0.92 * scale
        sep_exit = 1.48 * scale
        if self.sep_latch_ticks > 0:
            self.sep_latch_ticks -= 1
            if dist_enemy >= sep_exit or chasing_crate or toro_phase is not None or weapon == "mine":
                self.sep_latch_ticks = 0
                self.sep_target = None
        need_sep = (
            toro_phase is None
            and weapon != "mine"
            and not chasing_crate
            and (dist_enemy < sep_enter or (mag_empty and dist_enemy < 1.25 * scale))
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
                deg_b = 0.80 * scale if len(maze.adj[nb]) >= 2 else -1.0 * scale
                los_b = (-0.25 * scale if has_l else 0.35 * scale) if mag_empty else (0.55 * scale if has_l else 0.0)
                sc = d_ne + deg_b + los_b
                if sc > best_sep_sc:
                    best_sep_sc = sc
                    best_sep = (ncx, ncy)
            if best_sep is not None:
                self.sep_target = best_sep
                self.sep_latch_ticks = 10 if mag_empty else 14
        if self.sep_latch_ticks > 0 and self.sep_target is not None:
            wp_x, wp_y = self.sep_target
            thought = "满弹拉扯换位" if mag_empty else "拉扯控距中"

        # 卡顿滚动窗口脱困选格：仅在无弹幕威胁且连续卡顿 >= 16 帧时切向开阔邻格！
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
        if self.stuck_ticks >= 16 and safe_for_unstuck:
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
        if self.unstuck_latch_ticks > 0 and self.unstuck_target is not None and safe_for_unstuck:
            wp_x, wp_y = self.unstuck_target
            thought = "脱困绕道破局!"

        # ============ 10 种 4399 原版武器与装备火控 ============
        want_fire = False
        hold_fire = False
        aim_angle: float | None = None
        prefer_stand_aim = False

        if toro_phase is not None:
            aim_angle = ang_to_enemy
            fx, fy = angle_to_vec(mang)
            check_d = min(1.55 * scale, max(0.75 * scale, dist_enemy - 0.15 * scale))
            corridor_clear = maze.has_los(mx, my, mx + fx * check_d, my + fy * check_d, pad=hull_r * 0.72)
            ally_in_charge = bool(
                allies and self._line_hits_ally(mx, my, mx + fx * min(dist_enemy, 2.2 * scale), my + fy * min(dist_enemy, 2.2 * scale), allies, ally_hit_r)
            )
            if ally_in_charge:
                thought = "掩护队友走位"
            elif direct_los and corridor_clear and dist_enemy < 4.2 * scale:
                prefer_stand_aim = True
                if abs(angle_diff(mang, ang_to_enemy)) < 11.5:
                    want_fire = True
                    thought = "蛮牛反制冲锋"
                else:
                    thought = "蛮牛瞄准走廊"
            else:
                thought = "寻找蛮牛直道"

        elif weapon == "laser":
            aimer = self._get_my_aimer(me, obs, my_id)
            aimer_hits_enemy = False
            aimer_hits_self = False
            aimer_hits_ally = False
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
                    for e in enemies:
                        e_x, e_y = float(e["x"]), float(e["y"])
                        if point_seg_dist(e_x, e_y, ax0, ay0, ax1, ay1) < enemy_hit_r * 1.12:
                            t = max(0.0, min(1.0, ((e_x - ax0) * (ax1 - ax0) + (e_y - ay0) * (ay1 - ay0)) * inv_l2))
                            if enemy_t is None or t < enemy_t:
                                enemy_t = t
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
                thought = "激光精准切角"
            else:
                cur_ok, _, cur_bnc = self._check_ray_hits_enemies_safely(
                    maze, mx, my, mang, enemies, enemy_hit_r * 1.0, self_hit_r, 10.5 * scale, 2, False,
                    allies=allies, ally_r=ally_hit_r,
                )
                if cur_ok and not aimer_hits_self and not aimer_hits_ally:
                    want_fire = True
                    prefer_stand_aim = True
                    aim_angle = mang
                    thought = "激光精准切角"
                else:
                    shot_ang, _, _bnc = self._find_geometric_shot(
                        maze, mx, my, mang, best_enemy, enemies, evx * 0.35, evy * 0.35,
                        enemy_hit_r, self_hit_r, 70.0 * unit, 10.5 * scale, 2, False,
                        allies=allies, ally_r=ally_hit_r,
                    )
                    if shot_ang is not None:
                        aim_angle = shot_ang
                        if abs(angle_diff(mang, shot_ang)) <= 5.2:
                            prefer_stand_aim = False
                        else:
                            prefer_stand_aim = abs(angle_diff(mang, shot_ang)) < 50.0
                        thought = "激光精准切角"
                    elif aimer_hits_ally or ally_blocks_direct:
                        thought = "避让队友火力"
                    else:
                        aim_angle = ang_to_enemy
                        thought = "激光寻角切入"

        elif weapon == "frag":
            my_frag = self._get_my_frag(me, obs, my_id)
            if my_frag is not None:
                fx, fy = float(my_frag["x"]), float(my_frag["y"])
                fvx, fvy = float(my_frag.get("vx", 0.0)), float(my_frag.get("vy", 0.0))
                can_det = bool(my_frag.get("can_detonate", True))
                d_fm = math.hypot(fx - mx, fy - my)
                los_fm = maze.has_los(fx, fy, mx, my, pad=0.0)
                # 40 枚破片直线威力极强：即使有护盾也绝不贴脸引爆自伤！必须隔墙或远距再起爆！
                self_safe = (not los_fm) or d_fm > 3.2 * scale
                allies_safe = True
                if unshielded_allies:
                    for a in unshielded_allies:
                        ax, ay = float(a["x"]), float(a["y"])
                        if math.hypot(fx - ax, fy - ay) <= 2.2 * scale and maze.has_los(fx, fy, ax, ay, pad=0.0):
                            allies_safe = False
                            break
                if los_fm and d_fm < 3.2 * scale:
                    sx, sy = self._pick_safe_sanctuary(
                        maze, mx, my, dynamic, static_lines, static_circles, avoid_los_pt=(fx, fy)
                    )
                    wp_x, wp_y, _ = self._choose_nav_waypoint(maze, mx, my, sx, sy, pad=hull_r * 0.88)
                enemy_ready = False
                if can_det and self_safe:
                    for e in enemies:
                        e_x, e_y = float(e["x"]), float(e["y"])
                        d_fe = math.hypot(fx - e_x, fy - e_y)
                        if d_fe < 2.25 * scale and maze.has_los(fx, fy, e_x, e_y, pad=0.0):
                            passing = ((e_x - fx) * fvx + (e_y - fy) * fvy) <= 0.0
                            if d_fe < 1.52 * scale or passing:
                                enemy_ready = True
                                break
                    if enemy_ready and allies_safe:
                        want_fire = True
                        thought = "破片几何空爆!"
                if not want_fire:
                    if enemy_ready and not allies_safe:
                        thought = "避让队友火力"
                    else:
                        thought = "躲掩体待起爆" if los_fm else "测算破片起爆点"
            else:
                shot_ang, _, bnc = self._find_geometric_shot(
                    maze, mx, my, mang, best_enemy, enemies, evx, evy,
                    enemy_hit_r * 1.45, self_hit_r, 4.5 * unit, 8.8 * scale, 2, False,
                    allies=allies, ally_r=ally_hit_r,
                )
                # 直视距离过近（< 1.95 格）无论是否有盾均先撤出直走廊或找反弹角，绝不贴脸炸毁护盾/自杀！
                too_close_direct = direct_los and bnc == 0 and dist_enemy < 1.95 * scale
                if shot_ang is not None and not too_close_direct:
                    aim_angle = shot_ang
                    prefer_stand_aim = abs(angle_diff(mang, shot_ang)) < 38.0
                    if abs(angle_diff(mang, shot_ang)) < 8.0:
                        want_fire = True
                        thought = "几何一跳反弹!" if bnc >= 1 else "发射破片狙击弹"
                elif ally_blocks_direct:
                    thought = "避让队友火力"
                elif too_close_direct:
                    sx, sy = self._pick_safe_sanctuary(
                        maze, mx, my, dynamic, static_lines, static_circles, avoid_los_pt=(ex, ey)
                    )
                    wp_x, wp_y, _ = self._choose_nav_waypoint(maze, mx, my, sx, sy, pad=hull_r * 0.88)
                    thought = "拉扯控距中"
                elif direct_los:
                    aim_angle = ang_to_enemy

        elif weapon == "gatling":
            gat = me.get("gatling") or {}
            gat_spinning = bool(gat.get("spinning"))
            gat_raw_active = bool(gat.get("active"))
            warmup_left = int(gat.get("warmup_left", 0))
            shots_left = int(gat.get("shots_left", 20))
            gat_spindown = (shots_left <= 0) or (gat_raw_active and (not gat_spinning) and warmup_left == 0)
            gat_active = (not gat_spindown) and (
                gat_raw_active or gat_spinning or warmup_left > 0 or self.gatling_holding
            )
            gat_ally_r = ally_hit_r * 1.12
            shot_ang, _, _ = self._find_geometric_shot(
                maze, mx, my, mang, best_enemy, enemies, evx, evy,
                enemy_hit_r * 1.35, self_hit_r, 5.5 * unit, 6.8 * scale, 1, False,
                allies=allies, ally_r=gat_ally_r,
            )
            aim_angle = shot_ang if shot_ang is not None else (ang_to_enemy if (direct_los and not ally_blocks_direct) else None)
            fx, fy = angle_to_vec(mang)
            wall_in_face = not maze.has_los(mx, my, mx + fx * 0.62 * scale, my + fy * 0.62 * scale, pad=3.0)
            now_d0 = self._eval_pose_danger(mx, my, 0, dynamic, static_lines, static_circles)
            now_d2 = self._eval_pose_danger(mx, my, 2, dynamic, static_lines, static_circles)
            gat_ally_blocked = bool(
                allies and (
                    self._angle_hits_ally_first(maze, mx, my, mang, enemies, enemy_hit_r, allies, gat_ally_r, 6.2 * scale, 1)
                    or self._angle_hits_ally_first(maze, mx, my, (mang - 6.0) % 360.0, enemies, enemy_hit_r, allies, ally_hit_r, 4.5 * scale, 0)
                    or self._angle_hits_ally_first(maze, mx, my, (mang + 6.0) % 360.0, enemies, enemy_hit_r, allies, ally_hit_r, 4.5 * scale, 0)
                )
            )

            if gat_spindown:
                # 停转冷却期（shots_left==0）：立即松手让武器切回普通弹，自由移动/侧移避险！
                want_fire = False
                hold_fire = False
                self.gatling_holding = False
                prefer_stand_aim = False
                thought = "加特林冷却换位"
            elif gat_active:
                if gat_ally_blocked:
                    self.gatling_holding = False
                    thought = "避让队友火力"
                elif warmup_left > 0:
                    if not wall_in_face and now_d0 < 85.0:
                        want_fire = True
                        hold_fire = True
                        self.gatling_holding = True
                        prefer_stand_aim = aim_angle is not None
                        thought = "加特林预热锁敌"
                    else:
                        self.gatling_holding = False
                        thought = "优雅避弹"
                elif not wall_in_face and max(now_d0, now_d2) < 58.0 and shots_left > 13:
                    want_fire = True
                    hold_fire = True
                    self.gatling_holding = True
                    prefer_stand_aim = (aim_angle is not None) and (now_d2 < 28.0)
                    thought = "精准压枪扫射"
                else:
                    want_fire = False
                    hold_fire = False
                    self.gatling_holding = False
                    thought = "优雅避弹"
            else:
                self.gatling_holding = False
                if shot_ang is not None and not wall_in_face:
                    prefer_stand_aim = abs(angle_diff(mang, shot_ang)) < 55.0
                    cur_gat_ok, _, _ = self._check_ray_hits_enemies_safely(
                        maze, mx, my, mang, enemies, enemy_hit_r * 1.4, self_hit_r, 6.2 * scale, 1, False,
                        allies=allies, ally_r=gat_ally_r,
                    )
                    if abs(angle_diff(mang, shot_ang)) < 11.0 and cur_gat_ok and not gat_ally_blocked:
                        want_fire = True
                        hold_fire = True
                        self.gatling_holding = True
                        thought = "加特林预热锁敌"
                    elif gat_ally_blocked:
                        thought = "避让队友火力"
                    else:
                        thought = "加特林对准走廊"
                elif ally_blocks_direct or gat_ally_blocked:
                    thought = "避让队友火力"

        elif weapon == "homing":
            desired = ang_to_enemy if (direct_los and not ally_blocks_direct) else vec_to_angle(wp_x - mx, wp_y - my)
            aim_angle = desired
            fx, fy = angle_to_vec(mang)
            muzzle_clear = maze.has_los(mx, my, mx + fx * 0.95 * scale, my + fy * 0.95 * scale, pad=5.0)
            homing_ally_blocked = False
            if muzzle_clear and abs(angle_diff(mang, desired)) < 22.0 and dist_enemy > 1.15 * scale:
                # 预演 45 帧盲飞折线：既要远离自身，也不能反弹折返穿过自己或队友！
                pts = maze.trace_bounce_ray(
                    mx + fx * 0.28125 * scale, my + fy * 0.28125 * scale,
                    fx, fy, 4.5 * unit * 45.0, max_bounces=4
                )
                end_x, end_y = pts[-1]
                self_bounce = any(
                    point_seg_dist(mx, my, pts[i][0], pts[i][1], pts[i + 1][0], pts[i + 1][1]) < self_hit_r * 1.15
                    for i in range(1, len(pts) - 1)
                )
                ally_in_homing = bool(
                    allies and (
                        self._line_hits_ally(mx, my, mx + fx * 0.28125 * scale, my + fy * 0.28125 * scale, allies, ally_hit_r)
                        or self._ray_hits_ally_first(pts, allies, ally_hit_r)
                        or min(math.hypot(end_x - float(a["x"]), end_y - float(a["y"])) for a in allies)
                        <= min(math.hypot(end_x - float(e["x"]), end_y - float(e["y"])) for e in enemies)
                    )
                )
                if ally_in_homing:
                    homing_ally_blocked = True
                elif (not self_bounce) and math.hypot(end_x - mx, end_y - my) > 1.45 * scale:
                    want_fire = True
                    thought = "长廊追踪齐射"
            if not want_fire:
                thought = "避让队友火力" if (homing_ally_blocked or ally_blocks_direct) else ("拉扯控距中" if is_kiting else "校准追踪发射角")

        elif weapon == "remote":
            desired = ang_to_enemy if (direct_los and not ally_blocks_direct) else vec_to_angle(wp_x - mx, wp_y - my)
            aim_angle = desired
            fx, fy = angle_to_vec(mang)
            muzzle_clear = maze.has_los(mx, my, mx + fx * 0.75 * scale, my + fy * 0.75 * scale, pad=5.0)
            ally_blocks_rc = bool(
                allies and self._angle_hits_ally_first(maze, mx, my, mang, enemies, enemy_hit_r, allies, ally_hit_r, 2.2 * scale, 1)
            )
            safe_to_lock = (
                (not ally_blocks_rc)
                and self._eval_pose_danger(mx, my, 0, dynamic, static_lines, static_circles) < 25.0
                and self._eval_pose_danger(mx, my, 4, dynamic, static_lines, static_circles) < 25.0
            )
            if ally_blocks_rc:
                thought = "避让队友火力"
            elif muzzle_clear and safe_to_lock and abs(angle_diff(mang, desired)) < 30.0:
                want_fire = True
                thought = "遥控精导穿墙"
            else:
                thought = "寻位发射遥控弹"

        elif weapon == "death_ray":
            lead_x = max(maze.wall_half + 4.0, min(maze.world_w - maze.wall_half - 4.0, ex + evx * 6.5))
            lead_y = max(maze.wall_half + 4.0, min(maze.world_h - maze.wall_half - 4.0, ey + evy * 6.5))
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
                for t in range(0, 12, 2):
                    if self._eval_pose_danger(mx, my, t, dynamic, static_lines, static_circles) > 85.0:
                        safe_for_charge = False
                        break
            if dr_ally_blocked:
                thought = "避让队友火力"
            elif safe_for_charge and abs(angle_diff(mang, dr_ang)) < 5.8:
                want_fire = True
                thought = "死光隔墙狙杀"
            else:
                thought = "死光隔墙狙杀"

        elif weapon == "mine":
            mines_left = int(me.get("mines_left", 0))
            cell_deg = len(maze.adj[my_cell])
            far_from_old = all(
                math.hypot(mx - kx, my - ky) > 1.05 * scale for kx, ky, _, _ in self.known_mines
            )
            far_from_allies = (not allies) or all(
                math.hypot(mx - float(a["x"]), my - float(a["y"])) > 0.95 * scale for a in allies
            )
            fx_m, fy_m = angle_to_vec(mang)
            rear_clear = maze.has_los(
                mx, my, mx - fx_m * 0.56 * scale, my - fy_m * 0.56 * scale, pad=3.0
            )
            wp_ang_m = vec_to_angle(wp_x - mx, wp_y - my)
            moving_away = abs(angle_diff(mang, wp_ang_m)) < 65.0
            if (
                mines_left > 0
                and cell_deg >= 2
                and rear_clear
                and moving_away
                and tick - self.last_mine_tick >= 16
                and far_from_old
                and far_from_allies
                and (dist_enemy < 5.2 * scale or bfs_steps <= 6 or tick > 25)
            ):
                want_fire = True
                thought = "退路暗布防线"
            elif not far_from_allies:
                thought = "掩护队友走位"
            else:
                thought = "主动破局压进!" if aggressive_hunt else ("拉扯控距中" if is_kiting else "撤离路线布雷")

        else:
            # 普通弹：狙击手王牌——1~2 跳几何反射狙击 + 破盾节奏点射！
            live_b = int(me.get("live_bullets", 0))
            max_b = int(me.get("max_bullets", 5))
            enemy_has_sh = self._tank_has_shield(best_enemy, obs)
            min_gap = 12 if (enemy_has_sh and live_b >= 2) else 4
            cadence_ok = live_b == 0 or tick - self.last_bullet_tick >= min_gap or (not enemy_has_sh and dist_enemy < 1.5 * scale)
            if live_b < max_b and cadence_ok:
                cur_hit, _, cur_bnc = self._check_ray_hits_enemies_safely(
                    maze, mx, my, mang, enemies, enemy_hit_r * 1.02, self_hit_r, 8.2 * scale, 2, False,
                    allies=unshielded_allies, ally_r=ally_hit_r,
                )
                if cur_hit:
                    want_fire = True
                    if cur_bnc >= 2:
                        thought = "几何二跳神狙!"
                    elif cur_bnc == 1:
                        thought = "几何一跳反弹!"
                    else:
                        thought = "长廊精准点射"
                else:
                    shot_ang, _, bnc = self._find_geometric_shot(
                        maze, mx, my, mang, best_enemy, enemies, evx, evy,
                        enemy_hit_r, self_hit_r, 4.5 * unit, 8.0 * scale, 2, False,
                        allies=unshielded_allies, ally_r=ally_hit_r,
                    )
                    if shot_ang is not None and (not chasing_crate or dist_enemy < 3.0 * scale):
                        aim_angle = shot_ang
                        # 距离合适时停稳瞄准，避免抽搐；被贴脸时边拉扯边打
                        if not is_kiting and abs(angle_diff(mang, shot_ang)) < 42.0:
                            prefer_stand_aim = True
                        if abs(angle_diff(mang, shot_ang)) < 5.8:
                            want_fire = True
                            if bnc >= 2:
                                thought = "几何二跳神狙!"
                            elif bnc == 1:
                                thought = "几何一跳反弹!"
                            else:
                                thought = "长廊精准点射"
                        elif bnc >= 1:
                            thought = "几何一跳反弹!"
                    elif ally_blocks_direct:
                        thought = "避让队友火力"

        # 2v2 最终友军火力安全兜底
        if want_fire and allies and toro_phase is None and weapon not in ("mine", "death_ray"):
            if not (weapon == "frag" and self._get_my_frag(me, obs, my_id) is not None):
                chk_allies = unshielded_allies if weapon == "bullet" else allies
                if chk_allies and self._angle_hits_ally_first(
                    maze, mx, my, mang, enemies, enemy_hit_r, chk_allies, ally_hit_r, 8.2 * scale, 2
                ):
                    want_fire = False
                    hold_fire = False
                    self.gatling_holding = False
                    thought = "避让队友火力"

        # ============ 9 动作避险与控距机动 ============
        own_ahead_pen = self._own_ahead_fwd_penalty(obs, my_id, mx, my, mang, scale, False)
        fwd, bwd, left, right, now_danger = self._select_best_motion(
            maze,
            mx,
            my,
            mang,
            wp_x,
            wp_y,
            aim_angle,
            prefer_stand_aim and (
                self._eval_pose_danger(mx, my, 0, dynamic, static_lines, static_circles) < 35.0
            ),
            dynamic,
            static_lines,
            static_circles,
            hull_r,
            allies=allies,
            own_ahead_pen=own_ahead_pen,
        )

        if now_danger > 50.0 and not want_fire:
            thought = "护盾游走避弹" if has_shield else "优雅避弹"

        fire_cmd = want_fire if hold_fire else (want_fire and not self.prev_fire)
        # 发弹当帧物理护栏：tank.advance 先于 Bullet::fire 执行，绝不边前进/甩尾边射弹追撞炮口（即使持盾也不浪费盾格）！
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
        if fire_cmd and weapon == "mine":
            fx, fy = angle_to_vec(mang)
            drop_x = max(maze.wall_half + 4.0, min(maze.world_w - maze.wall_half - 4.0, mx - fx * 0.38 * scale))
            drop_y = max(maze.wall_half + 4.0, min(maze.world_h - maze.wall_half - 4.0, my - fy * 0.38 * scale))
            self.known_mines.append((drop_x, drop_y, tick, my_id))
            self.last_mine_tick = tick
        elif fire_cmd and weapon == "bullet" and toro_phase is None:
            self.last_bullet_tick = tick

        if fire_cmd and weapon != "mine":
            self.no_combat_ticks = 0
        else:
            self.no_combat_ticks += 1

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
    for stream in (sys.stdin, sys.stdout):
        if hasattr(stream, "reconfigure"):
            try:
                stream.reconfigure(encoding="utf-8", errors="replace")
            except Exception:
                pass
    bot = Sniper4399Bot()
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
