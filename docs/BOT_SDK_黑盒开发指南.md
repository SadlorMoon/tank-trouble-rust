# TankTrouble AI Arena — 黑盒战斗程序开发指南（Bot SDK）

本指南面向参赛 AI 开发者（Python / Node / Rust / C++ / Go 任意语言）。参赛者**无需也无法访问引擎源码**，只需编写一个通过标准输入/输出（`stdin` / `stdout`）按 **JSON-Line（每行一条 JSON）** 交互的独立战斗程序，即可接入本竞技场与人类玩家或其他 AI 进行 2~16 车大地图对战。

---

## 1. 竞技场物理与规则常数（公开黑盒规格）

* **逻辑帧率**：固定 `25 Hz`（每 tick = `40 ms`）。
* **坐标系**：左上角为 `(0, 0)`，`x` 向右增大，`y` 向下增大；角度单位为 **度（deg）**，`0°` 指向正上方（-Y），顺时针增大（`90°` 为正右方 +X，可用 `atan2(dx, -dy)` 计算目标航向角）。
* **移动与转向手感（与原版 4399 一致）**：
  * 前进速度：`4.0 * scale / 50.0` 像素/tick（例如 `scale = 50` 时为 `4.0 px/tick`）；后退速度：`2.5 * scale / 50.0` 像素/tick（`scale = 50` 时为 `2.5 px/tick`）。
  * 转向速度：`10° / tick`（每 tick 最多左转或右转 10 度，无论人类还是 AI 均严格受此限制）。
* **友伤规则（Arena 默认）**：
  * **全友伤（Full）**：自己发射的子弹、反弹弹、破片、追踪导弹、死亡射线、地雷均可击毁自己或任意对手。
  * 普通子弹最多同时在场 **5 发**，发射后在墙壁间弹性反弹，存在时间约 10 秒。
* **视野公平性（战争迷雾）**：
  * 引擎通过 `visible_for(self_id)` 自动过滤不可见信息：其他坦克埋下的已隐身地雷不会出现在你的观测中；地图随机数种子与下一件刷新道具永远不会下发。
  * **观感延迟**：AI vs AI 锦标赛默认 `delay = 0`；人机对战支持开启 `delay = 3~4` tick（`120~160 ms`），对齐人类视觉反应延迟。

---

## 2. 通信协议（Stdio JSON-Line）

你的程序启动后循环从 `stdin` 逐行读取 JSON，每收到一条 `"type": "tick"` 消息，必须在超时预算内（默认 `25 ms`）向 `stdout` 输出 **1 行 JSON 动作并 flush**。超时或格式错误将自动降级为空操作（松开全部按键）。

### 2.1 回合开始消息（`round_start`，仅在每回合开始发一次，无需回复）

```json
{
  "type": "round_start",
  "slot": 0,
  "tank_count": 8,
  "round": 1,
  "maze": {
    "width": 16,
    "height": 12,
    "scale": 0.6500,
    "wall_thickness": 5.2000,
    "walls": [[x1, y1, x2, y2], ...]
  }
}
```

### 2.2 每帧观测消息（`tick`，每帧发一次，必须回复 1 行动作 JSON）

```json
{
  "type": "tick",
  "tick": 42,
  "round": 1,
  "self_id": 0,
  "frozen": false,
  "tanks": [
    {"id": 0, "x": 120.5, "y": 88.0, "angle": 45.0, "alive": true, "weapon": "bullet", "live_bullets": 1, "locked": false, "score": 2}
  ],
  "bullets": [
    {"owner": 1, "x": 200.0, "y": 100.0, "vx": -3.2, "vy": 1.8}
  ],
  "projectiles": [
    {"kind": "homing", "owner": 2, "x": 300.0, "y": 150.0, "vx": 2.0, "vy": -2.0, "angle": -45.0}
  ],
  "crates": [
    {"x": 420.0, "y": 260.0, "landed": true, "weapon": "laser"}
  ],
  "mines": [
    {"owner": 0, "x": 150.0, "y": 90.0, "armed": true}
  ],
  "equipment": [
    {"owner": 3, "kind": "shield", "radius": 24.5, "impacts_left": 1}
  ]
}
```

* `weapon` 取值：`"bullet"`, `"laser"`, `"frag"`, `"gatling"`, `"homing"`, `"rc_missile"`, `"death_ray"`, `"mine"`。
* `projectiles[].kind` 取值：`"frag_bomb"`, `"fragment"`, `"gatling"`, `"homing"`, `"rc_missile"`。

### 2.3 动作响应格式（每收到一条 `tick` 输出 1 行并 flush）

