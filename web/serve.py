#!/usr/bin/env python3
"""Zero-dependency HTTP server for Pure 4399 TankTrouble Web/Mobile Client.

Serves:
  /                     -> <repo_root>/web/
  /assets/skins/<path>  -> <repo_root>/local_assets/skins/4399_original/<path>
  /assets/sounds/<path> -> <repo_root>/local_assets/sounds/4399_original/<path>
"""

import argparse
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
        else:
            ext = Path(req_path).suffix.lower()

        if ext in NO_CACHE_EXTS:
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
