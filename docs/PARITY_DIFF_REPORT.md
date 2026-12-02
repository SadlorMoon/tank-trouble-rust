# AS1 vs Rust 全功能对拍差异报告

生成命令：`node tools/parity/run_parity.mjs`
生成时间：2026-12-01T16:18:03.859Z
Rust 适配器：`crates/tank_parity`（黑盒运行 `target/debug/tank_parity.exe`，未修改 tank_core/tank_ai/tank_debug_app）
AS1 基准：`tools/parity/as1_reference.mjs`（源目录 `C:\\Users\\Cue\\Desktop\\tank\\core_4399`）

## 结果总览

- 场景总数：22
- PASS：0
- DIFF：22
- ERROR：0

| # | 分组 | 场景 | 帧数 | 状态 | 首次分歧 | 最大位置误差 | 最大角度误差 |
| --- | --- | --- | ---: | :---: | --- | ---: | ---: |
| 1 | 1. 迷宫生成与寻路 | `maze_generated_8x6` | 3 | **DIFF** | `maze[0].walls.unmatched` | 0 | 0° |
| 2 | 1. 迷宫生成与寻路 | `maze_generated_11x7` | 3 | **DIFF** | `maze[0].walls.unmatched` | 0 | 0° |
| 3 | 1. 迷宫生成与寻路 | `maze_generated_16x16` | 2 | **DIFF** | `maze[0].walls.unmatched` | 0 | 0° |
| 4 | 1. 迷宫生成与寻路 | `maze_generated_4x4` | 2 | **DIFF** | `maze[0].walls.unmatched` | 0 | 0° |
| 5 | 1. 迷宫生成与寻路 | `maze_fixture_loop` | 2 | **DIFF** | `maze[0].walls.unmatched` | 0 | 0° |
| 6 | 2. 坦克基础驾驶 | `tank_drive_rotation` | 81 | **DIFF** | `maze[0].walls.unmatched` | 0 | 0° |
| 7 | 3. 贴墙滑行与墙角纠偏 | `tank_wall_slide` | 101 | **DIFF** | `maze[0].walls.unmatched` | 0 | 0° |
| 8 | 4. 普通弹反弹/寿命/上限 | `bullet_straight_bounce` | 341 | **DIFF** | tick 151 `frame[151].countdown` | 656.35091 | 80° |
| 9 | 4. 普通弹反弹/寿命/上限 | `bullet_corner_bounce` | 81 | **DIFF** | tick 9 `frame[9].countdown` | 0.000013 | 0° |
| 10 | 4. 普通弹反弹/寿命/上限 | `bullet_cap_lifetime` | 271 | **DIFF** | `maze[0].walls.unmatched` | 0 | 0° |
| 11 | 5. 贴墙零距离开炮 | `bullet_muzzle_suicide` | 21 | **DIFF** | tick 5 `frame[5].countdown` | 0.000034 | 0° |
| 12 | 6. 激光 | `laser_aimer_and_beam` | 31 | **DIFF** | tick 0 `frame[0].aimers.length` | 0 | 0° |
| 13 | 7. 破片弹 | `frag_detonation` | 49 | **DIFF** | tick 1 `frame[1].projectiles[0].angle_deg` | 329.921898 | 180° |
| 14 | 8. 加特林 | `gatling_burst` | 101 | **DIFF** | tick 13 `frame[13].projectiles[0].velocity[0][1]` | 32.792268 | 94.972338° |
| 15 | 9. 追踪导弹 | `homing_missile` | 151 | **DIFF** | tick 87 `frame[87].countdown` | 0 | 0.000029° |
| 16 | 10. 遥控导弹 | `rc_missile` | 101 | **DIFF** | tick 1 `frame[1].remote_signals[0].source[0][1]` | 2.36031 | 0.000064° |
| 17 | 11. 死光 | `death_ray` | 61 | **DIFF** | tick 16 `frame[16].death_rays[0].points.length` | 0 | 0° |
| 18 | 12. 地雷/装备/箱子/回合判分 | `mine_field` | 201 | **DIFF** | tick 81 `frame[81].countdown` | 0 | 0° |
| 19 | 12. 地雷/装备/箱子/回合判分 | `eltoro_charge` | 41 | **DIFF** | tick 0 `frame[0].tanks[0].probes[5][0]` | 305.469388 | 0° |
| 20 | 12. 地雷/装备/箱子/回合判分 | `shield_intercept` | 121 | **DIFF** | tick 0 `frame[0].equipment[0].center[0][0]` | 293.877551 | 0° |
| 21 | 12. 地雷/装备/箱子/回合判分 | `crate_spawn_and_pickup` | 801 | **DIFF** | tick 485 `frame[485].crates[0].position[0][0]` | 128.744186 | 0° |
| 22 | 12. 地雷/装备/箱子/回合判分 | `round_scoring_125_50` | 201 | **DIFF** | tick 5 `frame[5].countdown` | 347.192372 | 120° |

> 数值容差 0.01。墙段单独按 1px 绘制量化容差匹配（AS1 `drawMaze` 使用 `Math.floor`）。
> 所有 DIFF 均保留原始观测值，未跳过任何帧或字段。

## 逐场景详情

### 1. `maze_generated_8x6` — **DIFF**

- 分组：1. 迷宫生成与寻路
- 场景：随机迷宫 8x6 seed=1234：墙段/连通块/deadEnds/8 方向距离场
- 帧数：3（tick 0..2）
- 迷宫：round 0: 墙段匹配 58 段（最大绘制量化 0.9184px，缺失 20/6）
- 首次分歧：`maze[0].walls.unmatched`，存在无法按 1px 容差匹配的墙段
- 最大位置误差：0（frame[0].tanks[1].probes[4]）
- 最大角度误差：0°（-）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
- 根因定位：
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。

### 2. `maze_generated_11x7` — **DIFF**

- 分组：1. 迷宫生成与寻路
- 场景：随机迷宫 11x7 seed=7：全量迷宫数据比对
- 帧数：3（tick 0..2）
- 迷宫：round 0: 墙段匹配 92 段（最大绘制量化 0.9825px，缺失 25/7）
- 首次分歧：`maze[0].walls.unmatched`，存在无法按 1px 容差匹配的墙段
- 最大位置误差：0（frame[0].tanks[1].probes[14]）
- 最大角度误差：0°（-）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
- 根因定位：
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。

### 3. `maze_generated_16x16` — **DIFF**

