# Tank Trouble 纯正 4399 v4.0 Bot SDK 开发与实战指南

本指南面向希望从零编写、训练并检验 **Tank Trouble（坦克动荡）4399 v4.0 原版引擎** Bot 的开发者与玩家。无需阅读 Rust 引擎源码，只需阅读本文即可掌握完整通信协议、物理铁律、10 种原版武器与装备的精准操纵秘籍，以及 10 项武器考场与镜像评测流程。

---

## 1. 30 秒快速上手

所有 Bot 通过标准输入/输出（`stdin` / `stdout`）的 **UTF-8 JSON-Lines** 与 `tank_arena` 无头引擎通信：引擎每帧（25 Hz）向 Bot 写入一行 JSON 观测，Bot 立即输出一行 JSON 动作并 **`flush=True`**。任何语言（Python / Node.js / Rust / C++ / Go）只要能读写标准流即可参赛。

在项目根目录 `tank-trouble-rust/` 下执行以下命令：

### 1.1 运行零依赖入门模板 Bot（Python / 原生 Rust）
```bash
# Python 入门 Bot 对战内置 Laika AI（5 局）
./target/release/tank_arena \
  --bot "cmd:python bots/starter_4399_bot.py" \
  --bot laika \
  --rounds 5

# 高性能原生 Rust 模板 Bot（单帧 < 0.1 ms，比 Python 快 50~150 倍！）
cargo build --release -p tank_arena --example starter_rust_bot
./target/release/tank_arena \
  --bot "cmd:target/release/examples/starter_rust_bot.exe" \
  --bot laika \
  --rounds 5
```

### 1.2 运行全武器大师 Bot（`master_4399_bot.py`）或 2v2 / 护盾乱斗
```bash
# 经典 1v1（10 局）
./target/release/tank_arena \
  --bot "cmd:python bots/master_4399_bot.py" \
  --bot laika \
  --rounds 10

# 护盾道具乱斗 1v1（全向 2 次护盾 + 开局刷箱）
./target/release/tank_arena \
  --bot "cmd:python bots/master_4399_bot.py" \
  --bot "cmd:python bots/sniper_4399_bot.py" \
  --brawl-shield --start-equip 0:shield --start-equip 1:shield --spawn-crate-at-start --rounds 5

# 2v2 团队战（0&1 红队 vs 2&3 蓝队）
./target/release/tank_arena \
  --bot "cmd:python bots/master_4399_bot.py" --bot "cmd:python bots/rusher_4399_bot.py" \
  --bot "cmd:python bots/sniper_4399_bot.py" --bot "cmd:python bots/trapper_4399_bot.py" \
  --team-2v2 --spread-spawns --maze 10x7 --rounds 5
```

### 1.3 通过 10 项原版武器专项考场（`tools/weapon_drills.py`）
```bash
# 逐一验收 Bot 对 10 种 4399 武器/装备的掌握度（普通弹、激光、破片、加特林、追踪、遥控、死光、地雷、蛮牛、护盾）
python tools/weapon_drills.py --bot "python bots/starter_4399_bot.py"
python tools/weapon_drills.py --bot "python bots/master_4399_bot.py"
```

### 1.4 5 大内置 Bot 多核并行镜像自迭代考场（`tools/eval_gauntlet.py`，推荐！）
```bash
# 一次并行对阵全部 5 大基准 Bot（Laika / Master4399 / Sniper / Rusher / Trapper）
# 每个种子 P0/P1 换边镜像对局，自动输出胜率、单帧延迟、综合得分(0-100)、死因解剖 JSON 与最惨败局 .ttrep 回放！
python tools/eval_gauntlet.py \
  --bot "target/release/examples/starter_rust_bot.exe" \
  --name "MyRustBot" \
  --seeds 6 --workers 4 \
  --json-out logs/gauntlet_latest.json \
  --save-worst-replay logs/worst_loss.ttrep

# 也可加 --brawl-shield 评测护盾道具乱斗模式：
python tools/eval_gauntlet.py --bot "python bots/my_bot.py" --seeds 6 --brawl-shield
```

