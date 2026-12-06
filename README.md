# Tank Trouble (Pure-4399 v4.0) — Black-Box Bot SDK

欢迎来到 **Tank Trouble（坦克动荡 · 纯正 4399 v4.0）官方黑盒 Bot 开发与训练环境**。

本分支仅提供**黑盒无头对战引擎、5 大内置黑盒对手、三语起步模板与自动化评测工具**，任何语言（Rust / C++ / Go / Python / RL 等）只要能读写标准输入/输出（UTF-8 JSON-Lines）即可接入对战。

---

## 目录一览

```text
.
├── bin/
│   ├── tank_arena.exe          # 25Hz 黑盒无头竞技场（内置 5 大黑盒对手）
│   └── tank_viewer.exe         # .ttrep 录像可视化播放器（--replay <path>）
├── docs/
│   └── BOT_SDK_4399.md         # 完整 Protocol v1 协议字典与 4399 物理手册
├── templates/
│   ├── rust/                   # 独立 Rust 模板工程（< 0.1 ms/tick，最高性能推荐）
│   ├── python/starter_bot.py   # 零依赖 Python 3 起步模板
│   └── cpp/starter_bot.cpp     # 零依赖 C++17 起步模板
└── tools/
    ├── eval_gauntlet.py        # 5 大对手多核并行镜像考场 + 死因剖析 + 最惨败局导出
    ├── weapon_drills.py        # 10 种原版武器/装备专项体检
    ├── eval_4399_bot.py        # 单对手镜像批量评测
    └── cricket_tournament.py   # 多 Bot 循环赛与混战锦标赛
```

---

## 内置 5 大黑盒对手（直接作为 `--bot` 参数使用）

| 参数名 | 对手风格 | 说明 |
| :--- | :--- | :--- |
| `laika` | 原版 4399 AI | 经典原生闪电反应与寻路 AI |
| `master` | 全武器大师（S 级） | 10 武器全精通，控距与保盾博弈全面 |
| `sniper` | 折射狙击手 | 擅长墙面二次反弹与远程几何狙击 |
| `rusher` | 狂暴突击手 | 高压贴脸逼近与近战爆发压制 |
| `trapper` | 诡雷控场师 | 擅长路口布雷、诱杀与卡位拉扯 |
| `dummy` | 静止靶机 | 调试开火与武器机制专用 |

---

## 30 秒快速开始

### 1. 直接让模板 Bot 与内置对手开打
```bash
# 查看完整引擎 CLI 参数（支持 2~16 人混战、2v2、--teams 任意编队、--brawl-shield 护盾乱斗、--maze、--replay 等）
./bin/tank_arena.exe --help

# Python 模板 vs Laika（5 局）
./bin/tank_arena.exe --bot "cmd:python templates/python/starter_bot.py" --bot laika --rounds 5

# 4 人自由混战示例（自定义 Bot vs Master + Sniper + Rusher）
./bin/tank_arena.exe \
  --bot "cmd:python templates/python/starter_bot.py" \
  --bot master --bot sniper --bot rusher \
  --spread-spawns --maze 10x7 --rounds 3 --replay logs/ffa.ttrep

# 2v2 团队战示例（0&1 红队 vs 2&3 蓝队）
./bin/tank_arena.exe \
  --bot "cmd:python templates/python/starter_bot.py" --bot laika \
  --bot master --bot sniper \
  --team-2v2 --spread-spawns --maze 10x7 --rounds 3

# 任意自定义多人编队示例（支持 1v2 / 1v3 / 2v3 / 2v2v2 / 4v4 等，每槽指定队伍号！）
./bin/tank_arena.exe \
  --bot "cmd:python templates/python/starter_bot.py" --bot master --bot sniper \
  --teams 0,1,1 --spread-spawns --maze 10x7 --rounds 3
```

### 2. 编译高性能独立 Rust Bot（`< 0.1 ms/tick`）
```bash
cd templates/rust
cargo build --release
cd ../..
./bin/tank_arena.exe --bot "cmd:templates/rust/target/release/my_4399_bot.exe" --bot master --rounds 5
```

### 3. 运行 10 项武器体检 & 5 大对手并行考场
```bash
# 10 种武器专项体检
python tools/weapon_drills.py --bot "python templates/python/starter_bot.py"

# 并行挑战全部 5 大内置黑盒对手（自动换边镜像 + 死因剖析 + 导出最惨败局回放）
python tools/eval_gauntlet.py --bot "python templates/python/starter_bot.py" --seeds 6 --workers 4 --json-out logs/gauntlet.json --save-worst-replay logs/worst.ttrep

# 护盾道具乱斗考场（全向 2 次护盾）
python tools/eval_gauntlet.py --bot "python templates/python/starter_bot.py" --seeds 6 --brawl-shield

# 用可视化播放器回放任意 .ttrep 录像
./bin/tank_viewer.exe --replay logs/worst.ttrep
```

详细通信协议、坐标系、上升沿开火铁律与 10 武器参数请阅读：`docs/BOT_SDK_4399.md`。
