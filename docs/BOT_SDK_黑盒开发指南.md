# TankTrouble AI Arena — 黑盒战斗程序开发指南（Bot SDK）

本指南面向参赛 AI 开发者（Python / Node / Rust / C++ / Go 任意语言）。参赛者**无需也无法访问引擎源码**，只需编写一个通过标准输入/输出（`stdin` / `stdout`）按 **JSON-Line（每行一条 JSON）** 交互的独立战斗程序，即可接入本竞技场与内置强力 AI（`Laika`）、人类玩家或其他外部 AI 进行 2~16 车大地图对战。

---

## 1. 竞技场物理与规则常数（公开黑盒规格）

* **逻辑帧率**：固定 `25 Hz`（每 tick = `40 ms`）。
* **坐标系**：左上角为 `(0, 0)`，`x` 向右增大，`y` 向下增大；角度单位为 **度（deg）**，`0°` 指向正上方（`-Y`），顺时针增大（`90°` 为正右方 `+X`，可用 `math.degrees(math.atan2(dx, -dy))` 计算目标航向角）。
* **比例基准 `scale`**：每回合 `round_start` 中的 `maze.scale` 表示**单个迷宫格子的像素边长**（典型值约 `40 ~ 60`）。定义单位缩放系数 `unit = scale / 50.0`，所有速度与几何尺寸均随 `unit` 等比缩放。

### 1.1 公开物理与武器常数表

| 类别 | 参数 | 公开数值 / 公式 |
| --- | --- | --- |
| **坦克机动** | 前进速度 | `4.0 * scale / 50.0` 像素/tick |
| | 后退速度 | `2.5 * scale / 50.0` 像素/tick |
| | 转向速度 | `10° / tick`（每 tick 最多左转或右转 10°，人机完全一致） |
| | 炮口出弹偏移 | 距坦克中心沿朝向前方 `scale * 4.5 / 16.0` |
| **普通子弹** | 飞行速度 | `4.5 * scale / 50.0` 像素/tick（墙壁弹性反弹） |
| | 存在寿命 | `250 ticks`（10 秒） |
| | 弹容上限 | 每车同场最多 `5` 发 |
| **加特林** | 弹体寿命 | `125 ticks`（5 秒），Arena 模式下离膛即对敌生效 |
| **破片弹** | 破片数量 | 引爆分裂为 `40` 枚高速碎片（撞墙粘附后 20 ticks 淡出），再次按开火键可提前手动引爆 |
| **激光** | 判定方式 | 持有时显示多段反弹瞄准虚线（`aimers`），开火后沿墙反弹发射光束（持续 `8 ticks`） |
| **追踪导弹** | 寻路方式 | 发射短暂启动后自动沿迷宫最短路追踪最近有效目标 |
| **遥控导弹** | 操控方式 | 发射后坦克原地锁定（`locked: true`），左右键转向导弹，再次按开火键取消遥控 |
| **死亡射线** | 蓄力与穿透 | 发射后进入蓄力倒计时（`death_rays[].warmup_left` 递减至 `0` 时激活穿墙主光束，期间坦克锁定） |
| **地雷** | 隐身与触发 | 埋设后短暂显形并武装（`armed: true`），随后对非己方隐身；敌车靠近触发预警环后爆裂为破片 |
| **护盾 / 蛮牛** | ArenaBalanced 规则 | 护盾可反弹普通弹并额外吸收 1 次特殊武器致命打击；蛮牛冲锋期间前角撞击敌车直接击毁 |

* **友伤规则（Arena 默认）**：
  * **全友伤（Full）**：自己发射的子弹、反弹弹、破片、追踪导弹、死亡射线、地雷均可击毁自己或任意对手。
* **视野公平性（战争迷雾）**：
  * 引擎自动过滤不可见信息：其他坦克埋下的已隐身地雷不会出现在你的观测中；地图随机数种子与下一件刷新道具永远不会下发。
  * **观感延迟**：AI vs AI 锦标赛默认 `delay = 0`；人机对战支持开启 `delay = 3~4` tick（`120~160 ms`），对齐人类视觉反应延迟。

---

## 2. 通信协议（Stdio JSON-Line）

你的程序启动后循环从 `stdin` 逐行读取 JSON，每收到一条 `"type": "tick"` 消息，必须在超时预算内（默认 `25 ms`）向 `stdout` 输出 **1 行 JSON 动作并 flush**。超时或格式错误将自动降级为空操作（松开全部按键）。**调试日志请统一打印到 `stderr`**（引擎会自动捕获最后 20 行写入 `.telemetry.json`，绝不要向 `stdout` 打印非动作内容）。

