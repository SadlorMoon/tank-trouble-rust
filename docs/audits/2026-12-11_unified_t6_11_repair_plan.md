# 综合修复与原版还原执行方案（小克 `T6.11` + Dots 三份审计合集）

> [!IMPORTANT]
> **四份意见来源与去重基线**：
> 1. **小克意见（1 份）**：[ROADMAP.md](../docs/ROADMAP.md#L492-L526) `main@472387e` 新增的 **`T6.11` 审计小修**（5 项执行任务 + 4 条“这轮不做”备忘，`T6.8` 已复查通过）。
> 2. **Dots 意见 ①（原版真值基线）**：`4399《坦克动荡》：从原版 SWF 到实际画面的视觉拆解`（`99a7664` 五份原版 SWF + Flash Player 32 舞台/图层/素材合同）。
> 3. **Dots 意见 ②（全仓工程审计）**：[dots_audit_9a0cde1.md](./2026-12-11_dots_audit_9a0cde1.md)（`0 P0 / 6 P1 / 5 P2`，聚焦联机输入边沿、回放比特一致性、长局保存与混合输入）。
> 4. **Dots 意见 ③（特效与画面对照）**：[dots_vfx_compare_9a0cde1.md](./2026-12-11_dots_flash32_vs_9a0cde1_visual_audit.md)（`0 P0 / 4 P1 / 7 P2`，聚焦正式对局构图与侧栏遮挡、近墙误出烟、展台诚实度、经典底栏侧视坦克 HUD 与局部特效细节）。

---

## 一、明确红线与不改清单（防返工、防越界）

- **不还原 Laika 时间轴微表情**（按用户当面拍板：剔除 `Dots 视觉 P2-2`，保留现有 `laika/{idle,blink,growl,scoff}.png` 静态四态切换）。
- **保留全 Rust 前端架构与 `T6.10` 十项右侧原版 Flash 特效画法**（四份报告一致确认：不推倒渲染器，不退回左侧旧桌面端 `Desktop2af1767` 画法；旧画法仅留在 `?vfx=1` 左栏供对比，平时后台零开销）。
- **不画护盾地面 `8×8` 六边形蜂窝**（Dots 第 3 份报告已核实 `#271` 初始化门不通过直接 `return`、无默认可见画面证据，保持无蜂窝 + 双层径向剥离圆泡）。
- **已拍板产品决定（[DECISIONS.md](../docs/DECISIONS.md)）不倒车**：系统字体、60/90/120Hz 插值、真人专属无限角速鼠标与手机触屏摇杆、2～8 人自由编队全友伤、蛮牛扩大车头弹反区、平地行驶零坦克尾迹、未开放废案符号（电弹 `#216` / 流体 `#203..205`）不复活、`T4` 队聊网页显示与人类发言留待 `T7` 拍板。

---

## 二、分阶段合并修复清单（共 4 阶段 16 项，单主干 `main` 推进）

```mermaid
flowchart LR
  P1["阶段 1：物理指纹锁 + 联机/输入/回放/安全 (8 项)"] --> P2["阶段 2：正式局经典构图 + 侧栏防遮挡 + 侧视车底栏 (2 项)"]
  P2 --> P3["阶段 3：特效触发与细节校准 + 10 舞台展台对齐 (3 项)"]
  P3 --> P4["阶段 4：回放性能/工具链收口 + PC & K50 120Hz 复测 (3 项)"]
```

### 阶段 1：核心物理指纹锁 + 联机输入、回放精确性与本机接口安全（先立门禁再修核心链）

| 序号 | 对应来源 | 问题要点 | 具体改法与涉及文件 | 验收测试 |
|---|---|---|---|---|
| **1.1** | **小克 `T6.11-#2`** | 经典模式尚无钉死具体数值的“黄金哈希指纹测试” | 在 [crates/tank_core](../crates/tank_core)（或 `tank_parity`）新增经典指纹单测：将 `sample_replays/` 3 份回放中途关键拍与终局的 `state_checksum()` 钉死为常量，并新增 2 局固定种子+固定脚本覆盖全部 8 种武器/装备钉死结果值；先做“故意改坏 1 个物理常量 → 红灯 → 恢复绿灯”反向验证。 | 指纹单测通过；注释写明一旦失败必须停下报用户确认，严禁私改常数。 |
| **1.2** | **小克 `T6.11-#1`** | `SeatRole::BotBridge` 发 `MouseAimInput` 时服务端照收不误，可偷用真人瞬转 | 修改 [room.rs](../crates/tank_server/src/room.rs) 收 `InputTick` 与每拍组装输入两处：凡 `seat.role != SeatRole::Human` 一律剥离鼠标瞄准与遥控瞄准（置 `None`）。 | 单测：`BotBridge` 发 `MouseAimInput`，广播 `aim` 为空且转速不超过 5 键角速度。 |
| **1.3** | **Dots 工程 `P1-02`** | 联机真人短按开火与松开落在同一服务端 40ms 拍内时，被 `latest_input` 覆盖成 `0/0/0` 漏发 | 在 [room.rs](../crates/tank_server/src/room.rs) 仅对 `SeatRole::Human` 维护轻量有界开火边沿队列（移动与瞄准仍取最新值，**不给 Bot 或移动加 1 帧延迟**）：两拍间收到 `fire: 1 -> 0` 短按必在下一权威拍输出一次 `fire=1` 再自动松开；开菜单/失焦发显式中性包或断线时清空待发边沿。 | 真实回环 WS 单测：两拍间先开火再松开广播 `16 -> 0`；覆盖连点、长按、开菜单立停。 |
| **1.4** | **Dots 工程 `P1-01`** | 权威快照只纠正隐藏 RNG/刷箱状态而可见 `state_checksum` 相同时，未重锚定 `RoundRecorder` 导致导出回放分叉 | 修改 [net_client.rs](../crates/tank_client/src/net_client.rs) 低频 `StateSnapshot` 核对分支：用完整权威仿真字节 `Battle::to_state_bytes()`（不含纯视觉瞬态）判断是否一致；无差异周期快照仍 **0 切段**，一旦隐藏 RNG 有 1 字节差异即封存前段并以权威 `Battle` 重开 `RoundRecorder`。 | 固化 Dots `seed 78` 隐藏 RNG 纠偏单测：实战末态、权威末态与导出 `.ttrep` 重放末态三者一致；同态周期快照不切段。 |
| **1.5** | **Dots 工程 `P1-04`** | 单机局中切换“多刷道具（乱斗）”改了 `spread_spawns`，但 `.ttrep` v2 未记录，致末拍换局新出生位分叉 | 在 [replay.rs](../crates/tank_core/src/replay.rs) 新增向后兼容 v2 动作 `tag = 8`（`SetBrawlMode(bool)`），[session.rs](../crates/tank_client/src/session.rs) 局中切换乱斗时同步记入 `RoundRecorder`，回放同拍回放该规则变更（保持点开关即时生效，且旧 v1/v2 文件全兼容）。 | 固化 `seed 4399 / 7 / 78` 第 4 拍切乱斗自然打完单测：封存录像末拍与现场 `to_state_bytes()` 完全一致。 |
| **1.6** | **小克 `T6.11-#3` + Dots 工程 `P1-03`** | ① 本机回环接口未验 `Origin` 头（防同机浏览器跨站 POST）；② `>512 KiB` 合法长鼠标录像被静默丢弃；③ `403` 迁移 `outbox` 先删后写可能丢件 | ① [http.rs](../crates/tank_server/src/http.rs) 对 `/api/preferences` 与 `/api/replays/save` 校验 `Origin`：若带 `Origin` 则须匹配本服务 `127.0.0.1` / `localhost` / `[::1]` 对应端口，否则返 `403`；② [telemetry.rs](../crates/tank_server/src/telemetry.rs) 与 [play_shell.rs](../crates/tank_web/src/play_shell.rs) 将本机保存与会话内存环单回放上限放宽至 `4 MiB`（超浏览器 `localStorage` 配额时保在会话内存环供播放/下载并弹中文提示，绝不静默丢弃）；③ `403` 迁移 `outbox` 改为逐条确认落入本地环后再删对应 `digest`。 | 单测覆盖 `Origin: http://evil.example` 返 `403`、本机网页与 WebView2 随机端口 `200`、`560 KB` 鼠标长局保存/播放/导出及 `403` 半满配额不丢原件。 |
| **1.7** | **Dots 工程 `P1-05`** | 二合一触屏/外接指针混合设备上，停在画布内的旧鼠标指针覆盖触屏摇杆朝向 | 在 [session.rs](../crates/tank_client/src/session.rs) / [ui.rs](../crates/tank_client/src/ui.rs) / [play_shell.rs](../crates/tank_web/src/play_shell.rs) 增加每席 `ActiveAimSource` 仲裁：手指按住/推动触屏摇杆时强制摇杆优先并屏蔽合成鼠标；仅当真实物理鼠标发生位移或点击时才切回桌面鼠标（逻辑拍、120Hz 瞬时炮口与遥控弹共用同一裁决）。 | 固化 `seed 4399` 四组对照单测：旧鼠标停在 `328.265°` 不动时右推摇杆严格朝 `90°`，再真动鼠标立即恢复鼠标瞄准。 |
| **1.8** | **Dots 工程 `P1-06`** | 房主从服务端目录添加的子进程 `ModBot` 未走 `step_outcome` 与同队 `team_msgs`，队聊收发断路 | 修改 [room.rs](../crates/tank_server/src/room.rs) 内置子进程 Bot worker：改调 `step_outcome()` 回收 `(input, say)` 并接入同一套 64 字符清洗、5-tick 限频、同队广播与 `.ttrep` v2 `TeamSay`；构建观测时传入按该席位队伍过滤的 `team_msgs`。 | 同一个问答测试 Bot 在 `Arena`、外部 `BotBridge`、房间内置 `ModBot` 三条路径均能双向收发同队 `say` 且敌队 0 泄露。 |

---

### 阶段 2：正式对局经典构图、右侧栏防遮挡与经典 1P–3P 底栏侧视坦克 HUD

| 序号 | 对应来源 | 问题要点 | 具体改法与涉及文件 | 验收测试 |
|---|---|---|---|---|
| **2.1** | **Dots 视觉 `P1-2` + `P1-3` + 报告 ①** | `712×490` 下 `11×4` 短宽迷宫被垂直居中（顶墙 `y=79`，原版 `y=11`），且右侧 9 钮栏压住最右列走廊并截走鼠标点击 | ① **舞台上对齐构图**：在 [painter.rs](../crates/tank_client/src/painter.rs) / [render.rs](../crates/tank_client/src/render.rs) 按原版 `frame_53.as:1722-1737`（`712×490` 舞台内 `10px` 边距、`gameY = 10 + floor(S/16) + 1` 上对齐、水平居中，高图自适应不越底栏）定位战场，鼠标/触屏 `css_to_world` 同步走同一逆矩阵，保证 HUD 不随屏震抖动；<br>② **右侧快捷栏零遮挡**：在 [ui.rs](../crates/tank_client/src/ui.rs) 计算战场右侧空白宽度——宽屏空间充足时 9 钮栏停在场外右侧白边；`712×490` 或 4:3 等紧凑窗口空间不足时，对局中自动收起为底缘右下角紧凑「菜单 / 快捷」按钮（点开才浮出，平时对最右一列走廊 **0 遮挡、0 鼠标点击拦截**）。 | 实跑 Chromium `712×490` `/?seed=137&preset=2p&autostart=1`（`11×4`）：顶横墙位于 `y ≈ 11`，最右列完整可见且鼠标在最右列瞄准/开火不误触侧栏；同时核对 `8×8` 与窄高图。 |
| **2.2** | **Dots 视觉 `P2-1` + 报告 ①** | 经典 1P–3P 底栏目前是浅灰方卡 + 几何剪影小车，与原版纯白底 `Tank.swf #304` 立体斜侧视履带坦克差距明显 | 从仓库历史 `99a7664:gui_tank_original/swf/Assets/Tank.swf` 导出 `#304` 无饰件标准侧视坦克分层贴图（可染色底盘履带/炮塔层 + 黑边高光阴影层）放入 `local_assets/skins/4399_original/hud/` 并接入 [assets.rs](../crates/tank_client/src/assets.rs) 与 [hud.rs](../crates/tank_client/src/render/hud.rs)：经典 1P–3P 采用纯白底、原版对称坐标（`frame_53.as:1617-1677`）立体侧视染色坦克 + 系统字体大比分（轻量保留弹药点在侧坦下方低干扰处；4～8 人多人底栏保持不变；**Laika 头像保持现有静态四图不动**）。 | 导出并实拍 1P vs Laika、2P、3P 与 8P 截图核验底栏外观与 19 色/Laika 深灰染色。 |

---

### 阶段 3：特效触发精度、局部细节校准与 `/?vfx=1` 十舞台诚实对齐（不改已定稿画法）

| 序号 | 对应来源 | 问题要点 | 具体改法与涉及文件 | 验收测试 |
|---|---|---|---|---|
| **3.1** | **Dots 视觉 `P1-4` + 工程 `P2-01`** | `vfx.rs` 对 `skid_move_step == None` 保留了 `1.5u` 近墙几何猜测回退，导致沿墙平行直行（0 碰撞）甚至关闭平滑碰撞时误喷灰烟 | 修改 [vfx.rs](../crates/tank_client/src/vfx.rs#L2362-L2385)：删除近墙几何猜测回退，权威 `RenderSnapshot` 严格只认 `tank.skid_move_step`（仅 `smooth_collision && bumped` 时非空出烟与碎石）。 | 固化 6×1 走廊 8 拍三组定量单测：沿墙平行 `y=0.23S`（开/关平滑）均为 `0` 烟；中线 `0` 烟；实顶墙正常出烟与碎石。 |
| **3.2** | **Dots 视觉 `P2-3 / P2-4 / P2-5 / P2-6` + 小克 `T6.11-#4`** | ① 普通实线激光 `#226` 未按 `owner.swapDepths(laser)` 压在发射车炮塔下；② 遥控扇波近距半径缩放次序应为 `min(70, d) * u`；③ 蛮牛弹反点固定从车头中点生成；④ 碰墙碎石宜用 `1px` 短线段；⑤ 实战默认画法仍在后台算 `legacy_wall_chips` + 1 处旧注释 | ① [render.rs](../crates/tank_client/src/render.rs) 绘制普通实线激光时让发射车自身重绘/盖在自家激光出膛根部之上（**死光 `#215` 保持在 `mazebg` 墙下绝不改动**），并修正 `draw_mazebg_arena` 第 6 步注释；<br>② [vfx.rs](../crates/tank_client/src/vfx.rs) 遥控信号半径改为 `d.min(70.0) * unit`（去掉 `4u` 硬下限）；<br>③ `tank_core` 蛮牛弹反时记录瞬态触点与反射速度（不进 `to_state_bytes` / `checksum`，不收窄扩大护盾区），`vfx.rs` 按实际触点喷出 10 颗底盘色圆点；<br>④ 碰墙 `#4D4D4D` 碎石改用 `1px` 短圆头笔画（保留 64 桶圆烟合批守住 120Hz 性能）；<br>⑤ `legacy_wall_chips` 生成循环加 `Desktop2af1767` 画法守卫。 | 单测验证：`T69FlashCode` 下 `legacy_wall_chips` 零生成（左栏旧画法不变）、RC 近距/远距半径公式、蛮牛侧角弹反出点位置、物理黄金指纹（1.1）零变化。 |
| **3.3** | **Dots 视觉 `P1-1`** | `/?vfx=1` 中 `5 破片` 二次按键前已撞车自爆（第 2 下打出普通弹）、`0 蛮牛` 撞墙收尾前已被打死、部分舞台字幕按固定拍号早切 | 修改 [vfx_showcase.rs](../crates/tank_client/src/vfx_showcase.rs)（**只改展台靶场摆位与字幕绑定，不改任何武器画法或物理**）：破片拆为“飞行途中真二次按键空爆 + 直击靶车碰爆”两段；蛮牛拆为“迎面弹反来弹 + 无来弹存活撞墙震屏收尾”两段；死光第二段弯折真实命中靶车；字幕与单测断言直接绑定当拍真实 `SimEvent` / 装备状态，并将右栏标题写明“当前原版 Flash 风格复刻”。 | 单测逐舞台断言真实事件链（二次按键触发 `Detonated(Frag)`、蛮牛存活撞墙结束、死光弯折 `Kill`、`ShieldHit` 拍号精确对齐）。 |

---

### 阶段 4：回放性能、构建打包收口与电脑 + Redmi K50 真机 `?bench=1` 120Hz 复测

| 序号 | 对应来源 | 问题要点 | 具体改法与涉及文件 | 验收测试 |
|---|---|---|---|---|
| **4.1** | **Dots 工程 `P2-02` + `P2-03` + 视觉 `P2-7`** | ① 长鼠标录像载入/播放每拍全表扫动作呈 `O(T×A)`；② 回放库 Tab 每次重绘列表深拷贝全部内存录像 `Vec<u8>`；③ 回放拖动进度条 seek 后瞬时缺前几拍持续烟 | ① [replay.rs](../crates/tank_core/src/replay.rs) / [replay_player.rs](../crates/tank_client/src/replay_player.rs) 载入时一次性构建按 `tick` 预索引切片 + 游标推进（`O(T+A)`），并在 seek 定位时从前 `<= 12` 拍轻量预热 `Vfx`；<br>② [session.rs](../crates/tank_client/src/session.rs) 与 [ui.rs](../crates/tank_client/src/ui.rs) 录像正文改用 `Arc<[u8]>` 共享，绘表只读当前页元数据，零正文克隆。 | 6,400 拍鼠标录像建索引耗时呈线性且末态/关键帧/击杀刻度比特一致；`draw_tab_replay` 单测验证绘表 0 次正文字节复制。 |
| **4.2** | **Dots 工程 `P2-04` + `P2-05`** | ① `HANDOFF.md` 写的 `wasm-bindgen 0.2.114` 与 `Cargo.lock`（`0.2.130`）不一致，`build_wasm.cmd` 未验版本；② `publish_sdk_blackbox.py` 可往非空旧目录直接叠写 | ① 更新 [HANDOFF.md](../docs/HANDOFF.md) 为 `0.2.130`，[build_wasm.cmd](../tools/build_wasm.cmd) 开头解析 `Cargo.lock` 校验 `wasm-bindgen --version` 并加 `--locked`，重编同步 `web/pkg/*`、`sdk/sim.wasm` 与三份 Release `.exe`；<br>② [publish_sdk_blackbox.py](../tools/publish_sdk_blackbox.py) 改为干净临时 staging + 精确文件白名单与 SHA-256 清单校验，默认拒绝向非空普通目录叠写。 | 本机运行 `tools\build_wasm.cmd`、`RUSTFLAGS="-D warnings" cargo test --workspace --all-targets`、`py -3 tools/e2e_smoke.py` 及 `publish_sdk_blackbox.py` 空目录/非空拒绝双测全过。 |
| **4.3** | **小克 `T6.11-#5`** | `T6.10` 顶墙持续冒烟及本轮调整后需复核电脑与手机 120Hz 性能不退化 | 在本机 `i5-10210U` 浏览器与局域网 Redmi K50 真机（若解锁可用）重跑 `/?bench=1`，与 `T6.0` 基线（电脑 `draw_avg = 2.53～2.97 ms`、K50 `120.1 FPS / 4.47 ms`）对比并写入 [ROADMAP.md](../docs/ROADMAP.md)（若明显变差先停下汇报，不擅自删特效）。 | 记录实测 FPS、`draw_avg / P95` 与 WASM gzip 体积，更新 `ROADMAP.md` 同步对话后提交推送。 |
