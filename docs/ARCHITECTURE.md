# TankTrouble Rust 系统架构与协议技术指南

本文档系统阐述 **TankTrouble Rust (`dev-arena`)** 的整体分层架构、11 个 Workspace Crate 的边界职责、跨端通信与存储格式规范，以及支撑四赛道天梯与联机对抗的**跨平台比特级确定性防作弊模型**。

---

## 1. 端到端系统架构图

```mermaid
flowchart TB
    subgraph CORE["权威确定性仿真层（零平台依赖 · Pure Rust + libm）"]
        TC["tank_core\n25Hz 物理 / 5子步移动 / 7子步反弹\n7特武+护盾+蛮牛+空投+毒圈\nTTST v2 二进制快照 state_codec"]
        TAI["tank_ai\n4399 原版 LaikaBot\nWorldThreats 共享威胁缓存"]
        TNET["tank_net\nTT v1 极简二进制帧协议\n1字节/车/帧 + NetPing"]
        TC --> TAI
        TC --> TNET
    end

    subgraph ARENA["无头竞技 · 天梯验真 · RL 训练层"]
        TAR["tank_arena\n无头多Seed并发对局\nSubprocessBot SDK v2 (JSON-Lines)\n.ttrep 回放 & .telemetry.json (pre_death_2s)"]
        TLAD["tank_ladder\n四赛道 Glicko-2 + Laika 1500 锚点\n镜像换边守门员试炼\n.ttrep 从零逐帧验真"]
        TRL["tank_rl\n无锁多线程 VecEnv\n128维特征 + 18离散动作\n纯Rust 2层MLP (PolicyWeights) ES自博弈"]
        TC --> TAR
        TAI --> TAR
        TC --> TLAD
        TAR --> TLAD
        TC --> TRL
        TAI --> TRL
    end

    subgraph ONLINE["网络服务层（单端口双协议）"]
        TSRV["tank_server\n25Hz 权威房间 WebSocket\n同端口字节窥探 HTTP/1.1 REST API\n/api/health · /api/ladder · /api/replays · /api/verify-replay"]
        TC --> TSRV
        TAI --> TSRV
        TNET --> TSRV
        TLAD --> TSRV
    end

    subgraph CLIENTS["表现层与跨平台客户端（逻辑与渲染严格解耦）"]
        TAPP["tank_debug_app\n120Hz tiny-skia 原生桌面端\n声明式 themes/*.json · 辅助透视层\n回放工坊 & G键残局接管 · 模式A本地Bot桥"]
        TWASM["tank_wasm + web/\n零CLI依赖 extern C WASM (~537KB)\nCanvas2D + 移动端虚拟摇杆/五键 PWA\n残局接管 & 天梯网页看板"]
        LLM["tools/llm_agent_bridge.py\n异步双线程 LLM 宏观指挥 + 25Hz 本地微操\nCoT 思考气泡 (--mock/OpenAI/DeepSeek/Gemini/Ollama)"]
        PACK["packaging/\nCapacitor 6 Android APK\nTauri v2 轻量桌面包"]

        TC --> TAPP
        TAI --> TAPP
        TNET --> TAPP
        TAR --> TAPP
        LLM -.->|"Stdio JSON-Lines"| TAR
        LLM -.->|"Stdio JSON-Lines"| TAPP

        TC --> TWASM
        TAI --> TWASM
        TNET --> TWASM
        TWASM --> PACK
    end

    subgraph QA["质量守卫与性能回归层"]
        TPAR["tank_parity\n4399 Flash JSON 场景对拍"]
        TBEN["tank_bench\n6/6 FNV-1a 黄金哈希守卫\n零热分配计数与吞吐压测"]
        TC --> TPAR
        TC --> TBEN
        TAI --> TBEN
    end

    TAPP <-->|"WebSocket (TT v1)"| TSRV
    TWASM <-->|"WebSocket (TT v1) + HTTP REST"| TSRV
```

---

## 2. Workspace 11 个 Crate 职责总览

