# Tank Trouble Rust — 跨 AI Agent 通用全量交接总手册（HANDOFF）

> 本手册面向**任何接手本仓库的 AI 编程 Agent（Claude Code、OpenAI Codex、Cursor、Windsurf、Dots、Antigravity 等）与人类开发者**，无需依赖任何特定 IDE 的本地隐藏会话缓存即可在 5 分钟内掌握全部产品拍板、代码架构、历史脉络、红线门禁与下一步工作。

---

## 〇、5 分钟接手必读顺序（按优先级从高到低）

1. **[`docs/DECISIONS.md`](./DECISIONS.md)**（**最高权威单页决定清单**）：记录全部已拍板的产品定位、明确不做的事、以及相对原版 4399 v4.0 的有意偏差。**动代码前必先核对；如需求与其中任意一条冲突，必须先提醒用户拍板确认。**
2. **本文件 [`docs/HANDOFF.md`](./HANDOFF.md)**：全仓 10 个 crate 架构地图、已完成完整基线（含 `T6.11` 两轮独立重审收口）、不可触碰的工程红线、跨平台构建/测试/WASM 逐字节复现命令与后续任务入口。
3. **[ROADMAP.md](./ROADMAP.md)** 记录现状、最新任务顺序、T12 / T13 规则与验收、盲测提示词和 T7 范围；已完成任务和旧记录在 [ROADMAP_历史.md](./ROADMAP_历史.md)。
4. **[`AGENTS.md`](../AGENTS.md) / [`CLAUDE.md`](../CLAUDE.md)**：单主干工作流、测试门禁与历史对话归档只读保护规范。
5. **[`docs/audits/README.md`](./audits/README.md)**：历次外部独立全仓审计、原版 5 份 SWF 在 `Adobe Flash Player 32.0.0.465` 下的真机拆解、实帧对照板（`docs/audits/images/`）、统一修复方案与 `T6.11` 提交后两轮独立重审报告。
6. **历史开发完整对话归档（按需检索早期拍板原话，全部只读封存、严禁覆盖）**：
   - **Part 1**（`229e06ff`）：[`docs/CONVERSATION_PURE_4399.md`](./CONVERSATION_PURE_4399.md) + `docs/raw_transcript/transcript_pure_4399.jsonl`
   - **Part 2**（`6cb9daeb`）：[`docs/CONVERSATION_PURE_4399_p2.md`](./CONVERSATION_PURE_4399_p2.md) + `docs/raw_transcript/transcript_pure_4399_p2.jsonl`
   - **Part 3**（`a4494c8a`）：[`docs/CONVERSATION_PURE_4399_p3.md`](./CONVERSATION_PURE_4399_p3.md) + `docs/raw_transcript/transcript_pure_4399_p3.jsonl`

---

## 一、不可触碰的工程与产品红线（Must-Not-Break Invariants）

1. **只维护 `main` 单主干**：所有开发、删减与修复直接在 `main` 上提交并 fast-forward 推送，**严禁**开长分支再“整棵树复制覆盖 `main`”，严禁 `git push --force`。
2. **经典物理黄金指纹锁死（`crates/tank_core/tests/classic_physics.rs`）**：
   - 已将 `sample_replays/` 3 份回放的中段与终局 `state_checksum()`，以及 2 局覆盖普通弹 + 7 种特殊武器 + 护盾 + 蛮牛的固定种子对局结果硬编码钉死（已做临时改坏物理常量的反向验证）。
   - **硬规矩**：该测试一旦失败即代表核心物理被改变，**必须立即停下报告用户**；未经用户明确同意，绝对禁止刷新测试里的黄金常量。
3. **纯 Rust 网页前端 + 公开 `web/` 手写业务 JS = 0 行**：
   - 公开 `web/` 目录仅含 `index.html`、`play.html`、`pkg/tank_web.js`（`wasm-bindgen` 自动生成胶水）与 `pkg/tank_web_bg.wasm`；除 `<canvas>` 外页面仅保留两个隐藏原生 `<input>`（`#tank-ime-input` 承接中文输入法组词与剪贴板、`#tank-replay-file` 唤起本地 `.ttrep` 文件选择）。
   - `crates/tank_client` 与 `crates/tank_web` **严禁**引入 `std::time::Instant`（在 `wasm32` 下会 panic）、OS 线程或逐帧 JSON 序列化。
