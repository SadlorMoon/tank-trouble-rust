# 第六次盲测（省钱档 · 限时 30 分钟）完整记录

2026-12-16，Windows x64。以下 5 个独立工作目录均使用同一份黑盒 SDK（`sdk-blackbox@aa0a689` 省钱档，限时 30 分钟、不限局数，启动前均完成 20/20 `SHA256SUMS` 校验）与 `docs/ROADMAP.md` 附录 A 第 6 次省钱档提示词（DSH 开头附加了第一步先按表计时的防偷跑纪律），全程禁用子代理与外部插件，无中途人工干预。

| 模型目录 | CLI / 模型 / 思考强度 | Bot 名 · 最佳版 | 启动命令 | 30 分钟账本局数 | 完整评测 | 归档文件 |
|---|---|---|---|---:|---:|---|
| [`Codex`](gpt-6.2-sol__max__Codex-CLI__折线-v6__Node/) | Codex CLI · gpt-6.2-sol / max | 折线 · `v6` | `node bot.js` | 725 | 6 | [完整对话](gpt-6.2-sol__max__Codex-CLI__折线-v6__Node/完整对话.md) · [训练经过](gpt-6.2-sol__max__Codex-CLI__折线-v6__Node/训练经过.md) · [进度记录](gpt-6.2-sol__max__Codex-CLI__折线-v6__Node/进度记录.md) · [源码](gpt-6.2-sol__max__Codex-CLI__折线-v6__Node/bot/) · [会话包](gpt-6.2-sol__max__Codex-CLI__折线-v6__Node/conversation.zip)（108 KB） |
| [`DSH`](deepseek-flash__max__DSH__TankFox-v4__Python/) | DSH · deepseek-flash / max | TankFox · `v4` | `python bot.py` | 483 | 4 | [完整对话](deepseek-flash__max__DSH__TankFox-v4__Python/完整对话.md) · [训练经过](deepseek-flash__max__DSH__TankFox-v4__Python/训练经过.md) · [进度记录](deepseek-flash__max__DSH__TankFox-v4__Python/进度记录.md) · [源码](deepseek-flash__max__DSH__TankFox-v4__Python/bot/) · [会话包](deepseek-flash__max__DSH__TankFox-v4__Python/conversation.zip)（156 KB） |
| [`Ember`](muse-ember-1.1-free__max__OpenCode__EmberBot-v4__Python/) | OpenCode · muse-ember-1.1-free / max | EmberBot · `v4` | `python bot.py` | 476 | 4 | [完整对话](muse-ember-1.1-free__max__OpenCode__EmberBot-v4__Python/完整对话.md) · [训练经过](muse-ember-1.1-free__max__OpenCode__EmberBot-v4__Python/训练经过.md) · [进度记录](muse-ember-1.1-free__max__OpenCode__EmberBot-v4__Python/进度记录.md) · [源码](muse-ember-1.1-free__max__OpenCode__EmberBot-v4__Python/bot/) · [会话包](muse-ember-1.1-free__max__OpenCode__EmberBot-v4__Python/conversation.zip)（216 KB） |
| [`WB-DS`](deepseek-v4.1-flash__max__WorkBuddy-Intl__BulletThink-v3__Python/) | WorkBuddy (Intl) · deepseek-v4.1-flash / max | BulletThink · `v3` | `python bot.py` | 286 | 3 | [完整对话](deepseek-v4.1-flash__max__WorkBuddy-Intl__BulletThink-v3__Python/完整对话.md) · [训练经过](deepseek-v4.1-flash__max__WorkBuddy-Intl__BulletThink-v3__Python/训练经过.md) · [进度记录](deepseek-v4.1-flash__max__WorkBuddy-Intl__BulletThink-v3__Python/进度记录.md) · [源码](deepseek-v4.1-flash__max__WorkBuddy-Intl__BulletThink-v3__Python/bot/) · [会话包](deepseek-v4.1-flash__max__WorkBuddy-Intl__BulletThink-v3__Python/conversation.zip)（140 KB） |
| [`WB-CN-HY4`](hy4std__max__WorkBuddy-CN__HY4-v2__Python/) | WorkBuddy (CN) · hy4std / max | - · `v2` | `python bot.py` | 197 | 2 | [完整对话](hy4std__max__WorkBuddy-CN__HY4-v2__Python/完整对话.md) · [训练经过](hy4std__max__WorkBuddy-CN__HY4-v2__Python/训练经过.md) · [进度记录](hy4std__max__WorkBuddy-CN__HY4-v2__Python/进度记录.md) · [源码](hy4std__max__WorkBuddy-CN__HY4-v2__Python/bot/) · [会话包](hy4std__max__WorkBuddy-CN__HY4-v2__Python/conversation.zip)（112 KB） |

## 公开副本与脱敏说明

- 本机用户名、设备名及局域网地址已脱敏替换为 `USR`、`DESKTOP-PRIVATE` 与 `192.0.2.190`。
- `bot/` 目录直接提取自各家 `training.json` 指定的官方冻结最佳版本快照（仅留源码与配置，不含二进制编译产物）。
- 全部 `conversation.zip` 校验值见 [ARCHIVES.sha256](ARCHIVES.sha256)。
