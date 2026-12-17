# Tank Trouble (Pure-4399 v4.0) — Black-Box Bot SDK

欢迎来到 **Tank Trouble（坦克动荡 · 纯正 4399 v4.0）官方黑盒 Bot 开发与训练环境**。

本分发包仅提供**黑盒无头对战引擎与联机桥接器（`bin/tank_arena.exe`）、语言无关零作弊物理推演模拟器（原生 C-ABI 动态库 `sdk/tank_sim.dll` + 同源 WASM `sdk/sim.wasm`）、机器可读规则表（`docs/rules.json`）、内置原版 Laika 基准对手与六语便携起步模板**，任何语言（Python / Node.js / C++ / Rust / Go / LuaJIT 等）只要能读写标准输入/输出（UTF-8 JSON-Lines）即可平等接入本地评测或联机房间对战。

- 平台：本包为 **Windows x64**，建议解压到非 `Desktop` 的普通本地目录（如 `C:\tank-runs\`）并在包根目录运行，避免受保护目录或部分 CLI 沙箱拦截子进程读取 `budget.json`（`os error 5`）。**强烈建议直接复用同源零作弊物理推演器**：原生 C-ABI 动态库 `sdk/tank_sim.dll` 支持 **Python（内置 `ctypes` 零第三方依赖）、C/C++（`sdk/tank_sim.h` + 便携 `include/json.hpp`）、Rust（`sdk/sim_client.rs`）、Go（`syscall.NewLazyDLL`）** 等任意语言直接调用（单次推演约 0.03 ms）；**Node.js** 另有内置 WebAssembly 零依赖封装 `sdk/sim_client.js` + `sdk/sim.wasm`。冻结 Bot 时把 `tank_sim.dll`（Node.js 为 `sim.wasm` + `sim_client.js`；Python 另加 `sim_client.py`）放进同一目录，无参 `SimClient()` 即可在独立工作目录下正常加载。
- 25 Hz 表示每步 40 ms；Arena / connect 的外部 Bot 回包标准均为 **25 ms**。超时沿用上一帧五键（开局默认松开），不重发队聊；结果中 `thinking_budget.mode` 为 `standard`、`relaxed` 或 `tightened`。正式盲测不传 `--timeout-ms`。
- `--teams 0,0,1,1`：队伍号按槽位顺序给出，全友伤。每拍 `events` 有 12 种可见事件；可选 `say` 最大 64 字符、间隔至少 5 拍，获准后下一拍仅交给其他队友，`team_msgs` 项为 `{from,tick,text}`。自己的开火锁存可见，对手锁存与撞墙随机侧滑不能由观测唯一恢复；模拟器不预知未来刷箱。字段和其余边界见包内指南。

---

## 给 AI 的快速上手

1. **读权威规则与协议字典**：先读 `docs/rules.json`（或运行 `./bin/tank_arena.exe rules --json`）获取精确物理/武器常数，再读 `docs/BOT_SDK_4399.md` 了解 `TickObservation`（含每帧 12 类 `events` 可见事件流与组队 `team_msgs`）、`BotAction`（5 键输入、回显 `round`/`tick`、可选 `say` 队内传话）与 `sdk/sim.wasm` 推演边界。
2. **自由选语言与起步模板**：六套模板均已平等接入同源零作弊模拟器与启动预热，且只含最小 I/O 骨架（不预设固定策略），你可自由选择最擅长的语言与策略架构：
   - `templates/python/`：零第三方依赖（标准库 `ctypes` 直连 `sdk/tank_sim.dll`，不再需要安装 `wasmtime`）；
   - `templates/node/`：零 npm 依赖（内置 WebAssembly 直连 `sdk/sim.wasm`）；
   - `templates/cpp/`：便携单头文件 `include/json.hpp` + `sdk/tank_sim.h`（直连 `sdk/tank_sim.dll`，无需 `.lib`）；
   - `templates/rust/`：独立 Cargo 工程 + 零外部 FFI 依赖 `src/sim_client.rs`（直连 `sdk/tank_sim.dll`）；
   - `templates/go/`：零 cgo、零第三方包（纯标准库 `syscall.NewLazyDLL` + `encoding/json` 直连 `sdk/tank_sim.dll`，`go build -o my_go_bot.exe .`）；
   - `templates/luajit/`：零第三方依赖（内置 `ffi.load` 直连 `sdk/tank_sim.dll` + 单文件 `sdk/json.lua`，0 编译时间、接近 C 的 JIT 速度）；
   - 其他支持 C-ABI 的语言也可按 `sdk/tank_sim.h` 中的签名直接动态加载 `sdk/tank_sim.dll`。
评测工具默认不传 `--timeout-ms`，请核对 Arena 返回的 `thinking_budget`。`--json` 只输出统计汇总；含阵亡关键帧的完整数据用 `--telemetry <文件>`。脚本遇席位异常、没有有效样本或未达到评测阈值会返回非零，判定细节见指南。

3. **跑换边与多版本评测**：用 `tools/weapon_drills.py` 验证全武器开关，用 `tools/eval_4399_bot.py` 对战 `laika` 换边批量评测；也可在 `./bin/tank_arena.exe` 中多次传入 `--bot` 让新旧版本同场换种子对打。
冻结 Bot 时把 `sdk/tank_sim.dll`（Python 另带 `sdk/sim_client.py`；Node.js 为 `sdk/sim.wasm` + `sdk/sim_client.js`）一并放进 Bot 目录，无参 `SimClient()` 会自动从同目录加载，不受 `--bot-dir` 独立工作目录影响。

4. **查遥测与回放**：通过 `--telemetry logs/report.json` 与 `--replay logs/match.ttrep` 定位死因与超时；`./bin/tank_arena.exe replay logs/match.ttrep --seat 0 --before-death 50` 把录像逐拍展开成 JSON Lines（每席按键、坦克、队聊、想法、阵亡，加 `--seat` 附该席当时收到的观测）。train_4399.py 每局另存 replay.ttrep。

---

## T23：训练（省钱档 / 自由档）

包根的 `budget.json` 写着这个包是哪一档（没有这个文件就是普通开发包，不记账）。竞技场每开一局都看它，不管局是训练工具开的、你直接调 `tank_arena` 开的，还是你自己的脚本开的：

- **省钱档** `{"tier":"saver","max_minutes":30,"max_parallel":4}`：限时 30 分钟，从第一次用竞技场（开局、报进度或查 budget）算起；到点后竞技场拒绝开新局（退出码 3），已经开始的局会跑完。**计时公平规则（起步先开表）**：正式盲测时评测启动器会在启动 AI 前 0 秒自动执行 `./bin/tank_arena.exe budget` 开表；若启动时 `ledger/clock.json` 尚未创建，拿到任务后**第一步必须先执行 `./bin/tank_arena.exe progress 5 "开始读指南并选语言"` 或 `./bin/tank_arena.exe budget` 正式开表**，禁止先离线长时间写代码或跑模拟器自测后再首次调用 `tank_arena`。局数不限，照样记账。最多同时跑 4 局（`train_4399.py` 默认 `--jobs 4`，6～8 人大局自动收敛至 2 并发防挤占），多开的会排队。不准开子代理。**收敛与交付建议（软约束）**：30 分钟是完整研发预算，只要剩余时间仍 > 10 分钟且存在明显失分项（例如对 Laika 任一子模式胜率 < 85%、或不同道具/多人队形仍有明显短板），请优先用 `tank_arena replay` 拆解败局录像继续迭代，不要过早冻结交卷；仅当你通过多轮针对性迭代确认收益已封顶（如连续 2 轮大改无净提升）或临近时限时，再封版交付。
- **自由档** `{"tier":"free"}`：不限时间、局数和并行，照样记账。

~~~sh
./bin/tank_arena.exe budget                     # 已用多久、还剩多久、跑了多少局
./bin/tank_arena.exe progress 30 "经典稳定了，在调乱斗"   # 报进度：0～100 和一句话
python tools/train_4399.py full --run runs/sample --source templates/python --cmd "python starter_bot.py"
python tools/train_4399.py teams --run runs/sample --version v1 --lineup "me,me,me|laika,laika,laika"
python tools/train_4399.py report --run runs/sample
~~~

- 你报的进度用户那边随时看得到；每报一次、每跑完一局，包根的 `进度记录.md` 都会重写。账本在 `ledger/`，不要改也不要删。
- 一次 full 78 局：经典、乱斗各 14 局，相同道具、不同道具各 18 局（每次都是同一套九种），对冻结旧版 14 局。没有“最多几次完整评测”的限制。训练工具每个任务开跑前会打印还剩多少时间、按这个训练目录之前的速度这次约要多久；到点时跑到一半的任务会停下，已跑完的照样记。
- teams 接受任意队形，练什么由你定；用户最后用没见过的种子复测，会考 2v2、3v3、4v4、2v2v2、2v2v2v2、混编，以及 4 人、8 人混战。
- 交付：整个训练目录和所有版本源码、`训练经过.md`（固定六节）、包根的 `进度记录.md`。`thought` 和 `say` 都要做，用户会在回放里看。细节见 `docs/BOT_SDK_4399.md` 开头的“规则速查”和末尾的 T23 一节。

## 目录一览

```text
.
├── budget.json                 # 训练包才有：省钱档或自由档（见上一节）
├── bin/
│   └── tank_arena.exe          # 25Hz 黑盒无头竞技场 + `connect` 联机房间接入桥接器（内置 Laika 基准）
├── sdk/
│   ├── tank_sim.dll            # 语言无关原生 C-ABI 零作弊物理推演模拟器（~0.03ms/次）
│   ├── tank_sim.h              # C/C++17 零依赖单头文件动态加载封装
│   ├── sim_client.py           # Python 零第三方依赖封装（ctypes 直连 tank_sim.dll，回退 sim.wasm）
│   ├── sim_client.rs           # Rust 零外部 crate 依赖动态加载封装
│   ├── sim_client.go           # Go 零 cgo / 零第三方包标准库封装（syscall.NewLazyDLL）
│   ├── sim_client.lua          # LuaJIT 零依赖 FFI 封装（附单文件 json.lua）
│   ├── json.lua                # MIT 单文件 JSON 编解码器（供 LuaJIT 使用）
│   ├── sim.wasm                # 同源 WASM 版推演模拟器（供 Node.js 或回退）
│   └── sim_client.js           # Node.js 零 npm 依赖封装
├── docs/
│   ├── BOT_SDK_4399.md         # Protocol v1 协议字典（含 events / team_msgs / connect）与 4399 物理手册
│   └── rules.json              # 权威物理与武器常数（由 tank_arena rules --json 自动导出）
├── templates/
│   ├── python/                 # starter_bot.py（零依赖接入 tank_sim.dll + 预热）+ bot.json
│   ├── node/                   # starter_bot.js（零依赖接入 sim.wasm + 预热）+ bot.json
│   ├── rust/                   # 独立 Rust 工程（接入 tank_sim.dll + 预热）+ bot.json
│   ├── cpp/                    # starter_bot.cpp + 便携 include/json.hpp + bot.json（接入 tank_sim.dll）
│   ├── go/                     # 独立 Go 工程（零 cgo / 零依赖接入 tank_sim.dll）+ bot.json
│   └── luajit/                 # starter_bot.lua（零依赖 FFI 接入 tank_sim.dll）+ bot.json
└── tools/
    ├── train_4399.py           # 完整评测、冻结版本、道具覆盖、任意队形组队与报告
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
