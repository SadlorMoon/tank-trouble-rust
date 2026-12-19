# QW-Tank v5 · Python

[交付版源码](bot/) · [其他版本](versions/) · [训练经过](训练经过.md) · [进度记录](进度记录.md) · [成绩报告](成绩报告.md) · [训练账本和回放](training.zip)

交付配置署名 QwenWork，未标明具体模型或推理强度。账本选定 v5，交付入口与该快照一致。v0 与 v1 共用快照，收在 versions/v1。各版本的 Windows 单局验证见[验收表](../../验收.csv)。

## 原训练环境

将 training.zip 解压到独立目录，得到 ledger 和 runs/v1，包含 593 份回放。归档省略了运行锁和重复的 SDK 动态库。要核对完整快照，请将 [Linux 省钱档 SDK](https://github.com/SadlorMoon/tank-trouble-rust/releases/download/sdk-saver-28min/tank-sdk-linux-x86_64-saver.tar.gz) 里的 sdk/libtank_sim.so 复制到 runs/v1/objects 下的每个快照目录。Linux 运行交付版时将同一文件放在 bot.py 旁边，执行 `python3 bot.py`。

| 文件 | SHA-256 |
|---|---|
| training.zip | 328850fbf14917b80ab1136a37e9325300c5c3cfb89339a5ed25b6a6e42cf877 |
| libtank_sim.so | 6eca60bd3d1927568f38d99ae6a2a28e666ddf2cbabed550ac37b3fe4a9cb9a6 |
| 原始交付包（本机） | 0c6db86d52cd7542595ef44ee38d76626868fd9836047fe363009a731d285614 |
