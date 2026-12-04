# TankTrouble-Rust 基座性能优化综合规划（三方观点融合版）

> **仓库基线**：`dev-arena` 分支最新提交 `7c39d65`（已通过 `git` 完整克隆至 `c:/Users/Administrator/Desktop/tank/tank-trouble-rust`）。  
> **本机环境核实**：`rustc / cargo 1.100.1`（`x86_64-pc-windows-gnu`）、`git`（`C:\Program Files\Git\cmd\git.exe`）、`node`（`C:\Program Files\nodejs\node.exe`）均已就绪，无需额外下载便携版。  
> **本轮范围红线**：**第一步只做最基础的 Rust 无头基座性能优化，不触碰任何游戏玩法、平衡规则或客户端视觉逻辑**；所有物理、随机数消耗顺序、`.ttrep` 回放、4399 对拍与 `LaikaBot` 决策在优化前后必须**逐位一致**。

---

## 一、三方观点交叉核验与裁决

在通读仓库全部文档（含 [对话记录_精修与源码对齐.md](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/docs/对话记录_精修与源码对齐.md)、[AI竞技场架构规划.md](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/docs/AI竞技场架构规划.md)、[BOT_SDK_黑盒开发指南.md](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/docs/BOT_SDK_黑盒开发指南.md)）并逐一核查核心源码后，对三份输入观点的采纳与纠偏如下：

