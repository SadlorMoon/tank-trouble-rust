#!/usr/bin/env python3
"""Assemble a clean, zero-source-leakage Black-Box Bot SDK directory for the
orphan `sdk-blackbox` branch (for external players and independent AI agents).
Blind-test releases put two such directories on that one branch, 省钱档/
(--tier saver) and 自由档/ (--tier free); --branch-root writes the short README
and the 看进度.bat (one progress page for every run on the computer) beside them.

Linux x86-64: python3 tools/publish_sdk_blackbox.py --platform linux --build --tier saver --out out/saver
Repeat with --tier free and a new output directory. For cross builds pass --arena,
--native and --rules-arena from the same source revision. Ship the directory in
a tar archive preserving bin/tank_arena mode 0755. Go requires cgo on Linux.

Contents exported:
  - README.md + SHA256SUMS (exact package manifest)
  - budget.json                (only with --tier: training package, saver or free)
  - .gitignore
  - bin/tank_arena.exe         (black-box 25Hz engine + built-in Laika benchmark opponent + `connect` online bridge)
  - sdk/tank_sim.dll           (language-agnostic native C-ABI zero-cheat physics simulator, ~0.03ms/call)
  - sdk/tank_sim.h             (zero-dep C/C++17 header dynamically loading tank_sim.dll)
  - sdk/sim.wasm               (identical WASM build of the same zero-cheat simulator for Node.js / fallback)
  - sdk/sim_client.js          (Node built-in WebAssembly, no npm dependencies)
  - sdk/sim_client.py          (zero-dep Python ctypes wrapper for tank_sim.dll, with sim.wasm fallback)
  - sdk/sim_client.rs          (zero-dep Rust runtime loader for tank_sim.dll)
  - docs/BOT_SDK_4399.md       (pure black-box Protocol v1 + 4399 physics manual)
  - docs/rules.json            (machine-readable authoritative 4399 physics & weapon rules)
  - templates/node/{starter_bot.js,bot.json}       (zero-dep Node.js starter wired to sdk/sim.wasm)
  - templates/python/{starter_bot.py,bot.json}     (zero-dep Python starter wired to sdk/tank_sim.dll)
  - templates/rust/{Cargo.toml,bot.json,src/{protocol.rs,sim_client.rs,main.rs}}  (standalone Rust starter wired to tank_sim.dll)
  - templates/cpp/{starter_bot.cpp,bot.json,include/json.hpp}  (portable C++17 starter with nlohmann/json + tank_sim.h)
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

本分发包仅提供**黑盒无头对战引擎与联机桥接器（`bin/tank_arena.exe`）、语言无关零作弊物理推演模拟器（原生 C-ABI 动态库 `sdk/tank_sim.dll` + 同源 WASM `sdk/sim.wasm`）、机器可读规则表（`docs/rules.json`）、内置原版 Laika 基准对手与六语便携起步模板**，任何语言（Python / Node.js / C++ / Rust / Go / LuaJIT 等）只要能读写标准输入/输出（UTF-8 JSON-Lines）即可平等接入本地评测或联机房间对战。

- 平台：本包为 **Windows x64**，建议解压到非 `Desktop` 的普通本地目录（如 `C:\\tank-runs\\`）并在包根目录运行，避免受保护目录或部分 CLI 沙箱拦截子进程读取 `budget.json`（`os error 5`）。**强烈建议直接复用同源零作弊物理推演器**：原生 C-ABI 动态库 `sdk/tank_sim.dll` 支持 **Python（内置 `ctypes` 零第三方依赖）、C/C++（`sdk/tank_sim.h` + 便携 `include/json.hpp`）、Rust（`sdk/sim_client.rs`）、Go（`syscall.NewLazyDLL`）** 等任意语言直接调用（单次推演约 0.03 ms）；**Node.js** 另有内置 WebAssembly 零依赖封装 `sdk/sim_client.js` + `sdk/sim.wasm`。冻结 Bot 时把 `tank_sim.dll`（Node.js 为 `sim.wasm` + `sim_client.js`；Python 另加 `sim_client.py`）放进同一目录，无参 `SimClient()` 即可在独立工作目录下正常加载。
- 25 Hz 表示每步 40 ms；Arena / connect 的外部 Bot 回包标准均为 **25 ms**。超时沿用上一帧五键（开局默认松开），不重发队聊；结果中 `thinking_budget.mode` 为 `standard`、`relaxed` 或 `tightened`。正式盲测不传 `--timeout-ms`。
- `--teams 0,0,1,1`：队伍号按槽位顺序给出，全友伤。每拍 `events` 有 12 种可见事件；可选 `say` 最大 64 字符、间隔至少 5 拍，获准后下一拍仅交给其他队友，`team_msgs` 项为 `{from,tick,text}`。自己的开火锁存可见，对手锁存与撞墙随机侧滑不能由观测唯一恢复；模拟器不预知未来刷箱。字段和其余边界见包内指南。

---

## 给 AI 的快速上手

1. **读权威规则与协议字典**：先读 `docs/rules.json`（或运行 `./bin/tank_arena.exe rules --json`）获取精确物理/武器常数，再读 `docs/BOT_SDK_4399.md` 了解 `TickObservation`（含每帧 12 类 `events` 可见事件流与组队 `team_msgs`）、`BotAction`（5 键输入、回显 `round`/`tick`、可选 `say` 队内传话）与 `sdk/sim.wasm` 推演边界。
2. **自由选语言与起步模板**：六套模板均已平等接入同源零作弊模拟器与启动预热，且只含最小 I/O 骨架（不预设固定策略），你可自由选择最擅长的语言与策略架构：
   - `templates/python/`：零第三方依赖（标准库 `ctypes` 直连 `sdk/tank_sim.dll`，不再需要安装 `wasmtime`）；
   - `templates/node/`：零 npm 依赖（内置 WebAssembly 直连 `sdk/sim.wasm`）；
   - `templates/cpp/`：便携单头文件 `include/json.hpp` + `sdk/tank_sim.h`（直连 `sdk/tank_sim.dll`，无需 `.lib`）；
   - `templates/rust/`：独立 Cargo 工程 + 零外部 FFI 依赖 `src/sim_client.rs`（直连 `sdk/tank_sim.dll`）；
   - `templates/go/`：零 cgo、零第三方包（纯标准库 `syscall.NewLazyDLL` + `encoding/json` 直连 `sdk/tank_sim.dll`，`go build -o my_go_bot.exe .`）；
   - `templates/luajit/`：零第三方依赖（内置 `ffi.load` 直连 `sdk/tank_sim.dll` + 单文件 `sdk/json.lua`，0 编译时间、接近 C 的 JIT 速度）；
   - 其他支持 C-ABI 的语言也可按 `sdk/tank_sim.h` 中的签名直接动态加载 `sdk/tank_sim.dll`。
评测工具默认不传 `--timeout-ms`，请核对 Arena 返回的 `thinking_budget`。`--json` 只输出统计汇总；含阵亡关键帧的完整数据用 `--telemetry <文件>`。脚本遇席位异常、没有有效样本或未达到评测阈值会返回非零，判定细节见指南。

3. **跑换边与多版本评测**：用 `tools/weapon_drills.py` 验证全武器开关，用 `tools/eval_4399_bot.py` 对战 `laika` 换边批量评测；也可在 `./bin/tank_arena.exe` 中多次传入 `--bot` 让新旧版本同场换种子对打。
冻结 Bot 时把 `sdk/tank_sim.dll`（Python 另带 `sdk/sim_client.py`；Node.js 为 `sdk/sim.wasm` + `sdk/sim_client.js`）一并放进 Bot 目录，无参 `SimClient()` 会自动从同目录加载，不受 `--bot-dir` 独立工作目录影响。

4. **查遥测与回放**：通过 `--telemetry logs/report.json` 与 `--replay logs/match.ttrep` 定位死因与超时；`./bin/tank_arena.exe replay logs/match.ttrep --seat 0 --before-death 50` 把录像逐拍展开成 JSON Lines（每席按键、坦克、队聊、想法、阵亡，加 `--seat` 附该席当时收到的观测）。train_4399.py 每局另存 replay.ttrep。

---

## T23：训练（省钱档 / 自由档）

包根的 `budget.json` 写着这个包是哪一档（没有这个文件就是普通开发包，不记账）。竞技场每开一局都看它，不管局是训练工具开的、你直接调 `tank_arena` 开的，还是你自己的脚本开的：

- **省钱档** `{"tier":"saver","max_minutes":30,"max_parallel":4}`：限时 30 分钟，从第一次用竞技场（开局、报进度或查 budget）算起；到点后竞技场拒绝开新局（退出码 3），已经开始的局会跑完（多局命令 `--rounds N` 在到点后也会在当前回合结束时停止，不再开启后续回合）。**计时公平规则（起步先开表）**：正式盲测时评测启动器会在启动 AI 前 0 秒自动执行 `./bin/tank_arena.exe budget` 开表；若启动时 `ledger/clock.json` 尚未创建，拿到任务后**第一步必须先执行 `./bin/tank_arena.exe progress 5 "开始读指南并选语言"` 或 `./bin/tank_arena.exe budget` 正式开表**，禁止先离线长时间写代码或跑模拟器自测后再首次调用 `tank_arena`。局数不限，照样记账。最多同时跑 4 局（`train_4399.py` 默认 `--jobs 4`，6～8 人大局自动收敛至 2 并发防挤占），多开的会排队。不准开子代理。**交卷限制**：开表后未满 28 分钟禁止交卷、提前结束或空等。持续复盘败局、改进策略并实测，记录每次尝试和结果，允许回退无收益的改动。期间可用 `full` 冻结候选。满 28 分钟后才可用 `best --version` 封版、报 `progress 100` 和提交成果。30 分钟后停止开新局，仍可从已冻结版本中选择最佳版本。
- **自由档** `{"tier":"free"}`：不限时间、局数和并行，照样记账。

~~~sh
./bin/tank_arena.exe budget                     # 已用多久、还剩多久、跑了多少局
./bin/tank_arena.exe progress 30 "经典稳定了，在调乱斗"   # 报进度：0～100 和一句话
python tools/train_4399.py full --run runs/sample --source templates/python --cmd "python starter_bot.py"
python tools/train_4399.py teams --run runs/sample --version v1 --lineup "me,me,me|laika,laika,laika"
python tools/train_4399.py report --run runs/sample
~~~

- 你报的进度用户那边随时看得到；每报一次、每跑完一局，包根的 `进度记录.md` 都会重写。账本在 `ledger/`，不要改也不要删。
- 一次 full 共 94 局（跳过冻结旧版对战时为 80 局）：经典、乱斗各 14 局，相同道具、不同道具各 18 局（每次都是同一套九种），对冻结旧版 14 局（若与上一版完全相同则自动跳过），外加16 局多人小考（`5a` 2v2、`5b` 3v3、`5c` 4v4、`5d` 4 人混战各 4 局）。没有“最多几次完整评测”的限制。训练工具每个任务开跑前会打印还剩多少时间、按这个训练目录之前的速度这次约要多久；到点时跑到一半的任务会停下，已跑完的照样记。
- teams 接受任意队形，练什么由你定；用户最后用没见过的种子复测，会考 2v2、3v3、4v4、2v2v2、2v2v2v2、混编，以及 4 人、8 人混战。
- 交付：整个训练目录和所有版本源码、`训练经过.md`（固定六节）、包根的 `进度记录.md`。`thought` 和 `say` 都要做，用户会在回放里看。细节见 `docs/BOT_SDK_4399.md` 开头的“规则速查”和末尾的 T23 一节。

## 目录一览

```text
.
├── budget.json                 # 训练包才有：省钱档或自由档（见上一节）
├── bin/
│   └── tank_arena.exe          # 25Hz 黑盒无头竞技场 + `connect` 联机房间接入桥接器（内置 Laika 基准）
├── sdk/
│   ├── tank_sim.dll            # 语言无关原生 C-ABI 零作弊物理推演模拟器（~0.03ms/次）
│   ├── tank_sim.h              # C/C++17 零依赖单头文件动态加载封装
│   ├── sim_client.py           # Python 零第三方依赖封装（ctypes 直连 tank_sim.dll，回退 sim.wasm）
│   ├── sim_client.rs           # Rust 零外部 crate 依赖动态加载封装
│   ├── sim_client.go           # Go 零 cgo / 零第三方包标准库封装（syscall.NewLazyDLL）
│   ├── sim_client.lua          # LuaJIT 零依赖 FFI 封装（附单文件 json.lua）
│   ├── json.lua                # MIT 单文件 JSON 编解码器（供 LuaJIT 使用）
│   ├── sim.wasm                # 同源 WASM 版推演模拟器（供 Node.js 或回退）
│   └── sim_client.js           # Node.js 零 npm 依赖封装
├── docs/
│   ├── BOT_SDK_4399.md         # Protocol v1 协议字典（含 events / team_msgs / connect）与 4399 物理手册
│   └── rules.json              # 权威物理与武器常数（由 tank_arena rules --json 自动导出）
├── templates/
│   ├── python/                 # starter_bot.py（零依赖接入 tank_sim.dll + 预热）+ bot.json
│   ├── node/                   # starter_bot.js（零依赖接入 sim.wasm + 预热）+ bot.json
│   ├── rust/                   # 独立 Rust 工程（接入 tank_sim.dll + 预热）+ bot.json
│   ├── cpp/                    # starter_bot.cpp + 便携 include/json.hpp + bot.json（接入 tank_sim.dll）
│   ├── go/                     # 独立 Go 工程（零 cgo / 零依赖接入 tank_sim.dll）+ bot.json
│   └── luajit/                 # starter_bot.lua（零依赖 FFI 接入 tank_sim.dll）+ bot.json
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

CPP_STARTER = """// Portable C++17 Bot Starter wired to sdk/tank_sim.dll + bundled nlohmann/json.hpp.
// Zero external dependencies (no .lib required; tank_sim.h loads tank_sim.dll at runtime).
//
// Compile examples (from package root):
//   MinGW g++ : g++ -O3 -std=c++17 -static -I sdk -I templates/cpp/include templates/cpp/starter_bot.cpp -o my_cpp_bot.exe
//   Clang++   : clang++ -O3 -std=c++17 -I sdk -I templates/cpp/include templates/cpp/starter_bot.cpp -o my_cpp_bot.exe
//   MSVC cl   : cl /O2 /EHsc /std:c++17 /I sdk /I templates/cpp/include templates/cpp/starter_bot.cpp /Fe:my_cpp_bot.exe
//
// Run directly : ./bin/tank_arena.exe --bot "cmd:./my_cpp_bot.exe" --bot laika --rounds 5
// When freezing: copy sdk/tank_sim.dll beside your compiled .exe in your bot directory.

