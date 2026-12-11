# 会话交接单（HANDOFF — Part 2 `6cb9daeb` → Part 3 新会话）

> Part 3 新会话接手前，请按顺序读完：
> 1. `../AGENTS.md`（工作区持久化规则，已自动注入）
> 2. `AGENTS.md`（仓库构建、主代理单人精做纪律与对话同步规范）
> 3. `docs/DECISIONS.md`（单页产品决定与原版 4399 有意偏差清单）
> 4. `docs/ROADMAP.md`（当前阶段路线图、审计记录与下一阶段草案）
> 5. 本文件 `docs/HANDOFF.md`

---

## 1. 新会话首次接手必做动作（登记 Part 3 对话 ID，严禁覆盖 Part 1 / Part 2 归档）

- **历史归档只读封存（脚本 `tools/sync_conversation_log.py` 已内置双重硬拦截）**：
  - **Part 1**（会话 `229e06ff-3ead-4a17-8d0b-a38d4bb696aa`）：`docs/CONVERSATION_PURE_4399.md` + `docs/raw_transcript/transcript_pure_4399.jsonl`
  - **Part 2**（会话 `6cb9daeb-737e-4690-8066-ec796cfd7be8`）：`docs/CONVERSATION_PURE_4399_p2.md` + `docs/raw_transcript/transcript_pure_4399_p2.jsonl`
  - **严禁覆盖上述 4 份历史归档文件**。
- **Part 3 新会话首次收到用户消息并开始干活时**，立刻把自己的 `<Conversation ID>` 填入：
  1. `c:\Users\Cue\Desktop\hajimi\AGENTS.md`（替换 `<待新会话填入 Part 3 对话 ID>`）
  2. `c:\Users\Cue\Desktop\hajimi\tank-trouble-rust\AGENTS.md`（同上）
- 此后每次 `git push origin main` 前，运行：
  ```powershell
  py -3 tools/sync_conversation_log.py <PART3_CONV_ID> --suffix p3
  ```
  自动更新独立的 `docs/CONVERSATION_PURE_4399_p3.md` 与 `docs/raw_transcript/transcript_pure_4399_p3.jsonl` 并随代码提交推送。

---

## 2. Part 2（`6cb9daeb`）已完成并经用户确认的完整基线（2026-12-11）

1. **Bot SDK 新能力与 T0 尾项全部收口（`T2.1`、`T3`、`T4` 后端、`T0.4`、`T0.5`、`T0.7`、`T0.8`）**：
   - `T2.1`：每帧经 `visible_for` 过滤的可见事件流与击杀归属（潜伏隐身雷 `opacity <= 0` 严格零泄露）；
   - `T3`：`tank_arena connect` 本机子进程 Bot 走 `SeatRole::BotBridge` 直连远程联机房；
   - `T4` 后端：`BotAction.say` → 同队 `TickObservation.team_msgs`（限 64 字符、每 5 tick 1 条、敌队与观战收不到字节、写入 `.ttrep` v2 `TeamSay`；网页端怎么显示与人类怎么发送留待 `T7` 拍板）；
   - `T0.8`：修复 `tank_sim_wasm` 飞行中 `Homing` `missile_launched` 探针标记并更新 `sdk/sim.wasm`，60 种子 `16,378` 帧未明姿态漂移降至 **`0` 帧**。
2. **T6 全 Rust 跨平台网页前端重构 + T6.8 双重审计返工全部收口（`T6.0` ～ `T6.8`）**：
   - 架构为 **`crates/tank_client`（纯 Rust 零 OS/浏览器依赖内核） + `crates/tank_web`（`wasm-bindgen` + `web-sys` 硬件加速 2D Canvas / Web Audio 薄壳） + `crates/tank_desktop`（Windows WebView2 轻量桌面壳）**；
   - 公开 `web/` 目录仅含 `index.html`、`play.html`、`pkg/tank_web.js`、`pkg/tank_web_bg.wasm` 与 `assets/**`，**手写业务 JS = 0 行**（所有旧版手写 JS 与旧 `crates/tank_wasm` 已物理删除）；除 `<canvas>` 外仅保留两个不可见原生 `<input>`（`#tank-ime-input` 中文输入法与 `#tank-replay-file` 本地 `.ttrep` 选择器）；
   - 真机 120Hz 性能已达标：本机 `i5-10210U` 2.8K `draw_avg = 2.53～2.97 ms`，局域网 Redmi K50 真机横屏 120Hz 连续 5 分 42 秒 `120.1 FPS / draw_avg = 4.47 ms`、原生 2K `3098×1113` `119.6 FPS / 4.70 ms`；
   - `T6.8` 已落实回环专用 `/api/preferences` 与 `/api/replays/save`（非 `127.0.0.1/::1` 返回 `403` 并自动退回浏览器 `localStorage` 设置与本地回放环）、`HostAction::StartMatchChecked` 原子开局校验、`next_brawl_crate_tick` 乱斗快照尾帧、联机失焦/开菜单零输入释放、回放接管 40ms 步进对齐采样、`sessionStorage` 重连令牌与软横屏 `+90°` 安全区逆映射。
