#!/usr/bin/env python3
"""Optional lightweight Python wrapper for sdk/sim.wasm (requires `pip install wasmtime`).

Usage inside a Python Bot:
    from sim_client import SimClient   # 或 from sdk.sim_client import SimClient

    sim = SimClient()                  # 默认从 sim_client.py 同目录自动加载 sim.wasm
    rules = sim.rules()
    sim.load_obs(obs)
    sim.save_slot(0)
    state = sim.step([0x11, 0x00])      # 5-key bitmask per tank (F=1, B=2, L=4, R=8, Fire=16)
    sim.restore_slot(0)
    trace = sim.trace_bullet(x, y, vx, vy, owner=0, max_ticks=120)
    # Try two 20-tick plans at once; the loaded state is left unchanged.
    plans = [[[0x01, 0]] * 20, [[0x04, 0]] * 20]   # each row: one key byte per tank
    first_hit = [r["hit_tick"] for r in sim.probe(plans, watch=0)]
"""
from __future__ import annotations

import json
from pathlib import Path
from typing import Any, Sequence


def _resolve_wasm_path(wasm_path: str | Path | None) -> Path:
    here = Path(__file__).resolve().parent
    if wasm_path is None:
        candidates = [here / "sim.wasm", Path("sdk/sim.wasm"), Path("sim.wasm")]
    else:
        p = Path(wasm_path)
        if p.is_file():
            return p
        candidates = [p, here / p.name, here / p]
    for cand in candidates:
        if cand.is_file():
            return cand
    tried = ", ".join(str(c) for c in candidates)
    raise FileNotFoundError(
        f"cannot locate sim.wasm (tried: {tried}); copy sim.wasm beside sim_client.py when freezing a bot"
    )