4. **原版 4399 Flash 视觉与特效定稿边界（`T6.10` + `T6.11` 用户亲眼拍板）**：
   - 特效只有一种画法：十项原版 Flash SWF 画法（`T6.10` 叫 `T69FlashCode`）。旧桌面端 `Desktop2af1767` 画法和 `/?vfx=1` 的新旧对比已在 12-14 瘦身时删掉（删前删后 17 张 `render_png` 自查图逐字节相同），不要再加回来。
   - **明确不还原 Laika 时间轴微表情**（用户当面拍板：保留 `local_assets/skins/4399_original/laika/{idle,blink,growl,scoff}.png` 四图静态切换，**不做** `Laika.swf #29` 头颈/汽缸/眨眼时间轴动画）。
   - **不画护盾地面 `8×8` 六边形蜂窝**（原版 `shieldGraphic.init()` 从未被调用，Flash 32 真机画面无地面蜂窝）、**不画坦克平地行驶移动尾迹**（仅开启平滑碰撞且权威物理实际碰墙 `skid_move_step.is_some()` 时向车尾喷 `#AAAAAA` 灰烟与 `1px` `#4D4D4D` 碎石）、**不复活未开放废案符号**（电弹 `#216`、流体 `#203..205`、废稿死光 `#213/#214`）。
5. **人机公平边界**：
   - 无限角速经典鼠标与遥控鼠标瞄准（`MouseAimInput`）**仅限 `SeatRole::Human` 真人席位**（`tank_server` 在收包与权威组包双层剥离非 `Human` 席位的瞄准输入）。
   - 所有 AI（内置 Laika、房间目录子进程 `ModBot`、外部 `tank_arena connect` `BotBridge`）严格纯 **5 键输入**、0 帧人为延迟，并统一走 `visible_for` 公平视野过滤（`opacity <= 0` 的潜伏隐身雷信息与事件严格 0 泄露）。
6. **历史归档保护与凭据安全**：
   - 严禁覆盖或删改上述 Part 1 / Part 2 / Part 3 共 6 份对话归档文件（`tools/sync_conversation_log.py` 已硬编码三重防覆盖拦截）；严禁将任何密钥、Token、明文密码或私有机器敏感信息提交进 Git 仓库。

---

## 二、全仓模块地图与原版参考坐标

### 1. Workspace 10 个 Rust Crates

