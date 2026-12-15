# T6.1 纯 Rust + WASM 网页/移动端前端大一统全量盘点与 T6.7 终验清单

> **文档定位**：本清单是 `docs/ROADMAP.md` 中 **T6（纯 Rust + WASM 网页/移动端前端大一统）** 的 `T6.1` 源码审计交付物，同时直接作为 `T6.2 ~ T6.6` 逐模块移植对照表与 **`T6.7` 全设备验收及删旧 JS 收口** 的逐项打勾总表。所有条目均基于真实 Git 提交源码行号与符号核查整理。

---

## 一、基线声明与架构边界

### 1.1 双基线声明（视觉手感基线 vs 功能协议基线）

- [x] **手感、浅色 4399 画面与菜单唯一基线：`main@2af1767`（`crates/tank_debug_app`）**
  - 当年纯净 4399 原生桌面端终版 `2af1767`（2026-12-08，紧接 `a1c9cc7` 删除桌面调试端之前）完整定型了原版 4399 的纯白舞台（`PAGE = 0xFFFFFF`）、浅灰迷宫地面（`FLOOR = 0xE6E6E6`）、深灰方头墙体（`WALL = 0x4D4D4D`）、1px 纯黑外框、19 色预乘染色精灵、预烘 1:1 像素烟云与 30 相位护盾图块、9 连点不吞键队列、25Hz 逻辑 + 任意高刷帧间插值、右侧 9 钮快捷栏、不挤压战场的 760×540 浅色 4-Tab 悬浮弹窗、31 种音效状态机、回放变速/跳帧/残局接管及观战头顶名牌/击杀流。
  - **为何严格排除 `dev-arena@223fb80`**：`dev-arena@223fb80`（2026-12-04）是早期魔改实验分支，包含 `crates/tank_debug_app/src/theme.rs`（内置 `neon_cyber`、`tactical_blueprint`、`esports_contrast` 等深色霓虹电竞主题）、`src/arena_menu.rs` 与 `src/render/overlay.rs`，直接违背 `docs/DECISIONS.md` 已拍板的**「纯 4399 浅色极简审美（白底、浅灰迷宫、深灰墙、鲜明坦克色），严禁引入深色霓虹电竞风」**铁律，且缺少 `2af1767` 后补齐的 `SimEvent` 武器击杀归因、`replay_player.rs` 与 `spectator_hud.rs`。因此移植时**严禁**从 `dev-arena@223fb80` 拷入任何主题或菜单代码。
- [x] **功能、协议与规则唯一基线：`main@6a10d01`（当前主干）**
  - `2af1767` 之后主干演进出的所有正式规则、协议与跨端能力必须 100% 保留或按新约束升级，包括：`MAX_PLAYABLE_TANKS = 8`（2～8 人自由编队 + 全友伤，移除隐式 6 人 3v3）、5 种内置 AI 性格与社区扩展 Bot、`T0.5` 联机/多 Bot 开局回显确认状态机、`T2.1` 12 种 `SimEvent` 事件流、`T3` `SeatRole::BotBridge` 外部 SDK Bot 同房对战、`T4` 队内自由文字扩展协议（`*_ext` 编解码与 `.ttrep` v2 `TeamSay`，UI 展示留待 `T7`）、`.ttrep` v2 自动保存与最近 100 局滚动保留、Mod 皮肤/音效/特效包动态发现与切换（2026-12-14 注：特效包在新版客户端里一直没接上，已随 T16 瘦身去掉，见 `backup/README.md`）、真人专属经典鼠标 360° 瞄准、移动端触屏摇杆/开火/横竖屏/安全区/软键盘避让、中文输入法与剪贴板粘贴、移动端首次手势音频解锁、以及 `tank_desktop.exe`（WebView2 `127.0.0.1:0` 随机端口）本地 HTTP 确认落盘存储。

### 1.2 目标三层架构与 6 条防返工硬约束（对齐 `docs/ROADMAP.md` §六.2 & §六.4）

- [x] **`crates/tank_client`（纯 Rust 客户端内核，零浏览器/OS API 依赖）**
  - 统一承载：按键状态机与 9 连点边沿队列、经典/新版鼠标控制采样、移动端虚拟摇杆向量到 5-bit 输入转换、25Hz 固定步长推进与高刷帧间插值（`Snapshots` / `RenderFrame`）、全部 VFX 粒子物理与预烘图块请求、31 种音效推导状态机（`SoundTracker`）、舞台/底栏 HUD/右侧快捷栏/4-Tab 悬浮弹窗/回放底栏/观战名牌与击杀流的全部几何布局和指针命中检测、本地 `RoundRecorder` 录制、联机客户端状态机（含 `T0.5` 开局回显状态机与 `T4` `*_ext` 收发）、`.ttrep` v1/v2 回放与残局接管。
  - 每帧直接通过平台无关的 **`Painter` 画图接口（`crates/tank_client/src/painter.rs`，不做二进制指令流或 JS 播放器）** 绘制画面并产出 **`SoundCue` 音效触发队列**，可在原生测试中直接无头断言。
- [x] **`crates/tank_web`（`wasm-bindgen` + `web-sys` 浏览器薄壳执行层）**
  - **真实 DPR 直绘 Canvas 2D**：直接调用 `web_sys::CanvasRenderingContext2d`，按真实 `window.devicePixelRatio`（桌面最高 `3.0x`、移动最高 `2.5x`）设置物理像素帧缓冲，绝不在 WASM 内存里做整屏 CPU 像素软光栅再拷回 Canvas。
  - **三大离屏 `HtmlCanvasElement` 缓存（硬约束 ① & ③）**：
    1. **19 色预乘染色精灵 + 阶梯折半 Mipmap 金字塔缓存**：PNG 贴图加载或切换皮肤包时染色一次，缩小绘制时按物理缩放比选取邻近 Mip 层防闪烁；
    2. **预烘烟云圆盘与 30 相位护盾波纹图块缓存**：禁止每帧在 Canvas 2D 里动态创建几十个 `createRadialGradient`，必须在初始化/尺寸桶首次命中时预烘到离屏小画布，运行期只走 `drawImage` 贴图；
    3. **带全墙坐标内容哈希的静态迷宫底图缓存**：缓存键必须包含 `round`、网格尺寸、**全部 `wall_segments()` 坐标哈希**、物理画布宽高与整数对齐原点 `(ox, oy)`，杜绝同回合号切回放/收快照导致迷宫底图不刷新的“穿墙错觉”。
  - **单 WASM 实例 + 零 JSON 帧循环（硬约束 ②）**：整个页面只实例化一个 WASM 模块；键盘/鼠标/触屏事件直接写入 Rust 状态，40ms 逻辑 tick 与 `requestAnimationFrame` 渲染帧全程在 Rust 内存直接读 `Battle` / `RenderSnapshot`，**零 JSON 序列化/反序列化**。
  - **透明锚定真实 `<input>` 承接输入法与剪贴板（硬约束 ④）**：房间号、昵称、服务器地址、队聊预留输入框在 Canvas 绘制外观，激活时把一个透明真实 `<input>` 精确锚定到对应屏幕矩形，原生接管中文拼音输入法（`compositionstart` / `compositionend`）、移动端软键盘弹起避让及 `Ctrl+V` / 长按粘贴。
  - **桌面壳 `127.0.0.1:0` 随机端口落盘策略（硬约束 ⑤）**：`tank_desktop.exe` 每次启动绑定随机空闲端口（`crates/tank_desktop/src/main.rs:31`），浏览器 `localStorage` / `IndexedDB` 按 origin 隔离会在重启后全部丢失；因此当检测到本地 `tank_server`（尤指 `window.__TANK_DESKTOP__ === true`）时，玩家偏好配置与自动保存回放必须走本地 HTTP 接口确认落盘，纯静态离线托管时才回退 `localStorage`。
  - **先切默认验收、最后删旧 JS（硬约束 ⑥）**：`T6.2 ~ T6.6` 开发期间保留现有 `web/app.js` 与 `crates/tank_wasm` 随时可对比；直到 `T6.7` 默认入口切到 `tank_web` 且全设备矩阵逐项打勾通过后，才物理删除旧 JS 与过渡 `tank_wasm`。
- [x] **`crates/tank_client/examples/render_png.rs`（开发自查用 CLI 截图工具）**
  - 仅在开发/测试侧依赖 `tiny-skia` 实现同一套 `Painter` 画图接口，一键导出代表性场景（迷宫开局、4-Tab 菜单展开、多武器激战特效、回放进度条、回合结算横幅）的 PNG 供视觉回归自查，不打进 WASM 产物与 `tank_desktop.exe`。

---

## 二、当年桌面端（`main@2af1767`）已有、必须原样恢复的清单

> 以下源码坐标均对应 `git show 2af1767:crates/tank_debug_app/<path>`。

### 2.1 输入与按键手感（`src/input.rs`、`src/net_client.rs`）

- [x] **三套同屏键位映射与开火别名**（`src/input.rs:6-10, 124-126, 276`）
  - P1：`W / S / A / D` 移动 + `Space`（及 `Q` 别名）开火；
  - P2：`Up / Down / Left / Right` 方向键移动 + `M` 开火；
  - P3：`I / K / J / L` 移动 + `O` 开火；
  - 单人本地局（无本地 P2 真人）与在线联机模式下，P1 同时合并 `WASD + Space/Q` 与 `方向键 + Enter/M`（对齐 `src/net_client.rs:616-624` `merge_p1_online_input`）。
