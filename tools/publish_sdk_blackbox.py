#!/usr/bin/env python3
"""Assemble a clean, zero-source-leakage Black-Box Bot SDK directory for the
orphan `sdk-blackbox` branch (for external players and independent AI agents).
Blind-test releases put two such directories on that one branch, 省钱档/
(--tier saver) and 自由档/ (--tier free); --branch-root writes the short README
and the 看进度.bat (one progress page for every run on the computer) beside them.

Contents exported:
  - README.md + SHA256SUMS (exact package manifest)
  - budget.json                (only with --tier: training package, saver or free)
  - .gitignore
  - bin/tank_arena.exe         (black-box 25Hz engine + built-in Laika benchmark opponent + `connect` online bridge)
  - sdk/sim.wasm               (zero-cheat lookahead physics simulator compiled from tank_core)
  - sdk/sim_client.js          (Node built-in WebAssembly, no npm dependencies)
  - sdk/sim_client.py          (optional Python wasmtime wrapper for sdk/sim.wasm)
  - docs/BOT_SDK_4399.md       (pure black-box Protocol v1 + 4399 physics manual)
  - docs/rules.json            (machine-readable authoritative 4399 physics & weapon rules)
  - templates/node/{starter_bot.js,bot.json}  (zero-dep Node.js starter wired to sdk/sim.wasm)
  - templates/python/{starter_bot.py,bot.json}
  - templates/rust/{Cargo.toml, src/protocol.rs, src/main.rs}  (100% standalone crate)
  - templates/cpp/starter_bot.cpp
  - tools/{_common.py, eval_4399_bot.py, weapon_drills.py, cricket_tournament.py, train_4399.py}
"""

from __future__ import annotations

import argparse
import hashlib
import os
import shutil
import stat
import subprocess
import sys
import tempfile
from pathlib import Path