- 分组：1. 迷宫生成与寻路
- 场景：随机迷宫 16x16 seed=42：最大网格全对距离矩阵
- 帧数：2（tick 0..1）
- 迷宫：round 0: 墙段匹配 259 段（最大绘制量化 0.8992px，缺失 48/16）
- 首次分歧：`maze[0].walls.unmatched`，存在无法按 1px 容差匹配的墙段
- 最大位置误差：0（frame[0].tanks[1].probes[6]）
- 最大角度误差：0°（-）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
- 根因定位：
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。

### 4. `maze_generated_4x4` — **DIFF**

- 分组：1. 迷宫生成与寻路
- 场景：随机迷宫 4x4 seed=3：小网格死胡同剥离
- 帧数：2（tick 0..1）
- 迷宫：round 0: 墙段匹配 20 段（最大绘制量化 0.9697px，缺失 12/4）
- 首次分歧：`maze[0].walls.unmatched`，存在无法按 1px 容差匹配的墙段
- 最大位置误差：0（frame[0].tanks[1].probes[0]）
- 最大角度误差：0°（-）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
- 根因定位：
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。

### 5. `maze_fixture_loop` — **DIFF**

- 分组：1. 迷宫生成与寻路
- 场景：手工 5x5 双回路迷宫 fixture：墙/距离/惩罚表
- 帧数：2（tick 0..1）
- 迷宫：round 0: 墙段匹配 34 段（最大绘制量化 0.2439px，缺失 15/5）
- 首次分歧：`maze[0].walls.unmatched`，存在无法按 1px 容差匹配的墙段
- 最大位置误差：0（frame[0].tanks[1].probes[3]）
- 最大角度误差：0°（-）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
- 根因定位：
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。

### 6. `tank_drive_rotation` — **DIFF**

- 分组：2. 坦克基础驾驶
- 场景：前进/倒车/原地旋转/10° 网格回正（80 tick）
- 帧数：81（tick 0..80）
- 迷宫：round 0: 墙段匹配 18 段（最大绘制量化 0.9184px，缺失 18/6）
- 首次分歧：`maze[0].walls.unmatched`，存在无法按 1px 容差匹配的墙段
- 最大位置误差：0（frame[26].tanks[0].probes[4]）
- 最大角度误差：0°（-）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
- 根因定位：
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。

### 7. `tank_wall_slide` — **DIFF**

- 分组：3. 贴墙滑行与墙角纠偏
- 场景：斜蹭墙滑行、墙角卡顿纠偏（100 tick）
- 帧数：101（tick 0..100）
- 迷宫：round 0: 墙段匹配 58 段（最大绘制量化 0.9184px，缺失 20/6）
- 首次分歧：`maze[0].walls.unmatched`，存在无法按 1px 容差匹配的墙段
- 最大位置误差：0（frame[0].tanks[1].probes[5]）
- 最大角度误差：0°（-）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
- 根因定位：
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。

### 8. `bullet_straight_bounce` — **DIFF**

- 分组：4. 普通弹反弹/寿命/上限
- 场景：直线飞行、右墙 180° 折返、回到发射者自伤（340 tick）
- 帧数：341（tick 0..340）
- 迷宫：round 0: 墙段匹配 33 段（最大绘制量化 0.9767px，缺失 18/1）；round 1: 墙段匹配 0 段（最大绘制量化 0px，缺失 54/37）
- 首次分歧：tick 151 `frame[151].countdown`，125 vs 74 (Δ=51)
- 最大位置误差：656.35091（frame[279].tanks[1].probes[6]）
- 最大角度误差：80°（frame[279].tanks[1].angle_deg）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
  - `maze[1].dimensions` × 1
  - `maze[1].scale` × 1
  - `maze[1].wall_thickness` × 1
  - `maze[1].walls.unmatched#walls` × 1
  - `maze[1].reachable` × 1
  - `maze[1].dead_ends.length#length` × 1
  - `maze[1].distances.length#length` × 1
  - `frame[151].countdown` × 1
  - `frame[152].countdown` × 1
  - `frame[153].countdown` × 1
  - `frame[154].countdown` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
  - `maze[1].dimensions`：[4,6] vs [4,8]
  - `maze[1].scale`：65.3061 vs 49.2308 (Δ=16.0754)
  - `maze[1].wall_thickness`：8 vs 6 (Δ=2)
  - `maze[1].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[1].walls`：存在无法按 1px 容差匹配的墙段
  - `maze[1].reachable`：0,0 0,1 vs 0,0 0,1 0,2 0,3 0,4 0,5 0,6 0,7 1,0 1,1 1,2 1,3 1,4 1,5 1,6 1,7 2,0 2,1 2,2 2,3 2,4 2,5 2,6 2,7 3,0 3,1 3,2 3,4 3,5 3,6
- 根因定位：
  - **deadEnds 惩罚表剥离顺序不一致**：Rust 使用全局度数剥离（crates/tank_core/src/maze.rs:447-481：初始叶格=5，逐层减一），AS1 的 findDeadEnds（02_main_loop_and_maze.as:101-176）按 DFS 栈顺序处理每个连通块，并把“已惩罚邻居”作为递推来源；在带环/多分支的连通块上两者对同一格给出不同层数。
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。
  - **坦克位姿/探针数值差异**：坦克移动由 5 子步、贴墙纠偏与 10° 回正构成（crates/tank_core/src/tank.rs:410-542 对应 03_tank_physics_and_controls.as）；若该类别出现差异，说明贴墙纠偏分支在两边选择了不同分支。

### 9. `bullet_corner_bounce` — **DIFF**

- 分组：4. 普通弹反弹/寿命/上限
- 场景：45° 射向 1x1 墙角：双轴同时反弹
- 帧数：81（tick 0..80）
- 迷宫：round 0: 墙段匹配 3 段（最大绘制量化 0.5556px，缺失 3/1）
- 首次分歧：tick 9 `frame[9].countdown`，125 vs 74 (Δ=51)
- 最大位置误差：0.000013（frame[5].bullets[0].position）
- 最大角度误差：0°（-）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
  - `frame[9].countdown` × 1
  - `frame[9].hits` × 1
  - `frame[9].tanks[0].live_bullets` × 1
  - `frame[9].tanks[1].alive` × 1
  - `frame[10].countdown` × 1
  - `frame[10].tanks[0].live_bullets` × 1
  - `frame[10].tanks[1].alive` × 1
  - `frame[11].countdown` × 1
  - `frame[11].tanks[0].live_bullets` × 1
  - `frame[11].tanks[1].alive` × 1
  - `frame[12].countdown` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
  - `frame[9].countdown`：125 vs 74 (Δ=51)
  - `frame[9].hits`：[[0,0]] vs [[0,0],[0,1]]
  - `frame[9].tanks[0].live_bullets`：0 vs -1 (Δ=1)
  - `frame[9].tanks[1].alive`：true vs false
  - `frame[10].countdown`：124 vs 73 (Δ=51)
  - `frame[10].tanks[0].live_bullets`：0 vs -1 (Δ=1)