- [x] **9 连点不丢枪开火边沿队列（`fire_presses` + `last_fire` 强制松扳机帧）**（`src/input.rs:58-63, 120-128, 142-144, 264-290`）
  - 每次按键按下边沿（非 OS 长按重复）将 `fire_presses[player]` 累加（上限 `9`）；
  - 在 `Keyboard::player_tick` 中：若上一逻辑帧 `last_fire[player] == true` 且队列仍有待击发连点（`fire_presses > 0`），**必须先插入 1 个 `fire = false` 的松开 tick**，使 `tank_core` 内的 `tank.trigger_pressed` 解锁，下一 tick 再输出 `fire = true` 并扣减 `fire_presses`——保证玩家在两个 40ms tick 之间快速连敲不会合并成单发。
- [x] **亚 tick 短促轻点移动保留与反向对冲抵消（`movement_axis`）**（`src/input.rs:232-241`）
  - 在同一 40ms 周期内按下并迅速松开的方向键由 `pressed` 锁存至少生效 1 个逻辑 tick；同时按住正反两向（如 `W+S` 或 `A+D`）时净轴向输出为 `(false, false)`。
- [x] **重开/冻结/切窗口/开关弹窗防幽灵连发锁存（`blocked` 掩码）**（`src/input.rs:154-198`）
  - `Keyboard::reset`（`L154-163`）在回合重开、切换模式或打开弹窗时，把当前仍处于物理按住状态的键拷入 `blocked` 集合，忽略后续 OS 自动连发事件，直到该键物理松开（`down == false`）后才解除屏蔽；
  - `set_window_active(false)`（`L165-184`，对应网页 `window.blur` / `visibilitychange`）、`set_round_frozen(true)`（`L186-191`）、`set_menu_open(true)`（`L193-198`）均自动清空残留输入并锁存 `blocked`。
- [x] **本地沙盒调试快捷键（`1~8` 切武器、`9` 蛮牛、`0` 护盾、`C` 刷箱）**（`src/input.rs:12-52, 200-230`）
  - 仅在本地单机非回放、非联机模式下生效：`1` 普通弹、`2` 激光、`3` 破片、`4` 加特林、`5` 追踪导弹、`6` 遥控导弹、`7` 死光、`8` 地雷、`9` 蛮牛冲锋（若当前持特殊武器先自动切回普通弹）、`0` 能量护盾、`C` 立即尝试刷出一个道具箱。
- [x] **全局功能热键**（`src/main.rs:1900-2110`、`src/input.rs:104-139`）
  - `Esc` 关闭弹窗/退出键位编辑（无弹窗时打开菜单）、`R` 重开当前回合（联机仅房主生效）、`B` 切换乱斗多刷道具、`U` 静音开关、`F4` 循环帧率档位、`L` 循环头顶名牌三态（透标 → 精简 → 关）、`V` 切换 4399 原版贴图 / 纯矢量渲染、`P` 切换碰撞探针与地雷触发圈显示。

### 2.2 帧间插值（`src/interpolate.rs`）

- [x] **双快照状态机 `Snapshots` 与沙盒即时刷新 `refresh_sandbox`**（`src/interpolate.rs:10-101`）
  - 维护 `previous` 与 `current` 两份 `RenderSnapshot`；回合号跳变或 tick 非连续 `+1` 时自动重置前后帧防止跨局拉线瞬移；
  - 本地沙盒换武器/装备/刷箱未推进 tick 时调用 `refresh_sandbox`（`L34-56`）原位刷新当前快照而不破坏既有飞行物插值起点。
- [x] **普通子弹基于剩余寿命 `ticks_left` 的精确配对**（`src/interpolate.rs:68-86`）
  - 新发射首帧（`ticks_left == BULLET_LIFETIME`）直接定锚在炮口不向后插值；飞行中子弹按 `old.owner == curr.owner && prev_lifetime == curr_lifetime + 1` 配对（注：`6a10d01` 中可继续从 `battle.bullets()[i].ticks_left()` 读取，穿墙/跨屏距离超过单步上限时自动放弃插值防拉线）。
- [x] **特殊飞行物全局最小速度误差配对 `match_projectiles`**（`src/interpolate.rs:122-232`）
  - 自动跳过同帧新爆出的整批 `FRAGFRAGMENTS` / `MINEFRAGMENTS` 破片批以及刚出膛的加特林子弹（`gatling_at_muzzle` `L122-136`）；
  - 对候选前后帧飞行物按预测位移与速度混合误差全局排序贪心配对，同步插值位置、最短弧度角（`angle` `L312-318`）以及破片撞墙后的透明度衰减（`popacity -> opacity`）。
- [x] **坦克位姿、道具箱落地弹跳缩放与冻结态 `effect_tick`**（`src/interpolate.rs:103-119, 243-309`）
  - `RenderFrame`（`L243-302`）提供 `tank_pose`、`bullet_position`、`projectile`、`crate_scale`；当 `previous.frozen()`（`RoundPhase::Frozen` / `Reset`）时停止插值保持定格；`effect_tick` 在冻结期暂停递增，确保冻结画面上炮塔帧、地雷闪烁与激光宽度彻底定格。

### 2.3 战斗舞台与 19 色贴图（`src/assets.rs`、`src/render.rs`、`src/render/tank.rs`）

- [x] **原版 4399 舞台几何比例与浅色配色常量**（`src/render.rs:24-35, 422-441, 708-742`）
  - 逻辑基准尺寸 `MOVIEWIDTH = 692`、`MOVIEHEIGHT = 480`、`HEIGHTTOBOTTOM = 80`（战场可用高度 `400.0`），外边距 `ARENA_MARGIN = 10.0`；
  - 配色严格锁定：外画布纯白 `PAGE = 0xFFFFFF`、迷宫地板浅灰 `FLOOR = 0xE6E6E6`、墙体深灰 `WALL = 0x4D4D4D`、外框纯黑 `0x000000`、履带印深炭灰 `TRACK = 0x111111`；
  - 墙体半宽 `half_wall = floor(scale / 16)`，外黑框 `border = half_wall + 1`，原点 `(ox, oy)` 取整对齐，保证 1px 纯黑外框永远不被 `#4D4D4D` 方头墙吞没且无亚像素白缝。
- [x] **19 色 `COLORS` 调色板与场景颜色分派规则**（`src/assets.rs:60-147`、`src/render/tank.rs:15-152`）
  - 完整恢复 19 组 `(chassis_rgb, turret_rgb)` 配色表（`0` 红、`1` 绿、`2` 蓝、`3` Laika 深灰底盘 `#262626` + 中灰炮塔 `#666666`、`4` 橙、`5` 紫、`6` 青、`7` 洋红、`8` 金、`9` 2v2 红二号珊瑚红 `#FF5A2E`、`10..=17` 多人高对比扩展色、`18` 队伍四号暖金 `#E68A00`）；
  - 分派优先级：显式编队 `Team::for_team(team_id)`（红/蓝/绿/金/紫/青/粉/碧）→ 4 人经典 `2v2`（槽 `0,1` 红+珊瑚红，槽 `2,3` 蓝+青）→ 单机/联机 Laika 专属深灰（**仅当名字以 `laika` 开头或无名默认槽 1 AI 时生效**，绝不污染 Master/Sniper/外部 Bot）→ 混战槽位色。
- [x] **原版 PNG 精灵包加载、预乘 Alpha 染色缓存与程序化护盾箱图标合成**（`src/assets.rs:196-340, 671-813`）
  - 按 `PIXELS_PER_UNIT = 4.0` 与 `manifest.json` 锚点偏移加载底盘、全武器炮塔 `base + overlay`、道具箱、飞行物、地雷三态（潜伏/布防亮灯/布防灭灯）与 Laika 四表情；
  - 对 `*_base.png` 执行预乘 Alpha 染色并按 `(sprite_id, color_key)` 缓存在离屏画布；缺失 `crates/shield.png` 时像 `synthesize_shield_crate`（`src/assets.rs:765-813`）一样自动在木箱底图上合成蓝色双环能量护盾图标。
- [x] **全武器炮塔帧状态机 `turret_variant` 与纯矢量回退渲染**（`src/assets.rs:157-194`、`src/render/tank.rs:154-391`）
  - 完整恢复：普通弹后坐/复进（`bullet_recoil`、`bullet_recover`）、破片弹 4 帧后坐复进（`frag_recoil`、`frag_recover_1..3`）、加特林 3 帧旋转（含停火后 `GATLING_SPINDOWN` 惯性余转）、追踪弹/遥控弹发射后空架（`homing_spent`、`remote_spent`）、死光炮 11 帧蓄力充能（`death_ray_fire_01..11`）、蛮牛牛角覆盖（装备蛮牛时屏蔽武器后坐变体）；
  - 按 `V` 键或贴图未就绪时无缝切至与贴图几何一致的纯矢量坦克/牛角/道具箱渲染（`render/tank.rs:220-391`）。
- [x] **碰撞探针与隐形地雷调试可视化（`P` 键 `show_probes`）**（`src/render.rs:637-642, 1048-1054`）
  - 开启后以 `0xAE4717` 绘制每辆存活坦克随当前武器/蛮牛/空架动态变化的精确碰撞探针点，以及场上地雷的触发半径圆环和潜伏隐形雷中心点。

### 2.4 全武器与粒子 VFX（`src/render/vfx.rs`）

- [x] **12 种原版 `CloudStyle` 烟云粒子预设与 1:1 量化半径离屏预烘缓存**（`src/render/vfx.rs:36-138, 460-498`）
  - 完整恢复 `EXPLOSION`、`FRAG_SMOKE`、`POOF_SMOKE`、`GATLING_POOF_SMOKE`、`LANDING`、`PUFF`、`DEBRIS_SMOKE`、`EXHAUST`、`SNORT`、`TORO_EXHAUST`、`MUZZLE_SMOKE`、`MISSILE_LAUNCH_SMOKE` 的直径、膨胀率、阻尼、褪色速率与地面/空中分层；
  - 按 `(quantized_radius_px, soft_flag, rgb)` 预烘离屏圆盘图块（容量上限 512），区分地面尘土层（坦克下方）与空中烟雾层（坦克上方）。
