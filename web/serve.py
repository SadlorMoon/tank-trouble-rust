#!/usr/bin/env python3
"""Zero-dependency HTTP server for Pure 4399 TankTrouble Web/Mobile Client.

Serves:
  /                     -> <repo_root>/web/
  /assets/skins/<path>  -> <repo_root>/local_assets/skins/4399_original/<path>
  /assets/sounds/<path> -> <repo_root>/local_assets/sounds/4399_original/<path>
  /api/replays          -> JSON catalog of <repo_root>/sample_replays/*.ttrep
  /sample_replays/<f>   -> <repo_root>/sample_replays/<f>.ttrep (strict read-only)
"""

import argparse
import io
import json
import os
import posixpath
import socket
import sys
import urllib.parse
from http import HTTPStatus
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

WEB_ROOT = Path(__file__).resolve().parent
REPO_ROOT = WEB_ROOT.parent
SKINS_ROOT = (REPO_ROOT / "local_assets" / "skins" / "4399_original").resolve()
SOUNDS_ROOT = (REPO_ROOT / "local_assets" / "sounds" / "4399_original").resolve()
SAMPLE_REPLAYS_ROOT = (REPO_ROOT / "sample_replays").resolve()

MIME_TYPES = {
    ".html": "text/html; charset=utf-8",
    ".htm": "text/html; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".js": "text/javascript; charset=utf-8",
    ".mjs": "text/javascript; charset=utf-8",
    ".json": "application/json; charset=utf-8",
    ".wasm": "application/wasm",
    ".png": "image/png",
    ".jpg": "image/jpeg",
    ".jpeg": "image/jpeg",
    ".svg": "image/svg+xml",
    ".ico": "image/x-icon",
    ".wav": "audio/wav",
    ".mp3": "audio/mpeg",
    ".ogg": "audio/ogg",
    ".ttrep": "application/octet-stream",
}

NO_CACHE_EXTS = {".wasm", ".js", ".mjs", ".html", ".htm", ".css"}
STATIC_CACHE_EXTS = {".png", ".jpg", ".jpeg", ".wav", ".mp3", ".ogg", ".ico", ".svg"}


def _safe_join(base_dir: Path, rel_posix_path: str) -> Path | None:
    """Resolve a URL subpath strictly within base_dir, rejecting any traversal."""
    if "\\" in rel_posix_path or "\x00" in rel_posix_path:
        return None
    raw_parts = [p for p in rel_posix_path.split("/") if p]
    if any(p in (".", "..") or ":" in p for p in raw_parts):
        return None
    cleaned = posixpath.normpath("/" + rel_posix_path).lstrip("/")
    if not cleaned or cleaned == ".":
        target = base_dir
    else:
        parts = [p for p in cleaned.split("/") if p]
        if any(p in (".", "..") or "\\" in p or ":" in p for p in parts):
            return None
        target = base_dir.joinpath(*parts)
    try:
        resolved = target.resolve()
        resolved.relative_to(base_dir)
    except (OSError, ValueError):
        return None
    return resolved


def _fallback_replay_title(filename: str) -> str:
    stem = Path(filename).stem
    pretty = " ".join(part for part in stem.replace("-", "_").split("_") if part)
    return pretty or stem or filename


def _load_replay_manifest(replays_dir: Path) -> tuple[dict[str, dict[str, str]], list[str]]:
    """Optionally read sample_replays/manifest.json for curated Chinese titles & subtitles."""
    manifest_path = replays_dir / "manifest.json"
    if not manifest_path.is_file():
        return {}, []
    try:
        raw = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, json.JSONDecodeError, ValueError):
        return {}, []

    meta_by_file: dict[str, dict[str, str]] = {}
    order: list[str] = []

    def _register(fname: object, entry: object) -> None:
        if not isinstance(fname, str) or not fname.strip():
            return
        key = Path(fname.strip()).name
        if not key.lower().endswith(".ttrep"):
            return
        title = ""
        subtitle = ""
        if isinstance(entry, dict):
            raw_title = entry.get("title") or entry.get("name") or ""
            raw_sub = (
                entry.get("subtitle")
                or entry.get("description")
                or entry.get("desc")
                or ""
            )
            if isinstance(raw_title, str):
                title = raw_title.strip()
            if isinstance(raw_sub, str):
                subtitle = raw_sub.strip()
        elif isinstance(entry, str):
            title = entry.strip()
        if key not in meta_by_file:
            order.append(key)
        meta_by_file[key] = {"title": title, "subtitle": subtitle}

    if isinstance(raw, list):
        for item in raw:
            if isinstance(item, dict):
                _register(item.get("file") or item.get("filename"), item)
    elif isinstance(raw, dict):
        items = raw.get("replays") or raw.get("entries") or raw.get("items")
        if isinstance(items, list):
            for item in items:
                if isinstance(item, dict):
                    _register(item.get("file") or item.get("filename"), item)
        else:
            for k, v in raw.items():
                _register(k, v)

    return meta_by_file, order


