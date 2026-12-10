---
description: Mandatory project rules and persistent user preferences for tank-trouble-rust
---

# Tank Trouble Rust — 持久化开发规则与记忆

## 1. 推送前同步当前活跃主会话的完整对话记录（严禁覆盖历史归档）
- **Part 1 历史归档（只读封存）**：会话 `229e06ff-3ead-4a17-8d0b-a38d4bb696aa`（`TANK`）已完整封存在 `docs/CONVERSATION_PURE_4399.md` 与 `docs/raw_transcript/transcript_pure_4399.jsonl`，**严禁用任何新会话 ID 覆盖**。
- **Part 2 历史归档（只读封存）**：会话 `6cb9daeb-737e-4690-8066-ec796cfd7be8`（T2.1/T3/T4 + T0 尾项 + T6 全 Rust 前端重构与 T6.10 原版特效全对齐）已完整封存在 `docs/CONVERSATION_PURE_4399_p2.md` 与 `docs/raw_transcript/transcript_pure_4399_p2.jsonl`，**严禁用任何新会话 ID 覆盖**（`tools/sync_conversation_log.py` 已内置 Part 1 & Part 2 双重防覆盖保护）。
- **Part 3 当前活跃主会话**：`<待新会话填入 Part 3 对话 ID>`（Part 3 新会话首次接手时立刻把自己的 Conversation ID 登记到此行及上层 `../AGENTS.md`）。
- **每次 `git push` 到 `origin/main` 之前**，针对当前活跃主会话执行：
  ```powershell
  py -3 tools/sync_conversation_log.py <ACTIVE_CONV_ID> --suffix p3
  ```
- 同步产出文件（独立于 Part 1 / Part 2 归档）：
  - `docs/CONVERSATION_PURE_4399_p3.md`（完整无截断渲染）
  - `docs/raw_transcript/transcript_pure_4399_p3.jsonl`（原始步骤事件存档）

## 2. 纯净 4399 v4.0 血统、决定清单与构建约束
- **先读 `docs/DECISIONS.md`**：所有已拍板的产品边界、明确不做的事与原版 4399 有意偏差集中记录在 `docs/DECISIONS.md`；改动如与其冲突，必须先提醒用户确认。
- **单主干与协作沟通**：
  - 只维护 `main` 单主干，做减法直接在 `main` 上删，禁止多分支“复制覆盖 `main`”。
  - **主代理单人精做纪律（默认零子代理，适配本机 `i5-10210U 4C/8T + 16GB RAM`）**：
    - **默认不开启任何子代理**：编码、重构、逐帧 PNG 序列帧核验、审核与回归测试默认全部由主代理 `Carbon High` 亲自逐项完成，保障细节质量并节约额度；未经用户当次明确指示，不派发子代理。
    - **仅当用户明确要求开启子代理时**：编码/审核子代理强制使用 `Carbon High`（`Model: "inherit"`）并由主代理做 `git diff` 审核；测试子代理强制使用 `Neon High`（`Model: "pro"`，严禁 `Hy High` / `flash` / `flash_lite`）且只准取证不准改源码；同一时刻最多 1 个 `cargo` 任务（局部检查限 `CARGO_BUILD_JOBS=2`）。
  - 重大架构分岔动手前先用大白话讲清代价让用户拍板；每次汇报只写：改了什么（尽量 3 行内）、测了什么与**没测什么**、需要拍板的事（最多 1 件），不用“完美 / S 级 / 100%”等词汇。
- **经典 4399 模式零污染**：经典规则下的核心物理与黄金哈希必须保持比特一致。
- **桌面端/Web 端构建习惯（Windows PowerShell 5.1，本机 MSVC Rust 工具链）**：
  - 推送前执行 `cargo test --workspace` 并保持 `-D warnings` 零警告；有改动服务端/Bot 时顺手跑 `py -3 tools/e2e_smoke.py` 验证实机可运行。
  - 编译 `tank_web`（`tools\build_wasm.cmd`）或 `tank_sim_wasm`（`--target wasm32-unknown-unknown`）前必须先 `Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue`，编译后同步更新 `web/pkg/tank_web_bg.wasm`（及 `tank_web.js`）或 `sdk/sim.wasm`。
  - 修改桌面壳/服务端/Bot 后需保持 `target/release/tank_desktop.exe`、`target/release/tank_server.exe` 与 `target/release/tank_arena.exe` 为最新 Release 构建。
  - Windows 运行 Python 脚本优先用 `py -3`（避免 `%PATH%` 命中 Microsoft Store 的 `python.exe` 占位程序）。

## 3. 本地开发与安全边界
- 已从旧云端机迁移至本地电脑运行，不再使用旧的 `tanktest_ssh.py` 远程 SSH 通道。
- 写入、修改、删除与构建操作默认限定在当前工作区内进行，未经用户明确指示不改动工作区外的个人文件，且严禁将任何密钥、Token 或密码写入仓库文件。