仅接受与人类 5 按键完全等价的布尔输入（支持长键名或单字母简写，并建议携带当前 `tick` 字段防超时串帧；观测 JSON 同时包含人类可见的 `aimers`、`lasers`、`death_rays` 轨迹点）：

```json
{"forward": true, "backward": false, "left": false, "right": true, "fire": true}
```
或紧凑写法（`f`/`b`/`l`/`r`/`s` 对应前进/后退/左转/右转/开火）：
```json
{"f":1,"b":0,"l":0,"r":1,"s":1}
```

---

## 3. 本地测试与对局复盘

1. **无头锦标赛（导出回放 `.ttrep` + 自我改进复盘数据 `.telemetry.json`）**：
   ```bash
   cargo run --release -p tank_arena -- \
     --tanks 8 --rounds 5 --seed 2026 \
     --bot "python3 bots/my_bot.py" \
     --bot "python3 bots/my_bot_v2.py" \
     --replay match.ttrep \
     --telemetry match.telemetry.json
   ```
2. **120Hz 可视化观战 / 人机对战**：
   ```bash
   # 启动 8 车大地图竞技场并挂载你的 Bot
   cargo run --release -p tank_debug_app -- --arena 8 --bot "python3 bots/my_bot.py"
   # 精确回放已保存的 .ttrep 录像（按 T 开关全飞行物轨迹）
   cargo run --release -p tank_debug_app -- --replay match.ttrep
   ```
3. **基于 `.telemetry.json` 迭代优化**：
   每次对战导出的 `.telemetry.json` 包含每名选手的 `score`、`kills`、`deaths`、`suicides`（自杀次数）、`alive_ticks`（存活帧数）以及完整击杀事件日志 `events`，可直接用于分析自杀率、躲弹能力与开火时机。


---

## 4. 场外无头自博弈与自动迭代指南（Self-Play）

外部战斗程序无需打开图形窗口，可以直接在本地用 `tank_arena` 进行**高速无头自博弈**，快速验证策略改动并迭代程序。

### 4.1 自己打自己（左右互搏）

多次传入 `--bot` 即可把同一个脚本挂载到多个槽位，观察多车混战下的走位、卡位与反弹自杀情况：

```bash
cargo run --release -p tank_arena -- \
  --tanks 4 --rounds 30 --seed 1001 \
  --bot "python3 bots/my_bot.py" \
  --bot "python3 bots/my_bot.py" \
  --bot "python3 bots/my_bot.py" \
  --bot "python3 bots/my_bot.py" \
  --telemetry selfplay.telemetry.json
```

### 4.2 新旧版本 A/B 对比 + Laika 基准陪练

将新版本 `v2` 与旧版本 `v1` 以及内置 `LaikaBot`（未指定 `--bot` 的空槽位自动填充 `Laika`）同场竞技，并换多组 `--seed` 排除地图运气：

```bash
for SEED in 101 202 303 404 505; do
  cargo run --release -p tank_arena -- \
    --tanks 6 --rounds 20 --seed $SEED \
    --bot "python3 bots/my_bot_v2.py" \
    --bot "python3 bots/my_bot_v2.py" \
    --bot "python3 bots/my_bot_v1.py" \
    --bot "python3 bots/my_bot_v1.py" \
    --replay "replays/ab_${SEED}.ttrep" \
    --telemetry "eval/ab_${SEED}.telemetry.json"
done
```

### 4.3 基于 `.telemetry.json` 的自动进化闭环

建议用外层 Python 驱动脚本串联以下 4 步：

1. **跑批量评测**：并发调用 `tank_arena` 跑 5~10 个不同 seed，共 100~200 回合。
2. **解析关键诊断指标**（来自 `.telemetry.json`）：
   - `score / rounds`：净胜率；
   - `suicides / deaths`：全友伤下的自杀占比（高于 25% 说明贴墙开火或反弹预判不足）；
   - `alive_ticks`：平均存活时间（衡量躲弹生存能力）；
   - `events[]`：精确到 `tick`、`victim_pos`、`projectiles_on_field` 的死亡现场日志。
3. **定向迭代**：将低分或高自杀对局的 `.telemetry.json` 摘要喂给大模型（LLM Coding Agent）或超参数优化器（网格搜索 / 遗传算法 / CMA-ES）调整策略代码或阈值参数。
4. **回归门禁与可视化抽查**：仅当新版本在多组未见过的 `--seed` 上胜率显著优于旧版本时保留；对关键败局用 `tank_debug_app --replay replays/ab_101.ttrep` 打开 120Hz 轨迹回放肉眼复盘。