def list_sample_replays(replays_dir: Path | None = None) -> dict[str, list[dict[str, object]]]:
    """Scan sample_replays/ for .ttrep files and merge optional manifest.json metadata."""
    base_dir = (replays_dir if replays_dir is not None else SAMPLE_REPLAYS_ROOT).resolve()
    if not base_dir.is_dir():
        return {"replays": []}

    meta_by_file, manifest_order = _load_replay_manifest(base_dir)
    found: dict[str, int] = {}
    try:
        for entry in base_dir.iterdir():
            name = entry.name
            if not name or name.startswith(".") or not name.lower().endswith(".ttrep"):
                continue
            try:
                resolved = entry.resolve()
                resolved.relative_to(base_dir)
                if not resolved.is_file():
                    continue
                size_bytes = int(resolved.stat().st_size)
            except (OSError, ValueError):
                continue
            found[name] = size_bytes
    except OSError:
        return {"replays": []}

    ordered_names = [f for f in manifest_order if f in found]
    seen = set(ordered_names)
    ordered_names.extend(sorted(f for f in found if f not in seen))

    replays: list[dict[str, object]] = []
    for fname in ordered_names:
        meta = meta_by_file.get(fname, {})
        title = meta.get("title") or _fallback_replay_title(fname)
        subtitle = meta.get("subtitle") or ""
        replays.append(
            {
                "file": fname,
                "title": title,
                "subtitle": subtitle,
                "size_bytes": found[fname],
                "url": f"/sample_replays/{urllib.parse.quote(fname)}",
            }
        )
    return {"replays": replays}


def _resolve_sample_replay_file(raw_url_path: str, replays_dir: Path | None = None) -> tuple[int, Path | None]:
    """Validate /sample_replays/<filename>.ttrep strictly. Returns (HTTPStatus, Path|None)."""
    base_dir = (replays_dir if replays_dir is not None else SAMPLE_REPLAYS_ROOT).resolve()
    decoded = urllib.parse.unquote(raw_url_path)
    if not decoded.startswith("/sample_replays/"):
        return HTTPStatus.FORBIDDEN, None

    sub = decoded[len("/sample_replays/") :]
    if (
        not sub
        or "/" in sub
        or "\\" in sub
        or "\x00" in sub
        or ":" in sub
        or ".." in sub
        or sub in (".", "..")
        or not sub.lower().endswith(".ttrep")
    ):
        return HTTPStatus.FORBIDDEN, None

    resolved = _safe_join(base_dir, sub)
    if resolved is None or resolved.parent != base_dir or resolved.suffix.lower() != ".ttrep":
        return HTTPStatus.FORBIDDEN, None

    if not resolved.is_file():
        return HTTPStatus.NOT_FOUND, None

    return HTTPStatus.OK, resolved


