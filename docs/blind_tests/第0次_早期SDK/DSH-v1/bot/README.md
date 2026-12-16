# TTBot — Tank Trouble (pure 4399 v4.0) 黑盒 Bot

纯 Rust 实现的 4399 坦克动荡对战 AI，通过 JSON-Lines Protocol v1 与
`bin/tank_arena.exe` 通信。单帧耗时 **0.3~0.4 ms**（预算 80~150 ms），
零超时、零崩溃。

## 运行

```bash
# 1v1
./bin/tank_arena.exe --bot "cmd:bin/ttbot.exe" --bot master --rounds 5 --json

# 5 大对手并行考场（官方评测脚本）
python tools/eval_gauntlet.py --bot "bin/ttbot.exe" --name "TTBot" --seeds 6 --workers 6

# 混战 / 2v2 / 护盾乱斗
./bin/tank_arena.exe --bot "cmd:bin/ttbot.exe" --bot master --bot sniper --bot rusher \
  --spread-spawns --maze 10x7 --rounds 3
./bin/tank_arena.exe --bot "cmd:bin/ttbot.exe" --bot laika --bot master --bot sniper \
  --team-2v2 --spread-spawns --maze 10x7 --rounds 3
./bin/tank_arena.exe --bot "cmd:bin/ttbot.exe" --bot master --brawl-shield \
  --start-equip 0:shield --start-equip 1:shield --spawn-crate-at-start --rounds 3
```

## 重新构建

```bash
powershell -ExecutionPolicy Bypass -File build_bot.ps1
```

`build_bot.ps1` 把 `CARGO_TARGET_DIR` 指到 ASCII 临时目录（工程路径含中文时
mingw 链接器无法处理），构建后把 `ttbot.exe` 复制到 `bin/ttbot.exe`。
依赖仅 `serde` / `serde_json`，可离线构建（`--offline`）。

## 架构

| 模块 | 内容 |
| :--- | :--- |
| `src/vec.rs` | 4399 角度约定（0°=上，顺时针）、最短角差、点—线段距离 |
| `src/maze.rs` | 墙体栅格重建、精确射线弹跳、圆形碰撞体、BFS 距离场 |
| `src/protocol.rs` | Protocol v1 帧结构（容错反序列化，字段可选） |
| `src/main.rs` | 威胁建模、开火解算、机动决策、10 种武器特化 |

### 1. 物理复刻（全部经实测校准）

| 参数 | 实测模型 |
| :--- | :--- |
| 步长 | 25 Hz，逻辑帧 40 ms |
| 前进 / 后退 | `4.0*unit` / `2.5*unit` px/tick，`unit = scale/50` |
| 转向 | **每 tick 精确 ±10°**（无法 1° 微调，瞄准格点被量化） |
| 弹速 | `4.5*unit`，墙体镜面反射，寿命 250 tick |
| 弹体碰撞半径 | ≈ `0.021*scale`（实测：墙体面外 1.05 px 处反射） |
| 车体碰撞 | 圆形，半径 ≈ `55*tank_scale`（实测卡墙 clearance 众数 14.41 @ scale 49.2） |
| 炮口位置 | 车心沿朝向 `0.28125*scale`（实测与观测弹道起点完全一致） |

对 551 个真实弹体做多步校验：1 步后 **99%** 预测误差 < 1 px，12 步后 **83%**
仍 < 1 px（p90 = 2.2 px），因此弹道/避弹/反射瞄准都建立在该模型上。

### 2. 瞄准（`scan_angles`）

转向被量化到 10°，因此 Bot 的可达角集合是 `当前角 ± 10k`（共 37 个）。
对每个可达角做一次完整弹道模拟（最多 56 tick）：

* 统计与敌车预测位置的最小偏差 `miss`、命中时刻 `t_hit`、**弹跳次数**；
* 自伤检查：弹道在 4~140 tick 内是否回到自身 body 半径内（拒发自杀弹）；
* 评分偏好：偏差小、飞行时间短、**零弹跳**（弹跳弹道 12 步后误差会放大）。

命中判据 `miss < 0.70 * 55 * tank_scale`；只有当前角（k=0）满足才立即开火
（上升沿），否则用可达角做朝向对齐。另加 1.35 格内的「近距补射」。

### 3. 避弹（`pick_move` 三层）

1. **危险预测**：所有子弹/特武 22 tick 前向弹道 + 激光折线 + 死光 + 地雷爆炸圈，
   外加「敌方炮口指向我」的预兆威胁（提前 6~10 tick 开始规避）。
2. **触发**：把「导航策略」向前推演 18 tick，若存在命中或最近距离 < 7 px 则进入规避。
3. **规避**：束搜索（深度 10、宽度 44、9 种按键组合）最小化命中风险，
   带终端间隙/位移项；同时保留 `死区+迟滞` 的稳定控制律避免抽搐。

### 4. 机动

优先级：**离墙回中**（`clearance < 0.36*scale` 时先回格心，避免墙体接触导致转向被
引擎的碰撞修正污染）→ 退避（`dc < 1.9`）→ 命中解对齐 → 无视线时 BFS 接近 →
有视线时绕圈横扫（±42°，让方位角扫过 10° 瞄准格点，制造对齐窗口）。

### 5. 武器

普通弹如上；加特林持续按住直到 `shots_left==0`；激光读取 `my_aimer` 折线做
命中判定；死光无视墙体直接对准敌人（±8° 内触发）；破片在母弹接近敌人且自身安全
时脉冲引爆；遥控导弹切换到导弹坐标 BFS 追杀、逼近本体时取消；地雷记录本地雷区。

## 实测结果（官方 `eval_gauntlet.py` 逻辑，镜像对局）

120 局（5 对手 × 12 种子 × 2 换边，`logs/gauntlet_120.json`）：

```
Opponent     | W-L-D    | WinRate | Score% | Suic | TO  | AvgMs | MaxMs
Laika        |  6-15- 3 |   25.0% |  31.2% |    1 |   0 |  0.33 |  7.79
Master4399   |  0-22- 2 |    0.0% |   4.2% |    3 |   0 |  0.34 |  2.44
Sniper       |  2-19- 3 |    8.3% |  14.6% |    4 |   0 |  0.32 |  2.23
Rusher       |  1-21- 2 |    4.2% |   8.3% |    2 |   0 |  0.32 |  2.16
Trapper      |  3-20- 1 |   12.5% |  14.6% |    3 |   0 |  0.38 |  2.82
OVERALL      | 12-97-11 |   10.0% |  14.6% |   13 |   0 |  0.33 | Composite=11.62/100
```

60 局子样本波动区间为 Composite **11.6 ~ 18.1**（样本越小越偏乐观），
平均值约 **14 ± 3**。0 超时、0 崩溃、单帧 0.33 ms。

死因解剖：`bullet(95) / SUICIDE:bullet(13)` —— 79% 的死亡是对方普通弹命中，
自杀弹占比 11%（120 局 13 次），已经通过「140 tick 自伤弹道回检」压到较低水平。

## 已知短板

* **近距对枪吃亏**：双方 < 2 格时 10° 量化仍能覆盖车体，AI 的反应/站位更好，
  多数死亡发生在此区间。
* **弹跳弹道精度**：墙体反射在子步量化下每跳引入 ≤0.6 px 误差，多次弹跳后
  盲目狙击不可靠，因此只接受确定性高（短飞行、零/单跳）的射击解。
* **拐角贴墙的转向失真**：引擎在车体贴墙时会以 ±1°/tick 修正朝向，使 10° 步进
  失效；当前用「强制回中」规避，但仍会损失少量机动自由度。
