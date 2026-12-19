# 第七次盲测（省钱档 · 4 并发 · 限时 30 分钟）完整记录

2026-12-16，Windows x64（非桌面工作目录 `C:\tank-runs\`）。以下 2 个独立工作目录均使用同一份新版黑盒 SDK（`sdk-blackbox@a2b7db9` 省钱档，限时 30 分钟、不限局数、最多 4 并发槽位，含 `sim.wasm` 推荐指引与单拍 25 ms 预警，启动前均完成 20/20 `SHA256SUMS` 校验），全程禁用子代理与外部插件，无中途人工干预（DSH 在第 9 步遇 DeepSeek 服务端安全审查断线，由看门狗原会话自动续跑）。

| 模型目录 | CLI / 模型 / 思考强度 | Bot 名 · 最佳版 | 启动命令 | 用时 | 账本局数 | 完整评测 | 归档文件 |
|---|---|---|---|---:|---:|---:|---|
| [`DSH`](deepseek-flash__max__DSH__Tactician-v7__Node/) | DSH · deepseek-flash / max | Tactician · `v7` | `node bot.js` | 15 分 23 秒 | 674 | 7 | [完整对话](deepseek-flash__max__DSH__Tactician-v7__Node/完整对话.md) · [训练经过](deepseek-flash__max__DSH__Tactician-v7__Node/训练经过.md) · [进度记录](deepseek-flash__max__DSH__Tactician-v7__Node/进度记录.md) · [源码](deepseek-flash__max__DSH__Tactician-v7__Node/bot/) · [会话包](deepseek-flash__max__DSH__Tactician-v7__Node/conversation.zip)（155 KB） |
| [`Ember`](muse-ember-1.1-free__max__OpenCode__EmberBot-v6__Python/) | OpenCode · muse-ember-1.1-free / max | EmberBot · `v6` | `python bot.py` | 16 分 58 秒 | 764 | 8 | [完整对话](muse-ember-1.1-free__max__OpenCode__EmberBot-v6__Python/完整对话.md) · [训练经过](muse-ember-1.1-free__max__OpenCode__EmberBot-v6__Python/训练经过.md) · [进度记录](muse-ember-1.1-free__max__OpenCode__EmberBot-v6__Python/进度记录.md) · [源码](muse-ember-1.1-free__max__OpenCode__EmberBot-v6__Python/bot/) · [会话包](muse-ember-1.1-free__max__OpenCode__EmberBot-v6__Python/conversation.zip)（196 KB） |

## 公开副本与脱敏说明

- 本机用户名、设备名及局域网地址已脱敏替换为 `USR`、`DESKTOP-PRIVATE` 与 `192.0.2.190`。
- `bot/` 目录直接提取自各家 `training.json` 指定的官方冻结最佳版本快照（仅留源码与配置，不含二进制 `sim.wasm` 产物）。
- 全部 `conversation.zip` 校验值见 [ARCHIVES.sha256](ARCHIVES.sha256)。
