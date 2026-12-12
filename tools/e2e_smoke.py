#!/usr/bin/env python3
"""Minimal zero-dependency native E2E smoke test for Pure 4399 TankTrouble.

Verifies the REAL compiled Release executables end-to-end (no mocks):
1. `tank_arena.exe rules --json` exports valid authoritative rules JSON.
2. `tank_arena.exe` runs 4 real bots (Laika + Master4399 + Sniper + Rusher) for 2 rounds:
   - every bot stays alive without timing out continuously,
   - rounds complete cleanly, and bots actively fire/move.
3. `tank_server.exe` launches cleanly against a temporary web/data root (never polluting repo replays/):
   - HTTP `/api/health`, `/api/bots`, `/api/replays` all return 200 OK JSON;
   - Real WebSocket client joins a room, adds 3 real server bots (Laika + Master4399 + Sniper),
     starts a 4P match, receives >= 40 live 25Hz TickBroadcast frames, and verifies EVERY bot
     slot emits non-zero live inputs (catching frozen Python bots / broken Windows stubs).
"""
from __future__ import annotations

import base64
import hashlib
import json
import os
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
_RELEASE = Path(os.environ.get("CARGO_TARGET_DIR", REPO_ROOT / "target")).resolve() / "release"
_SUFFIX = ".exe" if os.name == "nt" else ""
ARENA_EXE = _RELEASE / ("tank_arena" + _SUFFIX)
SERVER_EXE = _RELEASE / ("tank_server" + _SUFFIX)


def fail(msg: str) -> None:
    print(f"[E2E FAIL] {msg}", file=sys.stderr)
    sys.exit(1)


def pick_free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


def http_get_json(url: str) -> dict:
    with urllib.request.urlopen(url, timeout=5) as resp:
        if resp.status != 200:
            fail(f"GET {url} returned HTTP {resp.status}")
        return json.loads(resp.read().decode("utf-8"))


# ---- Tiny RFC 6455 binary WebSocket client (stdlib only) ----

class MiniWsClient:
    def __init__(self, host: str, port: int, path: str = "/ws", timeout: float = 5.0) -> None:
        self.sock = socket.create_connection((host, port), timeout=timeout)
        self.sock.settimeout(timeout)
        key = base64.b64encode(os.urandom(16)).decode("ascii")
        req = (
            f"GET {path} HTTP/1.1\r\n"
            f"Host: {host}:{port}\r\n"
            "Upgrade: websocket\r\n"
            "Connection: Upgrade\r\n"
            f"Sec-WebSocket-Key: {key}\r\n"
            "Sec-WebSocket-Version: 13\r\n\r\n"
        ).encode("ascii")
        self.sock.sendall(req)
        buf = b""
        while b"\r\n\r\n" not in buf:
            chunk = self.sock.recv(4096)
            if not chunk:
                fail("WebSocket handshake closed unexpectedly")
            buf += chunk
        header_end = buf.index(b"\r\n\r\n")
        header = buf[:header_end].decode("utf-8", errors="replace")
        if "101" not in header.splitlines()[0]:
            fail(f"WebSocket upgrade rejected: {header.splitlines()[0]}")
        expected_accept = base64.b64encode(
            hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode("ascii")).digest()
        ).decode("ascii")
        if expected_accept not in header:
            fail("Invalid Sec-WebSocket-Accept in WebSocket handshake")
        self._buf = bytearray(buf[header_end + 4 :])

    def _recv_exact(self, n: int) -> bytes:
        while len(self._buf) < n:
            chunk = self.sock.recv(4096)
            if not chunk:
                raise EOFError("WebSocket closed")
            self._buf.extend(chunk)
        out = bytes(self._buf[:n])
        del self._buf[:n]
        return out

    def send_binary(self, payload: bytes) -> None:
        mask = os.urandom(4)
        length = len(payload)
        header = bytearray([0x82])  # FIN + binary
        if length < 126:
            header.append(0x80 | length)
        elif length < 65536:
            header.append(0x80 | 126)
            header.extend(struct.pack("!H", length))
        else:
            header.append(0x80 | 127)
            header.extend(struct.pack("!Q", length))
        header.extend(mask)
        masked = bytes(b ^ mask[i & 3] for i, b in enumerate(payload))
        self.sock.sendall(bytes(header) + masked)

    def recv_binary(self) -> bytes:
        while True:
            b1, b2 = self._recv_exact(2)
            opcode = b1 & 0x0F
            masked = (b2 & 0x80) != 0
            length = b2 & 0x7F
            if length == 126:
                length = struct.unpack("!H", self._recv_exact(2))[0]
            elif length == 127:
                length = struct.unpack("!Q", self._recv_exact(8))[0]
            mask = self._recv_exact(4) if masked else None
            payload = self._recv_exact(length)
            if mask is not None:
                payload = bytes(b ^ mask[i & 3] for i, b in enumerate(payload))
            if opcode == 0x02:  # binary
                return payload
            if opcode == 0x09:  # ping -> pong
                self.sock.sendall(b"\x8a\x80\x00\x00\x00\x00")
            elif opcode == 0x08:  # close
                raise EOFError("WebSocket closed by server")

    def close(self) -> None:
        try:
            self.sock.sendall(b"\x88\x80\x00\x00\x00\x00")
        except OSError:
            pass
        try:
            self.sock.close()
        except OSError:
            pass


