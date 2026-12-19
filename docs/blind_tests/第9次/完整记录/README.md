# 第九次盲测（省钱档 · 4 并发 · 含 Node `sim.wasm` 模板与 `obs.me` 提示 · 限时 30 分钟）完整记录

2026-12-16，Windows x64（非桌面工作目录 `C:\tank-runs\`）。使用最新 22 文件白名单黑盒 SDK（`sdk-blackbox@b69919d` 省钱档，含 `templates/node/starter_bot.js` 开箱预热与 `obs.me` 合并示范、6～8 人大局自动 2 并发防挤占，启动前完成 22/22 `SHA256SUMS` 校验），全程禁用子代理与外部插件，无中途人工干预。

| 模型目录 | CLI / 模型 / 思考强度 | Bot 名 · 最佳版 | 启动命令 | 用时 | 账本局数 | 完整评测 | 归档文件 |
|---|---|---|---|---:|---:|---:|---|
| [`Ember`](muse-ember-1.1-free__max__OpenCode__EmberOne-v6__Node/) | OpenCode · muse-ember-1.1-free / max | EmberOne · `v6` | `node bot.js` | 10 分 31 秒 | 604 | 6 | [完整对话](muse-ember-1.1-free__max__OpenCode__EmberOne-v6__Node/完整对话.md) · [训练经过](muse-ember-1.1-free__max__OpenCode__EmberOne-v6__Node/训练经过.md) · [进度记录](muse-ember-1.1-free__max__OpenCode__EmberOne-v6__Node/进度记录.md) · [源码](muse-ember-1.1-free__max__OpenCode__EmberOne-v6__Node/bot/) · [会话包](muse-ember-1.1-free__max__OpenCode__EmberOne-v6__Node/conversation.zip)（162 KB） |

## 公开副本与脱敏说明

- 本机用户名、设备名及局域网地址已脱敏替换为 `USR`、`DESKTOP-PRIVATE` 与 `192.0.2.190`。
- `bot/` 目录直接提取自 `training.json` 指定的官方冻结最佳版本快照（仅留源码与配置，不含二进制 `sim.wasm` 产物）。
- `conversation.zip` 校验值见 [ARCHIVES.sha256](ARCHIVES.sha256)。
