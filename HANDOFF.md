# Rust 坦克迷宫第二阶段交接

工作区包含无头规则库 `crates/tank_core` 和桌面调试器 `crates/tank_debug_app`。核心支持 1 到 3 辆坦克，调试器提供双人键盘输入。逻辑以 25 Hz 固定步长推进，调试器读取 `RenderSnapshot` 绘制。

## 坐标与基础规则

- 逻辑画布为 692 × 480。迷宫区域高 400，底部 HUD 高 80。每格大小 `SCALE = min(400 / (height + 0.125), 692 / (width + 0.125))`。迷宫左上角是局部坐标原点，X 向右、Y 向下，格中心是 `((x + 0.5) × SCALE, (y + 0.5) × SCALE)`。
- 随机迷宫按列生成 `(width + 1) × (height + 1)` 个 0 到 3 格点，以题定的两组条件决定南墙、西墙。四边封闭，默认保留死胡同。随机回合宽为 4 到 12，高为 4 到 10，从同一个至少有每车两格的连通区抽取互异出生点。
- 墙体完整线宽为 `2 × floor(SCALE / 16)`，线帽为方形。网格寻路使用 Dijkstra，正交边权重为 1，斜向权重为 √2，斜跨的四条内部边都需要开放。
- 底盘局部尺寸为 61 × 81，默认炮塔为 45 × 77.5。局部坐标乘 `0.55 × SCALE / 100` 后旋转和平移。坦克角度 0° 朝上，顺时针增加。默认探针数为 21，激光增加到 23。墙体移动判定使用探针，弹体命中使用底盘矩形和当前炮塔轮廓，箱子拾取使用旋转后坦克的世界 AABB。
- 每 tick 有 5 个移动子步，前进和倒车速度分别为 `4.0 × (SCALE / 50)` 和 `2.5 × (SCALE / 50)`，转向每 tick 10°。前后同时按取速度差，左右同时按抵消。触墙时执行两轮左右、前后贴墙纠偏。
- 普通弹在前方 `4.5 × SCALE / 16` 处生成，以 `4.5 × (SCALE / 50)` 行进 250 tick，每 tick 执行 7 次反弹试探。每车最多 5 发普通活弹。出膛后的折返可以立即击中发射者，直行时炮弹可以离开初始重叠的炮口。

## 本阶段接口

| 模块 | 接口和规则 |
| --- | --- |
| `battle` | `Battle::new` 用自定义首局，`new_random_round` 接受种子和可选固定网格尺寸。每 tick 按坦克 ID 提交输入，依次处理移动、箱子拾取、发射和冲锋。随后推进普通弹、激光、死光、其他弹体和地雷，同类按创建顺序推进。 |
| `weapon` | `WeaponKind` 包含普通弹及七种特殊武器。尺寸表、前向探针和自建轮廓集中在这个模块。调试器与命中判定共用炮塔轮廓。 |
| `crate_pickup` | 首箱延迟为 `350 + rand_int(200)` tick，之后每次加上 `2000 / reachable.len()`。最多 3 箱，出生点离每辆存活坦克的曼哈顿距离都大于 1，已有箱子占用的格子不会重复生成。箱子动画先从零放大，超过目标后回落，最终边长为 `0.3 × SCALE`。 |
| `Battle::set_enabled_specials` | 默认奖池包含七种正式武器。调用者可以选取其中的子集。拾取当 tick 从奖池均匀抽取，可拾取的车辆须存活、持普通弹且未装备蛮牛。奖池随回合重开保留。 |
| `snapshot` | 按 tick 提供比分、武器、活弹数、布雷配额、车辆控制状态、炮塔轮廓、世界几何和道具箱。弹药数据包含遥控导弹和信号波纹、死光蓄力和轨迹、地雷可见状态、激光路径和瞄准线。装备数据包含蛮牛阶段与轨迹、护盾轮廓与命中波纹。活弹数包含仍能伤人的特殊弹体。墙段用不可变切片共享，旧快照可独立保存和对比。 |