| Crate | 路径 | 职责说明 |
|---|---|---|
| `tank_core` | `crates/tank_core/` | 纯确定性 25Hz 4399 v4.0 物理内核（迷宫生成、7 子步弹道、碰撞探针、7 种特殊武器 + 护盾/蛮牛、全友伤自由编队、`visible_for` 公平快照、`SimEvent`、TTST 状态序列化与 `.ttrep` v1/v2 回放编解码/预索引）。 |
| `tank_parity` | `crates/tank_parity/` | 原版 4399 反编译数值、常量与协议一致性校验套件。 |
| `tank_ai` | `crates/tank_ai/` | 内置基准对手 `LaikaBot`（含潜伏前亲眼见过的地雷公平记忆，严格吃 `visible_for` 过滤快照）及策略变体。 |
| `tank_net` | `crates/tank_net/` | 零依赖二进制联机协议（含 `SeatRole::{Human, ServerLaika, ModBot, BotBridge, Spectator}`、`StartMatchChecked` 原子开局锁、鼠标瞄准扩展、队聊与观战字段、当前与下局模式，以及旧乱斗快照 `next_brawl_crate_tick`）。 |
| `tank_server` | `crates/tank_server/` | 联机房间与静态资源 HTTP/WebSocket 服务器（2～8 人自由编队、权威 25Hz 帧广播、真人短按开火边沿有界队列、非真人瞄准剥离、内置子进程 `ModBot` 队聊互通、仅限本机回环 + 同源 `Origin` 校验的 `/api/preferences` 与 `4 MiB` `/api/replays/save`；静态文件带 `ETag`，浏览器再开只拿 `304`；局域网 / 外网浏览器拿 gzip（压一次存内存，`flate2`），本机回环不压缩；HTTP/1.1 连接保持（keep-alive），一条连接连续答多个文件，空闲 5 秒或第 1000 个请求后关，`Connection: close`、HTTP/1.0、`400`/`413`/`5xx` 答完即关，同一条连接上后来的 WebSocket 升级照常进游戏）。 |
| `tank_arena` | `crates/tank_arena/` | 无头 Bot 评测器与联机桥接 CLI：支持 `rules --json` 单源规则导出、多子进程 JSON-Lines 对战评测，以及 `tank_arena connect` 将任意本地 SDK Bot 无缝接入远程联机房间（`SeatRole::BotBridge`）。 |
| `tank_sim_wasm` | `crates/tank_sim_wasm/` | 供外部 AI Bot 推演的零作弊 WebAssembly 物理模拟器源码（编译产出 `sdk/sim.wasm`，60 种子 `16,378` 帧 `unexplained = 0`）。 |
| `tank_client` | `crates/tank_client/` | 纯 Rust 零浏览器/OS 依赖客户端内核：`Painter` 抽象、75+5 张原版贴图 19 色预乘染色（含 `Tank.swf #304` 五层经典侧视 HUD 坦克）、三键区 9 连点边沿队列、真人无限角速鼠标与移动端触屏虚拟摇杆（含 `ActiveAimSource` 混合输入仲裁与 `+90°` 软横屏逆映射）、120Hz 帧间插值与呈现相机屏震精确逆变换、原版 4 层遮挡特效系统、`/?vfx=1` 十舞台展台、31 音效状态机、白底游戏菜单（对战中只留右上角半透明 `☰`，点开才展开首页和五个二级页；`ui_menu.rs`）、子弹按开火坦克着色与可开关的子弹轨迹（`bullet_trails.rs`，默认关）、WebSocket 联机状态机（含 `to_state_bytes` 隐藏状态纠偏回放重锚）与 `O(T+A)` 百帧关键帧回放器（只回放，不能接管，12-15 删掉了 `G` 残局接管）。 |
| `tank_web` | `crates/tank_web/` | `wasm-bindgen` + `web-sys` 浏览器薄壳：真实 DPR 硬件加速 Canvas 2D 合批绘制、Web Audio `-10dB` 动态压缩混音与手势解锁、透明 `#tank-ime-input` 中文输入法与剪贴板、`sessionStorage` 重连令牌、`4 MiB` 会话回放环与逐条确认 `outbox` 可靠持久化、`/?bench=1` 压测入口。 |
| `tank_desktop` | `crates/tank_desktop/` | Windows 轻量原生 WebView2 桌面壳（内嵌本地随机回环端口 `127.0.0.1:0` `tank_server` 与独立 WebView2 数据目录，支持 `--lan`）。 |

### 2. 原版 4399 素材、反编译参考与黑盒 SDK 目录

- **`docs/reference_4399_v40_as/`**：原版 5 份 SWF（`TankTroublev40 / Tank / GameTank / Crate / Laika`）完整反编译 ActionScript 参考文本。
- **未修改原版二进制 SWF 历史提取坐标**（不在当前工作树占体积，随时可从 Git 对象无损取出核对）：
  ```bash
  git show 99a76641b394b5be9de80c7d08df6b31d131483a:gui_tank_original/swf/TankTroublev40.swf > /tmp/TankTroublev40.swf
  # 同目录 Assets/{Tank,GameTank,Crate,Laika}.swf 均可按此方式取出
  ```