| Crate | 类型 | 核心职责 | 关键约束 |
| --- | --- | --- | --- |
| [`crates/tank_core`](../crates/tank_core) | Lib | 4399 v4.0 固定 25Hz 确定性内核、迷宫生成（含 `MirrorX`/`Point180` 对称）、全武器与 Wave A 扩展规则（多命/空投/毒圈/电弧护盾/地雷规则）、`TeamPingBoard`、`TTST v2` 状态编解码 | `#![forbid(unsafe_code)]`，强制纯 Rust `libm` 数学，零渲染/网络耦合 |
| [`crates/tank_ai`](../crates/tank_ai) | Lib | 1:1 移植原版 `LaikaBot` 战术决策 + `WorldThreats` 同帧多车共享弹道/危险场缓存 | 严格通过 `RenderSnapshot` 观测，与独立运行比特等价 |
| [`crates/tank_net`](../crates/tank_net) | Lib | 零第三方依赖二进制网络协议（`TT v1`）、`ClientMsg`/`ServerMsg`、`TickFrame`、失步校验与快照同步帧 | 原生支持 Native 与 `wasm32-unknown-unknown` |
| [`crates/tank_arena`](../crates/tank_arena) | Lib + Bin | 外部黑盒 Bot 子进程沙盒调度（硬超时 + 延迟队列 + 单调 tick 守卫）、多线程多 Seed 无头对战、`.ttrep` 与 `.telemetry.json` 读写 | 严格执行 `visible_for` 战争迷雾过滤，隐藏敌方隐身地雷 |
| [`crates/tank_ladder`](../crates/tank_ladder) | Lib + Bin | 四赛道 Glicko-2 天梯系统、官方 `Laika (1500)` 锚点镜像换边守门员试炼、从零重放 `.ttrep` 防作弊验真 | `#![forbid(unsafe_code)]`，不信任任何客户端上报分数 |
| [`crates/tank_rl`](../crates/tank_rl) | Lib + Bin | 无锁多线程批量模拟环境 `VecEnv`、128 维结构化特征编码（`RL_FEAT_DIM`）、18 离散动作解码（`RL_ACTION_COUNT`）、纯 Rust 2 层 MLP 策略与 ES 自博弈训练 | `#![forbid(unsafe_code)]`，单步推理 `< 0.05 ms/tick` |
| [`crates/tank_server`](../crates/tank_server) | Lib + Bin | 权威 25Hz 多房间 WebSocket 服务器 + 单端口字节窥探（`peek_is_websocket`）零额外依赖 HTTP/1.1 REST API 与回放中心 | 服务端 0 外部 Bot 算力，16 车同局总出带宽约 `0.44 Mbps` |
| [`crates/tank_wasm`](../crates/tank_wasm) | Lib (cdylib) | 零 `wasm-pack` / `wasm-bindgen-cli` 依赖的平坦 `extern "C"` 线性内存 ABI，驱动 `web/` 本地对战、回放工坊（含 100-tick 稀疏检查点）与在线联机 | 产物体积约 `537 KB`（`web/tank_wasm.wasm`），可离线 PWA 运行 |
| [`crates/tank_debug_app`](../crates/tank_debug_app) | Bin | 120Hz `tiny-skia` 抗锯齿原生桌面端、声明式主题引擎、观战辅助透视层（Super Overlay）、回放时间轴与 `G` 键残局接管、模式 A 联机本地 Bot 桥 | 严格遵循渲染只读原则，鼠标操控按 `10°/tick` 等价映射 5 键 |
| [`crates/tank_parity`](../crates/tank_parity) | Lib + Bin | 面向 4399 Flash 原版导出的 JSON 场景适配器与逐帧行为对拍工具 | 保障经典规则手感与历史基线零回归 |
| [`crates/tank_bench`](../crates/tank_bench) | Lib + Bin | 6/6 FNV-1a 64 位比特级黄金哈希回归门禁、全局堆分配计数器与 `rdtsc` 分阶段性能分析 | 每次内核或 AI 改动必须通过全部黄金哈希断言 |

---

## 3. 核心协议与文件格式规范

### 3.1 `.ttrep` 确定性输入回放（`TTREP_V1`）

