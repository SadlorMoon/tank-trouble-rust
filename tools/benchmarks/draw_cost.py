"""Offline draw cost of a busy 8-player game in the side-card layout.

Builds (release) and runs the `draw_cost` example (tank_client) once per portrait setting and times each run
from here, so the Rust code needs no clock. The example's painter draws nothing: the
numbers are what the browser's Canvas 2D would be asked to do per frame, plus the
client core's own CPU time on this machine. Browser drawing time itself needs a real
device.

    python3 tools/benchmarks/draw_cost.py [--frames 1500] [--width 1920 --height 1080] [--repick-every 0]

`held_at_end` says what is still kept after the run: textures in the painter and pixel
bytes in the client. With `--repick-every N` every seat gets a new picture each N frames,
so a texture count that keeps growing would show a leak.
"""
import argparse
import json
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from _common import target_dirs  # noqa: E402

EXE_NAME = "draw_cost.exe" if sys.platform == "win32" else "draw_cost"


def find_exe(root=ROOT):
    """The example as built: CARGO_TARGET_DIR first, then the repo's target."""
    candidates = [base / "release" / "examples" / EXE_NAME for base in target_dirs(root)]
    return next((c for c in candidates if c.is_file()), candidates[0])


def run(exe, frames, width, height, portraits, repeats, repick_every=0):
    best = None
    report = None
    for _ in range(repeats):
        start = time.perf_counter()
        out = subprocess.run(
            [str(exe), "--frames", str(frames), "--width", str(width), "--height", str(height), "--portraits", portraits,
             "--repick-every", str(repick_every)],
            check=True, capture_output=True, text=True,
        ).stdout
        took = time.perf_counter() - start
        best = took if best is None else min(best, took)
        report = json.loads(out)
    report["core_ms_per_frame"] = round(best * 1000.0 / frames, 3)
    return report


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--frames", type=int, default=1500)
    ap.add_argument("--width", type=int, default=1920)
    ap.add_argument("--height", type=int, default=1080)
    ap.add_argument("--repeats", type=int, default=3, help="best of N runs for the time")
    ap.add_argument("--repick-every", type=int, default=0, help="new pictures for every seat each N frames")
    ap.add_argument("--no-build", action="store_true", help="use the example binary as it is")
    args = ap.parse_args(argv)
    if not args.no_build:
        # Always rebuild, so the numbers never come from an older binary.
        subprocess.run(["cargo", "build", "-q", "--release", "-p", "tank_client", "--example", "draw_cost"], cwd=ROOT, check=True)
    exe = find_exe()
    if not exe.exists():
        print(f"missing {exe}; build it with: cargo build --release -p tank_client --example draw_cost", file=sys.stderr)
        return 2
    rows = [run(exe, args.frames, args.width, args.height, p, args.repeats, args.repick_every) for p in ("none", "still", "animated")]
    print(json.dumps(rows, ensure_ascii=False, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
