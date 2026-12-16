# 第六次盲测（省钱档 · 限时 30 分钟）完整记录

2026-12-16，Windows x64。以下 5 个独立工作目录均使用同一份黑盒 SDK（`sdk-blackbox@aa0a689` 省钱档，限时 30 分钟、不限局数，启动前均完成 20/20 `SHA256SUMS` 校验）与 `docs/ROADMAP.md` 附录 A 第 6 次省钱档提示词（DSH 开头附加了第一步先按表计时的防偷跑纪律），全程禁用子代理与外部插件，无中途人工干预。

| 模型目录 | CLI / 模型 / 思考强度 | Bot 名 · 最佳版 | 启动命令 | 30 分钟账本局数 | 完整评测 | 归档文件 |
|---|---|---|---|---:|---:|---|
| `Codex` | Codex CLI · gpt-6.2-sol / max | 折线 · `v6` | `node bot.js` | 725 | 6 | [完整对话](Codex/完整对话.md) · [训练经过](Codex/训练经过.md) · [进度记录](Codex/进度记录.md) · [源码](Codex/bot/) · [会话包](Codex/conversation.zip)（108 KB） |
| `DSH` | DSH · deepseek-flash / max | TankFox · `v4` | `python bot.py` | 483 | 4 | [完整对话](DSH/完整对话.md) · [训练经过](DSH/训练经过.md) · [进度记录](DSH/进度记录.md) · [源码](DSH/bot/) · [会话包](DSH/conversation.zip)（156 KB） |
| `Ember` | OpenCode · muse-ember-1.1-free / max | EmberBot · `v4` | `python bot.py` | 476 | 4 | [完整对话](Ember/完整对话.md) · [训练经过](Ember/训练经过.md) · [进度记录](Ember/进度记录.md) · [源码](Ember/bot/) · [会话包](Ember/conversation.zip)（216 KB） |
| `WB-DS` | WorkBuddy (Intl) · deepseek-v4.1-flash / max | BulletThink · `v3` | `python bot.py` | 286 | 3 | [完整对话](WB-DS/完整对话.md) · [训练经过](WB-DS/训练经过.md) · [进度记录](WB-DS/进度记录.md) · [源码](WB-DS/bot/) · [会话包](WB-DS/conversation.zip)（140 KB） |
| `WB-CN-HY4` | WorkBuddy (CN) · hy4std / max | - · `v2` | `python bot.py` | 197 | 2 | [完整对话](WB-CN-HY4/完整对话.md) · [训练经过](WB-CN-HY4/训练经过.md) · [进度记录](WB-CN-HY4/进度记录.md) · [源码](WB-CN-HY4/bot/) · [会话包](WB-CN-HY4/conversation.zip)（112 KB） |

## 公开副本与脱敏说明

- 本机用户名、设备名及局域网地址已脱敏替换为 `USR`、`DESKTOP-PRIVATE` 与 `192.0.2.190`。
- `bot/` 目录直接提取自各家 `training.json` 指定的官方冻结最佳版本快照（仅留源码与配置，不含二进制编译产物）。
- 全部 `conversation.zip` 校验值见 [ARCHIVES.sha256](ARCHIVES.sha256)。