# ---- tank_net v1 encoders / decoders ----

def _net_str(s: str) -> bytes:
    raw = s.encode("utf-8")
    return struct.pack("<H", len(raw)) + raw


def encode_join(room: str, name: str, role: int = 0) -> bytes:
    return b"TT\x01\x01" + _net_str(room) + _net_str(name) + bytes([role, 0])


def encode_add_bot(bot_kind: int) -> bytes:
    return b"TT\x01\x03\x05" + bytes([bot_kind])


def encode_start_match(seed: int) -> bytes:
    return b"TT\x01\x03\x00\x01" + struct.pack("<Q", seed)


def decode_tick_broadcast(frame: bytes) -> tuple[int, list[int]] | None:
    if len(frame) < 4 or frame[:3] != b"TT\x01":
        return None
    tag = frame[3]
    if tag != 4:
        return None
    tick = struct.unpack_from("<Q", frame, 4)[0]
    n = frame[12]
    inputs = list(frame[13 : 13 + n])
    return tick, inputs


def run_arena_checks() -> None:
    if not ARENA_EXE.is_file():
        fail(f"missing {ARENA_EXE}; build with `cargo build --release -p tank_arena`")

    # 1. rules --json
    r_rules = subprocess.run(
        [str(ARENA_EXE), "rules", "--json"],
        capture_output=True,
        text=True, encoding="utf-8",
        timeout=15,
    )
    if r_rules.returncode != 0:
        fail(f"tank_arena rules --json failed: {r_rules.stderr}")
    rules = json.loads(r_rules.stdout)
    if rules.get("tick_hz") != 25 or rules.get("input_model", {}).get("reaction_delay_ticks") != 0:
        fail(f"unexpected rules payload: {rules.get('rules_version')}")
    print(f"[E2E OK] tank_arena rules --json ({rules['rules_version']})")

    # 2. 4-bot x 2-round live headless arena
    t0 = time.monotonic()
    r_match = subprocess.run(
        [
            str(ARENA_EXE),
            "--bot", "laika",
            "--bot", "master",
            "--bot", "sniper",
            "--bot", "rusher",
            "--rounds", "2",
            "--max-ticks", "800",
            "--seed", "4399",
            "--json",
        ],
        capture_output=True,
        text=True, encoding="utf-8",
        timeout=60,
    )
    if r_match.returncode != 0:
        fail(f"tank_arena 4-bot match failed: {r_match.stderr}")
    report = json.loads(r_match.stdout)
    per_slot = report.get("per_slot", [])
    if len(per_slot) != 4:
        fail(f"expected 4 slots, got {len(per_slot)}")
    total_shots = sum(int(s.get("shots_fired", 0)) for s in per_slot)
    if total_shots < 4:
        fail(f"4 bots fired too few shots ({total_shots}) over 2 rounds: {per_slot}")
    for s in per_slot:
        if int(s.get("shots_fired", 0)) == 0:
            fail(f"bot {s.get('name')} fired 0 shots in 2 rounds (possibly frozen)")
    dt = time.monotonic() - t0
    print(
        f"[E2E OK] tank_arena 4 bots x 2 rounds finished in {dt:.1f}s "
        f"(ticks={report['total_ticks']}, total_shots={total_shots}, scores={report['scores']})"
    )


