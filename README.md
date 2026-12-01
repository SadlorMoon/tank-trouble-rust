# 坦克动荡（4399 v4.0 原版复刻 & Rust 重写学习库）

本目录是从原反编译工程整理出的**纯净核心逻辑学习版本**，仅保留用于学习研究与 Rust 重写对照的纯文本 ActionScript 源码与本说明文档。

---

## 一、约定要实现的目标与原则

### 1. 核心目标（长期愿景）
- **4399 原生手感**：精准复刻 4399 版《坦克动荡》（Flash v4.0）的核心物理与战斗体验，包括迷宫网格、坦克 5 子步移动与贴墙顺滑纠偏、普通弹 7 子步试探反弹、25 Hz 固定逻辑帧率与 3 秒余震判分。
- **Rust 高性能无头内核**：直接基于 Rust 实现**逻辑与渲染完全解耦**的无头核心引擎（Headless Core），既可驱动本地/跨平台客户端，也可用于服务端权威校验或高性能 AI/强化学习环境推演。
- **客户端自定义与竞技公平**：允许客户端自定义皮肤、画风与界面显示，但渲染表现**绝不影响碰撞体积、帧步进、判定规则与竞技公平**。
- **跨平台与全开源**：计划面向 Windows、Android 与网页端（如 WebAssembly）发布并保持全开源。
- **人机信息一致与玩法扩展**：
  - 人机（AI）仅获取与真人玩家等价的可见状态信息，禁止作弊读取额外隐藏状态；
  - 逐步完善匹配与天梯体系，并在打牢原版核心后，平滑扩展**团队赛、多命模式、更多创意道具/武器**。

### 2. 渐进式实施路线（从最基础开始）
1. **第一阶段（基础物理与最小闭环）**：在 Rust 无头内核中实现 25 Hz 固定步长、`SCALE` 与迷宫生成/墙体几何、单辆及多辆坦克移动旋转、21 点碰撞与贴墙纠偏、普通子弹发射/7 子步反弹/击毁与 3 秒余震判分。
2. **第二阶段（道具箱与 7 种经典武器）**：实现道具箱刷新与拾取规则，逐个移植 `laser`、`frag`、`gatling`、`homing`、`rc_missile`、`death_ray`、`mine`（以及可选的 `el_toro` / `shield`）。
3. **第三阶段（Laika AI 与对照验证）**：移植或对照 `05_ai_laika.as`，建立确定性回放与对拍测试，确保手感与机制一致；注意区别于官网 HTML5 版本（如 `L-Shy-P/TankTrouble-Local`）及外部自建训练环境（如强化学习项目 `Hybrid`），优先保证 4399 Flash 手感准确。
4. **第四阶段（表现层、跨平台与联机/扩展模式）**：接入独立前端渲染、音效与输入，逐步拓展联机同步、天梯、团队赛与多命/新武器玩法。

### 3. 多 Agent 协作分工策略
当同时调度性能强弱不同的多个 Agent 协同开发时，建议按“**核心对齐强模型、边界明确拆模块**”分工：
- **主力强模型（架构师 / 审核者）**：负责 Rust 无头核心数据结构、坐标与缩放数学、坦克物理与贴墙纠偏、子弹反弹算法、接口契约定义及代码审查合并。
- **中等模型（模块实现者）**：按照已定接口并行实现独立武器（7 种武器彼此高度解耦，最适合拆分）、迷宫生成与 8 方向最短路径表 `calcDistances`、道具箱逻辑。
- **轻量模型（搬运与测试辅助）**：负责常量表提取对比、单元测试用例编写、文档维护与格式检查。

---

## 二、SWF 原版隐藏几何与基准参数（已补全）

源码（如 `setWeapon` 与碰撞计算）依赖原 SWF 矢量图元自带的局部 `_width` / `_height`（这些尺寸原本不在 `.as` 文本内，现已从原版 `GameTank.swf` 与 `Crate.swf` 提取如下）：