- **`local_assets/skins/4399_original/` & `local_assets/sounds/4399_original/`**：默认加载的 4399 原版贴图（含 `tank/`、`crates/`、`projectiles/`、`effects/`、`laika/` 及 `T6.11` 新增的 `hud/classic_tank_*.png` `#304` 侧视坦克五层染色贴图）与 31 种原版音效。
- **`sdk/` & `tools/publish_sdk_blackbox.py`**：面向外部 AI 的黑盒 Bot SDK 模板、原生 C-ABI 动态库 `tank_sim.dll` + 同源 `sim.wasm`、Python / Node / C++ / Rust 零依赖封装与干净 staging 37 文件精确白名单打包器。

---

## 三、已完成基线总结

**最新（12-16）**：12-14 重做白底菜单（对战中只留 `☰`）、子弹按开火坦克着色、可开关的子弹轨迹（T15），全仓瘦身（T16）。12-15 量了经典手感，速度和每秒拍数与原版一致（T17）；战斗画面改成左右各 4 个等大格子（T18）；子弹同色深边、轨迹同色虚线（T19）；浏览器里启动不再卡 1.5 秒（T20，Windows 桌面壳没试）；字号按 1080p 放大、队聊画在迷宫角上、想法写进头顶名牌、删掉回放接管（T22）。SDK 第二版（T23）：省钱档 / 自由档、竞技场记账、`进度.html`、组队任意队形、规则速查表、一键复测；黑盒包 `sdk-blackbox@2943e80`（对应 `main@64e0456`），分支根目录放 `省钱档/`、`自由档/` 两个文件夹，第 5 次盲测用它。12-16：第 5 次 8 家复测归档到 `docs/blind_tests/第5次.md`；按用户拍板，本地竞技场每回合第 0 拍最多等 1 秒（`ROUND_START_WAIT`），一局超时超过本局拍数 1% 才判负（`_common.classify_round`），队聊只当字幕不算成绩；规则速查补了 8 条事实。12-16 第二轮：省钱档改成限时 30 分钟（`budget.json` 的 `max_minutes`，从第一次用竞技场算起，到点后不开新局，局数不限），每家一个 `进度.html` 换成一页总览（`tank_arena overview`，分支根目录 `看进度.bat` 打开），训练工具到点时把任务停在半路并关掉、限时后 `best` 仍可记下选择；规则速查补了竞技场节奏、特殊武器占着普通弹、加特林松手作废和各任务实际用时。12-16 已发布为当前黑盒包 `sdk-blackbox@aa0a689`（对应 `main@2aec425`），分支根目录多了 `看进度.bat`，第 6 次用它。各项结果在 [ROADMAP](./ROADMAP.md) 对应小节。

**12-13**：按 [下一阶段开发计划](./下一阶段开发计划.md) 做完左右玩家卡片、竖版立绘（静态与动态，玩家自己传、联机同步、存进回放）、5～8 人大迷宫、角落队聊、头顶想法、实时按键、击杀播报、逐拍复盘工具；随后 clippy 清零并列入门禁，动态立绘每张图只占一张贴图，作者在 `bot.json` 里选的颜色用于混战中的坦克与卡片，回放进度条的击杀标记按击杀者着色并可用 `↑`/`↓` 跳到击杀前 2 秒。第 4 次盲测用 `sdk-blackbox@e103ab7`（对应 `main@24d125c`，12-14 重发）。乱斗首刷固定第 75 拍。

此前 T12 / T13 联合验收版本为 `main@f0a6479`（树 `143e8db`），当时的 Windows 黑盒 SDK 为 `sdk-blackbox@1ed96d3`（树 `fc5f728`，第 3 次盲测所用）。乱斗首刷为第 75 拍，此后每 50 拍尝试补箱。两种道具战均包含九项。SDK 提供两档训练、冻结版本、换边评测和独立 2v2 对照。新模式、队聊和观战可见性以 [DECISIONS](./DECISIONS.md) 为准。

此前 T10（`main@1aeb562`）和 T11（`main@5add58a`）已随 `sdk-blackbox@7833ca4` 发布。以下保留较早阶段的验收记录。

