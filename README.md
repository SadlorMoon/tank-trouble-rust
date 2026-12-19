# 坦克动荡 Bot SDK（黑盒包，Windows x64 与 Linux x86-64）

Windows 使用根目录的 `省钱档/` 或 `自由档/`。Linux 使用 `linux/省钱档/` 或 `linux/自由档/`。同平台两个档位只差预算配置和相应的校验清单。

## Linux 快速上手

[下载 Linux 版及内置 Go 和 Zig 的离线便携包](https://github.com/SadlorMoon/tank-trouble-rust/releases/tag/sdk-saver-28min)。便携包解压后进入 `portable/`，运行 `./build.sh free` 编译自由档 Go 模板，省钱档使用 `./build.sh saver`。首次构建无需联网或另装 Go、GCC。训练脚本另需 Python 3。

使用普通包时，进入对应档位运行 `sha256sum -c SHA256SUMS`。若 ZIP 解压后丢失执行权限，先运行 `chmod +x bin/tank_arena`。正式训练前以 `./bin/tank_arena budget` 开表。Go 模板需要 cgo 与 C 编译器。

## 两档规则

- `省钱档/`：限时 30 分钟，从 AI 第一次用竞技场算起，到点后不能再开新局（正在跑的局会跑完）；局数不限，最多同时跑 4 局，不准开子代理。用来横向比较模型。开表后未满 28 分钟禁止交卷、提前结束或空等。持续复盘败局、改进策略并实测，记录每次尝试和结果，允许回退无收益的改动。期间可用 `full` 冻结候选。满 28 分钟后才可用 `best --version` 封版、报 `progress 100` 和提交成果。30 分钟后停止开新局，仍可从已冻结版本中选择最佳版本。
- `自由档/`：时间、局数、子代理都不限，竞技场只记账。

## Windows 使用方法

1. 把其中**一个**文件夹整个拷到一个全新的空目录（建议非 `Desktop` 的普通本地目录，例如 `C:\tank-runs\blind-xxx`）。
2. **开始前 0 秒开表（省钱档强烈建议）**：在发提示词给 AI 前，先在新目录里跑一次 `.\bin\tank_arena.exe budget` 正式写入 `ledger/clock.json` 开表，避免模型先离线写代码或调模拟器很久再第一次调用竞技场而多占墙钟时间。
3. 开一个全新的 AI 对话，把对应那一份提示词（主仓库 `docs/ROADMAP.md` 附录 A）整段发过去。不要把另一个文件夹、历史 Bot 或复测种子给 AI。
4. 看进度：双击这里的 `看进度.bat`。它打开一个页面，这台电脑上所有在跑的训练都在这一页里，开几个就排几格，每 10 秒自己刷新。黑窗口开着就一直更新，关掉就停；不开它也不影响训练。
5. 交上来以后在主仓库里跑一键复测：`python tools/retest_4399.py --bot <交上来的 bot 文件夹>`。

每个文件夹里的 `SHA256SUMS` 可以核对文件有没有被改过。
