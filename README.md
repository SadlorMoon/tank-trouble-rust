# TankTrouble Rust — 纯正 4399 v4.0 原版高保真复刻与 Bot 赛博斗蛐蛐平台

用纯 Rust 1:1 高保真复刻经典 4399 版《坦克动荡》（TankTrouble v4.0）！既能开箱即玩原汁原味的 4399 本地对战与桌面/网页/手机跨端联机，又内置完整的 **纯正 4399 Bot SDK、10 项原版武器考场、赛博斗蛐蛐观战、`.ttrep` 回放工坊与一键残局接管**。

---

## 纯正 4399 v4.0 血统亮点

- **10 种原版武器与装备 1:1 复刻**：普通弹（5 发连弹反弹）、激光（Laser）、破片手雷（Frag）、加特林机枪（Gatling）、追踪导弹（Homing）、遥控导弹（RC Missile）、死光（Death Ray）、隐形地雷（Mine）、能量护盾（Shield）、蛮牛冲撞（El Toro）。
- **25 Hz 确定性物理内核**：5 子步滑墙纠偏、21 碰撞探针、7 子步反弹普通弹、道具箱刷取与 3 秒余震结算，任意平台同种子 100% 比特级一致。
- **60 / 90 / 120 / 25 Hz 平滑插值渲染**：桌面端与 Web/WASM 端均支持按 `F4` 随时切换 `60Hz` / `90Hz` / `120Hz` 平滑插值或 `25Hz` 原生怀旧帧率。
- **1:1 原版视觉与音效**：自带 4399 原版完整贴图包（`local_assets/skins/4399_original`）与 30 条原版 WAV 音效（`local_assets/sounds/4399_original`），完整还原爆炸、烟雾、激光瞄准、死光与护盾特效。

---

## 四大核心体验 · 一键快速上手

### 1. 本地 4399 经典游玩（1P / 2P / 3P / 原版 Laika AI）

**Windows 一键启动**：双击根目录下的 [`Start_4399_Classic.cmd`](Start_4399_Classic.cmd)（已自动处理中文路径编译兼容）。

```bash
# 编译并启动桌面端（默认 60Hz，按 F4 循环切换 60/90/120/25Hz）
cargo run --release -p tank_debug_app -- --120hz

# 运行全工作区单元测试
cargo test --workspace
```

---

### 2. 桌面端 + 网页 / 手机端跨端联机

支持桌面原生客户端、PC 浏览器与手机触控端同房实时联机，权威服务器固定 25 Hz 校验防作弊。

1. **启动联机权威服务器**（默认监听 `0.0.0.0:18080`）：双击 [`Start_4399_Server.cmd`](Start_4399_Server.cmd)
2. **桌面端加入房间**：双击 [`Start_4399_Online.cmd`](Start_4399_Online.cmd)（可选参数：`ws://IP:18080 房间名 昵称`）
3. **网页 / 手机端访问**（默认监听 `http://127.0.0.1:8080` 及局域网手机地址）：双击 [`Start_4399_Web.cmd`](Start_4399_Web.cmd)

```bash
# 如需手动重新构建前端 WASM 模块
tools\build_wasm.cmd

# 或直接使用命令行启动服务器与 Web 静态服务
cargo run --release -p tank_server -- --bind 0.0.0.0:18080
python web/serve.py --host 0.0.0.0 --port 8080
```

---

### 3. 全武器 Bot SDK 训练与 10 项武器考场

任何能读写 `stdin`/`stdout` UTF-8 JSON-Lines 的语言（Python / Rust / Node.js / Go / C++）都能在 30 秒内接入纯正 4399 引擎！

- **完整开发指南**：[`docs/BOT_SDK_4399_指南.md`](docs/BOT_SDK_4399_指南.md)
- **开箱即用示例 Bot**：零依赖入门模板 [`bots/starter_4399_bot.py`](bots/starter_4399_bot.py) 与全武器大师 [`bots/master_4399_bot.py`](bots/master_4399_bot.py)

```bash
# 1) 10 项原版武器/装备专项考场（支持 --fast 快速冒烟、--only laser,homing 指定单项）
python tools/weapon_drills.py --bot "cmd:python bots/master_4399_bot.py"
python tools/weapon_drills.py --bot "cmd:python bots/starter_4399_bot.py" --fast

# 2) 镜像换边多子基准评测（每个种子 P0/P1 互换打两场，彻底消除出生点运气）
python tools/eval_4399_bot.py --bot "cmd:python bots/master_4399_bot.py" --seeds 10 --save-best-replay best_win.ttrep

# 3) 直接调用无头竞技场 tank_arena 跑自定义对局
cargo run --release -p tank_arena -- \
  --bot "cmd:python bots/master_4399_bot.py" --name Master4399 \
  --bot laika --name Laika \
  --rounds 5 --crate-max 3 --replay duel.ttrep --json
```

---

### 4. 赛博斗蛐蛐观战、`.ttrep` 回放工坊与一键残局接管

