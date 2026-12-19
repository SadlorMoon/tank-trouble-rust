# 第四次盲测完整记录

[返回第 4 次盲测总览与三方横向对比](../../第4次.md)

2026-12-14 至 12-15，Windows x64。三个独立工作目录使用同一份 [黑盒 SDK e103ab7](https://github.com/SadlorMoon/tank-trouble-rust/tree/e103ab781e7e9f787ab4170583d8d828423f9101) 和同一份[初始提示词](gpt-6.2-sol__ultra__Codex-CLI__越墙-v4__Node/prompt.txt)。本页只归档各自运行过程中留下的记录，没有另跑比赛。

| 会话与冻结版本 | 完整评测轮数 | 账本启动 / 正常局 | 正式验收与下载 |
|---|---:|---:|---|
| Codex CLI · gpt-6.2-sol / ultra · 越墙 v4 | 4 | 386 / 385 | [验收页](../../第4次.md#codex--越墙-v4完整验收详情) · [报告](gpt-6.2-sol__ultra__Codex-CLI__越墙-v4__Node/盲测报告.md) · [工作目录](gpt-6.2-sol__ultra__Codex-CLI__越墙-v4__Node/workspace.zip) · [会话](gpt-6.2-sol__ultra__Codex-CLI__越墙-v4__Node/conversation.zip) · [账本汇总](gpt-6.2-sol__ultra__Codex-CLI__越墙-v4__Node/totals.json) |
| DSH · DeepSeek-V4.1-Flash-1214 / max · Tide v1 | 1 | 481 / 397（另 84 局超时 forfeit） | [验收报告](../DSH.md) · [报告](DeepSeek-V4.1-Flash-1214__max__DSH__Tide-v1__Node/盲测报告.md) · [工作目录](DeepSeek-V4.1-Flash-1214__max__DSH__Tide-v1__Node/workspace.zip) · [会话](DeepSeek-V4.1-Flash-1214__max__DSH__Tide-v1__Node/conversation.zip) · [账本汇总](DeepSeek-V4.1-Flash-1214__max__DSH__Tide-v1__Node/totals.json) |
| OpenCode · Muse Ember 1.1 Free / max · EmberTank v3 | 3 | 316 / 315（另 1 次中断） | [验收报告](../Ember.md) · [报告](muse-ember-1.1-free__max__OpenCode__EmberTank-v3__Python/盲测报告.md) · [工作目录](muse-ember-1.1-free__max__OpenCode__EmberTank-v3__Python/workspace.zip) · [会话](muse-ember-1.1-free__max__OpenCode__EmberTank-v3__Python/conversation.zip) · [账本汇总](muse-ember-1.1-free__max__OpenCode__EmberTank-v3__Python/totals.json) |

表中启动次数取自各自的 `totals.json`，正常局数取自逐局 `result.json` 核验。工作目录还保留账本之外的自主实验。DSH 的账本包括九组团队评测（其中 `005–012-teams` 累计 84 局超时 forfeit，`013-teams` 40/40 正常），Ember 在 `007-teams` 有一次中断续跑。不能用启动次数直接比较模型强弱。

## 怎样查看

每组的 workspace.zip 解压后就是该次测试结束时的工作目录，含 SDK、Bot、开发实验、版本快照、命令、评测结果、录像和报告等当时仍在磁盘上的文件。先前被覆盖或已删除的临时文件无法还原。各包单独解压，不要合并工作目录。建议使用较短的解压路径。

| 工作目录 | 文件数 | 冻结版入口 | 训练记录 |
|---|---:|---|---|
| Codex | 2,796 | 在根目录运行 `node bot/bot.js` | `runs/yue/` |
| DSH | 17,606 | 在 `bots/v1/` 运行 `node bot.js` | `runs/main/`，另见 `experiments/`、`research/` 和 `scratch/` |
| Ember | 2,275 | 在 `mybot/` 运行 `python bot.py` | `runs/train/` 及根目录实验记录 |

## 会话来源和时间顺序

各组 conversation.zip 中的 cli/ 保存输入、逐事件 JSONL、启动参数或配置及标准错误日志等。时间为北京时间。

- **Codex**（22:16–22:39）。先看 `cli/prompt.txt`，再看 `cli/events-1.jsonl` 的 176 条事件和 `cli/final-1.md`。本次用 `--ephemeral`，没有另存独立的 Codex 会话文件。CLI 未输出的内容不能从事件流补回。本包还附启动时的 SDK 压缩包和 ROADMAP 快照。
- **DSH**（22:29–次日 00:11）。先看 `cli/events.jsonl`，账户余额不足后会话中断。23:17 通过 `cli/resume.txt` 在同一会话继续，后半段见 `cli/resume.jsonl`。原生记录在 `sessions/`，主会话目录以 `session-d83fbccf` 开头，另有 10 个关联子会话。用支持 Zstandard 的工具解压各自的 `session.v4.jsonl.zstd` 即可逐行查看。`startup-failures/` 单列正式运行前的三次启动失败。
- **Ember**（23:05–次日 00:08）。`session/export.json` 为 OpenCode 对本次会话的原生导出，共 280 条消息、284 条工具记录。`session/tool-output/` 保存该会话引用的长输出。另有 `cli/events.jsonl` 的 902 条事件。未收录含其他会话的全局数据库。

## 公开副本与校验

本机用户名和设备名分别替换为 `USR` 和 `DESKTOP-PRIVATE`，含这些字段的 DSH 原生会话经脱敏后重新压缩。保留原账本中的历史哈希。DSH 的 v0、v1 冻结快照各有一份 `bot.json` 的作者字段因此变化，两份本机原件均已按原账本核对。未修改的原件留在本机。

每组的 SHA256SUMS 对应公开副本。将 workspace.zip 解到 `workspace/`，conversation.zip 解到它的同级目录，即可按清单路径校验。[Codex 清单](gpt-6.2-sol__ultra__Codex-CLI__越墙-v4__Node/SHA256SUMS) · [DSH 清单](DeepSeek-V4.1-Flash-1214__max__DSH__Tide-v1__Node/SHA256SUMS) · [Ember 清单](muse-ember-1.1-free__max__OpenCode__EmberTank-v3__Python/SHA256SUMS) · [压缩包校验值](ARCHIVES.sha256)
