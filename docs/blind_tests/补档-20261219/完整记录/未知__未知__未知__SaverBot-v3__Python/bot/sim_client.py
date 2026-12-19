#!/usr/bin/env python3
"""Zero-dependency Python client for the Pure-4399 physics simulator.

Prefers the native C-ABI shared library (`tank_sim.dll` on Windows / `libtank_sim.so`
on Linux) via Python's built-in `ctypes` (no third-party packages required, ~0.03 ms/call).
Falls back to `wasmtime` + `sim.wasm` if only `sim.wasm` is present or explicitly requested.

Usage inside a Python Bot:
    from sim_client import SimClient   # or: from sdk.sim_client import SimClient

    sim = SimClient()                  # auto-locates tank_sim.dll (or sim.wasm)
    rules = sim.rules()
    sim.load_obs(obs)
    sim.save_slot(0)
    state = sim.step([0x11, 0x00])      # 5-key bitmask per tank (F=1, B=2, L=4, R=8, Fire=16)
    sim.restore_slot(0)
    trace = sim.trace_bullet(x, y, vx, vy, owner=0, max_ticks=120)
    plans = [[[0x01, 0]] * 20, [[0x04, 0]] * 20]
    first_hit = [r["hit_tick"] for r in sim.probe(plans, watch=0)]
"""
from __future__ import annotations

import ctypes
import json
import sys
from pathlib import Path
from typing import Any, Sequence


def _native_lib_name() -> str:
    if sys.platform.startswith("win"):
        return "tank_sim.dll"
    if sys.platform == "darwin":
        return "libtank_sim.dylib"
    return "libtank_sim.so"


def _resolve_native_path(lib_path: str | Path | None) -> Path | None:
    here = Path(__file__).resolve().parent
    lib_name = _native_lib_name()
    if lib_path is None:
        candidates = [
            here / lib_name,
            Path("sdk") / lib_name,
            Path(lib_name),
            here.parent.parent / "sdk" / lib_name,
        ]
    else:
        p = Path(lib_path)
        if p.suffix.lower() == ".wasm":
            return None
        if p.is_file():
            return p
        candidates = [p, here / p.name, here / p]
    for cand in candidates:
        if cand.is_file():
            return cand
    return None


def _resolve_wasm_path(wasm_path: str | Path | None) -> Path:
    here = Path(__file__).resolve().parent
    if wasm_path is None:
        candidates = [
            here / "sim.wasm",
            Path("sdk/sim.wasm"),
            Path("sim.wasm"),
            here.parent.parent / "sdk/sim.wasm",
        ]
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
        f"cannot locate {_native_lib_name()} or sim.wasm (tried: {tried}); "
        f"copy {_native_lib_name()} (or sim.wasm) beside sim_client.py when freezing a bot"
    )