SDK_README = """# Tank Trouble (Pure-4399 v4.0) — Black-Box Bot SDK

欢迎来到 **Tank Trouble（坦克动荡 · 纯正 4399 v4.0）官方黑盒 Bot 开发与训练环境**。

本分发包仅提供**黑盒无头对战引擎与联机桥接器（`bin/tank_arena.exe`）、零作弊物理推演模拟器（`sdk/sim.wasm`）、机器可读规则表（`docs/rules.json`）、内置原版 Laika 基准对手与四语起步模板**，任何语言（Node.js / Rust / C++ / Go / Python / RL 等）只要能读写标准输入/输出（UTF-8 JSON-Lines）即可接入本地评测或联机房间对战。

- 平台：本包为 **Windows x64**，建议解压到非 `Desktop` 的普通本地目录（如 `C:\\tank-runs\\`）并在包根目录运行，避免受保护目录或部分 CLI 沙箱拦截子进程读取 `budget.json`（`os error 5`）。**强烈建议直接复用 `sdk/sim.wasm` 零作弊物理推演器**：Node.js 原生内置 WebAssembly、零依赖且单拍极快；Python 只需 `python -m pip install wasmtime`（正式复测环境已预装 `wasmtime`）。冻结 Bot 时把 `sim.wasm` 与封装脚本放进同一目录，调用无参 `SimClient()` 即可在独立工作目录下正常加载。
- 25 Hz 表示每步 40 ms；Arena / connect 的外部 Bot 回包标准均为 **25 ms**。超时沿用上一帧五键（开局默认松开），不重发队聊；结果中 `thinking_budget.mode` 为 `standard`、`relaxed` 或 `tightened`。正式盲测不传 `--timeout-ms`。
- `--teams 0,0,1,1`：队伍号按槽位顺序给出，全友伤。每拍 `events` 有 12 种可见事件；可选 `say` 最大 64 字符、间隔至少 5 拍，获准后下一拍仅交给其他队友，`team_msgs` 项为 `{from,tick,text}`。自己的开火锁存可见，对手锁存与撞墙随机侧滑不能由观测唯一恢复；模拟器不预知未来刷箱。字段和其余边界见包内指南。

---

## 给 AI 的快速上手

1. **读权威规则与协议字典**：先读 `docs/rules.json`（或运行 `./bin/tank_arena.exe rules --json`）获取精确物理/武器常数，再读 `docs/BOT_SDK_4399.md` 了解 `TickObservation`（含每帧 12 类 `events` 可见事件流与组队 `team_msgs`）、`BotAction`（5 键输入、回显 `round`/`tick`、可选 `say` 队内传话）与 `sdk/sim.wasm` 推演边界。
2. **选起步模板**：优先推荐 `templates/node/`（零依赖 Node.js，开箱已接入 `sdk/sim.wasm` 并完成启动预热；冻结时把 `sdk/sim.wasm` 与 `sdk/sim_client.js` 一并放进你的 Bot 目录），也提供 `templates/python/starter_bot.py`、`templates/rust/`（独立 Cargo 工程）与 `templates/cpp/starter_bot.cpp`。
评测工具默认不传 `--timeout-ms`，请核对 Arena 返回的 `thinking_budget`。`--json` 只输出统计汇总；含阵亡关键帧的完整数据用 `--telemetry <文件>`。脚本遇席位异常、没有有效样本或未达到评测阈值会返回非零，判定细节见指南。

3. **跑换边与多版本评测**：用 `tools/weapon_drills.py` 验证全武器开关，用 `tools/eval_4399_bot.py` 对战 `laika` 换边批量评测；也可在 `./bin/tank_arena.exe` 中多次传入 `--bot` 让新旧版本同场换种子对打。
用模拟器时，Node.js 直接用内置 WebAssembly（零 npm 依赖，推荐高性能 Bot 优先考虑）；Python 先在同一解释器中运行 `python -m pip install wasmtime`（正式复测环境已预装）。把 `sim.wasm` 与 `sim_client.py`/`sim_client.js` 一并放进 Bot 目录后，无参 `SimClient()` 会自动从同目录加载，不受 `--bot-dir` 独立工作目录影响。

4. **查遥测与回放**：通过 `--telemetry logs/report.json` 与 `--replay logs/match.ttrep` 定位死因与超时；`./bin/tank_arena.exe replay logs/match.ttrep --seat 0 --before-death 50` 把录像逐拍展开成 JSON Lines（每席按键、坦克、队聊、想法、阵亡，加 `--seat` 附该席当时收到的观测）。train_4399.py 每局另存 replay.ttrep。

---

## T23：训练（省钱档 / 自由档）

包根的 `budget.json` 写着这个包是哪一档（没有这个文件就是普通开发包，不记账）。竞技场每开一局都看它，不管局是训练工具开的、你直接调 `tank_arena` 开的，还是你自己的脚本开的：

- **省钱档** `{"tier":"saver","max_minutes":30,"max_parallel":4}`：限时 30 分钟，从第一次用竞技场（开局、报进度或查 budget）算起；到点后竞技场拒绝开新局（退出码 3），已经开始的局会跑完。局数不限，照样记账。最多同时跑 4 局（`train_4399.py` 默认 `--jobs 4`，6～8 人大局自动收敛至 2 并发防挤占），多开的会排队。不准开子代理。若仍有明显弱项（如不同道具或多人队形胜率偏低）且剩余时间充裕（如还剩 10 分钟以上），请继续针对弱项迭代，不要过早冻结交卷。
- **自由档** `{"tier":"free"}`：不限时间、局数和并行，照样记账。

~~~sh
./bin/tank_arena.exe budget                     # 已用多久、还剩多久、跑了多少局
./bin/tank_arena.exe progress 30 "经典稳定了，在调乱斗"   # 报进度：0～100 和一句话
python tools/train_4399.py full --run runs/sample --source templates/python --cmd "python starter_bot.py"
python tools/train_4399.py teams --run runs/sample --version v1 --lineup "me,me,me|laika,laika,laika"
python tools/train_4399.py report --run runs/sample
~~~

- 你报的进度用户那边随时看得到；每报一次、每跑完一局，包根的 `进度记录.md` 都会重写。账本在 `ledger/`，不要改也不要删。
- 一次 full 78 局：经典、乱斗各 14 局，相同道具、不同道具各 18 局（每次都是同一套九种），对冻结旧版 14 局。没有“最多几次完整评测”的限制。训练工具每个任务开跑前会打印还剩多少时间、按这个训练目录之前的速度这次约要多久；到点时跑到一半的任务会停下，已跑完的照样记。
- teams 接受任意队形，练什么由你定；用户最后用没见过的种子复测，会考 2v2、3v3、4v4、2v2v2、2v2v2v2、混编，以及 4 人、8 人混战。
- 交付：整个训练目录和所有版本源码、`训练经过.md`（固定六节）、包根的 `进度记录.md`。`thought` 和 `say` 都要做，用户会在回放里看。细节见 `docs/BOT_SDK_4399.md` 开头的“规则速查”和末尾的 T23 一节。

## 目录一览

```text
.
├── budget.json                 # 训练包才有：省钱档或自由档（见上一节）
├── bin/
│   └── tank_arena.exe          # 25Hz 黑盒无头竞技场 + `connect` 联机房间接入桥接器（内置 Laika 基准）
├── sdk/
│   ├── sim.wasm                # 零作弊前瞻物理推演模拟器（C-ABI WASM）
│   ├── sim_client.py           # Python：先 pip install wasmtime
│   └── sim_client.js           # Node：零 npm 依赖的同功能封装
├── docs/
│   ├── BOT_SDK_4399.md         # Protocol v1 协议字典（含 events / team_msgs / connect）与 4399 物理手册
│   └── rules.json              # 权威物理与武器常数（由 tank_arena rules --json 自动导出）
├── templates/
│   ├── node/                   # starter_bot.js（开箱接入 sim.wasm + 预热）+ bot.json
│   ├── rust/                   # 独立 Rust 模板工程（回显 round/tick）
│   ├── python/                 # starter_bot.py + 可选 bot.json
│   └── cpp/starter_bot.cpp     # 零依赖 C++17 起步模板
└── tools/
    ├── train_4399.py           # 完整评测、冻结版本、道具覆盖、任意队形组队与报告
    ├── eval_4399_bot.py        # 单对手镜像批量评测（默认对战 laika）
    ├── weapon_drills.py        # 原版武器/装备专项体检
    └── cricket_tournament.py   # 多 Bot 循环赛与混战锦标赛
```

---

## 内置基准对手（直接作为 `--bot` 参数使用）

| 参数名 | 说明 |
| :--- | :--- |
| `laika` | 原版 4399 基准 AI（公平视野，无透视） |

> 注：本 SDK 对局人数上限为 **8 人**，所有武器均遵循**全友伤**规则，Bot 使用 5 键输入且 0 帧延迟。

---

## 30 秒快速开始

### 1. 导出权威规则表 & 让模板 Bot 与 Laika 开打
```bash
# 查看完整引擎 CLI 参数（支持 2~8 人混战、--teams 任意编队、--mode classic|brawl|item；--brawl-crates 仅旧时钟、connect 联机接入等）
./bin/tank_arena.exe --help

# 查看机器可读权威规则 JSON（与 docs/rules.json 一致）
./bin/tank_arena.exe rules --json

# Python 模板 vs Laika（5 局，导出 .ttrep v2 回放）
./bin/tank_arena.exe --bot "cmd:python templates/python/starter_bot.py" --bot laika --rounds 5 --replay logs/match.ttrep

# 4 人多刷道具混战示例
./bin/tank_arena.exe \\
  --bot "cmd:python templates/python/starter_bot.py" \\
  --bot laika --bot laika --bot laika \\
  --brawl-crates --spread-spawns --maze 10x7 --rounds 3 --replay logs/brawl.ttrep

# 任意自定义多人编队示例（支持 1v2 / 2v2 / 2v3 / 2v2v2 / 4v4 等，每槽指定队伍号，全友伤 + 队内 say/team_msgs 传话！）
./bin/tank_arena.exe \\
  --bot "cmd:python templates/python/starter_bot.py" --bot laika --bot laika \\
  --teams 0,1,1 --spread-spawns --maze 10x7 --rounds 3
```

### 2. 编译独立 Rust Bot
```bash
cd templates/rust
cargo build --release
cd ../..
./bin/tank_arena.exe --bot "cmd:templates/rust/target/release/my_4399_bot.exe" --bot laika --rounds 5
```

### 3. 运行武器体检与镜像评测
```bash
# 原版武器专项体检
python tools/weapon_drills.py --bot "cmd:python templates/python/starter_bot.py"

# 对战 Laika 自动换边镜像批量评测
python tools/eval_4399_bot.py --bot "cmd:python templates/python/starter_bot.py" --opponent laika --seeds 6
```

### 4. 接入联机房间实时对战（`tank_arena connect`）
```bash
# 一行代码不改，将本地 Bot 坐进联机房间与网页端玩家对战（超时沿用上一帧按键，失步校验退出）
./bin/tank_arena.exe connect \\
  --server ws://127.0.0.1:18080 \\
  --room room1 \\
  --bot "cmd:templates/rust/target/release/my_4399_bot.exe" \\
  --name "MyBot"
```
> 注：联机接入由客户端本机计算整局状态，仅用于娱乐对战，不防本机内存/改包作弊，不计入正式排名。

本包可以导出 `.ttrep` 回放，但**不含回放查看器**，不能在包内播放；要观看，需另备兼容的完整游戏客户端。
详细通信协议、12 种事件字典、队内通信规则与 `sdk/sim.wasm` 推演边界请阅读：`docs/BOT_SDK_4399.md`。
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
fn classic_mode()->String{"classic".into()}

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
    #[serde(default)]
    pub trigger_latched: bool,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticks_left: Option<u32>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticks_left: Option<u32>,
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
    #[serde(default)]
    pub angle: f64,
    #[serde(default = "default_true_mine")]
    pub settled: bool,
    pub opacity: f64,
    #[serde(default)]
    pub deadly_delay: u32,
    pub armed: bool,
    pub countdown: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detonation_left: Option<u32>,
    pub trigger_radius: f64,
}

fn default_true_mine() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum SimEventObs {
    #[serde(rename = "weapon_fired")]
    WeaponFired {
        owner: TankId,
        weapon: String,
        x: f64,
        y: f64,
        angle: f64,
    },
    #[serde(rename = "bullet_bounced")]
    BulletBounced { owner: TankId, x: f64, y: f64 },
    #[serde(rename = "bullet_expired")]
    BulletExpired { owner: TankId, x: f64, y: f64 },
    #[serde(rename = "kill")]
    Kill {
        owner: TankId,
        victim: TankId,
        weapon: String,
    },
    #[serde(rename = "detonated")]
    Detonated {
        owner: TankId,
        weapon: String,
        x: f64,
        y: f64,
    },
    #[serde(rename = "crate_spawned")]
    CrateSpawned { x: f64, y: f64 },
    #[serde(rename = "crate_landed")]
    CrateLanded { x: f64, y: f64 },
    #[serde(rename = "crate_picked")]
    CratePicked { picker: TankId, x: f64, y: f64 },
    #[serde(rename = "mine_settled")]
    MineSettled { owner: TankId, x: f64, y: f64 },
    #[serde(rename = "mine_armed")]
    MineArmed { owner: TankId, x: f64, y: f64 },
    #[serde(rename = "shield_hit")]
    ShieldHit { owner: TankId, x: f64, y: f64 },
    #[serde(rename = "toro_charge_start")]
    ToroChargeStart { owner: TankId, x: f64, y: f64 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamMessageObs {
    pub from: TankId,
    pub tick: u64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TickObservation {
    #[serde(default = "classic_mode")]
    pub mode: String,
    #[serde(default)]
    pub item_mode: Option<String>,
    #[serde(default)]
    pub brawl_elapsed: Option<u64>,
    #[serde(default)]
    pub opening_items: Vec<String>,
    pub protocol: u32,
    #[serde(rename = "type")]
    pub msg_type: String,
    pub tick: u64,
    pub round: u64,
    pub phase: String,
    #[serde(default)]
    pub phase_ticks_left: Option<u16>,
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
    #[serde(default)]
    pub events: Vec<SimEventObs>,
    #[serde(default)]
    pub team_msgs: Vec<TeamMessageObs>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotAction {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick: Option<u64>,
    #[serde(default, alias = "f")]
    pub forward: bool,
    #[serde(default, alias = "b")]
    pub backward: bool,
    #[serde(default, alias = "l")]
    pub left: bool,
    #[serde(default, alias = "r")]
    pub right: bool,
    #[serde(default, alias = "shoot")]
    pub fire: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub say: Option<String>,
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
                  << ",\\"thought\\":\\"C++ demo\\"}\\n"
                  << std::flush;
    }
    return 0;
}
"""


