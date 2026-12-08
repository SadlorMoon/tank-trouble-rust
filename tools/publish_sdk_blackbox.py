#!/usr/bin/env python3
"""Assemble a clean, zero-source-leakage Black-Box Bot SDK directory for the
orphan `sdk-blackbox` branch (for external players and independent AI agents).

Contents exported:
  - README.md
  - .gitignore
  - bin/tank_arena.exe         (black-box 25Hz engine + 5 built-in opponents: laika/master/sniper/rusher/trapper)
  - bin/tank_viewer.exe        (optional GUI .ttrep replay viewer)
  - docs/BOT_SDK_4399.md       (pure black-box Protocol v1 + 4399 physics manual)
  - templates/python/starter_bot.py
  - templates/rust/{Cargo.toml, src/protocol.rs, src/main.rs}  (100% standalone crate)
  - templates/cpp/starter_bot.cpp
  - tools/{eval_gauntlet.py, weapon_drills.py, eval_4399_bot.py, cricket_tournament.py}
"""

from __future__ import annotations

import argparse
import shutil
import sys
from pathlib import Path


SDK_README = """# Tank Trouble (Pure-4399 v4.0) — Black-Box Bot SDK

欢迎来到 **Tank Trouble（坦克动荡 · 纯正 4399 v4.0）官方黑盒 Bot 开发与训练环境**。

本分支仅提供**黑盒无头对战引擎、5 大内置黑盒对手、三语起步模板与自动化评测工具**，任何语言（Rust / C++ / Go / Python / RL 等）只要能读写标准输入/输出（UTF-8 JSON-Lines）即可接入对战。

---

## 目录一览

```text
.
├── bin/
│   ├── tank_arena.exe          # 25Hz 黑盒无头竞技场（内置 5 大黑盒对手）
│   └── tank_viewer.exe         # .ttrep 录像可视化播放器（--replay <path>）
├── docs/
│   └── BOT_SDK_4399.md         # 完整 Protocol v1 协议字典与 4399 物理手册
├── templates/
│   ├── rust/                   # 独立 Rust 模板工程（< 0.1 ms/tick，最高性能推荐）
│   ├── python/starter_bot.py   # 零依赖 Python 3 起步模板
│   └── cpp/starter_bot.cpp     # 零依赖 C++17 起步模板
└── tools/
    ├── eval_gauntlet.py        # 5 大对手多核并行镜像考场 + 死因剖析 + 最惨败局导出
    ├── weapon_drills.py        # 10 种原版武器/装备专项体检
    ├── eval_4399_bot.py        # 单对手镜像批量评测
    └── cricket_tournament.py   # 多 Bot 循环赛与混战锦标赛
```

---

## 内置 5 大黑盒对手（直接作为 `--bot` 参数使用）

| 参数名 | 对手风格 | 说明 |
| :--- | :--- | :--- |
| `laika` | 原版 4399 AI | 经典原生闪电反应与寻路 AI |
| `master` | 全武器大师（S 级） | 10 武器全精通，控距与保盾博弈全面 |
| `sniper` | 折射狙击手 | 擅长墙面二次反弹与远程几何狙击 |
| `rusher` | 狂暴突击手 | 高压贴脸逼近与近战爆发压制 |
| `trapper` | 诡雷控场师 | 擅长路口布雷、诱杀与卡位拉扯 |
| `dummy` | 静止靶机 | 调试开火与武器机制专用 |

---

## 30 秒快速开始

### 1. 直接让模板 Bot 与内置对手开打
```bash
# 查看完整引擎 CLI 参数（支持 2~16 人混战、2v2、--teams 任意编队、--brawl-shield 护盾乱斗、--maze、--replay 等）
./bin/tank_arena.exe --help

# Python 模板 vs Laika（5 局）
./bin/tank_arena.exe --bot "cmd:python templates/python/starter_bot.py" --bot laika --rounds 5

# 4 人自由混战示例（自定义 Bot vs Master + Sniper + Rusher）
./bin/tank_arena.exe \\
  --bot "cmd:python templates/python/starter_bot.py" \\
  --bot master --bot sniper --bot rusher \\
  --spread-spawns --maze 10x7 --rounds 3 --replay logs/ffa.ttrep

# 2v2 团队战示例（0&1 红队 vs 2&3 蓝队）
./bin/tank_arena.exe \\
  --bot "cmd:python templates/python/starter_bot.py" --bot laika \\
  --bot master --bot sniper \\
  --team-2v2 --spread-spawns --maze 10x7 --rounds 3

# 任意自定义多人编队示例（支持 1v2 / 1v3 / 2v3 / 2v2v2 / 4v4 等，每槽指定队伍号！）
./bin/tank_arena.exe \\
  --bot "cmd:python templates/python/starter_bot.py" --bot master --bot sniper \\
  --teams 0,1,1 --spread-spawns --maze 10x7 --rounds 3
```

### 2. 编译高性能独立 Rust Bot（`< 0.1 ms/tick`）
```bash
cd templates/rust
cargo build --release
cd ../..
./bin/tank_arena.exe --bot "cmd:templates/rust/target/release/my_4399_bot.exe" --bot master --rounds 5
```

### 3. 运行 10 项武器体检 & 5 大对手并行考场
```bash
# 10 种武器专项体检
python tools/weapon_drills.py --bot "python templates/python/starter_bot.py"

# 并行挑战全部 5 大内置黑盒对手（自动换边镜像 + 死因剖析 + 导出最惨败局回放）
python tools/eval_gauntlet.py --bot "python templates/python/starter_bot.py" --seeds 6 --workers 4 --json-out logs/gauntlet.json --save-worst-replay logs/worst.ttrep

# 护盾道具乱斗考场（全向 2 次护盾）
python tools/eval_gauntlet.py --bot "python templates/python/starter_bot.py" --seeds 6 --brawl-shield

# 用可视化播放器回放任意 .ttrep 录像
./bin/tank_viewer.exe --replay logs/worst.ttrep
```

详细通信协议、坐标系、上升沿开火铁律与 10 武器参数请阅读：`docs/BOT_SDK_4399.md`。
"""

