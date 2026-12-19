# Bot 归档索引

共 56 组记录。按轮次排列，同一模型在不同轮次的交付分别保留。点击 Bot 名称可直接查看源码。

目录名采用 `模型__思考强度__Harness__Bot及版本__语言`。Harness 指运行模型的客户端或代理框架。版本号来自该次交付或训练账本，不跨项目比较。

## 元数据来源

- 优先采用当轮验收页、训练账本、实际启动配置和会话记录。早期轮次按[历次训练汇编](历次训练心路历程汇编.md)核对。第 11、12 次按运行记录核对。
- 12 月 18 日 GPT 组以原始工作目录标注模型和强度。无法确认的字段保留“未知”。QwenWork 是交付包中的作者或平台标识，未据此推断具体模型。Claude 只确认模型系列。
- [本机补档与复测说明](补档-20261219/README.md) · [逐版本结果](补档-20261219/验收.csv)。早期原始报告、对话和冻结包中的旧路径按历史记录保留。

| 轮次 | 模型 | 强度 | Harness | Bot / 版本 | 语言 |
|---|---|---|---|---|---|
| 0 | DeepSeek-V4-Flash | 未知 | DSH | [dsbot-v1](第0次_早期SDK/DeepSeek-V4-Flash__未知__DSH__dsbot-v1__Rust/bot/) | Rust |
| 0 | DeepSeek-V4-Flash | 未知 | DSH | [dsbot-v2](第0次_早期SDK/DeepSeek-V4-Flash__未知__DSH__dsbot-v2__Rust/bot/) | Rust |
| 0 | GLM-5.4 | 未知 | 未知 | [tankbot](第0次_早期SDK/GLM-5.4__未知__未知__tankbot__Rust/bot/) | Rust |
| 0 | MiniMax-M4 | 未知 | 未知 | [mmbot](第0次_早期SDK/MiniMax-M4__未知__未知__mmbot__Rust/bot/) | Rust |
| 1 | gpt-6.2-sol | ultra | Codex-CLI | [R01](第1次/完整记录/gpt-6.2-sol__ultra__Codex-CLI__R01__Node/) | Node |
| 2 | gpt-6.2-sol | ultra | Codex-CLI | [R02](第2次/完整记录/gpt-6.2-sol__ultra__Codex-CLI__R02__Node/) | Node |
| 3 | gpt-6.2-sol | ultra | Codex-CLI | [折线-v3](第3次/完整记录/gpt-6.2-sol__ultra__Codex-CLI__折线-v3__Python/bot/) | Python |
| 4 | gpt-6.2-sol | ultra | Codex-CLI | [越墙-v4](第4次/完整记录/gpt-6.2-sol__ultra__Codex-CLI__越墙-v4__Node/bot/) | Node |
| 4 | DeepSeek-V4.1-Flash-1214 | max | DSH | [Tide-v1](第4次/完整记录/DeepSeek-V4.1-Flash-1214__max__DSH__Tide-v1__Node/bot/) | Node |
| 4 | muse-ember-1.1-free | max | OpenCode | [EmberTank-v3](第4次/完整记录/muse-ember-1.1-free__max__OpenCode__EmberTank-v3__Python/bot/) | Python |
| 5 | gpt-6.2-sol | max | Codex-CLI | [回廊-v3](第5次/完整记录/gpt-6.2-sol__max__Codex-CLI__回廊-v3__Node/bot/) | Node |
| 5 | deepseek-flash | max | DSH | [BaoFeng-v3](第5次/完整记录/deepseek-flash__max__DSH__BaoFeng-v3__Node/bot/) | Node |
| 5 | muse-ember-1.1-free | max | OpenCode | [EmberTank-v3](第5次/完整记录/muse-ember-1.1-free__max__OpenCode__EmberTank-v3__Python/bot/) | Python |
| 5 | hy4flash-free | max | WorkBuddy-Intl | [Hy-Bot-v2](第5次/完整记录/hy4flash-free__max__WorkBuddy-Intl__Hy-Bot-v2__Python/bot/) | Python |
| 5 | deepseek-v4.1-flash | max | WorkBuddy-Intl | [TankBot-v1](第5次/完整记录/deepseek-v4.1-flash__max__WorkBuddy-Intl__TankBot-v1__Rust/bot/) | Rust |
| 5 | Qwen3.8-Flash | adaptive+max | Qoder-CN | [Forge-v3](第5次/完整记录/Qwen3.8-Flash__adaptive+max__Qoder-CN__Forge-v3__Node/bot/) | Node |
| 5 | mimo-v2.6-pro | max | WorkBuddy-CN | [钢拳-v1](第5次/完整记录/mimo-v2.6-pro__max__WorkBuddy-CN__钢拳-v1__Python/bot/) | Python |
| 5 | gemini-4-neon-medium | medium | Antigravity-CLI | [NeonTank-v4](第5次/完整记录/gemini-4-neon-medium__medium__Antigravity-CLI__NeonTank-v4__Rust/bot/) | Rust |
| 6 | gpt-6.2-sol | max | Codex-CLI | [折线-v6](第6次/完整记录/gpt-6.2-sol__max__Codex-CLI__折线-v6__Node/bot/) | Node |
| 6 | deepseek-flash | max | DSH | [TankFox-v4](第6次/完整记录/deepseek-flash__max__DSH__TankFox-v4__Python/bot/) | Python |
| 6 | muse-ember-1.1-free | max | OpenCode | [EmberBot-v4](第6次/完整记录/muse-ember-1.1-free__max__OpenCode__EmberBot-v4__Python/bot/) | Python |
| 6 | deepseek-v4.1-flash | max | WorkBuddy-Intl | [BulletThink-v3](第6次/完整记录/deepseek-v4.1-flash__max__WorkBuddy-Intl__BulletThink-v3__Python/bot/) | Python |
| 6 | hy4std | max | WorkBuddy-CN | [HY4-v2](第6次/完整记录/hy4std__max__WorkBuddy-CN__HY4-v2__Python/bot/) | Python |
| 7 | deepseek-flash | max | DSH | [Tactician-v7](第7次/完整记录/deepseek-flash__max__DSH__Tactician-v7__Node/bot/) | Node |
| 7 | muse-ember-1.1-free | max | OpenCode | [EmberBot-v6](第7次/完整记录/muse-ember-1.1-free__max__OpenCode__EmberBot-v6__Python/bot/) | Python |
| 8 | deepseek-flash | max | DSH | [IronTortoise-v10](第8次/完整记录/deepseek-flash__max__DSH__IronTortoise-v10__Node/bot/) | Node |
| 9 | muse-ember-1.1-free | max | OpenCode | [EmberOne-v6](第9次/完整记录/muse-ember-1.1-free__max__OpenCode__EmberOne-v6__Node/bot/) | Node |
| 11 | DeepSeek-V4.1-Flash-1214 | max | DSH | [R11-DSH](第11次/完整记录/DeepSeek-V4.1-Flash-1214__max__DSH__R11-DSH__Python/bot/) | Python |
| 12 | muse-ember-1.1-free | max | OpenCode | [R12-Ember](第12次/完整记录/muse-ember-1.1-free__max__OpenCode__R12-Ember__Python/bot/) | Python |
| 补档 | 未知 | 未知 | 未知 | [Aegis-v5](补档-20261219/完整记录/未知__未知__未知__Aegis-v5__Python/bot/) | Python |
| 补档 | 未知 | 未知 | 未知 | [ApexTank-Linux-v4](补档-20261219/完整记录/未知__未知__未知__ApexTank-Linux-v4__Cpp/bot/) | Cpp |
| 补档 | 未知 | 未知 | 未知 | [ApexTank-Cpp-v6](补档-20261219/完整记录/未知__未知__未知__ApexTank-Cpp-v6__Cpp/bot/) | Cpp |
| 补档 | 未知 | 未知 | 未知 | [ApexTank-Python](补档-20261219/完整记录/未知__未知__未知__ApexTank-Python__Python/bot/) | Python |
| 补档 | 未知 | 未知 | 未知 | [BFS-v4](补档-20261219/完整记录/未知__未知__未知__BFS-v4__Python/bot/) | Python |
| 补档 | 未知 | 未知 | 未知 | [BulletThink](补档-20261219/完整记录/未知__未知__未知__BulletThink__Python/bot/) | Python |
| 补档 | 未知 | 未知 | 未知 | [ChampionBot](补档-20261219/完整记录/未知__未知__未知__ChampionBot__Python/bot/) | Python |
| 补档 | Claude-版本未知 | 未知 | 未知 | [ProbeDodger](补档-20261219/完整记录/Claude-版本未知__未知__未知__ProbeDodger__Python/bot/) | Python |
| 补档 | gpt-5.6-luna | max | 未知 | [Luna-Tactical-v5](补档-20261219/完整记录/gpt-5.6-luna__max__未知__Luna-Tactical-v5__Python/bot/) | Python |
| 补档 | gpt-6-astra | max | 未知 | [镜线-v11](补档-20261219/完整记录/gpt-6-astra__max__未知__镜线-v11__Node/bot/) | Node |
| 补档 | gpt-6-luna | max | 未知 | [Luna-v4](补档-20261219/完整记录/gpt-6-luna__max__未知__Luna-v4__Python/bot/) | Python |
| 补档 | gpt-6-sol | max | 未知 | [SolMaze-v15](补档-20261219/完整记录/gpt-6-sol__max__未知__SolMaze-v15__Python/bot/) | Python |
| 补档 | gpt-6.1-sol | max | 未知 | [折角-v12](补档-20261219/完整记录/gpt-6.1-sol__max__未知__折角-v12__Node/bot/) | Node |
| 补档 | gpt-6.1-terra | max | 未知 | [梯间回声-v8](补档-20261219/完整记录/gpt-6.1-terra__max__未知__梯间回声-v8__Python/bot/) | Python |
| 补档 | gpt-6.2-astra | max | 未知 | [折光-v7](补档-20261219/完整记录/gpt-6.2-astra__max__未知__折光-v7__Node/bot/) | Node |
| 补档 | gpt-6.2-sol | max | 未知 | [折影-v10](补档-20261219/完整记录/gpt-6.2-sol__max__未知__折影-v10__Node/bot/) | Node |
| 补档 | gemini-helium-medium | medium | Antigravity | [HeliumTank-v6](补档-20261219/完整记录/gemini-helium-medium__medium__Antigravity__HeliumTank-v6__Python/bot/) | Python |
| 补档 | 未知 | 未知 | 未知 | [Harrier](补档-20261219/完整记录/未知__未知__未知__Harrier__Node/bot/) | Node |
| 补档 | 未知 | 未知 | 未知 | [IRONVEIL](补档-20261219/完整记录/未知__未知__未知__IRONVEIL__Python/bot/) | Python |
| 补档 | 未知 | 未知 | 未知 | [Navigator](补档-20261219/完整记录/未知__未知__未知__Navigator__Python/bot/) | Python |
| 补档 | 未知 | 未知 | 未知 | [Prism-v8](补档-20261219/完整记录/未知__未知__未知__Prism-v8__Cpp/bot/) | Cpp |
| 补档 | 未知 | 未知 | QwenWork | [QW-Tank-v7](补档-20261219/完整记录/未知__未知__QwenWork__QW-Tank-v7__Cpp/bot/) | Cpp |
| 补档 | 未知 | 未知 | 未知 | [Saber](补档-20261219/完整记录/未知__未知__未知__Saber__Python/bot/) | Python |
| 补档 | 未知 | 未知 | 未知 | [SaverBot-v3](补档-20261219/完整记录/未知__未知__未知__SaverBot-v3__Python/bot/) | Python |
| 补档 | 未知 | 未知 | QwenWork | [Sparrow-v3](补档-20261219/完整记录/未知__未知__QwenWork__Sparrow-v3__Python/bot/) | Python |
| 补档 | deepseek-flash | max | DSH | [TankFox-v3](补档-20261219/完整记录/deepseek-flash__max__DSH__TankFox-v3__Python/bot/) | Python |
| 补档 | 未知 | 未知 | QwenWork | [QW-Tank-v5](补档-20261219/完整记录/未知__未知__QwenWork__QW-Tank-v5__Python/bot/) | Python |