NODE_STARTER = """'use strict';
// Zero-dependency Node.js Bot Starter wired to sdk/sim.wasm (Tank Trouble Pure-4399 SDK v1).
// Run directly : ./bin/tank_arena.exe --bot "cmd:node templates/node/starter_bot.js" --bot laika --rounds 5
// When freezing: copy sdk/sim.wasm and sdk/sim_client.js into your bot directory alongside bot.js.

const fs = require('node:fs');
const path = require('node:path');
const readline = require('node:readline');

function loadSimClient() {
  for (const rel of ['./sim_client.js', '../../sdk/sim_client.js']) {
    const p = path.resolve(__dirname, rel);
    if (fs.existsSync(p)) {
      return require(p).SimClient;
    }
  }
  throw new Error('sim_client.js not found beside starter_bot.js or in ../../sdk/');
}

const SimClient = loadSimClient();
// Construct & warm up WASM once at process startup so tick 0 never pays compile/JIT latency.
const sim = new SimClient();
sim.rules();

let prevFire = false;

function decide(obs) {
  // Note: private self-only fields (live_bullets, my_frag, gatling, my_rc_missile, etc.) live in obs.me.
  const myTank = obs.tanks.find(t => t.id === obs.my_id);
  const me = myTank ? { ...myTank, ...(obs.me || {}) } : null;
  const out = {
    round: obs.round,
    tick: obs.tick,
    forward: false,
    backward: false,
    left: false,
    right: false,
    fire: false,
    thought: '待命中',
  };
  if (!me || !me.alive) {
    prevFire = false;
    return out;
  }

  // Load observation into the zero-cheat simulator (supports trace_bullet / probe / step_n).
  sim.load_obs(obs);

  const enemies = obs.tanks.filter(
    t => t.alive && t.id !== obs.my_id && (me.team == null || t.team !== me.team),
  );
  if (!enemies.length) {
    prevFire = false;
    return out;
  }
  enemies.sort((a, b) => Math.hypot(a.x - me.x, a.y - me.y) - Math.hypot(b.x - me.x, b.y - me.y));
  const target = enemies[0];
  const want = Math.atan2(target.y - me.y, target.x - me.x);
  let diff = want - me.angle;
  while (diff > Math.PI) diff -= Math.PI * 2;
  while (diff < -Math.PI) diff += Math.PI * 2;

  out.left = diff < -0.1;
  out.right = diff > 0.1;
  out.forward = Math.abs(diff) < 0.7;

  // Example: use sim.trace_bullet to avoid immediate self-kill before firing a normal bullet.
  // Note: trace_bullet models normal bullets (bounced by shields -> hit_shield); special weapons pierce shields.
  let safeShot = false;
  if (Math.abs(diff) < 0.18 && !prevFire) {
    const muzzle = 18;
    const speed = 300;
    const tr = sim.trace_bullet(
      me.x + Math.cos(me.angle) * muzzle,
      me.y + Math.sin(me.angle) * muzzle,
      Math.cos(me.angle) * speed,
      Math.sin(me.angle) * speed,
      obs.my_id,
      60,
      250,
    );
    safeShot = tr.hit !== obs.my_id;
  }
  out.fire = safeShot;
  out.thought = safeShot ? '试射中' : '转向接敌';
  prevFire = out.fire;
  return out;
}

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', line => {
  if (!line) return;
  let msg;
  try {
    msg = JSON.parse(line);
  } catch {
    return;
  }
  if (msg.type === 'end') {
    rl.close();
    process.exit(0);
  }
  if (msg.type !== 'tick') return;
  process.stdout.write(JSON.stringify(decide(msg)) + '\\n');
});
"""