### 2.1 回合开始与结束消息（`round_start` / `round_end`，均无需回复）

```json
{
  "type": "round_start",
  "protocol_version": 2,
  "slot": 0,
  "tank_count": 4,
  "round": 1,
  "tick_hz": 25,
  "delay_ticks": 0,
  "timeout_ms": 25,
  "maze": {
    "width": 10,
    "height": 8,
    "scale": 50.0000,
    "wall_thickness": 5.0000,
    "walls": [[x1, y1, x2, y2], ...]
  }
}
```

每回合结束切入下一回合前，宿主会发送 1 条 `round_end` 通知（无需回复，供自学习/强化学习 Bot 结算回合胜负与清理缓存）：

```json
{"type": "round_end", "round": 1, "tick": 320, "scores": [2, 1, 0, 0]}
```

### 2.2 每帧观测消息（`tick`，每帧发一次，必须回复 1 行动作 JSON）

```json
{
  "type": "tick",
  "tick": 42,
  "round": 1,
  "self_id": 0,
  "phase": "playing",
  "frozen": false,
  "tanks": [
    {"id": 0, "team": null, "x": 120.5, "y": 88.0, "angle": 45.0, "alive": true, "weapon": "bullet", "live_bullets": 1, "locked": false, "score": 2}
  ],
  "bullets": [
    {"owner": 1, "x": 200.0, "y": 100.0, "vx": -3.2, "vy": 1.8}
  ],
  "projectiles": [
    {"kind": "homing", "owner": 2, "x": 300.0, "y": 150.0, "vx": 2.0, "vy": -2.0, "angle": -45.0, "homing_active": true, "homing_target": 0}
  ],
  "crates": [
    {"x": 420.0, "y": 260.0, "landed": true, "weapon": "laser"}
  ],
  "mines": [
    {"owner": 0, "x": 150.0, "y": 90.0, "armed": true, "detonation_left": null, "trigger_radius": 28.0}
  ],
  "equipment": [
    {"owner": 3, "kind": "shield", "radius": 24.5, "impacts_left": 1},
    {"owner": 1, "kind": "el_toro", "phase": "charging", "ticks_left": 6, "impacts_left": 3}
  ],
  "aimers": [
    {"owner": 1, "points": [[120.0, 88.0], [180.0, 50.0]]}
  ],
  "lasers": [
    {"owner": 1, "points": [[120.0, 88.0], [260.0, 12.0]]}
  ],
  "death_rays": [
    {"owner": 2, "warmup_left": 6, "active": false, "active_left": 0, "points": [[300.0, 150.0], [450.0, 150.0]]}
  ],
  "team_pings": [
    {"sender": 1, "tick": 40, "kind": "focus", "target": 2, "x": 300.0, "y": 150.0},
    {"sender": 3, "tick": 35, "kind": "mine_warning", "x": 140.0, "y": 110.0}
  ]
}
```

* `phase`：回合阶段，取值 `"playing"` / `"aftermath"` / `"frozen"` / `"reset"`（同时保留布尔字段 `"frozen"` 兼容旧版 Bot）。
* `team`：`null` 表示自由混战（FFA），整数 `1..=4`（红=1、蓝=2、绿=3、黄=4）表示所属阵营队伍（同队为队友）。
* `weapon` 取值：`"bullet"`, `"laser"`, `"frag"`, `"gatling"`, `"homing"`, `"rc_missile"`, `"death_ray"`, `"mine"`。
* `projectiles[].kind` 取值：`"frag_bomb"`, `"fragment"`, `"gatling"`, `"homing"`, `"rc_missile"`。其中 `homing` 额外提供人类肉眼可见的锁敌状态 `homing_active` 与目标槽位 `homing_target`（原版锁定后尾烟染为目标队色）。
* `mines[]`：仅包含已显形或己方埋设的地雷（隐身敌雷严格过滤）；`detonation_left` 为非 `null` 时表示已触发引爆倒计时，`trigger_radius` 为触发半径。
* `equipment[]`：`el_toro` 提供 `phase`（`"ready"` / `"charging"` / `"running"`）与当前阶段剩余帧 `ticks_left`。
* `team_pings[]`：公开标准的队内战术信号（仅在团队模式下由引擎按 `team` 严格隔离下发，敌方不可见，FFA 恒为空数组 `[]`）。支持 5 种标准语义：
  * `"focus"`（附带 `"target"` 敌方槽位）：队友正在追击/集火该目标；
  * `"hold_line"`：队友正在激光/死光架线，尽量勿横穿其枪线；
  * `"take_crate"`：队友正前往 `(x, y)` 拾取道具箱，避免扎堆抢箱；
  * `"mine_warning"`：队友在 `(x, y)` 埋设了地雷（含隐身雷），队友可提前绕行；
  * `"retreat"`：队友正被火力逼退，注意让开撤退路线。
