# 桌面调试器皮肤包

皮肤包是一组透明底 PNG 和根目录下的 `manifest.json`。设计师可以复制 `local_assets/skins/4399_original`，保留语义文件名，替换整套图片。改变画布尺寸、裁剪范围或导出倍率时，按下文更新清单里的锚点和像素密度。

## 导出原版基准包

从仓库根目录执行。脚本使用 Node.js、JDK 17 或更新版本，以及 FFDec 26.5.0 的库文件。第二种写法适用于源目录或 FFDec 安装位置不同的情况。

```powershell
node tools/export_skin_pack.mjs
node tools/export_skin_pack.mjs 'C:\path\to\tank' 'C:\path\to\ffdec\ffdec.jar'
```

默认源目录为 `C:\Users\Cue\Desktop\桂\tank`。脚本只读访问 `swf/TankTroublev40.swf` 和 `swf/Assets/{GameTank,Crate,Laika}.swf`，在临时目录运行 FFDec 的栅格化接口。导出不执行 ActionScript。清单记录源 SWF 的 SHA-256、符号 ID、帧号、背景实例矩阵、PNG 尺寸和锚点。相同输入重复导出时，内容相同的文件保留原修改时间。生成的 99 张 PNG 和清单位于已被 Git 忽略的 `local_assets/skins/4399_original/`。

## 安装与回退

调试器启动时依次选择下列位置中第一个可用的皮肤包。

1. 环境变量 `TANK_SKIN_DIR` 指向的目录。
2. 当前工作目录下的 `assets/skins/custom`，然后是可执行文件目录下的同名路径。
3. 当前工作目录及可执行文件目录向上查找的 `local_assets/skins/4399_original`。
4. 相同搜索位置的旧版 `local_assets/{gametank_sprites,crate_sprites,main_sprites}`，以及链接工作树的主检出目录里的旧资源。

自定义包示例，以下命令将基准包复制到任意可写的设计目录，并让从当前 PowerShell 启动的调试器选择它。

```powershell
Copy-Item -Recurse local_assets/skins/4399_original 'C:\path\to\my_skin'
$env:TANK_SKIN_DIR = 'C:\path\to\my_skin'
```

应用重启时重新读包。目录缺失、清单失效，或目录中没有可用资源时会继续搜索。选中目录后，清单缺项、文件损坏或整张透明的单图都会让相应资源回退到调试器的矢量绘制。坦克按底盘和当前炮塔成对绘制，缺任一件时整车走矢量。这样的回退也支持先替换一部分美术，再逐步补齐整包。

## 文件布局

| 路径 | 画法和用途 |
| --- | --- |
| `tank/hull_{base,overlay}.png` | 底盘可染色底层和原色叠层。 |
| `tank/turrets/<weapon>_{base,overlay}.png` | 普通弹、激光、破片弹、加特林、追踪导弹、死光、地雷、El Toro 和遥控导弹的主炮塔。文件名使用 `bullet`、`laser`、`frag`、`gatling`、`homing`、`death_ray`、`mine`、`el_toro`、`remote`。 |
| `tank/turrets/<variant>_{base,overlay}.png` | 额外的原版炮塔帧，包括后坐、转管、死光发射和导弹离架。具体帧号见清单的 `turret_frames`。第 40 和 43 帧以独立 PNG 保存。 |
| `crates/crate.png` | 从原版箱体形状单独导出的通用道具箱。 |
| `crates/<weapon>.png` | 带原版图标的专用道具箱，使用下表第 1–8 帧的名字。 |
| `projectiles/{bullet,frag,fragment,gatling}.png` | 普通弹、破片炸弹、碎片和加特林弹，保留原色。 |
| `projectiles/{homing,remote}_{base,overlay}.png` | 使用炮塔队伍色的两种导弹。 |
| `projectiles/{mine_idle,mine_armed,mine_armed_off}_{base,overlay}.png` | 初始地雷、已激活亮相和已激活暗相，使用炮塔队伍色。 |
| `laika/{idle,scoff,growl,blink}.png` | Laika 原版全身表情。保持符号自身的朝向与注册点。Flash 在游戏中使用 `_xscale = -40`、`_yscale = 40` 进行镜像与缩放。 |
| `effects/{scope_circle,scope_circle_active,scope_cross}.png` | 原版瞄准镜素材。另附 `projectiles/electric.png` 和两张无标签的箱内图形。 |

激光光束、死光轨迹、护盾和遥控信号在原版中由 ActionScript 绘制。调试器继续通过既有矢量效果入口绘制这些内容。

### 队伍色图层

`*_base.png` 的 **Alpha** 定义染色覆盖率，底层 RGB 可以使用任意颜色。调试器等效于 Flash `Color.setRGB`，将命名为 `background` 的实例的 RGB 通道乘数置零，再加入队伍 RGB，保留 Alpha。叠层由 `*_overlay.png` 提供，使用普通 Alpha 合成。把需要保持原色的白线、黑描边、阴影、标记和高光画在叠层。若要将整件美术固定为成品色，把完整图画在叠层，并提供一张透明的底层 PNG。少数需要在染色层下方画原色图案的资源可以增加 `*_underlay.png`，同时在清单列出它。三层可以独立裁剪，载入后按各自的原点叠合。

