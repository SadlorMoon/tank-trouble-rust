# 2026-12-19 本机 Bot 补档

本次按源码归并为 29 组，共 161 份通过单局验证的策略版本。每组的 `bot/` 是入口，`versions/` 保存其余版本。组数不代表模型数，也不代表新增了 161 名天梯选手。

| 索引 | 组数 | 版本数 |
|---|---:|---:|
| [第 11 次 · DSH](../第11次/完整记录/README.md) | 1 | 1 |
| [第 12 次 · Ember](../第12次/完整记录/README.md) | 1 | 1 |
| [按交付来源汇总](完整记录/README.md) | 27 | 159 |

[逐版本验收记录](验收.csv) 中的路径相对于 `docs/blind_tests/`。入口文件 SHA-256 按 Git 中的文件字节计算，含其他策略模块的版本还需保留整个目录。

## QW-Tank 新交付

[QW-Tank v5](完整记录/未知__未知__QwenWork__QW-Tank-v5__Python/bot/) 使用 Python，与同名的 C++ v7 分开归档。训练账本列出 v0～v6，v0 与 v1 指向同一份快照，交付入口与账本最佳版 v5 逐字节一致。6 份不同源码均通过下述单局验证。随包报告记录的是原始 Linux 训练环境，公开副本沿用本目录的 Windows 启动方式。

## 收录原则

- 基线为 main 的 `2b67158`。对照已有 Bot 目录及历史训练包，结合入口文件、策略模块与配置核对。忽略换行差异、外围空白、启动描述、SDK 公共依赖和编译产物。同一策略对应多个训练编号时，在验收表中合并编号。
- 第 11、12 次沿用天梯标识。未确定轮次的交付按日期补档，未推定第 10 次的选手。部分目录按策略或来源命名。不同来源的 ApexTank 分开保存。
- 优先展示训练账本指定的最佳版或作者单独交付版。Claude 的交付版与 v6 快照分别保留。TankFox v4 与[第 6 次 DSH](../第6次/完整记录/deepseek-flash__max__DSH__TankFox-v4__Python/bot) 相同，此处只补早期版本。Harrier 的 A、B 来自两个临时席位，未判定强弱。
- 保留可对应的脱敏训练说明、进度和成绩报告。原报告中的路径、训练成绩、版本选择和规则属于当次环境。本次不包含原始会话、整包工作区或本机二进制。QW-Tank v5 另附[账本和回放](完整记录/未知__未知__QwenWork__QW-Tank-v5__Python/README.md)。启动配置统一为 Windows 验证命令，补齐缺失配置，修正一份 JSON 末尾的多余字符。ApexTank-Python 的备用搜索路径改为相对路径。
- 排除 SDK 示例、观测采集脚本、故障注入工具和只有展示网页的交付。GPT-5.6-Luna 的一个早期快照在第 0 拍对空值执行 int 转换而退出，未收录该快照。

## 验证与运行

在 Windows x86-64 下，各版本分别对 Laika 打一局经典模式，种子 4399，单拍预算 25 ms。表中各版本均正常结束，未崩溃，无无效回复。记录取最终归档配置的验证结果。该检查只覆盖此种子和模式，不能据此判断天梯排名、多模式稳定性或原训练过程是否满足后来增加的 28 分钟规则。

复制所选版本整个目录到独立工作目录。运行时依赖取自 [Windows SDK](https://github.com/SadlorMoon/tank-trouble-rust/releases/download/sdk-saver-28min/tank-sdk-windows-x86_64-saver.zip) 解压后的 `saver/`。保留归档中的 sim_client 文件。

- Python 3.12 使用 `python bot.py`，将 `sdk/tank_sim.dll` 放在入口旁。BulletThink 还需安装 wasmtime 并放入 `sdk/sim.wasm`。
- Node.js 使用 `node bot.js`，将 `sdk/sim.wasm` 复制到每个含 `sim_client.js` 的目录，包括组合策略的子目录。
- C++ 使用 MinGW g++，将 `sdk/tank_sim.dll`、`sdk/tank_sim.h` 及 `templates/cpp/include/json.hpp` 放在源码旁。执行 `g++ -std=gnu++17 -O1 -I. bot.cpp -o bot.exe`。Prism 将源文件名改为 `prism.cpp`。启动命令为 `./bot.exe`。

以 Bot 目录为当前目录，使用竞技场绝对路径，按语言替换启动命令。SDK 训练包会按自身规则记账。

```text
tank_arena.exe --bot "cmd:python bot.py" --bot laika --seed 4399 --rounds 1 --timeout-ms 25 --json
```

本次使用本机天梯竞技场。文件 SHA-256 如下。

| 文件 | SHA-256 |
|---|---|
| tank_arena.exe | 3110187c4ac8ce7b6ee789d37e9c0c6a640624b8811c6e78b90c5a72c7855880 |
| tank_sim.dll | b459c20191aeb4a78544913a1e2a30f7c570964ecc645d90331ca8bbf4258d0a |
| sim.wasm | 130c1b869b5b29d425fe9f47f233da8788bd7764875f8ecb6d382c989509773d |