- [x] **坦克阵亡爆炸：10 团浓烟 + 8 块带墙壁扫掠反弹的四边形装甲碎片 + 屏幕物理像素震动**（`src/render/vfx.rs:164-434, 850-856, 887-912`）
  - 坦克击毁瞬间生成 10 团炭黑爆炸烟、8 块带队伍涂装的旋转四边形残骸（借助 `VfxWallGrid` 空间网格与墙体发生扫掠碰撞反弹并拖出 `DEBRIS_SMOKE` 尾烟）以及高光闪白，并触发屏幕震动（偏移量对齐物理整数像素，绝不产生迷宫墙体亚像素糊边）。
- [x] **开火炮口焰、弹体消散烟团、破片/地雷引爆闪光与道具箱尘雾**（`src/render/vfx.rs:913-1313`）
  - 普通弹/加特林超时消散 `poof` 烟团、破片弹与地雷引爆冲击闪光 + `FRAG_SMOKE`、道具箱刷新 `PUFF` 与落地 `LANDING` 20 团扬尘、地雷落定 10 团尘土、各武器炮口火光与导弹发射尾烟。
- [x] **持续粒子发射（导弹追踪变色尾焰、蛮牛鼻息与撞击火花、护盾弹开 50 颗队伍色火花、履带扬尘）**（`src/render/vfx.rs:1331-1537`）
  - 追踪导弹未锁敌喷炭黑烟，锁敌后 50% 概率掺入目标坦克队伍色尾烟；蛮牛蓄力喷白雾鼻息（`SNORT`）、冲刺喷尾尘（`TORO_EXHAUST`）、牛角撞飞子弹爆 10 颗火花；护盾挡弹爆 50 颗队伍色电火花；死光穿墙飞溅墙体碎屑；坦克行驶与转向拉出双侧履带尘与深灰印迹。
- [x] **全特殊武器专属矢量/着色特效**（`src/render/vfx.rs:500-566, 2035-2654`）
  - **激光瞄准线（`aimers` `L2035-2081`）**：插值炮口起点、折线反射虚线闪烁；**已发射激光束（`lasers` `L2083-2096`）**：高对比队伍色核心光束；
  - **能量护盾（`shields` `L500-566, 2098-2343`）**：预烘队伍色半透明基底圆盘 + 30 相位向外扩散波纹图块 + 受击点六边形蜂窝网格涟漪（`draw_shield_hex_grid`），剩 1 次耐久时脉冲警示；
  - **蛮牛冲锋（`toro_highlight` & `toro_trails` `L2345-2399`）**：蓄力期车体脉冲高亮框 + 冲刺期四边形残影拖尾；
  - **死光炮（`death_rays` `L2401-2548`）**：蓄力期聚焦光球 + 发射期双向反向滚动等离子波形渐变光柱 + 穿墙交点锯齿电弧闪电；
  - **遥控导弹雷达波（`remote_waves` `L2550-2633`）**：从发射车天线锚点朝插值导弹方向发射 90° 扇形扩散信号弧；
  - **地雷逼近预警圈（`mine_warning` `L2635-2654`）**：地雷显形倒计时期间绘制脉冲扩散警示环。

### 2.5 底栏 HUD、Laika 头像与开局名牌/结算横幅（`src/render/hud.rs`、`src/menus.rs`）

- [x] **经典 2P/3P 记分卡、4P+ 紧凑记分条与队伍总分条**（`src/render/hud.rs:200-731`）
  - 2P/3P 展示经典坦克图标（`draw_score_tank` `L880-924`）、玩家/AI 名称、当前武器与护盾/蛮牛角标、实时比分；
  - 显式编队或 2v2 模式同步展示各阵营汇总比分（`draw_team_summary_hud` `L569-624`），4～8 人自动切换多车紧凑记分卡布局（`draw_multi_player_hud` `L626-731`）。
- [x] **得分上升 12-tick 6 团庆祝烟雾动画（`SCORE_SMOKE_TICKS = 12`）**（`src/render/hud.rs:39-146, 926-965`）
  - 任一坦克或队伍分数增加时，在该记分数字正上方触发持续 12 逻辑帧（480ms）的 6 团灰白上升消散烟雾。
- [x] **实时弹药豆与特殊武器就绪/飞行态指示（`draw_ammo_row`）**（`src/render/hud.rs:734-871`）
  - 普通弹显示 `max_bullets`（默认 5，最高 10）颗实心/空心弹药豆（空仓橙红警示）；地雷显示 3 颗地雷豆；其余特殊武器显示单颗 3 层发光就绪点或脉冲空心“飞行中”圆环。
- [x] **2P 专属高清水平翻转 Laika 表情头像与 8 态中文动作标签**（`src/render.rs:265, 555-577, 1058-1073`、`src/render/hud.rs:22-24, 501-513`）
  - 仅在 2 车对局且槽 1 为 Laika 时显示（多人局自动收起不占空间）；按原版 `_xscale = -40%` 水平镜像朝左绘制，随战局实时切换 `Growl`（Laika 阵亡“恼怒!”）、`Scoff`（对手阵亡“得意”）、每 90 tick 眨眼 3 tick 的 `Blink` 与常态 `Idle`，并配 `待命 / 追击 / 拾取 / 撤退 / 规避 / 脱困 / 瞄准 / 开火` 中文状态与余震倒计时。
- [x] **开局头顶出生名牌渐隐（`name_tags`）与回合结算胜负/平局横幅（`round_summary`）**（`src/menus.rs:1644-1700, 2230-2295`）
  - 每回合开局前 49 tick 在各坦克上方显示出生名牌，随后 10 tick 平滑渐隐，帮助玩家一眼定位自己；
  - 回合进入冻结/结算阶段时，在迷宫顶部居中弹出浅色白底圆角胜负横幅（左侧队伍色方块内绘白色 `✓` 或平局灰底 `=`，右侧粗体 `XXX 获胜` / `X队 获胜` / `平局`）。

### 2.6 浅色 4399 右侧 9 钮快捷栏与 4-Tab 悬浮弹窗菜单（`src/menus.rs`）

> 2026-12-14 起右侧快捷栏和 4-Tab 弹窗已换成新菜单（DECISIONS 第 12 条）：对战中只留 `☰`，展开为首页加五个二级页。本节保留作 T6 当时的盘点记录。

- [x] **右侧浅色 9 钮快捷栏 `RailLayout`（零遮挡战场）**（`src/menus.rs:628-637, 2155-2209, 2316-2436`）
  - 位于战场右侧浅色竖栏，提供一键高频操作：**菜单/关闭**、**1v1 选敌**、**重开 (`R`)**、**乱斗 (`B`)**、**刷箱 (`C`)**、**音效 (`U`)**、**帧率 (`F4`)**、**设置/操控**、以及回放模式下的**退出回放**（移动端同步整合**名牌 (`L`)**、**横屏/竖屏**与**全屏**按钮，支持 `--rail-scale` 缩放）。
- [x] **760×540 居中悬浮 4-Tab 浅色弹窗 `ModalLayout`（绝不挤压/重置底层战场画布）**（`src/menus.rs:196-215, 1975-1980, 2119-2153, 2438-2508`）
  - 半透明暗色遮罩浮于舞台之上，打开或切换 Tab 时决不改变战场视口尺寸或清空对局；点击遮罩空白处、`×` 按钮或按 `Esc` 即关闭；
  - 清晰划分 4 个功能页签（兼容网页端 URL `?tab=` 深链直达）：
    1. **Tab 1 — 原版 1v1 / 快速开战**：经典 1P vs Laika、双人同屏、三人同屏（含鼠标 P3）、5 种内置 AI 一键单挑；
    2. **Tab 2 — 多人/乱斗与联机大厅（2～8 人）**：本地 2～8 人自由编队/混战房间构建器（预设模板 + 逐席位 AI 性格与红/蓝/绿/金/紫/青/粉/碧/独立阵营选择 + 10×7 大迷宫 + 乱斗开关）与在线联机大厅（服务器地址、房间号、昵称、参战/观战角色、连接/断开、一键复制邀请链接、准备、房主规则与加减 Bot/分队/开局/重开、失步徽章与手动同步快照）；
    3. **Tab 3 — 对战设置与操控（`GamePreferences` + 鼠标/触屏）**：7 种特殊武器奖池独立开关、护盾/蛮牛开关、`max_bullets`（`1..=10`）、`max_crates`（`0..=6`）、刷箱速度倍率（`0.25x / 0.5x / 1x / 2x / 乱斗`）、平滑贴墙碰撞开关、帧率档位（`Auto / 120 / 90 / 60 / 25Hz`）、原版经典/新版鼠标三态开关、移动端虚拟摇杆模式与键位拖拽缩放编辑器入口；
    4. **Tab 4 — 回放与模组工坊**：最近自动保存录像与精选录像列表、刷新扫描、本地 `.ttrep` 文件选择导入与导出下载、皮肤包 / 音效包 / 特效包下拉热切换与社区 Bot 状态展示。

### 2.7 31 种音效状态机 (`SoundTracker`) 与混音器规则（`src/audio.rs`）

- [x] **完整 31 个原版音效剪辑（`SoundClip`）与事件映射（`SoundEvent`）**（`src/audio.rs:34-121`）
  - 覆盖全部原版 4399 音效资源：`bullet`、`bounce_0`、`bounce_1`、`poof`、`explosion`、`explosion_layer`、`explosion_alt`、`burst`、`laser`、`frag_fire`、`fragment_hit_0`、`fragment_hit_1`、`gatling_start`、`gatling_motor`、`gatling_stop`、`homing_fire`、`homing_lock`、`homing_ping`、`remote_signal`、`death_ray_charge`、`death_ray_fire`、`mine_land`、`mine_activate`、`mine_arm`、`mine_countdown`、`crate_spawn`、`crate_land`、`ui_click`、`slider_click`、`click`、`empty_stream`（内置静音占位剪辑仅在自定义音效包显式提供音频时发声）。