def sanitize_blackbox_doc(raw_md: str) -> str:
    """Remove any references to internal engine crates or source bot scripts."""
    replacements = [
        ("tank-trouble-rust/", "sdk-blackbox/"),
        ("（`tank_core`）", "（黑盒无头引擎 `bin/tank_arena.exe`）"),
        ("（`crates/tank_core`）", "（黑盒无头引擎）"),
        ("`crates/tank_core`", "`bin/tank_arena.exe`"),
        ("`crates/tank_ai`", "`bin/tank_arena.exe`"),
        ("`crates/tank_server`", "联机服务端"),
        ("`tank_core`", "`tank_arena`"),
        ("`crates/tank_arena/examples/starter_rust_bot.rs`", "`templates/rust/`"),
        ("crates/tank_arena/examples/starter_rust_bot.rs", "templates/rust/src/main.rs"),
        ("mods/_templates/bot_template/bot.py", "templates/python/starter_bot.py"),
        ("`starter_4399_bot.py`", "`templates/python/starter_bot.py`"),
        ("bots/starter_4399_bot.py", "templates/python/starter_bot.py"),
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
        "python tools/eval_4399_bot.py --bot \"cmd:templates/rust/target/release/my_4399_bot.exe\" --seeds 4",
    )
    # Keep the executable starter, not tactical commentary/unsupported performance claims.
    src = src.replace("Run against Laika or the 5-Bot Gauntlet:", "Run against Laika:")
    src = src.replace(" (~0.05 ms/tick, 50-150x faster than CPython)", "")
    return "\n".join(line for line in src.splitlines()
                     if not line.lstrip().startswith(("// Pick nearest", "// 1.", "// 2.", "// 3.", "// 4."))) + "\n"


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
        if not f.is_file() or f.parent == out_dir / "bin" or f.suffix.lower() in (".exe", ".wasm", ".bin", ".png", ".ttrep"):
            continue
        txt = f.read_text(encoding="utf-8", errors="ignore")
        for tok in forbidden_tokens:
            if tok in txt:
                raise RuntimeError(f"LEAKAGE AUDIT FAILED: token `{tok}` found in {f.relative_to(out_dir)}")