3. **T6.9 / T6.10 原版 4399 Flash 视觉特效与操控手感全量对齐（用户已亲眼验收确认“全部用右边”结项）**：
   - **默认渲染画法**：`DeathRayRenderStyle::T69FlashCode`（原版 Flash SWF 画法）全量定稿为默认，涵盖：
     - 4 层舞台深度硬遮挡（`mazebg` 迷宫墙下 vs `mazemc` `#4D4D4D` 墙体 vs `game` 墙上 `BelowTanks` / `AboveTanks`）与无羽化实心圆烟乘积寿命衰减；
     - `1 死光`：原版物理 `15` 拍车头三格依次变黑蓄力、`mazebg` 墙下双向滚动线性渐变光束、穿墙锯齿电弧与外墙不裁剪探出；
     - `2 护盾`：无地面六边形死代码的双层受击点径向剥离圆泡 + 中心呼吸白波 + 50 颗底盘色撞击微粒 + 2 击坍塌归零；
     - `3 撞墙尾烟`：平地行驶零灰尘，键盘或经典鼠标顶墙/擦墙（含直顶平墙静止 `move_dist == 0`）每拍按指令 `moveSize` 向车尾地板持续喷涌 `2` 朵 `10u` `#AAAAAA` 浓烟与 `70%` 概率 `1` 颗 `100%` 不透明 `#4D4D4D` 深灰碎石；
     - `4..9, 0` 全部武器与装备：100 段 `30%` 随机虚线预瞄与黑底彩芯折角激光（含末帧 `70u` 平滑收尾）、破片弹 40 飞片与深炭黑烟、加特林 `10` 拍电机预热/收枪空转枪管与 `125` 拍 `2u` 寿终消散烟、追踪弹二维发射浓烟与 50 拍后目标底盘色锁定尾烟、遥控弹车尾天线 `90°` 三波径向扇形与命中后 10 拍收窄渐隐、零刷箱彩雾的木箱过冲落尘与无彩色预警圈的 `0%` 潜伏隐身雷、蛮牛蓄力双侧灰鼻烟 + 4 帧纯色底盘残影带 + 牛角弹反圆点；
   - **纯 Rust 10 舞台特效展台（`/?vfx=1` / `/?vfx=1&compare=1`）**：保留在 `crates/tank_client/src/vfx_showcase.rs`，随时可通过 `1..9, 0`、`Space`、`.`、`/`、`M`（`0.25x` 慢放）、`V`、`S` 做回归核验（`/?bench=1` 仍为 8 车性能压测入口）；
   - **原版无限角速度鼠标与触屏摇杆对齐**：`MouseMode::Classic`（`4399原版(无限角速)`）支持 120Hz 屏幕刷新率零延迟朝向响应（`RenderFrame::with_instant_aim`），手机触屏默认启用 `JoystickMode::ClassicMouse`（`原版瞬转(无限角速)`），与电脑经典鼠标拥有同等瞬转灵活度（AI / Bot 仍严格锁死纯 5 键输入）。

---

## 3. 当前构建产物与工作区健康度

- **自动化测试**：`RUSTFLAGS="-D warnings" cargo test --workspace --all-targets -- --test-threads=2` **10 个 crate 共 322 项测试全过（0 警告）**；`py -3 tools/e2e_smoke.py` 全链路冒烟通过。
- **前端与模拟器 WASM 产物**：
  - `web/pkg/tank_web_bg.wasm` + `web/pkg/tank_web.js`（由 `tools\build_wasm.cmd` 生成；本机若 `%PATH%` 无 `wasm-bindgen.exe`，可运行 `cargo install wasm-bindgen-cli --version 0.2.130 --locked` 或检查本机工具目录）；
  - `sdk/sim.wasm`（同一脚本以 `--locked` 从 `crates/tank_sim_wasm` 编译；在打包前核对 CLI 版本与 `Cargo.lock` 完全相等）。
  - 随仓 WASM 的 Linux 逐字节复建条件：Rust/Cargo 1.100.1、`wasm32-unknown-unknown`、`wasm-bindgen-cli 0.2.130`；使用干净的 `CARGO_HOME=/tmp/tank-cargo-home`、空 target、无 `RUSTFLAGS`，以 `--release --locked` 构建。第三方库的 panic 位置可能带 Cargo 源文件路径，因此公共产物不用个人账户目录构建。
- **原生 Release 可执行文件**：`target/release/tank_server.exe`、`target/release/tank_arena.exe`、`target/release/tank_desktop.exe` 已全部同步重编至当前 `main` 最新代码。
- **协作纪律提醒**：严格遵守 `AGENTS.md` 默认**零子代理**单人精做纪律（未经用户当次明确要求不开启任何子代理；局部构建设 `$env:CARGO_BUILD_JOBS = '2'`，同一时刻最多 1 个 `cargo` 任务）。

---

## 4. Part 3 下一步入口（按用户指令与 `docs/ROADMAP.md` 推进）

1. **实机体验与联机开服（按用户需要随时执行）**：
   - 用户在电脑浏览器 / `tank_desktop.exe` / 手机触屏真机试玩（`T6.4`、`T6.7`），如有任何手感或 UI 微调即时响应；
   - 如需部署公网联机服，可直接通过已配置免密 SSH 的 `ssh tank-server` 将最新 `target/release/tank_server.exe` 与 `web/` 部署至 `C:\tank-server\`；
   - 如需用最新 `T0.8` `sdk/sim.wasm` 刷新 `sdk-blackbox` 黑盒发布包并开展 **T1 盲测**，可按用户指令打包同步。
2. **小克复查与下一轮新功能（`docs/ROADMAP.md`）**：
   - `T6.8` 已完成待小克复查；
   - **T7 界面与信息展示**（Bot `thought` 想法气泡、回放/观战按键显示、击杀提示与精彩时刻回放刻度开关、Bot 身份与作者色、**`T4` 队友自由文字网页显示与人类发送方式**）及 **T2.4 评测程序默认思考时间与联机一致** 目前均为 `草案` / `五、待拍板` 状态——动手写代码前先与用户（及小克）敲定具体交互方案，再按单主干推进。