- [x] **`SoundTracker` 全武器逐帧音效推导细节**（`src/audio.rs:323-813`、`crates/tank_wasm/src/tracker.rs:386-800`）
  - **加特林**：扣下扳机播 `gatling_start`，预热满转播 `gatling_motor`，发射播枪声，松开扳机或打空按已转时长计算偏移播 `gatling_stop`，回合冻结/阵亡立即切断；
  - **反弹与破片限流**：普通弹、破片母弹、加特林、导弹撞墙/撞护盾交替播 `bounce_0 / bounce_1`，**每 tick 最多保留 2 声反弹**防爆音；破片首次撞墙衰减时交替播 `fragment_hit_0 / 1`，带 **2-tick 最小节流间隔**；
  - **追踪导弹与遥控导弹**：发射播 `homing_fire`；追踪弹首次锁定或切换目标播 `homing_lock`，随后**按迷宫 BFS 最短路格距 `homing_distances`**（`> (cell_dist + 1.0) * 4.0` ticks，越近越急促）播 `homing_ping`；遥控导弹自发射第 3 tick 起每 `38` tick 播一次 `remote_signal`；超时未命中播 `poof`；
  - **隐形地雷五段音效**：埋设 → 滑行落定 `mine_land` → 潜伏生效 `mine_activate`（`deadly_delay: 2 -> 1`）→ 踩雷显形 `mine_arm` → 起爆倒计时 `mine_countdown` → 炸裂 `burst`；
  - **死光、蛮牛与道具箱**：死光蓄力播 `death_ray_charge`，`warmup_left -> 0` 光束喷发瞬间播 `death_ray_fire`（蓄力中途阵亡不误播发射音）；蛮牛牛角弹开子弹播反弹音、撞墙停步播冲击音；道具箱生成 `crate_spawn`、落地 `crate_land`、拾取提示音；坦克阵亡叠加 `explosion + explosion_layer` 双层爆炸音。
- [x] **多声道混音限流与防削波保护（`Mixer`）**（`src/audio.rs:1206-1400`、`web/js/audio.js:5-24, 229-240`）
  - 并发发声上限与同族声部节流（反弹族、破片撞墙族、加特林族独立冷却/并发上限），Web Audio 主总线挂载 `DynamicsCompressorNode`（阈值 `-10dB`, ratio `6:1`）确保 8 车乱斗连环爆炸绝不破音。

### 2.8 回放播放、变速、跳帧与残局接管（`src/replay_player.rs`）

- [x] **预扫描百帧关键帧索引（`KEYFRAME_INTERVAL = 100`）与击杀红点标记（`kill_ticks`）**（`src/replay_player.rs:9-10, 48-98`）
  - 加载 `.ttrep` 时一次性快进扫描全片，每 100 tick 保存一份 `Battle::to_state_bytes()` 二进制关键帧，并记录所有发生击毁的 `kill_ticks` 供进度条渲染红色击杀刻度点。
- [x] **五档变速（`0.25x / 0.5x / 1.0x / 2.0x / 4.0x`）、任意拖拽跳帧（`seek`）与单步进退**（`src/replay_player.rs:10, 192-258`）
  - 拖动进度条或点按 `◀ 步退` / `步进 ▶` 时，从最近的前置百帧关键帧瞬间反序列化并快进至目标 tick（任意位置跳帧 `< 2ms`），自动重置 VFX/音效序号；播至末尾按播放键或 `Space` 自动回到帧 0 重播。
- [x] **任意时刻残局接管（Endgame Takeover）与比特精确退回原片**（`src/replay_player.rs:263-345`）
  - 在回放任意帧可选择场上任一槽位按 `G` 或点击「残局接管」立即亲自操控该坦克（支持键盘、鼠标或手机摇杆），其余所有存活坦克自动由实时 `LaikaBot` + `WorldThreats` 接手继续真刀真枪对战；
  - 按 `Backspace` 或点击「退出接管」时，通过接管起点 `takeover_origin_tick` 从关键帧 **100% 比特精确还原**回原录像暂停画面，分毫不差。

### 2.9 防遮挡头顶名牌与击杀播报（`src/spectator_hud.rs`）

- **~~30-tick 坦克运动尾迹（`MAX_TRAIL_TICKS = 30`）~~（用户明确剔除，不做）**
  - 注：`2af1767` 中的坦克走位尾迹早在 `baf0094` 及本轮开发（2026-12-10）已被用户明确否决删除（原桌面端 `c18176b` 曾为子弹尾迹，坦克移动尾迹无实战/观战价值，前端与菜单均不保留坦克观战尾迹）。
- [x] **三态世界缩放头顶名牌（`LabelMode`：透标 `FloatingTranslucent` → 精简 `CompactNameOnly` → 隐藏 `Hidden`）**（`src/spectator_hud.rs:57-84, 519-1065`）
  - 随战场缩放比例成比例缩放：展示队伍色圆点、`[红]/[蓝]/...` 阵营前缀、玩家/Bot 名称（本机操控槽位带 `★` 高亮）、当前特殊武器标签、护盾剩余次数/蛮牛角标、迷你弹药豆（含 3 层发光就绪特殊武器豆），透标模式下第 2 行实时显示中文 AI 思考短语（`thought`）；
  - **自动翻转与防重叠推挤**：坦克贴近迷宫顶边时名牌自动翻转至车体下方（`overhead_label_anchor_y` `L667-676`）；多车交汇名牌重叠时执行确定性上下左右候选框推挤（`resolve_overhead_label_overlaps` `L519-603`）；
  - **近战/弹道靠近自动降透防挡视野（`compute_label_fade`）**（`L613-665`）：当敌车距离 `< 2.4 * scale`、友车 `< 1.1 * scale` 或任何可见子弹/飞行物/显形地雷逼近名牌框 `< 1.35 * scale` 时，名牌背景透明度瞬间降至极低（`0.08`），绝不遮挡近战躲弹。
- [x] **右上角权威武器徽章击杀流（`draw_kill_feed`，上限 4 条、3.5 秒滑入渐隐）**（`src/spectator_hud.rs:20-21, 212-241, 1770-1885, 2077-2117`）
  - 基于 `SimEvent::Kill { owner, victim, weapon }` 权威事件生成 `[击杀者] [彩色武器胶囊] [被击毁者]`（自毁显示 `[玩家] [自爆]`），9 种击毁武器（普通弹/激光/破片/加特林/追踪弹/遥控弹/死光/地雷/斗牛）各配独立浅色高对比胶囊，自动避让右侧快捷栏绝不重叠。
- [x] **紧凑悬浮回放控制底栏（`draw_replay_bar` & `replay_bar_hit_test`）**（`src/spectator_hud.rs:252-262, 1887-2062`）
  - 集成播放/暂停、单步退/进、带红色击杀刻度的可拖拽进度条、当前帧/总时长读数、五档倍速切换、接管槽位选择与接管/退出按钮。

---

## 三、现有网页端（`main@6a10d01`）后加、必须完整保留（或升级）的功能清单

> 以下源码坐标均对应当前主干 `main@6a10d01`。

### 3.1 核心对战规则、AI 与联机协议能力

- [x] **2～8 人自由编队与全友伤统一规则（移除旧版硬编码 2v2 / 隐式 6 人 3v3 限制）**
  - 源码坐标：`web/app.js:1714-1963`、`web/js/hud_renderer.js:214-243, 1820-1848`、`crates/tank_core/src/config.rs:18`（`MAX_PLAYABLE_TANKS = 8`）、`crates/tank_core/src/battle.rs:866-907, 1322-1331`、`crates/tank_core/src/snapshot.rs:230-252`。
  - 必须保留并遵守：单局参战人数严格为 `2..=8` 人，每个席位可自由选择 `独立(混战)` 或 `红/蓝/绿/金/紫/青/粉/碧` 8 支队伍（只要场上至少存在 2 个不同阵营即可开局，支持 1v2、2v2、1v3、2v2v2、3v3、4v4、2v3v3 等任意组合）；所有组队模式一律开启**全友伤**（含普通弹、全特殊武器与蛮牛冲锋）；客户端渲染坦克涂装、头顶阵营标签、记分牌及回合结算 `X队 获胜` 横幅时，**唯一以 `RenderSnapshot::team_of(id)` / `is_team_2v2()` 为准**。
- [x] **5 种内置 AI 性格与社区扩展 Bot 目录动态合并**
  - 源码坐标：`web/app.js:1093-1139, 1551-1603`、`crates/tank_server/src/bots.rs:25-66, 183-217`（`GET /api/bots`）。
  - 必须保留：内置 `0: Laika`（原版 4399 AI，全 Laika 阵容走本地 WASM 零延迟秒开）、`1: Master4399`、`2: Sniper`、`3: Rusher`、`4: Trapper`（含高阶 Bot 的阵容自动建联机 AI 房或连本地内嵌 `tank_server`），并支持合并 `/api/bots` 与 `/api/mods` 发现的社区 Bot（`kind = 10..=73`），网络离线时平滑回退内置目录。