* **折线拐点精简（v2 协议提速）**：`aimers[].points`、`lasers[].points` 与 `death_rays[].points` 已在协议层自动合并共线中间采样点，仅保留**起点、每次墙壁反射拐点（或弧线关键转折点）与当前终点**（例如激光由原 560 点压为 2~9 个拐点，几何线段完全等价）。你的 Bot 应将相邻两点 `[p[i], p[i+1]]` 视作连续线段做碰撞/避障计算，**切勿**假设相邻两点间隔固定为单子步距离。
* **跨平台比特级确定性**：内核数学函数（`sin`/`cos`/`atan2`/`hypot`）已统一使用纯 Rust `libm` 双精度实现，相同 `seed` 与输入流在 Windows / Linux / macOS / Android / WASM 上产生完全一致的战场结果。

### 2.3 动作响应格式（每收到一条 `tick` 输出 1 行并 flush）

仅接受与人类 5 按键完全等价的布尔输入（支持长键名或单字母简写），**强烈建议回传当前 `"tick"` 字段**，以便引擎自动丢弃超时迟到帧、防止跨帧错位：

```json
{"tick": 42, "forward": true, "backward": false, "left": false, "right": true, "fire": true}
```
或紧凑写法（`f`/`b`/`l`/`r`/`s` 对应前进/后退/左转/右转/开火）：
```json
{"tick":42,"f":1,"b":0,"l":0,"r":1,"s":1}
```

团队模式下，动作 JSON 可**可选**附带 1 条标准 `"ping"` 对象向同队队友（包括跨电脑的其他玩家 Bot 与内置 Laika）广播战术信号（仅接受上述 5 种公开语义，不含任意私有载荷）：
```json
{"tick":42,"f":1,"b":0,"l":0,"r":0,"s":0,"ping":{"kind":"focus","target":6,"x":310.0,"y":120.0}}
{"tick":43,"f":1,"b":0,"l":0,"r":0,"s":1,"ping":{"kind":"mine_warning","x":140.0,"y":110.0}}
```

---

## 3. 本地测试与对局复盘

1. **单次无头对战（导出回放 `.ttrep` + 诊断遥测 `.telemetry.json`）**：
   ```bash
   cargo run --release -p tank_arena -- \
     --tanks 4 --rounds 10 --seed 2026 \
     --bot "python3 bots/my_bot.py" \
     --replay match.ttrep \
     --telemetry match.telemetry.json
   ```
   （未通过 `--bot` 指定的槽位自动由内置强力 AI `Laika` 填充；团队全友伤赛可附加 `--teams 1,1,1,1,2,2,2,2` 指定每席位阵营 `1..=4`。）

   **原生多线程批量对局（无需 Python 外壳，极速统计多 Seed 汇总得分/K/D/自杀/超时）**：
   ```bash
   cargo run --release -p tank_arena -- \
     --tanks 4 --rounds 10 \
     --batch-seeds 101,202,303,404,505,606,707,808 --jobs 4 \
     --bot "python3 bots/my_bot.py"
   ```

2. **120Hz 可视化观战 / 人机对战**：
   ```bash
   # 启动 4 车大地图竞技场并挂载你的 Bot
   cargo run --release -p tank_debug_app -- --arena 4 --bot "python3 bots/my_bot.py"
   # 精确回放已保存的 .ttrep 录像（按 X 开关全飞行物轨迹）
   cargo run --release -p tank_debug_app -- --replay match.ttrep
   ```

3. **`.telemetry.json` 诊断字段说明**：
   - `bots[]`：`score`、`kills`、`deaths`、`suicides`、`alive_ticks`、`shots_fired`（开火数）、`crates_picked`（拾箱数）、`idle_ticks`（原地静止/卡墙帧数）、`timeouts`（单步超时次数）、`exit_code`（若提前崩溃则为退出码，正常为 `null`）、`stderr_tail`（最近 20 行标准错误输出）；
   - `events[]`：每条击杀/阵亡记录包含 `tick`、`round`、`killer`、`victim`、`suicide`、`victim_pos`、`victim_angle`、`killer_weapon`、`victim_weapon`、`nearest_threat_kind`（阵亡瞬间最近威胁类型）与 `nearest_threat_dist`。