| 来源 | 核心价值（采纳） | 源码/实测复核发现的偏差或边界（裁决） |
| :--- | :--- | :--- |
| **对话 1**<br>(`056884f0`) | ① 实测抓出本机 Win2016 VM 的 **`Instant::now()` 陷阱（单次 11–12 µs）**，必须用整段计时与 `rdtsc`；<br>② 引入全局 `GlobalAlloc` 分配计数；<br>③ 坚持 **P0 基准 + 逐位确定性黄金哈希门禁先行**，禁用 `target-cpu=native` / fast-math / FMA。 | ① 误判本机缺 `git`/`node`（实际已安装，仅不在默认 shell PATH 中）；<br>② 未覆盖 16P 全特武混战、`tank_arena` JSON IPC 与前端渲染。 |
| **对话 2**<br>(`d8fee37c`) | ① 摸清全栈多车热点：16P Laika 首帧建图尖峰（14.4 ms）、16P 全特武混战（167.9 µs）、`Battle::clone()`（3.87 µs）、MCTS 8 步推演预算、16 席 JSON IPC（4.13 ms / 272.6 KB）及 16P 渲染（29.3 ms）；<br>② 精准定位 32 份重复 `ProbeWalls`、`collision_points` 堆分配、`repulsor_mask` 与 `Maze` 静态字段 `Arc` 化。 | ① **`perf_probe` 局部计时污染**：`laika` 压测循环内每 tick 调了 2 次 `Instant::now()`，受 VM 11–12 µs 影响导致 2P `sim` 虚高（实测 2.6 µs 误报为 10.3 µs），且 16P 特武每 45 步混入迷宫重建；<br>② **激光折点合并陷阱**：[special.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_core/src/special.rs#L527-L536) 依赖 `points.drain(..70)` 实现每帧精确缩短尾迹，不能粗暴删减内部点，只宜在快照/协议层或按段长索引压缩；<br>③ **`DistanceField` 非无权图**：[navigation.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_ai/src/navigation.rs#L202) 与 4399 规则明确斜向权重为 `√2`，不可错改为无权 BFS；<br>④ 顺手发现的 3 处友伤/地雷规则细节属**玩法层**，本轮冻结不动。 |
| **文字建议**<br>（外部调研 + Profile） | ① **确立正确优先级**：基准与确定性护栏（Rapier 式 FNV 位级哈希）→ 算法级大头优化 → 微优化，**先不抠编译参数**；<br>② **核心剖面定位**：AI 躲避（`evasion.rs` + `motion.rs`）占 AI 耗时约 **70%**（视界提前退出、预算 `sin/cos`、净空粗筛、合并重复墙索引）；<br>③ **补齐跨平台确定性短板**：用 `libm` 替代 `f64::sin_cos`/`atan2`（保持 `f64` 不改定点，实测速度）；<br>④ **理性克制**：`Battle` 纯值 `clone()` 已足够便宜，GGRS 逐帧存档够用；Rayon 跨局并行在 ≥16 环境划算；SoA+SIMD 过早；网格 DDA 优先级低。 | 源码全量检索确认：`tank_core` + `tank_ai` 全部超越函数调用（`sin_cos` / `sin` / `cos` / `atan2`）**总计仅 17 处**（`tank_core` 13 处、`tank_ai` 4 处），可极低成本收口到单一确定性数学模块并做 A/B 测速。 |

---

## 二、当前基座性能真相（去噪后的基线认知）

结合两份实测（剔除 `Instant::now()` 污染后）：
- **纯内核基础盘健康**：2 车 `Battle::step` 约 **2.6 µs/tick（~39 万 tick/s）**；但多车（16P）且叠加特殊武器与每 tick 快照时，会退化至 **30–100+ µs/tick**，且快照每 tick 产生 **20+ 次堆分配**。
- **无头吞吐第一大瓶颈是 `tank_ai`（Laika），占总 CPU 约 97%**：
  - 开局 16 车各自重建导航与 2 份 `ProbeWalls`（共 **32 份**嵌套 `Vec<Vec<WallBounds>>`），造成 **14.4 ms** 首帧尖峰；
  - 常态决策单 Bot 约 **85–143 µs/tick**，其中躲避推演（[evasion.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_ai/src/evasion.rs#L561-L695) + [motion.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_ai/src/motion.rs#L84-L139)）独占约 **70%**。
- **外部 Bot 批量评测瓶颈在 `tank_arena` JSON 协议**：16 席重复格式化公共状态 + 激光 560 点膨胀，单 tick 耗时 **4.13 ms**、报文 **272.6 KB**。
- **跨平台隐患**：热路径依赖宿主 libm 的 `f64::sin_cos` / `atan2`，在 Windows / Linux / Android / WASM 间存在 ULP 分叉风险。

---

## 三、分阶段优化路线图

> [!IMPORTANT]
> **第一步（本次启动）聚焦 Stage 0 → Stage 3（纯 Rust 无头基座：基准护栏 → AI 算法大头 → 内核热路径与零分配 → 跨平台数学确定性）**。  
> Stage 4 的前端 120Hz 渲染优化、外部 Bot 协议/多局并行、以及玩法层 3 处规则细节统一归入后续阶段，避免范围蔓延。

```mermaid
flowchart LR
  S0["Stage 0: 基准套件 + FNV 位级黄金哈希护栏"] --> S1["Stage 1: Laika AI 算法优化 (70% 躲避 + 共享导航)"]
  S1 --> S2["Stage 2: tank_core 探针/变换缓存 + 快照/Clone 零分配 + Release Profile"]
  S2 --> S3["Stage 3: 17 处 sin/cos/atan2 收口 + libm 跨平台确定性实测"]
  S3 --> S4["Stage 4 (后续): tank_arena IPC 瘦身 / 多局并行 / 120Hz 渲染"]
```

---

### Stage 0：基准测试套件与确定性黄金哈希护栏（必须最先落地，风险为零）

1. **新增正式无头压测 crate `crates/tank_bench`**
   - 保持零重依赖，内置全局 `GlobalAlloc` 分配计数（`allocs/tick`、`bytes/tick`）；
   - **规避 Win2016 VM `Instant::now()` 11–12 µs 陷阱**：宏基准统一整段计时，微剖析采用 x86 `rdtsc`（~12–17 ns）分项统计 `evasion` / `trajectory` / `navigation` / `opening` 耗时占比；
   - 统一覆盖核心指标面板：
     - `tank_core`: 2/4/8/16P 普通弹与全特武稳态 `step`（剔除建图污染）、`snapshot`、`battle.clone()`、`restart_round`、8 步 MCTS 前向推演（回答“单核 8ms 能试多少条路线”）；
     - `tank_ai`: 2/4/8/16P 开局首帧初始化 + 常态 `LaikaBot::input` + 内部子阶段占比；
     - `tank_arena`: 16 席 JSON 观测编码与动作解析；
     - 整机多核每秒完整对局吞吐（回答“整机每秒能跑完多少场固定对局”）。
2. **建立 Rapier 式逐位 FNV-1a 黄金哈希回归门禁**
   - 作为 `cargo test` 测试固定进仓库，覆盖至少 4 组固定种子场景：Classic 2P、Arena 4P/16P 全武器、Laika 2P/8P/16P 对战；
   - 对每 tick 关键状态（坦克坐标/角度/存活/分数、弹体位置与速度，全部通过 `f64::to_bits()` 喂入 FNV-1a）以及每 tick Laika 输出的 `TankInput` 序列计算黄金哈希；
   - 同步串联本机已有的 `node tools/parity/run_parity.mjs`、`duel_parity.mjs` 与 `.ttrep` 回放一致性检查；
   - **硬门禁**：Stage 1–2 的每一次提交都必须保证所有黄金哈希 **100% 逐位一致**。

---

### Stage 1：Laika AI 算法级核心优化（最大收益，目标提速 4×–10×，决策逐位不变）

先以 Stage 0 的 `rdtsc` 剖面结果为准绳，按收益由高到低推进四项算法改造：

1. **合并重复墙索引，彻底移除 32 份私有 `ProbeWalls`**
   - 目标：[maze.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_core/src/maze.rs#L240-L317)、[motion.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_ai/src/motion.rs#L143-L214)、[lib.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_ai/src/lib.rs#L192-L222)、[opening.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_ai/src/opening.rs#L21-L50)
   - 现状：内核 `Maze` 已有扁平 `SpatialWalls`，但每个 `LaikaBot` 开局仍分别在 `RoundMemory` 与 `Tactics` 构造两套嵌套 `Vec<Vec<WallBounds>>`（16 车共 32 份）。
   - 方案：在 `Maze` 暴露只读点测墙接口（分别对齐逻辑墙与绘制墙的舍入边界），让 `tank_ai` 直接查询 `Maze` 扁平网格，消除全部 `ProbeWalls` 构造与指针间接寻址。
2. **同局所有 Bot 共享只读迷宫导航数据（消除 14.4 ms 开局尖峰）**
   - 目标：[maze.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_core/src/maze.rs)、[navigation.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_ai/src/navigation.rs#L26-L55)
   - 方案：将只读的 `DeadEndPenalties` 与按格子线性索引存储的惰性距离场缓存（`Arc<Vec<OnceLock<DistanceField>>>`，替代每 Bot 私有的 `BTreeMap<(u32, u32), DistanceField>` 及 `maze.clone()`）挂载到 `Maze` 内部。保留 8 方向加权 Dijkstra（正交 1、斜向 `√2`）算法不变，确保最短路数值与选路顺序逐位一致。
3. **躲避模块（`evasion.rs` + `motion.rs`）深度提速（攻克 ~70% AI 耗时大头）**
   - 目标：[evasion.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_ai/src/evasion.rs#L561-L695)、[motion.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_ai/src/motion.rs#L63-L140)
   - 方案：
     - **提前结束视界循环**：在 `Threats` 预统计 `flights` 最大结束时间 `max_flight_end`、光束有效上限（12）与地雷存在标志，无剩余威胁时 `risk()` 的 `0..horizon` 循环立刻 `break`；
     - **预计算 `sin/cos` 与姿态缓存**：在 `Motion` 预存相对旋转增量和朝向 `(sin, cos)`，避免每个 `step()` 内 5 子步 × 转向/移动重复调用 10+ 次 `sin_cos()`；
     - **净空距离粗筛**：在 `Maze` 为每个格子或局部区域预计算保守安全内框/最小墙距，当 `to.position` 距最近墙体大于坦克最大探针外接半径时，直接跳过 21–23 个探针的逐点查墙；
     - **消除重复候选推演与临时堆分配**：复用 `dodge_trajectories` 中已计算过的 `idle` 与 `(intended, 5)` 风险；同一 `input` 的 `steering=5` 与 `steering=9` 共享前 5 帧推演前缀；复用护盾 `covered` 标记缓冲，消除每次 `risk()` 的 `vec![false; flights.len()]` 分配；
     - **单 tick 威胁观测去重**：消除 `timed_input` 回退 `decide` 时同帧重复执行 `Threats::observe`。
4. **弹道追踪（`trajectory.rs`）包围圆粗筛与变换缓存**
   - 目标：[trajectory.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_ai/src/trajectory.rs#L263-L360)
   - 方案：在 `FireControl` 中为每辆目标坦克预计算姿势变换及扫掠保守外接圆，先做平方距离粗筛再调用 `hit_fraction`，避免 36 条弹道 × 上千子步反复做全车三角变换。

---

### Stage 2：`tank_core` 核心热路径、快照零分配与 Clone 加速（目标多车核心 2×–5×，Clone < 0.8 µs）

1. **坦克移动探针与姿态变换缓存 + 碰撞粗筛（逐位等价）**
   - 目标：[tank.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_core/src/tank.rs#L215-L685)、[bullet.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_core/src/bullet.rs#L168-L248)、[death_ray.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_core/src/special/death_ray.rs)、[mine.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_core/src/special/mine.rs)
   - 方案：
     - 在 `Tank` 中缓存与 `pose.angle_deg` 绑定的 `(sin, cos)` / `right` 向量，仅在角度修改时刷新，消除移动、探针检测、`contains`、`first_hit` 中的重复 `sin_cos()`；
     - 为所有点/线段对坦克 OBB 碰撞入口增加**严格保守外接圆粗筛**（半径 $\ge \max_i \|\text{probe}_i\| + \epsilon$），绝不改变任何边界判定，也绝不跳过任何 RNG 调用；
     - 在 `Battle` 维护存活排斥装备位掩码 `repulsor_mask: u16`（仅标记持有 `Shield`/`ElToro` 的存活车），`mask == 0` 时 `Bullet::advance` 的 7 子步零开销跳过排斥力遍历；
     - `DeathRay` 与 `Mine` 加入外接圆粗筛与栈数组 `[Point; 23]` 探针，消除热路径 `Vec<Point>` 堆分配；
     - **严禁破坏位级一致的代数变换**（如禁止把 `/ scale` 改 `* inv_scale`、禁止重排浮点加法顺序）。
2. **快照零分配复用与 `Battle::clone()` 瘦身**
   - 目标：[snapshot.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_core/src/snapshot.rs#L80-L170)、[battle.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_core/src/battle.rs#L117-L137)、[maze.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_core/src/maze.rs#L82-L87)、[crate_pickup.rs](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/crates/tank_core/src/crate_pickup.rs)
   - 方案：
     - 将 `TankSnapshot::collision_points` 从每次堆分配的 `Vec<Point>` 改为固定容量栈内联数组（最多 23 点，对外提供 `&[Point]` 切片兼容视图）；
     - 新增 `RenderSnapshot::capture_battle_into(&mut self, battle: &Battle)` 复用各 `Vec` 容量，现有 `capture_battle` 保持 API 兼容；
     - 复用 `Battle::step` 内部的 `hits` / `fragments` 临时缓冲，并将 `surviving_factions` 等小临时 `Vec` 改为栈上 `u32` 位掩码；
     - 将回合内只读的 `Maze` 通道表（`passages`）与 `CrateSystem` 可达表（`reachable`/`enabled`）改为 `Arc<[_]>`，配合 `SpatialWalls::build` 改为计数后一次性扁平填充，将 `Battle::clone()` 与 `restart_round()` 开销压至最低（同时服务 MCTS 前向推演与未来 GGRS 逐帧回滚存档）。
3. **补齐 Release 编译基线与跨 Crate 内联**
   - 目标：[Cargo.toml](file:///c:/Users/Administrator/Desktop/tank/tank-trouble-rust/Cargo.toml)
   - 方案：在算法与内存优化完成后，再补齐 `[profile.release]`（对比实测 `lto = "thin"` 与 `lto = "fat"` + `codegen-units = 1` 的编译/运行收益），并为跨 crate 高频短函数添加 `#[inline]`。保持不开启 `target-cpu=native` 与 FMA。

---

### Stage 3：跨平台数学确定性基座（`sin/cos/atan2` 收口与 `libm` 实测）

1. **收口全部 17 处超越函数调用**
   - 源码核查已定位全量调用点：
     - `tank_core`（13 处）：`math.rs`(2)、`tank.rs`(3)、`special.rs`(5)、`death_ray.rs`(2)、`crate_pickup.rs`(1)；
     - `tank_ai`（4 处）：`motion.rs`(2)、`opening.rs`(1)、`trajectory.rs`(1)。
   - 新增 `tank_core::det_math` 统一封装 `sin_cos`、`sin`、`cos`、`atan2`，保持 **`f64` 双精度**（保留 4399 原生手感，不改定点）。
2. **引入纯 Rust `libm` 并进行速度与对拍双实测**
   - 通过 feature（如 `deterministic-math`）接入纯 Rust `libm` 替代宿主 C libm，严禁乘加融合（FMA）；
   - 在本机实测两项关键指标后再拍板是否默认开启：
     1. 相比宿主 `std` 的 `tank_bench` 吞吐差异（尤其配合 Stage 1/2 缓存掉绝大部分三角调用后，实测残余开销）；
     2. 跑通 `node tools/parity/run_parity.mjs` 与 `duel_parity.mjs` 验证与 4399 原版手感零回归，随后生成跨平台统一的黄金哈希基线。

---

### Stage 4：后续阶段（明确不混入第一步，按需独立推进）

以下三项已有完整定位，但**不在本次第一步基础基座范围内**，待 Stage 0–3 稳固后再排期：
1. **`tank_arena` IPC 瘦身与多局并行**：
   - `PreparedTickObservation` 单次预序列化公共 JSON 字段 + 激光快照共线点压缩（不破坏内核 `drain(..70)`）+ 零分配动作解析（16 席 IPC 预计提速 ~12×，报文缩减 >90%）；
   - 新增多局并行批量推演模式（Rayon / `std::thread` 按种子完全隔离分片，在环境数 ≥ 16 或批量评测时启用，单局结果逐位不变）。
2. **`tank_debug_app` 120Hz 桌面渲染管线攻坚**（29.3 ms → < 3.8 ms）：
   - Arena 左右侧边栏与菜单按钮 `Pixmap` 脏缓存、`Vfx` 墙体网格与烟云预烘焙贴图、单调实体 ID 替代 $O(M^2)$ 插值、`pack_pixels` 无分支 `u32` 向量化。
3. **低优先级/暂缓项**：
   - `SpatialWalls::first_entry` 网格 DDA 步进（视 Stage 1–2 后的 `rdtsc` 剖面占比决定是否做）；
   - SoA + SIMD 多环境向量化（当前核心已达 2–5 µs/tick，为时过早）；
   - 玩法层 3 处规则细节（破片友伤、蛮牛友伤、地雷协议可见口径）——单独列为玩法/协议修正议题，不与性能优化混同提交。

---

## 四、每阶段硬性验收门禁

每次优化提交均须通过全部检验：
1. `cargo test --workspace`（含新增的 FNV-1a 位级黄金哈希测试）全绿；
2. `cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo fmt --all -- --check` 零警告；
3. `node tools/parity/run_parity.mjs`、`node tools/parity/duel_parity.mjs` 与已有 `.ttrep` 回放终局哈希无回归；
4. `tank_bench` 输出优化前后实测对比表（吞吐 `ticks/s`、每 tick 耗时、分配次数/字节数）写入提交记录。

---

## 五、执行前请你确认的 3 个问题

1. **分支与推进范围**：建议从 `dev-arena` 新建 `perf/foundation` 分支，**第一步先严格落地 Stage 0 → Stage 2**（基准+黄金哈希护栏 → AI 算法优化 → 核心缓存与零分配 + Release Profile），每完成一个 Stage 提交并回报前后实测对比表，可以吗？
2. **Stage 3（`libm` 跨平台 `sin/cos` 确定性）的时机**：是在 Stage 2 之后紧接着做（通过 feature 对比实测后再决定是否设为默认），还是等你准备启动联机 / Android / WASM 前再单独开启？
3. **Stage 4 衔接顺序**：基础基座（Stage 0–2/3）收官后，下一优先级你更倾向先做 **`tank_arena` 外部 Bot IPC 瘦身 + 多局并行**（服务 Bot 自我迭代），还是 **`tank_debug_app` 120Hz 渲染提速**（服务 16 车观战体验）？