- [x] **`T0.5` 联机 / 多 Bot 自动开房回显确认状态机（升级修复现有定时抢跑隐患）**
  - 源码坐标：现有 `web/app.js:3382-3410, 3546-3558`（旧实现把 `SetConfig`、`SetTeams`、`AddBot` 一股脑发出并用 `420ms` `setTimeout` 抢发 `StartMatch`）与服务端 `crates/tank_server/src/room.rs:1284-1316`（`HostAction::SetTeams` 实际按**当前已入座 `seat.occupied`** 顺序赋队号）。
  - 必须在 `tank_client` 中升级为严格回显驱动状态机（彻底消灭定时抢跑）：
    1. 连接收到 `Welcome`（确认 `is_host == true`）后，先发 `HostAction::SetConfig`；
    2. 依次发送所需数量的 `HostAction::AddBot { bot_kind }`（或等待真人/外部 Bot 入座）；
    3. **等待服务端 `LobbyUpdate` 回显**，确认所有预期席位均已 `occupied == true`；
    4. 按 `LobbyUpdate` 中实际在座顺序构造队号数组并发送 `HostAction::SetTeams`；
    5. **再次等待服务端 `LobbyUpdate` 回显**，逐席核对回显的 `seat.team` 与目标编队完全一致后，才允许自动（或解锁房主按钮）发送 `HostAction::StartMatch`；若超时或收到 `ServerMsg::Error` 则明确提示并清理状态。
- [x] **`T2.1` 12 种权威 `SimEvent` 事件消费与潜伏地雷可见性公平裁剪**
  - 源码坐标：`crates/tank_core/src/battle.rs:159-210, 1053-1055`、`crates/tank_wasm/src/tracker.rs:386-482`、`crates/tank_core/src/snapshot.rs:374-378`（`visible_for`）、`crates/tank_arena/src/protocol.rs`（`build_visible_events`）。
  - 必须保留：`tank_client` 的音效、爆炸烟尘、炮口火光与击杀播报直接由 `Battle::last_events()` 的 12 种权威 `SimEvent` 驱动；本地 AI 决策与客户端迷宫渲染严格遵守潜伏隐形雷（`opacity <= 0.0`）不可见规则（仅调试 `P` 键允许本地沙盒查看探针）。
- [x] **`T3` `SeatRole::BotBridge` 外部 SDK Bot 同房对战与大厅/涂装兼容**
  - 源码坐标：`crates/tank_net/src/lib.rs:44-49`、`crates/tank_server/src/room.rs:678-683, 1369-1373`、`crates/tank_arena/src/connect.rs`、`web/sprites4399.js:91-100`。
  - 必须保留：外部通过 `tank_arena connect` 连入房间的 `SeatRole::BotBridge` 席位在大厅正确显示连接/准备状态与 Bot 标签、计入 AI 席位掩码，且**绝不误套 Laika 专属深灰涂装**（非 `laika*` 命名的 Bot 正常使用鲜明槽位色或队伍色）。
- [x] **`T4` 队内自由文字扩展协议底层收发与回放记录打通（UI 气泡展示留待 `T7`）**
  - 源码坐标：`crates/tank_net/src/lib.rs:894-1103`（`NetTeamMsg`、`encode_client_input_ext`、`decode_server_msg_ext`）、`crates/tank_core/src/replay.rs:59-87, 107, 258-266, 685-698`（`sanitize_team_msg`、`ReplayActionKind::TeamSay`、`RoundRecorder::record_team_say`）。
  - 必须在 `T6` 完成底层升级：将联机客户端输入编码与广播解码从旧 `tank_wasm` 的 `*_with_mouse` 一步升级为 **`encode_client_input_ext` 与 `decode_server_msg_ext`**，在 `tank_client` 中维护待发 `pending_say: Option<String>`（遵守 64 字符 / 256 UTF-8 字节清洗与 5-tick 冷却）及已收到的 `Vec<NetTeamMsg>` 环形缓冲，同时在 `.ttrep` v2 回放加载时保留 `TeamSay` 动作不报错（网页端聊天气泡/输入框视觉排版留待 `T7` 再做，不在 `T6` 夹带）。

### 3.2 回放持久化、Mod 热切换与资源管线

- [x] **`.ttrep` v2 回放自动保存（最近 100 局滚动保留）、断网待传补传与拖拽导入导出**
  - 源码坐标：`web/app.js:2590-2612, 3585-3732, 3841-3990`、`crates/tank_wasm/src/runtime.rs:59-95, 248-262`、`crates/tank_server/src/http.rs:288-323, 445-460, 764-830`、`crates/tank_server/src/telemetry.rs:14, 27-87`（`MAX_AUTO_REPLAY_FILES = 100`）。
  - 必须保留：
    1. 本地每局结束（` >= 1` tick）及重开/切模式/关页面（`beforeunload` `keepalive` / `sendBeacon` 刷盘，满 `25` ticks = 1.0 秒以上部分局）自动由 `RoundRecorder` 导出 `.ttrep` v2 并上传 `POST /api/replays/save?tag=...`，服务端自动滚动保留最近 **100** 份录像；
    2. 上传完成前暂存待传队列，若关闭页面或离线失败，下次启动自动补传；
    3. 支持 `GET /api/replays` 在线列表（含 `[本机]` 自动录像与 `sample_replays/` 精选录像）、本地文件选择器导入、将 `.ttrep` 直接拖入画布即刻播放，以及将当前回放/刚打完的对局导出下载为 `.ttrep` 文件。
- [x] **Mod 皮肤包 / 音效包 / 特效包动态发现、热切换与缺失资源逐项回退**
  - 源码坐标：`web/js/mods.js:1-245`、`web/sprites4399.js:411-500`、`web/js/audio.js:140-215, 271-282`、`web/vfx4399.js:295-390`、`crates/tank_server/src/http.rs:387-414, 462-485`、`crates/tank_server/src/mods.rs`。
  - 必须保留：启动及点击「刷新扫描」时请求 `GET /api/mods` 发现 `mods/skins/*`、`mods/sounds/*`、`mods/vfx/*`（2026-12-14 已去掉，新版从未读取）与 `mods/bots/*`；内置默认资源从 `/assets/skins` 与 `/assets/sounds` 加载；切换皮肤包或音效包时**叠加在 `4399_original` 默认清单之上**（局部 Mod 包缺失任意单张贴图或单条音频，或自定义音频解码失败时，自动逐项回退原版 4399 资源绝不报错静音/黑块）；静态无服务端托管时平滑降级为内置经典包。

### 3.3 鼠标、移动端触屏、输入法、Web Audio 解锁与 `tank_desktop.exe` 落盘

- [x] **真人专属原版 4399 经典鼠标 360° 瞄准与拴绳准星（严禁泄露给任何 Bot）**
  - 源码坐标：`web/js/mouse_control.js:1-434`、`web/app.js:2255-2280, 2764-2810, 4156-4207`、`crates/tank_core/src/battle.rs:1009-1025`、`crates/tank_core/src/tank.rs`（`CLASSIC_MOUSE_DEADZONE = 60.0`）。
  - 必须保留：
    1. 支持 `关闭`、`4399 原版经典瞬转（默认开启时样式：mode = 1，车体 360° 瞬转直指光标、距离 > 60px 直行前进、贴墙丝滑摆炮、左键开火、遥控导弹瞬转跟光标）` 与“公平”（mode = 2，用户 12-15 改：10°/tick 量化转向 + 45° 油门锥，不倒车，遥控导弹用左右键按原版转速转，只发 5 个键）；三人同屏模式鼠标固定操控 P3；
    2. 启用且光标在画布内且未开弹窗时隐藏系统指针，按原版 `GameTank.swf` 绘制光标十字 `scopeCross` 与 60px 拴绳圆环 `scopeCircle`（仅公平模式 `> 60px` 会前进时切高亮帧 2）；
    3. **公平边界**：鼠标瞄准坐标仅允许绑定本地真人操控槽位（单机真人槽、联机 `SeatRole::Human` 本人槽、回放残局接管槽），AI 槽位一律传 `None`。
- [x] **移动端触屏操控全套体验（单摇杆双模式 + 独立防丢帧开火 + 键位编辑器 + 横竖屏/安全区/软键盘避让）**
  - 源码坐标：`web/app.js:42-73, 432-1088, 2289-2327, 2870-2993`、`web/index.html:1-120`（`viewport-fit=cover`、`env(safe-area-inset-*)`、`body.force-landscape`）。
  - 必须保留：
    1. 触屏设备（`pointer: coarse` 且 `hover: none`）自动启用触控层，桌面端默认隐藏且可手动开关；
    2. 敏捷单摇杆转换为合法 5-bit `TankInput`：内圈轻推（`0.14 <= mag < 0.36`）纯原地精准转向不误撞墙；外圈推满只有两种（用户 12-15）：**`classic_mouse` 灵活**（瞬间转向）与 **`heading` 公平**（按原版转速把车头转向摇杆，`<= 55°` 才前进，永不倒车）；旧设置 `smart` 读作 `heading`；操控遥控导弹时自动切换左右偏航导引；支持左侧半屏按下即生成的**悬浮摇杆**开关；
    3. 多点触控独立开火大按钮：带 `fireTapPending` 1-tick 轻点锁存（确保手指快戳绝不漏枪，同时对接 9 连点边沿队列）与轻量触觉震动反馈；
    4. 可视化键位拖拽与独立缩放编辑器：支持拖拽摇杆与开火键百分比位置、独立调节摇杆大小（`60%~160%`）、开火键大小（`60%~160%`）、侧栏按钮大小（`65%~150%`）与透明度（`30%~100%`），**横屏与竖屏各自独立保存布局**；编辑状态下屏蔽开火与行驶；
    5. 一键横竖屏切换：Android 浏览器优先尝试全屏 + `screen.orientation.lock('landscape')`（280ms 超时保护），微信 / QQ / 内置浏览器 / iOS Safari 自动秒切 CSS `90°` 软横屏（`body.force-landscape`）并同步完成指针坐标逆旋转换算（`viewportToAppPoint`）；
    6. 刘海屏 / 灵动岛 `env(safe-area-inset-top/right/bottom/left)` 四边安全区避让，以及唤起移动端软键盘输入文字时自动将输入框/弹窗滚动至可视区（`visualViewport` 避让）不遮挡正在编辑的字段。
