# Tank Trouble (Pure-4399 v4.0) — Black-Box Bot SDK

欢迎来到 **Tank Trouble（坦克动荡 · 纯正 4399 v4.0）官方黑盒 Bot 开发与训练环境**。

本分支仅提供**黑盒无头对战引擎、零作弊物理推演模拟器（`sdk/sim.wasm`）、机器可读规则表（`docs/rules.json`）、内置原版 Laika 基准对手与三语起步模板**，任何语言（Rust / C++ / Go / Python / RL 等）只要能读写标准输入/输出（UTF-8 JSON-Lines）即可接入对战。

---

## 目录一览

```text
.
├── bin/
│   └── tank_arena.exe          # 25Hz 黑盒无头竞技场（导出 .ttrep v2 回放，内置 Laika 基准）
├── sdk/
│   ├── sim.wasm                # 零作弊前瞻物理推演模拟器（C-ABI WASM）
│   └── sim_client.py           # 可选 Python wasmtime 封装
├── docs/
│   ├── BOT_SDK_4399.md         # Protocol v1 协议字典与 4399 物理手册
│   └── rules.json              # 权威物理与武器常数（由 tank_arena rules --json 自动导出）
├── templates/
│   ├── rust/                   # 独立 Rust 模板工程（< 0.1 ms/tick，回显 round/tick）
│   ├── python/starter_bot.py   # 零依赖 Python 3 起步模板（回显 round/tick）
│   └── cpp/starter_bot.cpp     # 零依赖 C++17 起步模板
└── tools/
    ├── eval_4399_bot.py        # 单对手镜像批量评测（默认对战 laika）
    ├── weapon_drills.py        # 原版武器/装备专项体检
    └── cricket_tournament.py   # 多 Bot 循环赛与混战锦标赛
```

---

## 内置基准对手（直接作为 `--bot` 参数使用）

| 参数名 | 说明 |
| :--- | :--- |
| `laika` | 原版 4399 基准 AI（公平视野，无透视） |
| `dummy` | 静止靶机（调试开火、反弹与武器机制专用） |

> 注：本 SDK 对局人数上限为 **8 人**，所有武器均遵循**全友伤**规则，Bot 使用 5 键输入且 0 帧延迟。

---

## 30 秒快速开始

### 1. 导出权威规则表 & 让模板 Bot 与 Laika 开打
```bash
# 查看完整引擎 CLI 参数（支持 2~8 人混战、--teams 任意编队、--brawl-crates 多刷道具、--maze、--replay 等）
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

# 任意自定义多人编队示例（支持 1v2 / 2v2 / 2v3 / 2v2v2 / 4v4 等，每槽指定队伍号，全友伤！）
./bin/tank_arena.exe \
  --bot "cmd:python templates/python/starter_bot.py" --bot laika --bot laika \
  --teams 0,1,1 --spread-spawns --maze 10x7 --rounds 3
```

### 2. 编译高性能独立 Rust Bot（`< 0.1 ms/tick`）
```bash
cd templates/rust
cargo build --release
cd ../..
./bin/tank_arena.exe --bot "cmd:templates/rust/target/release/my_4399_bot.exe" --bot laika --rounds 5
```

### 3. 运行武器体检与镜像评测
```bash
# 原版武器专项体检
python tools/weapon_drills.py --bot "python templates/python/starter_bot.py"

# 对战 Laika 自动换边镜像批量评测
python tools/eval_4399_bot.py --bot "python templates/python/starter_bot.py" --opponent laika --seeds 6
```

导出的 `.ttrep` v2 回放可直接拖入网页版或桌面版「回放」界面播放与逐帧检视。
详细通信协议、坐标系、全友伤规则与 `sdk/sim.wasm` 推演边界请阅读：`docs/BOT_SDK_4399.md`。
