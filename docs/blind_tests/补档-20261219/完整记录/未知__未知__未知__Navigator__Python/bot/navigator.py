"""Probe-based navigation for the Tank Trouble bot.

Uses the SDK's own physics simulator (`sim_probe`) to score candidate key
plans.  This sidesteps every wall-sliding / corner-stuck edge case because the
candidate's own hull is simulated by the exact engine code.

All plans are expressed as per-tick 5-key bit masks (F=1 B=2 L=4 R=8 Fire=16)
indexed by the *observation tank list order* (not tank.id).
"""
from __future__ import annotations

import math
from typing import Any, Dict, List, Optional, Sequence, Tuple

FWD = 1
BWD = 2
LEFT = 4
RIGHT = 8
FIRE = 16

# Candidate single-step actions we consider when choosing the next tick.
SINGLE_ACTIONS = [
    0,            # idle
    FWD,
    FWD | LEFT,
    FWD | RIGHT,
    BWD,
    BWD | LEFT,
    BWD | RIGHT,
    LEFT,
    RIGHT,
    FWD | BWD | LEFT,
    FWD | BWD | RIGHT,
]


class Navigator:
    """Chooses the next key mask by simulating short plans with the real engine."""

    def __init__(self, sim) -> None:
        self.sim = sim
        self.my_id = 0
        self.my_idx = 0
        self.n_tanks = 0
        self._cache: Dict[Any, Any] = {}

    def set_obs(self, obs: Dict[str, Any]) -> None:
        tanks = obs.get("tanks") or []
        self.n_tanks = len(tanks)
        self.my_idx = 0
        for i, t in enumerate(tanks):
            if int(t.get("id", -1)) == self.my_id:
                self.my_idx = i
                break

    # ------------------------------------------------------------------
    def _row(self, keys: int) -> bytes:
        """Build one input row: my keys + neutral for everyone else."""
        row = bytearray(self.n_tanks)
        if 0 <= self.my_idx < self.n_tanks:
            row[self.my_idx] = keys & 0xFF
        return bytes(row)

    def _plan_bytes(self, plans: Sequence[Sequence[int]], horizon: int) -> bytes:
        out = bytearray()
        for p in plans:
            for t in range(horizon):
                out += self._row(p[t] if t < len(p) else p[-1])
        return bytes(out)

    # ------------------------------------------------------------------
    def simulate(self, plans: Sequence[Sequence[int]], horizon: int) -> List[Dict[str, Any]]:
        """Run several plans in one native call; return per-plan hit info."""
        if not plans:
            return []
        raw = self._plan_bytes(plans, horizon)
        try:
            res = self.sim.probe(raw, self.n_tanks, horizon, self.my_id)
        except Exception:
            return []
        results = res.get("results") or []
        out = []
        for r in results:
            out.append(r)
        return out

    def probe_positions(self, plans: Sequence[Sequence[int]], horizon: int) -> List[Optional[Tuple[float, float, float]]]:
        """Simulate each plan and return the end state of my tank.

        Uses save/restore slots around single-step calls; cheaper than probe
        when we need positions rather than hit ticks.
        """
        out: List[Optional[Tuple[float, float, float]]] = []
        for p in plans:
            try:
                self.sim.save_slot(0)
                last = None
                for t in range(horizon):
                    st = self.sim.step(self._row(p[t] if t < len(p) else p[-1]))
                    tanks = st.get("tanks") or []
                    if 0 <= self.my_idx < len(tanks):
                        tk = tanks[self.my_idx]
                        last = (float(tk.get("x", 0.0)), float(tk.get("y", 0.0)), float(tk.get("angle", 0.0)))
                self.sim.restore_slot(0)
                out.append(last)
            except Exception:
                out.append(None)
        return out