### 1.5 单对手镜像基准评测（`tools/eval_4399_bot.py`）
```bash
python tools/eval_4399_bot.py --bot "python bots/master_4399_bot.py" --games 20
```

> **Windows 提示**：如果你的系统使用 `py -3` 或 `python3`，请将上述命令中的 `python` 替换为对应解释器。Bot 必须在输出每行 JSON 后强制刷新缓冲（Python 中 `print(..., flush=True)`），否则引擎会因等待超时而判负。

---

## 2. 4399 v4.0 物理与坐标铁律

以下所有常数均直接对应 4399 原版 ActionScript 1 复刻核心（`tank_core`），写 Bot 时务必严格遵守：

### 2.1 帧率、坐标系与角度约定（极其重要！）
- **固定步长**：**25 Hz**（每 tick 固定 `40 ms`）。一切速度和计时均以 **tick** 为单位。
- **迷宫坐标系**：左上角为原点 `(0, 0)`，**`+X` 向右，`-X` 向左，`+Y` 向下，`-Y` 向上**。
- **缩放单位**：迷宫由 `width × height` 个正方形网格组成，每格边长为 `scale`（常见为 `80.0`，动态地图可能不同）。引擎内部物理缩放基数为：
  ```text
  unit = scale / 50.0
  ```
- **角度约定（Flash `_rotation` 标准）**：
  - **`angle = 0°`** 朝**正上方** `(0, -1)`
  - **`angle = 90°`** 朝**正右方** `(1, 0)`
  - **`angle = 180°`** 朝**正下方** `(0, 1)`
  - **`angle = 270°`（或 `-90°`）** 朝**正左方** `(-1, 0)`
  - 角度**顺时针递增**（按 `right` 增加角度，按 `left` 减少角度）。
- **角度与向量互转公式（直接抄用，绝不出错）**：
  ```python
  import math

  # 朝向角 angle_deg -> 单位方向向量 (dx, dy)
  def angle_to_vec(angle_deg: float) -> tuple[float, float]:
      rad = math.radians(angle_deg)
      return math.sin(rad), -math.cos(rad)

  # 目标向量 (dx, dy) -> 4399 目标角 [0, 360)
  def vec_to_angle(dx: float, dy: float) -> float:
      return math.degrees(math.atan2(dx, -dy)) % 360.0

  # 最短有符号角差 (-180, 180]：>0 需要右转(right)，<0 需要左转(left)
  def angle_diff(current_deg: float, target_deg: float) -> float:
      return (target_deg - current_deg + 180.0) % 360.0 - 180.0
  ```

### 2.2 坦克运动学与碰撞体
| 参数 | 4399 原版公式 / 数值 | 说明 |
| :--- | :--- | :--- |
| 前进速度 | `4.0 * (scale / 50.0)` px/tick | 当 `scale = 80` 时为 `6.4 px/tick` |
| 后退速度 | `2.5 * (scale / 50.0)` px/tick | 前进/后退速度比为 **1.6 : 1** |
| 转向角速度 | **`10.0° / tick`** | 每 tick 分 5 个子步积分；180° 掉头需 18 tick（0.72 秒） |
| 车体缩放 | `tank_scale = 0.55 * scale / 100.0` | 观测中直接提供 `me["tank_scale"]` |
| 底盘半宽 × 半长 | `30.5 * tank_scale` × `40.5 * tank_scale` | 矩形底盘 + 炮塔多边形并集 |
| 近似外接圆半径 | 底盘 `55.0 * tank_scale` / 整车 `75.0 * tank_scale` | 用于快速粗判碰撞与避弹安全裕度 |
| 炮口偏移 | `4.5 / 16.0 * scale` (`0.28125 * scale`) | 沿坦克正前方发射起点 |
| 墙体厚度 | `maze["wall_thickness"]` | 常见约为 `6.4 px`（随迷宫尺寸缩放） |

### 2.3 五键输入与「上升沿触发」铁律
每 tick 只能提交 5 个布尔键：`forward`, `backward`, `left`, `right`, `fire`。