* **定位**：超轻量级确定性回放，仅保存开局元信息与每帧每车 **1 字节输入位掩码**（16 车 60 秒对局仅约 `24 KB`）。
* **结构**：纯文本 Header + 稀疏团队信号 + 连续 Hex 帧流：
  ```text
  TTREP_V1
  seed=2026
  tanks=8
  maze=12x8:1
  bots=Striker,Striker,Striker,Support,Support,Support,Laika,Laika
  teams=1,1,1,1,1,1,2,2
  lives=3                     # 可选，!= 1 时写出
  symmetry=mirrorx            # 可选：none | mirrorx | point180
  airdrop=1                   # 可选，启用空投时写出
  storm=500                   # 可选，毒圈起始 tick
  mine_limit=3                # 可选，单车活雷上限
  mine_ttl=750                # 可选，地雷寿命 ticks
  pings=frame:sender:team:kind:target:x:y:tick;...   # 可选，稀疏 TeamPing 事件
  hex=011005...               # 每字节 bit0..4 = forward|backward|left|right|fire
  ```
* **用途**：桌面端回放工坊、Web WASM 回放（100-tick 稀疏检查点秒级拖动）、`G` 键 / 网页一键**残局接管**，以及天梯服务端 `POST /api/verify-replay` 防作弊验真。

### 3.2 `.telemetry.json` AI 复盘与诊断遥测（含 `pre_death_2s`）

* **定位**：约 `5–15 KB/局`，专为代码 Bot 与 LLM 自我迭代设计的结构化复盘摘要（见 [`crates/tank_arena/src/replay_io.rs`](../crates/tank_arena/src/replay_io.rs)）。
* **核心字段**：
  * `bots[]`：`slot`、`name`、`team`、`score`、`kills`、`friendly_kills`、`deaths`、`suicides`、`pings_sent`、`alive_ticks`、`shots_fired`、`crates_picked`、`idle_ticks`、`timeouts`、`latency_ms`（剔除冷启动首帧的 `avg / p95 / max`）、`exit_code`、`stderr_tail`（最近 20 行）与 `recent_thoughts`（最近 32 条 CoT 气泡）。
  * `events[]`：每次击杀/阵亡事件除记录 `killer / victim / suicide / friendly_fire / killer_weapon / nearest_threat_*` 外，内嵌 **`pre_death_2s`** 环形缓冲回溯——精确抓取阵亡前 **`[-50, -30, -15, -1]` ticks（2 秒）** 的 4 个关键帧局部快照（自身位姿/武器/残命/无敌帧 + 最近敌车列表 + 最近威胁弹体速度向量），让 AI 或开发者直接复盘致死瞬间。

### 3.3 `TTST` 二进制状态快照 v2（`state_codec.rs`）

* **定位**：零外部依赖的确定性全状态二进制编解码（`Battle::to_state_bytes` / `Battle::from_state_bytes`）。
* **头部格式**：
  * Bytes `0..4`：魔数 `"TTST"`（`[0x54, 0x54, 0x53, 0x54]`）
  * Byte `4`：协议版本号 `STATE_VERSION = 2`
  * Payload：全小端序（Little-Endian）依次编码规则集（`RuleProfile`、`FriendlyFirePolicy`、Wave A 多命/对称/空投/毒圈/地雷配置）、迷宫墙段、PRNG 内部状态、回合阶段 `RoundPhase`、所有坦克位姿/生命/无敌帧/武器/装备、所有弹体/光束/地雷/道具箱/空投状态。
* **核心场景**：
  1. 联机中途加入观战与断线重连；
  2. 客户端 `server_checksum` 偶发失步时的无感自愈；
  3. 回放工坊任意帧一键分叉（**残局接管 / Endgame Fork Challenge**）——将当前帧 `Battle` 直接快照克隆为独立可玩对局，接管方无缝切入操作，其余席位由 `LaikaBot` 接手。

### 3.4 `TT` 极简二进制网络帧协议（`tank_net`）

* **定位**：专为低配小带宽云服务器与跨端（桌面 / WASM / 手机）设计的帧同步 + 权威状态双保险协议。
* **帧头**：`[b'T', b'T', version=1, tag]`，紧跟紧致小端字段。
* **消息集**：
  * `ClientMsg`：`JoinRoom`、`ConfigureSeat`、`HostCommand`（`StartMatch` / `AddLaika` / `RemoveLaika` / `RestartRound` / `SetConfig`）、`InputTick`（1 字节按键 + 可选 `NetPing` + 客户端校验和）、`RequestSnapshot`、`Ping`。
  * `ServerMsg`：`Welcome`、`LobbyUpdate`、`MatchStart`、`TickBroadcast(TickFrame)`（每车 1 字节输入 + 经队伍隔离过滤的 `NetPing` + 周期 `server_checksum`）、`StateSnapshot`（携带 `TTST v2` 字节流）、`Pong`、`Error`。