SDK_GITIGNORE = """target/
**/target/
logs/
__pycache__/
*.pyc
*.ttrep
"""

RUST_CARGO_TOML = """[package]
name = "my_4399_bot"
version = "0.1.0"
edition = "2021"

[dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
"""

RUST_PROTOCOL_RS = """//! Pure-4399 v4.0 Bot SDK Protocol v1 standalone Rust types (zero engine dependencies).

use serde::{Deserialize, Serialize};

pub type TankId = usize;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MazeObs {
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub wall_thickness: f64,
    pub walls: Vec<[f64; 4]>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GatlingObs {
    pub active: bool,
    pub spinning: bool,
    pub warmup_left: u32,
    pub shots_left: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum TankEquipmentObs {
    #[serde(rename = "shield")]
    Shield {
        radius: f64,
        age: u32,
        impacts: usize,
        #[serde(default)]
        impacts_left: usize,
    },
    #[serde(rename = "el_toro")]
    ElToro {
        phase: String,
        ticks: u32,
        #[serde(default)]
        impacts_left: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum WorldEquipmentObs {
    #[serde(rename = "shield")]
    Shield {
        owner: TankId,
        x: f64,
        y: f64,
        radius: f64,
        age: u32,
        impacts: usize,
        #[serde(default)]
        impacts_left: usize,
    },
    #[serde(rename = "el_toro")]
    ElToro {
        owner: TankId,
        phase: String,
        ticks: u32,
        #[serde(default)]
        impacts_left: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MyFragObs {
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub can_detonate: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MyRcMissileObs {
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    pub vx: f64,
    pub vy: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MyDeathRayObs {
    pub phase: String,
    pub tick: u32,
    pub origin: [f64; 2],
    pub angle: f64,
    pub end: [f64; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MeObs {
    pub id: TankId,
    #[serde(default)]
    pub team: Option<u8>,
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    pub alive: bool,
    pub score: u64,
    pub weapon: String,
    pub mines_left: u32,
    pub live_bullets: usize,
    pub max_bullets: usize,
    pub control_locked: bool,
    pub tank_scale: f64,
    pub gatling: GatlingObs,
    pub equipment: Option<TankEquipmentObs>,
    pub my_frag: Option<MyFragObs>,
    pub my_rc_missile: Option<MyRcMissileObs>,
    pub my_aimer: Option<Vec<[f64; 2]>>,
    pub my_death_ray: Option<MyDeathRayObs>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TankObs {
    pub id: TankId,
    #[serde(default)]
    pub team: Option<u8>,
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    pub alive: bool,
    pub score: u64,
    pub weapon: String,
    pub mines_left: u32,
    pub live_bullets: usize,
    pub control_locked: bool,
    pub equipment: Option<TankEquipmentObs>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BulletObs {
    pub owner: TankId,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectileObs {
    pub kind: String,
    pub owner: TankId,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub angle: f64,
    pub locked: bool,
    pub target: Option<TankId>,
    pub armed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CrateObs {
    pub x: f64,
    pub y: f64,
    pub weapon: Option<String>,
    pub equip: Option<String>,
    pub landed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathObs {
    pub owner: TankId,
    pub points: Vec<[f64; 2]>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeathRayObs {
    pub owner: TankId,
    pub phase: String,
    pub tick: u32,
    pub origin: [f64; 2],
    pub angle: f64,
    pub end: [f64; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MineObs {
    pub owner: TankId,
    pub x: f64,
    pub y: f64,
    pub opacity: f64,
    pub armed: bool,
    pub countdown: bool,
    pub trigger_radius: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TickObservation {
    pub protocol: u32,
    #[serde(rename = "type")]
    pub msg_type: String,
    pub tick: u64,
    pub round: u64,
    pub phase: String,
    pub my_id: TankId,
    #[serde(default)]
    pub brawl_shield: bool,
    #[serde(default)]
    pub team_2v2: bool,
    pub maze: MazeObs,
    pub me: MeObs,
    pub tanks: Vec<TankObs>,
    pub bullets: Vec<BulletObs>,
    pub projectiles: Vec<ProjectileObs>,
    pub crates: Vec<CrateObs>,
    pub aimers: Vec<PathObs>,
    pub lasers: Vec<PathObs>,
    pub death_rays: Vec<DeathRayObs>,
    pub mines: Vec<MineObs>,
    pub equipment: Vec<WorldEquipmentObs>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotAction {
    #[serde(default)]
    pub forward: bool,
    #[serde(default)]
    pub backward: bool,
    #[serde(default)]
    pub left: bool,
    #[serde(default)]
    pub right: bool,
    #[serde(default)]
    pub fire: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought: Option<String>,
}
"""