#include <cmath>
#include <iostream>
#include <string>
#include <vector>

#include "json.hpp"
#include "tank_sim.h"

using json = nlohmann::json;

int main() {
    std::ios::sync_with_stdio(false);
    std::cin.tie(nullptr);

    // Load & warm up the zero-cheat native simulator once at startup (~0.03 ms/call).
    tank_sim::SimClient sim;
    sim.rules();

    constexpr double PI = 3.14159265358979323846;
    bool prev_fire = false;
    std::string line;

    while (std::getline(std::cin, line)) {
        if (line.empty()) continue;
        json obs = json::parse(line, nullptr, false);
        if (obs.is_discarded()) continue;
        if (obs.value("type", "") == "end") break;
        if (obs.value("type", "") != "tick") continue;

        json out = {
            {"round", obs.value("round", 0)},
            {"tick", obs.value("tick", 0)},
            {"forward", false},
            {"backward", false},
            {"left", false},
            {"right", false},
            {"fire", false},
            {"thought", ""},
        };

        // Private self-only fields (live_bullets, my_frag, gatling, my_rc_missile, etc.) live in obs["me"].
        const int my_id = obs.value("my_id", 0);
        json me = json::object();
        if (obs.contains("tanks") && obs["tanks"].is_array()) {
            for (const auto& t : obs["tanks"]) {
                if (t.value("id", -1) == my_id) {
                    me = t;
                    break;
                }
            }
        }
        if (obs.contains("me") && obs["me"].is_object()) {
            me.update(obs["me"]);
        }

        if (!me.value("alive", false)) {
            prev_fire = false;
            std::cout << out.dump() << '\\n' << std::flush;
            continue;
        }

        // Load visible observation into the simulator (supports trace_bullet / probe / step_n).
        sim.load_obs(line);

        // Optional team chat (teammates only; max 64 chars, >= 5 ticks cooldown).
        if (!me["team"].is_null() && obs.value("tick", -1) == 0) {
            out["say"] = "ready";
        }
        // Incoming teammate messages: obs.value("team_msgs", json::array())

        // Minimal placeholder movement (not a strategy): turn toward nearest enemy & safety-check shot.
        const double mx = me.value("x", 0.0);
        const double my = me.value("y", 0.0);
        const double angle_deg = me.value("angle", 0.0);
        double best_dist = 1e18;
        const json* target = nullptr;
        for (const auto& t : obs["tanks"]) {
            if (!t.value("alive", false) || t.value("id", -1) == my_id) continue;
            if (!me["team"].is_null() && t.contains("team") && t["team"] == me["team"]) continue;
            double d = std::hypot(t.value("x", 0.0) - mx, t.value("y", 0.0) - my);
            if (d < best_dist) {
                best_dist = d;
                target = &t;
            }
        }

        if (target) {
            double dx = target->value("x", 0.0) - mx;
            double dy = target->value("y", 0.0) - my;
            // Pure-4399 angle: 0 deg = up (0, -1), clockwise positive.
            double goal_deg = std::fmod(std::atan2(dx, -dy) * 180.0 / PI + 360.0, 360.0);
            double diff = std::fmod(goal_deg - angle_deg + 540.0, 360.0) - 180.0;
            out["left"] = diff < -6.0;
            out["right"] = diff > 6.0;
            out["forward"] = std::fabs(diff) < 40.0;

            bool safe_shot = false;
            if (std::fabs(diff) < 12.0 && !prev_fire) {
                double scale = obs["maze"].value("scale", 64.0);
                double rad = angle_deg * PI / 180.0;
                double muzzle = 0.28125 * scale;
                double speed = 0.09 * scale;
                // trace_bullet_hit models normal bullets (bounced by shields -> hit_shield); special weapons pierce shields.
                auto tr = json::parse(sim.trace_bullet_hit(
                    mx + std::sin(rad) * muzzle,
                    my - std::cos(rad) * muzzle,
                    std::sin(rad) * speed,
                    -std::cos(rad) * speed,
                    my_id, 60, 250));
                safe_shot = !tr.contains("hit_tank") || tr["hit_tank"].is_null() || tr["hit_tank"].get<int>() != my_id;
            }
            out["fire"] = safe_shot;
            out["thought"] = safe_shot ? "试射" : "接敌";
            prev_fire = safe_shot;
        } else {
            prev_fire = false;
        }

        std::cout << out.dump() << '\\n' << std::flush;
    }
    return 0;
}
"""


PYTHON_STARTER = """#!/usr/bin/env python3
\"\"\"Zero-dependency Python Bot Starter wired to sdk/tank_sim.dll (Tank Trouble Pure-4399 SDK v1).