| 武器 | 状态与时序 |
| --- | --- |
| 激光 | 速度 70，推进 8 tick，每 tick 70 子步。从第 7 个子步开始可命中。命中时结束扩展，炮塔恢复普通弹。尾迹每 tick 回收 70 个点。待发时瞄准线总预算为 `200 × SCALE / 50`，最多一次反射并在第二次触墙处截断。 |
| 破片弹 | 主弹速度 4.5、寿命 250 tick、每 tick 7 子步。再次按下开火、主弹到期、命中或发射者死亡时爆出 40 枚破片并释放武器槽。破片分别抽样两个轴的速度，做轨迹命中，碰墙停止后淡出 20 tick。 |
| 加特林 | 按住开火 10 tick 完成预热，每 3 tick 射出一发，共 20 发，散射区间为 ±5.5°。弹速 5.5，寿命 125 tick，7 子步，前 2 tick 无伤害。松开即停止出弹，当前预热进度加 35 tick 后释放武器槽。 |
| 追踪导弹 | 弹速 4.5、寿命 250 tick、每 tick 5 步。前 50 tick 盲飞反弹，之后按八方向最短路选最近的存活坦克及下一个格中心，同格时直接瞄准目标坐标。发射者参与目标比较，同格距优先其他坦克。命中或到期释放武器槽。 |
| 遥控导弹 | 弹速上限 4.5、寿命 250 tick、每 tick 5 次反弹试探。左右每 tick 改变朝向 15°，沿朝向叠加 0.35 倍子步速度后限速。发射后锁车，端点命中即时生效，首帧即可自伤。再次按下开火、命中、到期或发射者阵亡时清理导弹和信号并释放武器槽。 |
| 死光 | 蓄力 15 tick，发射时以每段 `SCALE / 16` 生成穿越内墙的圆弧，最小半径 `650 × SCALE / 50`。每次选航向前方最近的坦克，越过目标后沿当前切线重新选目标。轨迹在随后 30 个活跃 tick 固定，沿用源码先检查上一帧线宽覆盖的前、左、后探针再重绘的次序。尾迹收缩 2 tick 后释放武器槽，发射者阵亡即中断。 |
| 地雷 | 每次拾取 3 枚，各次按下开火从车心向后抛出一枚。初速 5.5，每 tick 4 次反弹试探，各轴速度乘 0.75，绝对值均小于 0.15 时停稳。前 20 tick 禁止武装。以半径 `6.25 × SCALE / 50` 的 13 个点检测坦克底盘，进入时武装并显形，最后一辆离开时开始 6 tick 倒计时，随后生成 40 枚碰墙停止的破片。待机地雷逐帧隐身，已部署地雷在发射者阵亡后依然有效。 |

表中的飞行速度以 `SCALE = 50` 为基准。碰撞和武器状态使用同一个固定步长。道具箱位置、奖励、散射和破片使用对战的确定性随机源，相同种子和输入序列可重放。

当前回合结算沿用工作区既有时序。存活者从至少两车减至一车或零车时进入 125 tick 余震，之后结算一次并冻结 50 tick，再等待 5 tick 自动重开。单人回合从余震开始。冻结期间坦克、弹体和道具箱均暂停。重开清空本局实体，保留比分和奖池。

## 桌面调试器

`tiny-skia` 将逻辑画布渲染成最少 1384 × 960 的抗锯齿缓冲。较大的客户区按实际物理像素绘制，可直接达到 1730 × 1200 或更高。较小的客户区做双三次缩小，纵横比不一致时居中留边。Windows 窗口创建前启用 Per-Monitor V2 DPI 感知。HUD 用 `ttf-parser` 读取系统中文字体轮廓，由同一矢量管线绘制。Windows 优先使用微软雅黑，随后尝试黑体和宋体。

| 操作 | 快捷键 |
| --- | --- |
| 玩家 1 驾驶和开火 | WASD，空格或 Q |
| 玩家 2 驾驶和开火 | 方向键，M |
| 保留比分重开 | R |
| 显示或隐藏探针及隐身地雷标记 | F1 或 Tab |
| 关闭窗口 | Esc |

## 可选装备与遥控瞄准接口

七种正式武器均已实现并加入 `WeaponKind::IMPLEMENTED_SPECIALS`。蛮牛和护盾通过 `Battle::set_equipment(id, Some(EquipmentKind::…))` 装备，传 `None` 可卸下。装备和轨迹随回合重开清理。

| 装备 | 状态与时序 |
| --- | --- |
| `ElToro` | 装备后由主开火键触发。蓄力 10 tick 后沿车头以速度 8 强制冲锋 15 tick，触墙或累计 5 次角部反弹会结束装备。冲锋免疫自伤，前沿扫过的同侧敌车可被撞毁。冲锋后恢复原驾驶速度，轨迹淡出。 |
| `Shield` | 源码尺寸参数 70，满尺寸碰撞半径为 `35 × SCALE / 50`。生效后逐 tick 扩张，持续至消耗或阵亡。两次迎面拦截按命中次序消耗，耗尽即停止拦截，轮廓继续缩小直至消失。普通弹、飞行特殊弹体和推进中的激光头走共用拦截流程。固定轨迹死光按坦克探针结算。 |