class _NativeBackend:
    """In-process C-ABI backend using Python standard library ctypes (zero external deps)."""

    def __init__(self, lib_path: Path) -> None:
        self.path = lib_path
        dll = ctypes.CDLL(str(lib_path))
        self._dll = dll

        dll.sim_abi_version.argtypes = []
        dll.sim_abi_version.restype = ctypes.c_uint32

        dll.sim_out_ptr.argtypes = []
        dll.sim_out_ptr.restype = ctypes.c_void_p

        dll.sim_out_len.argtypes = []
        dll.sim_out_len.restype = ctypes.c_uint32

        dll.sim_rules_json.argtypes = []
        dll.sim_rules_json.restype = ctypes.c_uint32

        dll.sim_load_obs.argtypes = [ctypes.c_void_p, ctypes.c_size_t]
        dll.sim_load_obs.restype = ctypes.c_uint32

        dll.sim_save_slot.argtypes = [ctypes.c_uint32]
        dll.sim_save_slot.restype = ctypes.c_uint32

        dll.sim_restore_slot.argtypes = [ctypes.c_uint32]
        dll.sim_restore_slot.restype = ctypes.c_uint32

        dll.sim_step.argtypes = [ctypes.c_void_p, ctypes.c_size_t]
        dll.sim_step.restype = ctypes.c_uint32

        dll.sim_step_n.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_uint32]
        dll.sim_step_n.restype = ctypes.c_uint32

        dll.sim_state_json.argtypes = []
        dll.sim_state_json.restype = ctypes.c_uint32

        dll.sim_trace_bullet.argtypes = [
            ctypes.c_double,
            ctypes.c_double,
            ctypes.c_double,
            ctypes.c_double,
            ctypes.c_int32,
            ctypes.c_uint32,
        ]
        dll.sim_trace_bullet.restype = ctypes.c_uint32

        self._trace_bullet_aged = getattr(dll, "sim_trace_bullet_aged", None)
        if self._trace_bullet_aged is not None:
            self._trace_bullet_aged.argtypes = [
                ctypes.c_double,
                ctypes.c_double,
                ctypes.c_double,
                ctypes.c_double,
                ctypes.c_int32,
                ctypes.c_uint32,
                ctypes.c_uint32,
            ]
            self._trace_bullet_aged.restype = ctypes.c_uint32

        self._trace_bullet_hit = getattr(dll, "sim_trace_bullet_hit", None)
        if self._trace_bullet_hit is not None:
            self._trace_bullet_hit.argtypes = [
                ctypes.c_double,
                ctypes.c_double,
                ctypes.c_double,
                ctypes.c_double,
                ctypes.c_int32,
                ctypes.c_uint32,
            ]
            self._trace_bullet_hit.restype = ctypes.c_uint32

        self._trace_bullet_aged_hit = getattr(dll, "sim_trace_bullet_aged_hit", None)
        if self._trace_bullet_aged_hit is not None:
            self._trace_bullet_aged_hit.argtypes = [
                ctypes.c_double,
                ctypes.c_double,
                ctypes.c_double,
                ctypes.c_double,
                ctypes.c_int32,
                ctypes.c_uint32,
                ctypes.c_uint32,
            ]
            self._trace_bullet_aged_hit.restype = ctypes.c_uint32

        self._probe = getattr(dll, "sim_probe", None)
        if self._probe is not None:
            self._probe.argtypes = [
                ctypes.c_void_p,
                ctypes.c_size_t,
                ctypes.c_uint32,
                ctypes.c_uint32,
                ctypes.c_int32,
            ]
            self._probe.restype = ctypes.c_uint32

    @staticmethod
    def _buf_ptr(data: bytes | bytearray):
        n = len(data)
        if n == 0:
            return None, 0
        arr = (ctypes.c_uint8 * n).from_buffer_copy(data)
        return ctypes.cast(arr, ctypes.c_void_p), n

    def read_out_json(self) -> dict[str, Any]:
        length = int(self._dll.sim_out_len())
        if length <= 0:
            return {}
        ptr = self._dll.sim_out_ptr()
        if not ptr:
            return {}
        return json.loads(ctypes.string_at(ptr, length).decode("utf-8"))

    def abi_version(self) -> int:
        return int(self._dll.sim_abi_version())

    def rules(self) -> dict[str, Any]:
        self._dll.sim_rules_json()
        return self.read_out_json()

    def load_obs(self, raw: bytes) -> tuple[int, dict[str, Any]]:
        ptr, n = self._buf_ptr(raw)
        ok = int(self._dll.sim_load_obs(ptr, n))
        return ok, self.read_out_json()

    def save_slot(self, slot: int) -> bool:
        return int(self._dll.sim_save_slot(int(slot))) == 1

    def restore_slot(self, slot: int) -> bool:
        return int(self._dll.sim_restore_slot(int(slot))) == 1

    def step(self, raw: bytes) -> dict[str, Any]:
        ptr, n = self._buf_ptr(raw)
        self._dll.sim_step(ptr, n)
        return self.read_out_json()

    def step_n(self, raw: bytes, ticks: int) -> dict[str, Any]:
        ptr, n = self._buf_ptr(raw)
        self._dll.sim_step_n(ptr, n, int(ticks))
        return self.read_out_json()

    def state(self) -> dict[str, Any]:
        self._dll.sim_state_json()
        return self.read_out_json()

    def trace_bullet(
        self, x: float, y: float, vx: float, vy: float, owner: int, max_ticks: int, ticks_left: int
    ) -> dict[str, Any]:
        if ticks_left == 250:
            self._dll.sim_trace_bullet(x, y, vx, vy, owner, max_ticks)
        elif self._trace_bullet_aged is None:
            raise RuntimeError("this tank_sim library has no sim_trace_bullet_aged (needs sim_abi_version 3)")
        else:
            self._trace_bullet_aged(x, y, vx, vy, owner, max_ticks, ticks_left)
        return self.read_out_json()

    def trace_bullet_hit(
        self, x: float, y: float, vx: float, vy: float, owner: int, max_ticks: int, ticks_left: int
    ) -> dict[str, Any]:
        if ticks_left == 250 and self._trace_bullet_hit is not None:
            self._trace_bullet_hit(x, y, vx, vy, owner, max_ticks)
            return self.read_out_json()
        if ticks_left != 250 and self._trace_bullet_aged_hit is not None:
            self._trace_bullet_aged_hit(x, y, vx, vy, owner, max_ticks, ticks_left)
            return self.read_out_json()
        return self.trace_bullet(x, y, vx, vy, owner, max_ticks, ticks_left)

    def probe(self, raw: bytes, stride: int, ticks: int, watch: int) -> dict[str, Any]:
        if self._probe is None:
            raise RuntimeError("this tank_sim library has no sim_probe (needs sim_abi_version 2)")
        ptr, n = self._buf_ptr(raw)
        self._probe(ptr, n, stride, ticks, watch)
        return self.read_out_json()


