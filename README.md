# Tank Trouble (Pure-4399 v4.0) — Black-Box Bot SDK

欢迎来到 **Tank Trouble（坦克动荡 · 纯正 4399 v4.0）官方黑盒 Bot 开发与训练环境**。

本分发包仅提供**黑盒无头对战引擎与联机桥接器（`bin/tank_arena.exe`）、零作弊物理推演模拟器（`sdk/sim.wasm`）、机器可读规则表（`docs/rules.json`）、内置原版 Laika 基准对手与三语起步模板**，任何语言（Rust / C++ / Go / Python / RL 等）只要能读写标准输入/输出（UTF-8 JSON-Lines）即可接入本地评测或联机房间对战。

- 平台：本包为 **Windows x64**，在解压后的包根目录运行。Python 模板只需本机安装 Python 3，无需源码或 Cargo。
- 25 Hz 表示每步 40 ms；Arena / connect 的外部 Bot 回包标准均为 **25 ms**。超时沿用上一帧五键（开局默认松开），不重发队聊；结果中 `thinking_budget.mode` 为 `standard`、`relaxed` 或 `tightened`。正式盲测不传 `--timeout-ms`。
- `--teams 0,0,1,1`：队伍号按槽位顺序给出，全友伤。每拍 `events` 有 12 种可见事件；可选 `say` 最大 64 字符、间隔至少 5 拍，获准后下一拍仅交给其他队友，`team_msgs` 项为 `{from,tick,text}`。自己的开火锁存可见，对手锁存与撞墙随机侧滑不能由观测唯一恢复；模拟器不预知未来刷箱。字段和其余边界见包内指南。

---

## 给 AI 的快速上手

1. **读权威规则与协议字典**：先读 `docs/rules.json`（或运行 `./bin/tank_arena.exe rules --json`）获取精确物理/武器常数，再读 `docs/BOT_SDK_4399.md` 了解 `TickObservation`（含每帧 12 类 `events` 可见事件流与组队 `team_msgs`）、`BotAction`（5 键输入、回显 `round`/`tick`、可选 `say` 队内传话）与 `sdk/sim.wasm` 推演边界。
2. **选起步模板**：直接复制 `templates/rust/`（独立 Cargo 工程）、`templates/python/starter_bot.py` 或 `templates/cpp/starter_bot.cpp`。
评测工具默认不传 `--timeout-ms`，请核对 Arena 返回的 `thinking_budget`。`--json` 只输出统计汇总；含阵亡关键帧的完整数据用 `--telemetry <文件>`。脚本遇席位异常、没有有效样本或未达到评测阈值会返回非零，判定细节见指南。

3. **跑换边与多版本评测**：用 `tools/weapon_drills.py` 验证全武器开关，用 `tools/eval_4399_bot.py` 对战 `laika` 换边批量评测；也可在 `./bin/tank_arena.exe` 中多次传入 `--bot` 让新旧版本同场换种子对打。
用模拟器时，Python 先在同一解释器中运行 `python -m pip install wasmtime`；Node.js 只需自带的 WebAssembly，无需 npm install。在包根目录运行指南「模拟器最小示例」中的命令即可，文件和路径均相对于包根。

4. **查遥测与回放**：通过 `--telemetry logs/report.json` 与 `--replay logs/match.ttrep` 定位死因与超时；`./bin/tank_arena.exe replay logs/match.ttrep --seat 0 --before-death 50` 把录像逐拍展开成 JSON Lines（每席按键、坦克、队聊、想法、阵亡，加 `--seat` 附该席当时收到的观测）。train_4399.py 每局另存 replay.ttrep。

---

## T12 / T13：一次完整训练

在解压根目录运行（Python 3.9+，无第三方评测依赖）。模板目录可替换成自己的独立源码目录。只运行可信程序，命令由操作者明确确认，工具不读取 bot.json 的命令来启动进程。固定的程序副本不是安全沙盒。

~~~sh
python tools/train_4399.py full --run runs/sample --track standard --source templates/python --cmd "python starter_bot.py"
python tools/train_4399.py best --run runs/sample --version v1
python tools/train_4399.py coverage --run runs/sample --version v1
python tools/train_4399.py teams --run runs/sample --version v1
python tools/train_4399.py report --run runs/sample
~~~

第一次自动另跑一局运行检查来保存 v0；首次完整评测候选记 v1。完整评测 70 局，默认标准档 4 次，另一个新目录可在创建时选 --track free 不限次。两档都不传 --timeout-ms；没有胜率门槛，不会代选 best。完成后回填每轮 notes.json，保留整个训练目录。中断时按 training.json 的 active 恢复（如 python tools/train_4399.py full --run runs/sample --resume）。进程故障、弃权和无效局不能通过重启挑掉。

