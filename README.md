# TankTrouble Rust — 纯正 4399 v4.0 复刻与 Bot 对战平台

用纯 Rust 1:1 高保真复刻经典 4399 版《坦克动荡》（TankTrouble v4.0）：固定 25 Hz 确定性物理内核、原版 10 种武器与装备（普通弹/激光/破片/加特林/追踪/遥控/死光/地雷/护盾/蛮牛）、原版贴图与 30 条 WAV 音效，支持桌面端、网页/手机端跨端联机、16 人自定义编队大乱斗、`.ttrep` 回放与残局接管，以及黑盒 Bot SDK 赛博斗蛐蛐。

---

## 仓库目录地图（先看这里）

```text
tank-trouble-rust/
├── crates/            # Rust 核心源码（8 个 crate，详见下表）
├── launchers/         # Windows 一键启动脚本（经典/大乱斗/联机/网页/回放）
├── bots/              # 5 支零依赖纯 4399 Python Bot（含入门模板与 4 支大师 Bot）
├── web/               # 零构建网页/手机触控前端 + 预编译 tank_wasm.wasm
├── tools/             # 武器考场、镜像评测、锦标赛策展、WASM 构建与日志同步脚本
├── local_assets/      # 4399 原版完整贴图包与 30 条原版 WAV 音效
├── sample_replays/    # 精选 .ttrep 对局回放与清单
├── docs/              # Bot SDK 中文指南、验收总报告与完整开发对话归档
├── Cargo.toml         # Rust 工作区配置
└── AGENTS.md          # 仓库开发与构建规范
```

### 四个 Git 分支说明（日常开发只看 `main`）

| 分支 | 定位 | 关系 |
| --- | --- | --- |
| **`main`**（主线） | **纯净 4399 v4.0 唯一活跃开发分支** | 所有桌面端、服务端、Web/WASM、Laika 与玩法更新都在这里 |
| `sdk-blackbox` | 外部黑盒 Bot 分发分支（独立孤儿分支，不含 Rust 源码） | 由 `tools/publish_sdk_blackbox.py` 从 `main` 打包发布，不合并回 `main` |
| `dev-arena` | 历史非 4399 扩展实验线（RL / 天梯 / 魔改机制存档） | 历史归档分支，不合并回纯净 `main` |
| `perf/foundation` | 早期性能优化实验线（核心优化已并入 `main`） | 历史归档分支，不合并回 `main` |

---

## 8 个 Rust Crate 一览

| Crate | 职责 |
| --- | --- |
| `crates/tank_core` | 固定 25 Hz 确定性无头物理内核（迷宫、5 子步滑墙、21 探针、7 子步反弹、10 种原版武器/装备、第一波公平等距刷箱、3 秒余震） |
| `crates/tank_ai` | 原版手感 Laika AI（迷宫距离场、9 道具熟练运用、自定义多队防友伤与协同） |
| `crates/tank_net` | 桌面端、服务端与 Web 端共用的二进制联机协议 |
| `crates/tank_server` | 权威 25 Hz 多人联机 WebSocket + HTTP 统一服务器（异步 Bot 收集、WS 限流与慢客户端保护、断线重连） |
| `crates/tank_wasm` | 浏览器 WASM 引擎（供 `web/` 桌面与手机端调用） |
| `crates/tank_arena` | 无头 Bot SDK 竞技场 CLI、JSON-Lines 子进程桥与 `.ttrep` 回放编码器 |
| `crates/tank_debug_app` | 原生 Windows 桌面客户端（60/90/120/25 Hz 插值、大字号 HiDPI 主菜单、16P 编队、观战与残局接管） |
| `crates/tank_parity` | 对照原版 4399 Flash 行为的一致性校验工具 |

---

## 快速上手（Windows 一键脚本都在 `launchers/`）