PAYLOAD = frozenset({
    ".gitignore", "README.md", "bin/tank_arena.exe", "sdk/sim.wasm",
    "sdk/sim_client.py", "sdk/sim_client.js", "docs/BOT_SDK_4399.md", "docs/rules.json",
    "templates/node/starter_bot.js", "templates/node/bot.json",
    "templates/python/starter_bot.py", "templates/python/bot.json", "templates/rust/Cargo.toml",
    "templates/rust/src/main.rs", "templates/rust/src/protocol.rs",
    "templates/cpp/starter_bot.cpp", "tools/_common.py", "tools/eval_4399_bot.py",
    "tools/weapon_drills.py", "tools/cricket_tournament.py", "tools/train_4399.py",
})
MANIFEST = "SHA256SUMS"
LINUX_PAYLOAD = (PAYLOAD - {"bin/tank_arena.exe"}) | {"bin/tank_arena"}
# A training package also carries budget.json; the two tiers differ only in this file (T23).
BUDGET = "budget.json"
TIERS = {
    "saver": '{"tier":"saver","max_minutes":30,"max_parallel":4}\n',
    "free": '{"tier":"free"}\n',
}

# Beside the two tier folders on the branch (user-facing; never inside a package the AI gets).
BRANCH_README = """# 坦克动荡 Bot SDK（黑盒包，Windows x64）

这里有两个文件夹，是同一份 SDK，只差各自根目录里的 `budget.json`：

- `省钱档/`：限时 30 分钟，从 AI 第一次用竞技场算起，到点后不能再开新局（正在跑的局会跑完）；局数不限，最多同时跑 4 局，不准开子代理。用来横向比较模型。
- `自由档/`：时间、局数、子代理都不限，竞技场只记账。

怎么用：

1. 把其中**一个**文件夹整个拷到一个全新的空目录。这个目录放在用户文件夹下面（例如 `C:\\Users\\你的名字\\blind06-codex`），看进度的页面才找得到。
2. 开一个全新的 AI 对话，把对应那一份提示词（主仓库 `docs/ROADMAP.md` 附录 A）整段发过去。不要把另一个文件夹、历史 Bot 或复测种子给 AI。
3. 看进度：双击这里的 `看进度.bat`。它打开一个页面，这台电脑上所有在跑的训练都在这一页里，开几个就排几格，每 10 秒自己刷新。黑窗口开着就一直更新，关掉就停；不开它也不影响训练。
4. 交上来以后在主仓库里跑一键复测：`python tools/retest_4399.py --bot <交上来的 bot 文件夹>`。

每个文件夹里的 `SHA256SUMS` 可以核对文件有没有被改过。
"""