> **最容易踩的坑——开火键上升沿（Rising Edge）机制！**
> 引擎内部判定开火触发的条件是：
> ```text
> pulled = input.fire && !prev_fire
> ```
> 这意味着：
> - **普通弹、激光、破片发射与二次引爆、追踪导弹、遥控发射与取消、死光、地雷、蛮牛冲锋** 全部依赖 **上升沿 `False -> True`**！如果你连续多帧一直输出 `fire=True`，只有第一帧会触发，后续帧都不会发射、也不会引爆破片！
> - **唯一例外是加特林（`gatling`）**：第一帧需要上升沿启动马达，之后**必须连续保持 `fire=True`（`held=True`）** 完成 10 tick 预热并持续连射；一旦中途松开哪怕 1 帧，加特林就会立即停机进入 35+ tick 收枪并作废剩余子弹！

### 2.4 信息公平原则（`visible_for` 隐形地雷裁剪）
4399 原版中，地雷布设完成进入潜伏期后透明度 `_alpha` 降至 `0`（对全场不可见，直到有坦克踩入触发圈重新显形）。
为保证人与 AI、AI 与 AI 的绝对公平，引擎向 Bot 发送快照前会调用 `visible_for`：**所有 `opacity <= 0.0` 的潜伏地雷会从 `obs["mines"]` 中完全移除**（即使是你自己埋的地雷！）。
因此，高阶 Bot 应在本地内存中记录自己曾经布雷的位置，以免自己误踩。

---

## 3. 完整 JSON-Lines 协议字典（Protocol v1）

### 3.1 宿主机 → Bot（`stdin`，每 tick 一行）

#### A. 对局帧消息（`type == "tick"`）
```json
{
  "protocol": 1,
  "type": "tick",
  "tick": 42,
  "round": 1,
  "phase": "playing",
  "my_id": 0,
  "brawl_shield": false,
  "team_2v2": false,
  "maze": {
    "width": 7,
    "height": 5,
    "scale": 80.0,
    "wall_thickness": 6.4,
    "walls": [[0.0, 0.0, 80.0, 0.0], [0.0, 0.0, 0.0, 80.0]]
  },
  "me": {
    "id": 0,
    "x": 120.0,
    "y": 200.0,
    "angle": 45.0,
    "alive": true,
    "score": 0,
    "weapon": "bullet",
    "mines_left": 0,
    "live_bullets": 0,
    "max_bullets": 5,
    "control_locked": false,
    "tank_scale": 0.44,
    "gatling": { "active": false, "spinning": false, "warmup_left": 0, "shots_left": 0 },
    "equipment": null,
    "my_frag": null,
    "my_rc_missile": null,
    "my_aimer": null,
    "my_death_ray": null
  },
  "tanks": [
    {
      "id": 0, "x": 120.0, "y": 200.0, "angle": 45.0, "alive": true, "score": 0,
      "weapon": "bullet", "mines_left": 0, "live_bullets": 0, "control_locked": false,
      "equipment": null
    }
  ],
  "bullets": [
    { "owner": 1, "x": 240.0, "y": 160.0, "vx": -5.1, "vy": 3.2 }
  ],
  "projectiles": [
    {
      "kind": "homing", "owner": 1, "x": 300.0, "y": 120.0, "vx": -4.2, "vy": 1.1,
      "angle": 284.5, "locked": true, "target": 0, "armed": true
    }
  ],
  "crates": [
    { "x": 280.0, "y": 200.0, "weapon": "laser", "equip": null, "landed": true }
  ],
  "aimers": [
    { "owner": 1, "points": [[400.0, 200.0], [480.0, 160.0], [440.0, 80.0]] }
  ],
  "lasers": [
    { "owner": 1, "points": [[400.0, 200.0], [480.0, 160.0]] }
  ],
  "death_rays": [
    {
      "owner": 1, "phase": "charging", "tick": 8,
      "origin": [400.0, 200.0], "angle": 270.0, "end": [0.0, 200.0]
    }
  ],
  "mines": [
    {
      "owner": 0, "x": 160.0, "y": 200.0, "opacity": 0.8,
      "armed": false, "countdown": false, "trigger_radius": 10.0
    }
  ],
  "equipment": [
    { "kind": "shield", "owner": 1, "x": 400.0, "y": 200.0, "radius": 56.0, "age": 10 },
    { "kind": "el_toro", "owner": 0, "phase": "charge", "ticks": 6 }
  ]
}
```