class _WasmBackend:
    """Fallback WASM backend using wasmtime (kept for backwards compatibility with sim.wasm)."""

    def __init__(self, wasm_path: Path) -> None:
        try:
            import wasmtime  # type: ignore
        except ImportError as exc:
            raise RuntimeError(
                "wasmtime is required to run sim.wasm from Python: pip install wasmtime "
                f"(or place {_native_lib_name()} beside sim_client.py for zero-dependency native execution)"
            ) from exc

        self.path = wasm_path
        self._store = wasmtime.Store()
        module = wasmtime.Module.from_file(self._store.engine, str(wasm_path))
        self._instance = wasmtime.Instance(self._store, module, [])
        exports = self._instance.exports(self._store)
        self._mem = exports["memory"]
        self._abi_version = exports["sim_abi_version"]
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
        except (KeyError, IndexError):
            self._trace_bullet_aged = None
        try:
            self._trace_bullet_hit = exports["sim_trace_bullet_hit"]
        except (KeyError, IndexError):
            self._trace_bullet_hit = None
        try:
            self._trace_bullet_aged_hit = exports["sim_trace_bullet_aged_hit"]
        except (KeyError, IndexError):
            self._trace_bullet_aged_hit = None
        try:
            self._probe = exports["sim_probe"]
        except (KeyError, IndexError):
            self._probe = None

    def read_out_json(self) -> dict[str, Any]:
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

    def abi_version(self) -> int:
        return int(self._abi_version(self._store))

    def rules(self) -> dict[str, Any]:
        self._rules_json(self._store)
        return self.read_out_json()

    def load_obs(self, raw: bytes) -> tuple[int, dict[str, Any]]:
        ok = self._with_bytes(raw, lambda p, n: self._load_obs(self._store, p, n))
        return ok, self.read_out_json()

    def save_slot(self, slot: int) -> bool:
        return int(self._save_slot(self._store, int(slot))) == 1

    def restore_slot(self, slot: int) -> bool:
        return int(self._restore_slot(self._store, int(slot))) == 1

    def step(self, raw: bytes) -> dict[str, Any]:
        self._with_bytes(raw, lambda p, n: self._step(self._store, p, n))
        return self.read_out_json()

    def step_n(self, raw: bytes, ticks: int) -> dict[str, Any]:
        self._with_bytes(raw, lambda p, n: self._step_n(self._store, p, n, int(ticks)))
        return self.read_out_json()

    def state(self) -> dict[str, Any]:
        self._state_json(self._store)
        return self.read_out_json()

    def trace_bullet(
        self, x: float, y: float, vx: float, vy: float, owner: int, max_ticks: int, ticks_left: int
    ) -> dict[str, Any]:
        args = (self._store, float(x), float(y), float(vx), float(vy), int(owner), int(max_ticks))
        if ticks_left == 250:
            self._trace_bullet(*args)
        elif self._trace_bullet_aged is None:
            raise RuntimeError("this sim.wasm has no sim_trace_bullet_aged (needs sim_abi_version 3)")
        else:
            self._trace_bullet_aged(*args, int(ticks_left))
        return self.read_out_json()

    def trace_bullet_hit(
        self, x: float, y: float, vx: float, vy: float, owner: int, max_ticks: int, ticks_left: int
    ) -> dict[str, Any]:
        args = (self._store, float(x), float(y), float(vx), float(vy), int(owner), int(max_ticks))
        if ticks_left == 250 and self._trace_bullet_hit is not None:
            self._trace_bullet_hit(*args)
            return self.read_out_json()
        if ticks_left != 250 and self._trace_bullet_aged_hit is not None:
            self._trace_bullet_aged_hit(*args, int(ticks_left))
            return self.read_out_json()
        return self.trace_bullet(x, y, vx, vy, owner, max_ticks, ticks_left)

    def probe(self, raw: bytes, stride: int, ticks: int, watch: int) -> dict[str, Any]:
        if self._probe is None:
            raise RuntimeError("this sim.wasm has no sim_probe (needs sim_abi_version 2)")
        self._with_bytes(raw, lambda p, n: self._probe(self._store, p, n, stride, ticks, watch))
        return self.read_out_json()