旧包从展平的白底 PNG 估算可染色白色的比例。位于底色区域的白色叠层在展平后与底色难以区分，灰色细节与半透明边缘也受估算影响。基准包直接依照 SWF 深度拆分实例。导出时以三种玩家色和两种 Laika 色将各层重合成，并和 FFDec 在完整时间轴上施加同一颜色变换后的预乘 RGBA 像素逐通道对照，允许最多 2 级取整差。无标签的炮塔第 40 帧保留原始展平效果。原生第 43 帧没有 `background` 实例。

### 清单与锚点

```json
{
  "version": 1,
  "pixels_per_unit": 4,
  "sprites": {
    "tank/hull_base.png": { "anchor": [120, 160] },
    "tank/hull_overlay.png": { "anchor": [122, 162] },
    "projectiles/bullet.png": { "anchor": [20, 20], "pixels_per_unit": 8 },
    "projectiles/fragment.png": { "offset": [-1.5, -1.75] }
  }
}
```

- `pixels_per_unit` 表示每个游戏符号逻辑单位对应的像素数。单图可以覆盖根目录的值。调试器载入时将 PNG 统一换算到既有 `Sprite` 接口使用的 `4 px/unit`，保留逻辑位置和世界尺寸。如果图片宽高与锚点坐标都翻倍，密度也翻倍。
- `anchor: [x, y]` 是 **注册点在当前 PNG 中的像素坐标**，以左上角为起点，X 向右，Y 向下。可以用小数，原点在图外时也可用负数。裁剪掉左侧 12 px 后，锚点 X 随之减 12。
- `offset: [x, y]` 可用于直接给出 **图像左上角相对注册点的符号逻辑坐标**，即 `[-anchor.x / pixels_per_unit, -anchor.y / pixels_per_unit]`。同一项同时给出两者时以 `anchor` 为准。0° 旋转直接使用图像朝向，坦克车头和导弹弹头应朝上。
- 每个文件各占一项。未识别的元数据（如 `size`、`source` 和 `weapon_names`）可保留用于制作核对。固定语义 PNG 的文件名是取图接口。

### 原版坐标核对

`GameTank.swf` 中链接名 `gameTank` 对应 DefineSprite 69。第一帧 depth 1 的 `base`（DefineSprite 4）和 depth 6 的 `turret`（DefineSprite 68）均使用单位矩阵，平移为 `(0, 0)`。整个组件使用共同注册点。底盘符号原始 bounds 为 `[-610, 610] × [-810, 810]` twip，所以 4× 导出的底盘复合图锚点为 `(122, 162)`。炮塔完整时间轴 bounds 为 `[-750, 755] × [-1521, 669]` twip，单帧实际可见像素随武器变化。

1 逻辑单位 = 20 twip。导出使用 4 px/unit，先以 5 twip 为单位对齐原点网格，再裁剪 Alpha 外缘。包含描边的像素可以超过形状 bounds，清单采用实际裁剪结果。例如普通炮塔叠层宽高为 `182 × 311`，锚点 `(91, 220)`，偏移 `(-22.75, -55)`。激光炮塔叠层锚点为 `(96, 261)`，偏移 `(-24, -65.25)`。基准包逐件记录这类偏移，旧包则使用共享大画布的整数偏移和背景铺位表。

追踪导弹的背景以约 `0.79999` 倍缩放，遥控导弹约 `0.22899 × 0.22888`，二者的 Y 均平移 `-16` twip。两种合成图都以 `(16, 26)` px 为锚点。旧实现把独立的背景 PNG 强行缩放到完整画布并使用居中偏移。地雷的背景实例 Y 平移 `+61` twip，新合成图逻辑偏移为 `(-31, -23.75)`，旧值为 `(-30.75, -26.65)`。原版第一帧为初始状态，第二帧的内部 `blinker`（DefineSprite 233）以 10 帧亮、10 帧暗循环。

### 箱子时间轴

`Crate.swf` 的 DefineSprite 13 总计 11 帧。原版在箱子生成时从启用的武器里取样，执行 `gotoAndStop(weaponLabel)`。默认武器池包含 7 项，El Toro 另外拥有自己的标签。旧加载器固定读取第 1 帧，所以每个箱子显示成激光箱。

| 帧 | Flash 标签 | 包内文件 |
| --- | --- | --- |
| 1 | `laser` | `crates/laser.png` |
| 2 | `frag` | `crates/frag.png` |
| 3 | `gatling` | `crates/gatling.png` |
| 4 | `homing` | `crates/homing.png` |
| 5 | `elToro` | `crates/el_toro.png` |
| 6 | `deathRay` | `crates/death_ray.png` |
| 7 | `mine` | `crates/mine.png` |
| 8 | `remote` | `crates/remote.png` |
| 9 | 无 | 空帧 |
| 10 | 无 | `crates/unlabeled_target.png`，只有同心靶图形 |
| 11 | 无 | `crates/unlabeled_triangles.png`，只有三个三角形标记 |