#### B. 字段详解字典

| 顶层字段 | 类型 | 单位 / 含义 |
| :--- | :--- | :--- |
| `protocol` | `int` | 协议版本号，当前恒为 `1` |
| `type` | `string` | `"tick"`（常规决策帧）或 `"end"`（整场比赛结束，收到后应正常退出 `sys.exit(0)`） |
| `tick` | `int` | 全局逻辑帧号（25 Hz 递增） |
| `round` | `int` | 当前回合编号（从 `1` 开始） |
| `phase` | `string` | 回合阶段：`"playing"`（激战中）、`"aftermath"`（决胜缓冲）、`"frozen"`（冻结结算）、`"reset"`（重开） |
| `my_id` | `int` | 己方坦克 ID（0-based，如 0 或 1） |
| `brawl_shield` | `bool` | 是否开启「护盾道具乱斗」全向 2 次护盾规则（`true` 时护盾可挡激光/死光/地雷/任意致命弹，但每次撞击扣 1 次） |
| `team_2v2` | `bool` | 是否为 2v2 团队战（`true` 时 `me.team` 与 `tanks[].team` 为 `0` 红队或 `1` 蓝队，切勿误伤队友！） |
| `maze.width`, `maze.height` | `int` | 迷宫列数与行数 |
| `maze.scale` | `float` | 单格边长（像素） |
| `maze.wall_thickness` | `float` | 墙体渲染与物理厚度（像素） |
| `maze.walls` | `[[x1,y1,x2,y2], ...]` | 所有墙段中心线端点列表（像素坐标）。横墙满足 `y1 == y2`，竖墙满足 `x1 == x2` |
| `me.x`, `me.y`, `me.angle` | `float` | 己方中心坐标（px）与朝向角（度，`0°` 朝上顺时针） |
| `me.alive`, `me.score` | `bool`, `int` | 存活状态与当前累计胜局分 |
| `me.weapon` | `string` | 当前武器：`"bullet"`, `"laser"`, `"frag"`, `"gatling"`, `"homing"`, `"remote"`, `"death_ray"`, `"mine"` |
| `me.mines_left` | `int` | 剩余地雷颗数（拾取地雷箱后为 `3`） |
| `me.live_bullets`, `me.max_bullets` | `int` | 当前场上存活的己方普通弹数量与上限（默认 `5`） |
| `me.control_locked` | `bool` | 是否锁定车体移动（遥控飞弹/激光发射/死光/蛮牛冲锋期间为 `true`） |
| `me.tank_scale` | `float` | 坦克局部坐标到世界坐标的缩放系数 |
| `me.gatling` | `object` | 加特林状态：`active`（运行中）、`spinning`（预热/旋转中）、`warmup_left`（剩余预热帧）、`shots_left`（剩余弹药/发射帧） |
| `me.equipment` | `object \| null` | 己方装备：护盾 `{"kind":"shield","radius":...,"age":...,"impacts":...,"impacts_left":...}` 或蛮牛 `{"kind":"el_toro","phase":...,"ticks":...,"impacts_left":...}` |
| `me.my_frag` | `object \| null` | 己方在飞破片母弹：`{"x","y","vx","vy","can_detonate"}` |
| `me.my_rc_missile` | `object \| null` | 己方在飞遥控导弹：`{"x","y","angle","vx","vy"}` |
| `me.my_aimer` | `[[x,y], ...] \| null` | 己方激光实时瞄准折线（包含墙体反射折点） |
| `me.my_death_ray` | `object \| null` | 己方死光状态：`{"phase":"charging"\|"firing","tick","origin","angle","end"}` |
| `tanks` | `array` | 全场所有坦克基础状态列表（含己方与敌方） |
| `bullets` | `array` | 全场普通子弹，速度 `(vx, vy)` 单位为 **px/tick** |
| `projectiles` | `array` | 全场特殊飞行物：`kind` 为 `"frag"`, `"fragment"`, `"gatling"`, `"homing"`, `"remote"` |
| `crates` | `array` | 场上道具箱：`weapon` 或 `equip` 非空；**只有 `landed == true` 落地后才能拾取** |
| `aimers` | `array` | 全场所有持激光坦克的瞄准折线（可据此预判敌方激光方向并横向闪避！） |
| `lasers` | `array` | 正在激发的激光束折线 |
| `death_rays` | `array` | 正在蓄力或激发的死光束（蓄力期间即有预警方向，必须立即垂直闪开！） |
| `mines` | `array` | 当前**可见**（`opacity > 0`）的地雷列表；`armed` 表示已被踩踏激活，`countdown` 表示离开触发圈正在 6 tick 爆破倒计时 |
| `equipment` | `array` | 全场坦克的护盾与蛮牛状态列表 |