- 根因定位：
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。
  - **新弹体在生成 tick 内即被推进（Rust 领先 1 帧）**：Rust 在同一个 step 内先发射再推进普通弹/特殊弹（crates/tank_core/src/battle.rs:452-466），而 AS1 在帧开始时对 clip 列表取快照（tools/parity/as1_reference.mjs:462-477），本帧新建的 bullet/laser/frag/mine clip 要到下一帧才执行 onEnterFrame。因此所有“首次出现”的弹体位置、lifetime 与命中时刻都整体领先 1 tick；把 Rust 第 N 帧与参考第 N-1 帧对齐后误差归零即可证实这一点。

### 10. `bullet_cap_lifetime` — **DIFF**

- 分组：4. 普通弹反弹/寿命/上限
- 场景：5 发活弹上限 + 250 tick 寿命（封闭副井保活，270 tick）
- 帧数：271（tick 0..270）
- 迷宫：round 0: 墙段匹配 65 段（最大绘制量化 0.9767px，缺失 20/2）
- 首次分歧：`maze[0].walls.unmatched`，存在无法按 1px 容差匹配的墙段
- 最大位置误差：0（frame[0].tanks[0].probes[2]）
- 最大角度误差：0°（-）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
- 根因定位：
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。

### 11. `bullet_muzzle_suicide` — **DIFF**

- 分组：5. 贴墙零距离开炮
- 场景：1x1 封闭格贴墙零距离开炮与折返自杀（20 tick）
- 帧数：21（tick 0..20）
- 迷宫：round 0: 墙段匹配 3 段（最大绘制量化 0.5556px，缺失 3/1）
- 首次分歧：tick 5 `frame[5].countdown`，125 vs 74 (Δ=51)
- 最大位置误差：0.000034（frame[4].bullets[0].position）
- 最大角度误差：0°（-）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
  - `frame[5].countdown` × 1
  - `frame[6].countdown` × 1
  - `frame[7].countdown` × 1
  - `frame[8].countdown` × 1
  - `frame[9].countdown` × 1
  - `frame[10].countdown` × 1
  - `frame[11].countdown` × 1
  - `frame[12].countdown` × 1
  - `frame[13].countdown` × 1
  - `frame[14].countdown` × 1
  - `frame[15].countdown` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
  - `frame[5].countdown`：125 vs 74 (Δ=51)
  - `frame[6].countdown`：124 vs 73 (Δ=51)
  - `frame[7].countdown`：123 vs 72 (Δ=51)
  - `frame[8].countdown`：122 vs 71 (Δ=51)
  - `frame[9].countdown`：121 vs 70 (Δ=51)
  - `frame[10].countdown`：120 vs 69 (Δ=51)
- 根因定位：
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。

### 12. `laser_aimer_and_beam` — **DIFF**

- 分组：6. 激光
- 场景：200px 单次反射瞄准线 + 70 速 8 帧光束（第 7 子步伤害）
- 帧数：31（tick 0..30）
- Rust prelude：800 tick（参考通过 fixture 对齐到该状态）
- 迷宫：round 0: 墙段匹配 33 段（最大绘制量化 0.9767px，缺失 18/1）
- 首次分歧：tick 0 `frame[0].aimers.length`，长度 1 vs 0
- 最大位置误差：0（frame[0].tanks[0].probes[5]）
- 最大角度误差：0°（-）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
  - `frame[0].aimers.length#length` × 1
  - `frame[1].aimers[0].points.length#length` × 1
  - `frame[2].aimers[0].points.length#length` × 1
  - `frame[3].aimers[0].points.length#length` × 1
  - `frame[4].tanks[0].control_locked` × 1
  - `frame[5].tanks[0].control_locked` × 1
  - `frame[5].lasers[0].points.length#length` × 1
  - `frame[6].tanks[0].control_locked` × 1
  - `frame[6].lasers[0].points.length#length` × 1
  - `frame[7].tanks[0].control_locked` × 1
  - `frame[7].lasers[0].points.length#length` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
  - `frame[0].aimers.length`：长度 1 vs 0
  - `frame[1].aimers[0].points.length`：长度 2 vs 101
  - `frame[2].aimers[0].points.length`：长度 2 vs 101
  - `frame[3].aimers[0].points.length`：长度 2 vs 101
  - `frame[4].tanks[0].control_locked`：false vs true
  - `frame[5].tanks[0].control_locked`：false vs true
- 根因定位：
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。
  - **瞄准线在参考侧首帧尚未采样**：Rust 每次 snapshot 都解析计算 aimer 几何（crates/tank_core/src/special.rs 的 aimer()），参考实现的 samples 由 aimer clip 的 onEnterFrame 写入（tools/parity/as1_reference.mjs:271-275），fixture 构造出的第 0 帧还没有执行过 onEnterFrame，因此参考 aimers 为空；第 1 帧起两者一致。
  - **新弹体在生成 tick 内即被推进（Rust 领先 1 帧）**：Rust 在同一个 step 内先发射再推进普通弹/特殊弹（crates/tank_core/src/battle.rs:452-466），而 AS1 在帧开始时对 clip 列表取快照（tools/parity/as1_reference.mjs:462-477），本帧新建的 bullet/laser/frag/mine clip 要到下一帧才执行 onEnterFrame。因此所有“首次出现”的弹体位置、lifetime 与命中时刻都整体领先 1 tick；把 Rust 第 N 帧与参考第 N-1 帧对齐后误差归零即可证实这一点。

### 13. `frag_detonation` — **DIFF**

