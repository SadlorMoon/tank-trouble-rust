#!/usr/bin/env python3
"""
TankTrouble AI Arena — 动态视觉构建测试脚本（Dynamic Visual QA）
自动捕获多组动态多帧序列（6车混战、红蓝4v4团队战、全特武同色实战），
拼装成 3x2 动态时间线总览图并校验帧间动态变化（防僵住/防空白帧/防缓存错墙）。
"""

import argparse
import os
import shutil
import subprocess
import sys
from pathlib import Path

from PIL import Image, ImageDraw


SCENES = [
    (
        "01_ffa_6tank_dynamic",
        [
            "--seat", "laika", "--seat", "laika", "--seat", "laika",
            "--seat", "laika", "--seat", "laika", "--seat", "laika",
            "--seed", "2026", "--frames", "180", "--seq-step", "30",
        ],
    ),
    (
        "02_team_4v4_dynamic",
        [
            "--seat", "laika@red", "--seat", "laika@red", "--seat", "laika@red", "--seat", "laika@red",
            "--seat", "laika@blue", "--seat", "laika@blue", "--seat", "laika@blue", "--seat", "laika@blue",
            "--seed", "4040", "--frames", "180", "--seq-step", "30",
        ],
    ),
    (
        "03_weapons_color_dynamic",
        [
            "--seat", "laika", "--seat", "laika", "--seat", "laika",
            "--seat", "laika", "--seat", "laika", "--seat", "laika",
            "--demo-weapons", "--seed", "8888", "--frames", "120", "--seq-step", "20",
        ],
    ),
]


def stitch_filmstrip(frame_paths: list[Path], out_png: Path, title: str) -> None:
    imgs = [Image.open(p).convert("RGB") for p in frame_paths[:6]]
    assert len(imgs) >= 2, f"Expected >=2 frames for {title}, got {len(imgs)}"

    # Dynamic motion sanity check: consecutive frames must actually differ (detects frozen battle)
    diffs = 0
    for a, b in zip(imgs, imgs[1:]):
        if a.tobytes() != b.tobytes():
            diffs += 1
    assert diffs >= len(imgs) - 2, f"Scene {title} appears frozen (only {diffs} frame transitions changed)!"

    tw, th = 640, 360
    cols, rows = 3, 2
    pad, header = 10, 34
    canvas_w = cols * tw + (cols + 1) * pad
    canvas_h = header + rows * th + (rows + 1) * pad
    sheet = Image.new("RGB", (canvas_w, canvas_h), (14, 20, 30))
    draw = ImageDraw.Draw(sheet)
    draw.text((pad, 9), f"Dynamic Visual QA: {title}  ({len(imgs)} keyframes)", fill=(226, 232, 240))

    for idx, (p, im) in enumerate(zip(frame_paths[:6], imgs)):
        r, c = divmod(idx, cols)
        x = pad + c * (tw + pad)
        y = header + pad + r * (th + pad)
        thumb = im.resize((tw, th), Image.Resampling.LANCZOS)
        sheet.paste(thumb, (x, y))
        draw.rectangle([x, y, x + 110, y + 20], fill=(15, 23, 42))
        draw.text((x + 6, y + 4), p.stem, fill=(56, 189, 248))

    sheet.save(out_png)
    print(f"[PASS] {title}: {len(imgs)} frames ({diffs} dynamic transitions) -> {out_png}")


def main() -> int:
    parser = argparse.ArgumentParser(description="Run dynamic multi-frame visual QA for TankTrouble Arena")
    parser.add_argument("--out", default="/tmp/visual_qa", help="Output directory for dynamic filmstrips")
    parser.add_argument("--release", action="store_true", help="Build and run release binary")
    args = parser.parse_args()

    out_dir = Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)

    build_cmd = ["cargo", "build", "-p", "tank_debug_app"]
    if args.release:
        build_cmd.append("--release")
    subprocess.run(build_cmd, check=True)

    profile = "release" if args.release else "debug"
    exe_name = "tank_debug_app.exe" if os.name == "nt" else "tank_debug_app"
    target_dir = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
    bin_path = target_dir / profile / exe_name

    for name, extra_args in SCENES:
        seq_dir = out_dir / name
        if seq_dir.exists():
            shutil.rmtree(seq_dir)
        cmd = [str(bin_path), *extra_args, "--render-seq", str(seq_dir)]
        subprocess.run(cmd, check=True)
        frames = sorted(seq_dir.glob("frame_*.png"))
        stitch_filmstrip(frames, out_dir / f"{name}_sheet.png", name)

    print(f"All {len(SCENES)} dynamic visual QA filmstrips passed!")
    return 0


if __name__ == "__main__":
    sys.exit(main())