class Tank4399Handler(SimpleHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def translate_path(self, path: str) -> str:
        parsed = urllib.parse.urlsplit(path)
        raw_path = urllib.parse.unquote(parsed.path)

        if raw_path == "/assets/skins" or raw_path.startswith("/assets/skins/"):
            sub = raw_path[len("/assets/skins") :].lstrip("/")
            resolved = _safe_join(SKINS_ROOT, sub)
        elif raw_path == "/assets/sounds" or raw_path.startswith("/assets/sounds/"):
            sub = raw_path[len("/assets/sounds") :].lstrip("/")
            resolved = _safe_join(SOUNDS_ROOT, sub)
        else:
            sub = raw_path.lstrip("/")
            if not sub:
                sub = "index.html"
            resolved = _safe_join(WEB_ROOT, sub)

        if resolved is None:
            # Return a path guaranteed not to exist so SimpleHTTPRequestHandler yields 404.
            return str(WEB_ROOT / "__forbidden_path_traversal__")
        return str(resolved)

    def guess_type(self, path: str) -> str:
        ext = Path(path).suffix.lower()
        return MIME_TYPES.get(ext, super().guess_type(path))

    def end_headers(self) -> None:
        parsed = urllib.parse.urlsplit(self.path)
        req_path = parsed.path or "/"
        if req_path == "/":
            ext = ".html"
        elif req_path == "/api/replays":
            ext = ".json"
        else:
            ext = Path(req_path).suffix.lower()

        if req_path == "/api/replays" or ext in NO_CACHE_EXTS:
            self.send_header("Cache-Control", "no-cache, no-store, must-revalidate")
            self.send_header("Pragma", "no-cache")
            self.send_header("Expires", "0")
        elif ext in STATIC_CACHE_EXTS:
            self.send_header("Cache-Control", "public, max-age=86400")
        else:
            self.send_header("Cache-Control", "no-cache")

        self.send_header("X-Content-Type-Options", "nosniff")
        super().end_headers()

    def send_head(self):
        parsed = urllib.parse.urlsplit(self.path)
        req_path = parsed.path or "/"

        if req_path == "/api/replays":
            payload = json.dumps(list_sample_replays(), ensure_ascii=False).encode("utf-8")
            self.send_response(HTTPStatus.OK)
            self.send_header("Content-Type", "application/json; charset=utf-8")
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            return io.BytesIO(payload)

        if req_path == "/sample_replays" or req_path.startswith("/sample_replays/"):
            status, resolved = _resolve_sample_replay_file(req_path)
            if status != HTTPStatus.OK or resolved is None:
                msg = "Forbidden replay path" if status == HTTPStatus.FORBIDDEN else "Replay not found"
                self.send_error(status, msg)
                return None
            try:
                f = open(resolved, "rb")
            except OSError:
                self.send_error(HTTPStatus.NOT_FOUND, "Replay not found")
                return None
            try:
                fs = os.fstat(f.fileno())
                self.send_response(HTTPStatus.OK)
                self.send_header("Content-Type", "application/octet-stream")
                self.send_header("Content-Length", str(fs.st_size))
                self.send_header("Last-Modified", self.date_time_string(fs.st_mtime))
                self.end_headers()
                return f
            except Exception:
                f.close()
                raise

        path = self.translate_path(self.path)
        if os.path.isdir(path):
            index = os.path.join(path, "index.html")
            if os.path.isfile(index):
                path = index
            else:
                self.send_error(HTTPStatus.FORBIDDEN, "Directory listing disabled")
                return None
        if not os.path.isfile(path):
            self.send_error(HTTPStatus.NOT_FOUND, "File not found")
            return None
        ctype = self.guess_type(path)
        try:
            f = open(path, "rb")
        except OSError:
            self.send_error(HTTPStatus.NOT_FOUND, "File not found")
            return None
        try:
            fs = os.fstat(f.fileno())
            self.send_response(HTTPStatus.OK)
            self.send_header("Content-type", ctype)
            self.send_header("Content-Length", str(fs.st_size))
            self.send_header("Last-Modified", self.date_time_string(fs.st_mtime))
            self.end_headers()
            return f
        except Exception:
            f.close()
            raise

    def handle(self) -> None:
        try:
            super().handle()
        except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
            pass

    def log_message(self, format: str, *args) -> None:
        # Keep console clean while logging non-200 or top-level requests.
        if args and len(args) >= 2 and str(args[1]) not in ("200", "304"):
            super().log_message(format, *args)


class ReusableThreadingHTTPServer(ThreadingHTTPServer):
    allow_reuse_address = True
    daemon_threads = True


def _lan_ip() -> str:
    try:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
            s.connect(("8.8.8.8", 80))
            return s.getsockname()[0]
    except OSError:
        return "127.0.0.1"


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Pure 4399 TankTrouble Web & Mobile Client Server"
    )
    parser.add_argument("--host", default="0.0.0.0", help="Bind host (default: 0.0.0.0)")
    parser.add_argument("--port", type=int, default=8080, help="Bind port (default: 8080)")
    args = parser.parse_args()

    print(f"[4399 Web] Web root   : {WEB_ROOT}")
    print(f"[4399 Web] Skins mount: /assets/skins  -> {SKINS_ROOT} (exists={SKINS_ROOT.is_dir()})")
    print(f"[4399 Web] Sound mount: /assets/sounds -> {SOUNDS_ROOT} (exists={SOUNDS_ROOT.is_dir()})")
    print(f"[4399 Web] Replays API: /api/replays   -> {SAMPLE_REPLAYS_ROOT} (exists={SAMPLE_REPLAYS_ROOT.is_dir()})")
    wasm_path = WEB_ROOT / "tank_wasm.wasm"
    if not wasm_path.is_file():
        print(f"[4399 Web] WARNING: {wasm_path} not found yet. Run tools/build_wasm.cmd first.")

    server = ReusableThreadingHTTPServer((args.host, args.port), Tank4399Handler)
    lan = _lan_ip()
    print(f"[4399 Web] Local URL  : http://127.0.0.1:{args.port}/")
    if args.host in ("0.0.0.0", "::"):
        print(f"[4399 Web] LAN/Mobile : http://{lan}:{args.port}/")
    print("[4399 Web] Press Ctrl+C to stop.")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print("\n[4399 Web] Shutting down.")
    finally:
        server.server_close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