1. **Bot SDK、联机接入与队内通信后端（`T0.1～T0.8`、`T2.1`、`T3`、`T4` 后端）**：
   - `tank_arena rules --json`（`max_tanks: 8`）、`sdk/sim.wasm`（修复飞行中追踪弹 `missile_launched` 探针，60 种子 `unexplained = 0`）、每帧经 `visible_for` 过滤的 12 种 `SimEvent` 事件流、`tank_arena connect` 外部 Bot 联机桥接、`BotAction.say` ↔ `TickObservation.team_msgs`（64 字符上限、5-tick 限频、敌队与临时观战零泄露；T13 正式观众可见全部，真人只读、覆盖 `Arena` / 外部 `BotBridge` / 房间内置子进程 `ModBot` 三条路径并记入 `.ttrep` v2 `TeamSay`）。
2. **全 Rust 跨平台前端与原版 4399 舞台/HUD/特效还原（`T6.0～T6.11`）**：
   - 完整替代并物理删除全部旧版手写业务 JS 与旧 `tank_wasm`；
   - **正式局经典舞台构图与防遮挡（`T6.11` 2.1）**：对齐 `frame_53.as:1722-1737`（`712×490` 舞台内 `10px` 边距、水平居中、纵向贴上 `y ≈ 10` 而非垂直居中），紧凑窗口下右侧 9 钮栏自动折叠为底缘右下角「菜单/快捷」按钮，对迷宫最右列 **0 遮挡、0 鼠标抢占**；且屏震偏移纳入统一呈现相机矩阵，震屏瞬间鼠标瞄准反算误差 `< 2e-5` 世界单位；
   - **经典 1P–3P 原版侧视立体坦克底栏（`T6.11` 2.2）**：从历史原版 `Tank.swf #304` 提取五层无饰件斜侧视坦克贴图，支持 19 色与深灰 Laika 分层染色、纯白底对称排布与系统字体大比分（4～8 人自动切换多人团队底栏；Laika 保持四张静态表情图）；
   - **十项原版 Flash 特效与诚实展台（`T6.10` + `T6.11` 3.1～3.3）**：15 拍车头三格蓄力墙下死光、无地面蜂窝双层径向剥离护盾、仅权威实碰触发的车尾 `#AAAAAA` 灰烟与 `1px` `#4D4D4D` 碎石（近墙平行无碰撞严格 `0` 烟）、发射车自身盖住根部的双描边折角激光、破片 40 飞片、加特林 10 拍预热旋转与 `2u` 寿终烟、追踪弹二维发射烟与目标底盘色锁定烟、遥控弹 `min(d, 70) * u` 三波扇形、零刷箱彩雾过冲木箱与 `0%` 隐身雷、蛮牛鼻烟 + 4 帧底盘色带 + 真实弹反触点圆点；`/?vfx=1` 十舞台全部按当拍真实事件驱动字幕与断言；
   - **联机输入、混合瞄准与回放可靠性（`T6.8` + `T6.11` 1.1～1.7, 4.1）**：服务端真人开火边沿有界队列（解决 40ms 两拍间快按快松被吞）、非真人席位剥离鼠标瞬转、`ActiveAimSource` 解决二合一设备静止旧鼠标压死触屏摇杆、收到权威快照对比完整 `to_state_bytes()` 自动重锚定隐藏 RNG 纠偏后的回放、单机局中切乱斗记入 `.ttrep` v2 `tag=8`（含末拍切完立即退页封存边界）、回环接口强制校验同源 `Origin`、单回放上限提升至 `4 MiB` + 逐条确认 `outbox`、回放 `O(T+A)` 分拍索引 + seek 12 拍视觉预热 + `Arc<[u8]>` 绘表零正文拷贝。

---

## 四、构建、测试、WASM 重编与打包命令速查

### 1. 全量自动化测试与实机进程冒烟