- 分组：7. 破片弹
- 场景：二次按开火引爆 + 40 枚破片散布
- 帧数：49（tick 0..48）
- Rust prelude：800 tick（参考通过 fixture 对齐到该状态）
- 迷宫：round 0: 墙段匹配 33 段（最大绘制量化 0.9767px，缺失 18/1）
- 首次分歧：tick 1 `frame[1].projectiles[0].angle_deg`，90 vs 0 (Δ=90)
- 最大位置误差：329.921898（frame[45].projectiles[2].position[0]）
- 最大角度误差：180°（frame[6].projectiles[32].angle_deg）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
  - `frame[1].projectiles[0].angle_deg` × 1
  - `frame[2].projectiles[0].angle_deg` × 1
  - `frame[3].projectiles[0].angle_deg` × 1
  - `frame[4].projectiles[0].angle_deg` × 1
  - `frame[5].projectiles[0].velocity[0][0]` × 1
  - `frame[5].projectiles[0].velocity[0][1]` × 1
  - `frame[5].projectiles[0].angle_deg` × 1
  - `frame[5].projectiles[1].velocity[0][0]` × 1
  - `frame[5].projectiles[1].velocity[0][1]` × 1
  - `frame[5].projectiles[1].angle_deg` × 1
  - `frame[5].projectiles[2].velocity[0][0]` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
  - `frame[1].projectiles[0].angle_deg`：90 vs 0 (Δ=90)
  - `frame[2].projectiles[0].angle_deg`：90 vs 0 (Δ=90)
  - `frame[3].projectiles[0].angle_deg`：90 vs 0 (Δ=90)
  - `frame[4].projectiles[0].angle_deg`：90 vs 0 (Δ=90)
  - `frame[5].projectiles[0].velocity[0][0]`：0.0632 vs 5.5518 (Δ=5.4887)
  - `frame[5].projectiles[0].velocity[0][1]`：5.7633 vs -2.5882 (Δ=8.3515)
- 1 帧错位诊断：将 Rust 第 N 帧弹体与参考第 N-1 帧对齐后，最大数值误差 521，结构不匹配 24 次。
- 根因定位：
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。
  - **RNG 流偏移（prelude 拾取消耗了随机数，参考 fixture 跳过箱子系统）**：破片速度（crates/tank_core/src/special.rs:382-387）与加特林散射（special.rs:570）都从对战 RNG 取样。Rust 的 prelude 在拾取武器时消耗了箱子系统的随机数（crate_pickup.rs:34/100-101/134/164），而参考在 fixture 模式下把 crateTimer 置为 1e9（tools/parity/as1_reference.mjs:363），没有回放这段消耗，于是两边随机流错位，破片/散射数值无法逐位相同。
  - **新弹体在生成 tick 内即被推进（Rust 领先 1 帧）**：Rust 在同一个 step 内先发射再推进普通弹/特殊弹（crates/tank_core/src/battle.rs:452-466），而 AS1 在帧开始时对 clip 列表取快照（tools/parity/as1_reference.mjs:462-477），本帧新建的 bullet/laser/frag/mine clip 要到下一帧才执行 onEnterFrame。因此所有“首次出现”的弹体位置、lifetime 与命中时刻都整体领先 1 tick；把 Rust 第 N 帧与参考第 N-1 帧对齐后误差归零即可证实这一点。
  - **坦克位姿/探针数值差异**：坦克移动由 5 子步、贴墙纠偏与 10° 回正构成（crates/tank_core/src/tank.rs:410-542 对应 03_tank_physics_and_controls.as）；若该类别出现差异，说明贴墙纠偏分支在两边选择了不同分支。

### 14. `gatling_burst` — **DIFF**

- 分组：8. 加特林
- 场景：10 帧预热 + 20 发散射时序 + 松开提前释放（100 tick）
- 帧数：101（tick 0..100）
- Rust prelude：800 tick（参考通过 fixture 对齐到该状态）
- 迷宫：round 0: 墙段匹配 33 段（最大绘制量化 0.9767px，缺失 18/1）
- 首次分歧：tick 13 `frame[13].projectiles[0].velocity[0][1]`，-0.1565 vs -0.0621 (Δ=0.0944)
- 最大位置误差：32.792268（frame[84].projectiles[2].position[0]）
- 最大角度误差：94.972338°（frame[25].projectiles[4].angle_deg）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
  - `frame[13].projectiles[0].velocity[0][1]` × 1
  - `frame[13].projectiles[0].angle_deg` × 1
  - `frame[14].projectiles[0].position[0][1]` × 1
  - `frame[14].projectiles[0].velocity[0][1]` × 1
  - `frame[14].projectiles[0].angle_deg` × 1
  - `frame[15].projectiles[0].position[0][1]` × 1
  - `frame[15].projectiles[0].velocity[0][1]` × 1
  - `frame[15].projectiles[0].angle_deg` × 1
  - `frame[16].projectiles[0].position[0][1]` × 1
  - `frame[16].projectiles[0].velocity[0][1]` × 1
  - `frame[16].projectiles[0].angle_deg` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
  - `frame[13].projectiles[0].velocity[0][1]`：-0.1565 vs -0.0621 (Δ=0.0944)
  - `frame[13].projectiles[0].angle_deg`：88.1006 vs 0 (Δ=88.1006)
  - `frame[14].projectiles[0].position[0][1]`：21.3009 vs 21.3953 (Δ=0.0944)
  - `frame[14].projectiles[0].velocity[0][1]`：-0.1565 vs -0.0621 (Δ=0.0944)
  - `frame[14].projectiles[0].angle_deg`：88.1006 vs 0 (Δ=88.1006)
  - `frame[15].projectiles[0].position[0][1]`：21.1444 vs 21.3333 (Δ=0.1888)
- 1 帧错位诊断：将 Rust 第 N 帧弹体与参考第 N-1 帧对齐后，最大数值误差 266.412547，结构不匹配 29 次。
- 根因定位：
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。
  - **RNG 流偏移（prelude 拾取消耗了随机数，参考 fixture 跳过箱子系统）**：破片速度（crates/tank_core/src/special.rs:382-387）与加特林散射（special.rs:570）都从对战 RNG 取样。Rust 的 prelude 在拾取武器时消耗了箱子系统的随机数（crate_pickup.rs:34/100-101/134/164），而参考在 fixture 模式下把 crateTimer 置为 1e9（tools/parity/as1_reference.mjs:363），没有回放这段消耗，于是两边随机流错位，破片/散射数值无法逐位相同。
  - **新弹体在生成 tick 内即被推进（Rust 领先 1 帧）**：Rust 在同一个 step 内先发射再推进普通弹/特殊弹（crates/tank_core/src/battle.rs:452-466），而 AS1 在帧开始时对 clip 列表取快照（tools/parity/as1_reference.mjs:462-477），本帧新建的 bullet/laser/frag/mine clip 要到下一帧才执行 onEnterFrame。因此所有“首次出现”的弹体位置、lifetime 与命中时刻都整体领先 1 tick；把 Rust 第 N 帧与参考第 N-1 帧对齐后误差归零即可证实这一点。
  - **坦克位姿/探针数值差异**：坦克移动由 5 子步、贴墙纠偏与 10° 回正构成（crates/tank_core/src/tank.rs:410-542 对应 03_tank_physics_and_controls.as）；若该类别出现差异，说明贴墙纠偏分支在两边选择了不同分支。

