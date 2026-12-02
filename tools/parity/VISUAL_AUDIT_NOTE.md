# 原版 Flash 实况与 Rust 无头渲染差距清单

逐张查看了传入的 5 张 Flash PNG 和实际生成的 Rust 光栅图。并排图左侧是实况截图的舞台裁切，右侧是 998 × 692 的 Rust 帧。第一张原图缺少下半屏，只裁取可见的战场。Rust 侧使用固定的 7 × 4 迷宫和输入序列，从 `Battle` 逐 tick 推进并调用桌面程序本身的 `Frame::draw`。使用仓库本机贴图、正常字体查找和快照插值终点。两侧局面、棋盘格数、比分、事件发生后经过的帧数均可不同，以下结论来自可见形态、渲染路径和源码交叉核对。

| 输入截图 | Rust 并排图 | 实际取帧 |
| --- | --- | --- |
| `flash_duel_2.png` | [01 激光瞄准线](../../crates/tank_parity/target/visual_parity/01-aimer-compare.png) | 红黑各装备激光，读取第一次瞄准采样。另存[同一快照再绘一帧](../../crates/tank_parity/target/visual_parity/01-aimer-next-draw.png)检查虚线变化。 |
| `ref_flash/frame_1.png` | [02 击毁与底栏](../../crates/tank_parity/target/visual_parity/02-destruction-compare.png) | 红车击毁黑车后第 7 tick，并另存[结算变分帧](../../crates/tank_parity/target/visual_parity/02-destruction-score.png)。 |
| `ref_flash/frame_3.png` | [03 护盾与蛮牛](../../crates/tank_parity/target/visual_parity/03-shield-toro-compare.png) | 护盾展开第 22 tick，黑车装备蛮牛待发。另存[满尺寸护盾](../../crates/tank_parity/target/visual_parity/03-shield-toro-full.png)。 |
| `ref_flash/frame_4.png` | [04 护盾高亮与箱子](../../crates/tank_parity/target/visual_parity/04-shield-hit-compare.png) | 截取已展开护盾的首次子弹拦截，以及一只已落地的灰箱。原图的护盾高亮触发事件无法从单帧判断。 |
| `ref_flash/frame_5.png` | [05 护盾内破片](../../crates/tank_parity/target/visual_parity/05-shield-frag-compare.png) | 红车在护盾半径内引爆破片弹，保存[引爆帧](../../crates/tank_parity/target/visual_parity/05-shield-frag-burst.png)与之后第 1 tick。 |

## 逐项差距

