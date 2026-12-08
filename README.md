# TankTrouble Rust — 纯正 4399 v4.0 复刻、社区 Mod 与 Bot 对战平台

用纯 Rust 1:1 高保真复刻经典 4399 版《坦克动荡》（TankTrouble v4.0）：固定 25 Hz 确定性物理内核、原版 10 种武器与装备（普通弹/激光/破片/加特林/追踪/遥控/死光/地雷/护盾/蛮牛）、原版贴图与 30 条 WAV 音效；采用**单一统一前端（HTML5 Canvas + WASM）+ 原生 Windows WebView2 桌面壳 `tank_desktop.exe`**，支持 PC 桌面/浏览器/手机触控跨端联机、16 人自定义编队大乱斗、`.ttrep` 回放与残局接管、MC 式文件夹社区 Mod（皮肤/音效/地图/声明式特效/Bot），以及黑盒 Bot SDK 赛博斗蛐蛐。

---

## 仓库目录地图（先看这里）

```text
tank-trouble-rust/
├── crates/            # Rust 核心工作区（8 个精简 crate，详见下表）
├── web/               # 唯一跨端前端（模块化 js/ + 4399 贴图/特效引擎 + tank_wasm.wasm）
├── mods/              # MC 式文件夹社区 Mod（skins/ sounds/ maps/ vfx/ bots/ + 模板与示例）
├── launchers/         # Windows 一键启动脚本（桌面客户端 / 局域网开房 / 独立联机服）
├── bots/              # 统一 Python Bot 引擎 (_engine_4399.py) + 4 个薄入口 + 入门模板
├── tools/             # 构建/打包/日志同步脚本（离线 Bot 评测脚本归档在 tools/benchmarks/）
├── local_assets/      # 4399 原版内置默认贴图包与 30 条原版 WAV 音效
├── sample_replays/    # 精选 .ttrep 对局回放与清单
├── docs/              # Bot SDK 中文指南、验收总报告与完整开发对话归档
├── Cargo.toml         # Rust 工作区配置
└── AGENTS.md          # 仓库开发与构建规范
```

---

## 8 个 Rust Crate 一览

| Crate | 职责 |
| --- | --- |
| `crates/tank_core` | 固定 25 Hz 确定性物理内核（迷宫 & 自定义地图、10 种原版武器/装备、只读 `SimEvent` 事件流、`.ttrep` 回放） |
| `crates/tank_ai` | 原版手感 Laika AI（迷宫距离场、9 道具熟练运用、自定义多队防友伤与协同） |
| `crates/tank_net` | 客户端、服务端与 WASM 共用的二进制联机协议（含自定义地图自动下发） |
| `crates/tank_server` | 权威 25 Hz 多人联机 WebSocket + HTTP 统一服务器 + `mods/` 热扫描与分发 + 异步 Bot 宿主 |
| `crates/tank_wasm` | 浏览器 WASM 引擎（供 `web/` 桌面壳、PC 浏览器与手机端统一调用） |
| `crates/tank_desktop` | 原生 Windows WebView2 桌面壳（进程内嵌入 `tank_server`，双击即开无地址栏窗口、关窗零残留） |
| `crates/tank_arena` | 无头 Bot SDK 竞技场 CLI、JSON-Lines 子进程桥与内嵌 Bot 打包引擎 |
| `crates/tank_parity` | 对照原版 4399 Flash 行为的一致性校验工具 |

---

## 快速上手（Windows 一键脚本都在 `launchers/`）

### 1. 桌面原生客户端 & 联机开服
- **打开原生桌面客户端（推荐，独立 WebView2 窗口）**：双击 [`launchers/Start_4399_Classic.cmd`](launchers/Start_4399_Classic.cmd)（或直接运行 `target\release\tank_desktop.exe`）
- **桌面端 + 局域网联机房（好友浏览器直连 `:8080`）**：双击 [`launchers/Start_4399_Online.cmd`](launchers/Start_4399_Online.cmd)
- **公网/独立单口联机服（`:11111` / `:18080` / `:8080`）**：[`launchers/Start_4399_WebServer_11111.cmd`](launchers/Start_4399_WebServer_11111.cmd) / [`launchers/Start_4399_Server.cmd`](launchers/Start_4399_Server.cmd) / [`launchers/Start_4399_Web.cmd`](launchers/Start_4399_Web.cmd)

### 2. MC 式文件夹 Mod 系统（详见 [`mods/README.md`](mods/README.md)）
将社区资源包拖入 `mods/` 对应子目录，在游戏主菜单 **「模组 Mod」** 标签页点击 **「刷新扫描」** 即可实时热切换（缺省贴图/音效/特效自动回退 4399 原版，自定义地图联机时由房主自动下发给全房玩家）：
- `mods/skins/<id>/` — 皮肤贴图包（支持缺图 fallback 默认包）
- `mods/sounds/<id>/` — 音效包（支持缺音 fallback 默认包）
- `mods/maps/<id>/map.json` — 自定义迷宫地图（内置示例 `crossroads` + 菜单内自带可视化地图编辑器）
- `mods/vfx/<id>/vfx.json` — 基于 `SimEvent` 的声明式特效包（内置示例 `neon_arcade`）
- `mods/bots/<id>/bot.json` — 标准 stdio 外部机器人

### 3. 常用开发与 Bot 评测命令

```bash
# 全工作区测试（含纯 4399 黄金哈希、自定义地图联机同步、Mod 发现与桌面壳单测）
cargo test --workspace

# 直接运行原生桌面壳（F11 全屏，Esc 呼出主菜单）
cargo run --release -p tank_desktop

# 重建前端 WASM 并同步覆盖 web/tank_wasm.wasm
tools\build_wasm.cmd

# 10 项原版武器/装备专项考场 & 镜像评测
python tools/benchmarks/weapon_drills.py --bot "cmd:python bots/master_4399_bot.py" --fast
python tools/benchmarks/eval_4399_bot.py --bot "cmd:python bots/master_4399_bot.py" --seeds 10
python tools/benchmarks/cricket_tournament.py
```

- **Bot SDK 接入指南**：[`docs/BOT_SDK_4399_指南.md`](docs/BOT_SDK_4399_指南.md)
- **四个 Git 分支**：`main`（唯一纯净 4399 活跃主线）、`sdk-blackbox`（黑盒 Bot 分发分支）、`dev-arena` / `perf/foundation`（历史归档分支）。

---

## 常用键位速查

| 场景 | 快捷键 |
| --- | --- |
| **本地对战** | **P1**：方向键 + `M`（或单人自动匹配） / **P2**：`WASD` + `Space`/`Q` / **P3**：鼠标 + 左键 |
| **全局控制** | `Esc` 主菜单 · `F11` 原生全屏 · `R` 重开回合 · `U` 静音 · `V` 原版贴图/矢量切换 · `P` 碰撞探针与地雷触发圈 |
| **观战 & 回放** | `L` 名牌模式 · `X` 弹道轨迹 · `Space` 暂停 · `←`/`→` 微调帧 · `[`/`]` 调速 · `G` **一键残局接管** |