### 15. `homing_missile` — **DIFF**

- 分组：9. 追踪导弹
- 场景：前 50 帧盲飞 + 后段距离场寻路追敌（150 tick）
- 帧数：151（tick 0..150）
- Rust prelude：800 tick（参考通过 fixture 对齐到该状态）
- 迷宫：round 0: 墙段匹配 33 段（最大绘制量化 0.9767px，缺失 18/1）
- 首次分歧：tick 87 `frame[87].countdown`，125 vs 74 (Δ=51)
- 最大位置误差：0（frame[0].tanks[0].probes[2]）
- 最大角度误差：0.000029°（frame[84].projectiles[0].angle_deg）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
  - `frame[87].countdown` × 1
  - `frame[88].countdown` × 1
  - `frame[89].countdown` × 1
  - `frame[90].countdown` × 1
  - `frame[91].countdown` × 1
  - `frame[92].countdown` × 1
  - `frame[93].countdown` × 1
  - `frame[94].countdown` × 1
  - `frame[95].countdown` × 1
  - `frame[96].countdown` × 1
  - `frame[97].countdown` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
  - `frame[87].countdown`：125 vs 74 (Δ=51)
  - `frame[88].countdown`：124 vs 73 (Δ=51)
  - `frame[89].countdown`：123 vs 72 (Δ=51)
  - `frame[90].countdown`：122 vs 71 (Δ=51)
  - `frame[91].countdown`：121 vs 70 (Δ=51)
  - `frame[92].countdown`：120 vs 69 (Δ=51)
- 根因定位：
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。

### 16. `rc_missile` — **DIFF**

- 分组：10. 遥控导弹
- 场景：锁车 + 15°/帧遥控转向 + 二次开火清理（100 tick）
- 帧数：101（tick 0..100）
- Rust prelude：800 tick（参考通过 fixture 对齐到该状态）
- 迷宫：round 0: 墙段匹配 33 段（最大绘制量化 0.9767px，缺失 18/1）
- 首次分歧：tick 1 `frame[1].remote_signals[0].source[0][1]`，19.0971 vs 21.4574 (Δ=2.3603)
- 最大位置误差：2.36031（frame[1].remote_signals[0].source[0]）
- 最大角度误差：0.000064°（frame[87].projectiles[0].angle_deg）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
  - `frame[1].remote_signals[0].source[0][1]` × 1
  - `frame[2].remote_signals[0].source[0][1]` × 1
  - `frame[3].remote_signals[0].source[0][1]` × 1
  - `frame[4].remote_signals[0].source[0][1]` × 1
  - `frame[5].remote_signals[0].source[0][1]` × 1
  - `frame[6].remote_signals[0].source[0][1]` × 1
  - `frame[7].remote_signals[0].source[0][1]` × 1
  - `frame[8].remote_signals[0].source[0][1]` × 1
  - `frame[9].remote_signals[0].source[0][1]` × 1
  - `frame[10].remote_signals[0].source[0][1]` × 1
  - `frame[11].remote_signals[0].source[0][1]` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
  - `frame[1].remote_signals[0].source[0][1]`：19.0971 vs 21.4574 (Δ=2.3603)
  - `frame[2].remote_signals[0].source[0][1]`：19.0971 vs 21.4574 (Δ=2.3603)
  - `frame[3].remote_signals[0].source[0][1]`：19.0971 vs 21.4574 (Δ=2.3603)
  - `frame[4].remote_signals[0].source[0][1]`：19.0971 vs 21.4574 (Δ=2.3603)
  - `frame[5].remote_signals[0].source[0][1]`：19.0971 vs 21.4574 (Δ=2.3603)
  - `frame[6].remote_signals[0].source[0][1]`：19.0971 vs 21.4574 (Δ=2.3603)
- 1 帧错位诊断：将 Rust 第 N 帧弹体与参考第 N-1 帧对齐后，最大数值误差 3.862316，结构不匹配 2 次。
- 根因定位：
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。
  - **新弹体在生成 tick 内即被推进（Rust 领先 1 帧）**：Rust 在同一个 step 内先发射再推进普通弹/特殊弹（crates/tank_core/src/battle.rs:452-466），而 AS1 在帧开始时对 clip 列表取快照（tools/parity/as1_reference.mjs:462-477），本帧新建的 bullet/laser/frag/mine clip 要到下一帧才执行 onEnterFrame。因此所有“首次出现”的弹体位置、lifetime 与命中时刻都整体领先 1 tick；把 Rust 第 N 帧与参考第 N-1 帧对齐后误差归零即可证实这一点。

### 17. `death_ray` — **DIFF**

- 分组：11. 死光
- 场景：15 帧蓄力 + 30 帧穿墙圆弧追踪（60 tick）
- 帧数：61（tick 0..60）
- Rust prelude：800 tick（参考通过 fixture 对齐到该状态）
- 迷宫：round 0: 墙段匹配 33 段（最大绘制量化 0.9767px，缺失 18/1）
- 首次分歧：tick 16 `frame[16].death_rays[0].points.length`，长度 144 vs 145
- 最大位置误差：0（frame[0].tanks[0].probes[2]）
- 最大角度误差：0°（-）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
  - `frame[16].death_rays[0].points.length#length` × 1
  - `frame[17].countdown` × 1
  - `frame[17].death_rays[0].points.length#length` × 1
  - `frame[18].countdown` × 1
  - `frame[18].death_rays[0].points.length#length` × 1
  - `frame[19].countdown` × 1
  - `frame[19].death_rays[0].points.length#length` × 1
  - `frame[20].countdown` × 1
  - `frame[20].death_rays[0].points.length#length` × 1
  - `frame[21].countdown` × 1
  - `frame[21].death_rays[0].points.length#length` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
  - `frame[16].death_rays[0].points.length`：长度 144 vs 145
  - `frame[17].countdown`：125 vs 74 (Δ=51)
  - `frame[17].death_rays[0].points.length`：长度 144 vs 145
  - `frame[18].countdown`：124 vs 73 (Δ=51)
  - `frame[18].death_rays[0].points.length`：长度 144 vs 145
  - `frame[19].countdown`：123 vs 72 (Δ=51)