桌面调试器现有的箱子快照没有武器类型，当前使用 `Skin::crate_pickup` 绘制通用箱。专用箱可以由 `Skin::crate_for(weapon)` 取用，El Toro 箱可以按 `sprite_named("crates/el_toro.png")` 取用。现有绘制入口使用各武器的主炮塔帧以及 `mine(active, team)` 的两种状态。其余炮塔帧、Laika 表情和地雷闪烁可分别由 `turret_variant`、`sprite_named` 和 `mine_blink(active_ticks, team)` 取用，启用对应动画需要绘制端传入帧或计时状态。

## 动画与 HUD 查询接口

| 接口 | 选帧与回退 |
| --- | --- |
| `turret_frame(weapon, toro, pose, team)` | `Ready` 取待机帧。普通弹用 `Recoil(0..2)` 的两帧，破片弹用 `Recoil(0..4)` 的四帧。加特林用 `Spin(n)` 三帧循环，第 0 帧复用待机。追踪与遥控导弹用 `Spent` 取空管。死光用 `Fire(0..11)` 取现有 11 帧，`Charge(n)` 读取可选蓄力帧。缺帧和不适用的状态回退到同武器的待机帧，`toro = true` 取 El Toro 待机帧。 |
| `tank_frame(weapon, toro, pose, team)` | 同时返回底盘和选中的炮塔，任一缺失时返回 `None`。`tank` 仍等价于选 `Ready`。 |
| `mine_frame(frame, team)` | `Idle` 取待机。`ArmedLit` 优先使用可选 `mine_blink`，其次使用 `mine_armed`。`ArmedDark` 优先使用 `mine_armed_off`，缺图时按亮相查找。`mine` 和 `mine_blink(active_ticks, team)` 继续使用原有取帧与计时。 |
| `crate_face(item)` | `CrateItem::Weapon(weapon)`、`ElToro` 和 `Shield` 取完整箱面，缺图时回退到 `crate_pickup`。 |
| `crate_icon(item)` | 取可独立叠在 `crate_pickup` 上的图标。没有独立图标时可改用 `crate_face(item)`。箱体和图标按各自在清单中的锚点绘制到同一注册点。 |
| `hud_tank(HudTank::{Red, Black})` | 取左右侧视图，可用现有俯视坦克绘制作为回退。 |
| `laika(pose)`、`laika_portrait(pose)`、`laika_body()` | 分别取全身表情、独立头像和单独身体。`LaikaPose` 支持 `Idle`、`Scoff`、`Growl`、`Blink`。 |
| `hud_score_smoke(frame)`、`hud_score_digit(digit)` | 用从 0 开始的烟雾帧索引，以及 0 至 9 的数字。缺图时可使用程序绘制的烟或文字。 |

`4399_original` 基准包可读取上表的待机与发射动画、地雷三态、现有完整武器箱及四张 Laika 全身表情。以下是可选扩展文件的约定，调用方可以逐项提供自制 PNG。每张图都要登记到现有 `manifest.json` 的 `sprites`，沿用 `anchor`（或 `offset`）和 `pixels_per_unit`。单帧编号从 `_01` 起，查询索引从 0 起。带队色的炮塔变体可使用同名的 `_base.png`、`_overlay.png` 及可选 `_underlay.png`，固定颜色则可使用同名的独立 PNG。

| 可选文件 | 用途 |
| --- | --- |
| `tank/turrets/death_ray_charge_01.png` 等 | 死光蓄力帧。 |
| `projectiles/mine_blink_{base,overlay}.png` | 新接口的独立武装亮相。 |
| `crates/shield.png`、`crates/icons/<item>.png` | 护盾完整箱面及独立箱面图标。图标名沿用武器文件名，护盾用 `shield`。 |
| `hud/tank_red.png`、`hud/tank_black.png` | 红、黑两张侧视图。 |
| `laika/body.png`、`laika/head_{idle,scoff,growl,blink}.png` | 独立身体与头像。 |
| `hud/score_smoke_01.png` 等、`hud/score_digit_0.png` 至 `hud/score_digit_9.png` | 跳分烟雾和数字字形。 |

## 无头验证

```powershell
$env:TANK_TEST_REQUIRE_ORIGINAL = '1'
cargo test -p tank_debug_app
cargo clippy -p tank_debug_app --all-targets -- -D warnings
cargo fmt --all -- --check
```

`TANK_TEST_REQUIRE_ORIGINAL` 让缺少原版包时的原版集成测试报错。未设置时，在没有本地基准包的检出中会跳过该测试的原版文件读取，自定义包、坐标和染色测试照常运行。