### 1. 舞台与全局基准
- **原片 Flash 规格**：SWF 版本 `8`，帧率 **`25.0 fps`**（40 ms/tick），原始舞台矩形 `<displayRect>` **`712 × 490 px`**。
- **逻辑舞台常量**（见 `02_main_loop_and_maze.as` L2297-L2299）：
  - `MOVIEWIDTH = 692`、`MOVIEHEIGHT = 480`、`HEIGHTTOBOTTOM = 80`（有效迷宫绘图区域高 `400`）。
  - 格子缩放系数：`SCALE = Math.min((MOVIEHEIGHT - HEIGHTTOBOTTOM) / (HEIGHT + 0.125), MOVIEWIDTH / (WIDTH + 0.125))`。
  - 迷宫墙体：`drawMaze` 线宽 `Math.floor(SCALE / 16)`，方形线帽（`square`）。

### 2. 坦克缩放与局部碰撞几何（`GameTank.swf`）
- **全局缩放**：`deployTank` 将坦克整车设为 `_xscale = _yscale = 0.55 * scale`（即局部坐标乘以 `0.55 * scale / 100` 才是舞台像素尺寸）。
- **底盘 `base`（`DefineSprite 4`）局部包围盒**：`X: [-30.5, 30.5]`，`Y: [-40.5, 40.5]` $\rightarrow$ 局部 **`base._width = 61.0`**，**`base._height = 81.0`**。
- **炮塔 `turret`（`DefineSprite 68`）各武器帧局部包围盒**（对应 `02_main_loop_and_maze.as` 的 `setWeapon`）：

| 武器名 | `turret` 帧号 | 局部 X 范围 | 局部 Y 范围 | `turret._width` | `turret._height` |
| --- | :---: | :---: | :---: | :---: | :---: |
| `bullet` (默认炮弹) | 1 | `[-22.5, 22.5]` | `[-55.0, 22.5]` | **45.0** | **77.5** |
| `laser` (激光) | 5 | `[-23.9, 24.0]` | `[-65.0, 22.5]` | **47.9** | **87.5** |
| `frag` (破片弹) | 7 | `[-22.5, 22.5]` | `[-57.5, 22.5]` | **45.0** | **80.0** |
| `gatling` (加特林) | 13 | `[-22.5, 22.5]` | `[-57.45, 32.5]` | **45.0** | **89.95** |
| `homing` (追踪导弹) | 17 | `[-22.5, 22.5]` | `[-65.55, 22.5]` | **45.0** | **88.05** |
| `deathRay` (死光) | 20 | `[-22.5, 22.5]` | `[-55.25, 22.5]` | **45.0** | **77.75** |
| `elToro` (蛮牛装备) | 33 | `[-35.8, 35.8]` | `[-51.95, 22.5]` | **71.6** | **74.45** |
| `mine` (地雷) | 35 | `[-28.65, 28.65]` | `[-27.7, 22.5]` | **57.3** | **50.2** |
| `remote` (遥控导弹) | 37 | `[-22.5, 22.5]` | `[-65.55, 33.45]` | **45.0** | **99.0** |

### 3. 道具箱与弹药图元尺寸（`Crate.swf` / 主 SWF）
- **道具箱 `crate`**（`Crate.swf`）：局部 `[-10.0, 10.0] × [-10.0, 10.0]`（`20 × 20`）；`spawnCrate` 落地目标缩放 `targetScale = scale * 1.5`（落地全局边长 `0.3 * scale`）。`04_crate_pickup.as` 直接用局部 4 角点 `(±10, ±10)` 对坦克 AABB 做 `hitTest(..., false)`。
- **弹药图元**：
  - `bullet` / `fragbomb`：碰撞墙体时以中心质点 `{x:0, y:0}` 做 `hitTest(..., true)`，发射点位于炮口偏移 `SCALE * 4.5 / 16`。
  - 其他飞行物局部包围盒参考：`fragbombfragment` `2.85 × 2.50`、`gatlingBullet` `2.50 × 2.50`、`homingbullet` / `rCMissile` `7.70 × 10.50`、`mine` `61.50 × 53.30`（触发判定见 `mine.as` 距离逻辑）。

---

## 三、本目录源码完整度说明

