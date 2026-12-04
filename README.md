# TankTrouble Rust · 4399 高保真物理内核 & AI 竞技场

> **4399 v4.0 比特级确定性 Rust 无头物理内核 · 2~16 车 AI“赛博斗蛐蛐”竞技场 · 人机公平对抗 & 权威联机 · 跨平台（Windows 120Hz / Web WASM PWA / Android APK）**

本项目以纯 Rust 完整复刻经典 4399 Flash v4.0《坦克动荡》（TankTrouble）核心手感（固定 `25 Hz` 逻辑步长、5 子步贴墙顺滑纠偏、7 子步试探反弹、全 7 种正式武器 + 护盾/蛮牛 + 1:1 原版 `Laika` AI），并在此基线上拓展为面向 **AI 代码对战、实时大模型指挥、强化学习自博弈、四赛道防作弊天梯与多人联机** 的全开源竞技平台。

---

## 核心愿景与特性一览

* **4399 v4.0 确定性内核（`tank_core`）**：逻辑与渲染彻底解耦，强制纯 Rust `libm` 双精度数学与 `SplitMix64` 确定性随机源，在 Windows / Linux / macOS / WebAssembly / Android 上实现**比特级一致仿真**。
* **AI“赛博斗蛐蛐”观战竞技场（`2..=16` 车）**：突破原版人数与尺寸上限，支持 `8×6` ~ `32×24` 大迷宫、全友伤（`Full`）、多命制、左右/中心对称迷宫、战术空投、缩圈毒圈与 16 色弹体/道具同色追踪，配合 120Hz `tiny-skia` 抗锯齿画面、右上角 Kill Feed 与 AI 头顶 **CoT 思考气泡**。
* **公平人机对抗与权威联机**：所有真人（键盘 / 鼠标 / 手机虚拟摇杆）与所有 AI（Laika / 黑盒 SDK Bot / LLM / RL 策略）共享同一 5 键输入空间与 **`10° / tick`** 转向速率上限；联机采用**模式 A 本地 Bot 桥接**（服务端 0 外部 AI 算力，16 车同局仅 `~0.44 Mbps`）。
* **四赛道防作弊天梯 & 一键残局接管**：基于确定性 `.ttrep` 回放从零逐帧重放验真，绝不信任客户端上报比分；任意回放帧支持一键分叉接管（Endgame Fork Challenge），亲自下场挑战 AI 名局。
* **真跨平台**：原生 120Hz Windows 桌面端、零 CLI 依赖 `~537 KB` WebAssembly PWA 网页/手机端，以及开箱即用的 Capacitor 6（Android APK）与 Tauri v2（跨平台轻量桌面包）脚手架。

---

## Workspace Crate 全景地图（11 Crates）

| Crate | 路径 | 职责摘要 |
| --- | --- | --- |
| **`tank_core`** | [`crates/tank_core`](crates/tank_core) | 25Hz 确定性物理与迷宫引擎、全 7 特武 + 护盾/蛮牛、Wave A 扩展规则（多命/对称/空投/毒圈/电弧护盾）、`TeamPingBoard`、`TTST v2` 二进制状态编解码 |
| **`tank_ai`** | [`crates/tank_ai`](crates/tank_ai) | 原版 4399 `LaikaBot` 战术 AI 与 `WorldThreats` 同帧多车共享威胁场加速 |
| **`tank_net`** | [`crates/tank_net`](crates/tank_net) | 零第三方依赖 `TT v1` 极简二进制帧协议（1 字节/车/帧 + `NetPing` + 失步校验 + 快照同步），同时兼容 Native 与 WASM |
| **`tank_arena`** | [`crates/tank_arena`](crates/tank_arena) | 无头多 Seed 并发竞技场 CLI、`SubprocessBot` 黑盒 SDK v2 沙盒调度、`.ttrep` 回放与 `.telemetry.json`（含阵亡前 2 秒 `pre_death_2s` 快照）导出 |
| **`tank_ladder`** | [`crates/tank_ladder`](crates/tank_ladder) | 四赛道 Glicko-2 评分系统、官方 `Laika (1500)` 锚点镜像换边守门员试炼、`.ttrep` 从零重放防作弊验真 CLI |
| **`tank_rl`** | [`crates/tank_rl`](crates/tank_rl) | 无锁多线程批量模拟环境 `VecEnv`、128 维结构化特征 + 18 离散动作、纯 Rust 2 层 MLP 策略（`PolicyWeights`）与 ES 自博弈训练器 |
| **`tank_server`** | [`crates/tank_server`](crates/tank_server) | 25Hz 权威多房间 WebSocket 联机服 + 同端口字节窥探 HTTP/1.1 REST API（天梯榜单、回放托管、在线验真） |
| **`tank_wasm`** | [`crates/tank_wasm`](crates/tank_wasm) | 零 `wasm-pack` 依赖的 `extern "C"` 线性内存 WASM 引擎（`web/tank_wasm.wasm`），统一驱动浏览器本地对战、回放工坊与 WebSocket 联机 |
| **`tank_debug_app`** | [`crates/tank_debug_app`](crates/tank_debug_app) | 120Hz `tiny-skia` 原生桌面端、4 套声明式主题（`F6`）、辅助透视层（`V`）、回放工坊 & `G` 键残局接管、模式 A 联机本地 Bot 桥 |
| **`tank_parity`** | [`crates/tank_parity`](crates/tank_parity) | 4399 Flash 导出 JSON 场景适配器与逐帧行为对拍回归器 |
| **`tank_bench`** | [`crates/tank_bench`](crates/tank_bench) | 6/6 项 FNV-1a 64 位比特级黄金哈希守卫、全局内存分配计数与热循环吞吐基准 |