| 项目 | 两侧观察与建议 | 源码定位 |
| --- | --- | --- |
| 底栏头像、布局与跳分烟 | Flash 左侧是大号侧视红坦，右侧是压住战场下沿的黑坦和 Laika 立绘。分数贴着两边图标内侧，`Laika` 在图标下方，静音和菜单各居一角。Flash 图 2 的簇状灰烟覆盖红车得分区。Rust 两侧都缩用了俯视炮塔和底盘，分数字号较醒目但和名字排在同一基线，右侧 `Laika AI` 几乎顶到数字。结算帧的 0 → 1 已实际渲染，可见的是数字与状态行直接刷新。若继续做观战样式，优先补独立底栏图标和 Laika 锚点、分数前后差触发的烟云，以及控制入口的布局。 | [HUD 布局与字形](../../crates/tank_debug_app/src/render/hud.rs#L202)、[HUD 缓存](../../crates/tank_debug_app/src/render/hud.rs#L68)、[素材加载](../../crates/tank_debug_app/src/assets.rs#L165)、[Laika 素材查找](../../crates/tank_debug_app/src/assets.rs#L323) |
| 护盾的基础颜色与车心白波 | 图 3 中同等屏幕直径下，Flash 的车心周围红色更足，白边较宽并软化到外围。图 4、5 显示大面积半透明红盘盖过深灰墙和地板，车心还有较亮的白晕。Rust 内部大多是浅灰粉，色量集中在外环，白波是更窄的同心环。代码把基础环、白波、偏心命中层分开，但基础环的中心 alpha 仅 12，亮色主要集中在半径 0.9 到 0.99 处。建议按展开、满盾和收缩分别采样中心至外缘的色阶曲线，还原宽白晕、红盘覆盖和有向命中波。 | [Rust 渐变与命中层](../../crates/tank_debug_app/src/render/vfx.rs#L889)、[Rust 绘制顺序](../../crates/tank_debug_app/src/render.rs#L489)、[AS1 护盾 渐变色阶 与波纹](../../core_4399/06_weapons_and_equipment/eq_shield.as#L31) |
| 蛮牛双角、待机高光与车顶名字 | 图 3 的黑车双角为白色，外缘有清晰黑边，尖端向前弯，上方显示带阴影的 `Laika`。Rust 贴图已有白色弯角，外缘偏软，角尖带额外灰白光团。代码在 `Ready` 也画两团渐变，战场坦克层没有车名。建议把待机角尖光量与冲锋阶段分别核对，补双角轮廓覆盖和短时车名显示。图 3 只验证了待机角，冲锋轨迹和喷气还需单独同步取帧。 | [蛮牛贴图选帧](../../crates/tank_debug_app/src/assets.rs#L276)、[角尖强度](../../crates/tank_debug_app/src/render/vfx.rs#L966)、[冲锋轨迹](../../crates/tank_debug_app/src/render/vfx.rs#L995)、[坦克层](../../crates/tank_debug_app/src/render.rs#L491) |
| 破片爆炸、星散颗粒与层级 | 图 5 可见散开的低透明红点和少量黑点，护盾中心仍能看出亮白圈。Rust 在红盾内引爆时，可见的是集中在引爆点的黑色尖片、深灰圆烟和黄白中心闪光。用同队红车发射仍是黑色尖片，符合贴图分支直接取共用 `fragment.png` 的代码。Flash 红点究竟来自护盾命中层还是单独粒子，在这一张图里无法判定。建议把护盾粒子与有伤害的物理破片分开取样，额外核对碎屑尺寸、队色、后续扩散和前后叠放。 | [弹体贴图映射](../../crates/tank_debug_app/src/assets.rs#L284)、[贴图优先与矢量回退](../../crates/tank_debug_app/src/render.rs#L533)、[爆点识别与闪光](../../crates/tank_debug_app/src/render/vfx.rs#L375)、[AS1 破片与烟雾](../../core_4399/06_weapons_and_equipment/frag_bomb.as#L25) |
| 击毁后的灰黑烟与残骸 | 图 2 战场内是细小、浅灰、已经散开的烟团和细碎深色痕迹。Rust 第 7 tick 帧是数个深色硬边圆盘叠出浓烟核，四周有明显的黑边多边形残骸与烟尾。两侧格宽和烟龄不同，单图不能据此推定扩散速度错误。代码确认 Rust 的烟为平填圆、残骸有独立转速、触墙减速和淡出。建议按每格尺寸对比同事件后 0、7、15、30 tick，重点核对烟核密度、外沿、残骸轮廓和停留时间。 | [残骸状态与碰墙](../../crates/tank_debug_app/src/render/vfx.rs#L113)、[击毁触发](../../crates/tank_debug_app/src/render/vfx.rs#L311)、[烟与残骸绘制](../../crates/tank_debug_app/src/render/vfx.rs#L610)、[AS1 击毁](../../core_4399/02_main_loop_and_maze.as#L921) |
| 死光箱标记与落地 | 图 4、5 的灰箱上有深色折闪标记，图 4 周围还有叠加的灰色落地团。Rust 有灰色斜盒和落地烟，但示例中箱面没有该标记。绘制固定使用 `crate_pickup`，包中已能加载按武器查找的箱面，当前 `CrateSnapshot` 只有位置、角度、缩放和落地状态，武器在拾取时才抽取。若要显示真实奖品标记，需要确定画面标记的含义、归属和快照来源，才可接入已有箱面。 | [箱子绘制](../../crates/tank_debug_app/src/render.rs#L447)、[按武器查找箱面](../../crates/tank_debug_app/src/assets.rs#L299)、[箱落地 VFX](../../crates/tank_debug_app/src/render/vfx.rs#L330)、[箱状态与拾取](../../crates/tank_core/src/crate_pickup.rs#L13) |
| 激光虚线几何与闪烁时钟 | 图 1 Flash 红、黑虚线出现在墙间，黑线可见多处折返。Rust 两次绘制同一快照时亮段已实际变化，红黑线也有折角、粗黑影和圆端；Rust 黑线的长段在该局面更醒目。Rust 轨迹在第二次触墙截断，然后按固定步距从折线重建 dash，闪烁随绘制次数变。Flash 在 `onEnterFrame` 的逐步碰墙／探测循环中同步抽取亮段。建议固定同起点与墙后分开测几何和光栅，先检查折返预算与步进，再测按帧的连续亮段、阴影宽度和刷新节拍。原图坦克炮口外形与 Rust 激光贴图也有差别，截图中坦克当时处于哪个炮塔时间线帧仍待同步确认。 | [虚线随机源](../../crates/tank_debug_app/src/render/vfx.rs#L691)、[虚线再采样](../../crates/tank_debug_app/src/render/vfx.rs#L801)、[双层笔划](../../crates/tank_debug_app/src/render/vfx.rs#L874)、[Rust 轨迹](../../crates/tank_core/src/special.rs#L488)、[AS1 瞄准循环](../../core_4399/06_weapons_and_equipment/laser_aimer.as#L16) |
| 舞台、车体和抗锯齿 | 两侧都能看到浅灰地板、深灰方头墙、细黑外边和圆炮塔。图 3、4 的 Flash 舞台还有可见白边，Rust 7 × 4 夹具的边框几乎贴着输出边缘。图 3 蛮牛与图 1 斜置车体在 Rust 可见点状边缘，贴图路径使用双线性采样。先用等格数和等外框宽度确认舞台边距，再核对角度、贴图有效像素密度和轮廓滤波。浏览器上的版本切换区和滚动条在舞台之外。 | [舞台尺寸与原点](../../crates/tank_debug_app/src/render.rs#L101)、[墙面光栅](../../crates/tank_debug_app/src/render.rs#L401)、[贴图采样](../../crates/tank_debug_app/src/render.rs#L253)、[矢量车体回退](../../crates/tank_debug_app/src/render/tank.rs#L36) |

### 可从源码定位、尚缺对应实况帧的项目

- 素材包会载入炮塔后坐、加特林旋转、导弹发射后空管和死光发射序列。当前战场循环为每车选静态武器贴图，`turret_variant` 没有接入该循环。地雷路径按待机／武装选择两种贴图，`mine_blink` 的原版帧切换也未接入。可用逐帧截图验证帧号、回退行为和播放长度。见 [炮塔变体加载](../../crates/tank_debug_app/src/assets.rs#L183)、[变体接口](../../crates/tank_debug_app/src/assets.rs#L310)、[画坦克](../../crates/tank_debug_app/src/render.rs#L491)、[画地雷](../../crates/tank_debug_app/src/render.rs#L318)。
- 死光蓄力和主束、遥控电波、地雷警示都有独立 Rust 绘制逻辑。上传图片只展示疑似死光图标的箱面，未覆盖这些攻击本体。应使用蓄力、发射、持续、收束的完整帧段核对叠放和透明度。见 [死光](../../crates/tank_debug_app/src/render/vfx.rs#L1027)、[遥控波纹](../../crates/tank_debug_app/src/render/vfx.rs#L1096)、[地雷警示](../../crates/tank_debug_app/src/render/vfx.rs#L1127)。
- 额外运行现有调试器测试时，`aimer_flickers_from_the_muzzle_and_fired_laser_keeps_the_turret_and_shadow_colors` 在设置激光后立即索引尚未生成的 `aimers()[0]`，原 bin 单测可独立复现。示例先推进 1 tick 获得瞄准几何，再连续绘制相同快照验证闪烁。见 [失败用例](../../crates/tank_debug_app/src/render/vfx.rs#L1208)、[示例](../../crates/tank_debug_app/examples/visual_parity.rs)。

## 对拍复跑

初次审计时，改动前为 **0 PASS / 22 DIFF / 0 ERROR**，改动后为 **8 PASS / 14 DIFF / 0 ERROR**。第 1–7、10 个场景的墙段全部配对，位置和角度误差显示为 0。参考侧只合并端点完全相同的重复绘制记录，之后逐端点逐轴执行 1px 一对一匹配。数值与物理容差沿用原值。

| 仍报 DIFF 的场景 | 报告中最早出现的分歧 |
| --- | --- |
| `bullet_straight_bounce`、`bullet_corner_bounce`、`bullet_muzzle_suicide` | 倒计时分别在 tick 151、9、5 分歧；直线反弹场景后续回合的 AS1/Rust 未匹配墙段为 46/37。 |
| `laser_aimer_and_beam` | tick 0 参考尚未采样，随后原版逐子步点列与 Rust 精简折线的长度不同；tick 4 又出现控制锁分歧。 |
| `frag_detonation`、`gatling_burst` | 分别在 tick 5、13 出现速度分歧。弥合无旋转 MovieClip 与飞行朝向的导出差后，破片弹原先 tick 1 的角度误报已消除。 |
| `homing_missile`、`mine_field` | tick 87、81 的倒计时分歧。 |
| `rc_missile`、`death_ray` | tick 1 遥控信号起点分歧；tick 16 死光路径点数分歧。 |
| `eltoro_charge`、`shield_intercept` | 蛮牛半径统一为逻辑单位，探针在 tick 0 仍不同。护盾首帧中心修正后，首差移至 tick 45 的拦截后半径，Rust 为 36.5714，AS1 为 39.1837。 |
| `crate_spawn_and_pickup`、`round_scoring_125_50` | tick 485 箱坐标分歧；tick 5 倒计时分歧，计分场景后续回合的 AS1/Rust 未匹配墙段为 52/11。 |

## 复现命令

从当前 worktree 根目录执行。对拍器优先使用 `AS1_SOURCE_DIR`，其次查找当前 checkout 和上级目录下完整的 `core_4399`。`AS1_SOURCE_DIR` 和 `PARITY_REPORT` 的相对路径以运行命令时的目录为准。默认报告写入 checkout 根目录的 `PARITY_DIFF_REPORT.md`，下面将它写入已忽略的 crate 目录。

```powershell
$auditTarget = Join-Path $PWD 'crates/tank_parity/target'
New-Item -ItemType Directory -Force -Path $auditTarget | Out-Null
$env:PARITY_REPORT = Join-Path $auditTarget 'PARITY_DIFF_REPORT.md'
cargo fmt --all -- --check
cargo clippy -p tank_parity -p tank_debug_app --all-targets -- -D warnings
cargo test -p tank_parity
node --test crates/tank_parity/wall_matching.test.mjs
node tools/parity/run_parity.mjs
```

省略 `-i` 会生成五个 Rust 主场景及四张补充帧。`--out` 和 `-i` 接受绝对路径或相对于当前目录的路径。省略 `--out` 时，图片写入当前 worktree 的 `crates/tank_parity/target/visual_parity/`。

```powershell
$visualOut = Join-Path $auditTarget 'visual_parity_test'
cargo run -p tank_debug_app --example visual_parity -- --out "$visualOut"
```

从已有归档复现并排图时，`-i` 指向归档并排 PNG，`--crop` 取左侧 Flash 舞台。以下归档路径适用于 `.worktrees` 里的 worktree。直接在主 checkout 运行时，使用 `local_assets/visual_parity_archive`。若手头存的是原始 Flash 截图，也可按表格顺序传入 `-i`，并按原图舞台边界提供 `--crop X,Y,W,H`。

```powershell
$refs = Resolve-Path '../../local_assets/visual_parity_archive'
cargo run -p tank_debug_app --example visual_parity -- `
  --out "$visualOut" `
  -i "$refs/01-aimer-compare.png" --crop 0,0,932,787 `
  -i "$refs/02-destruction-compare.png" --crop 0,0,997,692 `
  -i "$refs/03-shield-toro-compare.png" --crop 0,0,997,692 `
  -i "$refs/04-shield-hit-compare.png" --crop 0,0,997,692 `
  -i "$refs/05-shield-frag-compare.png" --crop 0,0,997,692
```

示例直接复用桌面渲染模块，以无头方式输出 PNG。验证完成后可删除 `visual_parity_test`。