* **同端口 REST API（`tank_server/src/http_api.rs`）**：通过 `TcpStream::peek` 检测前导字节是否含 `Upgrade: websocket`，在默认 `18080` 端口同时提供 CORS 就绪的 HTTP/1.1 接口：
  * `GET /api/health` — 健康检查、活跃房间数与回放计数；
  * `GET /api/ladder[?track=<slug>]` — 获取四赛道天梯快照（`classic-human` / `code-bot-ffa` / `human-ai-mixed` / `team-arena`）；
  * `GET /api/replays` 与 `GET /api/replays/<id>` — 浏览并下载服务端归档的 `.ttrep` 回放（严格限制 `[A-Za-z0-9_-]` 防路径穿越）；
  * `POST /api/verify-replay` — 提交 `.ttrep` 文本与可选声称校验和，后台阻塞线程池从零重放验真并按需结算天梯。

### 3.5 Bot SDK v2 JSON-Lines 协议（`Stdio`）

* 详细字段规范见 [`docs/BOT_SDK_黑盒开发指南.md`](./BOT_SDK_黑盒开发指南.md)，核心特性包括：
  * **生命周期消息**：`round_start`（下发静态迷宫墙段与 `scale`）、`tick`（每 40ms 下发经战争迷雾裁剪的观测，激光/瞄准线/死光自动做共线拐点压缩）、`round_end`（回合比分结算）。
  * **标准动作响应**：与真人完全等价的 5 键布尔量（`forward/backward/left/right/fire` 或简写 `f/b/l/r/s`），强烈建议回传 `tick` 防迟到帧错位。
  * **队内战术信号 `TeamPing`**：5 种公开标准语义（`focus`、`hold_line`、`take_crate`、`mine_warning`、`retreat`），`75 ticks`（3 秒）有效期，同发送者同类自动刷新，换回合清空，引擎严格按 `team` 隔离过滤。
  * **实时思考弹幕 `thought`**：可选 UTF-8 字符串（截断至 `<= 80` 字符），用于桌面端坦克头顶 CoT 思考气泡实时展示并同步记录至 `.telemetry.json`。

### 3.6 声明式视觉主题包（`themes/*.json`）

* 仓库内置 4 套主题：[`classic_4399.json`](../themes/classic_4399.json)、[`neon_cyber.json`](../themes/neon_cyber.json)、[`tactical_blueprint.json`](../themes/tactical_blueprint.json)、[`esports_contrast.json`](../themes/esports_contrast.json)。
* 采用纯扁平 JSON 键值对（背景、地板、墙体、发光透明度、网格线、护盾/空投/毒圈色板与高对比弹体开关）。
* **硬红线**：主题引擎完全位于 `tank_debug_app` / `web/` 渲染层，`tank_core` 永不引用主题字段；切换主题（`F6` 或 `--theme`）仅刷新渲染缓存键，绝不改变碰撞盒、弹速或判定结果。

### 3.7 RL 策略权重格式（`PolicyWeights` JSON）

* 定义于 [`crates/tank_rl/src/schema.rs`](../crates/tank_rl/src/schema.rs)，描述轻量纯 Rust 2 层全连接 MLP（`128 -> hidden -> 18`）：
  ```json
  {
    "version": 1,
    "name": "es-selfplay-gen10",
    "input_dim": 128,
    "hidden_dim": 64,
    "output_dim": 18,
    "w1": [/* hidden_dim * 128 f32 行主序 */],
    "b1": [/* hidden_dim f32 */],
    "w2": [/* 18 * hidden_dim f32 行主序 */],
    "b2": [/* 18 f32 */],
    "training_steps": 1200000,
    "eval_win_rate": 0.625
  }
  ```
