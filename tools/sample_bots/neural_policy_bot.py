#!/usr/bin/env python3
"""
TankTrouble AI Arena — Neural Policy Sample Bot (Pure Python 3 stdlib, SDK v2)

Zero third-party dependencies (`argparse`, `json`, `math`, `operator`, `pathlib`, `sys`).
Loads a `PolicyWeights` JSON file (default: `default_policy_weights.json`), encodes
incoming SDK v2 `round_start` + `tick` JSON into the 128-dim ego-centric feature vector
(self state + 16 Grid-DDA wall raycasts + 4 nearest enemies + 8 nearest threats +
3 nearest crates/airdrops/mines + storm/lives), evaluates the 2-layer `tanh` MLP
in < 1 ms/tick, decodes discrete action 0..17 to 5-key `TankInput` (with optional
`--hybrid-safety` guard), and emits compact `"thought"` telemetry.
"""

from __future__ import annotations

import argparse
import json
import math
from operator import mul
from pathlib import Path
import sys
from typing import Any

RL_FEAT_DIM = 128
RL_ACTION_COUNT = 18
DEG2RAD = math.pi / 180.0

WEAPON_INDEX = {
    "bullet": 0,
    "laser": 1,
    "frag": 2,
    "gatling": 3,
    "homing": 4,
    "rc_missile": 5,
    "death_ray": 6,
    "mine": 7,
}

# Matches crates/tank_rl/src/schema.rs::decode_discrete_action exactly.
MOVE_TABLE = (
    (False, False, False, False),  # 0: idle
    (True, False, False, False),   # 1: forward
    (False, True, False, False),   # 2: backward
    (False, False, True, False),   # 3: left
    (False, False, False, True),   # 4: right
    (True, False, True, False),    # 5: forward + left
    (True, False, False, True),    # 6: forward + right
    (False, True, True, False),    # 7: backward + left
    (False, True, False, True),    # 8: backward + right
)


