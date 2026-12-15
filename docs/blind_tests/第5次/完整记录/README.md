# 第五次盲测（省钱档）已完成模型归档记录

2026-12-15 至 12-16，Windows x64。以下 8 个独立工作目录均使用同一份黑盒 SDK（`sdk-blackbox@2943e80` 省钱档，启动前均完成 20/20 `SHA256SUMS` 校验）与同一份省钱档提示词（400 局预算上限、禁用子代理与外部插件）。本目录归档已完成模型的完整对话、原始事件流压缩包、训练经过、进度记录及官方冻结的最佳版本源码，尚未执行统一的隐藏种子一键复测（`tools/retest_4399.py`）。

| 模型目录 | CLI / 模型 / 思考强度 | 冻结最佳版 | 启动命令 | 账本局数 | 完整评测 | 归档文件 |
|---|---|---|---|---:|---:|---|
| `Codex` | Codex CLI · gpt-6.2-sol / max | `v3` | `node bot.js` | 400 / 400 | 3 | [完整对话](Codex/完整对话.md) · [训练经过](Codex/训练经过.md) · [进度记录](Codex/进度记录.md) · [源码](Codex/bot/) · [会话包](Codex/conversation.zip)（94 KB） |
| `Ember` | OpenCode · muse-ember-1.1-free / max | `v3` | `python bot.py` | 392 / 400 | 4 | [完整对话](Ember/完整对话.md) · [训练经过](Ember/训练经过.md) · [进度记录](Ember/进度记录.md) · [源码](Ember/bot/) · [会话包](Ember/conversation.zip)（1115 KB） |
| `DSH` | DSH · deepseek-flash / max | `v3` | `node bot.js` | 393 / 400 | 3 | [完整对话](DSH/完整对话.md) · [训练经过](DSH/训练经过.md) · [进度记录](DSH/进度记录.md) · [源码](DSH/bot/) · [会话包](DSH/conversation.zip)（506 KB） |
| `WB-HY4` | WorkBuddy (Intl) · hy4flash-free / max | `v2` | `python bot.py` | 291 / 400 | 3 | [完整对话](WB-HY4/完整对话.md) · [训练经过](WB-HY4/训练经过.md) · [进度记录](WB-HY4/进度记录.md) · [源码](WB-HY4/bot/) · [会话包](WB-HY4/conversation.zip)（239 KB） |
| `WB-DS` | WorkBuddy (Intl) · deepseek-v4.1-flash / max | `v1` | `./bot.exe` | 396 / 400 | 4 | [完整对话](WB-DS/完整对话.md) · [训练经过](WB-DS/训练经过.md) · [进度记录](WB-DS/进度记录.md) · [源码](WB-DS/bot/) · [会话包](WB-DS/conversation.zip)（1025 KB） |
| `Qwen3.8-Flash` | Qoder CN · Qwen3.8-Flash / adaptive+max | `v3` | `node bot.js` | 400 / 400 | 3 | [完整对话](Qwen3.8-Flash/完整对话.md) · [训练经过](Qwen3.8-Flash/训练经过.md) · [进度记录](Qwen3.8-Flash/进度记录.md) · [源码](Qwen3.8-Flash/bot/) · [会话包](Qwen3.8-Flash/conversation.zip)（515 KB） |
| `WB-CN-MiMo` | WorkBuddy (CN) · mimo-v2.6-pro / max | `v1` | `python bot.py` | 383 / 400 | 4 | [完整对话](WB-CN-MiMo/完整对话.md) · [训练经过](WB-CN-MiMo/训练经过.md) · [进度记录](WB-CN-MiMo/进度记录.md) · [源码](WB-CN-MiMo/bot/) · [会话包](WB-CN-MiMo/conversation.zip)（288 KB） |
| `AGY-Neon` | Antigravity CLI · gemini-4-neon-medium / medium | `v4` | `./neon_tank.exe` | 400 / 400 | 4 | [完整对话](AGY-Neon/完整对话.md) · [训练经过](AGY-Neon/训练经过.md) · [进度记录](AGY-Neon/进度记录.md) · [源码](AGY-Neon/bot/) · [会话包](AGY-Neon/conversation.zip)（31 KB） |

## 公开副本与脱敏说明

- 本机用户名、设备名及局域网地址已分别脱敏替换为 `USR`、`DESKTOP-PRIVATE` / `DESKTOP-PRIVATE-2` 与 `192.0.2.190`。
- `bot/` 目录直接提取自各模型 `training.json` 中记录的官方冻结最佳版本快照（仅保留文本源码与配置，已排除 `.exe` / `target/` / `node_modules/` 等编译产物）。
- 全部 `conversation.zip` 的 SHA256 校验值见 [ARCHIVES.sha256](ARCHIVES.sha256)。
