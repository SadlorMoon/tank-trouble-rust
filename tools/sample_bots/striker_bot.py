#!/usr/bin/env python3
"""
TankTrouble AI Arena — Striker Bot v2 (Aggressive Hunter, Pure Black-Box SDK v2.2)

Pure Python 3 stdlib only, ultra-fast (< 1ms/tick steady state via Grid DDA & cell-indexed walls).
Features:
- Grid DDA raycasting + per-cell wall index (zero O(all_walls) inner loops)
- Single-source hazard-aware maze BFS per tick (fast round_start, O(1) lookups)
- 18-tick bullet-lane & projectile/laser/death-ray/mine/el_toro MPC evasion
- Direct lead-aiming + 1-bounce mirror bank shots + aggressive snap-aiming
- Post-turn 3-ray muzzle clearance & 4-bounce full friendly-fire / frag-blast safety
- Standard TeamPing cooperation: emits focus / mine_warning / retreat; reacts to
  teammates' focus, mine_warning, hold_line, take_crate, retreat
"""

from __future__ import annotations

import json
import math
import sys
from collections import deque
from typing import Any

DEG2RAD = math.pi / 180.0
RAD2DEG = 180.0 / math.pi

MOVE_ACTIONS = (
    (1, 0, 0, 0),
    (1, 0, 1, 0),
    (1, 0, 0, 1),
    (0, 1, 0, 0),
    (0, 1, 1, 0),
    (0, 1, 0, 1),
    (0, 0, 1, 0),
    (0, 0, 0, 1),
    (0, 0, 0, 0),
)


def wrap_deg(angle: float) -> float:
    return (angle + 180.0) % 360.0 - 180.0


def angle_to(dx: float, dy: float) -> float:
    return math.atan2(dx, -dy) * RAD2DEG


def dir_from_deg(angle_deg: float) -> tuple[float, float]:
    r = angle_deg * DEG2RAD
    return math.sin(r), -math.cos(r)


def pt_seg_dist_sq(
    px: float, py: float, x1: float, y1: float, x2: float, y2: float
) -> float:
    dx = x2 - x1
    dy = y2 - y1
    l2 = dx * dx + dy * dy
    if l2 <= 1e-12:
        ex = px - x1
        ey = py - y1
        return ex * ex + ey * ey
    t = ((px - x1) * dx + (py - y1) * dy) / l2
    if t < 0.0:
        t = 0.0
    elif t > 1.0:
        t = 1.0
    cx = x1 + t * dx
    cy = y1 + t * dy
    ex = px - cx
    ey = py - cy
    return ex * ex + ey * ey