Run directly : ./bin/tank_arena.exe --bot "cmd:python templates/python/starter_bot.py" --bot laika --rounds 5
When freezing: copy sdk/tank_sim.dll and sdk/sim_client.py into your bot directory alongside bot.py.
\"\"\"
import json
import math
import sys
from pathlib import Path


def _load_sim_client():
    here = Path(__file__).resolve().parent
    for cand in (here, here.parent.parent / "sdk"):
        if (cand / "sim_client.py").is_file():
            sys.path.insert(0, str(cand))
            from sim_client import SimClient  # type: ignore
            return SimClient
    raise RuntimeError("sim_client.py not found beside starter_bot.py or in ../../sdk/")


SimClient = _load_sim_client()
# Load & warm up the native simulator once at startup (ctypes -> tank_sim.dll, zero pip packages).
sim = SimClient()
sim.rules()

prev_fire = False
for line in sys.stdin:
    if not line.strip():
        continue
    obs = json.loads(line)
    if obs.get("type") == "end":
        break
    if obs.get("type") != "tick":
        continue

    # Private self-only fields (live_bullets, my_frag, gatling, my_rc_missile, etc.) live in obs["me"].
    my_id = int(obs.get("my_id", 0))
    my_tank = next((t for t in (obs.get("tanks") or []) if int(t.get("id", -1)) == my_id), None)
    me = {**(my_tank or {}), **(obs.get("me") or {})} if (my_tank or obs.get("me")) else {}
    my_team = me.get("team")

    out = {
        "round": obs.get("round"),
        "tick": obs.get("tick"),
        "forward": False,
        "backward": False,
        "left": False,
        "right": False,
        "fire": False,
        "thought": "",
    }
    if not me.get("alive"):
        prev_fire = False
        print(json.dumps(out, ensure_ascii=False), flush=True)
        continue

    # Load visible observation into the simulator (supports trace_bullet / probe / step_n).
    sim.load_obs(line)

    # Optional team chat (teammates only; max 64 chars, >= 5 ticks cooldown).
    if my_team is not None and obs.get("tick") == 0:
        out["say"] = "ready"
    _inbox = obs.get("team_msgs", [])

    # Minimal placeholder movement (not a strategy): turn toward nearest enemy & safety-check shot.
    enemies = [
        t for t in (obs.get("tanks") or [])
        if t.get("alive") and int(t.get("id", -1)) != my_id and (my_team is None or t.get("team") != my_team)
    ]
    if enemies:
        target = min(enemies, key=lambda t: math.hypot(t["x"] - me["x"], t["y"] - me["y"]))
        # Pure-4399 angle: 0 deg = up (0, -1), clockwise positive.
        goal = math.degrees(math.atan2(target["x"] - me["x"], -(target["y"] - me["y"]))) % 360.0
        angle = float(me["angle"])
        diff = (goal - angle + 180.0) % 360.0 - 180.0
        out["left"] = diff < -6.0
        out["right"] = diff > 6.0
        out["forward"] = abs(diff) < 40.0

        safe_shot = False
        if abs(diff) < 12.0 and not prev_fire:
            scale = float((obs.get("maze") or {}).get("scale", 64.0))
            rad = math.radians(angle)
            muzzle = 0.28125 * scale
            speed = 0.09 * scale
            # trace_bullet_hit models normal bullets (bounced by shields -> hit_shield); special weapons pierce shields.
            tr = sim.trace_bullet_hit(
                me["x"] + math.sin(rad) * muzzle,
                me["y"] - math.cos(rad) * muzzle,
                math.sin(rad) * speed,
                -math.cos(rad) * speed,
                owner=my_id,
                max_ticks=60,
                ticks_left=250,
            )
            safe_shot = tr.get("hit_tank") != my_id
        out["fire"] = safe_shot
        out["thought"] = "试射" if safe_shot else "接敌"
        prev_fire = safe_shot
    else:
        prev_fire = False

    print(json.dumps(out, ensure_ascii=False), flush=True)