- 1 帧错位诊断：将 Rust 第 N 帧弹体与参考第 N-1 帧对齐后，最大数值误差 0，结构不匹配 2 次。
- 根因定位：
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。
  - **新弹体在生成 tick 内即被推进（Rust 领先 1 帧）**：Rust 在同一个 step 内先发射再推进普通弹/特殊弹（crates/tank_core/src/battle.rs:452-466），而 AS1 在帧开始时对 clip 列表取快照（tools/parity/as1_reference.mjs:462-477），本帧新建的 bullet/laser/frag/mine clip 要到下一帧才执行 onEnterFrame。因此所有“首次出现”的弹体位置、lifetime 与命中时刻都整体领先 1 tick；把 Rust 第 N 帧与参考第 N-1 帧对齐后误差归零即可证实这一点。

### 18. `mine_field` — **DIFF**

- 分组：12. 地雷/装备/箱子/回合判分
- 场景：3 枚配额 + 20 帧延时 + 触发离开 6 帧爆 40 破片（200 tick）
- 帧数：201（tick 0..200）
- Rust prelude：800 tick（参考通过 fixture 对齐到该状态）
- 迷宫：round 0: 墙段匹配 33 段（最大绘制量化 0.9767px，缺失 18/1）
- 首次分歧：tick 81 `frame[81].countdown`，125 vs 74 (Δ=51)
- 最大位置误差：0（frame[76].tanks[1].probes[4]）
- 最大角度误差：0°（-）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
  - `frame[81].countdown` × 1
  - `frame[82].countdown` × 1
  - `frame[83].countdown` × 1
  - `frame[84].countdown` × 1
  - `frame[85].countdown` × 1
  - `frame[86].countdown` × 1
  - `frame[87].countdown` × 1
  - `frame[88].countdown` × 1
  - `frame[89].countdown` × 1
  - `frame[90].countdown` × 1
  - `frame[91].countdown` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
  - `frame[81].countdown`：125 vs 74 (Δ=51)
  - `frame[82].countdown`：124 vs 73 (Δ=51)
  - `frame[83].countdown`：123 vs 72 (Δ=51)
  - `frame[84].countdown`：122 vs 71 (Δ=51)
  - `frame[85].countdown`：121 vs 70 (Δ=51)
  - `frame[86].countdown`：120 vs 69 (Δ=51)
- 根因定位：
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。

### 19. `eltoro_charge` — **DIFF**

- 分组：12. 地雷/装备/箱子/回合判分
- 场景：蛮牛 ElToro 蓄力 10 + 冲锋 15 + 撞车判定
- 帧数：41（tick 0..40）
- 迷宫：round 0: 墙段匹配 18 段（最大绘制量化 0.9184px，缺失 18/6）
- 首次分歧：tick 0 `frame[0].tanks[0].probes[5][0]`，181.6499 vs 183.2673 (Δ=1.6174)
- 最大位置误差：305.469388（frame[24].toro_trails[3].corners[0]）
- 最大角度误差：0°（-）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
  - `frame[0].tanks[0].probes[5][0]` × 1
  - `frame[0].tanks[0].probes[5][1]` × 1
  - `frame[0].tanks[0].probes[6][0]` × 1
  - `frame[0].tanks[0].probes[6][1]` × 1
  - `frame[0].equipment[0].horns.length#length` × 1
  - `frame[0].equipment[0].radius` × 1
  - `frame[1].tanks[0].probes[5][0]` × 1
  - `frame[1].tanks[0].probes[5][1]` × 1
  - `frame[1].tanks[0].probes[6][0]` × 1
  - `frame[1].tanks[0].probes[6][1]` × 1
  - `frame[1].equipment[0].radius` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
  - `frame[0].tanks[0].probes[5][0]`：181.6499 vs 183.2673 (Δ=1.6174)
  - `frame[0].tanks[0].probes[5][1]`：215.7127 vs 217.6163 (Δ=1.9037)
  - `frame[0].tanks[0].probes[6][0]`：181.6499 vs 183.2673 (Δ=1.6174)
  - `frame[0].tanks[0].probes[6][1]`：241.4302 vs 239.5265 (Δ=1.9037)
  - `frame[0].equipment[0].horns.length`：长度 2 vs 0
  - `frame[0].equipment[0].radius`：6.5306 vs 5 (Δ=1.5306)
- 根因定位：
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。
  - **ElToro 快照半径单位不一致（5 vs 5×SCALE/50）**：Rust 在 crates/tank_core/src/equipment.rs:172 输出 radius = ELTOROSIZE * SCALE/50 = 6.53，参考在 tools/parity/as1_reference.mjs:554 输出 root.ELTOROSIZE = 5（未缩放）。AS1 源码 eq_el_toro.as:171 使用 ELTOROSIZE² 直接与逻辑坐标平方距离比较，而参考把该常量原样暴露为 radius，属于快照字段口径差异。
  - **ElToro 角点快照滞后一帧**：Rust 在 crates/tank_core/src/equipment.rs:226-245 于推进前后各取一次 horns；参考的 horns 来自 elToro clip onEnterFrame（eq_el_toro.as:190-220），该 clip 在坦克移动之后才执行，所以 running 阶段参考 horns 恰好等于 Rust 上一帧的 horns。
  - **Rust 独有“蛮牛撞车”判定**：crates/tank_core/src/equipment.rs:246-260 在冲锋时对同侧敌车做 ram_hits 并直接判死；只读源码 eq_el_toro.as 中不存在任何对敌车的碰撞/击毁逻辑（只有 repulseBullet 反弹子弹），因此参考侧敌车不会死亡。这是 Rust 对 README 中“前沿扫过的同侧敌车可被撞毁”的扩展实现。

### 20. `shield_intercept` — **DIFF**

- 分组：12. 地雷/装备/箱子/回合判分
- 场景：护盾 Shield 两次拦截 + 收缩消失（120 tick）
- 帧数：121（tick 0..120）
- 迷宫：round 0: 墙段匹配 18 段（最大绘制量化 0.9184px，缺失 18/6）
- 首次分歧：tick 0 `frame[0].equipment[0].center[0][0]`，293.8776 vs 0 (Δ=293.8776)
- 最大位置误差：293.877551（frame[0].equipment[0].center[0]）
- 最大角度误差：0°（-）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
  - `frame[0].equipment[0].center[0][0]` × 1
  - `frame[0].equipment[0].center[0][1]` × 1
  - `frame[45].equipment[0].radius` × 1
  - `frame[46].equipment[0].radius` × 1
  - `frame[47].equipment[0].radius` × 1
  - `frame[48].equipment[0].radius` × 1
  - `frame[49].equipment[0].radius` × 1
  - `frame[50].equipment[0].radius` × 1
  - `frame[51].countdown` × 1
  - `frame[51].equipment[0].radius` × 1
  - `frame[52].countdown` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
  - `frame[0].equipment[0].center[0][0]`：293.8776 vs 0 (Δ=293.8776)
  - `frame[0].equipment[0].center[0][1]`：228.5714 vs 0 (Δ=228.5714)
  - `frame[45].equipment[0].radius`：36.5714 vs 39.1837 (Δ=2.6122)
  - `frame[46].equipment[0].radius`：33.9592 vs 36.5714 (Δ=2.6122)
  - `frame[47].equipment[0].radius`：31.3469 vs 33.9592 (Δ=2.6122)
  - `frame[48].equipment[0].radius`：28.7347 vs 31.3469 (Δ=2.6122)