CPP_STARTER = """// Minimal zero-dependency C++17 JSON-Lines Bot Starter for Tank Trouble Pure-4399 SDK v1.
// Compile: g++ -O3 -std=c++17 templates/cpp/starter_bot.cpp -o my_cpp_bot.exe
// Run    : ./bin/tank_arena.exe --bot "cmd:./my_cpp_bot.exe" --bot laika --rounds 5

#include <iostream>
#include <string>

int main() {
    std::ios::sync_with_stdio(false);
    std::cin.tie(nullptr);

    std::string line;
    bool prev_fire = false;
    int tick_count = 0;

    while (std::getline(std::cin, line)) {
        if (line.empty()) continue;
        if (line.find("\\"type\\":\\"end\\"") != std::string::npos ||
            line.find("\\"type\\": \\"end\\"") != std::string::npos) {
            break;
        }
        // Replace with your JSON parser (e.g. nlohmann/json or simdjson) + AI logic!
        bool fire = (!prev_fire) && (tick_count % 25 == 0);
        prev_fire = fire;
        tick_count++;

        std::cout << "{\\"forward\\":true,\\"backward\\":false,\\"left\\":false,\\"right\\":true,"
                  << "\\"fire\\":" << (fire ? "true" : "false")
                  << ",\\"thought\\":\\"C++ starter\\"}\\n"
                  << std::flush;
    }
    return 0;
}
"""


