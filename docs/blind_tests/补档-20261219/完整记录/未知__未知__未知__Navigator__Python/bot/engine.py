"""Core geometry / maze / navigation helpers for the Tank Trouble bot.

Everything here is derived purely from the public TickObservation and the
authoritative rules table shipped with the SDK (no hidden state).
"""
from __future__ import annotations

import math
from collections import deque
from typing import Any, Dict, List, Optional, Sequence, Tuple

TAU = math.pi * 2.0


def wrap_deg(a: float) -> float:
    return a % 360.0


def ang_diff(a: float, b: float) -> float:
    """Signed shortest difference a-b in (-180, 180]."""
    return (a - b + 180.0) % 360.0 - 180.0


def ang_diff_to(target: float, cur: float) -> float:
    """Signed shortest difference target-cur in (-180, 180]."""
    return (target - cur + 180.0) % 360.0 - 180.0


def dir_from_angle(deg: float) -> Tuple[float, float]:
    """0 deg = North (0,-1), clockwise positive."""
    r = math.radians(deg)
    return (math.sin(r), -math.cos(r))


def angle_to_point(fx: float, fy: float, tx: float, ty: float) -> float:
    return math.degrees(math.atan2(tx - fx, -(ty - fy))) % 360.0


def dist(ax: float, ay: float, bx: float, by: float) -> float:
    return math.hypot(ax - bx, ay - by)


class Maze:
    """Grid maze derived from observation walls."""

    def __init__(self, maze_obs: Dict[str, Any]) -> None:
        self.width = int(maze_obs.get("width", 1))
        self.height = int(maze_obs.get("height", 1))
        self.scale = float(maze_obs.get("scale", 64.0))
        self.wall_thickness = float(maze_obs.get("wall_thickness", 4.0))
        self.unit = self.scale / 50.0
        self.walls: List[List[float]] = [list(w) for w in (maze_obs.get("walls") or [])]
        self._build()

    def _build(self) -> None:
        s = self.scale
        w = max(1, self.width)
        h = max(1, self.height)
        self.vwall = [[False] * (w + 1) for _ in range(h)]
        self.hwall = [[False] * w for _ in range(h + 1)]
        for seg in self.walls:
            try:
                x0, y0, x1, y1 = [float(v) for v in seg[:4]]
            except Exception:
                continue
            if not all(math.isfinite(v) for v in (x0, y0, x1, y1)):
                continue
            if abs(x1 - x0) < 1e-6:
                gx = x0 / s if s > 0 else 0.0
                gy0 = y0 / s
                gy1 = y1 / s
                r0 = int(round(min(gy0, gy1)))
                r1 = int(round(max(gy0, gy1)))
                for r in range(r0, r1):
                    if 0 <= r < h:
                        ci = int(round(gx))
                        if 0 <= ci <= w:
                            self.vwall[r][ci] = True
            elif abs(y1 - y0) < 1e-6:
                gy = y0 / s if s > 0 else 0.0
                gx0 = x0 / s
                gx1 = x1 / s
                c0 = int(round(min(gx0, gx1)))
                c1 = int(round(max(gx0, gx1)))
                for c in range(c0, c1):
                    if 0 <= c < w:
                        ri = int(round(gy))
                        if 0 <= ri <= h:
                            self.hwall[ri][c] = True
        for r in range(h):
            self.vwall[r][0] = True
            self.vwall[r][w] = True
        for c in range(w):
            self.hwall[0][c] = True
            self.hwall[h][c] = True

    def cell_of(self, x: float, y: float) -> Tuple[int, int]:
        c = int(x / self.scale) if self.scale > 0 else 0
        r = int(y / self.scale) if self.scale > 0 else 0
        c = max(0, min(self.width - 1, c))
        r = max(0, min(self.height - 1, r))
        return c, r

    def cell_center(self, c: int, r: int) -> Tuple[float, float]:
        return ((c + 0.5) * self.scale, (r + 0.5) * self.scale)

    def blocked_between(self, c1: int, r1: int, c2: int, r2: int) -> bool:
        if r1 == r2 and abs(c2 - c1) == 1:
            edge_c = max(c1, c2)
            return self.vwall[r1][edge_c]
        if c1 == c2 and abs(r2 - r1) == 1:
            edge_r = max(r1, r2)
            return self.hwall[edge_r][c1]
        return True

    def neighbors(self, c: int, r: int) -> List[Tuple[int, int]]:
        out = []
        for dc, dr in ((0, -1), (1, 0), (0, 1), (-1, 0)):
            nc, nr = c + dc, r + dr
            if 0 <= nc < self.width and 0 <= nr < self.height:
                if not self.blocked_between(c, r, nc, nr):
                    out.append((nc, nr))
        return out

    def bfs_dist(self, start: Tuple[int, int]) -> Dict[Tuple[int, int], int]:
        d = {start: 0}
        q = deque([start])
        while q:
            cur = q.popleft()
            for nb in self.neighbors(*cur):
                if nb not in d:
                    d[nb] = d[cur] + 1
                    q.append(nb)
        return d

    def path_step(self, start: Tuple[int, int], goal: Tuple[int, int]) -> Optional[Tuple[int, int]]:
        if start == goal:
            return None
        dgoal = self.bfs_dist(goal)
        if start not in dgoal:
            return None
        best = None
        bestd = dgoal[start]
        for nb in self.neighbors(*start):
            if nb in dgoal and dgoal[nb] < bestd:
                bestd = dgoal[nb]
                best = nb
        return best

    def line_of_sight(self, x0: float, y0: float, x1: float, y1: float) -> bool:
        s = self.scale
        if s <= 0:
            return True
        d = dist(x0, y0, x1, y1)
        steps = max(2, int(d / (s * 0.18)) + 1)
        pc, pr = self.cell_of(x0, y0)
        for i in range(1, steps + 1):
            t = i / steps
            cx = x0 + (x1 - x0) * t
            cy = y0 + (y1 - y0) * t
            cc, cr = self.cell_of(cx, cy)
            if cc != pc or cr != pr:
                if cr != pr and cc == pc:
                    edge_r = max(pr, cr)
                    if self.hwall[edge_r][cc]:
                        return False
                elif cc != pc and cr == pr:
                    edge_c = max(pc, cc)
                    if self.vwall[pr][edge_c]:
                        return False
                else:
                    if self.hwall[max(pr, cr)][min(pc, cc)] and self.vwall[min(pr, cr)][max(pc, cc)]:
                        return False
                pc, cr = cc, cr
        return True


def point_segment_distance(px: float, py: float, x0: float, y0: float, x1: float, y1: float) -> float:
    dx = x1 - x0
    dy = y1 - y0
    if dx == 0 and dy == 0:
        return dist(px, py, x0, y0)
    t = ((px - x0) * dx + (py - y0) * dy) / (dx * dx + dy * dy)
    t = max(0.0, min(1.0, t))
    return dist(px, py, x0 + t * dx, y0 + t * dy)


def ray_maze_distance(maze: Maze, x: float, y: float, dx: float, dy: float, max_d: float) -> float:
    """Approximate distance from (x,y) along unit vector (dx,dy) to the first wall."""
    s = maze.scale
    step = s * 0.25
    traveled = 0.0
    cx, cy = x, y
    while traveled < max_d:
        traveled += step
        cx += dx * step
        cy += dy * step
        if cx < 0 or cy < 0 or cx > maze.width * s or cy > maze.height * s:
            return traveled
        for seg in maze.walls:
            if point_segment_distance(cx, cy, seg[0], seg[1], seg[2], seg[3]) <= maze.wall_thickness:
                return traveled
    return max_d
