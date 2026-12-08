---
description: Mandatory project rules and persistent user preferences for tank-trouble-rust
---

# Tank Trouble Rust — 持久化开发规则与记忆

## 1. 推送前仅同步主会话 `229e06ff` 的完整对话记录（强制规则）
- **每次 `git push` 到 `origin/main` 之前，同步主开发会话 `229e06ff`（`TANK`）的完整对话记录并一并提交推送**；**其他对话无需同步推送**，严禁用其他对话 ID 覆盖 `docs/CONVERSATION_PURE_4399.md`。
- 标准执行步骤（每次推送前运行）：
  ```powershell
  python tools/sync_conversation_log.py 229e06ff-3ead-4a17-8d0b-a38d4bb696aa
  ```
- 同步产出文件：
  - `docs/CONVERSATION_PURE_4399.md`（从 `transcript_full.jsonl` 渲染的完整无截断用户/助手对话）
  - `docs/raw_transcript/transcript_pure_4399.jsonl`（原始步骤事件存档）

## 2. 纯净 4399 v4.0 血统与构建约束
- **经典 4399 模式零污染**：`brawl_shield == false`、`spread_spawns == false`、`team_2v2 == false` 时的核心物理与黄金哈希必须 100% 比特级一致。
- **桌面端/Web 端构建习惯（Windows PowerShell 5.1，本机 MSVC Rust 工具链）**：
  - 推送前执行 `cargo test --workspace` 并保持 `-D warnings` 零警告（本机使用标准 `x86_64-pc-windows-msvc`，无需旧云端机的 MinGW `dlltool-lld.cmd` 包装器）。
  - 编译 `tank_wasm`（`--target wasm32-unknown-unknown`）前必须先 `Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue`，编译后同步覆盖 `web/tank_wasm.wasm`。
  - 修改桌面壳/服务端/Bot 后需保持 `target/release/tank_desktop.exe`、`target/release/tank_server.exe` 与 `target/release/tank_arena.exe` 为最新 Release 构建。

## 3. 本地开发与安全边界
- 已从旧云端机迁移至本地电脑运行，不再使用旧的 `tanktest_ssh.py` 远程 SSH 通道。
- 写入、修改、删除与构建操作默认限定在当前工作区内进行，未经用户明确指示不改动工作区外的个人文件，且严禁将任何密钥、Token 或密码写入仓库文件。