- [x] **透明锚定真实可聚焦 `<input>` 支持中文输入法（IME）与剪贴板粘贴/复制**
  - 源码坐标：`web/app.js:670, 687-691, 1429-1456, 3260-3301`、`docs/ROADMAP.md` §六.4 约束 ④。
  - 必须实现并保留：所有文本输入项（联机服务器地址、房间号、玩家昵称、后续队聊框）点击聚焦时由真实透明 `<input>` 承接键盘与剪贴板事件；组词期间（`isComposing`）绝不误触发 `WASD / R / B / Space / Esc` 游戏快捷键；完整支持中文输入法候选词上屏、手机长按粘贴、`Ctrl+V` 粘贴房间号/WS 地址、URL `?tab=online&room=...&name=...&ws=...` 参数自动填入以及「复制邀请链接」（`navigator.clipboard.writeText` + `execCommand('copy')` 双回退）。
- [x] **iOS / 移动端首次用户手势 Web Audio 解锁与切后台/锁屏返回自动恢复**
  - 源码坐标：`web/js/audio.js:217-250`、`web/app.js:669, 753, 807, 2102-2105`。
  - 必须保留并增强：在任意首次用户手势（`pointerdown` / `touchstart` / `keydown` / `click`）中惰性创建并 `resume()` `AudioContext`（兼容 `webkitAudioContext`），异步解码缓存音频（拷贝 `ArrayBuffer.slice(0)` 防止 detach 丢失原始缓冲）；**并新增监听 `document.visibilitychange` 与 `window.focus`**，当手机锁屏、切微信后台或来电打断导致 `AudioContext` 变为 `suspended` / `interrupted` 时，返回页面首次交互自动重新 `resume()` 恢复声音。
- [x] **`tank_desktop.exe`（WebView2 `127.0.0.1:0` 随机端口）本地 HTTP 确认落盘保存配置与回放**
  - 源码坐标：`crates/tank_desktop/src/main.rs:31, 39-51, 492-504`、`crates/tank_server/src/http.rs:288-323`、`docs/ROADMAP.md` §六.4 约束 ⑤。
  - 必须保留并升级：
    1. 保留 `tank_desktop.exe` 注入的 `window.__TANK_DESKTOP__ = true` 与 `window.ipc.postMessage('toggle_fullscreen' | 'exit' | 'set_title:...')` 原生窗口桥接（桌面壳点全屏走原生无边框全屏而非网页 DOM 全屏）；
    2. 因 `tank_desktop.exe` 默认绑定 `127.0.0.1:0`（每次启动端口随机变化，`localStorage` 随 origin 改变而清空），必须由内嵌 `tank_server` 提供本地配置读写 HTTP 接口（如 `GET / POST /api/preferences` 落盘到 `<repo_root>/logs/preferences.json` 或用户配置路径，与既有 `POST /api/replays/save` 落盘 `<repo_root>/replays/` 配套），前端保存键位、帧率、音量、鼠标开关、已选 Mod 包及录像时**收到 HTTP `200 {"ok":true}` 确认落盘成功**，保证关闭 `tank_desktop.exe` 重开新随机端口后所有设置与最近 100 局录像 100% 完好保留。

---

## 四、`2af1767 → 6a10d01` 核心接口变更对照表（移植避坑指南）

> 从 `2af1767:crates/tank_debug_app` 往 `6a10d01` 的 `crates/tank_client` 搬迁代码时，底层 `tank_core`、`tank_net`、`tank_ai`、`tank_arena` 与 `tank_server` 共发生 **12 处关键接口与语义变更**。移植时严禁按 `2af1767` 旧签名硬套，请逐条对照下表：

| 序号 | 所属模块 | `2af1767` 旧接口 / 旧假设（`tank_debug_app`） | `6a10d01` 现行接口 / 现行契约 | 移植避坑要点 |
| :--- | :--- | :--- | :--- | :--- |
| **1** | `tank_core::config` | `MAX_TANKS = 16`，菜单允许开 16 车乱斗（`menus.rs`） | `MAX_TANKS = 16`（仅内部数组/旧录像解码容量）+ 新增 **`MAX_PLAYABLE_TANKS = 8`**（`config.rs:16-18`） | `tank_client` 房间构建器、联机席位选择与 HUD 卡片人数上限统一钳制在 `2..=MAX_PLAYABLE_TANKS (8)`；仅回放解码保留读取历史 `<=16` 车旧 `.ttrep` 的兼容能力。 |
| **2** | `tank_core::battle` & `snapshot` | `tanks.len() == 6` 且无 `custom_teams` 时被隐式当成 `3v3`（`id >= 3` 分队），且 `same_team` 对 6 车局免友伤 | **已删除全部 `tanks.len() == 6` 隐式 3v3 分支**（`snapshot.rs:230-242`、`battle.rs:895-907`）；`battle::same_team` 恒返回 `false`（**全友伤**，`battle.rs:1322-1331`） | 移植 `menus.rs`、`hud.rs`、`render.rs`、`spectator_hud.rs` 时，**搜出并删掉所有 `tank_count == 6` 隐式 3v3 判断**！3v3 现必须显式调用 `battle.set_custom_teams(&[0,0,0,1,1,1])`；切回混战调 `battle.clear_custom_teams()`；渲染与结算横幅只认 `snapshot.team_of(id)`。 |
| **3** | `tank_core::Battle`（鼠标与查询） | 无经典鼠标接口；`set_remote_aim` 直接存 `f64`；无 `clear_custom_teams` / `settings` / `first_crate_wave_done` | 新增 **`Battle::set_mouse_aim(id, Option<Point>)`**（`battle.rs:1019`）、`clear_custom_teams()`（`L886`）、`settings()`（`L937`）、`first_crate_wave_done()`（`L946`）、`projectile_ticks_left()`（`L1034`）；`set_mouse_aim` / `set_remote_aim` 入口统一量化为 `f32` | 经典鼠标 `mode = 1` 同时调 `set_mouse_aim(id, Some(p))` 与 `set_remote_aim(id, Some(p))`；新版鼠标 `mode = 2` 设 `set_mouse_aim(id, None)` + `set_remote_aim(id, Some(p))`；关闭或 AI 槽位两者均传 `None`（对齐 `tank_wasm/src/runtime.rs:1266-1290`）。 |
| **4** | `tank_core::Battle`（出生/扳机/乱斗） | 出生角 `rng.rand_01() * 360.0`；普通弹满仓仍锁 `trigger_pressed`；乱斗刷箱客户端各自计数 | 出生角对齐原版 36 档 `10°` 整倍数（`battle.rs:617`）；普通弹满仓不锁扳机（`L1242`）；新增 **`BRAWL_CRATE_INTERVAL_TICKS = 50`** | 本地乱斗模式必须等 `battle.first_crate_wave_done() == true` 后再开始按 `BRAWL_CRATE_INTERVAL_TICKS (50)` 间隔调 `debug_spawn_crate()`，且无论返回 `true/false` 都必须记入 `RoundRecorder::record_post_brawl_crate()`（见 `runtime.rs:263-282`），否则回放 RNG 必失步！ |
| **5** | `tank_core::SimEvent` | 仅 `Kill`、`Detonated` 2 种变体；音效与爆炸粒子靠前后快照对比猜测 | 扩充至 **12 种变体**（`battle.rs:159-210`）：新增 `WeaponFired`、`BulletBounced`、`BulletExpired`、`CrateSpawned`、`CrateLanded`、`CratePicked`、`MineSettled`、`MineArmed`、`ShieldHit`、`ToroChargeStart` | 移植 `audio.rs`（`SoundTracker`）与 `vfx.rs` 时，优先消费 `battle.last_events()`（参考 `tank_wasm/src/tracker.rs:386-482`），仅保留加特林电机持续态、导弹距离 ping、地雷潜伏激活/倒计时、蛮牛撞墙、死光喷发与特殊弹反弹的帧间状态跟踪，消除旧版启发式漏音。 |
| **6** | `tank_core::replay`（`.ttrep` v1 → v2） | 手工构造 10 字段 `TtrepReplay` v1；`replay_player.rs` 手写 `new_random_round` + `step_into` | `TtrepReplay` 新增 **`initial_state: Option<Vec<u8>>`** 与 **`tick_actions: Vec<ReplayTickAction>`**（8 种动作含 `MouseAim` / `BrawlSpawnCrate` / `TeamSay`），新增 **`RoundRecorder`**、`replay.build_battle()`、`replay.step_replay_tick(...)`（`replay.rs:90-290, 587-740`） | 移植 `replay_player.rs` 时：**用 `replay.build_battle()` 建初局，用 `replay.step_replay_tick(&mut battle, tick_idx, &mut inputs_buf, &mut hits_buf)` 步进每一帧**；本地录制全部改用 `RoundRecorder`，天然兼容 v1 旧录像与 v2 含鼠标/自由编队/乱斗/队聊的新录像。 |
| **7** | `tank_net`（大厅编队与 `T0.5`） | `LobbySeat` 无 `team` 字段；`HostAction` 无 `SetTeams` | `LobbySeat` 新增 **`pub team: Option<u8>`**（`tank_net/src/lib.rs:112`）；`HostAction` 新增 **`SetTeams { len: u8, teams: [u8; 8] }`**（`L143`） | 服务端 `Room` 按**当前 `occupied` 在座顺序**消费 `SetTeams`（`room.rs:1301-1313`），且开局有 `custom_teams` 或 `brawl_mode` 时会在 `MatchStart` 后紧跟一帧 `ServerMsg::StateSnapshot`（`room.rs:1212-1216`）。客户端必须等席位全部入座回显后再发 `SetTeams`、核对回显后再发 `StartMatch`。 |
| **8** | `tank_net`（鼠标与 `T4` 队聊线缆） | 直接调 `ClientMsg::InputTick.encode()` 与 `ServerMsg::decode()` | 新增向后兼容帧尾扩展 **`encode_client_input_ext`** 与 **`decode_server_msg_ext`**（`tank_net/src/lib.rs:906-1103`），同时携带 `Option<MouseAimInput>` 与队内短消息 `NetTeamMsg` | 移植 `net_client.rs` 时一步到位使用 `encode_client_input_ext(tick, input_byte, checksum, mouse, say)` 与 `decode_server_msg_ext(raw)`；注意客户端 `InputTick.tick` 与每 64 帧附带的 `client_checksum` 对应**当前已完成步进的 `battle.tick()`**（对齐 `runtime.rs:561-565`）。 |
| **9** | `tank_net::SeatRole` | 仅识别 `Human` / `ServerLaika` / `Spectator` | `SeatRole::BotBridge`（`= 1`）广泛用于服务端高阶 AI 席位与 `T3` `tank_arena connect` 外部接入 Bot（`room.rs:1369-1373`） | 大厅席位列表须为 `BotBridge` 显示 AI/外部 Bot 标识并计入 `ai_mask`；涂装判定必须先看 `team_of`，混战下仅名字以 `laika` 开头才用深灰，防止 `BotBridge` 席位全变灰色。 |
| **10** | 高阶 AI 承载方式（`bot_pool.rs`） | `tank_debug_app/src/bot_pool.rs` 用本地 OS 线程 + `std::process::Command` 拉起 Python 子进程 | WASM 沙箱无子进程；本地 WASM 直接跑 `tank_ai::LaikaBot`，高阶性格（`EmbeddedBotKind` 内置免 Python 回退 + Python/社区脚本）与外部 Bot 由 `tank_server`（含 `tank_desktop` 内嵌服）承载 | **不移植 `bot_pool.rs` 的 OS 线程与子进程代码**；在 `tank_client` 中像 `web/app.js:1983-2058` 一样自动路由：全 Laika 阵容走本地零延迟 `Battle`，含 Master/Sniper/Rusher/Trapper/社区 Bot 阵容走 WebSocket 自动建房并进入 `T0.5` 回显开局状态机。 |
| **11** | `tank_core::rules` & `sim` + `LaikaBot` | 无 `tank_core::rules` / `sim`；`LaikaBot` 无 `known_mines_count` | 新增 `tank_core::rules`（权威武器/物理参数表）、`tank_core::sim`；`LaikaBot` 保留 `status()` / `thought()` 并新增 `known_mines_count()`（`tank_ai/src/lib.rs:94-104`） | 本地对局与残局接管可直接从 `LaikaBot::thought()` 提取实时中文战术短语喂给透标头顶名牌第 2 行，无需额外字符串拼凑。 |
| **12** | 迷宫底图缓存键 `ArenaKey` | `render.rs:48-53` 仅比较 `(round, dimensions, wall_count, scene_size)` | 必须包含**全量 `wall_segments()` 坐标内容哈希** + 物理尺寸 + 缩放 + `(ox, oy)`（`hud_renderer.js:1327-1371`、`ROADMAP.md` §六.4 约束 ③） | 在 `tank_client` / `tank_web` 中对 `snapshot.wall_segments()` 全部线段端点做 64 位 FNV-1a 哈希写入 `ArenaKey`，彻底根除同回合号切回放/重同步时的旧迷宫残影。 |