四组选经典、乱斗、道具战相同/不同、与本次训练的冻结旧版，各行七个种子正反换边。道具按席位固定；单轮实际未覆盖项见 table.txt。coverage 单独实测全部九项，teams 开关队聊各 20 局。模式命令为 --mode classic、--mode brawl（第 75 拍及之后每 50 拍）、--mode item --item-mode same 或 different；旧 --brawl-crates 不等于新乱斗。Bot 的 thought 只用于展示和回放，最多 8 个 Unicode 字符，5 拍限频、50 拍失效，不进入对方或队友程序观测。更详细的口径和提交清单见 docs/BOT_SDK_4399.md。

## 目录一览

```text
.
├── bin/
│   └── tank_arena.exe          # 25Hz 黑盒无头竞技场 + `connect` 联机房间接入桥接器（内置 Laika 基准）
├── sdk/
│   ├── sim.wasm                # 零作弊前瞻物理推演模拟器（C-ABI WASM）
│   ├── sim_client.py           # Python：先 pip install wasmtime
│   └── sim_client.js           # Node：零 npm 依赖的同功能封装
├── docs/
│   ├── BOT_SDK_4399.md         # Protocol v1 协议字典（含 events / team_msgs / connect）与 4399 物理手册
│   └── rules.json              # 权威物理与武器常数（由 tank_arena rules --json 自动导出）
├── templates/
│   ├── rust/                   # 独立 Rust 模板工程（回显 round/tick）
│   ├── python/                 # starter_bot.py + 可选 bot.json
│   └── cpp/starter_bot.cpp     # 零依赖 C++17 起步模板
└── tools/
    ├── train_4399.py           # 两档训练、冻结、四组换边、专项与原始账本
    ├── eval_4399_bot.py        # 单对手镜像批量评测（默认对战 laika）
    ├── weapon_drills.py        # 原版武器/装备专项体检
    └── cricket_tournament.py   # 多 Bot 循环赛与混战锦标赛
```

---

## 内置基准对手（直接作为 `--bot` 参数使用）

| 参数名 | 说明 |
| :--- | :--- |
| `laika` | 原版 4399 基准 AI（公平视野，无透视） |

> 注：本 SDK 对局人数上限为 **8 人**，所有武器均遵循**全友伤**规则，Bot 使用 5 键输入且 0 帧延迟。

---

## 30 秒快速开始

### 1. 导出权威规则表 & 让模板 Bot 与 Laika 开打
```bash
# 查看完整引擎 CLI 参数（支持 2~8 人混战、--teams 任意编队、--mode classic|brawl|item；--brawl-crates 仅旧时钟、connect 联机接入等）
./bin/tank_arena.exe --help

# 查看机器可读权威规则 JSON（与 docs/rules.json 一致）
./bin/tank_arena.exe rules --json

# Python 模板 vs Laika（5 局，导出 .ttrep v2 回放）
./bin/tank_arena.exe --bot "cmd:python templates/python/starter_bot.py" --bot laika --rounds 5 --replay logs/match.ttrep

# 4 人多刷道具混战示例
./bin/tank_arena.exe \
  --bot "cmd:python templates/python/starter_bot.py" \
  --bot laika --bot laika --bot laika \
  --brawl-crates --spread-spawns --maze 10x7 --rounds 3 --replay logs/brawl.ttrep

# 任意自定义多人编队示例（支持 1v2 / 2v2 / 2v3 / 2v2v2 / 4v4 等，每槽指定队伍号，全友伤 + 队内 say/team_msgs 传话！）
./bin/tank_arena.exe \
  --bot "cmd:python templates/python/starter_bot.py" --bot laika --bot laika \
  --teams 0,1,1 --spread-spawns --maze 10x7 --rounds 3
```

### 2. 编译独立 Rust Bot
```bash
cd templates/rust
cargo build --release
cd ../..
./bin/tank_arena.exe --bot "cmd:templates/rust/target/release/my_4399_bot.exe" --bot laika --rounds 5
```

### 3. 运行武器体检与镜像评测
```bash
# 原版武器专项体检
python tools/weapon_drills.py --bot "cmd:python templates/python/starter_bot.py"

# 对战 Laika 自动换边镜像批量评测
python tools/eval_4399_bot.py --bot "cmd:python templates/python/starter_bot.py" --opponent laika --seeds 6
```

### 4. 接入联机房间实时对战（`tank_arena connect`）
```bash
# 一行代码不改，将本地 Bot 坐进联机房间与网页端玩家对战（超时沿用上一帧按键，失步校验退出）
./bin/tank_arena.exe connect \
  --server ws://127.0.0.1:18080 \
  --room room1 \
  --bot "cmd:templates/rust/target/release/my_4399_bot.exe" \
  --name "MyBot"
```
> 注：联机接入由客户端本机计算整局状态，仅用于娱乐对战，不防本机内存/改包作弊，不计入正式排名。

本包可以导出 `.ttrep` 回放，但**不含回放查看器**，不能在包内播放；要观看，需另备兼容的完整游戏客户端。
详细通信协议、12 种事件字典、队内通信规则与 `sdk/sim.wasm` 推演边界请阅读：`docs/BOT_SDK_4399.md`。