### 1. 已完整保留的核心内容（玩法逻辑 100%）
- **规则与配置**：默认 7 种启用的武器池、同屏子弹上限 `5`、箱子上限 `3`、4 种本地对战模式初始化。
- **物理与碰撞**：坦克移动/转向、5 子步试探与 21+ 局部点碰撞采样、贴墙纠偏、普通弹 7 子步试探反弹（`BULLETDEADLY = 0`，出膛可自杀）。
- **主循环与地图**：随机迷宫与拆墙死胡同、8 方向最短路矩阵 `distancesForMaze`、箱子刷出倒计时、死亡裂片、3 秒余震（75 帧）后冻结 50 帧判分。
- **全部武器/装备与 AI**：7 种正式武器 + 3 种源码装备/半成品（蛮牛、护盾、电弧）+ 1,487 行 Laika AI 原版决策。

### 2. 已主动剔除的内容（非完整可编译工程）
为去除版权素材及无关杂项，以下 4 类内容未保留在本学习目录中，用 Rust 重写时需自行补齐引擎等价层：
1. **原版美术/矢量/音频/字体资产**：`.swf` 原件、`ffdec` 工具、图形/贴图、30 个音效、`eurostile` 字体与 UI 动效资源（关键碰撞尺寸已提取并记录于上文第二节）。
2. **外围 UI 与平台外壳**：4399 平台壳（`platform` 等）、选人/计分板/商店/聊天 UI、外部统计上报（`pixvi.net`）及 JS 钩子。
3. **废弃联机层与草稿**：失效的 `XMLSocket` 联机大厅帧（`frame_57`/`frame_58`）、官网网页及 `fluid` 流体实验代码。
4. **Flash AVM1 运行时 API**：`_root` 挂载树、`MovieClip.hitTest(x, y, true/false)`、`localToGlobal`、`Key.isDown` 及 `Math.random()` / `random(n)`，Rust 端需实现对应几何求交、坐标变换与输入/随机数接口。

> 阅读提示：核心 `.as` 文件保留原始行号（未做删行重排），对照 [02_main_loop_and_maze.as](core_4399/02_main_loop_and_maze.as) 时，其中残留的联网统计（`serverInfoQueue`、`outgoingLc`、`uploadGameStatistics`）、成就（`unlockAchievement`）及右下角 `laika` 动画可直接忽略。

---

## 四、目录结构与推荐阅读顺序

1. **基础配置与模式入口**（`core_4399/01_init_defaults_and_modes/`）
   - `settings_defaults.as`：默认武器列表、基础上限常量及 `squaredDistanceToLine`。
   - `mode_1p_vs_ai.as` / `mode_2p_local.as` / `mode_3p_local.as` / `mode_2p_plus_ai.as`：本地模式人数与键位。
2. **第一优先：坦克物理与贴墙手感**（`core_4399/03_tank_physics_and_controls.as`）
   - 移动速度（前 `4`、后 `2.5`、转 `10°/帧`）、`STEPS = 5` 子步试探与 `attemptToClearLeftAndRight` / `attemptToClearFrontAndBack` 纠偏。
3. **第二优先：普通子弹与墙体反弹**（`core_4399/06_weapons_and_equipment/bullet.as`）
   - 速度 `4.5`、寿命 `250` 帧、`BULLETHITCHECKINTERVALS = 7` 子步试探与反弹逻辑。
4. **主循环、迷宫生成与结算**（`core_4399/02_main_loop_and_maze.as`）
   - `createMaze` / `calcReachable` / `findDeadEnds` / `calcDistances` / `setWeapon` / `deployTank` / `destroyTank` / `assignPoints` / `_root.onEnterFrame`。
5. **道具箱与全武器/装备**（`core_4399/04_crate_pickup.as` & `core_4399/06_weapons_and_equipment/`）
   - 仅手持 `"bullet"` 时可拾取新箱子；7 种正式武器（`laser` / `laser_aimer`、`frag_bomb` / `frag_fragment`、`gatling_controller` / `gatling_bullet`、`homing_missile`、`rc_missile`、`death_ray`、`mine`）+ 3 种额外源码（`eq_el_toro.as`、`eq_shield.as`、`wp_electric_wip.as`）。
6. **Laika AI 大脑**（`core_4399/05_ai_laika.as`）
   - 1,487 行原生 AI 逻辑（`dodgeTrajectories`、`checkBulletPath`、`tryToRetaliate`、`setInputToDoActions`）。
7. **官网 classic v4.03 修复对照**（`ref_classic_v403_diff/`）
   - `tank_physics_v403.as`（新增 `destroy()` 清理监听）与 `rc_missile_v403.as`（修复遥控导弹鼠标全局坐标转换）。
