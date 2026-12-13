---
description: Mandatory project rules and cross-agent engineering guidelines for tank-trouble-rust
---

# Tank Trouble Rust — 跨 Agent 开发规范与项目记忆（AGENTS.md）

> 任何接手本仓库的 AI Agent（Codex、Claude Code、Cursor、Windsurf、Dots、Antigravity 等）在修改任何代码前，请先按顺序阅读：
> 1. [`docs/DECISIONS.md`](./docs/DECISIONS.md)（单页权威产品决定、明确不做清单、原版 4399 有意偏差清单）
> 2. [`docs/HANDOFF.md`](./docs/HANDOFF.md)（跨 Agent 全量交接总手册：10 个 crate 架构、已完成基线、红线门禁与构建命令）
> 3. [`docs/ROADMAP.md`](./docs/ROADMAP.md)（任务单、审计记录与待拍板草案）
> 4. [`docs/audits/README.md`](./docs/audits/README.md)（历次独立审计、原版 Flash Player 32 真机拆解与 `T6.11` 两轮重审归档）

## 1. 历史对话归档只读保护与隐私红线
- **以下 3 份历史开发对话归档（共 6 个文件）已全部封存为只读历史记录，任何新会话或任何 Agent 均严禁覆盖或删改**（`tools/sync_conversation_log.py` 已内置三重防覆盖保护）：
  - **Part 1 归档（`229e06ff`）**：`docs/CONVERSATION_PURE_4399.md` + `docs/raw_transcript/transcript_pure_4399.jsonl`
  - **Part 2 归档（`6cb9daeb`）**：`docs/CONVERSATION_PURE_4399_p2.md` + `docs/raw_transcript/transcript_pure_4399_p2.jsonl`
  - **Part 3 归档（`a4494c8a`）**：`docs/CONVERSATION_PURE_4399_p3.md` + `docs/raw_transcript/transcript_pure_4399_p3.jsonl`
- 若后续新会话需要归档自身对话，必须使用全新的后缀（如 `--suffix p4`）输出到独立新文件。
- **严禁**将任何密钥、Token、明文密码、私有 IP 或本机个人隐私路径写入 Git 仓库文件或提交到远端。

## 2. 纯净 4399 v4.0 血统、决定清单与硬性红线
- **先核对 `docs/DECISIONS.md`**：改动如与已拍板决定冲突，必须先当场提醒用户确认再动手；涉及重大架构分岔或未定稿草案（如 `T7` 界面与 `T4` 队聊网页 UI），先用大白话讲清方案与代价等用户拍板。
- **单主干工作流**：只维护 `main` 单主干，删减直接在 `main` 上做，禁止开长分支再“复制覆盖 `main`”，禁止 `--force` 强推。
- **经典 4399 物理黄金指纹锁（`crates/tank_core/tests/classic_physics.rs`）**：经典规则下的核心物理与黄金哈希必须保持比特一致。一旦黄金指纹测试失败，说明物理变了，**必须立即停下报告用户**，未经用户明确同意严禁修改测试常量。
- **前端与视觉已定稿红线**：
  - 唯一前端为纯 Rust Canvas 2D 网页端（`crates/tank_client` + `crates/tank_web`），公开 `web/` 手写业务 JS 必须保持 **0 行**；`tank_client` / `tank_web` 禁 `std::time::Instant`、禁 OS 线程、禁帧内 JSON 序列化。
  - 保留 `T6.10` / `T6.11` 已定稿的原版 Flash 特效画法（默认 `DeathRayRenderStyle::T69FlashCode`）；**不还原 Laika 时间轴微表情**（保留四图静态切换）、**不画护盾地面 `8×8` 六边形死代码**、**不画坦克平地行驶移动尾迹**。
  - 经典鼠标与遥控鼠标瞄准（`MouseAimInput`）严格仅限 `SeatRole::Human` 真人；所有 AI / Bot 统一纯 5 键输入 + `visible_for` 零隐身雷泄露。
- **沟通汇报风格**：每次汇报简明扼要只给三样——**改了什么**（尽量 3 行内）、**测了什么和没测什么**（附验证方法）、**需要拍板的事**（最多 1 件）；禁用“完美 / S 级 / 100% 零回归”等夸大词。

## 3. 构建与测试门禁
- 提交/推送前必须跑通全工作区测试并保持 `-D warnings` 零警告：
  - Windows：`RUSTFLAGS="-D warnings" cargo test --workspace --all-targets`（局部编译建议 `CARGO_BUILD_JOBS=2`，同一时刻最多 1 个 `cargo` 任务），并运行 `py -3 tools/e2e_smoke.py`。
  - Linux / macOS：`RUSTFLAGS="-D warnings" cargo test --workspace --exclude tank_desktop --all-targets --locked`。
- clippy 也是门禁，必须 0 条：Windows `cargo clippy --workspace --all-targets --locked -- -D warnings`；Linux / macOS 加 `--exclude tank_desktop`。改了 `tank_client` / `tank_web` / `tank_sim_wasm` 再跑一次 `cargo clippy -p tank_web -p tank_sim_wasm -p tank_client --target wasm32-unknown-unknown --locked -- -D warnings`（先清除 `RUSTFLAGS`）。确有理由不改时，在该函数或类型上单独加 `#[allow(clippy::…)]`，不要整 crate 关掉。`tank_core`、`tank_ai` 声明了 `rust-version = "1.82"`，clippy 会按它给建议，别手动换成更新版本才有的写法。
- 修改 `tank_client` / `tank_web` 或 `tank_sim_wasm` 后，必须先清除 `RUSTFLAGS`，使用与 `Cargo.lock` 一致的 `wasm-bindgen-cli 0.2.130`（Windows 可直接运行 `tools\build_wasm.cmd`）重编同步随仓 `web/pkg/tank_web_bg.wasm`、`web/pkg/tank_web.js` 与 `sdk/sim.wasm`。Linux / macOS 编 wasm 时同时设 `CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME/.cargo=/cargo"`，编完用 `strings` 确认三个文件不含本机路径。随仓三件套和门禁都以 Rust/Cargo 1.97.0 + 源码安装的 wasm-bindgen-cli 0.2.130 为准（逐字节复现条件见 HANDOFF）；换 Rust 版本先问用户。
- Windows 下修改桌面壳/服务端/评测器后，保持 `target/release/tank_desktop.exe`、`target/release/tank_server.exe` 与 `target/release/tank_arena.exe` 为最新 Release 构建。