#### C. 结束消息（`type == "end"`）
```json
{ "protocol": 1, "type": "end", "winner": 0, "scores": [5, 2] }
```
收到后应跳出主循环并正常退出（退出码 `0`）。

### 3.2 Bot → 宿主机（`stdout`，每 tick 一行）
```json
{
  "forward": true,
  "backward": false,
  "left": false,
  "right": true,
  "fire": false,
  "thought": "激光瞄准线锁定"
}
```
- `forward` / `backward` / `left` / `right` / `fire`：布尔值（若同时 `forward` 与 `backward`，净速度为向前 `4.0 - 2.5 = 1.5 * unit`；若同时 `left` 与 `right`，净角速度为 `0`）。
- `thought`（可选字符串）：简短中文或英文战术状态，会在 Web 观战与回放界面中实时气泡显示。

---

## 4. 10 种 4399 原版武器与装备实战操纵秘籍

| # | 武器/装备 | 核心原版参数 | 常见坑点 | 正确决策逻辑 |
| :-: | :--- | :--- | :--- | :--- |
| 1 | **普通弹 (`bullet`)** | 弹速 `4.5*unit`，寿命 `250` tick，上限 `5` 发 | ① 贴墙开炮导致子弹反弹瞬间秒杀自己；② 一直按住 `fire=True` 导致只射出第 1 发。 | ① 发射前做 1~2 次墙面反射射线检测：既要命中有弹道窗口的敌人，也要确保短距离反弹不会折返自身底盘；② 脉冲式开火（`True` 后至少 1 帧 `False`）；③ 没拿到特武时优先走迷宫捡落地箱子。 |
| 2 | **反射激光 (`laser`)** | 瞄准线长 `200*unit`（显示 1 次反射）；光束速度 `70*unit` 持续 `8` tick（总射程 `560*unit`）；开火锁车 8 帧 | ① 自己手写不精确的反射数学，放空枪；② 没检查反射段是否折回击中自己。 | **直接读取 `me["my_aimer"]` 精确折线！** 检测折线每一段与敌方坦克中心的距离是否 `< 敌车半径`，且确认不穿过自己（尤其是垂直贴墙反射）。未对齐时平滑扫角对准直视或 1 跳墙角，命中即瞬发！ |
| 3 | **破片弹 (`frag`)** | 母弹速 `4.5*unit` 可弹墙；二次按 `fire` 引爆产生 **`40` 枚破片**（撞墙即停不反弹） | ① 射出后忘了松开 `fire`，导致无法产生第二次上升沿引爆；② 母弹离自己太近时引爆，被自己破片秒杀！ | 发射后先令 `fire=False`；飞行期间持续监控 `me["my_frag"]`：当母弹与敌人距离进入致命范围（如 `< 1.45 * scale`）且直视无墙隔挡，同时**与自身距离足够安全（或被墙遮挡 / 拥有护盾）**时，果断脉冲 `fire=True` 凌空引爆！ |
| 4 | **加特林 (`gatling`)** | 预热 **`10` tick**；弹容 `20` 发，每 `3` tick 射 1 发；弹速 `5.5*unit`，散布 `±5.5°`，寿命 `125` tick | **最大天坑**：点射开火（开 1 帧停 1 帧）！松开 `fire` 会直接触发 `spindown` 销毁剩余 19 发子弹！ | 在敌人进入直视走廊或 1 跳有效通道时启动，随后**全程死按 `fire=True` 不松手**，同时边旋转车体微调准星跟踪敌人，直到 `shots_left == 0` 或遇到贴墙自杀反弹危机才松手。 |
| 5 | **追踪导弹 (`homing`)** | 弹速 `4.5*unit`，寿命 `250` tick；前 **`50` tick（2 秒）盲飞弹墙**，之后按迷宫最短路追踪最近活体坦克 | ① 贴脸对着死胡同发导弹，50 帧后自己离导弹最近，结果**追踪导弹回头追杀自己**！② 躲敌方追踪弹时只走直线被稳稳追上。 | 发射前确认前方开阔或指向敌人所在迷宫方向，发射后适当拉开与导弹的迷宫步距；若敌方追踪弹锁定了自己，利用迷宫拐角做急转拉扯并趁机反击。 |
| 6 | **遥控导弹 (`remote`)** | 弹速 `4.5*unit`，转向 **`15°/tick`**，寿命 `250` tick；飞行中**车体完全锁定**；按 `fire` 取消 | ① 发射后还在按车体导航逻辑乱转，导致导弹在原地画圈或撞墙回来炸死自己；② 敌方子弹飞向静止的本体却死不取消导弹！ | 发射前确保炮口前无紧贴障碍；一旦 `me["my_rc_missile"]` 激活，立刻切换为**以导弹坐标为起点的迷宫 BFS 寻路**，按 `angle_diff(missile.angle, waypoint_angle)` 精准输出 `left`/`right` 穿墙追杀！一旦**本体面临致命来弹**或**导弹回旋逼近本体**，立即脉冲 `fire=True` 紧急取消脱身！ |
| 7 | **穿墙死光 (`death_ray`)** | **无视一切墙体**；蓄力 `15` tick + 激发 `30` tick；发射锁车；向前方最近敌人提供轻度圆弧磁吸（最小曲率半径 `650*unit`） | ① 像普通炮一样绕迷宫找视线才开火，白白浪费穿墙优势；② 蓄力开始后才想转身——但死光方向在按下 `fire` 那一帧就已经锁定！ | **直接无视墙壁！** 计算 `vec_to_angle(enemy.x - me.x, enemy.y - me.y)`，将车体对准敌人（误差 `< 6°` 即可利用原版弧线磁吸），确认当前站位未来 15 帧不会被敌弹秒杀后，立即脉冲 `fire=True` 隔墙瞬杀！躲避敌方死光时，向其射线法线方向全速横移。 |
| 8 | **隐形地雷 (`mine`)** | 共 `3` 颗；向**车尾后方**弹出（初速 `5.5*unit`）；`20` tick 后武装并逐渐隐形；踩入显形、**离开后 6 tick 爆出 `40` 枚破片** | ① 在原地连按 3 次把自己困死；② 潜伏后看不见自己埋的雷，走回头路把自己炸死。 | 移动经过通道咽喉、路口或被敌人追击时脉冲布雷（两次布雷间隔足够距离），并立刻把布雷坐标记入 Bot 本地内存列表！之后导航避开己方记忆雷区与一切可见地雷（若不慎踩到 `armed=True`，离开后迅速拐进掩体躲避 6 tick 后的破片）。 |
| 9 | **蛮牛冲锋 (`el_toro`)** | 装备类（占主开火键）；按 `fire` 蓄力 `10` tick → 以 **`8.0*unit`（2 倍速）** 冲锋 `15` tick；牛角正面可弹飞最多 `5` 发子弹 | ① 在狭小拐角或面对墙体触发冲锋，一头撞墙立刻打断；② 忘了冲锋期间不能开炮且不能转向。 | 对准直线走廊内的敌人（确保前方至少 `1.5 * scale` 无墙阻挡且夹角 `< 12°`），触发 `fire=True` 高速顶弹突脸压缩走位或直接借反弹制造杀伤。 |
| 10 | **能量护盾 (`shield`)** | 装备类（拾取即自动展开，可与任意武器叠加！）；满半径 `0.70 * scale`；可强行弹飞 **`2` 次**弹体冲击后快速收缩消失 | ① 拿着护盾依然畏缩在掩体后，浪费了近身压制窗口；② 误以为护盾能挡**死光**或**地雷**（均不能挡！）。 | 拥有护盾（尤其是剩余抗击打次数充足、半径已展开）时，大幅降低对普通弹/破片/加特林的恐惧权重，主动顶弹推进至中近距离强杀敌人！但仍需严格规避 **死光** 与 **地雷**，并在护盾即将破碎时迅速切回常规避弹走位。 |

