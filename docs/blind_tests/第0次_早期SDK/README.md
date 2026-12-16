# 早期黑盒 SDK 盲测归档（2026-12-05 至 12-06）

本目录补档早于“第 1 次盲测（2026-12-11）”的四次早期黑盒 SDK 试验（使用早期 `eval_gauntlet.py` 5 对手镜像考场与 `weapon_drills.py` 10 武器体检，协议为 JSON-Lines Protocol v1，纯 Rust 原生编译）。

| 目录 | 模型 / 来源说明 | 日期 | 实现语言 | 5 对手考场成绩（原始记录） | 10 武器体检 | 归档内容 |
|---|---|---|---|---|---:|---|
| `DSH-v1` | DeepSeek-V4 Flash（早期初版 `dsbot`） | 2026-12-05 | Rust（7 文件） | 综合 18.08 / 胜率 16.7%（10-45-5）/ 得分率 20.8% / 均耗 0.34 ms | — | [源码](DSH-v1/bot/) · [考场日志](DSH-v1/logs/) |
| `DSH-v2` | DeepSeek-V4 Flash 重跑版（`dsbot_v2` / `tt_bot`） | 2026-12-06 | Rust（8 文件） | 综合 42.15 / 胜率 38.5%（77-95-28）/ 得分率 45.5% / 均耗 6.63 ms | 55.0 | [源码](DSH-v2/bot/) · [报告](DSH-v2/BOT_REPORT.md) · [考场日志](DSH-v2/logs/) · [会话包](DSH-v2/conversation.zip) |
| `MiniMax-M4` | MiniMax-M4（早期 `mmbot`，原工作目录名 `qwen`） | 2026-12-05 | Rust（8 文件） | 综合 69.09 / 胜率 66.9%（107-43-10）/ 得分率 70.0% / 均耗 5.34 ms | 75.4 | [源码](MiniMax-M4/bot/) · [考场日志](MiniMax-M4/logs/) |
| `GLM-5.4` | GLM-5.4（`tankbot`） | 2026-12-05 | Rust（5 文件） | 综合 26.70 / 胜率 25.0%（25-66-9）/ 得分率 29.5% / 均耗 2.32 ms | — | [源码](GLM-5.4/bot/) · [考场日志](GLM-5.4/logs/) |

- 另附早期 4 人/多人表演赛录像 4 份：[showmatch_replays/](showmatch_replays/)（`DSBot-v2` vs `MMBot` vs `Master4399` vs `Laika` 等）。
- 全部文本与日志已完成用户名/主机名/本地路径脱敏（替换为 `USR`、`DESKTOP-PRIVATE`）。
