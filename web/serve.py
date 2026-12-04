#!/usr/bin/env python3
"""Zero-dependency static HTTP server for TankTrouble Rust WebAssembly client.

Serves `web/` with proper `application/wasm` MIME type and cross-origin headers.

Usage:
    python web/serve.py --port 8080
"""

from __future__ import annotations

import argparse
import functools
import http.server
import mimetypes
import socketserver
from pathlib import Path


class WasmHTTPRequestHandler(http.server.SimpleHTTPRequestHandler):
    extensions_map = {
        **http.server.SimpleHTTPRequestHandler.extensions_map,
        ".wasm": "application/wasm",
        ".js": "application/javascript; charset=utf-8",
        ".css": "text/css; charset=utf-8",
        ".html": "text/html; charset=utf-8",
        ".json": "application/json; charset=utf-8",
        ".svg": "image/svg+xml",
        ".ttrep": "text/plain; charset=utf-8",
    }

    def end_headers(self) -> None:
        self.send_header("Cross-Origin-Opener-Policy", "same-origin")
        self.send_header("Cross-Origin-Embedder-Policy", "require-corp")
        self.send_header("Cross-Origin-Resource-Policy", "cross-origin")
        self.send_header("Cache-Control", "no-cache")
        super().end_headers()


class ReusableTCPServer(socketserver.ThreadingTCPServer):
    allow_reuse_address = True


def main() -> None:
    parser = argparse.ArgumentParser(
        description="Serve TankTrouble Rust WASM web client with application/wasm MIME type."
    )
    parser.add_argument("--host", default="127.0.0.1", help="Bind address (default: 127.0.0.1)")
    parser.add_argument("--port", type=int, default=8080, help="Port number (default: 8080)")
    parser.add_argument(
        "--dir",
        default=str(Path(__file__).resolve().parent),
        help="Static root directory (default: web/)",
    )
    args = parser.parse_args()

    mimetypes.add_type("application/wasm", ".wasm")
    root = Path(args.dir).resolve()
    handler = functools.partial(WasmHTTPRequestHandler, directory=str(root))

    with ReusableTCPServer((args.host, args.port), handler) as httpd:
        print(f"TankTrouble WASM Web Client serving {root}")
        print(f"Open: http://{args.host}:{args.port}/")
        try:
            httpd.serve_forever()
        except KeyboardInterrupt:
            print("\nShutting down.")


if __name__ == "__main__":
    main()
