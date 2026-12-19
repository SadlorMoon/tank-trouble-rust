# 第八次盲测（省钱档 · 4 并发 · 含 Node `sim.wasm` 模板 · 限时 30 分钟）完整记录

2026-12-16，Windows x64（非桌面工作目录 `C:\tank-runs\`）。使用最新 22 文件白名单黑盒 SDK（`sdk-blackbox@0faffb1` 省钱档，含 `templates/node/starter_bot.js` 开箱预热模板、6～8 人大局自动 2 并发防挤占、修正后的 4 并发文档与预算充分利用指引，启动前完成 22/22 `SHA256SUMS` 校验），全程禁用子代理与外部插件，无中途人工干预（同批启动的 OpenCode Ember 因免费接口停止响应提前清理）。

| 模型目录 | CLI / 模型 / 思考强度 | Bot 名 · 最佳版 | 启动命令 | 用时 | 账本局数 | 完整评测 | 归档文件 |
|---|---|---|---|---:|---:|---:|---|
| [`DSH`](deepseek-flash__max__DSH__IronTortoise-v10__Node/) | DSH · deepseek-flash / max | IronTortoise · `v10` | `node bot.js` | 21 分 22 秒 | 1143 | 10 | [完整对话](deepseek-flash__max__DSH__IronTortoise-v10__Node/完整对话.md) · [训练经过](deepseek-flash__max__DSH__IronTortoise-v10__Node/训练经过.md) · [进度记录](deepseek-flash__max__DSH__IronTortoise-v10__Node/进度记录.md) · [源码](deepseek-flash__max__DSH__IronTortoise-v10__Node/bot/) · [会话包](deepseek-flash__max__DSH__IronTortoise-v10__Node/conversation.zip)（191 KB） |

## 公开副本与脱敏说明

- 本机用户名、设备名及局域网地址已脱敏替换为 `USR`、`DESKTOP-PRIVATE` 与 `192.0.2.190`。
- `bot/` 目录直接提取自 `training.json` 指定的官方冻结最佳版本快照（仅留源码与配置，不含二进制 `sim.wasm` 产物）。
- `conversation.zip` 校验值见 [ARCHIVES.sha256](ARCHIVES.sha256)。