"""


RUST_MAIN_RS = """//! Standalone Rust Bot Starter wired to sdk/tank_sim.dll (Tank Trouble Pure-4399 SDK v1).
//!
//! Build release binary:
//!   cd templates/rust && cargo build --release && cd ../..
//! Run directly:
//!   ./bin/tank_arena.exe --bot "cmd:templates/rust/target/release/my_4399_bot.exe" --bot laika --rounds 5
//! When freezing: copy sdk/tank_sim.dll beside your compiled .exe in your bot directory.

mod protocol;
mod sim_client;

use std::io::{self, BufRead, BufWriter, Write};

use protocol::{BotAction, TickObservation};
use sim_client::SimClient;

fn main() -> io::Result<()> {
    // Load & warm up the zero-cheat native simulator once at startup (~0.03 ms/call).
    let sim = SimClient::new(None).expect("failed to load tank_sim library");
    let _rules = sim.rules();

    let stdin = io::stdin();
    let mut out = BufWriter::new(io::stdout().lock());
    let mut prev_fire = false;

    for line_res in stdin.lock().lines() {
        let line = line_res?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(obs) = serde_json::from_str::<TickObservation>(&line) else {
            continue;
        };
        if obs.msg_type == "end" {
            break;
        }
        if obs.msg_type != "tick" {
            continue;
        }

        let mut action = BotAction {
            round: Some(obs.round),
            tick: Some(obs.tick),
            thought: Some(String::new()),
            ..Default::default()
        };

        // Private self-only fields (live_bullets, my_frag, gatling, my_rc_missile, etc.) live in obs.me.
        let me = &obs.me;
        if !me.alive {
            prev_fire = false;
            serde_json::to_writer(&mut out, &action)?;
            out.write_all(b"\\n")?;
            out.flush()?;
            continue;
        }

        // Load visible observation into the simulator (supports trace_bullet / probe_raw / step_n).
        let _ = sim.load_obs(&line);

        // Optional team chat (teammates only; max 64 chars, >= 5 ticks cooldown).
        if me.team.is_some() && obs.tick == 0 {
            action.say = Some("ready".to_string());
        }
        let _inbox = &obs.team_msgs;

        // Minimal placeholder movement (not a strategy): turn toward nearest enemy & safety-check shot.
        let target = obs
            .tanks
            .iter()
            .filter(|t| t.alive && t.id != obs.my_id && (me.team.is_none() || t.team != me.team))
            .min_by(|a, b| {
                let da = (a.x - me.x).hypot(a.y - me.y);
                let db = (b.x - me.x).hypot(b.y - me.y);
                da.total_cmp(&db)
            });

        if let Some(t) = target {
            let dx = t.x - me.x;
            let dy = t.y - me.y;
            // Pure-4399 angle: 0 deg = up (0, -1), clockwise positive.
            let goal_deg = dx.atan2(-dy).to_degrees().rem_euclid(360.0);
            let diff = (goal_deg - me.angle + 180.0).rem_euclid(360.0) - 180.0;
            action.left = diff < -6.0;
            action.right = diff > 6.0;
            action.forward = diff.abs() < 40.0;

            let mut safe_shot = false;
            if diff.abs() < 12.0 && !prev_fire {
                let scale = obs.maze.scale.max(1.0);
                let rad = me.angle.to_radians();
                let muzzle = 0.28125 * scale;
                let speed = 0.09 * scale;
                // trace_bullet_hit models normal bullets (bounced by shields -> hit_shield); special weapons pierce shields.
                if let Ok(tr_raw) = sim.trace_bullet_hit(
                    me.x + rad.sin() * muzzle,
                    me.y - rad.cos() * muzzle,
                    rad.sin() * speed,
                    -rad.cos() * speed,
                    obs.my_id as i32,
                    60,
                    250,
                ) {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&tr_raw) {
                        safe_shot = v.get("hit_tank").and_then(|h| h.as_u64()) != Some(obs.my_id as u64);
                    }
                }
            }
            action.fire = safe_shot;
            action.thought = Some((if safe_shot { "试射" } else { "接敌" }).to_string());
            prev_fire = safe_shot;
        } else {
            prev_fire = false;
        }

        serde_json::to_writer(&mut out, &action)?;
        out.write_all(b"\\n")?;
        out.flush()?;
    }
    Ok(())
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

function decide(obs, rawLine) {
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
    thought: '',
  };
  if (!me || !me.alive) {
    prevFire = false;
    return out;
  }

  // Load observation into the zero-cheat simulator (supports trace_bullet / probe / step_n).
  sim.load_obs(rawLine);

  // Optional team chat (teammates only; max 64 chars, >= 5 ticks cooldown).
  if (me.team != null && obs.tick === 0) out.say = 'ready';
  const _inbox = obs.team_msgs || [];

  const enemies = obs.tanks.filter(
    t => t.alive && t.id !== obs.my_id && (me.team == null || t.team !== me.team),
  );
  if (!enemies.length) {
    prevFire = false;
    return out;
  }
  enemies.sort((a, b) => Math.hypot(a.x - me.x, a.y - me.y) - Math.hypot(b.x - me.x, b.y - me.y));
  const target = enemies[0];
  // Pure-4399 angle: 0 deg = up (0, -1), clockwise positive.
  const goalDeg = ((Math.atan2(target.x - me.x, -(target.y - me.y)) * 180) / Math.PI + 360) % 360;
  const diff = ((goalDeg - me.angle + 540) % 360) - 180;

  out.left = diff < -6;
  out.right = diff > 6;
  out.forward = Math.abs(diff) < 40;

  // Example: use sim.trace_bullet to avoid immediate self-kill before firing a normal bullet.
  // Note: trace_bullet models normal bullets (bounced by shields -> hit_shield); special weapons pierce shields.
  let safeShot = false;
  if (Math.abs(diff) < 12 && !prevFire) {
    const scale = (obs.maze && obs.maze.scale) || 64;
    const rad = (me.angle * Math.PI) / 180;
    const muzzle = 0.28125 * scale;
    const speed = 0.09 * scale;
    const tr = sim.trace_bullet_hit(
      me.x + Math.sin(rad) * muzzle,
      me.y - Math.cos(rad) * muzzle,
      Math.sin(rad) * speed,
      -Math.cos(rad) * speed,
      obs.my_id,
      60,
      250,
    );
    safeShot = tr.hit_tank !== obs.my_id;
  }
  out.fire = safeShot;
  out.thought = safeShot ? '试射' : '接敌';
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
  process.stdout.write(JSON.stringify(decide(msg, line)) + '\\n');
});
"""

GO_MOD = """module my_go_bot