- **Windows（PowerShell 5.1，含 `tank_desktop` 共 10 个 crate，历史 Windows 记录 347/347，不是跨平台实时计数；本轮未运行 Windows 真机）**：
  ```powershell
  $env:CARGO_BUILD_JOBS = "2"
  $env:RUSTFLAGS = "-D warnings"
  cargo test --workspace --all-targets -- --test-threads=2
  Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
  cargo build --release -p tank_server -p tank_arena -p tank_desktop
  py -3 tools/e2e_smoke.py
  ```
- **Linux / macOS（排除 Windows 专用 WebView2 壳 `tank_desktop`，共 9 个 crate；12-14 加连接保持后 Linux 实测 442 个全过，通过数以当次命令输出为准）**：
  ```bash
  RUSTFLAGS="-D warnings" cargo test --workspace --exclude tank_desktop --all-targets --locked
  ```
- **clippy（12-13 起列入门禁，须 0 条）**：
  ```bash
  cargo clippy --workspace --exclude tank_desktop --all-targets --locked -- -D warnings   # Windows 去掉 --exclude
  # 改过 tank_client / tank_web / tank_sim_wasm 时再跑一次 wasm 目标（先清 RUSTFLAGS）
  cargo clippy -p tank_web -p tank_sim_wasm -p tank_client --target wasm32-unknown-unknown --locked -- -D warnings
  ```
  只允许在具体函数或类型上加带理由的 `#[allow(clippy::...)]`；`tank_core`、`tank_ai` 声明 `rust-version = 1.82`，不要用更新的标准库写法。

### 2. 重编前端 `tank_web` 与模拟器 `sdk/sim.wasm`（注意先清 `RUSTFLAGS`）

- **重要前提**：`Cargo.lock` 当前锁定 `wasm-bindgen = 0.2.130`，本机 `wasm-bindgen-cli` 版本必须严格等于 **`0.2.130`**（安装命令：`cargo install wasm-bindgen-cli --version 0.2.130 --locked`），且编译 WASM 前必须清除 `RUSTFLAGS` 以防宿主机标志污染 `wasm32` 构建。
- **一键脚本（自动校验 `Cargo.lock` 中的 `wasm-bindgen` 版本并同步更新 `web/pkg/*` 与 `sdk/sim.wasm`）**：Windows `cmd /c tools\build_wasm.cmd`（先 `Remove-Item Env:RUSTFLAGS`）；Linux / macOS `tools/build_wasm.sh`（自带清 `RUSTFLAGS`、路径映射，最后打印三个文件的 SHA-256）。两边都给 `wasm-bindgen` 加了 `--remove-name-section`：去掉 337 KB 只给调试器看的函数名段，`tank_web_bg.wasm` 从 2.06 MB 降到 1.69 MB；浏览器报错里的函数名会变成编号，panic 提示（文件和行号）不受影响。
- **Linux 逐字节可重现构建条件**（用于独立审计核对随仓二进制 SHA-256；12-13 外部审计用两套空 target 复现过随仓三件套）：
  - 工具链：`rustc / cargo 1.97.0` + target `wasm32-unknown-unknown` + 从 crates.io 源码安装的 `wasm-bindgen-cli 0.2.130`（`cargo install wasm-bindgen-cli --version 0.2.130 --locked`）。换成官方预编译的同版本 CLI 只会让 `tank_web_bg.wasm` 的 `producers` 段多出版本标识（约 12 字节），代码不变，但整文件比对会不同；换成别的 rustc（例如 1.100.1）三个文件都会不同。
  - 空 target 目录、无 `RUSTFLAGS`，把实际 `CARGO_HOME` 映成 `/cargo`（否则 wasm 里会带本机路径）：
    ```bash
    env -u RUSTFLAGS CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo" \
      cargo build -p tank_web -p tank_sim_wasm --target wasm32-unknown-unknown --release --locked
    wasm-bindgen --target web --no-typescript --remove-name-section --out-dir web/pkg target/wasm32-unknown-unknown/release/tank_web.wasm
    cp target/wasm32-unknown-unknown/release/tank_sim_wasm.wasm sdk/sim.wasm
    sha256sum web/pkg/tank_web.js web/pkg/tank_web_bg.wasm sdk/sim.wasm
    ```
  - 门禁（测试、两条 clippy）和发布都以 1.97.0 为准，**用户 12-14 决定不升级**（见 DECISIONS“工具链”）：1.100.1 下测试照样全过，但 clippy 会报新增的 lint（最先是 `tank_net` 的 `chunks_exact`）。要换版本另议、先问用户，不在业务修复里顺带改，也不整批关 lint。