---

## 4. 场外无头自博弈与自动迭代闭环（Self-Play & Eval）

### 4.1 导出纯黑盒目录（防作弊隔离）

在仓库根目录运行打包脚本，将编译后的 `tank_arena`、本指南、`eval_bot.py` 与零策略空壳模板 `bot_template.py` 导出到不含任何源码的独立目录：

```bash
python3 tools/package_bot_sdk.py --build --out dist_bot_sdk
```

将该目录直接交给任意 AI Coding Agent 即可开始纯黑盒开发与自我迭代。

### 4.2 一键多 Seed 并发评测（`eval_bot.py`）

1. **对战内置 Laika 基准**：
   ```bash
   python3 tools/eval_bot.py \
     --bot "python3 my_bot.py" \
     --mode vs-laika --tanks 4 --rounds 10 \
     --seeds 101,202,303,404,505 --save-replays
   ```
2. **自己打自己（左右互搏）**：
   ```bash
   python3 tools/eval_bot.py \
     --bot "python3 my_bot.py" \
     --mode selfplay --tanks 4 --rounds 10
   ```
3. **新旧版本 A/B 镜像换边回归**：
   ```bash
   python3 tools/eval_bot.py \
     --mode ab \
     --bot "python3 my_bot_v2.py" \
     --opponent "python3 my_bot_v1.py" \
     --tanks 4 --rounds 15 --seeds 101,202,303,404,505,606
   ```

### 4.3 AI 自动进化 4 步闭环

1. **跑批量评测**：调用 `eval_bot.py` 并发跑 5~10 个不同 seed（共 50~150 回合），生成 `eval_out/eval_report.json`。
2. **读诊断指标**：
   - 先查 `crashes` / `stderr_samples` / `timeouts`（确保 0 崩溃、超时接近 0）；
   - 再查 `idle_rate`（卡墙/静止占比）、`suicide_rate`（全友伤自杀占比，高于 25% 说明贴墙开火或反弹预判不足）、`death_by_threat`（主要死因分布）。
3. **定向改写代码**：把 `eval_report.json` 与低分对局的 `seed_*.telemetry.json` 喂给大模型或参数优化器修改 Bot 代码。
4. **多 Seed 回归门禁 + 回放抽查**：仅当新版本在未见过的 `--seeds` 上胜率与 K/D 稳定优于旧版本时保留，并用 `tank_debug_app --replay eval_out/seed_101.ttrep` 肉眼复盘关键败局。

---

## 5. 远程多人联机接入规范（真人 + Laika + 外部 SDK Bot 混编）

你的 Bot 按本指南完成本地开发后，**无需修改任何协议代码**即可无缝接入未来的远程多人服务器，与真人玩家、内置 `Laika` 以及其他玩家的自研/强化学习 Bot 同局对抗：

1. **零服务端 AI 算力 + 小带宽本地代理架构**：
   - 玩家的 Python / C++ / Rust / PyTorch / ONNX Bot 运行在**玩家本机**，由官方轻量化本地客户端/桥接器通过 `stdin`/`stdout` JSON-Line 喂帧，再将 5 键动作压缩为 **1 字节/tick** 发送到远程服务端（服务器不承担任何外部 Bot 推理算力，也不在公网上发膨胀 JSON）。
   - 对强防作弊排位房间，服务端仅向本地桥接器下发经战争迷雾裁剪后的紧凑二进制增量快照（隐藏敌方隐身地雷与随机种子），桥接器在本地还原为完全相同的 SDK v2 JSON 喂给你的 Bot。
2. **严格单调 `tick` 投递与防串帧要求**：
   - 桥接层内置单调 `(round, tick)` 守卫：即使发生网络回滚（Rollback），外部 Bot 也**绝不会收到倒退或重复的同一 tick**。
   - **联机强制建议**：每帧回复务必回传 `"tick"` 字段（如 `{"tick":42,"f":1,"b":0,"l":0,"r":0,"s":1}`），单步稳态推理耗时控制在 `round_start.timeout_ms`（默认 `25 ms`）以内，并正确处理 `round_start.delay_ticks`（人机混编房通常为 `3~4` tick）。
3. **上线前 2 秒合规体检（`verify_bot.py`）**：
   ```bash
   python3 tools/verify_bot.py --bot "python3 my_bot.py"
   ```
   自动校验多回合切换、无杂散 stdout 输出、`tick` 回传完整性以及 `avg / p95 / steady_max` 延迟是否达标。