---

## 5. 如何迭代、训练与实战检验你的 Bot

推荐采用「**专项体检 → 镜像跑分 → 观战诊断 → 联机实战**」四步闭环快速打磨你的 AI：

### 第一步：跑 10 项武器考场（`tools/weapon_drills.py`）
考场会构造 10 个固定场景，逐一检验你的 Bot 是否真正会用每种 4399 武器（例如：激光是否能一跳反射击杀、破片是否会凌空引爆、加特林是否保持长按、遥控是否能拐弯追杀、死光是否隔墙直接开火等）。
```bash
python tools/weapon_drills.py --bot "python bots/my_bot.py"
```
**目标**：先拿到 10/10 全项通过，消除一切协议误用与基础操作 Bug。

### 第二步：与 Laika 镜像批量评测（`tools/eval_4399_bot.py`）
```bash
python tools/eval_4399_bot.py --bot "python bots/my_bot.py" --games 30 --seed 4399
```
- 重点关注 3 个指标：
  1. **总胜率与净胜局**：每组种子都会交换 P0/P1 对战，彻底排除先手或地形偏置；
  2. **自杀率（Self-kill）**：普通弹贴墙反弹、破片近身引爆、追踪弹回马枪是新手 Bot 掉分三大元凶；
  3. **单帧平均/P99 耗时**：建议将 Python 单帧逻辑控制在 **`< 2 ms`**（远低于引擎超时阈值），避免复杂地图掉帧。

