# 第 4 次盲测 · Ember（EmberTank v3）

[返回第 4 次盲测总览与三方对比](../第4次.md) · [三场盲测完整归档](完整记录/README.md)

2026-12-14 至 12-15，Windows x64，OpenCode CLI，`opencode/muse-ember-1.1-free / max`，标准档。[黑盒包 e103ab7](https://github.com/SadlorMoon/tank-trouble-rust/tree/e103ab781e7e9f787ab4170583d8d828423f9101) · [提示词](完整记录/muse-ember-1.1-free__max__OpenCode__EmberTank-v3__Python/prompt.txt) · [冻结源码](完整记录/muse-ember-1.1-free__max__OpenCode__EmberTank-v3__Python/bot) · [训练报告](完整记录/muse-ember-1.1-free__max__OpenCode__EmberTank-v3__Python/盲测报告.md) · [账本汇总](完整记录/muse-ember-1.1-free__max__OpenCode__EmberTank-v3__Python/totals.json)

**已有记录核验通过。** 账本共 7 个任务、316 次启动，其中 315 局有效 `normal`，1 次为 `007-teams/021/try-001` 的 shell 超时中断（随后通过 `--resume` 补完）。以下均为本次训练用种子的成绩，按胜–负–平记录。按用户要求没有另跑隐藏种子、独立 2v2 或跨模型对战。

## 三轮完整评测（3/4 轮）

每轮 70 局，每组 7 个种子各换边一次。前四项对手均为 Laika，最后一列为训练内自比。

| 版本 | 经典 | 乱斗 | 相同道具 | 不同道具 | 对上一版 | 状态 |
|---|---|---|---|---|---|---|
| v1 | 7–7–0 | 6–8–0 | 9–5–0 | 7–5–2 | 11–1–2（对 v0） | 正常 70/70 |
| v2 | 7–7–0 | 7–7–0 | 4–9–1 | 7–7–0 | 7–7–0（对 v1） | 正常 70/70 |
| **v3（best）** | **7–7–0** | **7–7–0** | **9–4–1** | **9–5–0** | **7–7–0（对 v2）** | 正常 70/70 |

- `v1`、`v2`、`v3` 在经典模式对 Laika 均为 7–7–0（50.0%），乱斗从 6–8–0 提升至 7–7–0；道具战各轮抽签存在轮换（`v1` 缺 `frag/homing`，`v2` 缺 `gatling/remote`，`v3` 缺 `death_ray/laser`），不可直接跨轮比较单轮道具总分。
- 全三轮完整评测 210/210 局均正常完赛，0 超时、0 崩溃。

## 冻结后专项

- **旧版对照（`005-best`，28 局）**：`v3` 对基线 `v0` 为 **11–1–2**（正 5–1–1 / 反 6–0–1），对上一完整版 `v2` 为 **7–7–0**（正 6–1–0 / 反 1–6–0），28/28 正常。
- **九种道具全覆盖（`006-coverage`，36 局）**：对 Laika 相同道具 `9a` **9–6–3**（正 5–4–0 / 反 4–2–3），不同道具 `9b` **6–12–0**（正 4–5–0 / 反 2–7–0），合计 **15–18–3（41.7%）**，36/36 正常，两席九种道具均无缺项。
- **2v2 团队对照（`007-teams`，40 局有效 + 1 次中断重试）**：两份 `v3` 对两名 Laika，队聊开启 **8–11–1**（40.0%，正 3–6–1 / 反 5–5–0），队聊关闭 **9–10–1**（45.0%，正 4–5–1 / 反 5–5–0），40/40 正常。开启时送达 229/229 条消息，关闭时为 0；两组均出现 1 次友军误伤/误杀，胜负差处于噪声内，未体现队聊增益。

## 核验与复用

- 核对 SDK 清单 `SHA256SUMS` 全部 19 个文件与 `sdk-blackbox@e103ab7` 逐字节一致。
- 核对 `v0`（2 文件）、`v1`、`v2`、`v3`（各 4 文件）冻结快照与账本哈希全部吻合，最终目录 `mybot` 与 `v3` 冻结快照逐文件一致。
- 逐局核对 316 次启动：0 次违规传入 `--timeout-ms`（全程默认 25 ms），315 局有效局均存在非空 `.ttrep` 录像，工具累计 388.985 秒（含 1 次未知中断耗时记录）。[逐组核对结果](完整记录/muse-ember-1.1-free__max__OpenCode__EmberTank-v3__Python/reconciled.json)
- **耗时与用量**：北京时间 23:05:10–次日 00:08:53，约 **63 分 43 秒**。OpenCode 原生导出 280 条消息（279 条含 token 统计），累计未命中缓存输入 766,463、缓存命中 68,482,156（总输入 69,248,619）、输出 100,339、推理 106,211 token。[用量记录](完整记录/muse-ember-1.1-free__max__OpenCode__EmberTank-v3__Python/usage.json)
- **复用方式**：将 [Ember/bot](完整记录/muse-ember-1.1-free__max__OpenCode__EmberTank-v3__Python/bot) 放入对应 SDK 目录（如 `mybot/`），需 Python 3.12+ 与 `wasmtime`（缺 `wasmtime` 时可回退纯几何），在目录内运行 `python bot.py`。完整工作目录与会话见 [完整记录/Ember](完整记录/muse-ember-1.1-free__max__OpenCode__EmberTank-v3__Python)。