### 3. 开发诊断入口与黑盒 SDK 打包

- **启动本地服务器**：`cargo run --release -p tank_server`（裸命令默认端口 `18080`；下列 `8080` 入口显式追加 `-- --bind 0.0.0.0:8080 --web-dir web`）或直接双击 `target/release/tank_desktop.exe`（局域网开房加 `--lan`）。旧 `launchers/*.cmd` 已移到 `backup/`。
  - 正常游戏主页：`http://127.0.0.1:8080/`（支持 `?seed=137&preset=2p&autostart=1` 快速进场）
  - 10 舞台特效展台：`http://127.0.0.1:8080/?vfx=1`（`&effect=1..10` 直达某舞台；快捷键 `1..9, 0` 切舞台、`Space` 暂停、`.` 单步 `+1` 拍、`/` `+1/4` 子帧、`M` `0.25x` 慢放、`R` 重播）
  - 8 车高负载性能压测场：`http://127.0.0.1:8080/?bench=1`
- **云端浏览器冒烟（2026-12-14 起）**：Claude Code 云端容器自带无头 Chromium 和 Playwright，界面改动交付前先跑一遍，别再写“云端拿不到浏览器”：
  ```bash
  cargo build -p tank_server
  node tools/browser_smoke.cjs --out <截图目录>        # 或 --url http://127.0.0.1:18080/ 测已开的服务器
  ```
  它用临时目录里的 `web/` 副本起服务器（录像和立绘不落进仓库），电脑 1920×1080 走菜单 → 开局 → 点左侧卡片选图（自动生成 PNG）→ 浏览器和本机服务器都存下 → 刷新后还在；手机 844×390 触屏走菜单 → 开局 → 点卡片弹出选图。任何控制台错误、页面报错或没反应都算失败（退出码 1），截图要自己看一眼。它只证明“能打开、点了有反应”，手感、帧率、真实手机和 Windows 桌面壳仍要真机。改了 `tank_client` / `tank_web` 先重编 `web/pkg` 再跑，否则测的是旧包。
- **本机天梯（T5 第一步）**：`python3 tools/benchmarks/ladder.py init|run|board --dir <天梯目录>`，说明见 [本机天梯](./本机天梯.md)；测试 `python3 tools/test_ladder.py`。不进黑盒包。
- **生成黑盒 Bot SDK 分发包**（37 项精确白名单 + SHA-256 校验，要求传入**空/新建**输出目录）：
  ```powershell
  # 发布必须单独构建 Laika-only，不能复用含策略的默认 release 目录
$env:CARGO_TARGET_DIR = Join-Path $env:TEMP ("tank-sdk-" + [guid]::NewGuid())
py -3 tools/publish_sdk_blackbox.py --build --platform windows --out <全新的空输出目录>
  ```
  盲测训练包加 `--tier saver`（省钱档，限时 30 分钟、一次一局）或 `--tier free`（自由档，不限），只多一个包根 `budget.json`，两档其余文件逐字节相同。竞技场看到它就记账，账本在包根 `ledger/`（`clock.json` 是开始计时的时刻），文字记录是包根 `进度记录.md`（T23）。发布到 `sdk-blackbox` 时两档放进**同一个分支**的 `省钱档/`、`自由档/` 两个文件夹（用户 12-15 定，不另开分支），根目录的短 README 和 `看进度.bat` 用 `--branch-root --out <目录>` 写出；`看进度.bat` 运行 `tank_arena overview --watch --open`，把用户文件夹下面所有训练目录合成一页 `进度总览.html`（`crates/tank_arena/src/overview.rs`；这个命令故意不写进 `--help` 和给 AI 的文档）；Windows 版在 Linux 上用 `--build --target x86_64-pc-windows-gnu --rules-arena <同源 Linux Laika-only 程序>` 交叉编译，自由档用 `--arena` 指向同一个 exe。