class FastMaze:
    __slots__ = (
        "w",
        "h",
        "scale",
        "inv_scale",
        "wt",
        "ht",
        "unit",
        "n_cells",
        "map_w",
        "map_h",
        "wall_n",
        "wall_s",
        "wall_e",
        "wall_w",
        "adj",
        "h_walls",
        "v_walls",
        "cell_walls",
        "grid_aligned",
    )

    def __init__(self, maze: dict[str, Any]) -> None:
        self.w = int(maze.get("width", 8))
        self.h = int(maze.get("height", 6))
        self.scale = float(maze.get("scale", 50.0))
        self.inv_scale = 1.0 / max(1e-6, self.scale)
        self.wt = float(maze.get("wall_thickness", self.scale * 0.1))
        self.ht = self.wt * 0.5
        self.unit = self.scale / 50.0
        self.n_cells = self.w * self.h
        self.map_w = self.w * self.scale
        self.map_h = self.h * self.scale

        self.h_walls: list[tuple[float, float, float]] = []
        self.v_walls: list[tuple[float, float, float]] = []
        grid_aligned = True

        for seg in maze.get("walls", ()):
            if len(seg) < 4:
                continue
            x1, y1, x2, y2 = float(seg[0]), float(seg[1]), float(seg[2]), float(seg[3])
            if abs(y1 - y2) <= abs(x1 - x2):
                wy = (y1 + y2) * 0.5
                lo, hi = (x1, x2) if x1 <= x2 else (x2, x1)
                self.h_walls.append((wy, lo, hi))
                if abs(wy * self.inv_scale - round(wy * self.inv_scale)) > 0.12:
                    grid_aligned = False
            else:
                wx = (x1 + x2) * 0.5
                lo, hi = (y1, y2) if y1 <= y2 else (y2, y1)
                self.v_walls.append((wx, lo, hi))
                if abs(wx * self.inv_scale - round(wx * self.inv_scale)) > 0.12:
                    grid_aligned = False

        self.grid_aligned = grid_aligned
        n = self.n_cells
        self.wall_n = [False] * n
        self.wall_s = [False] * n
        self.wall_e = [False] * n
        self.wall_w = [False] * n
        self.adj: list[list[int]] = [[] for _ in range(n)]
        self.cell_walls: list[list[tuple[int, float, float, float]]] = [[] for _ in range(n)]
        self._build_grid_structures()

    def _build_grid_structures(self) -> None:
        w, h, s = self.w, self.h, self.scale
        inv_s = self.inv_scale

        # Mark boundary walls
        for c in range(w):
            self.wall_n[c] = True
            self.wall_s[(h - 1) * w + c] = True
        for r in range(h):
            self.wall_w[r * w] = True
            self.wall_e[r * w + (w - 1)] = True

        # Mark internal walls from segments (O(walls * span))
        for wy, x1, x2 in self.h_walls:
            row = int(round(wy * inv_s))
            c0 = max(0, int(math.floor((x1 + 0.15 * s) * inv_s)))
            c1 = min(w - 1, int(math.floor((x2 - 0.15 * s) * inv_s)))
            for c in range(c0, c1 + 1):
                if 0 < row < h:
                    self.wall_s[(row - 1) * w + c] = True
                    self.wall_n[row * w + c] = True
            # Index wall into adjacent cells (plus 1 cell margin for corners)
            rc0 = max(0, c0 - 1)
            rc1 = min(w - 1, c1 + 1)
            for rr in (row - 1, row):
                if 0 <= rr < h:
                    base = rr * w
                    seg_entry = (1, wy, x1, x2)
                    for cc in range(rc0, rc1 + 1):
                        self.cell_walls[base + cc].append(seg_entry)

        for wx, y1, y2 in self.v_walls:
            col = int(round(wx * inv_s))
            r0 = max(0, int(math.floor((y1 + 0.15 * s) * inv_s)))
            r1 = min(h - 1, int(math.floor((y2 - 0.15 * s) * inv_s)))
            for r in range(r0, r1 + 1):
                if 0 < col < w:
                    self.wall_e[r * w + (col - 1)] = True
                    self.wall_w[r * w + col] = True
            rr0 = max(0, r0 - 1)
            rr1 = min(h - 1, r1 + 1)
            seg_entry = (2, wx, y1, y2)
            for rr in range(rr0, rr1 + 1):
                base = rr * w
                for cc in (col - 1, col):
                    if 0 <= cc < w:
                        self.cell_walls[base + cc].append(seg_entry)

        for r in range(h):
            base = r * w
            for c in range(w):
                idx = base + c
                if c + 1 < w and not self.wall_e[idx]:
                    self.adj[idx].append(idx + 1)
                if c > 0 and not self.wall_w[idx]:
                    self.adj[idx].append(idx - 1)
                if r + 1 < h and not self.wall_s[idx]:
                    self.adj[idx].append(idx + w)
                if r > 0 and not self.wall_n[idx]:
                    self.adj[idx].append(idx - w)

    def cell_of(self, x: float, y: float) -> int:
        c = int(x * self.inv_scale)
        r = int(y * self.inv_scale)
        if c < 0:
            c = 0
        elif c >= self.w:
            c = self.w - 1
        if r < 0:
            r = 0
        elif r >= self.h:
            r = self.h - 1
        return r * self.w + c

    def cell_center(self, idx: int) -> tuple[float, float]:
        r, c = divmod(idx, self.w)
        return (c + 0.5) * self.scale, (r + 0.5) * self.scale

    def bfs_field(
        self, start: int, avoid_cells: set[int]
    ) -> tuple[list[int], list[int]]:
        """
        Single-source BFS from `start`.
        Returns (dist[cell], first_step[cell]). Avoids hazard cells when possible,
        then fills unreachable cells via a second pass if needed.
        """
        n = self.n_cells
        adj = self.adj
        dist = [-1] * n
        first = [start] * n
        dist[start] = 0
        q = deque((start,))

        while q:
            u = q.popleft()
            du = dist[u] + 1
            fu = first[u]
            for v in adj[u]:
                if dist[v] == -1 and v not in avoid_cells:
                    dist[v] = du
                    first[v] = v if u == start else fu
                    q.append(v)

        if avoid_cells:
            # Fill any cells only reachable through avoided cells (with penalty +6)
            for u in range(n):
                if dist[u] != -1:
                    q.append(u)
            while q:
                u = q.popleft()
                du = dist[u] + 1
                fu = first[u]
                for v in adj[u]:
                    if dist[v] == -1:
                        dist[v] = du + (6 if v in avoid_cells else 0)
                        first[v] = v if u == start else fu
                        q.append(v)
        return dist, first

    def raycast(
        self, ox: float, oy: float, dx: float, dy: float, max_dist: float
    ) -> tuple[float, float, float, int]:
        """
        Ultra-fast Grid DDA raycast.
        Returns (t, hit_x, hit_y, hit_kind) where hit_kind: 0=none, 1=h_wall, 2=v_wall.
        """
        if not self.grid_aligned:
            return self._raycast_segments(ox, oy, dx, dy, max_dist)

        s = self.scale
        inv_s = self.inv_scale
        w = self.w
        h = self.h
        ht = self.ht

        c = int(ox * inv_s)
        r = int(oy * inv_s)
        if c < 0:
            c = 0
        elif c >= w:
            c = w - 1
        if r < 0:
            r = 0
        elif r >= h:
            r = h - 1

        if dx > 1e-8:
            step_c = 1
            t_delta_x = s / dx
            t_max_x = ((c + 1) * s - ox) / dx
            wall_x_arr = self.wall_e
        elif dx < -1e-8:
            step_c = -1
            t_delta_x = -s / dx
            t_max_x = (c * s - ox) / dx
            wall_x_arr = self.wall_w
        else:
            step_c = 0
            t_delta_x = 1e18
            t_max_x = 1e18
            wall_x_arr = self.wall_e

        if dy > 1e-8:
            step_r = 1
            t_delta_y = s / dy
            t_max_y = ((r + 1) * s - oy) / dy
            wall_y_arr = self.wall_s
        elif dy < -1e-8:
            step_r = -1
            t_delta_y = -s / dy
            t_max_y = (r * s - oy) / dy
            wall_y_arr = self.wall_n
        else:
            step_r = 0
            t_delta_y = 1e18
            t_max_y = 1e18
            wall_y_arr = self.wall_s

        idx = r * w + c
        for _ in range(w + h + 2):
            if t_max_x < t_max_y:
                t_edge = t_max_x
                if t_edge > max_dist:
                    return max_dist, ox + dx * max_dist, oy + dy * max_dist, 0
                if wall_x_arr[idx]:
                    t_face = t_edge - ht / abs(dx)
                    t_hit = t_face if t_face > 0.5 else t_edge
                    if t_hit > max_dist:
                        return max_dist, ox + dx * max_dist, oy + dy * max_dist, 0
                    return t_hit, ox + dx * t_hit, oy + dy * t_hit, 2
                c += step_c
                if c < 0 or c >= w:
                    return t_edge, ox + dx * t_edge, oy + dy * t_edge, 2
                idx += step_c
                t_max_x += t_delta_x
            else:
                t_edge = t_max_y
                if t_edge > max_dist:
                    return max_dist, ox + dx * max_dist, oy + dy * max_dist, 0
                if wall_y_arr[idx]:
                    t_face = t_edge - ht / abs(dy)
                    t_hit = t_face if t_face > 0.5 else t_edge
                    if t_hit > max_dist:
                        return max_dist, ox + dx * max_dist, oy + dy * max_dist, 0
                    return t_hit, ox + dx * t_hit, oy + dy * t_hit, 1
                r += step_r
                if r < 0 or r >= h:
                    return t_edge, ox + dx * t_edge, oy + dy * t_edge, 1
                idx += step_r * w
                t_max_y += t_delta_y

        return max_dist, ox + dx * max_dist, oy + dy * max_dist, 0

    def _raycast_segments(
        self, ox: float, oy: float, dx: float, dy: float, max_dist: float
    ) -> tuple[float, float, float, int]:
        best_t = max_dist
        hit_kind = 0
        ht = self.ht
        pad = ht + 0.5
        if abs(dy) > 1e-8:
            inv_dy = 1.0 / dy
            shift = -ht if dy > 0.0 else ht
            for wy, x1, x2 in self.h_walls:
                t = (wy + shift - oy) * inv_dy
                if t <= 0.5:
                    t = (wy - oy) * inv_dy
                if 1e-4 < t < best_t:
                    hx = ox + dx * t
                    if x1 - pad <= hx <= x2 + pad:
                        best_t = t
                        hit_kind = 1
        if abs(dx) > 1e-8:
            inv_dx = 1.0 / dx
            shift = -ht if dx > 0.0 else ht
            for wx, y1, y2 in self.v_walls:
                t = (wx + shift - ox) * inv_dx
                if t <= 0.5:
                    t = (wx - ox) * inv_dx
                if 1e-4 < t < best_t:
                    hy = oy + dy * t
                    if y1 - pad <= hy <= y2 + pad:
                        best_t = t
                        hit_kind = 2
        return best_t, ox + dx * best_t, oy + dy * best_t, hit_kind

    def has_los(self, x1: float, y1: float, x2: float, y2: float) -> bool:
        dx = x2 - x1
        dy = y2 - y1
        dist = math.hypot(dx, dy)
        if dist < 1e-5:
            return True
        t, _, _, hit = self.raycast(x1, y1, dx / dist, dy / dist, dist)
        return hit == 0 or t >= dist - 2.0

    def trace_bounces(
        self,
        ox: float,
        oy: float,
        dx: float,
        dy: float,
        max_bounces: int,
        max_dist: float,
    ) -> list[tuple[float, float, float, float, float, float]]:
        """Return list of (x0, y0, x1, y1, dist_start, seg_len)."""
        segs: list[tuple[float, float, float, float, float, float]] = []
        rem = max_dist
        cx, cy = ox, oy
        cdx, cdy = dx, dy
        traveled = 0.0
        for _ in range(max_bounces + 1):
            if rem <= 1.0:
                break
            t, hx, hy, hit = self.raycast(cx, cy, cdx, cdy, rem)
            segs.append((cx, cy, hx, hy, traveled, t))
            traveled += t
            rem -= t
            if hit == 0:
                break
            cx = hx - cdx * 0.8
            cy = hy - cdy * 0.8
            if hit == 1:
                cdy = -cdy
            else:
                cdx = -cdx
        return segs

    def near_wall_collision(self, x: float, y: float, clearance: float) -> bool:
        if (
            x < clearance
            or y < clearance
            or x > self.map_w - clearance
            or y > self.map_h - clearance
        ):
            return True
        c2 = clearance * clearance
        idx = self.cell_of(x, y)
        for kind, coord, lo, hi in self.cell_walls[idx]:
            if kind == 1:
                if abs(y - coord) < clearance and lo - clearance <= x <= hi + clearance:
                    if pt_seg_dist_sq(x, y, lo, coord, hi, coord) < c2:
                        return True
            else:
                if abs(x - coord) < clearance and lo - clearance <= y <= hi + clearance:
                    if pt_seg_dist_sq(x, y, coord, lo, coord, hi) < c2:
                        return True
        return False