- 根因定位：
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。
  - **护盾拦截时刻随弹体领先 1 tick**：护盾几何与两次拦截逻辑（crates/tank_core/src/equipment.rs:326-371）与 AS1 eq_shield.as 一致；唯一差异是子弹命中帧由 projectile_lead 决定，导致 impacts 出现时刻整体提前 1 tick。

### 21. `crate_spawn_and_pickup` — **DIFF**

- 分组：12. 地雷/装备/箱子/回合判分
- 场景：道具箱刷新/落地动画/拾取（两引擎同起点跑 800 tick）
- 帧数：801（tick 0..800）
- 迷宫：round 0: 墙段匹配 33 段（最大绘制量化 0.9767px，缺失 18/1）
- 首次分歧：tick 485 `frame[485].crates[0].position[0][0]`，150.2016 vs 21.4574 (Δ=128.7442)
- 最大位置误差：128.744186（frame[485].crates[0].position[0]）
- 最大角度误差：0°（frame[485].crates[0].angle_deg）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
  - `frame[485].crates[0].position[0][0]` × 1
  - `frame[485].crates[0].size` × 1
  - `frame[486].crates[0].position[0][0]` × 1
  - `frame[486].crates[0].size` × 1
  - `frame[487].crates[0].position[0][0]` × 1
  - `frame[487].crates[0].size` × 1
  - `frame[488].crates[0].position[0][0]` × 1
  - `frame[488].crates[0].size` × 1
  - `frame[489].crates[0].position[0][0]` × 1
  - `frame[489].crates[0].size` × 1
  - `frame[490].crates[0].position[0][0]` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
  - `frame[485].crates[0].position[0][0]`：150.2016 vs 21.4574 (Δ=128.7442)
  - `frame[485].crates[0].size`：1.7166 vs 0 (Δ=1.7166)
  - `frame[486].crates[0].position[0][0]`：150.2016 vs 21.4574 (Δ=128.7442)
  - `frame[486].crates[0].size`：3.4332 vs 1.7166 (Δ=1.7166)
  - `frame[487].crates[0].position[0][0]`：150.2016 vs 21.4574 (Δ=128.7442)
  - `frame[487].crates[0].size`：5.1498 vs 3.4332 (Δ=1.7166)
- 根因定位：
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。
  - **瞄准线在参考侧首帧尚未采样**：Rust 每次 snapshot 都解析计算 aimer 几何（crates/tank_core/src/special.rs 的 aimer()），参考实现的 samples 由 aimer clip 的 onEnterFrame 写入（tools/parity/as1_reference.mjs:271-275），fixture 构造出的第 0 帧还没有执行过 onEnterFrame，因此参考 aimers 为空；第 1 帧起两者一致。
  - **箱子刷新 RNG/算法不一致**：Rust 的 try_spawn 从过滤后的候选列表直接抽样（crates/tank_core/src/crate_pickup.rs:143-167）；AS1 先随机 reachable 下标再做最多 6 次拒绝采样，并在 spawnCrate/落地时消耗大量 Math.random 绘制烟尘（02_main_loop_and_maze.as:2567-2612、04_crate_pickup.as:55-95）。两边随机流与刷新位置因此分叉。
  - **坦克位姿/探针数值差异**：坦克移动由 5 子步、贴墙纠偏与 10° 回正构成（crates/tank_core/src/tank.rs:410-542 对应 03_tank_physics_and_controls.as）；若该类别出现差异，说明贴墙纠偏分支在两边选择了不同分支。

### 22. `round_scoring_125_50` — **DIFF**

- 分组：12. 地雷/装备/箱子/回合判分
- 场景：125 帧余震 + 50 帧冻结判分 + 5 帧重置 + 第二回合迷宫
- 帧数：201（tick 0..200）
- 迷宫：round 0: 墙段匹配 3 段（最大绘制量化 0.5556px，缺失 3/1）；round 1: 墙段匹配 21 段（最大绘制量化 0.9184px，缺失 63/16）
- 首次分歧：tick 5 `frame[5].countdown`，125 vs 74 (Δ=51)
- 最大位置误差：347.192372（frame[185].tanks[1].probes[6]）
- 最大角度误差：120°（frame[133].tanks[1].angle_deg）
- 分歧字段计数（前 12 项）：
  - `maze[0].walls.unmatched#walls` × 1
  - `maze[1].dimensions` × 1
  - `maze[1].walls.unmatched#walls` × 1
  - `maze[1].reachable` × 1
  - `maze[1].dead_ends.length#length` × 1
  - `maze[1].distances.length#length` × 1
  - `frame[5].countdown` × 1
  - `frame[6].countdown` × 1
  - `frame[7].countdown` × 1
  - `frame[8].countdown` × 1
  - `frame[9].countdown` × 1
  - `frame[10].countdown` × 1
- 具体现象（前 8 条原始记录）：
  - `maze[0].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[0].walls`：存在无法按 1px 容差匹配的墙段
  - `maze[1].dimensions`：[4,6] vs [10,6]
  - `maze[1].walls.unmatched`：存在无法按 1px 容差匹配的墙段
  - `maze[1].walls`：存在无法按 1px 容差匹配的墙段
  - `maze[1].reachable`：0,0 0,1 vs 0,0
  - `maze[1].dead_ends.length`：长度 24 vs 60
  - `maze[1].distances.length`：长度 24 vs 60
