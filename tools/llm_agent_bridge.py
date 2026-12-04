#!/usr/bin/env python3
"""
TankTrouble Rust — Live LLM Real-Time Agent Bridge (Bot SDK v2, Pure Stdlib)

Zero third-party dependencies (Python 3 standard library only).
Implements an asynchronous decoupled architecture for real-time 25Hz play:
  - Main thread (25Hz): reads stdin SDK v2 JSON-lines, executes a fast (< 2ms)
    local tactical micro-controller (wall-safe steering, bullet/beam dodge reflex,
    opportunistic/bank-shot aiming, friendly-fire guard), and emits 5-key action
    JSON + live "thought" CoT danmaku on stdout. NEVER blocks on LLM HTTP calls!
  - Background planner thread (~400ms interval, or 350ms in --mock mode):
    compresses the latest battlefield observation into a compact tactical prompt,
    calls any OpenAI-compatible /chat/completions endpoint (OpenAI / DeepSeek /
    Gemini OpenAI-compat / Ollama / custom), and publishes a structured MacroPlan.
  - Zero-API-key offline --mock mode: runs a smart heuristic tactical planner on
    the background thread emitting realistic Chinese CoT "thought" bubbles and
    playable macro-plans.

Usage examples:
  tank_arena --bot "python tools/llm_agent_bridge.py --mock"
  tank_debug_app --bot "python tools/llm_agent_bridge.py --provider openai --model gpt-4o-mini"
  tank_debug_app --connect ws://127.0.0.1:18080 --bot "python tools/llm_agent_bridge.py --provider deepseek"
  python tools/llm_agent_bridge.py --self-test
"""

from __future__ import annotations

import argparse
import json
import math
import os
import re
import sys
import threading
import time
import urllib.error
import urllib.request
from collections import deque
from dataclasses import dataclass
from typing import Any

DEG2RAD = math.pi / 180.0
RAD2DEG = 180.0 / math.pi
MAX_THOUGHT_LEN = 80

VALID_INTENTS = frozenset(
    ("attack", "evade", "crate", "airdrop", "storm_center", "hold")
)
VALID_FIRE_POLICIES = frozenset(("aggressive", "opportunistic", "hold"))
VALID_PING_KINDS = frozenset(
    ("focus", "hold_line", "take_crate", "mine_warning", "retreat")
)