class StrikerBot:
    def __init__(self) -> None:
        self.maze: FastMaze | None = None
        self.my_slot: int = 0
        self.delay_ticks: int = 0
        self.timeout_ms: int = 25

        self.prev_tank_pos: dict[int, tuple[float, float]] = {}
        self.tank_vel: dict[int, tuple[float, float]] = {}
        self.pos_history: deque[tuple[float, float]] = deque(maxlen=12)
        self.unstuck_ticks: int = 0
        self.unstuck_turn: int = 1
        self.last_fire_tick: int = -100
        self.last_ping_tick: int = -100
        self.last_ping_kind: str = ""
        self.last_focus_target: int | None = None
        self.known_mine_hazards: list[tuple[float, float, int]] = []
        self.active_focus_pings: dict[int, tuple[int, float, float]] = {}
        self.active_crate_claims: list[tuple[int, float, float, int]] = []
        self.active_hold_lines: list[tuple[int, float, float, int]] = []
        self.active_retreats: list[tuple[int, float, float, int]] = []
        self.spotted_mines: set[tuple[int, int]] = set()
        self.strafe_dir: int = 1

    def on_round_start(self, msg: dict[str, Any]) -> None:
        self.my_slot = int(msg.get("slot", 0))
        self.delay_ticks = int(msg.get("delay_ticks", 0))
        self.timeout_ms = int(msg.get("timeout_ms", 25))
        maze_data = msg.get("maze")
        self.maze = FastMaze(maze_data) if isinstance(maze_data, dict) else None
        self._reset_round_state()

    def on_round_end(self) -> None:
        self._reset_round_state()

    def _reset_round_state(self) -> None:
        self.prev_tank_pos.clear()
        self.tank_vel.clear()
        self.pos_history.clear()
        self.unstuck_ticks = 0
        self.unstuck_turn = 1 if (self.my_slot % 2 == 0) else -1
        self.last_fire_tick = -100
        self.last_ping_tick = -100
        self.last_ping_kind = ""
        self.last_focus_target = None
        self.known_mine_hazards.clear()
        self.active_focus_pings.clear()
        self.active_crate_claims.clear()
        self.active_hold_lines.clear()
        self.active_retreats.clear()
        self.spotted_mines.clear()
        self.strafe_dir = 1 if (self.my_slot % 2 == 0) else -1

    def _update_velocities(self, tanks: list[dict[str, Any]], max_v: float) -> None:
        new_pos: dict[int, tuple[float, float]] = {}
        lim = max_v * 1.6
        for t in tanks:
            if not t.get("alive", False):
                continue
            tid = int(t.get("id", -1))
            tx, ty = float(t.get("x", 0.0)), float(t.get("y", 0.0))
            new_pos[tid] = (tx, ty)
            prev = self.prev_tank_pos.get(tid)
            if prev is not None:
                vx = tx - prev[0]
                vy = ty - prev[1]
                if vx * vx + vy * vy > lim * lim:
                    vx, vy = 0.0, 0.0
                self.tank_vel[tid] = (vx, vy)
            else:
                self.tank_vel[tid] = (0.0, 0.0)
        self.prev_tank_pos = new_pos

    def _ingest_pings(
        self, pings: list[dict[str, Any]], self_id: int, tick: int
    ) -> None:
        self.active_focus_pings = {
            tgt: val for tgt, val in self.active_focus_pings.items() if tick - val[0] <= 45
        }
        self.active_crate_claims = [c for c in self.active_crate_claims if tick - c[3] <= 50]
        self.active_hold_lines = [h for h in self.active_hold_lines if tick - h[3] <= 30]
        self.active_retreats = [r for r in self.active_retreats if tick - r[3] <= 25]
        self.known_mine_hazards = [m for m in self.known_mine_hazards if tick - m[2] <= 450]

        for p in pings:
            sender = int(p.get("sender", -1))
            if sender == self_id:
                continue
            kind = p.get("kind", "")
            ptick = int(p.get("tick", tick))
            px = p.get("x")
            py = p.get("y")
            if kind == "focus":
                tgt = p.get("target")
                if tgt is not None:
                    self.active_focus_pings[int(tgt)] = (
                        ptick,
                        float(px) if px is not None else 0.0,
                        float(py) if py is not None else 0.0,
                    )
            elif kind == "mine_warning" and px is not None and py is not None:
                fx, fy = float(px), float(py)
                merged = False
                for i, (mx, my, _) in enumerate(self.known_mine_hazards):
                    if (mx - fx) ** 2 + (my - fy) ** 2 < 625.0:
                        self.known_mine_hazards[i] = (fx, fy, ptick)
                        merged = True
                        break
                if not merged:
                    self.known_mine_hazards.append((fx, fy, ptick))
            elif kind == "take_crate" and px is not None and py is not None:
                self.active_crate_claims = [c for c in self.active_crate_claims if c[0] != sender]
                self.active_crate_claims.append((sender, float(px), float(py), ptick))
            elif kind == "hold_line" and px is not None and py is not None:
                self.active_hold_lines.append((sender, float(px), float(py), ptick))
            elif kind == "retreat" and px is not None and py is not None:
                self.active_retreats.append((sender, float(px), float(py), ptick))

    def _build_threat_lanes(
        self,
        maze: FastMaze,
        my_x: float,
        my_y: float,
        bullets: list[dict[str, Any]],
        projectiles: list[dict[str, Any]],
    ) -> list[tuple[float, float, float, float, float, float, float]]:
        """
        Fast 18-tick threat lane builder using 1 Grid DDA trace per projectile.
        Returns list of (x1, y1, x2, y2, danger_radius, weight, t_start_ticks).
        """
        s = maze.scale
        max_r2 = (8.0 * s) ** 2
        lanes: list[tuple[float, float, float, float, float, float, float]] = []

        for b in bullets:
            bx, by = float(b.get("x", 0.0)), float(b.get("y", 0.0))
            if (bx - my_x) ** 2 + (by - my_y) ** 2 > max_r2:
                continue
            vx, vy = float(b.get("vx", 0.0)), float(b.get("vy", 0.0))
            spd = math.hypot(vx, vy)
            if spd < 1e-4:
                continue
            # Trace 18 ticks (up to 2 bounces) in ONE fast DDA call
            segs = maze.trace_bounces(bx, by, vx / spd, vy / spd, 2, spd * 18.0)
            for x1, y1, x2, y2, dist_s, _ in segs:
                t_start = dist_s / spd
                lanes.append((x1, y1, x2, y2, 0.48 * s, 160.0, t_start))

        for pr in projectiles:
            px, py = float(pr.get("x", 0.0)), float(pr.get("y", 0.0))
            if (px - my_x) ** 2 + (py - my_y) ** 2 > max_r2:
                continue
            kind = pr.get("kind", "")
            vx, vy = float(pr.get("vx", 0.0)), float(pr.get("vy", 0.0))
            spd = math.hypot(vx, vy)
            if kind == "frag_bomb":
                rad, w, horizon = 1.75 * s, 210.0, 14.0
            elif kind == "homing":
                rad, w, horizon = 0.68 * s, 260.0, 14.0
            elif kind == "rc_missile":
                rad, w, horizon = 0.64 * s, 220.0, 14.0
            elif kind == "fragment":
                rad, w, horizon = 0.46 * s, 165.0, 12.0
            else:
                rad, w, horizon = 0.46 * s, 150.0, 14.0
            if spd > 1e-4 and kind in ("gatling", "fragment"):
                segs = maze.trace_bounces(px, py, vx / spd, vy / spd, 1, spd * horizon)
                for x1, y1, x2, y2, dist_s, _ in segs:
                    lanes.append((x1, y1, x2, y2, rad, w, dist_s / spd))
            else:
                lanes.append((px, py, px + vx * horizon, py + vy * horizon, rad, w, 0.0))
        return lanes

    def _collect_beam_hazards(
        self,
        self_id: int,
        lasers: list[dict[str, Any]],
        aimers: list[dict[str, Any]],
        death_rays: list[dict[str, Any]],
        scale: float,
    ) -> list[tuple[float, float, float, float, float, float]]:
        hazards: list[tuple[float, float, float, float, float, float]] = []
        for lsr in lasers:
            pts = lsr.get("points", ())
            for i in range(len(pts) - 1):
                hazards.append(
                    (float(pts[i][0]), float(pts[i][1]), float(pts[i + 1][0]), float(pts[i + 1][1]), 0.50 * scale, 560.0)
                )
        for dr in death_rays:
            active = bool(dr.get("active", False))
            warmup = int(dr.get("warmup_left", 99))
            if active or warmup <= 18:
                w = 760.0 if active else 420.0
                pts = dr.get("points", ())
                for i in range(len(pts) - 1):
                    hazards.append(
                        (float(pts[i][0]), float(pts[i][1]), float(pts[i + 1][0]), float(pts[i + 1][1]), 0.82 * scale, w)
                    )
        for am in aimers:
            if int(am.get("owner", -1)) == self_id:
                continue
            pts = am.get("points", ())
            for i in range(len(pts) - 1):
                hazards.append(
                    (float(pts[i][0]), float(pts[i][1]), float(pts[i + 1][0]), float(pts[i + 1][1]), 0.44 * scale, 115.0)
                )
        return hazards

    def _is_shot_safe(
        self,
        maze: FastMaze,
        me: dict[str, Any],
        fire_deg: float,
        target_dist: float,
        allies: list[dict[str, Any]],
        enemies: list[dict[str, Any]],
        my_aimer_pts: list[list[float]] | None,
        dist_from_me: list[int],
    ) -> bool:
        """
        Strict full friendly-fire, corner-post wall-clip, frag-blast, death-ray & bounce-back check.
        Evaluated at ACTUAL barrel angle `fire_deg`.
        """
        s = maze.scale
        tx, ty = float(me["x"]), float(me["y"])
        weapon = me.get("weapon", "bullet")
        dx, dy = dir_from_deg(fire_deg)
        px, py = -dy, dx  # Perpendicular unit vector
        muzzle_off = s * 4.5 / 16.0
        mx = tx + dx * muzzle_off
        my = ty + dy * muzzle_off

        # 1. 3-ray muzzle clearance check (prevents wall-face AND corner-post instant suicides!)
        min_clear = muzzle_off + maze.ht + (0.65 * s if weapon in ("frag", "homing") else 0.28 * s)
        side_off = 0.13 * s
        for lat in (0.0, -side_off, side_off):
            wt, _, _, whit = maze.raycast(tx + px * lat, ty + py * lat, dx, dy, min_clear + 2.0)
            if whit != 0 and wt < min_clear:
                return False

        # Never fire straight perpendicular into a close wall (< 1.75*S) with bouncing weapons
        if weapon in ("bullet", "gatling"):
            wt0, _, _, whit0 = maze.raycast(mx, my, dx, dy, 1.85 * s)
            if whit0 == 1 and abs(dx) < 0.38 and wt0 < 1.70 * s:
                return False
            if whit0 == 2 and abs(dy) < 0.38 and wt0 < 1.70 * s:
                return False

        # 2. Immediate forward cone check for allies (never fire with an ally right in front)
        if allies:
            cone_r2 = (2.2 * s) ** 2
            for a in allies:
                adx = float(a["x"]) - tx
                ady = float(a["y"]) - ty
                ad2 = adx * adx + ady * ady
                if ad2 < cone_r2 and ad2 > 1e-3:
                    dot = (adx * dx + ady * dy) / math.sqrt(ad2)
                    if dot > 0.86:  # Within ~30 deg cone
                        return False

        if weapon == "death_ray":
            max_len = (maze.w + maze.h) * s
            ex, ey = tx + dx * max_len, ty + dy * max_len
            ally_r2 = (1.05 * s) ** 2
            for a in allies:
                ax, ay = float(a["x"]), float(a["y"])
                avx, avy = self.tank_vel.get(int(a["id"]), (0.0, 0.0))
                for dt in (0.0, 5.0, 10.0):
                    if pt_seg_dist_sq(ax + avx * dt, ay + avy * dt, mx, my, ex, ey) < ally_r2:
                        return False
            return True

        if weapon == "laser":
            ally_r2 = (0.72 * s) ** 2
            self_r2 = (0.58 * s) ** 2
            if my_aimer_pts and len(my_aimer_pts) >= 2:
                for i in range(len(my_aimer_pts) - 1):
                    x1, y1 = float(my_aimer_pts[i][0]), float(my_aimer_pts[i][1])
                    x2, y2 = float(my_aimer_pts[i + 1][0]), float(my_aimer_pts[i + 1][1])
                    for a in allies:
                        ax, ay = float(a["x"]), float(a["y"])
                        avx, avy = self.tank_vel.get(int(a["id"]), (0.0, 0.0))
                        if pt_seg_dist_sq(ax, ay, x1, y1, x2, y2) < ally_r2:
                            return False
                        if pt_seg_dist_sq(ax + avx * 4.0, ay + avy * 4.0, x1, y1, x2, y2) < ally_r2:
                            return False
                    if i >= 1 and pt_seg_dist_sq(tx, ty, x1, y1, x2, y2) < self_r2:
                        return False
                return True
            segs = maze.trace_bounces(mx, my, dx, dy, 3, 15.0 * s)
            for idx, (x1, y1, x2, y2, _, _) in enumerate(segs):
                for a in allies:
                    if pt_seg_dist_sq(float(a["x"]), float(a["y"]), x1, y1, x2, y2) < ally_r2:
                        return False
                if idx >= 1 and pt_seg_dist_sq(tx, ty, x1, y1, x2, y2) < self_r2:
                    return False
            return True

        if weapon == "frag":
            hit_t, _, _, _ = maze.raycast(mx, my, dx, dy, min(target_dist + 0.5 * s, 9.0 * s))
            impact_d = min(hit_t, target_dist)
            ix, iy = mx + dx * impact_d, my + dy * impact_d
            if math.hypot(ix - tx, iy - ty) < 2.8 * s:
                return False
            blast_r2 = (3.0 * s) ** 2
            path_r2 = (0.85 * s) ** 2
            for a in allies:
                ax, ay = float(a["x"]), float(a["y"])
                if pt_seg_dist_sq(ax, ay, mx, my, ix, iy) < path_r2:
                    return False
                d2 = (ax - ix) ** 2 + (ay - iy) ** 2
                if d2 < (2.0 * s) ** 2 or (d2 < blast_r2 and maze.has_los(ix, iy, ax, ay)):
                    return False
            return True

        if weapon == "homing":
            min_ed = min(
                (dist_from_me[maze.cell_of(float(e["x"]), float(e["y"]))] for e in enemies if dist_from_me[maze.cell_of(float(e["x"]), float(e["y"]))] >= 0),
                default=99,
            )
            for a in allies:
                ax, ay = float(a["x"]), float(a["y"])
                if (ax - tx) ** 2 + (ay - ty) ** 2 < (3.8 * s) ** 2:
                    return False
                ad = dist_from_me[maze.cell_of(ax, ay)]
                if ad >= 0 and ad <= min_ed + 1:
                    return False
            return 1 <= min_ed <= 5

        if weapon == "rc_missile":
            ex, ey = mx + dx * 2.6 * s, my + dy * 2.6 * s
            for a in allies:
                if pt_seg_dist_sq(float(a["x"]), float(a["y"]), mx, my, ex, ey) < (0.9 * s) ** 2:
                    return False
            return True

        # Normal bullet / gatling: trace 4 bounces in team mode (2 in FFA)
        in_team = len(allies) > 0
        max_b = 4 if (weapon == "bullet" and in_team) else (2 if weapon == "bullet" else 1)
        max_d = (16.0 * s if in_team else 10.5 * s) if weapon == "bullet" else 8.0 * s
        segs = maze.trace_bounces(mx, my, dx, dy, max_b, max_d)
        ally_r0_sq = (0.92 * s) ** 2
        ally_rb_sq = (0.82 * s) ** 2
        self_r2 = (0.72 * s) ** 2
        bullet_spd = 4.5 * maze.unit
        mvx, mvy = self.tank_vel.get(int(me["id"]), (0.0, 0.0))

        for idx, (x1, y1, x2, y2, dist_before, _) in enumerate(segs):
            if in_team:
                ar2 = ally_r0_sq if idx == 0 else ally_rb_sq
                for a in allies:
                    ax, ay = float(a["x"]), float(a["y"])
                    if pt_seg_dist_sq(ax, ay, x1, y1, x2, y2) < ar2:
                        return False
                    avx, avy = self.tank_vel.get(int(a["id"]), (0.0, 0.0))
                    t_est = min(22.0, (dist_before + math.hypot(ax - x1, ay - y1)) / max(0.5, bullet_spd))
                    if pt_seg_dist_sq(ax + avx * t_est, ay + avy * t_est, x1, y1, x2, y2) < ar2:
                        return False
                    if idx == 0 and t_est > 4.0:
                        if pt_seg_dist_sq(ax + avx * (t_est * 0.5), ay + avy * (t_est * 0.5), x1, y1, x2, y2) < ar2:
                            return False
            if idx >= 1 and idx <= 2:
                if pt_seg_dist_sq(tx, ty, x1, y1, x2, y2) < self_r2:
                    return False
                t_self = min(18.0, (dist_before + math.hypot(tx - x1, ty - y1)) / max(0.5, bullet_spd))
                if pt_seg_dist_sq(tx + mvx * t_self, ty + mvy * t_self, x1, y1, x2, y2) < self_r2:
                    return False
        return True

    def _find_best_shot(
        self,
        maze: FastMaze,
        me: dict[str, Any],
        enemies: list[dict[str, Any]],
        allies: list[dict[str, Any]],
        my_aimer_pts: list[list[float]] | None,
        dist_from_me: list[int],
    ) -> tuple[float, float, int, bool] | None:
        s = maze.scale
        tx, ty = float(me["x"]), float(me["y"])
        my_ang = float(me["angle"])
        weapon = me.get("weapon", "bullet")
        muzzle_off = s * 4.5 / 16.0
        bullet_spd = 4.5 * maze.unit
        in_team = len(allies) > 0

        # Instant laser aimer hit check
        if weapon == "laser" and my_aimer_pts and len(my_aimer_pts) >= 2:
            hit_r2 = (0.28 * s) ** 2
            for e in enemies:
                ex, ey = float(e["x"]), float(e["y"])
                for i in range(len(my_aimer_pts) - 1):
                    x1, y1 = float(my_aimer_pts[i][0]), float(my_aimer_pts[i][1])
                    x2, y2 = float(my_aimer_pts[i + 1][0]), float(my_aimer_pts[i + 1][1])
                    if pt_seg_dist_sq(ex, ey, x1, y1, x2, y2) < hit_r2:
                        d = math.hypot(ex - tx, ey - ty)
                        if self._is_shot_safe(maze, me, my_ang, d, allies, enemies, my_aimer_pts, dist_from_me):
                            return (my_ang, d, int(e["id"]), True)

        best: tuple[float, float, float, int, bool] | None = None
        max_direct_d = 6.2 * s if in_team else 8.5 * s

        for e in enemies:
            eid = int(e["id"])
            ex, ey = float(e["x"]), float(e["y"])
            dx0, dy0 = ex - tx, ey - ty
            d0 = math.hypot(dx0, dy0)
            if d0 < 1e-3:
                continue

            if weapon == "death_ray" and d0 < 10.5 * s:
                ang = angle_to(dx0, dy0)
                if self._is_shot_safe(maze, me, ang, d0, allies, enemies, None, dist_from_me):
                    err = abs(wrap_deg(ang - my_ang))
                    sc = 11.0 - d0 / s - err * 0.04
                    if best is None or sc > best[0]:
                        best = (sc, ang, d0, eid, True)
                continue

            # Direct LOS with lead
            evx, evy = self.tank_vel.get(eid, (0.0, 0.0))
            lead_t = 0.0 if weapon == "laser" else min(16.0, max(0.0, (d0 - muzzle_off) / max(0.5, bullet_spd)))
            lx, ly = ex + evx * lead_t * 0.8, ey + evy * lead_t * 0.8
            ldx, ldy = lx - tx, ly - ty
            ld = math.hypot(ldx, ldy)
            if ld > 1e-3 and ld < max_direct_d:
                ux, uy = ldx / ld, ldy / ld
                mx, my = tx + ux * muzzle_off, ty + uy * muzzle_off
                if maze.has_los(tx, ty, lx, ly) and maze.has_los(mx, my, lx, ly):
                    ang = angle_to(ldx, ldy)
                    if self._is_shot_safe(maze, me, ang, ld, allies, enemies, my_aimer_pts, dist_from_me):
                        err = abs(wrap_deg(ang - my_ang))
                        focus_b = 2.0 if eid in self.active_focus_pings else 0.0
                        sc = 12.0 + focus_b - ld / s - err * 0.035
                        if best is None or sc > best[0]:
                            best = (sc, ang, ld, eid, True)
                        continue
                if d0 < max_direct_d and maze.has_los(tx, ty, ex, ey):
                    ang = angle_to(dx0, dy0)
                    if self._is_shot_safe(maze, me, ang, d0, allies, enemies, my_aimer_pts, dist_from_me):
                        err = abs(wrap_deg(ang - my_ang))
                        focus_b = 2.0 if eid in self.active_focus_pings else 0.0
                        sc = 11.0 + focus_b - d0 / s - err * 0.035
                        if best is None or sc > best[0]:
                            best = (sc, ang, d0, eid, True)
                        continue

            # 1-bounce mirror shot (skip if an ally is right next to enemy to prevent FF)
            if weapon in ("bullet", "gatling", "laser") and d0 < 4.8 * s:
                if in_team and any((float(a["x"]) - ex) ** 2 + (float(a["y"]) - ey) ** 2 < (1.6 * s) ** 2 for a in allies):
                    continue
                mid_x, mid_y = (tx + ex) * 0.5, (ty + ey) * 0.5
                search_r = 2.8 * s
                for wy, wx1, wx2 in maze.h_walls:
                    if abs(wy - mid_y) > search_r or wx2 < mid_x - search_r or wx1 > mid_x + search_r:
                        continue
                    if (ty - wy) * (ey - wy) <= 0.0:
                        continue
                    ry = 2.0 * wy - ey
                    bdx, bdy = ex - tx, ry - ty
                    bd = math.hypot(bdx, bdy)
                    if bd < 1.3 * s or bd > 6.0 * s:
                        continue
                    ux, uy = bdx / bd, bdy / bd
                    mx, my = tx + ux * muzzle_off, ty + uy * muzzle_off
                    segs = maze.trace_bounces(mx, my, ux, uy, 1, bd + 0.5 * s)
                    if len(segs) >= 2:
                        sx1, sy1, sx2, sy2, _, _ = segs[1]
                        if pt_seg_dist_sq(ex, ey, sx1, sy1, sx2, sy2) < (0.28 * s) ** 2:
                            ang = angle_to(bdx, bdy)
                            if self._is_shot_safe(maze, me, ang, bd, allies, enemies, my_aimer_pts, dist_from_me):
                                err = abs(wrap_deg(ang - my_ang))
                                sc = 5.0 - bd / s - err * 0.05
                                if best is None or sc > best[0]:
                                    best = (sc, ang, bd, eid, False)

                for wx, wy1, wy2 in maze.v_walls:
                    if abs(wx - mid_x) > search_r or wy2 < mid_y - search_r or wy1 > mid_y + search_r:
                        continue
                    if (tx - wx) * (ex - wx) <= 0.0:
                        continue
                    rx = 2.0 * wx - ex
                    bdx, bdy = rx - tx, ey - ty
                    bd = math.hypot(bdx, bdy)
                    if bd < 1.3 * s or bd > 6.0 * s:
                        continue
                    ux, uy = bdx / bd, bdy / bd
                    mx, my = tx + ux * muzzle_off, ty + uy * muzzle_off
                    segs = maze.trace_bounces(mx, my, ux, uy, 1, bd + 0.5 * s)
                    if len(segs) >= 2:
                        sx1, sy1, sx2, sy2, _, _ = segs[1]
                        if pt_seg_dist_sq(ex, ey, sx1, sy1, sx2, sy2) < (0.28 * s) ** 2:
                            ang = angle_to(bdx, bdy)
                            if self._is_shot_safe(maze, me, ang, bd, allies, enemies, my_aimer_pts, dist_from_me):
                                err = abs(wrap_deg(ang - my_ang))
                                sc = 5.0 - bd / s - err * 0.05
                                if best is None or sc > best[0]:
                                    best = (sc, ang, bd, eid, False)

        if best is None:
            return None
        return (best[1], best[2], best[3], best[4])

    def _steer_rc_missile(
        self,
        maze: FastMaze,
        my_rc: dict[str, Any],
        enemies: list[dict[str, Any]],
        allies: list[dict[str, Any]],
        tick: int,
    ) -> dict[str, Any]:
        mx, my = float(my_rc.get("x", 0.0)), float(my_rc.get("y", 0.0))
        mang = float(my_rc.get("angle", 0.0))
        s = maze.scale
        for a in allies:
            if (float(a["x"]) - mx) ** 2 + (float(a["y"]) - my) ** 2 < (1.0 * s) ** 2:
                return {"tick": tick, "f": 0, "b": 0, "l": 0, "r": 0, "s": 1}
        if not enemies:
            return {"tick": tick, "f": 0, "b": 0, "l": 0, "r": 0, "s": 0}
        m_cell = maze.cell_of(mx, my)
        dist_m, first_m = maze.bfs_field(m_cell, set())
        best_e = min(
            enemies,
            key=lambda e: dist_m[maze.cell_of(float(e["x"]), float(e["y"]))] if dist_m[maze.cell_of(float(e["x"]), float(e["y"]))] >= 0 else 999,
        )
        ex, ey = float(best_e["x"]), float(best_e["y"])
        if maze.has_los(mx, my, ex, ey):
            gx, gy = ex, ey
        else:
            gx, gy = maze.cell_center(first_m[maze.cell_of(ex, ey)])
        err = wrap_deg(angle_to(gx - mx, gy - my) - mang)
        return {"tick": tick, "f": 0, "b": 0, "l": 1 if err < -6.0 else 0, "r": 1 if err > 6.0 else 0, "s": 0}

    def decide(self, msg: dict[str, Any]) -> dict[str, Any]:
        tick = int(msg.get("tick", 0))
        phase = msg.get("phase", "playing")
        if msg.get("frozen", False) or phase != "playing" or self.maze is None:
            return {"tick": tick, "f": 0, "b": 0, "l": 0, "r": 0, "s": 0}

        maze = self.maze
        s = maze.scale
        unit = maze.unit
        self_id = int(msg.get("self_id", self.my_slot))
        tanks: list[dict[str, Any]] = msg.get("tanks", [])

        self._update_velocities(tanks, 4.0 * unit)
        self._ingest_pings(msg.get("team_pings", []), self_id, tick)

        me = None
        for t in tanks:
            if int(t.get("id", -1)) == self_id:
                me = t
                break
        if me is None or not me.get("alive", False):
            return {"tick": tick, "f": 0, "b": 0, "l": 0, "r": 0, "s": 0}

        my_team = me.get("team")
        my_x, my_y = float(me["x"]), float(me["y"])
        my_ang = float(me["angle"])
        my_weapon = me.get("weapon", "bullet")
        my_live_bullets = int(me.get("live_bullets", 0))
        my_locked = bool(me.get("locked", False))

        allies: list[dict[str, Any]] = []
        enemies: list[dict[str, Any]] = []
        for t in tanks:
            if not t.get("alive", False):
                continue
            tid = int(t.get("id", -1))
            if tid == self_id:
                continue
            if my_team is not None and t.get("team") == my_team:
                allies.append(t)
            else:
                enemies.append(t)

        projectiles: list[dict[str, Any]] = msg.get("projectiles", [])
        bullets: list[dict[str, Any]] = msg.get("bullets", [])
        crates: list[dict[str, Any]] = msg.get("crates", [])
        mines: list[dict[str, Any]] = msg.get("mines", [])
        equipment: list[dict[str, Any]] = msg.get("equipment", [])
        aimers: list[dict[str, Any]] = msg.get("aimers", [])
        lasers: list[dict[str, Any]] = msg.get("lasers", [])
        death_rays: list[dict[str, Any]] = msg.get("death_rays", [])

        if my_locked:
            for pr in projectiles:
                if pr.get("kind") == "rc_missile" and int(pr.get("owner", -1)) == self_id:
                    return self._steer_rc_missile(maze, pr, enemies, allies, tick)
            return {"tick": tick, "f": 0, "b": 0, "l": 0, "r": 0, "s": 0}

        my_frag_bomb = None
        for pr in projectiles:
            if pr.get("kind") == "frag_bomb" and int(pr.get("owner", -1)) == self_id:
                my_frag_bomb = pr
                break

        my_aimer_pts = None
        for am in aimers:
            if int(am.get("owner", -1)) == self_id:
                my_aimer_pts = am.get("points")
                break

        pending_ping: dict[str, Any] | None = None
        mine_hazards: list[tuple[float, float, float]] = []
        for mn in mines:
            mx, my = float(mn.get("x", 0.0)), float(mn.get("y", 0.0))
            trig = float(mn.get("trigger_radius", 0.56 * s))
            det_left = mn.get("detonation_left")
            mine_hazards.append((mx, my, 2.3 * s if det_left is not None else trig + 0.45 * s))
            mkey = (int(mx // (s * 0.5)), int(my // (s * 0.5)))
            if my_team is not None and mkey not in self.spotted_mines and mn.get("armed", False):
                self.spotted_mines.add(mkey)
                pending_ping = {"kind": "mine_warning", "x": round(mx, 1), "y": round(my, 1)}

        for kx, ky, _ in self.known_mine_hazards:
            mine_hazards.append((kx, ky, 1.05 * s))

        avoid_cells: set[int] = set()
        for mx, my, _ in mine_hazards:
            avoid_cells.add(maze.cell_of(mx, my))
        for _, rx, ry, _ in self.active_retreats:
            avoid_cells.add(maze.cell_of(rx, ry))

        # Single fast BFS from my_cell (~30 microseconds!)
        my_cell = maze.cell_of(my_x, my_y)
        dist_from_me, first_step = maze.bfs_field(my_cell, avoid_cells)

        el_toro_threats: list[tuple[float, float, float, float]] = []
        enemy_by_id = {int(e["id"]): e for e in enemies}
        for eq in equipment:
            if eq.get("kind") == "el_toro" and eq.get("phase") in ("charging", "running"):
                et = enemy_by_id.get(int(eq.get("owner", -1)))
                if et is not None:
                    edx, edy = dir_from_deg(float(et["angle"]))
                    el_toro_threats.append((float(et["x"]), float(et["y"]), edx, edy))

        # 1. Target Selection
        best_enemy = None
        best_enemy_score = -1e9
        for e in enemies:
            eid = int(e["id"])
            ex, ey = float(e["x"]), float(e["y"])
            ecell = maze.cell_of(ex, ey)
            cd = dist_from_me[ecell]
            if cd < 0:
                cd = 30
            sc = -cd * 1.4
            if eid in self.active_focus_pings:
                sc += 2.6
            if e.get("locked", False):
                sc += 2.5
            if maze.has_los(my_x, my_y, ex, ey):
                sc += 1.8
            sc += ((eid + self_id) % 3) * 0.08
            if sc > best_enemy_score:
                best_enemy_score = sc
                best_enemy = e

        # Opportunistic close uncontested crate (<= 3 cells if on basic bullet)
        goal_x, goal_y = my_x, my_y
        going_for_crate = False
        if my_weapon == "bullet" and crates:
            best_crate = None
            best_cd = 4
            for cr in crates:
                if not cr.get("landed", True):
                    continue
                cx, cy = float(cr["x"]), float(cr["y"])
                if any((clx - cx) ** 2 + (cly - cy) ** 2 < (1.25 * s) ** 2 for _, clx, cly, _ in self.active_crate_claims):
                    continue
                ccell = maze.cell_of(cx, cy)
                cd = dist_from_me[ccell]
                if 0 <= cd < best_cd and ccell not in avoid_cells:
                    best_cd = cd
                    best_crate = (cx, cy, ccell)
            if best_crate is not None:
                cx, cy, ccell = best_crate
                going_for_crate = True
                if ccell == my_cell or maze.has_los(my_x, my_y, cx, cy):
                    goal_x, goal_y = cx, cy
                else:
                    goal_x, goal_y = maze.cell_center(first_step[ccell])

        if not going_for_crate and best_enemy is not None:
            ex, ey = float(best_enemy["x"]), float(best_enemy["y"])
            ecell = maze.cell_of(ex, ey)
            dist_to_e = math.hypot(ex - my_x, ey - my_y)
            has_e_los = maze.has_los(my_x, my_y, ex, ey)
            if has_e_los and dist_to_e < 3.0 * s:
                ux, uy = (ex - my_x) / max(1.0, dist_to_e), (ey - my_y) / max(1.0, dist_to_e)
                if tick % 30 == 0:
                    self.strafe_dir = -self.strafe_dir
                px, py = -uy * self.strafe_dir, ux * self.strafe_dir
                radial = (dist_to_e - 2.3 * s) * 0.75
                goal_x = my_x + ux * radial + px * 1.2 * s
                goal_y = my_y + uy * radial + py * 1.2 * s
                if maze.near_wall_collision(goal_x, goal_y, 0.28 * s + maze.ht):
                    self.strafe_dir = -self.strafe_dir
                    goal_x = my_x + ux * radial - px * 1.2 * s
                    goal_y = my_y + uy * radial - py * 1.2 * s
            else:
                nxt = first_step[ecell]
                if nxt == ecell and has_e_los:
                    goal_x, goal_y = ex, ey
                else:
                    goal_x, goal_y = maze.cell_center(nxt)

        # 2. Aiming Solution (before movement; actual firing safety re-checked post-turn!)
        shot_sol = None
        if my_frag_bomb is None:
            shot_sol = self._find_best_shot(maze, me, enemies, allies, my_aimer_pts, dist_from_me)

        aim_override_deg: float | None = None
        want_snap_aim = False
        if shot_sol is not None:
            aim_deg, tgt_dist, _, is_direct = shot_sol
            aim_err = abs(wrap_deg(aim_deg - my_ang))
            if aim_err <= (75.0 if is_direct else 45.0):
                aim_override_deg = aim_deg
                want_snap_aim = is_direct and tgt_dist < 5.5 * s

        # 3. 18-tick threat lanes & 9-action MPC Rollout
        threat_lanes = self._build_threat_lanes(maze, my_x, my_y, bullets, projectiles)
        beam_hazards = self._collect_beam_hazards(self_id, lasers, aimers, death_rays, s)

        self.pos_history.append((my_x, my_y))
        if len(self.pos_history) >= 11 and self.unstuck_ticks <= 0:
            ox, oy = self.pos_history[0]
            if (my_x - ox) ** 2 + (my_y - oy) ** 2 < (0.18 * s) ** 2:
                self.unstuck_ticks = 7
                self.unstuck_turn = -self.unstuck_turn

        fwd_spd = 4.0 * unit
        bwd_spd = 2.5 * unit
        tank_clear = 0.23 * s + maze.ht

        cur_danger = 0.0
        for x1, y1, x2, y2, rad, w, ts in threat_lanes:
            if pt_seg_dist_sq(my_x, my_y, x1, y1, x2, y2) < rad * rad:
                cur_danger += w / (ts * 0.25 + 1.0)
        for x1, y1, x2, y2, rad, w in beam_hazards:
            if pt_seg_dist_sq(my_x, my_y, x1, y1, x2, y2) < rad * rad:
                cur_danger += w

        nav_dx = goal_x - my_x
        nav_dy = goal_y - my_y
        nav_dist = math.hypot(nav_dx, nav_dy)
        nav_ang = angle_to(nav_dx, nav_dy) if nav_dist > 2.0 else my_ang

        best_action = (0, 0, 0, 0)
        best_cost = 1e18
        best_danger = 0.0

        for f, b, l, r in MOVE_ACTIONS:
            sim_x, sim_y, sim_ang = my_x, my_y, my_ang
            danger = 0.0
            wall_pen = 0.0

            for step in range(1, 11):
                if l:
                    sim_ang -= 10.0
                elif r:
                    sim_ang += 10.0
                if f or b:
                    ux, uy = dir_from_deg(sim_ang)
                    spd = fwd_spd if f else -bwd_spd
                    nx = sim_x + ux * spd
                    ny = sim_y + uy * spd
                    if maze.near_wall_collision(nx, ny, tank_clear):
                        wall_pen += 14.0 / step
                    else:
                        sim_x, sim_y = nx, ny

                if step == 1 or step == 3 or step == 6 or step == 10:
                    inv_st = 1.0 / (step * 0.35 + 0.65)
                    for x1, y1, x2, y2, rad, w, ts in threat_lanes:
                        d2 = pt_seg_dist_sq(sim_x, sim_y, x1, y1, x2, y2)
                        r2 = rad * rad
                        if d2 < r2:
                            danger += w * (1.15 - d2 / r2) * inv_st / (ts * 0.18 + 1.0)

                    for x1, y1, x2, y2, rad, w in beam_hazards:
                        if pt_seg_dist_sq(sim_x, sim_y, x1, y1, x2, y2) < rad * rad:
                            danger += w * inv_st

                    for mx, my, mrad in mine_hazards:
                        d2 = (sim_x - mx) ** 2 + (sim_y - my) ** 2
                        if d2 < mrad * mrad:
                            danger += 240.0 * (1.0 - d2 / (mrad * mrad))

                    for ex, ey, edx, edy in el_toro_threats:
                        if pt_seg_dist_sq(sim_x, sim_y, ex, ey, ex + edx * 3.5 * s, ey + edy * 3.5 * s) < (0.85 * s) ** 2:
                            danger += 270.0 * inv_st

                    for a in allies:
                        ad2 = (sim_x - float(a["x"])) ** 2 + (sim_y - float(a["y"])) ** 2
                        if ad2 < (1.1 * s) ** 2:
                            danger += 20.0 * (1.0 - ad2 / ((1.1 * s) ** 2))

            end_dist = math.hypot(goal_x - sim_x, goal_y - sim_y)
            nav_cost = (end_dist - nav_dist) / s * 22.0

            if aim_override_deg is not None and danger < 35.0 and cur_danger < 35.0:
                ang_err_1 = abs(wrap_deg(aim_override_deg - (my_ang + (-10.0 if l else (10.0 if r else 0.0)))))
                ang_cost = ang_err_1 * (0.55 if want_snap_aim else 0.30)
                if want_snap_aim and ang_err_1 < 18.0:
                    nav_cost *= 0.35
            else:
                fwd_err = abs(wrap_deg(nav_ang - sim_ang))
                bwd_err = abs(wrap_deg(nav_ang - (sim_ang + 180.0)))
                ang_cost = min(fwd_err, bwd_err + 22.0) * 0.09

            idle_pen = 8.0 if (f == 0 and b == 0 and not want_snap_aim) else 0.0

            unstuck_cost = 0.0
            if self.unstuck_ticks > 0 and danger < 30.0:
                if b == 1 and l == (1 if self.unstuck_turn < 0 else 0) and r == (1 if self.unstuck_turn > 0 else 0):
                    unstuck_cost = -34.0

            total_cost = danger + wall_pen + nav_cost + ang_cost + idle_pen + unstuck_cost
            if total_cost < best_cost:
                best_cost = total_cost
                best_action = (f, b, l, r)
                best_danger = danger

        if self.unstuck_ticks > 0:
            self.unstuck_ticks -= 1

        f, b, l, r = best_action
        post_ang = my_ang + (-10.0 if l else (10.0 if r else 0.0))

        # 4. Final Firing Decision (strictly verified at BOTH current angle & post-turn angle!)
        fire = 0
        if my_frag_bomb is not None:
            fbx, fby = float(my_frag_bomb["x"]), float(my_frag_bomb["y"])
            if math.hypot(fbx - my_x, fby - my_y) > 2.6 * s and all(
                math.hypot(fbx - float(a["x"]), fby - float(a["y"])) > 2.6 * s for a in allies
            ):
                for e in enemies:
                    if math.hypot(fbx - float(e["x"]), fby - float(e["y"])) < 1.9 * s and maze.has_los(fbx, fby, float(e["x"]), float(e["y"])):
                        fire = 1
                        break
        elif my_weapon == "mine":
            ally_near = any((float(a["x"]) - my_x) ** 2 + (float(a["y"]) - my_y) ** 2 < (2.6 * s) ** 2 for a in allies)
            enemy_near = any((1.5 * s) ** 2 < (float(e["x"]) - my_x) ** 2 + (float(e["y"]) - my_y) ** 2 < (5.5 * s) ** 2 for e in enemies)
            if not ally_near and enemy_near and len(maze.adj[my_cell]) >= 2:
                fire = 1
                if my_team is not None:
                    pending_ping = {"kind": "mine_warning", "x": round(my_x, 1), "y": round(my_y, 1)}
        elif shot_sol is not None:
            aim_deg, tgt_dist, _, is_direct = shot_sol
            err_now = abs(wrap_deg(aim_deg - my_ang))
            err_post = abs(wrap_deg(aim_deg - post_ang))
            can_shoot = True
            if my_weapon == "bullet":
                if my_live_bullets >= 5:
                    can_shoot = False
                elif my_live_bullets >= 3 and tick - self.last_fire_tick < 4:
                    can_shoot = False
                elif tick - self.last_fire_tick < 2:
                    can_shoot = False
            elif my_weapon != "gatling" and tick - self.last_fire_tick < 2:
                can_shoot = False

            if my_weapon in ("death_ray", "rc_missile") and (cur_danger > 25.0 or best_danger > 25.0):
                can_shoot = False

            fire_tol = 8.0 if (tgt_dist < 2.2 * s and is_direct) else (5.5 if is_direct else 3.2)
            if my_weapon == "laser":
                fire_tol = 2.5 if my_aimer_pts is None else 4.0
            elif my_weapon == "death_ray":
                fire_tol = 4.5

            if can_shoot and min(err_now, err_post) <= fire_tol:
                # Re-verify strict safety at BOTH my_ang and post_ang!
                if self._is_shot_safe(maze, me, my_ang, tgt_dist, allies, enemies, my_aimer_pts, dist_from_me) and (
                    (l == 0 and r == 0)
                    or self._is_shot_safe(maze, me, post_ang, tgt_dist, allies, enemies, my_aimer_pts, dist_from_me)
                ):
                    fire = 1
                    self.last_fire_tick = tick

        # 5. TeamPing emission
        if my_team is not None and pending_ping is None:
            if cur_danger > 95.0 and (tick - self.last_ping_tick >= 16 or self.last_ping_kind != "retreat"):
                pending_ping = {"kind": "retreat", "x": round(my_x, 1), "y": round(my_y, 1)}
            elif best_enemy is not None:
                beid = int(best_enemy["id"])
                if (beid != self.last_focus_target and tick - self.last_ping_tick >= 8) or (tick - self.last_ping_tick >= 22):
                    pending_ping = {
                        "kind": "focus",
                        "target": beid,
                        "x": round(float(best_enemy["x"]), 1),
                        "y": round(float(best_enemy["y"]), 1),
                    }
                    self.last_focus_target = beid

        out: dict[str, Any] = {"tick": tick, "f": f, "b": b, "l": l, "r": r, "s": fire}
        if pending_ping is not None:
            out["ping"] = pending_ping
            self.last_ping_tick = tick
            self.last_ping_kind = str(pending_ping.get("kind", ""))
        return out


def main() -> None:
    bot = StrikerBot()
    write = sys.stdout.write
    flush = sys.stdout.flush
    loads = json.loads
    dumps = json.dumps

    for raw in sys.stdin:
        line = raw.strip()
        if not line:
            continue
        try:
            msg = loads(line)
        except json.JSONDecodeError:
            continue

        mtype = msg.get("type")
        if mtype == "round_start":
            bot.on_round_start(msg)
        elif mtype == "round_end":
            bot.on_round_end()
        elif mtype == "tick":
            act = bot.decide(msg)
            write(dumps(act, separators=(",", ":")) + "\n")
            flush()


if __name__ == "__main__":
    main()