# ASCII only, CRLF: cmd reads a batch file in the console code page.
PROGRESS_BAT = "\r\n".join([
    "@echo off",
    "rem One page for every training run on this computer. Keep this window open to keep it updating.",
    'cd /d "%~dp0"',
    'set "ARENA="',
    'for /d %%D in (*) do if exist "%%D\\bin\\tank_arena.exe" set "ARENA=%%D\\bin\\tank_arena.exe"',
    "if not defined ARENA (",
    "  echo tank_arena.exe not found in the folders next to this file.",
    "  pause",
    "  exit /b 1",
    ")",
    '"%ARENA%" overview --watch --open',
    "pause",
    "",
])
BRANCH_FILES = {"README.md": BRANCH_README, "看进度.bat": PROGRESS_BAT}


def write_branch_root(directory: Path) -> None:
    """The branch root's own files; the tier folders are assembled separately."""
    directory.mkdir(parents=True, exist_ok=True)
    for name, text in BRANCH_FILES.items():
        (directory / name).write_bytes(text.encode("ascii" if name.endswith(".bat") else "utf-8"))


def package_payload(directory: Path) -> frozenset[str]:
    base = LINUX_PAYLOAD if (directory / "bin/tank_arena").exists() else PAYLOAD
    return base | {BUDGET} if (directory / BUDGET).exists() else base


def check_budget(directory: Path) -> None:
    path = directory / BUDGET
    if path.exists() and path.read_text(encoding="utf-8") not in TIERS.values():
        raise ValueError(f"unexpected {BUDGET}; expected one of: {', '.join(TIERS)}")