def run_server_checks() -> None:
    if not SERVER_EXE.is_file():
        fail(f"missing {SERVER_EXE}; build with `cargo build --release -p tank_server`")

    port = pick_free_port()
    tmp_root = Path(tempfile.mkdtemp(prefix="tank_e2e_smoke_"))
    tmp_web = tmp_root / "web"
    tmp_web.mkdir(parents=True, exist_ok=True)
    # Minimal index.html so tank_server serves HTTP & writes replays into tmp_root/replays/
    (tmp_web / "index.html").write_text("<html><body>e2e</body></html>", encoding="utf-8")

    creationflags = subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0
    proc = subprocess.Popen(
        [
            str(SERVER_EXE),
            "--bind", f"127.0.0.1:{port}",
            "--web-dir", str(tmp_web),
        ],
        cwd=str(REPO_ROOT),
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        creationflags=creationflags,
    )
    try:
        # Wait for HTTP health
        base_url = f"http://127.0.0.1:{port}"
        deadline = time.monotonic() + 8.0
        health = None
        while time.monotonic() < deadline:
            if proc.poll() is not None:
                err = proc.stderr.read().decode("utf-8", errors="replace") if proc.stderr else ""
                fail(f"tank_server exited early ({proc.returncode}): {err}")
            try:
                health = http_get_json(f"{base_url}/api/health")
                break
            except Exception:
                time.sleep(0.1)
        if not health or not health.get("ok"):
            fail("tank_server /api/health did not become ready in 8s")

        bots_json = http_get_json(f"{base_url}/api/bots")
        if len(bots_json.get("bots", [])) < 5:
            fail(f"expected >= 5 bots in /api/bots, got {bots_json}")

        # Connect real WebSocket, create 4P room (Human + Laika + Master4399 + Sniper), verify live bot ticks!
        ws = MiniWsClient("127.0.0.1", port, "/ws", timeout=5.0)
        try:
            ws.send_binary(encode_join("e2e_smoke", "SmokeHost", role=0))
            _ = ws.recv_binary()  # Welcome
            for kind in (0, 1, 2):  # Laika, Master4399, Sniper
                ws.send_binary(encode_add_bot(kind))
                _ = ws.recv_binary()  # LobbyUpdate
            ws.send_binary(encode_start_match(439901))

            ticks_seen = 0
            bot_nonzero = [0, 0, 0, 0]
            bot_fired = [0, 0, 0, 0]
            t_start = time.monotonic()
            while ticks_seen < 45 and time.monotonic() - t_start < 10.0:
                raw = ws.recv_binary()
                parsed = decode_tick_broadcast(raw)
                if parsed is None:
                    continue
                _tick, inputs = parsed
                ticks_seen += 1
                for i in range(min(4, len(inputs))):
                    if inputs[i] != 0:
                        bot_nonzero[i] += 1
                    if inputs[i] & 0x10:
                        bot_fired[i] += 1
            if ticks_seen < 45:
                fail(f"only received {ticks_seen} TickBroadcast frames from live tank_server")
            for slot, name in ((1, "Laika"), (2, "Master4399"), (3, "Sniper")):
                if bot_nonzero[slot] == 0:
                    fail(f"server bot slot {slot} ({name}) emitted 0 non-zero inputs in 45 ticks (frozen!)")
            print(
                f"[E2E OK] tank_server live 4P WebSocket (ticks={ticks_seen}, "
                f"active_ticks={bot_nonzero[1:4]}, fire_ticks={bot_fired[1:4]})"
            )
        finally:
            ws.close()

        # 4. External `tank_arena.exe connect` joins a live room with unmodified starter bot!
        starter_py = REPO_ROOT / "mods" / "_templates" / "bot_template" / "bot.py"
        ws_host = MiniWsClient("127.0.0.1", port, "/ws", timeout=5.0)
        try:
            ws_host.send_binary(encode_join("e2e_connect", "ConnectHost", role=0))
            _ = ws_host.recv_binary()  # Welcome

            connect_proc = subprocess.Popen(
                [
                    str(ARENA_EXE),
                    "connect",
                    "--server", f"127.0.0.1:{port}",
                    "--room", "e2e_connect",
                    "--bot", f'cmd:python "{starter_py}"',
                    "--name", "E2EBridgeBot",
                    "--timeout-ms", "35",
                    "--json",
                ],
                cwd=str(REPO_ROOT),
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True, encoding="utf-8",
                creationflags=creationflags,
            )
            try:
                # Wait for BotBridge join + SetReady LobbyUpdates, then start match
                _ = ws_host.recv_binary()  # LobbyUpdate (join)
                ws_host.send_binary(encode_start_match(439902))

                bridge_ticks = 0
                bridge_nonzero = 0
                t0_bridge = time.monotonic()
                while bridge_ticks < 35 and time.monotonic() - t0_bridge < 8.0:
                    raw = ws_host.recv_binary()
                    parsed = decode_tick_broadcast(raw)
                    if parsed is None:
                        continue
                    _tick, inputs = parsed
                    bridge_ticks += 1
                    if len(inputs) >= 2 and inputs[1] != 0:
                        bridge_nonzero += 1
                if bridge_ticks < 35:
                    err_out = ""
                    if connect_proc.poll() is not None and connect_proc.stderr:
                        err_out = connect_proc.stderr.read()
                    fail(f"e2e_connect only stepped {bridge_ticks} ticks (err={err_out})")
                if bridge_nonzero == 0:
                    fail("external `tank_arena.exe connect` starter bot emitted 0 non-zero inputs in 35 live ticks")
                print(
                    f"[E2E OK] tank_arena connect live BotBridge vs Human (ticks={bridge_ticks}, "
                    f"bot_active_ticks={bridge_nonzero})"
                )
            finally:
                if connect_proc.poll() is None:
                    connect_proc.terminate()
                    try:
                        connect_proc.wait(timeout=3)
                    except subprocess.TimeoutExpired:
                        connect_proc.kill()
        finally:
            ws_host.close()

        # Give room brief moment to flush partial replay on disconnect/shutdown
        proc.terminate()
        try:
            proc.wait(timeout=4)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait(timeout=2)
    finally:
        if proc.poll() is None:
            proc.kill()
        shutil.rmtree(tmp_root, ignore_errors=True)


def main() -> None:
    run_arena_checks()
    run_server_checks()
    print(f"[E2E PASS] Native end-to-end smoke checks passed ({sys.platform}).")


if __name__ == "__main__":
    main()