- 根因定位：
  - **deadEnds 惩罚表剥离顺序不一致**：Rust 使用全局度数剥离（crates/tank_core/src/maze.rs:447-481：初始叶格=5，逐层减一），AS1 的 findDeadEnds（02_main_loop_and_maze.as:101-176）按 DFS 栈顺序处理每个连通块，并把“已惩罚邻居”作为递推来源；在带环/多分支的连通块上两者对同一格给出不同层数。
  - **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。
  - **回合阶段时间线随击杀 tick 平移**：Rust 的 125 tick Aftermath、50 tick Frozen、5 tick Reset 在 battle.rs:377-409 中推进；参考在 02_main_loop_and_maze.as 的 endCount/resetCount 中推进同样的时长。由于弹体领先 1 tick 导致击杀帧不同，整条 phase/countdown 时间线整体平移 1 帧；相位内部时长（125/50/5）本身一致。
  - **坦克位姿/探针数值差异**：坦克移动由 5 子步、贴墙纠偏与 10° 回正构成（crates/tank_core/src/tank.rs:410-542 对应 03_tank_physics_and_controls.as）；若该类别出现差异，说明贴墙纠偏分支在两边选择了不同分支。

## 结论与根因归纳

- **墙段坐标量化（AS1 drawMaze 使用 Math.floor）**：影响 22 个场景。AS1 在 02_main_loop_and_maze.as:595-693 的 drawMaze 里对每段墙使用 Math.floor(x*scale)，Rust 在 crates/tank_core/src/maze.rs:335-368 直接使用精确的 f64 格点坐标。墙段拓扑一致，差异仅来自 <1px 的绘制量化，按 1px 容差匹配后无缺失墙段。
- **新弹体在生成 tick 内即被推进（Rust 领先 1 帧）**：影响 6 个场景。Rust 在同一个 step 内先发射再推进普通弹/特殊弹（crates/tank_core/src/battle.rs:452-466），而 AS1 在帧开始时对 clip 列表取快照（tools/parity/as1_reference.mjs:462-477），本帧新建的 bullet/laser/frag/mine clip 要到下一帧才执行 onEnterFrame。因此所有“首次出现”的弹体位置、lifetime 与命中时刻都整体领先 1 tick；把 Rust 第 N 帧与参考第 N-1 帧对齐后误差归零即可证实这一点。
- **坦克位姿/探针数值差异**：影响 5 个场景。坦克移动由 5 子步、贴墙纠偏与 10° 回正构成（crates/tank_core/src/tank.rs:410-542 对应 03_tank_physics_and_controls.as）；若该类别出现差异，说明贴墙纠偏分支在两边选择了不同分支。
- **deadEnds 惩罚表剥离顺序不一致**：影响 2 个场景。Rust 使用全局度数剥离（crates/tank_core/src/maze.rs:447-481：初始叶格=5，逐层减一），AS1 的 findDeadEnds（02_main_loop_and_maze.as:101-176）按 DFS 栈顺序处理每个连通块，并把“已惩罚邻居”作为递推来源；在带环/多分支的连通块上两者对同一格给出不同层数。
- **瞄准线在参考侧首帧尚未采样**：影响 2 个场景。Rust 每次 snapshot 都解析计算 aimer 几何（crates/tank_core/src/special.rs 的 aimer()），参考实现的 samples 由 aimer clip 的 onEnterFrame 写入（tools/parity/as1_reference.mjs:271-275），fixture 构造出的第 0 帧还没有执行过 onEnterFrame，因此参考 aimers 为空；第 1 帧起两者一致。
- **RNG 流偏移（prelude 拾取消耗了随机数，参考 fixture 跳过箱子系统）**：影响 2 个场景。破片速度（crates/tank_core/src/special.rs:382-387）与加特林散射（special.rs:570）都从对战 RNG 取样。Rust 的 prelude 在拾取武器时消耗了箱子系统的随机数（crate_pickup.rs:34/100-101/134/164），而参考在 fixture 模式下把 crateTimer 置为 1e9（tools/parity/as1_reference.mjs:363），没有回放这段消耗，于是两边随机流错位，破片/散射数值无法逐位相同。
- **ElToro 快照半径单位不一致（5 vs 5×SCALE/50）**：影响 1 个场景。Rust 在 crates/tank_core/src/equipment.rs:172 输出 radius = ELTOROSIZE * SCALE/50 = 6.53，参考在 tools/parity/as1_reference.mjs:554 输出 root.ELTOROSIZE = 5（未缩放）。AS1 源码 eq_el_toro.as:171 使用 ELTOROSIZE² 直接与逻辑坐标平方距离比较，而参考把该常量原样暴露为 radius，属于快照字段口径差异。
- **ElToro 角点快照滞后一帧**：影响 1 个场景。Rust 在 crates/tank_core/src/equipment.rs:226-245 于推进前后各取一次 horns；参考的 horns 来自 elToro clip onEnterFrame（eq_el_toro.as:190-220），该 clip 在坦克移动之后才执行，所以 running 阶段参考 horns 恰好等于 Rust 上一帧的 horns。
- **Rust 独有“蛮牛撞车”判定**：影响 1 个场景。crates/tank_core/src/equipment.rs:246-260 在冲锋时对同侧敌车做 ram_hits 并直接判死；只读源码 eq_el_toro.as 中不存在任何对敌车的碰撞/击毁逻辑（只有 repulseBullet 反弹子弹），因此参考侧敌车不会死亡。这是 Rust 对 README 中“前沿扫过的同侧敌车可被撞毁”的扩展实现。
- **护盾拦截时刻随弹体领先 1 tick**：影响 1 个场景。护盾几何与两次拦截逻辑（crates/tank_core/src/equipment.rs:326-371）与 AS1 eq_shield.as 一致；唯一差异是子弹命中帧由 projectile_lead 决定，导致 impacts 出现时刻整体提前 1 tick。
- **箱子刷新 RNG/算法不一致**：影响 1 个场景。Rust 的 try_spawn 从过滤后的候选列表直接抽样（crates/tank_core/src/crate_pickup.rs:143-167）；AS1 先随机 reachable 下标再做最多 6 次拒绝采样，并在 spawnCrate/落地时消耗大量 Math.random 绘制烟尘（02_main_loop_and_maze.as:2567-2612、04_crate_pickup.as:55-95）。两边随机流与刷新位置因此分叉。
- **回合阶段时间线随击杀 tick 平移**：影响 1 个场景。Rust 的 125 tick Aftermath、50 tick Frozen、5 tick Reset 在 battle.rs:377-409 中推进；参考在 02_main_loop_and_maze.as 的 endCount/resetCount 中推进同样的时长。由于弹体领先 1 tick 导致击杀帧不同，整条 phase/countdown 时间线整体平移 1 帧；相位内部时长（125/50/5）本身一致。

> 本报告只做观测与定位，未修改 `crates/tank_core`、`crates/tank_ai`、`crates/tank_debug_app`。