* 18 个离散动作（`RL_ACTION_COUNT = 18`）由 9 种合法移动转向组合 × `{不开火, 开火}` 构成，通过 `decode_discrete_action` 严格映射为 5 键 `TankInput`，天然满足竞技公平规范。
* `tank_rl` 同时提供 `bench`（吞吐压测）、`train`（纯 Rust 反向采样 ES 自博弈）、`eval`（批量对战 Laika/Idle 评测）、`bridge`（供 Python/PyTorch 驱动 Rust `VecEnv` 的 Stdio JSON-Line IPC 桥）与 `serve-bot`（直接把 `PolicyWeights` JSON 伪装为标准 Bot SDK v2 参赛程序无缝进入桌面竞技场与天梯）。

---

## 4. 跨平台确定性与防作弊模型

### 4.1 为什么全平台能做到比特级一致？

1. **消除宿主机 `libm` 差异**：x86 glibc、Windows UCRT、macOS libSystem 与浏览器 WASM 对 `sin`、`cos`、`atan2`、`hypot` 的 ULP 舍入存在微小差异，在多次墙壁反弹后会呈指数放大。`tank_core` 默认启用纯 Rust `libm` 实现（`tank_core::det_math::USING_LIBM == true`），保证所有平台双精度算术比特级一致。
2. **固定逻辑步长与确定性 PRNG**：逻辑严格锁定 `25 Hz`（`40 ms/tick`），所有迷宫生成、出生点、刷箱、散射与破片均源自局内显式种子初始化的 `SplitMix64`，严禁读取系统时钟、线程调度顺序或哈希表随机迭代顺序。
3. **6/6 FNV-1a 黄金哈希回归门禁**：[`crates/tank_bench/tests/determinism_golden.rs`](../crates/tank_bench/tests/determinism_golden.rs) 锁定 5 组覆盖经典 2P、4P/16P 全武器、Laika 2P/8P 的状态与输入 FNV-1a 64 位哈希 + 1 组 `WorldThreats` 共享加速与独立 Laika 比特等价校验（共 6/6 项），任何破坏确定性的改动都会在 CI 直接失败。

### 4.2 不可篡改的天梯防作弊闭环

1. **绝不信任客户端计分**：客户端与外部赛事不直接上报“我赢了”，而是提交紧凑的 `.ttrep` 输入流（以及可选 `claimed_checksum`）。
2. **服务端从零确定性重放验真**：`tank_ladder::verify_ttrep_replay`（以及服务端 `POST /api/verify-replay`）使用相同 `tank_core` 引擎按 `.ttrep` 中的 `seed`、规则配置与每帧 1 字节输入从第 0 帧逐帧重演，独立计算真实得分与最终状态校验和 `final_checksum`；任何伪造比分、非法截断或篡改输入的回放都会直接判定 `INVALID`。
3. **守门员试炼与镜像换边消偏**：候选 Bot 上榜前需通过官方 `Laika (1500)` 锚点的镜像换边 BO2N 试炼（同一随机种子互换先手/出生位打两局，消除出生点运气偏差），同时强制检测单帧超时率（默认 `<= 10%`）与崩溃状态。

### 4.3 信息公平与操控公平守卫

* **战争迷雾（`visible_for`）**：无论是外部 Stdio Bot 观测还是联机/回放渲染快照，其他坦克埋设且已进入隐身态的地雷均在协议序列化前被严格过滤；PRNG 内部状态与未来刷箱预告永不下发。
* **人机反应延迟对齐**：在 `human-ai-mixed` 赛道及人机对战中，可通过 `--delay 3..=4`（`120–160 ms`）对外部 Bot 施加观测延迟队列（`human-ai-mixed` 赛道自动强制 `delay >= 4`），抹平程序零毫秒反应优势。
* **输入空间绝对等价**：键盘、桌面鼠标模式（`mouse_to_tank_input()`）、移动端虚拟摇杆与所有 AI（Laika / SDK Bot / LLM / RL MLP）全部汇聚到同一 5 键 `TankInput`，统一受原生 **`10° / tick`** 转向速率限制。
* **模式 A 零服务端 AI 算力**：联机时外部 Bot 在玩家本机通过桌面客户端桥接（`SeatRole::BotBridge`）运行，网络线上只传输 1 字节/帧按键与合规 `NetPing`，既防止恶意代码在服务器执行，又将服务器算力成本降至极低。