def sanitize_blackbox_doc(raw_md: str) -> str:
    """Remove any references to internal engine crates or source bot scripts."""
    replacements = [
        ("tank-trouble-rust/", "sdk-blackbox/"),
        ("（`tank_core`）", "（黑盒无头引擎 `bin/tank_arena.exe`）"),
        ("（`crates/tank_core`）", "（黑盒无头引擎）"),
        ("`tank_core`", "`tank_arena`"),
        ("`crates/tank_arena/examples/starter_rust_bot.rs`", "`templates/rust/`"),
        ("crates/tank_arena/examples/starter_rust_bot.rs", "templates/rust/src/main.rs"),
        ("`starter_4399_bot.py`", "`templates/python/starter_bot.py`"),
        ("bots/starter_4399_bot.py", "templates/python/starter_bot.py"),
        ("`master_4399_bot.py`", "`master`（内置黑盒 S 级对手）"),
        ('"cmd:python bots/master_4399_bot.py"', "master"),
        ('"cmd:python bots/sniper_4399_bot.py"', "sniper"),
        ('"cmd:python bots/rusher_4399_bot.py"', "rusher"),
        ('"cmd:python bots/trapper_4399_bot.py"', "trapper"),
        ('"python bots/master_4399_bot.py"', "master"),
        ("target/release/tank_arena", "bin/tank_arena.exe"),
        ("target/release/examples/starter_rust_bot.exe", "templates/rust/target/release/my_4399_bot.exe"),
        ("cargo build --release -p tank_arena --example starter_rust_bot", "cd templates/rust && cargo build --release && cd ../.."),
        ("还能直接依赖 `tank_core` 零误差复刻物理模拟，", "在 40 ms 帧预算内"),
        ("直接调用 `tank_core::Battle` 并行采样（10 万+ TPS）", "多进程并行调用 `bin/tank_arena.exe` 采样"),
        ("python bots/my_bot.py", "python templates/python/starter_bot.py"),
    ]
    out = raw_md
    for old, new in replacements:
        out = out.replace(old, new)
    return out


def make_standalone_rust_main(example_src: str) -> str:
    src = example_src.replace(
        "use tank_arena::{BotAction, MazeObs, TankObs, TickObservation};",
        "mod protocol;\n\nuse protocol::{BotAction, MazeObs, TankObs, TickObservation};",
    )
    src = src.replace(
        "cargo build --release -p tank_arena --example starter_rust_bot",
        "cd templates/rust && cargo build --release",
    )
    src = src.replace(
        "./target/release/tank_arena --bot \"cmd:target/release/examples/starter_rust_bot\" --bot laika --rounds 5",
        "./bin/tank_arena.exe --bot \"cmd:templates/rust/target/release/my_4399_bot.exe\" --bot laika --rounds 5",
    )
    src = src.replace(
        "python tools/eval_gauntlet.py --bot \"cmd:target/release/examples/starter_rust_bot.exe\" --seeds 4",
        "python tools/eval_gauntlet.py --bot \"templates/rust/target/release/my_4399_bot.exe\" --seeds 4",
    )
    return src


def audit_no_source_leakage(out_dir: Path) -> None:
    forbidden_paths = [
        out_dir / "crates",
        out_dir / "bots",
        out_dir / "web",
        out_dir / "docs" / "CONVERSATION_PURE_4399.md",
        out_dir / "docs" / "raw_transcript",
    ]
    for p in forbidden_paths:
        if p.exists():
            raise RuntimeError(f"LEAKAGE AUDIT FAILED: forbidden path present: {p}")

    forbidden_tokens = [
        "master_4399_bot.py",
        "sniper_4399_bot.py",
        "rusher_4399_bot.py",
        "trapper_4399_bot.py",
        "crates/tank_core",
        "crates/tank_ai",
        "crates/tank_server",
        "BEGIN OPENSSH " + "PRIVATE KEY",
    ]
    for f in out_dir.rglob("*"):
        if not f.is_file() or f.suffix.lower() in (".exe", ".bin", ".png", ".ttrep"):
            continue
        txt = f.read_text(encoding="utf-8", errors="ignore")
        for tok in forbidden_tokens:
            if tok in txt:
                raise RuntimeError(f"LEAKAGE AUDIT FAILED: token `{tok}` found in {f.relative_to(out_dir)}")


