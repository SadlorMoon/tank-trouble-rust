#!/usr/bin/env python3
"""
TankTrouble AI Arena — 纯黑盒 Bot SDK 打包脚本 (package_bot_sdk.py)

将编译好的无头竞技场二进制、黑盒开发指南、批量评测脚本和最小零策略通信模板
导出到一个完全不含 Rust 引擎源码的独立目录（默认 dist_bot_sdk/），
可直接交给任意外部 AI（Claude / Gemini / Codex 等）或人类开发者编写并自我迭代 Bot。
"""

from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import sys
from pathlib import Path


BOT_TEMPLATE = '''#!/usr/bin/env python3
"""
TankTrouble AI Arena — 最小黑盒通信空壳模板（不含任何战斗策略）
通过 stdin/stdout JSON-Line 与 tank_arena 通信，每收到一条 tick 立即回传动作并 flush。
"""

import json
import sys


def main() -> None:
    maze = None
    my_slot = 0
    delay_ticks = 0
    timeout_ms = 25

    for raw in sys.stdin:
        line = raw.strip()
        if not line:
            continue
        try:
            msg = json.loads(line)
        except json.JSONDecodeError:
            continue

        msg_type = msg.get("type")
        if msg_type == "round_start":
            my_slot = msg.get("slot", 0)
            maze = msg.get("maze")
            delay_ticks = msg.get("delay_ticks", 0)
            timeout_ms = msg.get("timeout_ms", 25)
            continue

        if msg_type == "round_end":
            # 回合结束通知（无需回复），可在此结算奖励或清理本回合状态
            continue

        if msg_type == "tick":
            tick = msg.get("tick", 0)
            # TODO: 在此处实现你的决策逻辑（结合 maze、delay_ticks、timeout_ms 与 msg 里的战场状态）
            # 紧凑动作写法：f=forward, b=backward, l=left, r=right, s=fire；务必回传 tick 防联机/超时串帧
            action = {"tick": tick, "f": 0, "b": 0, "l": 0, "r": 0, "s": 0}
            sys.stdout.write(json.dumps(action, separators=(",", ":")) + "\\n")
            sys.stdout.flush()


if __name__ == "__main__":
    main()
'''


README_BLACKBOX = """# TankTrouble AI Arena — 黑盒 Bot 开发沙盒包

本目录仅包含编译后的竞技场二进制与黑盒接口文档，不含任何引擎源码。

## 目录结构
- `bin/tank_arena(.exe)`：高速无头竞技场评测器
- `bin/tank_debug_app(.exe)`：120Hz 可视化观战与回放器（若打包时已编译）
- `docs/BOT_SDK_黑盒开发指南.md`：完整黑盒物理常数、协议 Schema 与自博弈说明
- `bot_template.py`：零策略最小通信模板（复制后修改即可开写）
- `verify_bot.py`：2 秒协议合规与联机实时延迟体检工具
- `eval_bot.py`：多 Seed 并发评测脚本（自动统计胜率、K/D、自杀率、超时与报错日志）

## 快速开始
1. 先阅读 `docs/BOT_SDK_黑盒开发指南.md`（注意 `aimers`/`lasers`/`death_rays` 的 `points` 为精简后的线段拐点序列，按相邻两点构成线段处理即可）。
2. 复制 `bot_template.py` 为 `my_bot.py` 并实现战斗逻辑，先用 `verify_bot.py` 做 2 秒协议与延迟体检：
   ```bash
   python3 verify_bot.py --bot "python3 my_bot.py"
   ```
3. 运行多 Seed 评测（默认对战内置强力 AI Laika）：
   ```bash
   python3 eval_bot.py --bot "python3 my_bot.py" --mode vs-laika --tanks 4 --rounds 10 --save-replays
   ```
   （Windows 下可将 `python3` 替换为 `python`；也可直接调用 `bin/tank_arena --batch-seeds 101,202,303,404 --jobs 4 --bot "python my_bot.py"` 做原生多线程快速压测）
4. 阅读 `eval_out/eval_report.json` 与 `eval_out/seed_*.telemetry.json`，定位超时、报错、自杀或致死威胁后迭代代码。
5. 进行新旧版本 A/B 回归对比：
   ```bash
   python3 eval_bot.py --mode ab --bot "python3 my_bot_v2.py" --opponent "python3 my_bot_v1.py" --tanks 4 --rounds 15
   ```
"""