go 1.21
"""

GO_STARTER = """// Minimal zero-cgo Go starter bot wired to the zero-cheat simulator (`sdk/tank_sim.dll`).
//
// Build (zero external packages, zero cgo):
//   cd templates/go
//   go build -o my_go_bot.exe .
//
// When freezing a bot directory, keep `my_go_bot.exe` and `tank_sim.dll` in the same folder.
package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"math"
	"os"
)

type TankObs struct {
	ID    int     `json:"id"`
	Team  *int    `json:"team"`
	X     float64 `json:"x"`
	Y     float64 `json:"y"`
	Angle float64 `json:"angle"`
	Alive bool    `json:"alive"`
}

type MazeObs struct {
	Scale float64 `json:"scale"`
}

type TickObs struct {
	Type     string            `json:"type"`
	Round    int64             `json:"round"`
	Tick     int64             `json:"tick"`
	MyID     int               `json:"my_id"`
	Maze     MazeObs           `json:"maze"`
	Tanks    []TankObs         `json:"tanks"`
	TeamMsgs []json.RawMessage `json:"team_msgs"`
}

type BotAction struct {
	Round    int64  `json:"round"`
	Tick     int64  `json:"tick"`
	Forward  bool   `json:"forward"`
	Backward bool   `json:"backward"`
	Left     bool   `json:"left"`
	Right    bool   `json:"right"`
	Fire     bool   `json:"fire"`
	Thought  string `json:"thought"`
	Say      string `json:"say,omitempty"`
}

type TraceHitResp struct {
	HitTank *int `json:"hit_tank"`
}

func main() {
	sim, err := NewSimClient("")
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	// Warm up once at process startup so tick 0 never pays cold-load latency.
	_ = sim.RulesRaw()

	scanner := bufio.NewScanner(os.Stdin)
	scanner.Buffer(make([]byte, 256*1024), 4*1024*1024)
	writer := bufio.NewWriter(os.Stdout)

	prevFire := false
	for scanner.Scan() {
		raw := scanner.Bytes()
		if len(raw) == 0 {
			continue
		}
		var obs TickObs
		if err := json.Unmarshal(raw, &obs); err != nil {
			continue
		}
		if obs.Type == "end" {
			break
		}
		if obs.Type != "tick" {
			continue
		}

		act := BotAction{Round: obs.Round, Tick: obs.Tick}
		var me *TankObs
		for i := range obs.Tanks {
			if obs.Tanks[i].ID == obs.MyID {
				me = &obs.Tanks[i]
				break
			}
		}
		if me == nil || !me.Alive {
			prevFire = false
			b, _ := json.Marshal(act)
			writer.Write(b)
			writer.WriteByte('\\n')
			writer.Flush()
			continue
		}

		// Load observation into the zero-cheat simulator (supports trace_bullet_hit / probe_raw / step_n).
		_, _ = sim.LoadObsRaw(raw)

		// Optional team chat (teammates only; max 64 chars, >= 5 ticks cooldown).
		if me.Team != nil && obs.Tick == 0 {
			act.Say = "ready"
		}
		_ = obs.TeamMsgs

		var target *TankObs
		bestDist := 1e18
		for i := range obs.Tanks {
			t := &obs.Tanks[i]
			if !t.Alive || t.ID == obs.MyID {
				continue
			}
			if me.Team != nil && t.Team != nil && *me.Team == *t.Team {
				continue
			}
			d := math.Hypot(t.X-me.X, t.Y-me.Y)
			if d < bestDist {
				bestDist = d
				target = t
			}
		}

		if target != nil {
			// Pure-4399 angle: 0 deg = up (0, -1), clockwise positive.
			goalDeg := math.Mod(math.Atan2(target.X-me.X, -(target.Y-me.Y))*180.0/math.Pi+360.0, 360.0)
			diff := math.Mod(goalDeg-me.Angle+540.0, 360.0) - 180.0
			act.Left = diff < -6.0
			act.Right = diff > 6.0
			act.Forward = math.Abs(diff) < 40.0

			safeShot := false
			if math.Abs(diff) < 12.0 && !prevFire {
				scale := obs.Maze.Scale
				if scale <= 0 {
					scale = 64.0
				}
				rad := me.Angle * math.Pi / 180.0
				muzzle := 0.28125 * scale
				speed := 0.09 * scale
				if trRaw, err := sim.TraceBulletHitRaw(
					me.X+math.Sin(rad)*muzzle,
					me.Y-math.Cos(rad)*muzzle,
					math.Sin(rad)*speed,
					-math.Cos(rad)*speed,
					int32(obs.MyID), 60, 250,
				); err == nil {
					var tr TraceHitResp
					if json.Unmarshal(trRaw, &tr) == nil {
						safeShot = tr.HitTank == nil || *tr.HitTank != obs.MyID
					}
				}
			}
			act.Fire = safeShot
			if safeShot {
				act.Thought = "试射"
			} else {
				act.Thought = "接敌"
			}
			prevFire = safeShot
		} else {
			prevFire = false
		}

		b, _ := json.Marshal(act)
		writer.Write(b)
		writer.WriteByte('\\n')
		writer.Flush()
	}
}
"""

LUAJIT_STARTER = """-- Minimal zero-dependency LuaJIT starter bot wired to `sdk/tank_sim.dll` via FFI.
--
-- Run:
--   luajit templates/luajit/starter_bot.lua
--
-- When freezing a bot directory, copy `starter_bot.lua`, `sim_client.lua`, `json.lua`,
-- and `tank_sim.dll` into the same folder.

local src = debug.getinfo(1, "S").source
if src:sub(1, 1) == "@" then src = src:sub(2) end
local here = src:match("^(.*)[/\\\\]") or "."
package.path = here .. "/?.lua;" .. here .. "/../../sdk/?.lua;sdk/?.lua;" .. package.path

local json = require("json")
local SimClient = require("sim_client").SimClient

-- Construct & warm up native DLL once at process startup so tick 0 never pays cold-load latency.
local sim = SimClient.new()
sim:rules()

local prev_fire = false