`Battle::set_remote_aim(id, Some(point))` 接收迷宫局部逻辑坐标并覆盖该车的导弹键盘转向。传 `None` 恢复左右转向。客户端负责从窗口坐标换算，桌面调试器保留现有键盘操作。

## 本机无头验证

工具链为 `stable-x86_64-pc-windows-gnu`。若 PowerShell 找不到 Cargo，可将 `%USERPROFILE%\.rustup\toolchains\stable-x86_64-pc-windows-gnu\bin` 加入当前进程的 PATH。

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
cargo build -p tank_debug_app
```

无头测试覆盖五项状态机、反弹和命中顺序、冻结与回合重置。渲染测试直接检查内存帧缓冲的尺寸、墙线、装备矢量和彩色边缘覆盖率，并在 Windows 上检查 HUD 中文字形。

## 只读参考文件 SHA-256

以下相对路径位于 `C:\Users\Cue\Desktop\tank`。

| 路径 | SHA-256 |
| --- | --- |
| `README.md` | `4162557B723913BDFDE899EEC3422D9CF41F3576DAA596981BAA22291C5F2A24` |
| `core_4399/01_init_defaults_and_modes/settings_defaults.as` | `51BDA19811EE09293C7434C86AB6E62F080D73807E52562A651426E09C7E19F9` |
| `core_4399/02_main_loop_and_maze.as` | `08885791C468428DC0A64866243BC3459F992AA37C273C02FE7D699CD9CAF6AF` |
| `core_4399/03_tank_physics_and_controls.as` | `49305D000D6340DE1FC237B02AAA2871DCDADF6FF4C2E527072626B90203DDD9` |
| `core_4399/04_crate_pickup.as` | `E224BC9BF2ADCD3E23CAC1599F76C5BA76BDC6D474B9145F1422A980B9928C66` |
| `core_4399/06_weapons_and_equipment/bullet.as` | `236A0BB85D3E628743B5C741615C77D3B58D027A4A7CE19F0689FD31706B6BCE` |
| `core_4399/06_weapons_and_equipment/laser.as` | `BD5180E651B52C8122F6923B14030B075E969A2A375DB964CA784AB788BE1452` |
| `core_4399/06_weapons_and_equipment/laser_aimer.as` | `87BEB4C278F88A42AC1A4A7760BE8B7AD5B264D614F26F6CE933A29773F5D762` |
| `core_4399/06_weapons_and_equipment/frag_bomb.as` | `9B91659980C1898828B0A1A9CE725099BEF6DE3FE8ED2C131973B3DE81A51F83` |
| `core_4399/06_weapons_and_equipment/frag_fragment.as` | `9A95CBE8C994E444FA6C5E9FE87505B2EA8DEA54093AA5700BF8EFE6261C7560` |
| `core_4399/06_weapons_and_equipment/gatling_controller.as` | `8073F31CE20E0291EDA801083DE5B5CB3032BE7627625F0923EB290CFBB6DB33` |
| `core_4399/06_weapons_and_equipment/gatling_bullet.as` | `816E7C356F00E079480B58EB7CC3227B77B00DDC2EC55F631CEE61A24B9B8B27` |
| `core_4399/06_weapons_and_equipment/homing_missile.as` | `5AA70197D572666195A3AA758832CFBF20705AE4DD0892B2941F5B2A88673994` |
| `core_4399/06_weapons_and_equipment/rc_missile.as` | `825B4A4EF0D57C531C645C6A0214CFFE576BC7BC5B1D02CB61D99C6F468D680C` |
| `ref_classic_v403_diff/rc_missile_v403.as` | `E1EEEC60D0BEBF0AFC6CE363EE7D3135ABAD7EEA2005366551566FBBA517421D` |
| `core_4399/06_weapons_and_equipment/death_ray.as` | `B6CC0720CAED15FA520855A09A6F008F0C2D29A3619E64EA4C2D41D2018B8027` |
| `core_4399/06_weapons_and_equipment/mine.as` | `5E80E61D4257826CEF18E09979E02DE4831C6F32F6BF62781396B40D455BC3EB` |
| `core_4399/06_weapons_and_equipment/eq_el_toro.as` | `762C54AC943C5EC15A2B5B88949DD7BA7FA3F34FE11F8AAC41BFC2FAEAE5A491` |
| `core_4399/06_weapons_and_equipment/eq_shield.as` | `E01E5C6A69D83BC6A4AF69F16F4EFD65720665917AE5578582447018F5203961` |