class SimClient:
    def __init__(self, path: str | Path | None = None) -> None:
        native = _resolve_native_path(path)
        if native is not None:
            self._backend = _NativeBackend(native)
            self.backend = "native"
        else:
            wasm = _resolve_wasm_path(path)
            self._backend = _WasmBackend(wasm)
            self.backend = "wasm"

    def abi_version(self) -> int:
        return self._backend.abi_version()

    def rules(self) -> dict[str, Any]:
        return self._backend.rules()

    def load_obs(self, obs: dict[str, Any] | str | bytes) -> dict[str, Any]:
        """Forward phase + optional phase_ticks_left intact, including opaque JSON input."""
        raw = (
            bytes(obs)
            if isinstance(obs, (bytes, bytearray))
            else obs.encode("utf-8")
            if isinstance(obs, str)
            else json.dumps(obs).encode("utf-8")
        )
        ok, res = self._backend.load_obs(raw)
        if ok != 1:
            raise ValueError(f"sim_load_obs failed: {res}")
        return res

    def save_slot(self, slot: int) -> bool:
        return self._backend.save_slot(slot)

    def restore_slot(self, slot: int) -> bool:
        return self._backend.restore_slot(slot)

    def step(self, input_bytes: Sequence[int]) -> dict[str, Any]:
        """Advance 1 tick. IMPORTANT: `input_bytes[i]` controls `obs["tanks"][i]` (list index, NOT `tank["id"]`)."""
        raw = bytes(int(b) & 0x1F for b in input_bytes)
        return self._backend.step(raw)

    def step_n(self, input_bytes: Sequence[int], ticks: int) -> dict[str, Any]:
        """Advance `ticks` ticks holding `input_bytes` (indexed by `obs["tanks"]` list order, NOT `tank["id"]`)."""
        raw = bytes(int(b) & 0x1F for b in input_bytes)
        return self._backend.step_n(raw, int(ticks))

    def state(self) -> dict[str, Any]:
        return self._backend.state()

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
        `points` is capped at 64 vertices (`points_truncated=True` if corner-bounces exceed 64).
        For fast multi-angle sweeps where you only need hit/bounce scalars, prefer `trace_bullet_hit`.
        """
        return self._backend.trace_bullet(
            float(x), float(y), float(vx), float(vy), int(owner), int(max_ticks), int(ticks_left)
        )

    def trace_bullet_hit(
        self,
        x: float,
        y: float,
        vx: float,
        vy: float,
        owner: int = -1,
        max_ticks: int = 120,
        ticks_left: int = 250,
    ) -> dict[str, Any]:
        """Lightweight variant of `trace_bullet`: omits `points` and returns only scalar hit/bounce/ticks/end."""
        return self._backend.trace_bullet_hit(
            float(x), float(y), float(vx), float(vy), int(owner), int(max_ticks), int(ticks_left)
        )

    def probe_raw(self, raw: bytes, stride: int, ticks: int, watch: int = -1) -> list[dict[str, Any]]:
        res = self._backend.probe(bytes(raw), int(stride), int(ticks), int(watch))
        if not res.get("ok"):
            raise ValueError(f"sim_probe failed: {res}")
        return res["results"]

    def probe(self, plans: Sequence[Sequence[Sequence[int]]], watch: int = -1) -> list[dict[str, Any]]:
        """Try several key plans from the loaded state without changing it.

        Each plan is a list of rows (one row per tick, same length for every plan); each row
        holds one key byte per tank in `obs["tanks"]` list order (NOT `tank["id"]`), as in `step`.
        `watch` is a `tank["id"]`. Returns one dict per plan with `hit_tick` (1-based tick at which
        tank `watch` was destroyed, or None), `hit_by`, `ticks` and `hits`.
        """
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
        res = self._backend.probe(bytes(raw), stride, ticks, int(watch))
        if not res.get("ok"):
            raise ValueError(f"sim_probe failed: {res}")
        return res["results"]