def is_link(path: Path) -> bool:
    # Also reject Windows directory junctions/reparse entries (even on Python < 3.12).
    attrs = path.lstat()
    return stat.S_ISLNK(attrs.st_mode) or bool(
        getattr(attrs, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
    )


def check_tree(directory: Path, expected: frozenset[str]) -> None:
    """Allow only the exact regular files and their necessary parent directories."""
    if is_link(directory) or not directory.is_dir():
        raise ValueError(f"not an ordinary SDK directory: {directory}")
    directories = {p.as_posix() for name in expected for p in Path(name).parents if p != Path(".")}
    seen = set()
    pending = [directory]
    while pending:
        for path in pending.pop().iterdir():
            name = path.relative_to(directory).as_posix()
            if is_link(path):
                raise ValueError(f"SDK links are not allowed: {name}")
            if path.is_dir() and name in directories:
                pending.append(path)
                continue
            if name not in expected or not path.is_file():
                raise ValueError(f"unexpected SDK path: {name}")
            seen.add(name)
    if seen != expected:
        raise ValueError(f"missing SDK files: {', '.join(sorted(expected - seen))}")


def check_binary(directory: Path, payload: frozenset[str]) -> None:
    # Avoid an ELF named .exe (or PE named tank_arena) passing the hash-only check.
    windows = "bin/tank_arena.exe" in payload
    path = directory / ("bin/tank_arena.exe" if windows else "bin/tank_arena")
    with path.open("rb") as f:
        header = f.read(64)
        if windows:
            if len(header) == 64 and header.startswith(b"MZ"):
                f.seek(int.from_bytes(header[60:64], "little"))
                if f.read(6) == b"PE\0\0\x64\x86":
                    return
        elif (len(header) == 64 and header.startswith(b"\x7fELF\x02\x01")
              and header[18:20] == b"\x3e\0"):
            return
    raise ValueError("unexpected SDK executable format; expected Windows x64 PE or Linux x64 ELF")


def checksums(directory: Path) -> bytes:
    lines = []
    for name in sorted(package_payload(directory)):
        digest = hashlib.sha256()
        with (directory / name).open("rb") as f:
            for block in iter(lambda: f.read(1024 * 1024), b""):
                digest.update(block)
        lines.append(f"{digest.hexdigest()}  {name}\n")
    return "".join(lines).encode("ascii")


def verify(directory: Path) -> None:
    payload = package_payload(directory)
    check_tree(directory, payload | {MANIFEST})
    check_binary(directory, payload)
    check_budget(directory)
    if (directory / MANIFEST).read_bytes() != checksums(directory):
        raise ValueError("SDK SHA256SUMS mismatch")


def assemble(root: Path, out: Path, platform: str = "windows", arena: Path | None = None,
             rules_arena: Path | None = None, tier: str | None = None) -> None:
    # The public branch stays Windows x64. A Linux x64 pack can be smoke-tested in isolation.
    if platform not in {"windows", "linux"}:
        raise ValueError(f"unsupported SDK platform: {platform}")
    if tier is not None and tier not in TIERS:
        raise ValueError(f"unsupported training tier: {tier}")
    name = "tank_arena.exe" if platform == "windows" else "tank_arena"
    arena_exe = arena if arena is not None else root / "target" / "release" / name
    payload = PAYLOAD if platform == "windows" else LINUX_PAYLOAD
    if tier is not None:
        payload = payload | {BUDGET}
    def platform_text(text: str) -> str:
        if platform == "linux":
            for old in ("tank_arena", "my_4399_bot", "my_cpp_bot"):
                text = text.replace(old + ".exe", old)
            text = text.replace("**Windows x64**", "**Linux x86-64**")
        return text
    engine = root / "crates/tank_arena/assets/bots/engine.b64"
    if engine.is_file() and engine.read_bytes().strip()[:128] in arena_exe.read_bytes():
        raise ValueError("full game binary is not publishable; rebuild tank_arena --no-default-features")
    sim_wasm = root / "sdk" / "sim.wasm"
    sim_client = root / "sdk" / "sim_client.py"

    # 1. Binaries & zero-cheat physics simulator (no obsolete tank_viewer.exe)
    (out / "bin").mkdir(parents=True, exist_ok=True)
    shutil.copy2(arena_exe, out / "bin" / name)

    (out / "sdk").mkdir(parents=True, exist_ok=True)
    shutil.copy2(sim_wasm, out / "sdk" / "sim.wasm")
    shutil.copy2(sim_client, out / "sdk" / "sim_client.py")
    shutil.copy2(root / "sdk" / "sim_client.js", out / "sdk" / "sim_client.js")

    # 2. Docs, authoritative rules.json & README
    (out / "README.md").write_text(platform_text(SDK_README.strip()) + "\n", encoding="utf-8")
    (out / ".gitignore").write_text(SDK_GITIGNORE, encoding="utf-8")
    (out / "docs").mkdir(parents=True, exist_ok=True)
    raw_doc = (root / "docs" / "BOT_SDK_4399_指南.md").read_text(encoding="utf-8")
    (out / "docs" / "BOT_SDK_4399.md").write_text(platform_text(sanitize_blackbox_doc(raw_doc)), encoding="utf-8")
    rules_proc = subprocess.run(
        [str(rules_arena or (out / "bin" / name)), "rules", "--json"],
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=True,
    )
    (out / "docs" / "rules.json").write_text(rules_proc.stdout.strip() + "\n", encoding="utf-8")

    # 3. Standalone templates (Node.js, Python, Rust, C++ — echoing round & tick)
    (out / "templates" / "node").mkdir(parents=True, exist_ok=True)
    (out / "templates" / "node" / "starter_bot.js").write_text(platform_text(NODE_STARTER), encoding="utf-8")
    (out / "templates" / "node" / "bot.json").write_text(
        '{"name":"NodeStarter","author":"Example","version":"1.0","color":"#4C769C",'
        '"command":["node","starter_bot.js"]}\n', encoding="utf-8")

    (out / "templates" / "python").mkdir(parents=True, exist_ok=True)
    py_template = root / "mods" / "_templates" / "bot_template" / "bot.py"
    shutil.copy2(py_template, out / "templates" / "python" / "starter_bot.py")
    # Only the bundled template and reviewed local command; no dynamic community catalog.
    (out / "templates" / "python" / "bot.json").write_text(
        '{"name":"Starter","author":"Example","version":"1.0","color":"#4C769C",'
        '"command":["python","starter_bot.py"]}\n', encoding="utf-8")

    (out / "templates" / "rust" / "src").mkdir(parents=True, exist_ok=True)
    (out / "templates" / "rust" / "Cargo.toml").write_text(RUST_CARGO_TOML, encoding="utf-8")
    (out / "templates" / "rust" / "src" / "protocol.rs").write_text(RUST_PROTOCOL_RS, encoding="utf-8")
    rust_example = (root / "crates" / "tank_arena" / "examples" / "starter_rust_bot.rs").read_text(encoding="utf-8")
    (out / "templates" / "rust" / "src" / "main.rs").write_text(platform_text(make_standalone_rust_main(rust_example)), encoding="utf-8")

    (out / "templates" / "cpp").mkdir(parents=True, exist_ok=True)
    (out / "templates" / "cpp" / "starter_bot.cpp").write_text(platform_text(CPP_STARTER), encoding="utf-8")

    # 4. Evaluation tools (single-Laika benchmark baseline)
    (out / "tools").mkdir(parents=True, exist_ok=True)
    for tool_name in ("train_4399.py", "_common.py", "weapon_drills.py", "eval_4399_bot.py", "cricket_tournament.py"):
        raw_tool = (root / "tools" / "benchmarks" / tool_name).read_text(encoding="utf-8")
        cleaned_tool = sanitize_blackbox_doc(raw_tool).replace('opponent="dummy"', 'opponent="laika"')
        (out / "tools" / tool_name).write_text(cleaned_tool, encoding="utf-8")

    # 5. Training tier (T23): the arena reads it for every game; absent = plain package.
    if tier is not None:
        (out / BUDGET).write_text(TIERS[tier], encoding="utf-8")

    # No omissions, extra paths, or stale files can enter the manifest.
    check_tree(out, payload)
    audit_no_source_leakage(out)
    (out / MANIFEST).write_bytes(checksums(out))
    verify(out)


def require_empty(out: Path) -> None:
    if (out.exists() or out.is_symlink()) and is_link(out):
        raise ValueError(f"refusing linked output directory: {out}")
    if out.exists() and (not out.is_dir() or any(out.iterdir())):
        raise ValueError(f"refusing nonempty or non-directory --out: {out}; use a fresh directory")


def publish(root: Path, out: Path, platform: str = "windows", arena: Path | None = None,
            rules_arena: Path | None = None, tier: str | None = None) -> None:
    # A sibling temporary directory keeps the final rename on the same volume.
    # Do not remove, overlay or clean a user's existing files (including .git).
    require_empty(out)
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out.parent, prefix=".sdk-stage-") as tmp:
        stage = Path(tmp) / "package"
        stage.mkdir()
        assemble(root, stage, platform, arena, rules_arena, tier)
        require_empty(out)
        existed = out.exists()
        if existed:
            out.rmdir()  # Windows cannot rename a directory on top of an empty one.
        try:
            stage.rename(out)
        except OSError:
            if existed and not out.exists():
                out.mkdir()
            raise