class SimClient:
    def __init__(self, wasm_path: str | Path | None = None) -> None:
        try:
            import wasmtime  # type: ignore
        except ImportError as exc:
            raise RuntimeError(
                "wasmtime is required to run sim.wasm from Python: pip install wasmtime"
            ) from exc

        resolved = _resolve_wasm_path(wasm_path)
        self._store = wasmtime.Store()
        module = wasmtime.Module.from_file(self._store.engine, str(resolved))
        self._instance = wasmtime.Instance(self._store, module, [])
        exports = self._instance.exports(self._store)
        self._mem = exports["memory"]
        self._alloc = exports["sim_alloc"]
        self._dealloc = exports["sim_dealloc"]
        self._out_ptr = exports["sim_out_ptr"]
        self._out_len = exports["sim_out_len"]
        self._rules_json = exports["sim_rules_json"]
        self._load_obs = exports["sim_load_obs"]
        self._save_slot = exports["sim_save_slot"]
        self._restore_slot = exports["sim_restore_slot"]
        self._step = exports["sim_step"]
        self._step_n = exports["sim_step_n"]
        self._state_json = exports["sim_state_json"]
        self._trace_bullet = exports["sim_trace_bullet"]
        try:
            self._trace_bullet_aged = exports["sim_trace_bullet_aged"]
        except (KeyError, IndexError):  # sim.wasm before ABI version 3
            self._trace_bullet_aged = None
        try:
            self._probe = exports["sim_probe"]
        except (KeyError, IndexError):  # sim.wasm before ABI version 2
            self._probe = None

    def _read_out_json(self) -> dict[str, Any]:
        length = int(self._out_len(self._store))
        if length <= 0:
            return {}
        ptr = int(self._out_ptr(self._store))
        raw = self._mem.read(self._store, ptr, ptr + length)
        return json.loads(raw.decode("utf-8"))

    def _with_bytes(self, data: bytes, fn) -> int:
        n = len(data)
        ptr = int(self._alloc(self._store, n)) if n > 0 else 0
        try:
            if n > 0:
                self._mem.write(self._store, data, ptr)
            return int(fn(ptr, n))
        finally:
            if n > 0:
                self._dealloc(self._store, ptr, n)

    def rules(self) -> dict[str, Any]:
        self._rules_json(self._store)
        return self._read_out_json()

    def load_obs(self, obs: dict[str, Any] | str | bytes) -> dict[str, Any]:
        """Forward phase + optional phase_ticks_left intact, including opaque JSON input."""
        raw = (
            obs
            if isinstance(obs, (bytes, bytearray))
            else obs.encode("utf-8")
            if isinstance(obs, str)
            else json.dumps(obs).encode("utf-8")
        )
        ok = self._with_bytes(raw, lambda p, n: self._load_obs(self._store, p, n))
        res = self._read_out_json()
        if ok != 1:
            raise ValueError(f"sim_load_obs failed: {res}")
        return res

    def save_slot(self, slot: int) -> bool:
        return int(self._save_slot(self._store, int(slot))) == 1

    def restore_slot(self, slot: int) -> bool:
        return int(self._restore_slot(self._store, int(slot))) == 1

    def step(self, input_bytes: Sequence[int]) -> dict[str, Any]:
        raw = bytes(int(b) & 0x1F for b in input_bytes)
        self._with_bytes(raw, lambda p, n: self._step(self._store, p, n))
        return self._read_out_json()

    def step_n(self, input_bytes: Sequence[int], ticks: int) -> dict[str, Any]:
        raw = bytes(int(b) & 0x1F for b in input_bytes)
        self._with_bytes(raw, lambda p, n: self._step_n(self._store, p, n, int(ticks)))
        return self._read_out_json()

    def state(self) -> dict[str, Any]:
        self._state_json(self._store)
        return self._read_out_json()

    def trace_bullet(
        self,
        x: float,
        y: float,
        vx: float,
        vy: float,
        owner: int = -1,
        max_ticks: int = 120,
        ticks_left: int = 250,
    ) -> dict[str, Any]:
        """Preview one normal bullet with the tanks standing still.

        ticks_left is the bullet's remaining life from the observation (250 = fired this
        tick); the preview stops when it runs out, and only a 250 bullet spares its owner.
        """
        args = (self._store, float(x), float(y), float(vx), float(vy), int(owner), int(max_ticks))
        if int(ticks_left) == 250:
            self._trace_bullet(*args)
        elif self._trace_bullet_aged is None:
            raise RuntimeError("this sim.wasm has no sim_trace_bullet_aged (needs sim_abi_version 3)")
        else:
            self._trace_bullet_aged(*args, int(ticks_left))
        return self._read_out_json()

    def probe(self, plans: Sequence[Sequence[Sequence[int]]], watch: int = -1) -> list[dict[str, Any]]:
        """Try several key plans from the loaded state without changing it.

        Each plan is a list of rows (one row per tick, same length for every plan); each row
        holds one key byte per tank as in `step`. Returns one dict per plan with `hit_tick`
        (1-based tick at which tank `watch` was destroyed, or None), `hit_by`, `ticks` and `hits`.
        """
        if self._probe is None:
            raise RuntimeError("this sim.wasm has no sim_probe (needs sim_abi_version 2)")
        plans = [list(plan) for plan in plans]
        if not plans or not plans[0] or any(len(p) != len(plans[0]) for p in plans):
            raise ValueError("probe needs at least one plan, all with the same number of ticks")
        stride = max(len(row) for plan in plans for row in plan) or 1
        raw = bytearray()
        for plan in plans:
            for row in plan:
                raw += bytes(int(b) & 0x1F for b in row)
                raw += bytes(stride - len(row))
        ticks = len(plans[0])
        self._with_bytes(bytes(raw), lambda p, n: self._probe(self._store, p, n, stride, ticks, int(watch)))
        res = self._read_out_json()
        if not res.get("ok"):
            raise ValueError(f"sim_probe failed: {res}")
        return res["results"]