---

## 快速开始矩阵（一键脚本 & CLI 示例）

> **环境要求**：Rust Stable 工具链（Windows 建议 `stable-x86_64-pc-windows-gnu` 或 MSVC）；运行 Python 示例 Bot / Web 静态服务 / LLM 桥接需 Python 3.9+（**全部零第三方 Python 依赖**）。  
> **中文路径保护**：所有 `.cmd` 脚本均默认设置纯 ASCII 的 `CARGO_TARGET_DIR=%LOCALAPPDATA%\tank-trouble-arena-target`，防止仓库位于中文目录时 MinGW 链接器报错。

### 一键启动器速查表（Windows）

| 场景 | 一键脚本 | 功能说明 |
| --- | --- | --- |
| 桌面 120Hz 竞技场 | [`Start_TankArena.cmd`](Start_TankArena.cmd) | 启动全屏 120Hz 混编对战（支持拖拽 `.ttrep` 文件直接打开回放） |
| 6v2 实时团战观战 | [`Start_6v2_Live.cmd`](Start_6v2_Live.cmd) | 3×Striker + 3×Support（红队）vs 2×Laika（蓝队）120Hz 实时团战 |
| 6v2 回放工坊 | [`Start_6v2_Replay.cmd`](Start_6v2_Replay.cmd) | 打开内置示例 `.ttrep` 回放，支持变速、拖动、透视与 `G` 键残局接管 |
| 权威联机服务端 | [`Start_Net_Server.cmd`](Start_Net_Server.cmd) | 启动 `0.0.0.0:18080` WebSocket + HTTP REST 联机与天梯回放服 |
| 桌面联机客户端 | [`Start_Net_Client.cmd`](Start_Net_Client.cmd) | 120Hz 桌面端接入联机房间（支持传入 `<ws_url> <room> <name>`） |
| Web WASM & 手机 PWA | [`Start_Web_Client.cmd`](Start_Web_Client.cmd) | 启动 `http://127.0.0.1:8080` 网页客户端，支持手机局域网直连与触控摇杆 |
| 天梯守门员试炼 | [`Start_Ladder_Gatekeeper.cmd`](Start_Ladder_Gatekeeper.cmd) | 用 `striker_bot.py` 挑战官方 `Laika (1500)` 镜像 BO4 试炼并更新榜单 |
| 实时 LLM 大模型对战 | [`Start_LLM_Match.cmd`](Start_LLM_Match.cmd) | 启动 120Hz 实况对局：LLM 指挥官（支持 `--mock` 免 Key 或真实 API）vs Laika，带 CoT 思考气泡 |
| 多线程 RL 基准与训练 | [`Start_RL_Bench.cmd`](Start_RL_Bench.cmd) | 运行 `tank_rl` 32 环境多线程 `VecEnv` 吞吐压测 + 3 代快速自博弈演示训练 |

---

### 1. 经典 4399 与 120Hz 扩展规则竞技场

```powershell
# 启动 6v2 实时团队战（一键脚本）
.\Start_6v2_Live.cmd

# 启用 Wave A 新规则：3 条命 + 左右对称迷宫 + 战术空投 + 500 tick 缩圈 + 霓虹赛博主题
cargo run --release -p tank_debug_app -- --120hz --labels ^
  --arena 6 --human --mouse ^
  --lives 3 --symmetry mirrorx --airdrop --storm 500 ^
  --theme neon_cyber
```

更多可选规则参数：`--symmetry point180`（180° 中心对称）、`--mine-limit 3`、`--mine-ttl 750`、`--delay 4`（人机反应延迟对齐）、`--super-overlay`（开启观战 2 次弹射辅助透视层）。

---

### 2. 残局接管（Endgame Fork）、辅助透视层与声明式主题