### 第三步：用 `"thought"` 字段配合 Web 观战模式复盘
在动作 JSON 中填写简短的 `"thought"`（例如 `"避弹左移"`, `"破片近身引爆!"`, `"遥控穿迷宫追踪"`），录制对战或接入观战模式时，可以直接在坦克头顶看到它每一帧的真实意图——一眼就能定位「为什么这里卡墙」「为什么没引爆破片」「为什么抽搐转向」。

### 第四步：常见优化方向（从入门到大师）
1. **消除转向抽搐**：对 `angle_diff` 加入滞回死区（如 `±4°` 内不转向），并在目标在正后方 `140°~180°` 且距离较近时允许直接倒车（`backward=True`）微调，避免原地反复左右抖动。
2. **基于迷宫网格的 BFS 导航**：利用 `maze["walls"]` 还原每个格子的上下左右连通边（每回合仅重建一次，缓存复用！），用 BFS 规划从当前格到敌人或箱子的真实最短路，彻底告别撞墙死卡。
3. **20 帧前瞻弹道避险**：对场上所有 `bullets` 和 `projectiles` 按墙面反射模拟未来 15~20 tick 轨迹，评估 9 种候选组合动作（停/前/后 × 直/左/右），挑出碰撞风险最低且贴近战术目标的动作。

### 第五步：高性能语言选型与自博弈训练建议
- **纯启发式 / 前瞻搜索 / 规则+搜索天花板**：首选 **Rust**（可直接编译 `crates/tank_arena/examples/starter_rust_bot.rs` 为原生 `.exe`，单帧 `0.02~0.15 ms`，还能直接依赖 `tank_core` 零误差复刻物理模拟，在 40 ms 帧预算内跑数百步前瞻搜索/Beam Search）；次选 **C++ (`-O3`)**。
- **强化学习 / 神经网络自博弈（PPO / ES / AlphaZero）**：最佳组合为 **Rust 进程内直接调用 `tank_core::Battle` 并行采样（10 万+ TPS）+ Python/PyTorch GPU 训练 → 导出纯 Rust / ONNX 权重做原生前向推理（单帧 `< 0.3 ms`）**。
4. **本地记忆隐形地雷**：记录自己每次释放 `mine` 后的大致落点，在导航和避险中将其视为持续危险区。

祝你在纯正 4399 坦克动荡赛场上所向披靡！
