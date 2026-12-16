# 最早期探索归档（2026-12-01 至 12-02）

本目录归档项目最初启动阶段的独有探索成果（在正式 Rust 复刻主线之前，本地留存而云端原本未收录的部分），**不参与当前构建、服务器或测试**：

## 1. 原版 4399 SWF 魔改版（`flash_swf_mods/`）

基于 4399 原版 `TankTroublev40.swf` 由 AI 直接修改字节码得到的早期多 AI / 全武器魔改版，可用 Ruffle / Flash 播放器或附带的本地脚本运行：

- `TankTroublev40.swf`：4399 原版基准
- `TankTroublev40_2ai.swf`：2 AI（双 Laika）对战魔改版
- `TankTroublev40_2ai_allweapons.swf`：2 AI 全武器魔改版
- `TankTroublev40_3v3_allweapons.swf`：3v3 大地图全武器魔改版
- `TankTroublev40_4ai_allweapons.swf`：4 AI 全武器魔改版
- `Assets/`：配套子 SWF（`Crate.swf`、`GameTank.swf`、`Laika.swf`、`Tank.swf`）
- `index.html`、`serve_flash_2laika.mjs` 及 Windows 启动脚本

## 2. 早期逆向、立项讨论与物理一致性文档（`docs/`）

- `坦克动荡逆向与复刻讨论_对话记录.md`、`坦克动荡项目_文件位置与目标要点导出.md`
- `CONVERSATION_MESSAGES.md`、`raw_transcript.zip`（早期讨论完整记录，已脱敏）
- `PARITY_DIFF_REPORT.md`、`gui_tank_README.md`、`HANDOFF.md`、`CLOUD_TASK_HANDOFF.md`
- `sol_reports/`：最早期的核心/资源/HUD/菜单/一致性五份模块报告

## 3. 早期 AS1 物理一致性对照工具（`parity_tools/`）

- `as1_reference.mjs`、`duel_parity.mjs`、`run_parity.mjs`、`VISUAL_AUDIT_NOTE.md`

---

> 注：所有文本与对话记录均已脱敏（用户名/设备名替换为 `USR` / `DESKTOP-PRIVATE`）。