* **残局接管（Endgame Fork Challenge）**：
  * **桌面端回放工坊**（`Start_6v2_Replay.cmd`）：使用 `Space` 暂停、左右方向键单帧步进、`[` / `]` 切换 `0.25x~4x` 倍速或拖动底栏进度条定位到精彩残局，按下 **`G`** 即可在当前帧一键分叉接管目标坦克亲自迎战 `Laika`，结束后可随时返回原回放。
  * **Web WASM 端**：在“回放工坊”标签载入 `.ttrep` 文件，任意帧点击「**残局接管**」按钮无缝切入本地可玩对局，支持一键「↩ 返回原回放」。
* **超级辅助图层（Super Overlay）**：桌面端按 **`V`** 切换皮肤/辅助透视模式（或启动时传入 `--super-overlay`），Web 端在回放/观战模式点击顶部「辅助图层」显示 2 次墙壁反弹预测瞄准线。
* **即时切换声明式主题**：桌面端按 **`F6`** 循环切换 `themes/` 下的 4 套主题（`classic_4399` / `neon_cyber` / `tactical_blueprint` / `esports_contrast`），或通过 `--theme <id>` 指定。

---

### 3. 在线多人联机与模式 A 本地 Bot 桥接

```powershell
# 1) 启动权威联机 + HTTP REST 服务器（默认端口 18080，可选开启自动录屏）
.\Start_Net_Server.cmd --record-replays

# 2) 真人桌面端接入（房主在大厅按 B 添加 Laika，按 Enter/Space 开局，R 重开）
.\Start_Net_Client.cmd ws://127.0.0.1:18080 lobby Alice

# 3) 模式 A：将本机外部 Python/Rust Bot 无缝桥接到远程联机房间（服务端 0 AI 算力）
cargo run --release -p tank_debug_app -- --120hz --labels ^
  --connect ws://127.0.0.1:18080 --room lobby --name StrikerBot ^
  --bot "python tools/sample_bots/striker_bot.py"
```

---

### 4. Web WASM 网页端、移动端触控摇杆与 PWA

```powershell
# 启动零依赖本地 HTTP 服务（自动检查并在缺失时编译 web/tank_wasm.wasm）
.\Start_Web_Client.cmd
```

* **桌面浏览器**：打开 `http://127.0.0.1:8080`，内置「本地对战 vs Laika」「在线联机 WS」「回放工坊 `.ttrep`」「天梯榜单」四大标签页。
* **手机局域网直连**：同一 Wi-Fi 下手机访问 `http://<电脑局域网IP>:8080`，默认启用**左侧全向虚拟摇杆（严格按 `10°/tick` 映射）+ 右侧开火键 + 触感震动**，也可在顶栏一键切换「经典五按键」布局，并支持添加到主屏幕作为离线 PWA 全屏运行。
* **Android APK / 轻量桌面打包**：参见 [`packaging/README_PACKAGING.md`](packaging/README_PACKAGING.md)（已内置 Capacitor 6 与 Tauri v2 完整配置）。

---

### 5. 四赛道天梯、守门员试炼与回放验真 API

天梯按公平维度划分为 4 条独立赛道：`classic-human`、`code-bot-ffa`、`human-ai-mixed`（自动强制 `delay >= 4`）、`team-arena`，并内置官方 **`Laika (1500)`** 基准锚点。

```powershell
# 一键运行 Striker Bot 对战官方 Laika 1500 的镜像换边 BO4 守门员试炼
.\Start_Ladder_Gatekeeper.cmd

# 手动验真任意 .ttrep 回放并结算写入天梯
cargo run --release -p tank_ladder -- verify match.ttrep --track code-bot-ffa --store data/ladder/ladder.json --record

# 查看全部赛道榜单与最近已验真战绩
cargo run --release -p tank_ladder -- show --store data/ladder/ladder.json
```

**服务端同端口 HTTP REST API（默认 `http://127.0.0.1:18080`）**：
* `GET /api/health` — 服务状态、活跃房间与回放统计
* `GET /api/ladder?track=code-bot-ffa` — 读取指定赛道或全赛道 Glicko-2 榜单 JSON
* `GET /api/replays` 与 `GET /api/replays/<id>` — 获取服务端录制的 `.ttrep` 列表与原文
* `POST /api/verify-replay` — 上传 `.ttrep` 文本进行服务端从零重放验真并入榜

---

### 6. 实时 LLM 大模型战术竞技场

[`tools/llm_agent_bridge.py`](tools/llm_agent_bridge.py) 采用**异步双线程解耦架构**（主线程 25Hz 本地微操 + 后台线程约 400ms 调用大模型下发宏观战术计划与中文 CoT 思考弹幕），绝不因 HTTP 延迟卡顿物理帧。

