#!/usr/bin/env python3
"""Pack built-in benchmark bots (master/sniper/rusher/trapper) into compact,
comment-stripped, zlib-compressed, XOR-masked `.b64` assets embedded inside `tank_arena.exe`.
"""

from __future__ import annotations

import ast
import base64
import zlib
from pathlib import Path

BOTS = [
    ("master", "bots/master_4399_bot.py", 0x5A),
    ("sniper", "bots/sniper_4399_bot.py", 0xA3),
    ("rusher", "bots/rusher_4399_bot.py", 0x3C),
    ("trapper", "bots/trapper_4399_bot.py", 0xC9),
]


def strip_docstrings_and_comments(src: str) -> str:
    tree = ast.parse(src)
    for node in ast.walk(tree):
        if isinstance(node, (ast.Module, ast.ClassDef, ast.FunctionDef, ast.AsyncFunctionDef)):
            if (
                node.body
                and isinstance(node.body[0], ast.Expr)
                and isinstance(node.body[0].value, ast.Constant)
                and isinstance(node.body[0].value.value, str)
            ):
                node.body.pop(0)
                if not node.body:
                    node.body.append(ast.Pass())
    ast.fix_missing_locations(tree)
    return ast.unparse(tree) + "\n"


def main() -> int:
    root = Path(__file__).resolve().parent.parent
    out_dir = root / "crates" / "tank_arena" / "assets" / "bots"
    out_dir.mkdir(parents=True, exist_ok=True)

    for name, rel_path, key in BOTS:
        src_path = root / rel_path
        raw_src = src_path.read_text(encoding="utf-8")
        cleaned = strip_docstrings_and_comments(raw_src)
        # Sanity check syntax of stripped code
        compile(cleaned, f"<{name}>", "exec")
        compressed = zlib.compress(cleaned.encode("utf-8"), level=9)
        masked = bytes((b ^ ((key + i * 37) & 0xFF)) for i, b in enumerate(compressed))
        b64 = base64.b64encode(masked).decode("ascii")
        out_path = out_dir / f"{name}.b64"
        out_path.write_text(b64, encoding="ascii")
        print(f"Packed {name:<8}: {len(raw_src):>6} B -> {len(compressed):>5} B zlib -> {len(b64):>5} B b64 ({out_path.relative_to(root)})")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