for line in io.lines() do
  if line ~= "" then
    local ok_dec, obs = pcall(json.decode, line)
    if ok_dec and type(obs) == "table" then
      if obs.type == "end" then
        break
      elseif obs.type == "tick" then
        local out = {
          round = obs.round,
          tick = obs.tick,
          forward = false,
          backward = false,
          left = false,
          right = false,
          fire = false,
          thought = "",
        }
        local me = nil
        for _, t in ipairs(obs.tanks or {}) do
          if t.id == obs.my_id then
            me = t
            break
          end
        end
        if me and me.alive then
          sim:load_obs(line)
          if me.team ~= nil and obs.tick == 0 then
            out.say = "ready"
          end
          local _inbox = obs.team_msgs or {}

          local target, best_d = nil, 1e18
          for _, t in ipairs(obs.tanks or {}) do
            if t.alive and t.id ~= obs.my_id and (me.team == nil or t.team ~= me.team) then
              local dx, dy = t.x - me.x, t.y - me.y
              local d = math.sqrt(dx * dx + dy * dy)
              if d < best_d then
                best_d = d
                target = t
              end
            end
          end

          if target then
            -- Pure-4399 angle: 0 deg = up (0, -1), clockwise positive.
            local goal_deg = (math.deg(math.atan2(target.x - me.x, -(target.y - me.y))) + 360) % 360
            local diff = ((goal_deg - me.angle + 540) % 360) - 180
            out.left = diff < -6
            out.right = diff > 6
            out.forward = math.abs(diff) < 40

            local safe_shot = false
            if math.abs(diff) < 12 and not prev_fire then
              local scale = (obs.maze and obs.maze.scale) or 64
              local rad = math.rad(me.angle)
              local muzzle = 0.28125 * scale
              local speed = 0.09 * scale
              local tr = sim:trace_bullet_hit(
                me.x + math.sin(rad) * muzzle,
                me.y - math.cos(rad) * muzzle,
                math.sin(rad) * speed,
                -math.cos(rad) * speed,
                obs.my_id, 60, 250
              )
              safe_shot = tr.hit_tank ~= obs.my_id
            end
            out.fire = safe_shot
            out.thought = safe_shot and "试射" or "接敌"
            prev_fire = safe_shot
          else
            prev_fire = false
          end
        else
          prev_fire = false
        end
        io.write(json.encode(out) .. "\\n")
        io.flush()
      end
    end
  end
end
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
        if not f.is_file() or f.parent == out_dir / "bin" or f.suffix.lower() in (".exe", ".dll", ".so", ".dylib", ".wasm", ".bin", ".png", ".ttrep"):
            continue
        txt = f.read_text(encoding="utf-8", errors="ignore")
        for tok in forbidden_tokens:
            if tok in txt:
                raise RuntimeError(f"LEAKAGE AUDIT FAILED: token `{tok}` found in {f.relative_to(out_dir)}")


PAYLOAD = frozenset({
    ".gitignore", "README.md", "bin/tank_arena.exe",
    "sdk/tank_sim.dll", "sdk/tank_sim.h", "sdk/sim.wasm",
    "sdk/sim_client.py", "sdk/sim_client.js", "sdk/sim_client.rs",
    "sdk/sim_client.go", "sdk/sim_client.lua", "sdk/json.lua",
    "docs/BOT_SDK_4399.md", "docs/rules.json",
    "templates/node/starter_bot.js", "templates/node/bot.json",
    "templates/python/starter_bot.py", "templates/python/bot.json",
    "templates/rust/Cargo.toml", "templates/rust/bot.json",
    "templates/rust/src/main.rs", "templates/rust/src/protocol.rs", "templates/rust/src/sim_client.rs",
    "templates/cpp/starter_bot.cpp", "templates/cpp/bot.json", "templates/cpp/include/json.hpp",
    "templates/go/go.mod", "templates/go/main.go", "templates/go/sim_client.go", "templates/go/bot.json",
    "templates/luajit/starter_bot.lua", "templates/luajit/bot.json",
    "tools/_common.py", "tools/eval_4399_bot.py",
    "tools/weapon_drills.py", "tools/cricket_tournament.py", "tools/train_4399.py",
})
LINUX_PAYLOAD = (PAYLOAD - {"bin/tank_arena.exe", "sdk/tank_sim.dll"}) | {
    "bin/tank_arena", "sdk/libtank_sim.so",
}
MANIFEST = "SHA256SUMS"
# A training package also carries budget.json; the two tiers differ only in this file (T23).
BUDGET = "budget.json"
TIERS = {
    "saver": '{"tier":"saver","max_minutes":30,"max_parallel":4}\n',
    "free": '{"tier":"free"}\n',
}