# Candidate 5-key movement tuples: (forward, backward, left, right)
MOVE_CANDIDATES: tuple[tuple[int, int, int, int], ...] = (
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

PROVIDER_PRESETS: dict[str, dict[str, Any]] = {
    "openai": {
        "api_base": "https://api.openai.com/v1",
        "model": "gpt-4o-mini",
        "env_keys": ("OPENAI_API_KEY",),
        "requires_key": True,
    },
    "deepseek": {
        "api_base": "https://api.deepseek.com/v1",
        "model": "deepseek-chat",
        "env_keys": ("DEEPSEEK_API_KEY", "OPENAI_API_KEY"),
        "requires_key": True,
    },
    "gemini": {
        "api_base": "https://generativelanguage.googleapis.com/v1beta/openai",
        "model": "gemini-2.0-flash",
        "env_keys": ("GEMINI_API_KEY", "OPENAI_API_KEY"),
        "requires_key": True,
    },
    "ollama": {
        "api_base": "http://127.0.0.1:11434/v1",
        "model": "qwen2.5:7b",
        "env_keys": ("OPENAI_API_KEY",),
        "requires_key": False,
    },
    "custom": {
        "api_base": "https://api.openai.com/v1",
        "model": "gpt-4o-mini",
        "env_keys": ("OPENAI_API_KEY", "DEEPSEEK_API_KEY", "GEMINI_API_KEY"),
        "requires_key": True,
    },
}

WEAPON_PRIORITY: dict[str, float] = {
    "laser": 1.00,
    "death_ray": 0.96,
    "homing": 0.92,
    "gatling": 0.86,
    "frag": 0.80,
    "rc_missile": 0.72,
    "mine": 0.62,
    "bullet": 0.10,
}

AIRDROP_PRIORITY: dict[str, float] = {
    "electro_shield": 1.15,
    "shield": 1.05,
    "el_toro": 1.00,
    "laser": 1.00,
    "death_ray": 0.98,
    "homing": 0.94,
    "gatling": 0.88,
    "frag": 0.82,
    "rc_missile": 0.74,
    "mine": 0.65,
}

SYSTEM_PROMPT = (
    "You are the tactical macro-commander for a real-time 25Hz TankTrouble bot. "
    "A fast local reflex micro-controller executes your macro-plan every 40ms. "
    "Coordinate system: (0,0) top-left, +x right, +y down, 0 deg is up (-y), 90 deg is right (+x). "
    "Full friendly-fire is enabled (own bullets can kill self/allies). "
    "Respond ONLY with a single compact JSON object (no markdown, no extra text) with fields:\n"
    '{"intent":"attack"|"evade"|"crate"|"airdrop"|"storm_center"|"hold",'
    '"target_x":number,"target_y":number,'
    '"fire_policy":"aggressive"|"opportunistic"|"hold",'
    '"thought":"short Chinese/English tactical danmaku <= 40 chars",'
    '"ping":null|{"kind":"focus"|"hold_line"|"take_crate"|"mine_warning"|"retreat","x":number,"y":number,"target"?:int}}'
)


def wrap_deg(angle: float) -> float:
    return (angle + 180.0) % 360.0 - 180.0


def angle_to(dx: float, dy: float) -> float:
    return math.atan2(dx, -dy) * RAD2DEG


def dir_from_deg(angle_deg: float) -> tuple[float, float]:
    rad = angle_deg * DEG2RAD
    return math.sin(rad), -math.cos(rad)


def sanitize_thought(raw: Any, fallback: str = "分析战局中，保持机动巡航") -> str:
    if not isinstance(raw, str):
        text = fallback
    else:
        cleaned = re.sub(r"[\r\n\t\x00-\x1f]+", " ", raw).strip()
        cleaned = re.sub(r"\s{2,}", " ", cleaned)
        text = cleaned if cleaned else fallback
    if len(text) > MAX_THOUGHT_LEN:
        text = text[: MAX_THOUGHT_LEN - 1].rstrip() + "…"
    return text


def sanitize_ping(raw: Any) -> dict[str, Any] | None:
    if not isinstance(raw, dict):
        return None
    kind = raw.get("kind")
    if kind not in VALID_PING_KINDS:
        return None
    try:
        px = float(raw["x"])
        py = float(raw["y"])
    except (KeyError, TypeError, ValueError):
        return None
    if not (math.isfinite(px) and math.isfinite(py)):
        return None
    out: dict[str, Any] = {"kind": kind, "x": round(px, 1), "y": round(py, 1)}
    if kind == "focus":
        try:
            out["target"] = int(raw["target"])
        except (KeyError, TypeError, ValueError):
            return None
    return out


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


@dataclass
class MacroPlan:
    intent: str = "hold"
    target_x: float = 0.0
    target_y: float = 0.0
    fire_policy: str = "opportunistic"
    thought: str = "进入战场，扫描迷宫通道与敌方动向"
    ping: dict[str, Any] | None = None
    updated_at: float = 0.0
    plan_tick: int = -1
    source: str = "init"


class FastMaze:
    """Fast grid-indexed maze geometry with DDA raycasting and BFS pathfinding."""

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
        self.w = max(1, int(maze.get("width", 8)))
        self.h = max(1, int(maze.get("height", 6)))
        self.scale = max(10.0, float(maze.get("scale", 50.0)))
        self.inv_scale = 1.0 / self.scale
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
            if not isinstance(seg, (list, tuple)) or len(seg) < 4:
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
        self.cell_walls: list[list[tuple[int, float, float, float]]] = [
            [] for _ in range(n)
        ]
        self._build_grid()

    def _build_grid(self) -> None:
        w, h, s, inv_s = self.w, self.h, self.scale, self.inv_scale
        for c in range(w):
            self.wall_n[c] = True
            self.wall_s[(h - 1) * w + c] = True
        for r in range(h):
            self.wall_w[r * w] = True
            self.wall_e[r * w + (w - 1)] = True

        for wy, x1, x2 in self.h_walls:
            row = int(round(wy * inv_s))
            c0 = max(0, int(math.floor((x1 + 0.15 * s) * inv_s)))
            c1 = min(w - 1, int(math.floor((x2 - 0.15 * s) * inv_s)))
            for c in range(c0, c1 + 1):
                if 0 < row < h:
                    self.wall_s[(row - 1) * w + c] = True
                    self.wall_n[row * w + c] = True
            entry = (1, wy, x1, x2)
            for rr in (row - 1, row):
                if 0 <= rr < h:
                    base = rr * w
                    for cc in range(max(0, c0 - 1), min(w - 1, c1 + 1) + 1):
                        self.cell_walls[base + cc].append(entry)

        for wx, y1, y2 in self.v_walls:
            col = int(round(wx * inv_s))
            r0 = max(0, int(math.floor((y1 + 0.15 * s) * inv_s)))
            r1 = min(h - 1, int(math.floor((y2 - 0.15 * s) * inv_s)))
            for r in range(r0, r1 + 1):
                if 0 < col < w:
                    self.wall_e[r * w + (col - 1)] = True
                    self.wall_w[r * w + col] = True
            entry = (2, wx, y1, y2)
            for rr in range(max(0, r0 - 1), min(h - 1, r1 + 1) + 1):
                base = rr * w
                for cc in (col - 1, col):
                    if 0 <= cc < w:
                        self.cell_walls[base + cc].append(entry)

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

    def clamp_point(self, x: float, y: float) -> tuple[float, float]:
        margin = max(self.ht + 4.0, self.scale * 0.22)
        cx = min(max(x, margin), max(margin, self.map_w - margin))
        cy = min(max(y, margin), max(margin, self.map_h - margin))
        return cx, cy

    def cell_of(self, x: float, y: float) -> int:
        c = int(x * self.inv_scale)
        r = int(y * self.inv_scale)
        c = 0 if c < 0 else (self.w - 1 if c >= self.w else c)
        r = 0 if r < 0 else (self.h - 1 if r >= self.h else r)
        return r * self.w + c

    def cell_center(self, idx: int) -> tuple[float, float]:
        r, c = divmod(idx, self.w)
        return (c + 0.5) * self.scale, (r + 0.5) * self.scale

    def bfs_first_step(self, start: int, goal: int) -> tuple[int, int]:
        """Returns (distance_in_cells, first_step_cell)."""
        if start == goal:
            return 0, start
        n = self.n_cells
        dist = [-1] * n
        first = [start] * n
        dist[start] = 0
        q: deque[int] = deque((start,))
        adj = self.adj
        while q:
            u = q.popleft()
            du = dist[u] + 1
            fu = first[u]
            for v in adj[u]:
                if dist[v] == -1:
                    dist[v] = du
                    first[v] = v if u == start else fu
                    if v == goal:
                        return du, first[v]
                    q.append(v)
        return -1, start

    def raycast(
        self, ox: float, oy: float, dx: float, dy: float, max_dist: float
    ) -> tuple[float, float, float, int]:
        """Returns (t, hit_x, hit_y, hit_kind) where 0=none, 1=h_wall, 2=v_wall."""
        if not self.grid_aligned:
            return self._raycast_segments(ox, oy, dx, dy, max_dist)

        s, inv_s, w, h, ht = self.scale, self.inv_scale, self.w, self.h, self.ht
        c = min(max(0, int(ox * inv_s)), w - 1)
        r = min(max(0, int(oy * inv_s)), h - 1)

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

    def near_wall(self, x: float, y: float, clearance: float) -> bool:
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


def compress_observation(obs: dict[str, Any], maze: FastMaze | None) -> dict[str, Any]:
    """Compress raw 25Hz SDK v2 observation into a compact tactical summary for the LLM."""
    self_id = int(obs.get("self_id", 0))
    tanks = obs.get("tanks") or []
    me = next((t for t in tanks if int(t.get("id", -1)) == self_id), None)
    if not me:
        return {"tick": int(obs.get("tick", 0)), "alive": False}

    mx, my = float(me.get("x", 0.0)), float(me.get("y", 0.0))
    my_team = me.get("team")
    scale = maze.scale if maze else 50.0

    # Equipment lookup
    my_equip = None
    for eq in obs.get("equipment") or []:
        if int(eq.get("owner", -1)) == self_id:
            my_equip = eq.get("kind")
            break

    enemies: list[dict[str, Any]] = []
    allies: list[dict[str, Any]] = []
    for t in tanks:
        tid = int(t.get("id", -1))
        if tid == self_id or not t.get("alive", False):
            continue
        tx, ty = float(t.get("x", 0.0)), float(t.get("y", 0.0))
        dist = math.hypot(tx - mx, ty - my)
        is_ally = my_team is not None and t.get("team") == my_team
        if is_ally:
            allies.append(
                {
                    "id": tid,
                    "x": round(tx, 1),
                    "y": round(ty, 1),
                    "dist": round(dist, 1),
                    "weapon": t.get("weapon", "bullet"),
                }
            )
        else:
            los = maze.has_los(mx, my, tx, ty) if maze else False
            enemies.append(
                {
                    "id": tid,
                    "x": round(tx, 1),
                    "y": round(ty, 1),
                    "dist": round(dist, 1),
                    "los": los,
                    "weapon": t.get("weapon", "bullet"),
                    "lives": int(t.get("lives", 1)),
                    "invuln": int(t.get("invuln_ticks", 0)),
                }
            )
    enemies.sort(key=lambda e: e["dist"])
    allies.sort(key=lambda a: a["dist"])

    # Incoming threats
    threats: list[dict[str, Any]] = []
    for b in obs.get("bullets") or []:
        bx, by = float(b.get("x", 0.0)), float(b.get("y", 0.0))
        vx, vy = float(b.get("vx", 0.0)), float(b.get("vy", 0.0))
        dist = math.hypot(bx - mx, by - my)
        if dist <= scale * 5.0:
            approaching = (mx - bx) * vx + (my - by) * vy > 0.0
            threats.append(
                {
                    "kind": "bullet",
                    "x": round(bx, 1),
                    "y": round(by, 1),
                    "dist": round(dist, 1),
                    "approaching": approaching,
                }
            )
    for pr in obs.get("projectiles") or []:
        px, py = float(pr.get("x", 0.0)), float(pr.get("y", 0.0))
        dist = math.hypot(px - mx, py - my)
        if dist <= scale * 5.5:
            threats.append(
                {
                    "kind": pr.get("kind", "proj"),
                    "x": round(px, 1),
                    "y": round(py, 1),
                    "dist": round(dist, 1),
                }
            )
    for m in obs.get("mines") or []:
        px, py = float(m.get("x", 0.0)), float(m.get("y", 0.0))
        dist = math.hypot(px - mx, py - my)
        if dist <= scale * 3.5:
            threats.append(
                {"kind": "mine", "x": round(px, 1), "y": round(py, 1), "dist": round(dist, 1)}
            )
    threats.sort(key=lambda item: item["dist"])

    crates = sorted(
        [
            {
                "x": round(float(c.get("x", 0.0)), 1),
                "y": round(float(c.get("y", 0.0)), 1),
                "weapon": c.get("weapon", "bullet"),
                "landed": bool(c.get("landed", True)),
                "dist": round(
                    math.hypot(float(c.get("x", 0.0)) - mx, float(c.get("y", 0.0)) - my),
                    1,
                ),
            }
            for c in (obs.get("crates") or [])
        ],
        key=lambda c: c["dist"],
    )[:3]

    airdrops = sorted(
        [
            {
                "x": round(float(a.get("x", 0.0)), 1),
                "y": round(float(a.get("y", 0.0)), 1),
                "reward": a.get("reward", "unknown"),
                "landed": bool(a.get("landed", False)),
                "ticks_left": int(a.get("ticks_left", 0)),
                "dist": round(
                    math.hypot(float(a.get("x", 0.0)) - mx, float(a.get("y", 0.0)) - my),
                    1,
                ),
            }
            for a in (obs.get("airdrops") or [])
        ],
        key=lambda a: a["dist"],
    )[:3]

    storm_summary = None
    st = obs.get("storm")
    if isinstance(st, dict):
        sx, sy = float(st.get("x", 0.0)), float(st.get("y", 0.0))
        sr = float(st.get("radius", 9999.0))
        d_center = math.hypot(mx - sx, my - sy)
        storm_summary = {
            "x": round(sx, 1),
            "y": round(sy, 1),
            "radius": round(sr, 1),
            "active": bool(st.get("active", False)),
            "ticks_until_start": int(st.get("ticks_until_start", 0)),
            "my_dist": round(d_center, 1),
            "outside_safe": d_center > sr * 0.84,
        }

    pings = [
        {
            "sender": p.get("sender"),
            "kind": p.get("kind"),
            "target": p.get("target"),
            "x": round(float(p.get("x", 0.0)), 1),
            "y": round(float(p.get("y", 0.0)), 1),
        }
        for p in (obs.get("team_pings") or [])
        if int(p.get("sender", -1)) != self_id
    ][:4]

    return {
        "tick": int(obs.get("tick", 0)),
        "round": int(obs.get("round", 1)),
        "maze": {
            "w": maze.w if maze else 8,
            "h": maze.h if maze else 6,
            "scale": round(scale, 1),
            "map_w": round(maze.map_w, 1) if maze else 400.0,
            "map_h": round(maze.map_h, 1) if maze else 300.0,
        },
        "self": {
            "id": self_id,
            "team": my_team,
            "x": round(mx, 1),
            "y": round(my, 1),
            "angle": round(float(me.get("angle", 0.0)), 1),
            "weapon": me.get("weapon", "bullet"),
            "live_bullets": int(me.get("live_bullets", 0)),
            "lives": int(me.get("lives", 1)),
            "invuln": int(me.get("invuln_ticks", 0)),
            "equip": my_equip,
        },
        "enemies": enemies[:4],
        "allies": allies[:3],
        "threats": threats[:5],
        "lasers_active": len(obs.get("lasers") or []) + len(obs.get("death_rays") or []),
        "crates": crates,
        "airdrops": airdrops,
        "storm": storm_summary,
        "team_pings": pings,
    }


def heuristic_macro_plan(
    obs: dict[str, Any], maze: FastMaze | None, source: str = "mock"
) -> MacroPlan:
    """Smart heuristic tactical macro-planner (used in --mock mode & as HTTP fallback)."""
    now = time.monotonic()
    tick = int(obs.get("tick", 0))
    self_id = int(obs.get("self_id", 0))
    tanks = obs.get("tanks") or []
    me = next((t for t in tanks if int(t.get("id", -1)) == self_id), None)
    if not me or not me.get("alive", False):
        return MacroPlan(
            intent="hold",
            target_x=maze.map_w * 0.5 if maze else 200.0,
            target_y=maze.map_h * 0.5 if maze else 150.0,
            fire_policy="hold",
            thought="等待复活或回合重置，观察全场局势",
            ping=None,
            updated_at=now,
            plan_tick=tick,
            source=source,
        )

    mx, my = float(me.get("x", 0.0)), float(me.get("y", 0.0))
    my_team = me.get("team")
    my_weapon = str(me.get("weapon", "bullet"))
    scale = maze.scale if maze else 50.0

    enemies = [
        t
        for t in tanks
        if int(t.get("id", -1)) != self_id
        and t.get("alive", False)
        and (my_team is None or t.get("team") != my_team)
    ]

    # 1. Storm evacuation priority
    st = obs.get("storm")
    if isinstance(st, dict):
        sx, sy = float(st.get("x", 0.0)), float(st.get("y", 0.0))
        sr = float(st.get("radius", 9999.0))
        active = bool(st.get("active", False))
        until = int(st.get("ticks_until_start", 999))
        d_center = math.hypot(mx - sx, my - sy)
        if (active or until <= 75) and d_center > sr * 0.80:
            tx, ty = maze.clamp_point(sx, sy) if maze else (sx, sy)
            return MacroPlan(
                intent="storm_center",
                target_x=tx,
                target_y=ty,
                fire_policy="opportunistic",
                thought="缩圈逼近，全速向安全区中心撤离",
                ping={"kind": "retreat", "x": round(tx, 1), "y": round(ty, 1)}
                if my_team is not None
                else None,
                updated_at=now,
                plan_tick=tick,
                source=source,
            )

    # 2. Immediate lethal beam / incoming projectile evasion
    near_threat = None
    best_td = scale * 2.6
    for b in obs.get("bullets") or []:
        bx, by = float(b.get("x", 0.0)), float(b.get("y", 0.0))
        vx, vy = float(b.get("vx", 0.0)), float(b.get("vy", 0.0))
        d = math.hypot(bx - mx, by - my)
        approaching = (mx - bx) * vx + (my - by) * vy > 0.0
        if approaching and d < best_td:
            best_td = d
            near_threat = ("bullet", bx, by, vx, vy)
    for pr in obs.get("projectiles") or []:
        px, py = float(pr.get("x", 0.0)), float(pr.get("y", 0.0))
        vx, vy = float(pr.get("vx", 0.0)), float(pr.get("vy", 0.0))
        d = math.hypot(px - mx, py - my)
        if d < scale * 3.0 and d < best_td + scale * 0.5:
            best_td = d
            near_threat = (str(pr.get("kind", "proj")), px, py, vx, vy)

    if near_threat is not None:
        kind, bx, by, vx, vy = near_threat
        spd = math.hypot(vx, vy)
        if spd > 1e-4:
            # Sidestep perpendicular to incoming velocity vector
            nx, ny = -vy / spd, vx / spd
            side = 1.0 if ((mx - bx) * nx + (my - by) * ny) >= 0.0 else -1.0
            ex = mx + nx * side * scale * 1.4
            ey = my + ny * side * scale * 1.4
        else:
            dx, dy = mx - bx, my - by
            d = max(1e-4, math.hypot(dx, dy))
            ex = mx + (dx / d) * scale * 1.4
            ey = my + (dy / d) * scale * 1.4
        tx, ty = maze.clamp_point(ex, ey) if maze else (ex, ey)
        thought = (
            "敌方导弹逼近，紧急切角规避！"
            if kind in ("homing", "rc_missile", "frag_bomb")
            else "敌方子弹逼近，先右转规避再反击"
            if (tick % 2 == 0)
            else "前方弹幕压迫，横向机动闪避后反打"
        )
        return MacroPlan(
            intent="evade",
            target_x=tx,
            target_y=ty,
            fire_policy="opportunistic",
            thought=thought,
            ping=None,
            updated_at=now,
            plan_tick=tick,
            source=source,
        )

    # 3. High-value Airdrop contest
    best_ad = None
    best_ad_score = -1e9
    for ad in obs.get("airdrops") or []:
        ax, ay = float(ad.get("x", 0.0)), float(ad.get("y", 0.0))
        dist = math.hypot(ax - mx, ay - my)
        ticks_left = int(ad.get("ticks_left", 0))
        reward = str(ad.get("reward", ""))
        val = AIRDROP_PRIORITY.get(reward, 0.85)
        score = val * 220.0 - dist - ticks_left * 1.1
        if dist < scale * 7.5 and score > best_ad_score:
            best_ad_score = score
            best_ad = (ax, ay, reward, ticks_left)
    if best_ad is not None:
        ax, ay, reward, ticks_left = best_ad
        tx, ty = maze.clamp_point(ax, ay) if maze else (ax, ay)
        thought = (
            "发现高价值空投，绕过墙角抢占！"
            if ticks_left == 0
            else f"空投即将落地({reward or '补给'})，提前卡位争夺！"
        )
        return MacroPlan(
            intent="airdrop",
            target_x=tx,
            target_y=ty,
            fire_policy="opportunistic",
            thought=sanitize_thought(thought),
            ping={"kind": "take_crate", "x": round(tx, 1), "y": round(ty, 1)}
            if my_team is not None
            else None,
            updated_at=now,
            plan_tick=tick,
            source=source,
        )

    # 4. Weapon crate pickup (when holding standard bullet)
    if my_weapon == "bullet":
        best_cr = None
        best_cr_score = -1e9
        for cr in obs.get("crates") or []:
            if not cr.get("landed", True):
                continue
            cx, cy = float(cr.get("x", 0.0)), float(cr.get("y", 0.0))
            dist = math.hypot(cx - mx, cy - my)
            wname = str(cr.get("weapon", "bullet"))
            val = WEAPON_PRIORITY.get(wname, 0.5)
            score = val * 180.0 - dist
            if dist < scale * 6.0 and score > best_cr_score:
                best_cr_score = score
                best_cr = (cx, cy, wname)
        if best_cr is not None:
            cx, cy, wname = best_cr
            tx, ty = maze.clamp_point(cx, cy) if maze else (cx, cy)
            return MacroPlan(
                intent="crate",
                target_x=tx,
                target_y=ty,
                fire_policy="opportunistic",
                thought=sanitize_thought(f"发现{wname}道具箱，优先绕路拾取强化火力"),
                ping={"kind": "take_crate", "x": round(tx, 1), "y": round(ty, 1)}
                if my_team is not None
                else None,
                updated_at=now,
                plan_tick=tick,
                source=source,
            )

    # 5. Teammate focus ping or nearest enemy attack / flank
    focus_target_id: int | None = None
    for p in obs.get("team_pings") or []:
        if int(p.get("sender", -1)) != self_id and p.get("kind") == "focus":
            tgt = p.get("target")
            if tgt is not None:
                focus_target_id = int(tgt)
                break

    if enemies:
        chosen = None
        if focus_target_id is not None:
            chosen = next(
                (e for e in enemies if int(e.get("id", -1)) == focus_target_id), None
            )
        if chosen is None:
            enemies.sort(
                key=lambda e: math.hypot(
                    float(e.get("x", 0.0)) - mx, float(e.get("y", 0.0)) - my
                )
            )
            chosen = enemies[0]

        ex, ey = float(chosen.get("x", 0.0)), float(chosen.get("y", 0.0))
        eid = int(chosen.get("id", 0))
        dist = math.hypot(ex - mx, ey - my)
        has_los = maze.has_los(mx, my, ex, ey) if maze else False

        if focus_target_id == eid:
            thought = f"响应队友集火信号，包抄目标 #{eid + 1}"
        elif has_los and dist < scale * 4.2:
            thought = "直线视野清空，果断压进并瞄准开火！"
        elif my_weapon in ("laser", "death_ray"):
            thought = f"手持{my_weapon}，卡住通道寻找致命直瞄角度"
        else:
            thought = "锁定敌方侧翼，寻找反弹角度开火"

        return MacroPlan(
            intent="attack",
            target_x=ex,
            target_y=ey,
            fire_policy="aggressive" if (has_los or dist < scale * 4.5) else "opportunistic",
            thought=sanitize_thought(thought),
            ping={
                "kind": "focus",
                "target": eid,
                "x": round(ex, 1),
                "y": round(ey, 1),
            }
            if my_team is not None
            else None,
            updated_at=now,
            plan_tick=tick,
            source=source,
        )

    # 6. Default patrol / center hold
    cx = maze.map_w * 0.5 if maze else mx
    cy = maze.map_h * 0.5 if maze else my
    return MacroPlan(
        intent="hold",
        target_x=cx,
        target_y=cy,
        fire_policy="opportunistic",
        thought="地形狭窄，向地图中心稳步推进掌控视野",
        ping=None,
        updated_at=now,
        plan_tick=tick,
        source=source,
    )


def extract_json_object(raw_text: str) -> dict[str, Any] | None:
    """Extract first valid JSON object from an LLM response (handles markdown code fences)."""
    if not raw_text:
        return None
    text = raw_text.strip()
    if text.startswith("```"):
        text = re.sub(r"^```(?:json)?\s*", "", text, flags=re.IGNORECASE)
        text = re.sub(r"\s*```$", "", text)
    try:
        obj = json.loads(text)
        if isinstance(obj, dict):
            return obj
    except json.JSONDecodeError:
        pass
    start = text.find("{")
    end = text.rfind("}")
    if start != -1 and end > start:
        try:
            obj = json.loads(text[start : end + 1])
            if isinstance(obj, dict):
                return obj
        except json.JSONDecodeError:
            return None
    return None


def parse_llm_macro_plan(
    payload: dict[str, Any],
    obs: dict[str, Any],
    maze: FastMaze | None,
) -> MacroPlan | None:
    intent = str(payload.get("intent", "attack")).strip().lower()
    if intent not in VALID_INTENTS:
        intent = "attack"
    fire_policy = str(payload.get("fire_policy", "opportunistic")).strip().lower()
    if fire_policy not in VALID_FIRE_POLICIES:
        fire_policy = "opportunistic"

    fallback_x = maze.map_w * 0.5 if maze else 200.0
    fallback_y = maze.map_h * 0.5 if maze else 150.0
    try:
        tx = float(payload.get("target_x", fallback_x))
        ty = float(payload.get("target_y", fallback_y))
        if not (math.isfinite(tx) and math.isfinite(ty)):
            tx, ty = fallback_x, fallback_y
    except (TypeError, ValueError):
        tx, ty = fallback_x, fallback_y
    if maze:
        tx, ty = maze.clamp_point(tx, ty)

    thought = sanitize_thought(payload.get("thought"), "执行战术计划，持续观察战场")
    ping = sanitize_ping(payload.get("ping"))
    return MacroPlan(
        intent=intent,
        target_x=tx,
        target_y=ty,
        fire_policy=fire_policy,
        thought=thought,
        ping=ping,
        updated_at=time.monotonic(),
        plan_tick=int(obs.get("tick", 0)),
        source="llm",
    )


class LocalMicroController:
    """Ultra-fast (< 1.5ms/tick) 25Hz tactical executor for the latest MacroPlan."""

    def __init__(self) -> None:
        self.maze: FastMaze | None = None
        self.my_slot: int = 0
        self.prev_pos: dict[int, tuple[float, float]] = {}
        self.vel: dict[int, tuple[float, float]] = {}
        self.pos_history: deque[tuple[float, float]] = deque(maxlen=10)
        self.unstuck_ticks: int = 0
        self.unstuck_turn: int = 1
        self.last_fire_tick: int = -100
        self.last_ping_tick: int = -100
        self.last_ping_key: str = ""

    def on_round_start(self, msg: dict[str, Any]) -> None:
        self.my_slot = int(msg.get("slot", 0))
        maze_data = msg.get("maze")
        self.maze = FastMaze(maze_data) if isinstance(maze_data, dict) else None
        self.reset_round()

    def reset_round(self) -> None:
        self.prev_pos.clear()
        self.vel.clear()
        self.pos_history.clear()
        self.unstuck_ticks = 0
        self.unstuck_turn = 1 if (self.my_slot % 2 == 0) else -1
        self.last_fire_tick = -100
        self.last_ping_tick = -100
        self.last_ping_key = ""

    def _update_velocities(self, tanks: list[dict[str, Any]], max_step: float) -> None:
        new_pos: dict[int, tuple[float, float]] = {}
        lim2 = (max_step * 1.8) ** 2
        for t in tanks:
            if not t.get("alive", False):
                continue
            tid = int(t.get("id", -1))
            tx, ty = float(t.get("x", 0.0)), float(t.get("y", 0.0))
            new_pos[tid] = (tx, ty)
            prev = self.prev_pos.get(tid)
            if prev is not None:
                vx, vy = tx - prev[0], ty - prev[1]
                if vx * vx + vy * vy > lim2:
                    vx, vy = 0.0, 0.0
                self.vel[tid] = (vx, vy)
            else:
                self.vel[tid] = (0.0, 0.0)
        self.prev_pos = new_pos

    def _build_hazards(
        self,
        obs: dict[str, Any],
        maze: FastMaze,
        self_id: int,
        mx: float,
        my: float,
    ) -> tuple[
        list[tuple[float, float, float, float, float, float]],
        list[tuple[float, float, float, float]],
    ]:
        """Returns (segment_hazards, point_hazards)."""
        s = maze.scale
        max_r2 = (6.5 * s) ** 2
        segs: list[tuple[float, float, float, float, float, float]] = []
        pts: list[tuple[float, float, float, float]] = []

        for b in obs.get("bullets") or []:
            bx, by = float(b.get("x", 0.0)), float(b.get("y", 0.0))
            if (bx - mx) ** 2 + (by - my) ** 2 > max_r2:
                continue
            vx, vy = float(b.get("vx", 0.0)), float(b.get("vy", 0.0))
            spd = math.hypot(vx, vy)
            if spd < 1e-4:
                continue
            bounces = maze.trace_bounces(bx, by, vx / spd, vy / spd, 1, spd * 14.0)
            for x1, y1, x2, y2, _, _ in bounces:
                segs.append((x1, y1, x2, y2, 0.46 * s, 180.0))

        for pr in obs.get("projectiles") or []:
            px, py = float(pr.get("x", 0.0)), float(pr.get("y", 0.0))
            if (px - mx) ** 2 + (py - my) ** 2 > max_r2:
                continue
            vx, vy = float(pr.get("vx", 0.0)), float(pr.get("vy", 0.0))
            kind = str(pr.get("kind", ""))
            rad = 1.45 * s if kind == "frag_bomb" else 0.56 * s
            weight = 240.0 if kind in ("homing", "frag_bomb") else 185.0
            segs.append((px, py, px + vx * 12.0, py + vy * 12.0, rad, weight))

        for lsr in obs.get("lasers") or []:
            lpts = lsr.get("points") or ()
            for i in range(len(lpts) - 1):
                segs.append(
                    (
                        float(lpts[i][0]),
                        float(lpts[i][1]),
                        float(lpts[i + 1][0]),
                        float(lpts[i + 1][1]),
                        0.50 * s,
                        520.0,
                    )
                )

        for dr in obs.get("death_rays") or []:
            if dr.get("active", False) or int(dr.get("warmup_left", 99)) <= 16:
                dpts = dr.get("points") or ()
                w = 700.0 if dr.get("active", False) else 380.0
                for i in range(len(dpts) - 1):
                    segs.append(
                        (
                            float(dpts[i][0]),
                            float(dpts[i][1]),
                            float(dpts[i + 1][0]),
                            float(dpts[i + 1][1]),
                            0.78 * s,
                            w,
                        )
                    )

        for m in obs.get("mines") or []:
            mx2, my2 = float(m.get("x", 0.0)), float(m.get("y", 0.0))
            tr = float(m.get("trigger_radius", 0.55 * s)) + 0.35 * s
            pts.append((mx2, my2, tr, 260.0))

        return segs, pts

    def _danger_at(
        self,
        x: float,
        y: float,
        seg_hazards: list[tuple[float, float, float, float, float, float]],
        pt_hazards: list[tuple[float, float, float, float]],
    ) -> float:
        cost = 0.0
        for x1, y1, x2, y2, rad, w in seg_hazards:
            r2 = rad * rad
            d2 = pt_seg_dist_sq(x, y, x1, y1, x2, y2)
            if d2 < r2:
                ratio = 1.0 - math.sqrt(d2) / max(1e-4, rad)
                cost += w * (0.35 + ratio * ratio)
        for px, py, rad, w in pt_hazards:
            d2 = (x - px) ** 2 + (y - py) ** 2
            if d2 < rad * rad:
                ratio = 1.0 - math.sqrt(d2) / max(1e-4, rad)
                cost += w * (0.4 + ratio)
        return cost

    def _is_shot_safe(
        self,
        maze: FastMaze,
        me: dict[str, Any],
        fire_deg: float,
        allies: list[dict[str, Any]],
    ) -> bool:
        s = maze.scale
        tx, ty = float(me.get("x", 0.0)), float(me.get("y", 0.0))
        weapon = str(me.get("weapon", "bullet"))
        dx, dy = dir_from_deg(fire_deg)
        px, py = -dy, dx
        muzzle_off = s * 4.5 / 16.0
        mx = tx + dx * muzzle_off
        my = ty + dy * muzzle_off

        # 3-ray muzzle clearance to avoid wall/corner self-kills
        min_clear = muzzle_off + maze.ht + (
            0.55 * s if weapon in ("frag", "homing") else 0.25 * s
        )
        side_off = 0.12 * s
        for lat in (0.0, -side_off, side_off):
            wt, _, _, whit = maze.raycast(
                tx + px * lat, ty + py * lat, dx, dy, min_clear + 2.0
            )
            if whit != 0 and wt < min_clear:
                return False

        # Never fire near-perpendicular into a very close wall with bouncing bullets
        if weapon in ("bullet", "gatling"):
            wt0, _, _, whit0 = maze.raycast(mx, my, dx, dy, 1.65 * s)
            if whit0 == 1 and abs(dx) < 0.36 and wt0 < 1.50 * s:
                return False
            if whit0 == 2 and abs(dy) < 0.36 and wt0 < 1.50 * s:
                return False

        # Friendly-fire & bounce-back check
        if weapon == "death_ray":
            ex = mx + dx * (maze.w + maze.h) * s
            ey = my + dy * (maze.w + maze.h) * s
            for a in allies:
                if pt_seg_dist_sq(float(a["x"]), float(a["y"]), mx, my, ex, ey) < (0.95 * s) ** 2:
                    return False
            return True

        max_b = 3 if allies else 2
        segs = maze.trace_bounces(mx, my, dx, dy, max_b, 9.5 * s)
        ally_r2 = (0.85 * s) ** 2
        self_r2 = (0.65 * s) ** 2
        for idx, (x1, y1, x2, y2, _, _) in enumerate(segs):
            for a in allies:
                if pt_seg_dist_sq(float(a["x"]), float(a["y"]), x1, y1, x2, y2) < ally_r2:
                    return False
            if idx >= 1 and pt_seg_dist_sq(tx, ty, x1, y1, x2, y2) < self_r2:
                return False
        return True

    def _find_shot_target_angle(
        self,
        maze: FastMaze,
        me: dict[str, Any],
        enemies: list[dict[str, Any]],
        fire_policy: str,
    ) -> tuple[float | None, bool]:
        """Returns (desired_aim_deg, ready_to_fire_now)."""
        if not enemies:
            return None, False
        s = maze.scale
        tx, ty = float(me.get("x", 0.0)), float(me.get("y", 0.0))
        ang = float(me.get("angle", 0.0))
        weapon = str(me.get("weapon", "bullet"))
        bullet_spd = 5.5 * maze.unit if weapon == "gatling" else 4.5 * maze.unit
        muzzle_off = s * 4.5 / 16.0
        mx = tx + math.sin(ang * DEG2RAD) * muzzle_off
        my = ty - math.cos(ang * DEG2RAD) * muzzle_off

        best_aim: float | None = None
        best_dist = 1e18

        for e in enemies:
            ex, ey = float(e.get("x", 0.0)), float(e.get("y", 0.0))
            if int(e.get("invuln_ticks", 0)) > 8:
                continue
            eid = int(e.get("id", -1))
            evx, evy = self.vel.get(eid, (0.0, 0.0))
            dist = math.hypot(ex - tx, ey - ty)
            lead_t = min(14.0, dist / max(1.0, bullet_spd))
            px = ex + evx * lead_t * 0.65
            py = ey + evy * lead_t * 0.65
            if weapon == "death_ray" or maze.has_los(tx, ty, px, py) or maze.has_los(tx, ty, ex, ey):
                if dist < best_dist:
                    best_dist = dist
                    best_aim = angle_to(px - tx, py - ty)

        # Direct LOS firing check
        if best_aim is not None:
            diff = abs(wrap_deg(best_aim - ang))
            tol = 13.0 if fire_policy == "aggressive" else 8.5
            if weapon == "laser":
                tol = 5.5
            elif weapon == "gatling":
                tol = 16.0
            if diff <= tol and best_dist <= (11.0 * s if fire_policy == "aggressive" else 8.0 * s):
                return best_aim, True
            return best_aim, False

        # Opportunistic 1-bounce bank shot check along current barrel
        if fire_policy != "hold" and weapon in ("bullet", "laser", "gatling"):
            dx, dy = dir_from_deg(ang)
            segs = maze.trace_bounces(mx, my, dx, dy, 1, 8.0 * s)
            hit_r2 = (0.48 * s) ** 2
            for seg_idx, (x1, y1, x2, y2, _, _) in enumerate(segs):
                if seg_idx == 0:
                    continue
                for e in enemies:
                    if int(e.get("invuln_ticks", 0)) > 6:
                        continue
                    if pt_seg_dist_sq(float(e["x"]), float(e["y"]), x1, y1, x2, y2) < hit_r2:
                        return ang, True

        return None, False

    def compute_action(
        self, obs: dict[str, Any], plan: MacroPlan
    ) -> dict[str, Any]:
        tick = int(obs.get("tick", 0))
        self_id = int(obs.get("self_id", self.my_slot))
        thought = sanitize_thought(plan.thought)

        if obs.get("frozen", False) or obs.get("phase") not in ("playing", None):
            return {
                "tick": tick,
                "forward": False,
                "backward": False,
                "left": False,
                "right": False,
                "fire": False,
                "thought": thought,
            }

        tanks = obs.get("tanks") or []
        me = next((t for t in tanks if int(t.get("id", -1)) == self_id), None)
        if not me or not me.get("alive", False):
            return {
                "tick": tick,
                "forward": False,
                "backward": False,
                "left": False,
                "right": False,
                "fire": False,
                "thought": thought,
            }

        maze = self.maze
        if maze is None:
            return {
                "tick": tick,
                "forward": False,
                "backward": False,
                "left": False,
                "right": False,
                "fire": False,
                "thought": thought,
            }

        s = maze.scale
        fwd_spd = 4.0 * maze.unit
        rev_spd = 2.5 * maze.unit
        self._update_velocities(tanks, fwd_spd)

        mx, my = float(me.get("x", 0.0)), float(me.get("y", 0.0))
        ang = float(me.get("angle", 0.0))
        my_team = me.get("team")
        weapon = str(me.get("weapon", "bullet"))
        locked = bool(me.get("locked", False))

        allies = [
            t
            for t in tanks
            if int(t.get("id", -1)) != self_id
            and t.get("alive", False)
            and my_team is not None
            and t.get("team") == my_team
        ]
        enemies = [
            t
            for t in tanks
            if int(t.get("id", -1)) != self_id
            and t.get("alive", False)
            and (my_team is None or t.get("team") != my_team)
        ]

        # Special case: steering an active RC missile while tank is locked
        if locked and weapon == "rc_missile":
            rc = next(
                (
                    p
                    for p in (obs.get("projectiles") or [])
                    if p.get("kind") == "rc_missile" and int(p.get("owner", -1)) == self_id
                ),
                None,
            )
            if rc and enemies:
                rx, ry = float(rc.get("x", 0.0)), float(rc.get("y", 0.0))
                rang = float(rc.get("angle", 0.0))
                nearest_e = min(
                    enemies,
                    key=lambda e: (float(e["x"]) - rx) ** 2 + (float(e["y"]) - ry) ** 2,
                )
                desired = angle_to(float(nearest_e["x"]) - rx, float(nearest_e["y"]) - ry)
                diff = wrap_deg(desired - rang)
                return {
                    "tick": tick,
                    "forward": False,
                    "backward": False,
                    "left": diff < -7.5,
                    "right": diff > 7.5,
                    "fire": False,
                    "thought": thought,
                }

        # Stuck detection
        self.pos_history.append((mx, my))
        if len(self.pos_history) >= 10:
            ox, oy = self.pos_history[0]
            if math.hypot(mx - ox, my - oy) < 0.20 * s and plan.intent != "hold":
                self.unstuck_ticks = 8
                self.unstuck_turn = -self.unstuck_turn
                self.pos_history.clear()

        # Resolve navigation waypoint using BFS when target is behind walls
        goal_x, goal_y = maze.clamp_point(plan.target_x, plan.target_y)
        if not maze.has_los(mx, my, goal_x, goal_y):
            my_cell = maze.cell_of(mx, my)
            goal_cell = maze.cell_of(goal_x, goal_y)
            _, next_cell = maze.bfs_first_step(my_cell, goal_cell)
            if next_cell != my_cell:
                goal_x, goal_y = maze.cell_center(next_cell)

        # Build local hazard field
        seg_hazards, pt_hazards = self._build_hazards(obs, maze, self_id, mx, my)
        cur_danger = self._danger_at(mx, my, seg_hazards, pt_hazards)

        # Find aim angle / firing opportunity
        aim_deg, ready_fire = self._find_shot_target_angle(
            maze, me, enemies, plan.fire_policy
        )

        # Evaluate 9 movement candidates over a short lookahead (4 ticks)
        clearance = 0.27 * s
        best_move = (0, 0, 0, 0)
        best_cost = 1e18

        if self.unstuck_ticks > 0:
            self.unstuck_ticks -= 1
            best_move = (0, 1, 1 if self.unstuck_turn < 0 else 0, 1 if self.unstuck_turn > 0 else 0)
        else:
            dist_to_goal_now = math.hypot(goal_x - mx, goal_y - my)
            desired_heading = (
                angle_to(goal_x - mx, goal_y - my)
                if dist_to_goal_now > 0.25 * s
                else (aim_deg if aim_deg is not None else ang)
            )
            st = obs.get("storm")
            storm_active = isinstance(st, dict) and bool(st.get("active", False))
            sx = float(st.get("x", 0.0)) if storm_active else 0.0
            sy = float(st.get("y", 0.0)) if storm_active else 0.0
            sr = float(st.get("radius", 9999.0)) if storm_active else 9999.0

            for f, b, l, r in MOVE_CANDIDATES:
                sim_x, sim_y, sim_ang = mx, my, ang
                wall_pen = 0.0
                haz_pen = 0.0
                for step in range(1, 5):
                    if l:
                        sim_ang -= 10.0
                    if r:
                        sim_ang += 10.0
                    dx, dy = dir_from_deg(sim_ang)
                    speed = (fwd_spd if f else 0.0) - (rev_spd if b else 0.0)
                    nx = sim_x + dx * speed
                    ny = sim_y + dy * speed
                    if maze.near_wall(nx, ny, clearance):
                        wall_pen += 140.0
                    else:
                        sim_x, sim_y = nx, ny
                    haz_pen += self._danger_at(sim_x, sim_y, seg_hazards, pt_hazards) * (
                        1.0 if step <= 2 else 0.65
                    )

                new_dist = math.hypot(goal_x - sim_x, goal_y - sim_y)
                progress_cost = new_dist * (1.2 if cur_danger < 40.0 else 0.35)

                # Heading alignment toward goal or aim target
                target_ang = (
                    aim_deg
                    if (aim_deg is not None and cur_danger < 35.0 and plan.intent == "attack" and dist_to_goal_now < 3.5 * s)
                    else desired_heading
                )
                ang_cost = abs(wrap_deg(target_ang - sim_ang)) * 0.28

                # Storm safety cost
                storm_cost = 0.0
                if storm_active:
                    d_st = math.hypot(sim_x - sx, sim_y - sy)
                    if d_st > sr * 0.88:
                        storm_cost = (d_st - sr * 0.88) * 6.0

                # Slight preference for forward over reverse & moving over stalling
                bias = 0.0
                if b and not f:
                    bias += 6.0
                if not f and not b and not l and not r and cur_danger > 10.0:
                    bias += 30.0

                total_cost = wall_pen + haz_pen + progress_cost + ang_cost + storm_cost + bias
                if total_cost < best_cost:
                    best_cost = total_cost
                    best_move = (f, b, l, r)

        f, b, l, r = best_move
        post_ang = ang + (-10.0 if l else 0.0) + (10.0 if r else 0.0)

        # Firing decision (respecting fire_policy & safety)
        should_fire = False
        if weapon == "mine":
            # Drop mine when an enemy is within medium range and not on top of ally
            if enemies and tick - self.last_fire_tick >= 18:
                min_ed = min(math.hypot(float(e["x"]) - mx, float(e["y"]) - my) for e in enemies)
                if 1.1 * s < min_ed < 3.6 * s:
                    should_fire = True
        elif weapon == "frag":
            # Remote-detonate active frag bomb when near enemy & safe from self/allies
            active_frag = next(
                (
                    p
                    for p in (obs.get("projectiles") or [])
                    if p.get("kind") == "frag_bomb" and int(p.get("owner", -1)) == self_id
                ),
                None,
            )
            if active_frag is not None:
                fx, fy = float(active_frag["x"]), float(active_frag["y"])
                if math.hypot(fx - mx, fy - my) > 2.4 * s:
                    near_enemy = any(
                        math.hypot(float(e["x"]) - fx, float(e["y"]) - fy) < 1.8 * s
                        for e in enemies
                    )
                    near_ally = any(
                        math.hypot(float(a["x"]) - fx, float(a["y"]) - fy) < 2.2 * s
                        for a in allies
                    )
                    if near_enemy and not near_ally:
                        should_fire = True
            elif ready_fire and plan.fire_policy != "hold" and tick - self.last_fire_tick >= 12:
                should_fire = self._is_shot_safe(maze, me, post_ang, allies)
        else:
            fire_cooldown = 4 if weapon == "gatling" else (8 if plan.fire_policy == "aggressive" else 12)
            live_bullets = int(me.get("live_bullets", 0))
            ammo_ok = weapon != "bullet" or live_bullets < 5
            if (
                ready_fire
                and ammo_ok
                and tick - self.last_fire_tick >= fire_cooldown
                and (plan.fire_policy != "hold" or cur_danger > 140.0)
            ):
                should_fire = self._is_shot_safe(maze, me, post_ang, allies)

        if should_fire:
            self.last_fire_tick = tick

        out: dict[str, Any] = {
            "tick": tick,
            "forward": bool(f),
            "backward": bool(b),
            "left": bool(l),
            "right": bool(r),
            "fire": bool(should_fire),
            "thought": thought,
        }

        # Emit optional validated TeamPing (only in team mode, rate-limited)
        if my_team is not None and plan.ping is not None:
            pkey = f"{plan.ping.get('kind')}:{plan.ping.get('target', '')}"
            if tick - self.last_ping_tick >= 30 or pkey != self.last_ping_key:
                out["ping"] = plan.ping
                self.last_ping_tick = tick
                self.last_ping_key = pkey

        return out


class LiveLlmBridge:
    """Decoupled 25Hz main-loop controller + async background LLM/mock planner."""

    def __init__(
        self,
        *,
        mock: bool,
        provider: str,
        api_base: str,
        api_key: str,
        model: str,
        interval_ms: int,
        timeout_ms: int,
        verbose: bool = False,
    ) -> None:
        self.mock = mock
        self.provider = provider
        self.api_base = api_base.rstrip("/")
        self.api_key = api_key
        self.model = model
        self.interval_s = max(0.05, interval_ms / 1000.0)
        self.timeout_s = max(0.2, timeout_ms / 1000.0)
        self.verbose = verbose

        self.controller = LocalMicroController()

        self._lock = threading.Lock()
        self._latest_obs: dict[str, Any] | None = None
        self._latest_maze: FastMaze | None = None
        self._latest_obs_tick: int = -1
        self._last_planned_tick: int = -1
        self._plan = MacroPlan()
        self._plan_count: int = 0
        self._last_err_log_time: float = 0.0

        self._stop_event = threading.Event()
        self._wake_event = threading.Event()
        self._worker = threading.Thread(
            target=self._planner_loop, name="llm-macro-planner", daemon=True
        )
        self._started = False

    def start(self) -> None:
        if not self._started:
            self._started = True
            self._worker.start()

    def stop(self) -> None:
        self._stop_event.set()
        self._wake_event.set()
        if self._started and self._worker.is_alive():
            self._worker.join(timeout=0.5)

    @property
    def plan_count(self) -> int:
        with self._lock:
            return self._plan_count

    def _log(self, msg: str) -> None:
        sys.stderr.write(f"[llm_bridge] {msg}\n")
        sys.stderr.flush()

    def handle_round_start(self, msg: dict[str, Any]) -> None:
        self.controller.on_round_start(msg)
        maze = self.controller.maze
        with self._lock:
            self._latest_maze = maze
            self._latest_obs = None
            self._latest_obs_tick = -1
            self._last_planned_tick = -1
            self._plan = MacroPlan(
                intent="hold",
                target_x=maze.map_w * 0.5 if maze else 200.0,
                target_y=maze.map_h * 0.5 if maze else 150.0,
                fire_policy="opportunistic",
                thought="新回合开启，扫描迷宫结构与敌方方位",
                ping=None,
                updated_at=time.monotonic(),
                plan_tick=-1,
                source="round_start",
            )

    def handle_round_end(self, msg: dict[str, Any]) -> None:
        self.controller.reset_round()
        if self.verbose:
            self._log(
                f"round_end round={msg.get('round')} scores={msg.get('scores')}"
            )

    def handle_tick(self, obs: dict[str, Any]) -> dict[str, Any]:
        tick = int(obs.get("tick", 0))
        with self._lock:
            self._latest_obs = obs
            self._latest_obs_tick = tick
            need_immediate_bootstrap = self._plan.plan_tick < 0
            if need_immediate_bootstrap:
                # Instant non-blocking heuristic bootstrap on the very first tick of a round
                self._plan = heuristic_macro_plan(obs, self._latest_maze, source="bootstrap")
            plan = self._plan

        if need_immediate_bootstrap:
            self._wake_event.set()

        return self.controller.compute_action(obs, plan)

    def _call_llm_api(
        self, compact_obs: dict[str, Any], obs: dict[str, Any], maze: FastMaze | None
    ) -> MacroPlan | None:
        url = f"{self.api_base}/chat/completions"
        body = {
            "model": self.model,
            "temperature": 0.25,
            "max_tokens": 180,
            "messages": [
                {"role": "system", "content": SYSTEM_PROMPT},
                {
                    "role": "user",
                    "content": json.dumps(compact_obs, ensure_ascii=False, separators=(",", ":")),
                },
            ],
        }
        data = json.dumps(body, ensure_ascii=False).encode("utf-8")
        headers = {
            "Content-Type": "application/json",
            "Accept": "application/json",
        }
        if self.api_key:
            headers["Authorization"] = f"Bearer {self.api_key}"

        req = urllib.request.Request(url, data=data, headers=headers, method="POST")
        with urllib.request.urlopen(req, timeout=self.timeout_s) as resp:
            raw = resp.read().decode("utf-8", errors="replace")

        parsed = json.loads(raw)
        choices = parsed.get("choices") or []
        if not choices:
            return None
        message = choices[0].get("message") or {}
        content = message.get("content", "")
        if isinstance(content, list):
            content = "".join(
                str(part.get("text", ""))
                for part in content
                if isinstance(part, dict)
            )
        obj = extract_json_object(str(content))
        if not obj:
            return None
        return parse_llm_macro_plan(obj, obs, maze)

    def _planner_loop(self) -> None:
        while not self._stop_event.is_set():
            self._wake_event.wait(timeout=self.interval_s)
            self._wake_event.clear()
            if self._stop_event.is_set():
                break

            with self._lock:
                obs = self._latest_obs
                maze = self._latest_maze
                obs_tick = self._latest_obs_tick
                last_planned = self._last_planned_tick

            if obs is None or obs_tick == last_planned:
                continue

            new_plan: MacroPlan | None = None
            if self.mock:
                new_plan = heuristic_macro_plan(obs, maze, source="mock")
            else:
                try:
                    compact = compress_observation(obs, maze)
                    if compact.get("alive", True):
                        new_plan = self._call_llm_api(compact, obs, maze)
                except (urllib.error.URLError, TimeoutError, json.JSONDecodeError, OSError) as exc:
                    now = time.monotonic()
                    if now - self._last_err_log_time >= 5.0:
                        self._last_err_log_time = now
                        self._log(f"LLM API fallback ({type(exc).__name__}): {exc}")
                except Exception as exc:  # pragma: no cover
                    now = time.monotonic()
                    if now - self._last_err_log_time >= 5.0:
                        self._last_err_log_time = now
                        self._log(f"Unexpected planner error: {exc}")

                if new_plan is None:
                    new_plan = heuristic_macro_plan(obs, maze, source="fallback")

            with self._lock:
                self._plan = new_plan
                self._last_planned_tick = obs_tick
                self._plan_count += 1


def resolve_runtime_config(args: argparse.Namespace) -> dict[str, Any]:
    preset = PROVIDER_PRESETS.get(args.provider, PROVIDER_PRESETS["openai"])
    api_base = args.api_base or os.environ.get("LLM_API_BASE") or preset["api_base"]
    model = args.model or os.environ.get("LLM_MODEL") or preset["model"]

    api_key = args.api_key or ""
    if not api_key:
        for env_name in preset["env_keys"]:
            val = os.environ.get(env_name, "").strip()
            if val:
                api_key = val
                break

    use_mock = bool(args.mock)
    if not use_mock and preset["requires_key"] and not api_key:
        use_mock = True

    if args.interval_ms is not None:
        interval_ms = args.interval_ms
    else:
        interval_ms = 350 if use_mock else 400

    return {
        "mock": use_mock,
        "provider": args.provider,
        "api_base": api_base,
        "api_key": api_key,
        "model": model,
        "interval_ms": interval_ms,
        "timeout_ms": args.timeout_ms,
    }


def run_self_test() -> int:
    """Simulates init + 15 ticks of SDK v2 JSON observations in mock mode."""
    bridge = LiveLlmBridge(
        mock=True,
        provider="openai",
        api_base="http://127.0.0.1:0/v1",
        api_key="",
        model="mock-local",
        interval_ms=60,
        timeout_ms=500,
        verbose=False,
    )
    bridge.start()

    try:
        # Build a realistic 8x6 maze with internal walls
        w, h, scale = 8, 6, 50.0
        walls = [
            [0.0, 0.0, w * scale, 0.0],
            [0.0, h * scale, w * scale, h * scale],
            [0.0, 0.0, 0.0, h * scale],
            [w * scale, 0.0, w * scale, h * scale],
            [100.0, 50.0, 100.0, 200.0],
            [200.0, 100.0, 300.0, 100.0],
            [250.0, 150.0, 250.0, 250.0],
        ]
        round_start = {
            "type": "round_start",
            "protocol_version": 2,
            "slot": 0,
            "tank_count": 4,
            "round": 1,
            "tick_hz": 25,
            "delay_ticks": 0,
            "timeout_ms": 25,
            "maze": {
                "width": w,
                "height": h,
                "scale": scale,
                "wall_thickness": 5.0,
                "walls": walls,
            },
        }
        bridge.handle_round_start(round_start)

        latencies_ms: list[float] = []
        thoughts_seen: list[str] = []

        for tick in range(1, 16):
            # Vary tactical scenarios across 15 ticks (combat, bullet threat, crate, airdrop, storm, team ping)
            bullets = []
            if 3 <= tick <= 5:
                bullets.append(
                    {"owner": 1, "x": 140.0 - (tick - 3) * 8.0, "y": 75.0, "vx": -4.5, "vy": 0.2}
                )
            airdrops = []
            if 6 <= tick <= 8:
                airdrops.append(
                    {
                        "x": 175.0,
                        "y": 175.0,
                        "ticks_left": 0 if tick >= 7 else 20,
                        "total_ticks": 75,
                        "landed": tick >= 7,
                        "reward_kind": "equipment",
                        "reward": "electro_shield",
                    }
                )
            crates = (
                [{"x": 125.0, "y": 225.0, "landed": True, "weapon": "laser"}]
                if 9 <= tick <= 11
                else []
            )
            storm = (
                {
                    "x": 200.0,
                    "y": 150.0,
                    "radius": 110.0,
                    "max_radius": 260.0,
                    "active": True,
                    "ticks_until_start": 0,
                }
                if tick >= 12
                else None
            )
            team_pings = (
                [{"sender": 2, "tick": tick, "kind": "focus", "target": 1, "x": 325.0, "y": 75.0}]
                if tick in (1, 2, 10)
                else []
            )

            obs = {
                "type": "tick",
                "tick": tick,
                "round": 1,
                "self_id": 0,
                "phase": "playing",
                "frozen": False,
                "tanks": [
                    {
                        "id": 0,
                        "team": 1,
                        "x": 65.0 + tick * 1.5,
                        "y": 75.0,
                        "angle": 85.0,
                        "alive": True,
                        "weapon": "bullet",
                        "live_bullets": 0,
                        "locked": False,
                        "score": 1,
                        "lives": 3,
                        "invuln_ticks": 0,
                        "respawn_delay": 0,
                    },
                    {
                        "id": 1,
                        "team": 2,
                        "x": 325.0,
                        "y": 75.0,
                        "angle": 270.0,
                        "alive": True,
                        "weapon": "laser",
                        "live_bullets": 0,
                        "locked": False,
                        "score": 0,
                        "lives": 3,
                        "invuln_ticks": 0,
                        "respawn_delay": 0,
                    },
                    {
                        "id": 2,
                        "team": 1,
                        "x": 75.0,
                        "y": 225.0,
                        "angle": 10.0,
                        "alive": True,
                        "weapon": "bullet",
                        "live_bullets": 0,
                        "locked": False,
                        "score": 1,
                        "lives": 3,
                        "invuln_ticks": 0,
                        "respawn_delay": 0,
                    },
                ],
                "bullets": bullets,
                "projectiles": [],
                "crates": crates,
                "mines": [],
                "equipment": [],
                "aimers": [],
                "lasers": [],
                "death_rays": [],
                "airdrops": airdrops,
                "storm": storm,
                "team_pings": team_pings,
            }

            # Round-trip through JSON to verify exact wire serialization/deserialization
            raw_in = json.dumps(obs)
            t0 = time.perf_counter()
            parsed_in = json.loads(raw_in)
            action = bridge.handle_tick(parsed_in)
            raw_out = json.dumps(action, ensure_ascii=False, separators=(",", ":"))
            elapsed_ms = (time.perf_counter() - t0) * 1000.0
            latencies_ms.append(elapsed_ms)

            # Validate output JSON contract
            decoded = json.loads(raw_out)
            assert decoded.get("tick") == tick, f"tick mismatch: {decoded}"
            for key in ("forward", "backward", "left", "right", "fire"):
                assert isinstance(decoded.get(key), bool), f"missing/invalid key {key}"
            thought = decoded.get("thought")
            assert isinstance(thought, str) and 1 <= len(thought) <= MAX_THOUGHT_LEN, (
                f"invalid thought: {thought!r}"
            )
            assert "\n" not in raw_out and "\r" not in raw_out, "output must be single-line JSON"
            assert elapsed_ms < 20.0, f"tick {tick} exceeded 20ms latency budget: {elapsed_ms:.2f}ms"
            thoughts_seen.append(thought)

            # Allow background planner thread to run asynchronously between scenario transitions
            if tick in (2, 5, 8, 11, 14):
                time.sleep(0.08)

        assert bridge.plan_count >= 2, f"background async planner did not cycle: count={bridge.plan_count}"
        avg_ms = sum(latencies_ms) / len(latencies_ms)
        max_ms = max(latencies_ms)
        unique_thoughts = list(dict.fromkeys(thoughts_seen))
        print(
            f"[SELF-TEST PASS] 15/15 ticks OK | avg={avg_ms:.2f}ms max={max_ms:.2f}ms (<20ms) "
            f"| async_plans={bridge.plan_count} | unique_thoughts={len(unique_thoughts)}"
        )
        for sample in unique_thoughts[:5]:
            print(f"  thought: {sample}")
        return 0
    finally:
        bridge.stop()


def build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="TankTrouble Live LLM Real-Time Agent Bridge (SDK v2, stdlib only)"
    )
    parser.add_argument(
        "--mock",
        action="store_true",
        help="Run zero-API-key offline tactical planner mode (auto-enabled if no API key is set)",
    )
    parser.add_argument(
        "--provider",
        choices=tuple(PROVIDER_PRESETS.keys()),
        default="openai",
        help="LLM provider preset (default: openai)",
    )
    parser.add_argument("--api-base", default="", help="OpenAI-compatible API base URL")
    parser.add_argument("--api-key", default="", help="API key (or set OPENAI_API_KEY / DEEPSEEK_API_KEY / GEMINI_API_KEY)")
    parser.add_argument("--model", default="", help="Model name override")
    parser.add_argument(
        "--interval-ms",
        type=int,
        default=None,
        help="Background LLM planning interval in ms (default: 400ms live, 350ms mock)",
    )
    parser.add_argument(
        "--timeout-ms",
        type=int,
        default=2500,
        help="HTTP request timeout per LLM macro-plan call in ms (default: 2500)",
    )
    parser.add_argument(
        "--self-test",
        action="store_true",
        help="Run built-in 15-tick SDK v2 mock verification and exit",
    )
    parser.add_argument(
        "--verbose",
        action="store_true",
        help="Print diagnostic logs to stderr",
    )
    return parser