def remapped_env(root: Path, environ: dict[str, str], sysroot: Path) -> dict[str, str]:
    """Unit separator encoding preserves Windows user paths containing spaces; narrow mappings win."""
    env = dict(environ)
    cargo_home = Path(env.get("CARGO_HOME", str(Path.home() / ".cargo"))).resolve()
    rustup_home = Path(env.get("RUSTUP_HOME", str(Path.home() / ".rustup"))).resolve()
    flags = (env.get("CARGO_ENCODED_RUSTFLAGS", "").split("\x1f")
             if "CARGO_ENCODED_RUSTFLAGS" in env else env.get("RUSTFLAGS", "").split())
    pairs = [(Path.home(), "/home/build"), (rustup_home, "/rustup"),
             (cargo_home, "/cargo"), (sysroot, "/rust"), (root, "/src")]
    flags += [f"--remap-path-prefix={path.resolve()}={dest}" for path, dest in pairs]
    env.pop("RUSTFLAGS", None)
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(filter(None, flags))
    return env


def build_release_arena(root: Path, platform: str, target: str | None) -> Path:
    if target and (not target.startswith("x86_64-") or
                   (("windows" in target) != (platform == "windows"))):
        raise ValueError("target triple does not match the requested x86-64 release platform")
    if not target and (sys.platform.startswith("win") != (platform == "windows")):
        raise ValueError("cross compilation needs --target and a host --rules-arena")
    sysroot = subprocess.check_output([os.environ.get("RUSTC", "rustc"), "--print", "sysroot"],
                                      cwd=root, text=True).strip()
    env = remapped_env(root, dict(os.environ), Path(sysroot))
    cmd = ["cargo", "build", "--locked", "--release", "-p", "tank_arena", "--no-default-features"]
    if target:
        cmd += ["--target", target]
    subprocess.run(cmd, cwd=root, env=env, check=True)
    directory = root / env.get("CARGO_TARGET_DIR", "target")
    return directory / (target or "") / "release" / ("tank_arena.exe" if platform == "windows" else "tank_arena")


def main() -> int:
    parser = argparse.ArgumentParser(description="Assemble/verify a black-box SDK without touching git")
    parser.add_argument("--out", required=True, type=Path, help="New or empty output directory")
    parser.add_argument("--verify", action="store_true", help="Only verify an existing package and SHA256SUMS")
    parser.add_argument("--platform", choices=("windows", "linux"), default="windows",
                        help="Payload target; public branch is Windows x64 (default)")
    parser.add_argument("--build", action="store_true", help="Build the Laika-only SDK CLI with path remapping before packaging")
    parser.add_argument("--target", help="Optional x86_64 cargo triple for --build (use --rules-arena for cross builds)")
    parser.add_argument("--arena", type=Path, help="Exact release binary to ship")
    parser.add_argument("--rules-arena", type=Path, help="Cross packaging only: host release binary built from the same source to export rules")
    parser.add_argument("--tier", choices=tuple(TIERS), help="Training package: add budget.json (saver = 30 minutes, up to 4 parallel games; free = no limits)")
    parser.add_argument("--branch-root", action="store_true",
                        help="Only write the branch root's README.md and 看进度.bat into --out")
    args = parser.parse_args()
    if args.branch_root:
        write_branch_root(args.out)
        print(f"Branch root files written: {args.out} ({', '.join(BRANCH_FILES)})")
        return 0
    try:
        if args.build and (args.arena or args.verify) or args.target and not args.build:
            raise ValueError("choose either --build [--target], --arena, or --verify")
        root = Path(__file__).resolve().parent.parent
        if args.build:
            args.arena = build_release_arena(root, args.platform, args.target)
        if args.verify:
            verify(args.out)
        else:
            publish(Path(__file__).resolve().parent.parent, args.out, args.platform, args.arena, args.rules_arena,
                    args.tier)
    except (OSError, RuntimeError, ValueError, subprocess.CalledProcessError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    files = len(package_payload(args.out))
    print(f"Black-box SDK verified: {args.out} ({files} files + {MANIFEST})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