```powershell
# 零 API Key 一键开赛（自动检测环境变量中的 Key；未配置时使用内置 --mock 智能战术指挥）
.\Start_LLM_Match.cmd

# 接入真实大模型（支持 openai / deepseek / gemini / ollama / custom，零第三方依赖）
$env:DEEPSEEK_API_KEY = "sk-..."
cargo run --release -p tank_debug_app -- --120hz --labels ^
  --seat "bot:python tools/llm_agent_bridge.py --provider deepseek --model deepseek-chat@red" ^
  --seat "laika@blue"

# 或直连本机 Ollama 开源模型（无需 Key）
cargo run --release -p tank_debug_app -- --120hz --labels ^
  --seat "bot:python tools/llm_agent_bridge.py --provider ollama --model qwen2.5:7b@red" ^
  --seat "laika@blue"
```

---

### 7. 高吞吐强化学习 `VecEnv` 与自博弈训练

`tank_rl` 提供无锁多线程批量模拟环境 `VecEnv`（128 维结构化特征 `RL_FEAT_DIM` + 18 离散动作 `RL_ACTION_COUNT`），配合纯 Rust 2 层 MLP 策略（单步推理 `< 0.05 ms/tick`）：

```powershell
# 一键运行 32 并行环境吞吐基准 + 3 代快速 ES 自博弈训练演示
.\Start_RL_Bench.cmd

# 自定义多线程吞吐基准
cargo run --release -p tank_rl -- bench --envs 32 --threads 4 --ticks 300

# 运行纯 Rust 进化策略自博弈训练并导出 PolicyWeights JSON
cargo run --release -p tank_rl -- train --generations 10 --pop 8 --envs 16 --threads 4 --ticks 150 --out data/rl/policy.json

# 离线评测权重胜率，或直接将训练好的 MLP 作为 Bot SDK v2 参赛程序挂载进竞技场 / 天梯
cargo run --release -p tank_rl -- eval --weights data/rl/policy.json --envs 16 --threads 4 --ticks 300
cargo run --release -p tank_debug_app -- --120hz --labels --seat "bot:tank_rl serve-bot --weights data/rl/policy.json@red" --seat "laika@blue"

# 使用 Python/PyTorch 端到端训练与评测示例脚本（通过 `tank_rl bridge` JSON-Line IPC 驱动 Rust VecEnv）
python tools/rl_train_example.py
```

---

## 竞技公平与 4399 确定性守卫

本项目在引擎底层与 CI 测试中强约束 5 条不可逾越的红线：

1. **6/6 FNV-1a 64 位黄金哈希守卫**：[`crates/tank_bench/tests/determinism_golden.rs`](crates/tank_bench/tests/determinism_golden.rs) 覆盖经典 2P、4P/16P 全武器、Laika 2P/8P 及 `WorldThreats` 共享等价性共 6 项比特级断言，确保重构与优化零行为漂移。
2. **纯 Rust `libm` 跨平台一致**：`tank_core::det_math` 统一走纯 Rust `libm` 双精度实现，消除 Windows / Linux / macOS / WASM 三角函数 ULP 差异。
3. **隐身地雷 `visible_for` 战争迷雾**：未显形的敌方隐身地雷与 PRNG 种子在协议与观测构造层即被严格裁剪，防止外部 Bot 或联机透视。
4. **声明式只读主题（`themes/*.json`）**：主题配置仅改变渲染层色板与发光表现，绝不触碰碰撞几何、武器参数或帧步进。
5. **全输入源 `10° / tick` 等价性**：键盘、桌面鼠标模式（`mouse_to_tank_input`）、手机触控摇杆与一切 AI 均统一解码为 5 键 `TankInput`，严禁超速率瞬时转身。

---

## 开发者验证与延伸文档

```powershell
# 完整工作区单元测试（含 6/6 确定性黄金哈希回归）
cargo test --workspace

# 专项运行 6/6 黄金哈希守卫与性能基准
cargo test -p tank_bench --test determinism_golden
cargo run --release -p tank_bench

# 外置黑盒 Bot 合规体检与多 Seed 并发评测
python tools/verify_bot.py --bot "python tools/sample_bots/striker_bot.py"
python tools/eval_bot.py --bot "python tools/sample_bots/striker_bot.py" --mode vs-laika --tanks 4 --rounds 6 --seeds 101,202,303
```

### 文档索引
* [系统架构、协议格式与防作弊技术指南 (`docs/ARCHITECTURE.md`)](docs/ARCHITECTURE.md)
* [黑盒战斗程序开发指南 (`docs/BOT_SDK_黑盒开发指南.md`)](docs/BOT_SDK_黑盒开发指南.md)
* [跨平台打包与分发指南 (`packaging/README_PACKAGING.md`)](packaging/README_PACKAGING.md)
* [AI 竞技场架构规划 (`docs/AI竞技场架构规划.md`)](docs/AI竞技场架构规划.md)
* [4399 原版源码对照目录 (`core_4399/`)](core_4399/)