# Beside the two tier folders on the branch (user-facing; never inside a package the AI gets).
BRANCH_README = """# 坦克动荡 Bot SDK（黑盒包，Windows x64 与 Linux x86-64）

Windows 使用根目录的 `省钱档/` 或 `自由档/`。Linux 使用 `linux/省钱档/` 或 `linux/自由档/`。同平台两个档位只差预算配置和相应的校验清单。

## Linux 快速上手

[下载 Linux 版及内置 Go 和 Zig 的离线便携包](https://github.com/SadlorMoon/tank-trouble-rust/releases/tag/sdk-saver-28min)。便携包解压后进入 `portable/`，运行 `./build.sh free` 编译自由档 Go 模板，省钱档使用 `./build.sh saver`。首次构建无需联网或另装 Go、GCC。训练脚本另需 Python 3。

使用普通包时，进入对应档位运行 `sha256sum -c SHA256SUMS`。若 ZIP 解压后丢失执行权限，先运行 `chmod +x bin/tank_arena`。正式训练前以 `./bin/tank_arena budget` 开表。Go 模板需要 cgo 与 C 编译器。

## 两档规则

- `省钱档/`：限时 30 分钟，从 AI 第一次用竞技场算起，到点后不能再开新局（正在跑的局会跑完）；局数不限，最多同时跑 4 局，不准开子代理。用来横向比较模型。开表后未满 28 分钟禁止交卷、提前结束或空等。持续复盘败局、改进策略并实测，记录每次尝试和结果，允许回退无收益的改动。期间可用 `full` 冻结候选。满 28 分钟后才可用 `best --version` 封版、报 `progress 100` 和提交成果。30 分钟后停止开新局，仍可从已冻结版本中选择最佳版本。
- `自由档/`：时间、局数、子代理都不限，竞技场只记账。

## Windows 使用方法

1. 把其中**一个**文件夹整个拷到一个全新的空目录（建议非 `Desktop` 的普通本地目录，例如 `C:\\tank-runs\\blind-xxx`）。
2. **开始前 0 秒开表（省钱档强烈建议）**：在发提示词给 AI 前，先在新目录里跑一次 `.\\bin\\tank_arena.exe budget` 正式写入 `ledger/clock.json` 开表，避免模型先离线写代码或调模拟器很久再第一次调用竞技场而多占墙钟时间。
3. 开一个全新的 AI 对话，把对应那一份提示词（主仓库 `docs/ROADMAP.md` 附录 A）整段发过去。不要把另一个文件夹、历史 Bot 或复测种子给 AI。
4. 看进度：双击这里的 `看进度.bat`。它打开一个页面，这台电脑上所有在跑的训练都在这一页里，开几个就排几格，每 10 秒自己刷新。黑窗口开着就一直更新，关掉就停；不开它也不影响训练。
5. 交上来以后在主仓库里跑一键复测：`python tools/retest_4399.py --bot <交上来的 bot 文件夹>`。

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
    if "bin/tank_arena" in payload:
        for name in ("bin/tank_arena", "sdk/libtank_sim.so"):
            with (directory / name).open("rb") as f:
                header = f.read(64)
            kinds = (2, 3) if name.startswith("bin/") else (3,)
            if (len(header) != 64 or header[:7] != b"\x7fELF\x02\x01\x01"
                    or int.from_bytes(header[16:18], "little") not in kinds
                    or header[18:20] != b"\x3e\x00"):
                raise ValueError(f"unexpected SDK executable format for {name}; expected Linux x86-64 ELF")
        return
    path = directory / "bin/tank_arena.exe"
    with path.open("rb") as f:
        header = f.read(64)
        if len(header) == 64 and header.startswith(b"MZ"):
            f.seek(int.from_bytes(header[60:64], "little"))
            if f.read(6) == b"PE\0\0\x64\x86":
                return
    raise ValueError("unexpected SDK executable format; expected Windows x64 PE")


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


def write_lf(path: Path, text: str) -> None:
    """Write UTF-8 text with canonical LF line endings so SHA256SUMS matches Git blobs on Windows."""
    path.write_bytes(text.replace("\r\n", "\n").encode("utf-8"))


def copy_lf(src: Path, dst: Path) -> None:
    """Copy a UTF-8 text file normalizing CRLF -> LF for reproducible SHA256SUMS."""
    dst.write_bytes(src.read_bytes().replace(b"\r\n", b"\n"))


def linux_text(text: str) -> str:
    text = "".join(line for line in text.splitlines(keepends=True)
                   if not line.startswith(("- Windows PowerShell", "//   MSVC cl")))
    text = "".join(line.split("Windows 下建议把训练包")[0] + "请在可写且允许执行的目录解压。\n"
                   if "Windows 下建议把训练包" in line else line for line in text.splitlines(keepends=True))
    for before, after in (
        ("Windows x64", "Linux x86-64"), ("tank_sim.dll", "libtank_sim.so"),
        ("compiled .exe", "compiled binary"), ("MinGW g++", "GNU g++"),
        ("-std=c++17 -static", "-std=c++17"), ("-o my_cpp_bot\n", "-o my_cpp_bot -ldl\n"),
        ("zero cgo", "cgo enabled"), ("syscall.NewLazyDLL", "dlopen"),
        ("**Windows 提示**", "**Linux 提示**"),
        ("若系统默认 `python` 指向 Microsoft Store 占位程序，请使用 `py -3` 或完整 Python 路径。", "请使用 `python3`。"),
        ('--source templates/python --cmd "python starter_bot.py"',
         '--source mybot --cmd "python3 bot.py"'),
        ("python tools/", "python3 tools/"), ("python templates/", "python3 templates/"),
        ("python bot.py", "python3 bot.py"), ("python example.py", "python3 example.py"),
        (".exe", ""), ('"python",', '"python3",'),
        ("零 cgo", "需要 cgo 和 C 编译器"), ("zero-cgo", "cgo"),
        ("纯标准库 `dlopen`", "`dlopen`"),
    ):
        text = text.replace(before, after)
    return text


def assemble(root: Path, out: Path, arena: Path | None = None,
             rules_arena: Path | None = None, tier: str | None = None, *,
             platform: str = "windows", native: Path | None = None) -> None:
    if platform not in ("windows", "linux"):
        raise ValueError("unsupported platform")
    linux = platform == "linux"
    if tier is not None and tier not in TIERS:
        raise ValueError(f"unsupported training tier: {tier}")
    name = "tank_arena" if linux else "tank_arena.exe"
    arena_exe = arena if arena is not None else root / "target" / "release" / name
    payload = (LINUX_PAYLOAD if linux else PAYLOAD) | ({BUDGET} if tier is not None else set())
    engine = root / "crates/tank_arena/assets/bots/engine.b64"
    if engine.is_file() and engine.read_bytes().strip()[:128] in arena_exe.read_bytes():
        raise ValueError("full game binary is not publishable; rebuild tank_arena --no-default-features")
    sim_wasm = root / "sdk" / "sim.wasm"
    sim_native_name = "libtank_sim.so" if linux else "tank_sim.dll"
    sim_native = native or (arena_exe.with_name("libtank_sim_wasm.so") if linux else root / "sdk" / sim_native_name)
    sim_header = root / "sdk" / "tank_sim.h"
    sim_client = root / "sdk" / "sim_client.py"
    sim_client_rs = root / "sdk" / "sim_client.rs"
    sim_client_go = root / "sdk" / ("sim_client_linux.go" if linux else "sim_client.go")
    sim_client_lua = root / "sdk" / "sim_client.lua"
    lua_json = root / "sdk" / "json.lua"
    cpp_json_hpp = root / "sdk" / "cpp" / "json.hpp"

    # 1. Binaries & language-agnostic zero-cheat physics simulator (native C-ABI + WASM)
    (out / "bin").mkdir(parents=True, exist_ok=True)
    shutil.copy2(arena_exe, out / "bin" / name)

    (out / "sdk").mkdir(parents=True, exist_ok=True)
    shutil.copy2(sim_native, out / "sdk" / sim_native_name)
    copy_lf(sim_header, out / "sdk" / "tank_sim.h")
    shutil.copy2(sim_wasm, out / "sdk" / "sim.wasm")
    copy_lf(sim_client, out / "sdk" / "sim_client.py")
    copy_lf(root / "sdk" / "sim_client.js", out / "sdk" / "sim_client.js")
    copy_lf(sim_client_rs, out / "sdk" / "sim_client.rs")
    copy_lf(sim_client_go, out / "sdk" / "sim_client.go")
    copy_lf(sim_client_lua, out / "sdk" / "sim_client.lua")
    copy_lf(lua_json, out / "sdk" / "json.lua")

    # 2. Docs, authoritative rules.json & README
    write_lf(out / "README.md", SDK_README.strip() + "\n")
    write_lf(out / ".gitignore", SDK_GITIGNORE)
    (out / "docs").mkdir(parents=True, exist_ok=True)
    raw_doc = (root / "docs" / "BOT_SDK_4399_指南.md").read_text(encoding="utf-8")
    write_lf(out / "docs" / "BOT_SDK_4399.md", sanitize_blackbox_doc(raw_doc))
    rules_proc = subprocess.run(
        [str(rules_arena or (out / "bin" / name)), "rules", "--json"],
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=True,
    )
    write_lf(out / "docs" / "rules.json", rules_proc.stdout.strip() + "\n")

    # 3. Standalone templates (Node.js, Python, Rust, C++, Go, LuaJIT — echoing round & tick)
    (out / "templates" / "node").mkdir(parents=True, exist_ok=True)
    write_lf(out / "templates" / "node" / "starter_bot.js", NODE_STARTER)
    write_lf(
        out / "templates" / "node" / "bot.json",
        '{"name":"NodeStarter","author":"Example","version":"1.0","color":"#4C769C",'
        '"command":["node","starter_bot.js"]}\n',
    )

    (out / "templates" / "python").mkdir(parents=True, exist_ok=True)
    write_lf(out / "templates" / "python" / "starter_bot.py", PYTHON_STARTER)
    # Only the bundled template and reviewed local command; no dynamic community catalog.
    write_lf(
        out / "templates" / "python" / "bot.json",
        '{"name":"PythonStarter","author":"Example","version":"1.0","color":"#4C769C",'
        '"command":["python","starter_bot.py"]}\n',
    )

    (out / "templates" / "rust" / "src").mkdir(parents=True, exist_ok=True)
    write_lf(out / "templates" / "rust" / "Cargo.toml", RUST_CARGO_TOML)
    write_lf(out / "templates" / "rust" / "src" / "protocol.rs", RUST_PROTOCOL_RS)
    copy_lf(sim_client_rs, out / "templates" / "rust" / "src" / "sim_client.rs")
    write_lf(out / "templates" / "rust" / "src" / "main.rs", RUST_MAIN_RS)
    write_lf(
        out / "templates" / "rust" / "bot.json",
        '{"name":"RustStarter","author":"Example","version":"1.0","color":"#C86B3C",'
        '"command":["./my_4399_bot.exe"]}\n',
    )

    (out / "templates" / "cpp" / "include").mkdir(parents=True, exist_ok=True)
    copy_lf(cpp_json_hpp, out / "templates" / "cpp" / "include" / "json.hpp")
    write_lf(out / "templates" / "cpp" / "starter_bot.cpp", CPP_STARTER)
    write_lf(
        out / "templates" / "cpp" / "bot.json",
        '{"name":"CppStarter","author":"Example","version":"1.0","color":"#5E8C61",'
        '"command":["./my_cpp_bot.exe"]}\n',
    )

    (out / "templates" / "go").mkdir(parents=True, exist_ok=True)
    write_lf(out / "templates" / "go" / "go.mod", GO_MOD)
    write_lf(out / "templates" / "go" / "main.go", GO_STARTER)
    copy_lf(sim_client_go, out / "templates" / "go" / "sim_client.go")
    write_lf(
        out / "templates" / "go" / "bot.json",
        '{"name":"GoStarter","author":"Example","version":"1.0","color":"#2D89A8",'
        '"command":["./my_go_bot.exe"]}\n',
    )

    (out / "templates" / "luajit").mkdir(parents=True, exist_ok=True)
    write_lf(out / "templates" / "luajit" / "starter_bot.lua", LUAJIT_STARTER)
    write_lf(
        out / "templates" / "luajit" / "bot.json",
        '{"name":"LuaJitStarter","author":"Example","version":"1.0","color":"#7A5EA8",'
        '"command":["luajit","starter_bot.lua"]}\n',
    )

    # 4. Evaluation tools (single-Laika benchmark baseline)
    (out / "tools").mkdir(parents=True, exist_ok=True)
    for tool_name in ("train_4399.py", "_common.py", "weapon_drills.py", "eval_4399_bot.py", "cricket_tournament.py"):
        raw_tool = (root / "tools" / "benchmarks" / tool_name).read_text(encoding="utf-8")
        cleaned_tool = sanitize_blackbox_doc(raw_tool).replace('opponent="dummy"', 'opponent="laika"')
        if linux:
            cleaned_tool = cleaned_tool.replace("python bot.py", "python3 bot.py")
        write_lf(out / "tools" / tool_name, cleaned_tool)

    # 5. Training tier (T23): the arena reads it for every game; absent = plain package.
    if tier is not None:
        write_lf(out / BUDGET, TIERS[tier])

    if linux:
        (out / "bin" / name).chmod(0o755)
        for relative in ("README.md", "docs/BOT_SDK_4399.md", "templates/cpp/starter_bot.cpp",
                         "templates/python/starter_bot.py", "templates/rust/src/main.rs",
                         "templates/go/main.go", "templates/luajit/starter_bot.lua",
                         "templates/python/bot.json", "templates/cpp/bot.json",
                         "templates/rust/bot.json", "templates/go/bot.json"):
            path = out / relative
            text = linux_text(path.read_text(encoding="utf-8"))
            if relative == "README.md":
                text = text.replace("python3 tools/train_4399.py full --run runs/sample",
                                    "# 先在 mybot/ 实现自己的 bot.py，复制 sdk/sim_client.py 和 sdk/libtank_sim.so 进去。"
                                    "官方模板原件不能直接参训。\npython3 tools/train_4399.py full --run runs/sample")
            write_lf(path, text)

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


def publish(root: Path, out: Path, arena: Path | None = None,
            rules_arena: Path | None = None, tier: str | None = None, *,
            platform: str = "windows", native: Path | None = None) -> None:
    # A sibling temporary directory keeps the final rename on the same volume.
    # Do not remove, overlay or clean a user's existing files (including .git).
    require_empty(out)
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out.parent, prefix=".sdk-stage-") as tmp:
        stage = Path(tmp) / "package"
        stage.mkdir()
        assemble(root, stage, arena, rules_arena, tier, platform=platform, native=native)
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


def build_release_arena(root: Path, target: str | None, platform: str = "windows") -> Path:
    linux = platform == "linux"
    if linux and target and target != "x86_64-unknown-linux-gnu":
        raise ValueError("expected x86_64-unknown-linux-gnu")
    if not linux and target and (not target.startswith("x86_64-") or "windows" not in target):
        raise ValueError("target triple must be a Windows x86_64 target")
    if not target and not sys.platform.startswith("linux" if linux else "win"):
        raise ValueError("cross compilation needs --target and a host --rules-arena")
    sysroot = subprocess.check_output([os.environ.get("RUSTC", "rustc"), "--print", "sysroot"],
                                      cwd=root, text=True).strip()
    env = remapped_env(root, dict(os.environ), Path(sysroot))
    cmd = ["cargo", "build", "--locked", "--release", "-p", "tank_arena", "--no-default-features"]
    if linux:
        cmd += ["-p", "tank_sim_wasm"]
    if target:
        cmd += ["--target", target]
    subprocess.run(cmd, cwd=root, env=env, check=True)
    directory = root / env.get("CARGO_TARGET_DIR", "target")
    return directory / (target or "") / "release" / ("tank_arena" if linux else "tank_arena.exe")


def main() -> int:
    parser = argparse.ArgumentParser(description="Assemble/verify a Windows or Linux x64 black-box SDK without touching git")
    parser.add_argument("--out", required=True, type=Path, help="New or empty output directory")
    parser.add_argument("--verify", action="store_true", help="Only verify an existing package and SHA256SUMS")
    parser.add_argument("--build", action="store_true", help="Build the Laika-only SDK CLI with path remapping before packaging")
    parser.add_argument("--platform", choices=("windows", "linux"), help="Target platform (default Windows, auto-detect on verify)")
    parser.add_argument("--native", type=Path, help="Native simulator library to package")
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
        platform = args.platform or "windows"
        if args.build:
            args.arena = build_release_arena(root, args.target, platform)
        if args.verify:
            verify(args.out)
            if args.platform and (args.out / "bin/tank_arena").exists() != (platform == "linux"):
                raise ValueError("SDK platform mismatch")
        else:
            publish(Path(__file__).resolve().parent.parent, args.out, args.arena, args.rules_arena,
                    args.tier, platform=platform, native=args.native)
    except (OSError, RuntimeError, ValueError, subprocess.CalledProcessError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    files = len(package_payload(args.out))
    print(f"Black-box SDK verified: {args.out} ({files} files + {MANIFEST})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
