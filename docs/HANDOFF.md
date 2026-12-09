# 会话交接单（HANDOFF — Part 1 `229e06ff` → Part 2 新会话）

> 新会话接手前，请按顺序读完：
> 1. `../AGENTS.md`（工作区规则，已自动注入）
> 2. `AGENTS.md`（仓库构建与提交规范）
> 3. `docs/DECISIONS.md`（单页产品决定与 4399 偏差清单）
> 4. `docs/ROADMAP.md`（最新阶段路线图与任务单，已定好 T2.1 / T3 / T4）
> 5. 本文件 `docs/HANDOFF.md`

---

## 1. 新会话首次接手必做动作（登记新对话 ID）

- Part 1 会话 `229e06ff-3ead-4a17-8d0b-a38d4bb696aa` 的完整对话已**只读封存**在：
  - `docs/CONVERSATION_PURE_4399.md`
  - `docs/raw_transcript/transcript_pure_4399.jsonl`
  - **严禁覆盖上述两份 Part 1 归档文件**（脚本层也已硬编码防覆盖保护）。
- **新会话首次收到用户消息并开始干活时**，把自己的 `<Conversation ID>` 登记进：
  - `c:\Users\Cue\Desktop\hajimi\AGENTS.md`（替换 `<待新会话填入 Part 2 对话 ID>`）
  - `c:\Users\Cue\Desktop\hajimi\tank-trouble-rust\AGENTS.md`（同上）
- 之后每次 `git push origin main` 前，运行：
  ```powershell
  py -3 tools/sync_conversation_log.py <NEW_CONV_ID> --suffix p2
  ```
  自动更新独立的 `docs/CONVERSATION_PURE_4399_p2.md` 与 `docs/raw_transcript/transcript_pure_4399_p2.jsonl` 并随代码提交推送。

---

## 2. 当前代码基线与刚完成的收尾（2026-12-09）

- **`main` 主干**：`3fe799f` 之后补充了本交接单与 `sync_conversation_log.py --suffix` 防覆盖升级。
- **`sdk-blackbox` 黑盒发布分支**：已同步至 `c9fc19a`（基于 `main@3fe799f`），包含 `bin/tank_arena.exe`、`sdk/sim.wasm`、`sdk/sim_client.py`、`docs/rules.json`、回显 `round`/`tick` 的新模板，并已移除废弃的 `bin/tank_viewer.exe`。
- **Part 1 末尾刚刚修完并验证通过的两轮审计（Astra Ultra + 小克）**：
  - 全友伤（含蛮牛冲锋）与 `MAX_PLAYABLE_TANKS = 8` 统一落盘；
  - 经典鼠标入口 `f32` 量化、原点 180° 与不混键盘前后对齐原版；
  - 三端乱斗额外刷箱改为第一波公平箱之后等 50 tick 再刷，且失败刷箱同样记入录像防 RNG 失步；`tank_arena` 改导出 `.ttrep` v2；
  - `sim.wasm` 补齐 `trigger_latched`、弹体 `ticks_left`、可见地雷（严格拒绝 `opacity <= 0`）、激光、死光、加特林状态与全实体输出；883 帧 Laika 实测子弹/存活 0 误差；
  - `subprocess_bot` 移除 `pending_late_replies` 修复旧无 `tick` Bot 永久超时，支持 `round` + `tick` 精确过滤；
  - 联机 `LobbySeat` 下发权威 `team`，全员同队开局明确报 400 不再静默切混战；网页端补上 `localStorage` 本地回放补传队列与迷宫墙哈希缓存；
  - 服务端 Laika 隐身雷测试改为直接断言 `laika.known_mines_count() == 0`；`sync_conversation_log.py` 清除所有硬编码真实 IP/域名/主机名。
- **全部 Release 与 WASM 产物已为最新**：`web/tank_wasm.wasm`、`sdk/sim.wasm`、`target/release/{tank_arena,tank_server,tank_desktop}.exe`，全工作区 `-D warnings` 测试与 `py -3 tools/e2e_smoke.py` 均通过。

---

## 3. 尚未手测的 2 项（接手后可按需核对）

1. 网页端 / 桌面壳手工操作联机大厅座位组队下拉框 + 刷新页面验证本地回放待传队列补传（目前仅覆盖了服务端协议单测与 JS 语法检查）。
2. Python `wasmtime` 客户端 `sdk/sim_client.py` 实跑（本机未安装 `wasmtime`，仅用 Node 实测了 `sdk/sim.wasm`）。

---

## 4. 下一步开发入口

- 请直接以最新合并的 `docs/ROADMAP.md`（`4039b07`）为准：下一批优先推进 **T2.1（可见事件流）**、**T3（模式 A：本机 Bot 接入远程联机房）** 与 **T4（自由文本队内通信）**；其余 T0 复核细项按 `ROADMAP.md` 约定延后到本批功能完成后统一收口。