- **一键复测（T23 第八节，不进包）**：`python3 tools/retest_4399.py --bot <bot 文件夹>`（先 `cargo build --release -p tank_arena`），现场随机种子、一次一局，考经典、乱斗、九种道具、六种队形（另有 2v2、4v4 关队聊对照）、4 人和 8 人混战、历届 bot；输出 `retest/<名字>-<时间>/结果.md`、每局录像和 bot 报错。`--scale 0.1` 先小跑一遍。历届 bot 是 `docs/blind_tests/第2次`（包内文件已补齐）和第 4 次三家。

---

## 五、当前未测真机项与后续待办路线入口

1. **真机体验与 120Hz 性能复测（随时可配合用户开展）**：
   - 在 Windows 实机运行 `target/release/tank_desktop.exe` 验证随机回环端口跨重启设置/回放恢复与 `712×490` / 全屏手感；
   - 在本机浏览器与安卓 120Hz 真机（如 Redmi K50）复测 `/?bench=1`（与 `T6.0` 基线：PC `draw_avg = 2.53～2.97 ms`、Redmi K50 `120.1 FPS / 4.47 ms` 对比）及手机触屏试玩（`T6.4`、`T6.7`），以及有条件时在 iOS/macOS Safari 与二合一触屏设备上做真机手操验收。
2. **公网联机服部署与黑盒 SDK `T1` 盲测（按用户指令执行）**：
   - 如用户需要更新公网联机服，将最新 `target/release/tank_server.exe`、`web/` 与 `local_assets/` 同步至联机服务器即可；
   - 第 3 次盲测用的是 `sdk-blackbox@1ed96d3`；第 4 次改用新包 `sdk-blackbox@e103ab7`（含 `sim_probe`、逐拍复盘、多局录像局号等），提示词用 [ROADMAP 附录 A](./ROADMAP.md) 的 12-14 修订版（目标改回“尽量强”） 标准档。第 5 次用 `sdk-blackbox@2943e80`（省钱档、自由档两个文件夹），提示词是附录 A 的两档版。第 6 次用 `sdk-blackbox@aa0a689`（省钱档限时 30 分钟，根目录加 `看进度.bat`），提示词是附录 A 12-16 改过的两份。只给测试者黑盒包，不附历史 Bot、主干源码或验收资料。
3. **下一阶段按 [ROADMAP](./ROADMAP.md) 执行**。
   - T12 和 T13 已联合发布。[第 3 次盲测](./blind_tests/第3次.md) 已验收归档（`main@29c6d4a`）。第 4 次用前三次同一模型（用户 12-14 定），待用户启动，独立复测请另选未公开种子。
   - T7 的显示部分已在代码里做完：左右卡片、立绘、队聊（人类只读；12-15 起像击杀播报一样画在迷宫角上，每队一个角，击杀播报挪到迷宫顶上正中；`chat_feed.rs`）、头顶想法（仅自己、队友、观众实时可见；12-15 起写在头顶名牌里）、观战与回放实时按键（12-15 起是卡片底部横着一排）、击杀播报、作者颜色、回放击杀标记与跳转。都还没在真机上试玩，试玩清单见 ROADMAP T6.12。立绘屏蔽开关用户 12-13 决定不做。
4. **时限**。外部 Bot 在 Arena 和 connect 的标准回包时限均为 25 ms，物理步长为 40 ms。非标准运行在文本和 JSON 报告中标记。

桌面保存依赖回环来源：本机默认启动即可。给局域网联机请用 `--lan`（通配监听，壳仍访问回环）；若显式 `--bind <某个局域网地址>`，壳也只能访问该地址，网络隔离策略不会开放本机文件接口。