---

## 五、有意变化、明确不做与原生依赖替换表

### 5.1 有意变化与原生依赖替换对照表

| 领域 | 当年原生桌面端（`main@2af1767`）做法 | 新 `tank_client` + `tank_web`（`T6`）替换方案 | 变更性质说明 |
| :--- | :--- | :--- | :--- |
| **中文字体渲染** | `ui_font.rs:1-95` 硬编码探测 `C:\Windows\Fonts\msyh.ttc` / 苹方 / Noto 磁盘路径，`ab_glyph` CPU 逐字光栅化，找不到文件回退 `font8x8`（中文变方块） | 直接交给浏览器 `CanvasRenderingContext2d` 系统字体栈（`"Microsoft YaHei", "PingFang SC", "Noto Sans CJK SC", system-ui, sans-serif`）按真实 DPR 矢量栅格化，配合宽度测量 LRU 缓存 | **有意升级**：零字体文件体积（省数 MB）、全平台中文清晰锐利、彻底消除缺字体方块乱码。 |
| **窗口与 2D 光栅化** | `minifb` 创建原生窗口，CPU 每帧向 `Vec<u32>` 像素缓冲软光栅画线/混色后整帧提交 | `tank_client` 通过 `Painter` 接口绘制，`tank_web` 直接调浏览器硬件加速 Canvas 2D + 离屏 `HtmlCanvasElement` 图块贴图（`render_png.rs` 开发自查才用 `tiny-skia`，不做二进制指令流） | **架构替换**：充分利用手机/电脑 GPU 合成，满足电脑 `≤ 4ms`、手机 `≤ 8ms` 硬指标。 |
| **音频混音输出** | `audio.rs` 在 Windows 调 `winmm.dll`（`waveOutOpen` / `waveOutWrite`）加独立音频 OS 线程做 PCM 软混音 | `SoundTracker` 纯 Rust 状态机保留在 `tank_client`；音频解码与发声由 `tank_web` 调浏览器 **Web Audio API**（`AudioBufferSourceNode` + `GainNode` + `DynamicsCompressorNode`）执行 | **原生依赖替换**：跨 Windows / macOS / Android / iOS / WebView2 统一发声，支持音效 Mod 包热切换与首次手势解锁。 |
| **WebSocket 网络层** | `net_client.rs` 用 `tungstenite` 阻塞 TCP 套接口 + 2 个 `std::thread` 收发线程 + `mpsc` 通道 | `tank_client` 保留纯状态机与 `tank_net` 二进制编解码；连接收发由 `tank_web` 绑定 `web_sys::WebSocket`（`BinaryType::Arraybuffer`）回调驱动 | **原生依赖替换**：零线程阻塞，完全契合 `wasm32-unknown-unknown` 单线程事件循环。 |
| **时钟与主循环节拍** | `std::time::Instant::now()` + `std::thread::sleep` 自旋帧率控制（在 `wasm32-unknown-unknown` 上直接 `Instant::now()` 会 panic） | 严禁在 `tank_client` / `tank_web` 调 `std::time::Instant`；统一由 `requestAnimationFrame(now_ms: f64)` 注入单调毫秒时间戳驱动 40ms 累加器与帧率分频 | **平台红线替换**：避免 `wasm32` 运行时 panic，支持 60/90/120/144Hz 原生自适应高刷。 |
| **文件读写与持久化** | 直接调 `std::fs` 读写本地 `replays/` 与配置文件 | 浏览器文件拖拽 / `<input type="file">` / Blob 下载；自动录像与偏好设置在连接本地/内嵌 `tank_server` 时走 **HTTP API 确认落盘**，纯静态离线回退 `localStorage` | **跨端统一持久化**：同时兼顾纯网页部署与 `tank_desktop.exe` 随机端口重启不丢数据。 |
| **移动端触屏操控** | 桌面端仅支持物理键盘，无触屏层 | 保留并移植进 `tank_client` + `tank_web`：敏捷单摇杆（`smart` / `heading` + 悬浮生成）+ 独立开火键 + 键位拖拽缩放编辑器 + 一键横竖屏 + 刘海屏安全区避让 | **有意交互偏差**（已在 `ROADMAP.md` §六.1 拍板）：手机/平板玩家唯一操控入口，桌面端默认隐藏不干扰纯 4399 画面。 |
| **真人鼠标瞄准** | `2af1767` 时尚未移植原版 Flash `mouseTank` | 保留 `6a10d01` 已对齐原版 `GameTank.swf` 的经典 360° 瞬转鼠标 + 新版 120px 智能倒车鼠标 + 60px 拴绳准星（仅限真人席位） | **原版能力补完**：属于原版 4399 `GameTank.swf` 自带操控方式，完整迁入纯 Rust 客户端。 |

### 5.2 明确不做清单（防范围蔓延边界）

- [x] **明确不做 PWA / 装到主屏**：不添加 `manifest.webmanifest`、不写 `Service Worker` 离线缓存脚本（防止开发与开服更新时缓存旧 `.wasm` 引发联机校验和失步）。
- [x] **明确不恢复任何原生平台专属依赖进 WASM 链路**：`tank_client` 与 `tank_web` 的 `Cargo.toml` 严禁引入 `minifb`、`tungstenite`、`tokio`、`winmm`、OS 线程 `std::thread::spawn`、`std::process::Command` 或 `std::time::Instant`。
- [x] **明确不引入前端重框架或 npm 打包链**：不引入 React / Vue / Svelte / PixiJS / Three.js，不引入 `egui` / `iced` / `bevy` 等重型 Rust GUI 框架，保持 `wasm-bindgen` 产出的极简胶水 + 单 `<canvas>` 零 npm 依赖直出。
- [x] **明确不在 `T6` 夹带 `T7` 的新 HUD / 队聊 UI 改版**：`T6` 的唯一视觉目标是**忠实恢复 `2af1767` 浅色 4399 经典画面、菜单与手感并保住 `6a10d01` 既有功能**；8 人大乱斗新卡片排版、队内自由文字聊天气泡/快捷短语面板、观战多视角升级全部留待 `T7` 在纯 Rust `tank_client` 底座稳定后再做。
- [x] **明确不改动 `tank_core` 确定性物理与 `tank_net` 线缆格式**：`T6` 不破坏任何既有 `.ttrep` v1/v2 回放比特一致性，也不破坏与 `tank_server` / `tank_arena connect` 的联机互操作。

---

## 六、`T6.7` 全设备终验与切默认打勾总表