def locate_target_dir(repo_root: Path) -> Path:
    env_dir = os.environ.get("CARGO_TARGET_DIR")
    if env_dir:
        return Path(env_dir)
    repo_target = repo_root / "target"
    if repo_target.exists():
        return repo_target
    if os.name == "nt":
        local_app = os.environ.get("LOCALAPPDATA")
        if local_app:
            win_dir = Path(local_app) / "tank-trouble-arena-target"
            if win_dir.exists():
                return win_dir
    return repo_target


def main() -> int:
    parser = argparse.ArgumentParser(description="打包不含引擎源码的 TankTrouble 纯黑盒 Bot SDK 目录")
    parser.add_argument("--out", default="dist_bot_sdk", help="导出目录路径（默认 dist_bot_sdk）")
    parser.add_argument("--build", action="store_true", help="打包前先执行 cargo build --release -p tank_arena")
    parser.add_argument("--with-gui", action="store_true", help="同时打包 tank_debug_app 与 local_assets（用于观战回放）")
    args = parser.parse_args()

    repo_root = Path(__file__).resolve().parent.parent
    if args.build:
        build_pkgs = ["-p", "tank_arena"]
        if args.with_gui:
            build_pkgs.extend(["-p", "tank_debug_app"])
        subprocess.run(["cargo", "build", "--release", *build_pkgs], cwd=repo_root, check=True)

    target_dir = locate_target_dir(repo_root)
    ext = ".exe" if os.name == "nt" else ""
    arena_bin = target_dir / "release" / f"tank_arena{ext}"
    if not arena_bin.exists():
        print(
            f"[ERROR] 未找到 {arena_bin}，请先运行 `cargo build --release -p tank_arena` 或附加 `--build`。",
            file=sys.stderr,
        )
        return 1

    out_dir = Path(args.out)
    if not out_dir.is_absolute():
        out_dir = repo_root / out_dir
    (out_dir / "bin").mkdir(parents=True, exist_ok=True)
    (out_dir / "docs").mkdir(parents=True, exist_ok=True)

    shutil.copy2(arena_bin, out_dir / "bin" / arena_bin.name)

    if args.with_gui:
        gui_bin = target_dir / "release" / f"tank_debug_app{ext}"
        if gui_bin.exists():
            shutil.copy2(gui_bin, out_dir / "bin" / gui_bin.name)
        assets_src = repo_root / "local_assets"
        if assets_src.exists():
            assets_dst = out_dir / "local_assets"
            if assets_dst.exists():
                shutil.rmtree(assets_dst)
            shutil.copytree(assets_src, assets_dst)

    shutil.copy2(
        repo_root / "docs" / "BOT_SDK_黑盒开发指南.md",
        out_dir / "docs" / "BOT_SDK_黑盒开发指南.md",
    )
    shutil.copy2(repo_root / "tools" / "eval_bot.py", out_dir / "eval_bot.py")
    shutil.copy2(repo_root / "tools" / "verify_bot.py", out_dir / "verify_bot.py")
    (out_dir / "bot_template.py").write_text(BOT_TEMPLATE, encoding="utf-8")
    (out_dir / "README_BLACKBOX.txt").write_text(README_BLACKBOX, encoding="utf-8")

    print(f"[OK] 纯黑盒 Bot SDK 已导出至: {out_dir}")
    print("包含文件：bin/tank_arena, docs/BOT_SDK_黑盒开发指南.md, verify_bot.py, eval_bot.py, bot_template.py, README_BLACKBOX.txt")
    return 0


if __name__ == "__main__":
    sys.exit(main())