def main() -> int:
    parser = argparse.ArgumentParser(description="Build black-box SDK directory for sdk-blackbox branch")
    parser.add_argument("--out", required=True, help="Target output directory (must be clean or will be populated)")
    args = parser.parse_args()

    root = Path(__file__).resolve().parent.parent
    out = Path(args.out).resolve()
    out.mkdir(parents=True, exist_ok=True)

    arena_exe = root / "target" / "release" / "tank_arena.exe"
    viewer_exe = root / "target" / "release" / "tank_desktop.exe"
    if not arena_exe.is_file():
        print(f"error: missing {arena_exe} — build tank_arena release first", file=sys.stderr)
        return 1

    # 1. Binaries
    (out / "bin").mkdir(parents=True, exist_ok=True)
    shutil.copy2(arena_exe, out / "bin" / "tank_arena.exe")
    if viewer_exe.is_file():
        shutil.copy2(viewer_exe, out / "bin" / "tank_viewer.exe")

    # 2. Docs & README
    (out / "README.md").write_text(SDK_README.strip() + "\n", encoding="utf-8")
    (out / ".gitignore").write_text(SDK_GITIGNORE, encoding="utf-8")
    (out / "docs").mkdir(parents=True, exist_ok=True)
    raw_doc = (root / "docs" / "BOT_SDK_4399_指南.md").read_text(encoding="utf-8")
    (out / "docs" / "BOT_SDK_4399.md").write_text(sanitize_blackbox_doc(raw_doc), encoding="utf-8")

    # 3. Standalone templates (Python, Rust, C++)
    (out / "templates" / "python").mkdir(parents=True, exist_ok=True)
    shutil.copy2(root / "bots" / "starter_4399_bot.py", out / "templates" / "python" / "starter_bot.py")

    (out / "templates" / "rust" / "src").mkdir(parents=True, exist_ok=True)
    (out / "templates" / "rust" / "Cargo.toml").write_text(RUST_CARGO_TOML, encoding="utf-8")
    (out / "templates" / "rust" / "src" / "protocol.rs").write_text(RUST_PROTOCOL_RS, encoding="utf-8")
    rust_example = (root / "crates" / "tank_arena" / "examples" / "starter_rust_bot.rs").read_text(encoding="utf-8")
    (out / "templates" / "rust" / "src" / "main.rs").write_text(make_standalone_rust_main(rust_example), encoding="utf-8")

    (out / "templates" / "cpp").mkdir(parents=True, exist_ok=True)
    (out / "templates" / "cpp" / "starter_bot.cpp").write_text(CPP_STARTER, encoding="utf-8")

    # 4. Evaluation tools (all auto-detect bin/tank_arena.exe & built-in bots; sanitize help strings)
    (out / "tools").mkdir(parents=True, exist_ok=True)
    for tool_name in ("_common.py", "eval_gauntlet.py", "weapon_drills.py", "eval_4399_bot.py", "cricket_tournament.py"):
        raw_tool = (root / "tools" / "benchmarks" / tool_name).read_text(encoding="utf-8")
        cleaned_tool = sanitize_blackbox_doc(raw_tool)
        (out / "tools" / tool_name).write_text(cleaned_tool, encoding="utf-8")

    # 5. Mandatory zero-leakage verification
    audit_no_source_leakage(out)
    print(f"Black-box SDK assembled & leakage-audited cleanly at: {out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