> `T6.7` 收口时必须按 **「6.1 功能终验 → 6.2 性能与体积达标 → 6.3 全设备实测矩阵 → 6.4 先切默认再删旧 JS」** 四步顺序逐项打勾。任一项未打勾前，严禁删除旧 JS 入口。

### 6.1 核心功能与手感终验清单

- [x] **浅色 4399 视觉一致性**：通过 `examples/render_png.rs` 导出开局迷宫、4-Tab 悬浮菜单、特殊武器激战、回放底栏、回合结算横幅等 8 场景双分辨率自查 PNG，并由浏览器真实 DPR 实机核对：纯白背景 `#FFFFFF`、浅灰地板 `#E6E6E6`、深灰方头墙 `#4D4D4D`、1px 纯黑外框无白缝、19 色坦克染色与全套炮塔帧无黑边无模糊。
- [x] **按键手感与连点零丢枪**：快速 9 连敲开火键全部按序击发不合并、轻点转向不吞帧、按住方向键重开回合/开关弹窗无幽灵自走、切窗口失焦自动松键并在恢复按键时零死锁、沙盒 `1~8 / 9 / 0 / C` 与全局热键 `Esc / R / B / U / F4 / L / V / P` 全部生效。
- [x] **全武器 VFX 与 31 种音效对位**：普通弹、反射激光（含瞄准虚线）、破片炸弹、加特林（预热/扫射/收枪余转）、追踪导弹（BFS 格距变频提示音 + 目标色尾烟）、遥控导弹（天线扇形雷达波 + 38-tick 信号音）、死光炮（11 帧充能 + 滚动波形光柱 + 墙体电弧）、隐形地雷（潜伏完全隐形 + 踩雷闪烁警示环）、能量护盾（预烘波纹 + 六边形蜂窝受击 + 50 火花）、蛮牛冲锋（蓄力鼻息高亮 + 残影拖尾）及坦克阵亡（10 烟 + 8 碰墙残骸 + 整数像素屏震）逐一核对通过。
- [x] **2～8 人自由编队、全友伤与 `T0.5` 多 Bot/联机开局**：本地全 Laika 2～8 人秒开；含 Master/Sniper/Rusher/Trapper 的多阵营阵容通过 `T0.5` 双阶段 `LobbyUpdate` 回显确认状态机校验零漏人、零错队、零抢跑失败；联机 `SeatRole::BotBridge` 外部 Bot 同房对战正常、新旧页面同房校验和 `0 不同步`、断线重连与手动快照恢复正常；`T4` `encode_client_input_ext / decode_server_msg_ext` 收发通路单测通过。
- [x] **鼠标、触屏、中文输入法与粘贴**：真人槽位经典 360° 鼠标与新版 120px 智能倒车鼠标手感顺滑、60px 拴绳准星正常；手机单摇杆（`smart` / `heading` / 悬浮）与独立开火键多点触控不冲突、键位拖拽缩放横竖屏分别保存；透明 `<input>` 中文拼音组词不误触快捷键、`Ctrl+V` 与手机长按粘贴房间号/昵称/地址正常、复制邀请链接正常（真机主观手感待用户试玩确认）。
- [x] **回放工坊、残局接管与 Mod 热切换**：本地与联机对局结束自动保存 `.ttrep` v2（服务端滚动保留最近 100 局），拖入/导入 `.ttrep` v1 与 v2 均可播放，五档变速、百帧关键帧拖拽跳帧、击杀红点刻度、`G` 残局接管与 `Backspace` 比特级退回原片正常；`/api/mods` 皮肤包/音效包切换与缺项回退原版正常。

### 6.2 性能与体积硬指标合格线

- [x] **桌面端单帧绘制耗时 `≤ 4.0 ms`**（`i5-10210U` 核显 `1920×1079` `1.5x` DPR 实测 `2.54 ms`，`2880×1620` 实测均值 `2.53~2.97 ms`、`P95 = 3.40 ms <= 4.0 ms`）。
- [x] **移动端单帧绘制耗时 `≤ 8.0 ms` 且稳 `60 fps`**（Redmi K50 横屏 `2.0x` DPR 实测 `120.1 FPS / 4.47 ms`，原生 2K `3.50x` DPR `3098×1113` 实测 `119.6 FPS / 4.70 ms <= 8.0 ms`）。
- [x] **移动端连续 5 分钟激战稳定性**：Redmi K50 8 车乱斗连续运行 **5 分 42 秒**（`114.3 -> 120.1 FPS`，`33.2°C` 无热降频，验证烟云与护盾均命中离屏预烘图块缓存，零每帧 `createRadialGradient` 分配）。
- [x] **40ms Tick 与渲染帧零 JSON 序列化验证**：确认运行期主循环与输入事件跨 WASM 边界零 `JSON.parse` / `serde_json` 调用。
- [x] **WASM 产物体积基线记录**（构建 Release 产物实测数值）：
  - `tank_web_bg.wasm` 原始未压缩体积：**`1,634.11 KB`（`1,634,111 B` / `1,595.81 KiB`）**；
  - `tank_web_bg.wasm` `gzip -9` 压缩后传输体积：**`594.82 KB`（`594,818 B` / `580.88 KiB`）**；
  - 首屏静态资源总请求体积（`play.html` `2.00 KB` + `tank_web.js` `60.30 KB` + `tank_web_bg.wasm` `1,634.11 KB`，不含按需解码音频）：原始 **`1,696.42 KB`** / `gzip -9` **`606.09 KB`（`591.88 KiB`）**。

### 6.3 全设备与全浏览器实测打勾矩阵

- [x] **Windows 桌面浏览器 — Chrome / Chromium（最新版）**：默认根入口 `/` 跑通 1v1 / 8P 自由编队 / 联机 / 经典鼠标 / 中文输入法粘贴 / `.ttrep` 回放残局接管 / 桌面端默认自动隐藏触屏层 / 帧耗时 `2.53~2.97 ms ≤ 4ms`。
- [ ] **Windows 桌面浏览器 — Edge（最新版）**：全流程对局、Web Audio 音效与全屏切换验证通过。
- [ ] **Windows 桌面浏览器 — Firefox（最新版）**：Canvas 2D 离屏染色/预烘贴图、高 DPR 缩放、WebSocket 二进制帧与剪贴板兼容验证通过。
- [ ] **`tank_desktop.exe`（Windows WebView2 桌面壳，`127.0.0.1:0` 随机端口）**：
  - 验证 `window.ipc` 原生无边框全屏切换、退出与窗口标题同步正常；
  - 修改音量/帧率/鼠标模式/键位/Mod 选择并打完 2 局自动保存录像后，**彻底关闭 `tank_desktop.exe` 再重新启动（新随机端口）**，核实所有偏好设置与刚录制的 `.ttrep` 回放 100% 从本地磁盘恢复。
- [x] **旧电脑 / 核显轻薄本（如 `i5-10210U` 集显 1080p 125%/150% 系统缩放）**：8 车乱斗满特效稳定 `60 fps`（实测 `2.54 ms`），CPU 占用平稳，系统缩放下文字与 1px 迷宫黑框清晰锐利。
- [ ] **Android 手机 — Chrome（及微信/内置 WebView 软横屏）**：首次触屏解锁音效、切后台再切回声音自动恢复、一键原生横屏锁定与微信内 CSS `90°` 软横屏触控坐标对齐、单摇杆+开火多指操控、软键盘弹起不挡输入框、连续 5 分钟 8 车乱斗不掉帧。
- [ ] **iOS（iPhone / iPad）— Safari**：首次手势 `webkitAudioContext` 解锁与锁屏恢复、`viewport-fit=cover` 灵动岛/底部横条 `safe-area-inset-*` 避让、CSS 软横屏旋转、中文九宫格/全键盘输入法不串键、长按粘贴邀请房间号正常。
- [ ] **macOS — Safari**：Retina `2x` DPR 舞台与系统苹方中文字体渲染、触控板/鼠标瞄准、Web Audio 压缩器混音与回放拖拽导入导出正常。

### 6.4 分步切默认、回退观察与删旧 JS 收口步骤

- [x] **第 1 步（并行共存期，`T6.2 ~ T6.6`）**：保持默认 `web/index.html` 仍可运行旧 `web/app.js`，新 `tank_web` 通过独立预览入口 `/play.html`（桌面壳 `--play`）并行开发与逐项对拍，随时可在同一浏览器双开新旧页面同房对战对比手感与像素细节。
- [x] **第 2 步（切换默认入口，`T6.7a`）**：将 `web/index.html` 默认入口正式切换至纯 Rust `tank_web`（保留 `web/play.html` 别名兼容），`tank_desktop.exe` 默认 `/` 直进纯 Rust 前端，完整跑通全工作区单测与浏览器默认入口验证。
- [x] **第 3 步（物理删除旧 JS 与过渡 `tank_wasm`，`T6.7b` 终态收口）**：按用户“先直接把规划的东西全做完再统一测”指令，物理删除全部旧前端 JS/CSS/WASM 与过渡桥接 crate：
  - 已删除 `web/app.js`、`web/sprites4399.js`、`web/vfx4399.js`、`web/style.css`、`web/tank_wasm.wasm`、`web/js/hud_renderer.js`、`web/js/audio.js`、`web/js/mods.js`、`web/js/mouse_control.js`；
  - 已从工作区移除过渡 C-ABI JSON 桥接包 `crates/tank_wasm`（已更新根 `Cargo.toml`、`tools/build_wasm.cmd` 与 `crates/tank_server/tests/integration.rs` 静态资源测试断言）；
  - 已重新执行全工作区 10 个 crate **294/294 单测（`-D warnings` 0 警告）** 与 `py -3 tools/e2e_smoke.py` 全过，确认整个前端仅剩 `crates/tank_client` + `crates/tank_web` 唯一真源（跨浏览器/真机主观手感留待用户统一试玩）。
