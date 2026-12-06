---
description: Mandatory project rules and persistent user preferences for tank-trouble-rust
---

# Tank Trouble Rust — 持久化开发规则与记忆

## 1. 推送前必须同步完整对话记录（强制规则）
- **每次 `git push` 到 `origin/main` 之前，必须同步最新完整对话记录并一并提交推送**，严禁只推代码漏推对话！
- 标准执行步骤（每次推送前运行）：
  ```powershell
  python tools/sync_conversation_log.py <当前对话ID>
  ```
- 同步产出文件：
  - `docs/CONVERSATION_PURE_4399.md`（从 `transcript_full.jsonl` 渲染的完整无截断用户/助手对话）
  - `docs/raw_transcript/transcript_pure_4399.jsonl`（原始步骤事件存档）
- 若当前会话为新对话 ID，也应确保最新对话完整归档到 `docs/` 并在提交信息中注明。

## 2. 纯净 4399 v4.0 血统与构建约束
- **经典 4399 模式零污染**：`brawl_shield == false`、`spread_spawns == false`、`team_2v2 == false` 时的核心物理与黄金哈希必须 100% 比特级一致。
- **桌面端/Web 端构建习惯（Windows PowerShell 5.1）**：
  - 原生 Rust 测试与编译需设置 `$env:CARGO_BUILD_JOBS = "2"` 与 `-D warnings`（本机 MinGW 需通过 `dlltool-lld.cmd` 包装器链接 `windows-sys`）。
  - 编译 `tank_wasm`（`--target wasm32-unknown-unknown`）前必须先 `Remove-Item Env:RUSTFLAGS`，编译后同步覆盖 `web/tank_wasm.wasm`。
  - 修改桌面端/Bot 后需保持 `target/release/tank_debug_app.exe` 与 `target/release/tank_arena.exe` 为最新 Release 构建。

## 3. 远程 SSH 操作用户电脑的硬性权限边界
- 通过 SSH 远程连接用户电脑协助拉取、编译、测试或排查时，**允许只读查看用户电脑上的文件与日志**，但**写入、修改、删除与构建操作仅允许在用户桌面 `tanktest` 文件夹（`%USERPROFILE%\Desktop\tanktest`）内进行**。
- 严禁修改、写入或删除 `Desktop\tanktest` 以外的任何用户目录或文件，且严禁将 SSH 密码写入任何仓库文件。