def decode_discrete_action(action: int) -> tuple[bool, bool, bool, bool, bool]:
    a = action if 0 <= action < RL_ACTION_COUNT else 0
    fire = (a // 9) == 1
    f, b, l, r = MOVE_TABLE[a % 9]
    return f, b, l, r, fire


class FastMaze:
    """Grid-aligned DDA raycaster with exact segment fallback."""

    __slots__ = (
        "w",
        "h",
        "scale",
        "inv_scale",
        "ht",
        "map_w",
        "map_h",
        "grid_aligned",
        "wall_n",
        "wall_s",
        "wall_e",
        "wall_w",
        "h_walls",
        "v_walls",
    )

    def __init__(self, maze: dict[str, Any]) -> None:
        self.w = max(1, int(maze.get("width", 8)))
        self.h = max(1, int(maze.get("height", 6)))
        self.scale = max(1.0, float(maze.get("scale", 50.0)))
        self.inv_scale = 1.0 / self.scale
        wt = float(maze.get("wall_thickness", self.scale * 0.1))
        self.ht = wt * 0.5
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
                wy = 0.5 * (y1 + y2)
                lo, hi = (x1, x2) if x1 <= x2 else (x2, x1)
                self.h_walls.append((wy, lo, hi))
                if abs(wy * self.inv_scale - round(wy * self.inv_scale)) > 0.12:
                    grid_aligned = False
            else:
                wx = 0.5 * (x1 + x2)
                lo, hi = (y1, y2) if y1 <= y2 else (y2, y1)
                self.v_walls.append((wx, lo, hi))
                if abs(wx * self.inv_scale - round(wx * self.inv_scale)) > 0.12:
                    grid_aligned = False

        self.grid_aligned = grid_aligned
        n = self.w * self.h
        self.wall_n = [False] * n
        self.wall_s = [False] * n
        self.wall_e = [False] * n
        self.wall_w = [False] * n

        w, h, s, inv_s = self.w, self.h, self.scale, self.inv_scale
        for c in range(w):
            self.wall_n[c] = True
            self.wall_s[(h - 1) * w + c] = True
        for r in range(h):
            self.wall_w[r * w] = True
            self.wall_e[r * w + (w - 1)] = True

        for wy, x1, x2 in self.h_walls:
            row = int(round(wy * inv_s))
            if 0 < row < h:
                c0 = max(0, int(math.floor((x1 + 0.15 * s) * inv_s)))
                c1 = min(w - 1, int(math.floor((x2 - 0.15 * s) * inv_s)))
                for c in range(c0, c1 + 1):
                    self.wall_s[(row - 1) * w + c] = True
                    self.wall_n[row * w + c] = True

        for wx, y1, y2 in self.v_walls:
            col = int(round(wx * inv_s))
            if 0 < col < w:
                r0 = max(0, int(math.floor((y1 + 0.15 * s) * inv_s)))
                r1 = min(h - 1, int(math.floor((y2 - 0.15 * s) * inv_s)))
                for r in range(r0, r1 + 1):
                    self.wall_e[r * w + (col - 1)] = True
                    self.wall_w[r * w + col] = True

    def raycast(
        self, ox: float, oy: float, dx: float, dy: float, max_dist: float
    ) -> tuple[float, int]:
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
                    return max_dist, 0
                if wall_x_arr[idx]:
                    t_face = t_edge - ht / abs(dx)
                    t_hit = t_face if t_face > 0.5 else t_edge
                    if t_hit > max_dist:
                        return max_dist, 0
                    return t_hit, 2
                c += step_c
                if c < 0 or c >= w:
                    return min(t_edge, max_dist), 2
                idx += step_c
                t_max_x += t_delta_x
            else:
                t_edge = t_max_y
                if t_edge > max_dist:
                    return max_dist, 0
                if wall_y_arr[idx]:
                    t_face = t_edge - ht / abs(dy)
                    t_hit = t_face if t_face > 0.5 else t_edge
                    if t_hit > max_dist:
                        return max_dist, 0
                    return t_hit, 1
                r += step_r
                if r < 0 or r >= h:
                    return min(t_edge, max_dist), 1
                idx += step_r * w
                t_max_y += t_delta_y
        return max_dist, 0

    def _raycast_segments(
        self, ox: float, oy: float, dx: float, dy: float, max_dist: float
    ) -> tuple[float, int]:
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
        return best_t, hit_kind

    def has_los(self, x1: float, y1: float, x2: float, y2: float) -> bool:
        dx = x2 - x1
        dy = y2 - y1
        dist = math.hypot(dx, dy)
        if dist < 1e-5:
            return True
        t, hit = self.raycast(x1, y1, dx / dist, dy / dist, dist)
        return hit == 0 or t >= dist - 2.0


class MlpPolicyPy:
    """Fast pure-Python 2-layer tanh MLP compatible with `PolicyWeights` JSON."""

    __slots__ = ("name", "input_dim", "hidden_dim", "output_dim", "w1_rows", "b1", "w2_rows", "b2")

    def __init__(self, data: dict[str, Any]) -> None:
        self.name = str(data.get("name", "neural-policy"))
        self.input_dim = int(data["input_dim"])
        self.hidden_dim = int(data["hidden_dim"])
        self.output_dim = int(data["output_dim"])
        if self.input_dim != RL_FEAT_DIM or self.output_dim != RL_ACTION_COUNT:
            raise ValueError(
                f"expected ({RL_FEAT_DIM} -> H -> {RL_ACTION_COUNT}), "
                f"got ({self.input_dim} -> {self.hidden_dim} -> {self.output_dim})"
            )
        w1 = [float(v) for v in data["w1"]]
        b1 = [float(v) for v in data["b1"]]
        w2 = [float(v) for v in data["w2"]]
        b2 = [float(v) for v in data["b2"]]
        if len(w1) != self.hidden_dim * self.input_dim or len(b1) != self.hidden_dim:
            raise ValueError("w1/b1 shape mismatch")
        if len(w2) != self.output_dim * self.hidden_dim or len(b2) != self.output_dim:
            raise ValueError("w2/b2 shape mismatch")

        self.w1_rows = [
            w1[r * self.input_dim : (r + 1) * self.input_dim]
            for r in range(self.hidden_dim)
        ]
        self.b1 = b1
        self.w2_rows = [
            w2[r * self.hidden_dim : (r + 1) * self.hidden_dim]
            for r in range(self.output_dim)
        ]
        self.b2 = b2

    @classmethod
    def load_json(cls, path: Path) -> "MlpPolicyPy":
        raw = json.loads(path.read_text(encoding="utf-8"))
        return cls(raw)

    def forward_greedy(self, obs: list[float]) -> tuple[int, float]:
        tanh = math.tanh
        w1_rows = self.w1_rows
        b1 = self.b1
        h = [tanh(sum(map(mul, w1_rows[i], obs)) + b1[i]) for i in range(self.hidden_dim)]

        w2_rows = self.w2_rows
        b2 = self.b2
        logits = [sum(map(mul, w2_rows[a], h)) + b2[a] for a in range(self.output_dim)]

        best_a = 0
        best_v = logits[0]
        for a in range(1, self.output_dim):
            v = logits[a]
            if v > best_v:
                best_v = v
                best_a = a

        # Softmax confidence for compact thought telemetry
        exp_sum = sum(math.exp(v - best_v) for v in logits)
        conf = (1.0 / exp_sum) if exp_sum > 0.0 else (1.0 / self.output_dim)
        return best_a, conf


class NeuralPolicyBot:
    def __init__(
        self,
        policy: MlpPolicyPy,
        hybrid_safety: bool = False,
        emit_thought: bool = True,
    ) -> None:
        self.policy = policy
        self.hybrid_safety = hybrid_safety
        self.emit_thought = emit_thought
        self.maze: FastMaze | None = None
        self.my_slot: int = 0

    def on_round_start(self, msg: dict[str, Any]) -> None:
        self.my_slot = int(msg.get("slot", 0))
        maze_data = msg.get("maze")
        self.maze = FastMaze(maze_data) if isinstance(maze_data, dict) else None

    def on_round_end(self) -> None:
        pass

    def _encode_obs(
        self, msg: dict[str, Any]
    ) -> tuple[list[float], bool, float, float | None, float | None, bool]:
        """
        Encode SDK v2 tick JSON into exact 128-dim ego-centric feature vector.
        Returns (obs, alive, front_wall_cells, nearest_enemy_cells, nearest_threat_cells, ally_in_front).
        """
        obs = [0.0] * RL_FEAT_DIM
        self_id = int(msg.get("self_id", self.my_slot))
        tanks = msg.get("tanks", ())

        me: dict[str, Any] | None = None
        for t in tanks:
            if int(t.get("id", -1)) == self_id:
                me = t
                break
        if me is None:
            return obs, False, 0.0, None, None, False

        alive = bool(me.get("alive", False))
        my_x = float(me.get("x", 0.0))
        my_y = float(me.get("y", 0.0))
        my_angle = float(me.get("angle", 0.0))
        my_team = me.get("team")
        my_weapon = str(me.get("weapon", "bullet"))
        my_live_bullets = float(me.get("live_bullets", 0))
        my_locked = bool(me.get("locked", False))
        my_lives = float(me.get("lives", 1))

        maze = self.maze
        scale = maze.scale if maze is not None else 50.0
        arena_w = max(1.0, maze.map_w if maze is not None else 400.0)
        arena_h = max(1.0, maze.map_h if maze is not None else 300.0)
        norm_range = 6.0 * scale
        inv_range = 1.0 / norm_range
        inv_max_spd = 1.0 / (6.0 * (scale / 50.0))

        rad = my_angle * DEG2RAD
        sin_a = math.sin(rad)
        cos_a = math.cos(rad)

        # Equipment lookup
        my_equip = 0.0
        shielded: set[int] = set()
        for eq in msg.get("equipment", ()):
            owner = int(eq.get("owner", -1))
            kind = eq.get("kind", "")
            if kind in ("shield", "electro_shield"):
                shielded.add(owner)
            if owner == self_id:
                if kind == "shield":
                    my_equip = 1.0
                elif kind == "electro_shield":
                    my_equip = 0.5
                elif kind == "el_toro":
                    my_equip = -0.5

        # 1. Self state [0..16]
        obs[0] = 1.0 if alive else 0.0
        obs[1] = max(0.0, min(1.0, my_x / arena_w))
        obs[2] = max(0.0, min(1.0, my_y / arena_h))
        obs[3] = sin_a
        obs[4] = cos_a
        obs[5] = max(0.0, min(1.0, my_live_bullets / 5.0))
        obs[6] = 1.0 if my_locked else 0.0
        obs[7 + WEAPON_INDEX.get(my_weapon, 0)] = 1.0
        obs[15] = my_equip

        # 2. 16 ego-centric wall raycasts [16..32]
        front_wall_cells = 6.0
        for r in range(16):
            dr = (my_angle + r * 22.5) * DEG2RAD
            dx = math.sin(dr)
            dy = -math.cos(dr)
            dist = maze.raycast(my_x, my_y, dx, dy, norm_range)[0] if maze is not None else norm_range
            if r == 0:
                front_wall_cells = dist / scale
            v = dist * inv_range
            obs[16 + r] = 0.0 if v < 0.0 else (1.0 if v > 1.0 else v)

        # 3. Nearest 4 alive enemies [32..64] + ally cone check
        enemies: list[tuple[float, dict[str, Any]]] = []
        ally_in_front = False
        cone_r2 = (2.2 * scale) ** 2
        for t in tanks:
            tid = int(t.get("id", -1))
            if tid == self_id or not t.get("alive", False):
                continue
            tx = float(t.get("x", 0.0))
            ty = float(t.get("y", 0.0))
            dx = tx - my_x
            dy = ty - my_y
            d2 = dx * dx + dy * dy
            if my_team is not None and t.get("team") == my_team:
                if 1e-3 < d2 < cone_r2:
                    dot = (dx * sin_a - dy * cos_a) / math.sqrt(d2)
                    if dot > 0.86:
                        ally_in_front = True
                continue
            enemies.append((d2, t))
        enemies.sort(key=lambda item: item[0])

        nearest_enemy_cells = (math.sqrt(enemies[0][0]) / scale) if enemies else None

        for k, (d2, e) in enumerate(enemies[:4]):
            base = 32 + k * 8
            ex = float(e.get("x", 0.0))
            ey = float(e.get("y", 0.0))
            ea = float(e.get("angle", 0.0))
            eid = int(e.get("id", -1))
            dx = ex - my_x
            dy = ey - my_y
            lx = (dx * cos_a + dy * sin_a) * inv_range
            ly = (dx * sin_a - dy * cos_a) * inv_range
            rrad = (ea - my_angle) * DEG2RAD
            clear = maze.has_los(my_x, my_y, ex, ey) if maze is not None else True

            obs[base] = -1.0 if lx < -1.0 else (1.0 if lx > 1.0 else lx)
            obs[base + 1] = -1.0 if ly < -1.0 else (1.0 if ly > 1.0 else ly)
            obs[base + 2] = math.sin(rrad)
            obs[base + 3] = math.cos(rrad)
            obs[base + 4] = 1.0 if e.get("weapon", "bullet") != "bullet" else 0.0
            obs[base + 5] = 1.0 if eid in shielded else 0.0
            obs[base + 6] = 1.0 if clear else 0.0
            nd = math.sqrt(d2) * inv_range
            obs[base + 7] = 1.0 if nd > 1.0 else nd

        # 4. Nearest 8 incoming threats (bullets + projectiles) [64..104]
        threats: list[tuple[float, float, float, float, float, float]] = []
        for b in msg.get("bullets", ()):
            bx = float(b.get("x", 0.0))
            by = float(b.get("y", 0.0))
            vx = float(b.get("vx", 0.0))
            vy = float(b.get("vy", 0.0))
            d2 = (bx - my_x) ** 2 + (by - my_y) ** 2
            threats.append((d2, bx, by, vx, vy, 0.5))
        for p in msg.get("projectiles", ()):
            px = float(p.get("x", 0.0))
            py = float(p.get("y", 0.0))
            vx = float(p.get("vx", 0.0))
            vy = float(p.get("vy", 0.0))
            kind = p.get("kind", "")
            if kind in ("homing", "rc_missile"):
                danger = 1.0
            elif kind == "frag_bomb":
                danger = 0.9
            elif kind == "fragment":
                danger = 0.7
            elif kind == "gatling":
                danger = 0.6
            else:
                danger = 0.5
            d2 = (px - my_x) ** 2 + (py - my_y) ** 2
            threats.append((d2, px, py, vx, vy, danger))
        threats.sort(key=lambda item: item[0])

        nearest_threat_cells = (math.sqrt(threats[0][0]) / scale) if threats else None

        for k, (_, tx, ty, vx, vy, danger) in enumerate(threats[:8]):
            base = 64 + k * 5
            dx = tx - my_x
            dy = ty - my_y
            lx = (dx * cos_a + dy * sin_a) * inv_range
            ly = (dx * sin_a - dy * cos_a) * inv_range
            lvx = (vx * cos_a + vy * sin_a) * inv_max_spd
            lvy = (vx * sin_a - vy * cos_a) * inv_max_spd
            obs[base] = -1.0 if lx < -1.0 else (1.0 if lx > 1.0 else lx)
            obs[base + 1] = -1.0 if ly < -1.0 else (1.0 if ly > 1.0 else ly)
            obs[base + 2] = -1.0 if lvx < -1.0 else (1.0 if lvx > 1.0 else lvx)
            obs[base + 3] = -1.0 if lvy < -1.0 else (1.0 if lvy > 1.0 else lvy)
            obs[base + 4] = danger

        # 5. Nearest 3 visible items (crates / airdrops / mines) [104..122]
        items: list[tuple[float, float, float, float, float]] = []
        for c in msg.get("crates", ()):
            cx = float(c.get("x", 0.0))
            cy = float(c.get("y", 0.0))
            landed = 1.0 if c.get("landed", True) else 0.0
            d2 = (cx - my_x) ** 2 + (cy - my_y) ** 2
            items.append((d2, cx, cy, 1.0, landed))
        for a in msg.get("airdrops", ()):
            ax = float(a.get("x", 0.0))
            ay = float(a.get("y", 0.0))
            landed = 1.0 if a.get("landed", False) else 0.0
            d2 = (ax - my_x) ** 2 + (ay - my_y) ** 2
            items.append((d2, ax, ay, 0.5, landed))
        for m in msg.get("mines", ()):
            mx = float(m.get("x", 0.0))
            my = float(m.get("y", 0.0))
            armed = 1.0 if m.get("armed", False) else 0.0
            d2 = (mx - my_x) ** 2 + (my - my_y) ** 2
            items.append((d2, mx, my, -1.0, armed))
        items.sort(key=lambda item: item[0])

        for k, (d2, ix, iy, kind_v, active_v) in enumerate(items[:3]):
            base = 104 + k * 6
            dx = ix - my_x
            dy = iy - my_y
            lx = (dx * cos_a + dy * sin_a) * inv_range
            ly = (dx * sin_a - dy * cos_a) * inv_range
            clear = maze.has_los(my_x, my_y, ix, iy) if maze is not None else True
            obs[base] = -1.0 if lx < -1.0 else (1.0 if lx > 1.0 else lx)
            obs[base + 1] = -1.0 if ly < -1.0 else (1.0 if ly > 1.0 else ly)
            obs[base + 2] = kind_v
            obs[base + 3] = active_v
            nd = math.sqrt(d2) * inv_range
            obs[base + 4] = 1.0 if nd > 1.0 else nd
            obs[base + 5] = 1.0 if clear else 0.0

        # 6. Storm & lives summary [122..128]
        storm = msg.get("storm")
        if isinstance(storm, dict):
            sx = float(storm.get("x", arena_w * 0.5))
            sy = float(storm.get("y", arena_h * 0.5))
            radius = float(storm.get("radius", arena_w))
            max_radius = max(1.0, float(storm.get("max_radius", radius)))
            active = bool(storm.get("active", False))
            diag = max(1.0, math.hypot(arena_w, arena_h))
            dx = sx - my_x
            dy = sy - my_y
            slx = (dx * cos_a + dy * sin_a) / diag
            sly = (dx * sin_a - dy * cos_a) / diag
            dist_c = math.hypot(dx, dy)
            margin = (radius - dist_c) * inv_range
            obs[122] = 1.0 if active else 0.25
            obs[123] = max(-1.0, min(1.0, slx))
            obs[124] = max(-1.0, min(1.0, sly))
            obs[125] = max(0.0, min(1.0, radius / max_radius))
            obs[126] = max(-1.0, min(1.0, margin))
        else:
            obs[122] = 0.0
            obs[123] = 0.0
            obs[124] = 0.0
            obs[125] = 1.0
            obs[126] = 1.0
        obs[127] = max(0.0, min(1.0, my_lives / 5.0))

        return obs, alive, front_wall_cells, nearest_enemy_cells, nearest_threat_cells, ally_in_front

    def decide(self, msg: dict[str, Any]) -> dict[str, Any]:
        tick = int(msg.get("tick", 0))
        phase = msg.get("phase", "playing")
        frozen = bool(msg.get("frozen", False))
        if frozen or phase != "playing":
            return {
                "tick": tick,
                "forward": False,
                "backward": False,
                "left": False,
                "right": False,
                "fire": False,
            }

        obs, alive, front_wall_cells, enemy_cells, threat_cells, ally_in_front = (
            self._encode_obs(msg)
        )
        if not alive:
            return {
                "tick": tick,
                "forward": False,
                "backward": False,
                "left": False,
                "right": False,
                "fire": False,
            }

        action, conf = self.policy.forward_greedy(obs)
        f, b, l, r, fire = decode_discrete_action(action)

        safety_note = ""
        if self.hybrid_safety:
            if fire and (front_wall_cells < 0.72 or ally_in_front):
                fire = False
                safety_note = " safe:hold"
            if f and front_wall_cells < 0.34:
                f = False
                if not l and not r:
                    # Turn toward the more open front-diagonal radar ray (obs[18] right vs obs[30] left)
                    if obs[18] >= obs[30]:
                        r = True
                    else:
                        l = True
                safety_note = " safe:wall"

        out: dict[str, Any] = {
            "tick": tick,
            "forward": f,
            "backward": b,
            "left": l,
            "right": r,
            "fire": fire,
        }
        if self.emit_thought:
            e_txt = f"{enemy_cells:.1f}c" if enemy_cells is not None else "-"
            t_txt = f"{threat_cells:.1f}c" if threat_cells is not None else "-"
            out["thought"] = f"MLP a={action} p={conf:.2f} e={e_txt} thr={t_txt}{safety_note}"
        return out


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    default_weights = Path(__file__).with_name("default_policy_weights.json")
    parser = argparse.ArgumentParser(
        description="TankTrouble Bot SDK v2 Pure-Python Neural Policy Bot."
    )
    parser.add_argument(
        "--weights",
        type=str,
        default=str(default_weights),
        help="Path to PolicyWeights JSON file.",
    )
    parser.add_argument(
        "--hybrid-safety",
        action="store_true",
        help="Enable wall-clip / ally-cone safety guard on top of neural actions.",
    )
    parser.add_argument(
        "--no-thought",
        action="store_true",
        help="Disable compact 'thought' telemetry in action JSON.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    weights_path = Path(args.weights)
    try:
        policy = MlpPolicyPy.load_json(weights_path)
    except Exception as exc:
        print(f"neural_policy_bot: failed to load weights '{weights_path}': {exc}", file=sys.stderr)
        return 1

    bot = NeuralPolicyBot(
        policy=policy,
        hybrid_safety=bool(args.hybrid_safety),
        emit_thought=not bool(args.no_thought),
    )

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
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