### 1. 桌面端游玩 & 赛博斗蛐蛐观战
- **打开主菜单（全模式 / 1P~16P / 纯 AI 观战）**：双击 [`launchers/Start_4399_Classic.cmd`](launchers/Start_4399_Classic.cmd)
- **4 人混战观战**：双击 [`launchers/Start_4399_Cricket_Live.cmd`](launchers/Start_4399_Cricket_Live.cmd)
- **大乱斗混战 / 2v2 组队观战**：[`launchers/Start_4399_Cricket_Brawl.cmd`](launchers/Start_4399_Cricket_Brawl.cmd) / [`launchers/Start_4399_Cricket_2v2.cmd`](launchers/Start_4399_Cricket_2v2.cmd)
- **`.ttrep` 回放与一键残局接管**：双击 [`launchers/Start_4399_Replay.cmd`](launchers/Start_4399_Replay.cmd)（或把任意 `.ttrep` 文件拖到脚本图标上）

### 2. 联机开服 & 网页/手机端游玩
- **单端口统一联机 + 网页服（推荐，默认 `:11111`）**：双击 [`launchers/Start_4399_WebServer_11111.cmd`](launchers/Start_4399_WebServer_11111.cmd)
- **独立联机权威服（`:18080`）**：双击 [`launchers/Start_4399_Server.cmd`](launchers/Start_4399_Server.cmd)
- **桌面端直连房间**：双击 [`launchers/Start_4399_Online.cmd`](launchers/Start_4399_Online.cmd)（可选参数：`ws://IP:18080 房间名 昵称`）
- **纯本地静态网页服（`:8080`）**：双击 [`launchers/Start_4399_Web.cmd`](launchers/Start_4399_Web.cmd)

### 3. 常用开发与 Bot 评测命令

```bash
# 全工作区测试（含纯 4399 黄金哈希与服务端集成测试）
cargo test --workspace

# 直接运行桌面端（120Hz 插值，按 Esc 呼出主菜单）
cargo run --release -p tank_debug_app -- --120hz

# 重建前端 WASM 并覆盖 web/tank_wasm.wasm
tools\build_wasm.cmd

# 10 项原版武器/装备专项考场 & 镜像评测
python tools/weapon_drills.py --bot "cmd:python bots/master_4399_bot.py" --fast
python tools/eval_4399_bot.py --bot "cmd:python bots/master_4399_bot.py" --seeds 10
python tools/cricket_tournament.py
```

- **Bot SDK 接入指南**：[`docs/BOT_SDK_4399_指南.md`](docs/BOT_SDK_4399_指南.md)
- **零依赖 Python Bot**：[`bots/starter_4399_bot.py`](bots/starter_4399_bot.py)（入门模板）、[`bots/master_4399_bot.py`](bots/master_4399_bot.py)（全武器大师）、[`bots/sniper_4399_bot.py`](bots/sniper_4399_bot.py)、[`bots/rusher_4399_bot.py`](bots/rusher_4399_bot.py)、[`bots/trapper_4399_bot.py`](bots/trapper_4399_bot.py)

---

## 常用键位速查

| 场景 | 快捷键 |
| --- | --- |
| **本地对战** | **P1**：方向键 + `M`（或单人自动匹配） / **P2**：`WASD` + `Space`/`Q` / **P3**：鼠标 + 左键 |
| **全局控制** | `Esc` 主菜单 · `F4` 切换 60/90/120/25Hz · `R` 重开回合 · `U` 静音 · `V` 原版贴图/矢量切换 · `1`–`0`/`C`/`P` 沙盒调武器/刷箱/探针 |
| **观战 & 回放** | `L` 名称与思考气泡 · `X` 弹道轨迹 · `Space` 暂停 · `←`/`→` 微调帧 · `[`/`]` 调速 · `G` **一键残局接管** · `Backspace` 返回回放 |
| **联机大厅** | `B` 添加 Laika AI · `Enter` / `Space` 房主开局 |