def main() -> int:
    # Ensure UTF-8 stdio on Windows so Chinese thought danmaku never fails to encode
    if hasattr(sys.stdin, "reconfigure"):
        try:
            sys.stdin.reconfigure(encoding="utf-8")
        except Exception:
            pass
    if hasattr(sys.stdout, "reconfigure"):
        try:
            sys.stdout.reconfigure(encoding="utf-8")
        except Exception:
            pass
    if hasattr(sys.stderr, "reconfigure"):
        try:
            sys.stderr.reconfigure(encoding="utf-8")
        except Exception:
            pass

    parser = build_arg_parser()
    args = parser.parse_args()

    if args.self_test:
        return run_self_test()

    cfg = resolve_runtime_config(args)
    bridge = LiveLlmBridge(
        mock=cfg["mock"],
        provider=cfg["provider"],
        api_base=cfg["api_base"],
        api_key=cfg["api_key"],
        model=cfg["model"],
        interval_ms=cfg["interval_ms"],
        timeout_ms=cfg["timeout_ms"],
        verbose=args.verbose,
    )
    if args.verbose or cfg["mock"]:
        mode_desc = "mock" if cfg["mock"] else f"{cfg['provider']}:{cfg['model']}"
        sys.stderr.write(
            f"[llm_bridge] started mode={mode_desc} interval={cfg['interval_ms']}ms\n"
        )
        sys.stderr.flush()

    bridge.start()
    stdin = sys.stdin
    stdout = sys.stdout
    try:
        for line in stdin:
            line = line.strip()
            if not line:
                continue
            try:
                msg = json.loads(line)
            except json.JSONDecodeError:
                continue
            if not isinstance(msg, dict):
                continue

            mtype = msg.get("type")
            if mtype == "round_start":
                bridge.handle_round_start(msg)
            elif mtype == "round_end":
                bridge.handle_round_end(msg)
            elif mtype == "tick":
                action = bridge.handle_tick(msg)
                stdout.write(json.dumps(action, ensure_ascii=False, separators=(",", ":")) + "\n")
                stdout.flush()
    except (BrokenPipeError, KeyboardInterrupt):
        pass
    finally:
        bridge.stop()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