- **实时 120Hz 赛博斗蛐蛐观战**：双击 [`Start_4399_Cricket_Live.cmd`](Start_4399_Cricket_Live.cmd)，实时观看 `Master4399` vs `Sniper`（几何狙击手） vs `Rusher`（重装突击手） vs `Laika` 四方混战（支持气泡思考词 `L` 与轨迹尾迹 `X`）。
- **锦标赛天梯 & Top-3 精彩回放策展**：运行 [`tools/cricket_tournament.py`](tools/cricket_tournament.py)，自动完成 **镜像 1v1 循环赛 + 多人 FFA 道具大乱斗**，输出完整排行榜并精选 3 场最刺激的 `.ttrep` 回放与 `manifest.json` 存入 `sample_replays/`：
  ```bash
  # 运行完整赛博斗蛐蛐锦标赛并策展 sample_replays/
  python tools/cricket_tournament.py

  # 自定义参赛名单与局数
  python tools/cricket_tournament.py \
    --roster "Master4399=cmd:python bots/master_4399_bot.py,Laika=laika,Starter4399=cmd:python bots/starter_4399_bot.py" \
    --rounds-per-pair 3 --ffa-rounds 4 --curate-dir sample_replays
  ```
- **`.ttrep` 回放播放与一键残局接管**：双击 [`Start_4399_Replay.cmd`](Start_4399_Replay.cmd) 默认播放精选巅峰单挑回放，或**将任意 `.ttrep` 文件直接拖放到 `Start_4399_Replay.cmd` 图标上**即可播放；回放途中按 **`G`** 随时暂停历史、亲自接管坦克改写战局，按 **`Backspace`** 一键回到回放时间线！

---

## 工作区结构（8 个 Crate + 工具与素材）

| 目录 | 职责 |
| --- | --- |
| `crates/tank_core` | 固定 25 Hz 确定性无头物理内核（迷宫生成、5 子步滑墙、21 探针碰撞、7 子步反弹、10 种原版武器与装备、道具箱、3 秒余震结算） |
| `crates/tank_ai` | 1:1 复刻原版 Laika AI（迷宫距离场、反弹预判、躲弹决策与全武器释放） |
| `crates/tank_net` | 桌面端、服务器与 Web 端共用的纯 Rust 联机协议与输入同步结构 |
| `crates/tank_server` | 25 Hz 权威多人联机 WebSocket 服务器（房间管理、补位 Laika、断线重连） |
| `crates/tank_wasm` | 编译至浏览器运行的 WASM 物理与预测模块（供 `web/` 桌面与手机端调用） |
| `crates/tank_arena` | 纯正 4399 无头 Bot SDK 竞技场 CLI、JSON-Lines 子进程桥、遥测统计与 `.ttrep` v1 录制编码器 |
| `crates/tank_debug_app` | 原生桌面客户端（经典本地游玩、联机客户端、赛博斗蛐蛐观战、`.ttrep` 回放工坊与残局接管） |
| `crates/tank_parity` | 4399 原版行为一致性与确定性校验工具 |
| `bots/` & `docs/` | 5 支零依赖纯 4399 Python Bot（`master_4399_bot.py` 全武器大师、`sniper_4399_bot.py` 几何狙击手、`rusher_4399_bot.py` 重装突击手、`trapper_4399_bot.py` 幽灵陷阱师、`starter_4399_bot.py` 入门模板）与完整中文 SDK 指南 |
| `tools/` | 10 项武器考场（`weapon_drills.py`）、镜像评测器（`eval_4399_bot.py`）、赛博斗蛐蛐锦标赛策展器（`cricket_tournament.py`）、WASM 构建脚本 |
| `web/` | 零构建纯原生网页/手机触控端与静态资源服务器（`serve.py`） |
| `local_assets/` | 4399 原版完整贴图包与 30 条原版 WAV 音效包 |

---

## 常用键位速查表

### 经典本地游玩
- **P1 玩家**：方向键移动，`M` 开火（单人/多人模式自动匹配 4399 原版键位）
- **P2 玩家**：`E/S/D/F` 或 `W/A/S/D` 移动，`Q` / `Space` 开火
- **P3 玩家**：鼠标移动 + 左键开火
- **通用功能键**：
  - `Esc`：打开 / 关闭 4399 主菜单（切换模式与武器池开关）
  - `F4`：循环切换渲染帧率（`60Hz插值` -> `90Hz插值` -> `120Hz插值` -> `25Hz原生`）
  - `R`：重开当前回合
  - `U`：静音 / 取消静音
  - `V`：切换 4399 原版贴图 / 矢量模式
  - `1`–`0` / `C` / `P`：沙盒切换武器与护盾/蛮牛、刷道具箱、显示碰撞探针

### 联机大厅（`Start_4399_Online.cmd`）
- `B`：房主向房间添加 1 名 Laika AI
- `Enter` / `Space`：房主开始对局

### 赛博斗蛐蛐观战（`Start_4399_Cricket_Live.cmd`）
- `L`：显示 / 隐藏 Bot 名称标签与思考气泡
- `X`：显示 / 隐藏坦克与弹道轨迹线
- `F4` / `U` / `R`：切换帧率 / 静音 / 立即重开

### 回放工坊与残局接管（`Start_4399_Replay.cmd`）
- `Space`：暂停 / 继续播放
- `Left` / `Right`：时间线快退 / 快进微调
- `[` / `]`：减速 / 加速播放倍率
- `G`：**一键残局接管**（从当前回放帧直接切入实战操控）
- `Backspace`：退出残局接管，返回回放时间线
- `F4`：切换 60 / 90 / 120 / 25 Hz 渲染帧率
