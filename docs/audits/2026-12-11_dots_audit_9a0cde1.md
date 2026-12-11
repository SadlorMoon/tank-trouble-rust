# 《坦克动荡》Rust 复刻：main@9a0cde1 独立全仓审计

**审计对象**：[SadlorMoon/tank-trouble-rust 固定提交](https://github.com/SadlorMoon/tank-trouble-rust/tree/9a0cde11e6908b05585705f83accc8f5a7c7ed62)，完整 SHA `9a0cde11e6908b05585705f83accc8f5a7c7ed62`。匿名克隆 main；检出及稍后二次查询的远端分支头一致。工作树核验无跟踪文件改动。未访问用户电脑、真实联机服或个人登录态，未推送代码。仅用一个 Dots 原生子代理；请求配置为 `gpt-6.2-astra / ultra`，无可独立验真的推理运行回执或可单独设置的 priority 开关，不声称开启快速模式。

## 一、发版判断

**没有证据支持推翻 T6 前端重构。没有确认 P0；有 6 项 P1、5 项 P2。** 在这个版本上，本地游戏、四席联机、BotBridge、回放载入和残局接管并非空架子，确实运行成功。最该改的是项目作为调试工具所依赖的两件事：**录像能否原样复盘，以及联网时玩家的一次操作究竟有没有进权威帧**。只看测试全绿或眼看两边画面一样，会漏掉这两类问题。

| 顺序 | 改哪里 | 用户实际会看到什么 |
|---|---|---|
| 1 | P1-01 / 02：纠偏录像、联机开火边沿 | 在线对局一直正常，导出的录像错；本机捕捉到了短按，房间却没开火。两项均已做独立正反对照。 |
| 2 | P1-03 / 04：长录像保存、本地切乱斗 | 符合 v2 规范的录像可被静默跳过；局中切乱斗后，正常结算录像的最后一次换局出生位置可不同。 |
| 3 | P1-05 / 06：混合鼠标/触控、房主添加的 Mod Bot 队聊 | 右推摇杆仍朝向旧鼠标指针；同一个支持队聊的 Bot 在 Arena/外部桥可用，作为房间内置子进程却收发不通。 |
| 4 | P2：壁烟、录像性能、SDK 构建交接与发布包 | 无须重选美术方案。先改实际触发条件；把索引、菜单内存和打包改成由规模/清单约束，而不是靠小样本恰好没出事。 |

**证据口径**：「实测」指本轮该提交在隔离云端运行所得；「源码」指有可定位的控制流；「待测」不计作已发生故障。P0 要有影响主路径的灾难性证据；P1 是可见功能/数据正确性或承诺落空；P2 是局部表现、规模效率或工程交付问题。不把配置当下不支持、用户明确不做或项目刻意容许的近似误评为 Bug。

## 二、判断依据与审计面

先从仓库文档、交接及两份对话索引提取用户最终拍板，再检查当前实现；决策冲突时以最终用户选择为准，不把文档的“通过”当实测。决策表见 [`docs/DECISIONS.md:7–32`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/docs/DECISIONS.md#L7-L32)，有意偏差见 [`docs/DECISIONS.md:35–46`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/docs/DECISIONS.md#L35-L46)。Part 1 有 159 条用户消息、1,026 条助手消息；Part 2 有 37 条用户消息、174 条助手消息。最后一次十个展台的左右对照，用户全部选右侧当前版，见 [`docs/CONVERSATION_PURE_4399_p2.md:1515–1529`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/docs/CONVERSATION_PURE_4399_p2.md#L1515-L1529)。因此：

- `2af1767` 是浅色 4399 手感/画面祖先，不代表当前应退回旧 VFX。T6.10 的终选高于早期美术讨论；不要求逐像素基准、不重做全套 Flash 法证。
- 25 Hz 逻辑、高刷仅插值、真人专属经典鼠标、Bot 五键、2～8 席自由编队及全友伤、非原版的移动端输入都是目标。有意的蛮牛修正、公平地雷记忆、乱斗额外刷箱都不算偏差。
- 不要开阔地持续坦克尾迹；真正擦墙/顶墙才是另一种特效。队聊自由文本的协议已定，人类网页发送和展示样式待 T7 决定；P1-06 是已经承诺的 Bot 协议路径，不是要求提前做 T7。
- 不强求 WebGL、原生桌面渲染、PWA 离线站点、统一大 Runner、公开对局反作弊或跨浏览器截图比对。浏览器远端模式明确是内存 12 条、持久化至多 8 条；本机磁盘滚动 100 份。**报告没有把“远端不是 100 份”列为缺陷。** 见 [`docs/ROADMAP.md:595–605`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/docs/ROADMAP.md#L595-L605)。

### 覆盖清单

固定树 323 个跟踪文件；10 个 workspace crate，77 个 Rust 文件合计 90,766 行（含单测及 examples），17 个 Python 文件，69 份参考 AS，75 张 PNG，两份运行时 WASM。全树按用途盘点，热路径作跨文件追踪；**不是声称 90,766 行每条分支都逐行证明正确**。测试没有使用未获授权的设备、插件、外部帐号或公网服务。

| 模块 | 核查与独立验证 | 边界 |
|---|---|---|
| `tank_core`、`tank_parity`、参考 AS | 碰撞记录、回合换图、随机状态、TTST/v2、每拍前后动作、视觉校验和；对照对应原版壁烟条件；运行适用 Rust 测试 | 本轮未在 Adobe Flash 重跑各武器、更没做跨端全像素或全物理等价证明；确定性测试不等于原版一致性 |
| `tank_client`、`tank_web`、`web/`、`local_assets/` | 本机/联机/回放三条输入链，瞬转、触控、时间插值、VFX、HUD、藏起的 IME/文件框、WebAudio 资源管理、环形存储；两版本 Chromium 游戏烟测与随仓版十展台 | 浏览器是 Linux headless Chromium 131，不是 iOS WebKit、安卓硬件、Firefox 或 Windows WebView2 |
| `tank_net`、`tank_server`、`tank_arena` | 协议、最新输入、权威步进、席位/角色、重连、乱斗时钟、文件落盘、服务器 Bot 与外部桥；运行 4 席 WS、35 拍外部桥和独立按键对照 | 不探测线上部署，不把云端回环测试外推至公网延迟/反向代理 |
| `tank_ai`、`tank_sim_wasm`、`sdk/`、`bots/`、`mods/` | 可见性/隐身雷、公平观察、特殊武器类别对比，随仓/重编黑盒 SDK 的同输入输出，内置 Bot/Mod 发现及不同入口的消息通路 | SDK 是从公开观察重建的预测，不得要求恢复看不到的敌方输入和 RNG；没测未提供的第三方 Bot/Mod |
| `tank_desktop`、`launchers/`、`tools/`、发行与记录 | 随机端口 WebView2 壳、落盘路径、五份 Windows 启动脚本、重编/SDK 打包、对话同步和档案保护、随仓回放、构建清单 | 无当前 HEAD 的 Windows Release 实机运行证据；仓库未发现跟踪的 GitHub Actions workflow，不能由此排除外部 CI |

## 三、P1：先修正确性

### P1-01　网络纠偏只比「画面 checksum」，可能让在线游戏变正确而导出的录像继续错

**源码**：[`crates/tank_client/src/net_client.rs:1350–1366`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/net_client.rs#L1350-L1366)、[`crates/tank_client/src/net_client.rs:1395–1438`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/net_client.rs#L1395-L1438)。相同 `(round,tick,state_checksum)` 时替换正在玩的 Battle，却保留旧 recorder。[`crates/tank_core/src/snapshot.rs:614–630`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_core/src/snapshot.rs#L614-L630)、[`crates/tank_core/src/snapshot.rs:640–706`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_core/src/snapshot.rs#L640-L706) 计算的是渲染状态摘要，并非完整模拟状态；[`crates/tank_core/src/battle.rs:299–329`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_core/src/battle.rs#L299-L329) 的权威状态还编码 RNG、刷箱器及分散出生等字段。即使哈希没有任何数学碰撞，输入字段集合不同也足以误判。

**实测**：用真正的 Battle、NetClient 和正常二进制消息，在内存构造一次“可见一致，隐藏状态需校正”的合法快照。两人、seed 78，前 26 拍输入相同。权威分支一次正常额外刷箱尝试返回 false，消耗了 RNG；同拍可见 checksum 未动、TTST 不同。客户端接受该快照，封存纠偏前录像为 **0 段**。再跑至 tick 1000：实况和权威一致，checksum **1573846710311020106**；重新播放导出的 1000 拍录像为 **16887586577479093983**。这是刻意构造的普通同步边界，不代表上网每局都会自然丢 RNG。主线测试覆盖的是会立即改变可见状态的纠偏，漏了这一类。

**修复**：保留轻量画面摘要用于 HUD/诊断；在已收到权威快照、必须决定是否保留 recorder 的低频节点，比较规范化的完整仿真状态字节，或版本化的完整状态摘要；不要让纯视觉瞬态导致误切。检测真差异时沿用分段或记入可播放的校正动作。**验收**：上述 seed 的导出末态、权威末态和现场三者一致；完全相同的周期快照仍不切段；保留已修复的可见差异用例。

### P1-02　线上真人短按会在权威服务端被随后的松开覆盖

**源码**：[`crates/tank_client/src/input.rs:413–449`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/input.rs#L413-L449) 在逻辑拍消费按键边沿，本地实现有意义；但 [`crates/tank_client/src/ui.rs:2992–3005`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/ui.rs#L2992-L3005) 慢帧会连续采样最多四拍，[`crates/tank_client/src/net_client.rs:528–541`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/net_client.rs#L528-L541)、[`crates/tank_client/src/net_client.rs:561–568`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/net_client.rs#L561-L568) 用当时最近的 Battle.tick 发消息；[`crates/tank_server/src/room.rs:964–984`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_server/src/room.rs#L964-L984) 每席只写一份 `latest_input`，[`crates/tank_server/src/room.rs:1694–1703`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_server/src/room.rs#L1694-L1703) 过一拍才读。正常的同批到达，不要求网络丢包，就会吃掉夹在中间的开火边沿。

**实测**：两人房间，同一个普通人类席位、同一条真实回环 WebSocket。对照 A：在服务端两拍间先送开火再送松开，权威广播第 2/3/4 拍依次为 **0/0/0**；对照 B：先开火，等下一次广播再松开，第 5/6 拍为 **16/0**（16 是 fire 位）。源码另有菜单/失焦发中立输入的修复，**不能拿那项通过证明连点不会丢**。

**修复**：移动方向继续采用最新状态；真人开火的“按下序号/待消费边沿”单独有界保存，在权威 25 Hz 上逐拍消费并插必要的松开，明确重发去重、长按与菜单清空规则。不要给 Bot 人为追加一拍全局延迟。**验收**：普通两次快速点按、丢帧后追拍、松开与按下同批、长按、打开菜单/断线分别在权威 TickBroadcast 和导出录像上核对。

### P1-03　超过 512 KiB 的有效录像会静默退出自动保存；离线发送箱也可能先删后存

**源码**：[`crates/tank_web/src/play_shell.rs:41–51`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_web/src/play_shell.rs#L41-L51)、[`crates/tank_web/src/play_shell.rs:3253–3256`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_web/src/play_shell.rs#L3253-L3256)、[`crates/tank_web/src/play_shell.rs:3380–3396`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_web/src/play_shell.rs#L3380-L3396) 在联网、远端、本机关页三种选择之前就返回。[`crates/tank_web/src/play_shell.rs:1018–1033`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_web/src/play_shell.rs#L1018-L1033) 内存环也拒绝；服务端 [`crates/tank_server/src/telemetry.rs:37–51`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_server/src/telemetry.rs#L37-L51) 同限，单增 HTTP 上限不够。另一个丢失路径：[`crates/tank_web/src/play_shell.rs:3173–3225`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_web/src/play_shell.rs#L3173-L3225) 遇 403 将待传录像转入浏览器环时，先删旧发送箱、后尝试持久化；配额不足、返回仅会话或提前缩容时，没有逐项保留未落盘的原件。[`crates/tank_web/src/play_shell.rs:3043–3079`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_web/src/play_shell.rs#L3043-L3079) 的 outbox 写入无成功结果可供调用者确认。

**实测与边界**：用标准 v2 编码器产生合法普通输入记录：两名玩家、35,000 个 tick（23 分 20 秒模拟时间），一人每拍改变鼠标位置，**560,900 字节、解码成功**；同长度仅键盘的对照为 **70,900 字节**。理由是一次 MouseAim 动作本身占 14 字节，见 [`crates/tank_core/src/replay.rs:365–377`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_core/src/replay.rs#L365-L377)。超过 524,288 字节时源代码直接 return，**未用人为填满硬盘、也未把构造录像当真实用户损失个案**。进行中可手动导出不等价于“每局自动保存”。

**修复**：分开传输体积限制和本地保留策略。完整 Blob 先写 IndexedDB/本机文件；发送箱迁移采用“写入并可读取 → 清除对应原件”，记录每条的确认结果。上传受限则仍保留可导出原件并告知原因；桌面随机端口的本机原件走稳定目录。**验收**：524,287/524,288/524,289 字节、长局、断网上传后重开、403 与部分配额成功；每条最终要么能播放/导出，要么明确报未保存，不能无声消失。

### P1-04　局中切乱斗改变下一回合出生规则，但 v2 没有对应动作

**源码**：[`crates/tank_client/src/ui.rs:2519–2534`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/ui.rs#L2519-L2534) 的本地开关不会重开局；[`crates/tank_client/src/session.rs:693–699`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/session.rs#L693-L699) 修改 Battle 的 `spread_spawns` 并重置刷箱定时器。[`crates/tank_core/src/replay.rs:86–105`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_core/src/replay.rs#L86-L105) 只记录具体的额外箱子等动作，不记录分散出生位变化。[`crates/tank_client/src/session.rs:1336–1355`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/session.rs#L1336-L1355) 顺序是先将导致换回合的那一拍录入旧录像，然后封存、再给新回合重新起录。

**实测**：普通单人对 Laika，最初不启用乱斗，第 4 拍切开，不改物理代码，让 AI 自然打完。这次用的是程序自动封存的旧回合录像，并非事后手工重建。seed **4399/7/78** 分别于 tick **309/275/237** 自然换局，三份录像的最后一拍均与现场不同。4399 中 P1 现场新出生坐标约 **(241.096, 284.932)**，录像约 **(109.589, 284.932)**。这不是“整场打乱重算”，而是末拍和跨边界接管错误。另一个 29 拍短局展示了为什么检验容易漏：可见 checksum 一致但 TTST 已不同。

**修复**：若要求立即生效，用一个版本兼容的规则变化动作录下实际生效时点；若交互允许，也可把开关设为“下一局生效”，并让下一局初态成为唯一来源。避免只录“这次有没有刷出箱子”。**验收**：开→关、关→开、双人小图与 4+ 人本就分散出生的对照；核对封存录像末拍、下一份首拍与实况的完整状态。

### P1-05　混合输入设备上，最后一次触屏摇杆可能被静止的旧鼠标覆盖

**源码**：[`crates/tank_web/src/play_shell.rs:4074–4092`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_web/src/play_shell.rs#L4074-L4092) 识别了触摸，[`crates/tank_client/src/ui.rs:1339–1344`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/ui.rs#L1339-L1344) 也打开了触控模式，但未撤销仍在画布内的旧桌面瞄准；[`crates/tank_client/src/session.rs:1244–1273`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/session.rs#L1244-L1273) 固定 `desktop_aim.or(touch_aim)`。联机 [`crates/tank_client/src/ui.rs:3038–3069`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/ui.rs#L3038-L3069) 先写触屏后用桌面覆盖，高刷瞬时炮口也先看桌面 [`crates/tank_client/src/ui.rs:3083–3098`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/ui.rs#L3083-L3098)。并非「Bot 偷用了鼠标」。

**实测**：同一 seed=4399、同一帧、同一真人席，默认经典摇杆。只右推摇杆，朝向 **90°**；只让先前的经典鼠标指针停在画布内，朝向 **328.265°**；指针不动，现在重新右推摇杆，朝向和位置都与 **328.265° 的鼠标对照**完全相同。无输入组为 120°。此为纯客户端逻辑验证，未声称用 iPad 或二合一真机测过。

**修复**：同席瞄准只设一个有效来源，比如当前占用摇杆的手指优先，松开后等真实鼠标移动才交还；不同席位不应互相抢。逻辑拍、即时炮口和遥控弹使用同一裁决，过滤浏览器合成鼠标事件。**验收**：笔记本触屏/iPad 外接触控板，四组对照 + 菜单后回游戏；单纯鼠标与单纯触控的旧手感不变。

### P1-06　同一个队聊 Bot，作为房主添加的 Mod 时丢掉协议收发

**源码**：服务端目录会载入社区 Bot（[`crates/tank_server/src/bots.rs:183–208`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_server/src/bots.rs#L183-L208)）。房间子进程 worker 使用 [`crates/tank_server/src/room.rs:172–184`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_server/src/room.rs#L172-L184) 的 `step`；这个兼容 API 实际只返回 `.input`，会丢弃 `.say`（[`crates/tank_arena/src/subprocess_bot.rs:406–413`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_arena/src/subprocess_bot.rs#L406-L413)）。观察由 [`crates/tank_server/src/room.rs:1643–1653`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_server/src/room.rs#L1643-L1653) 构建；该重载把 `team_msgs` 固定传空（[`crates/tank_arena/src/protocol.rs:640–665`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_arena/src/protocol.rs#L640-L665)）。消息路由读取的是连接席的 pending_say（[`crates/tank_server/src/room.rs:1763–1784`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_server/src/room.rs#L1763-L1784)）。对照：Arena 用 `step_outcome` 和每席过滤消息（[`crates/tank_arena/src/runner.rs:309–327`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_arena/src/runner.rs#L309-L327)、[`crates/tank_arena/src/runner.rs:594–624`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_arena/src/runner.rs#L594-L624)）；外部 `connect` 也走带队聊观察（[`crates/tank_arena/src/connect.rs:428–445`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_arena/src/connect.rs#L428-L445)）。

**触发/影响**：把使用标准 `BotAction.say` 的同一社区 Bot 分别放入组队 Arena、作为外部 BotBridge、再由房主从目录添加到组队房间。后者即使五键行动正常，自己的文字也不进同队下拍观察，别人的消息它收到的列表仍为空。本条为双向源码闭环；本轮跑通普通 BotBridge，并没有假称做过三条线路带文字的整机 A/B。

**修复**：worker 消息带回 `BotStepOutcome(input,say)`，按与真人/桥相同的槽位、队伍、限频规则合流；给子进程单独生成已过滤观察，不发给对手和自己。**验收**：同一个问答 Bot，三个入口各试一局，核对下一拍同队消息及同一条 v2 元数据；不需要实现网页聊天框。

## 四、P2：局部表现、性能与交付工程

### P2-01　壁烟的“兼容回退”也在真实、明确没有滑擦事件的帧运行

**依据**：原版显式要求平滑碰撞开关和真实撞击同时满足，[`docs/reference_4399_v40_as/Assets_GameTank/sprites/gameTank.as:119–155`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/docs/reference_4399_v40_as/Assets_GameTank/sprites/gameTank.as#L119-L155)。现役物理层在每拍清除记录（[`crates/tank_core/src/battle.rs:1191–1198`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_core/src/battle.rs#L1191-L1198)），只有 `smooth && bumped` 才填入移动步长（[`crates/tank_core/src/tank.rs:922–941`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_core/src/tank.rs#L922-L941)），正常快照确实携带该记录（[`crates/tank_core/src/snapshot.rs:159–169`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_core/src/snapshot.rs#L159-L169)）。然而 [`crates/tank_client/src/vfx.rs:2362–2384`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/vfx.rs#L2362-L2384) 把 None 同时解释成“没有事件”和“旧来源不提供该字段”，后者改用“位移 + 加宽的墙附近触点”推测，造成假阳性。

**实测**：六格直走廊，横向沿墙平行行驶，坦克 y 为 0.23 格、朝向 90°。第一拍有位移，物理碰撞记录为 None，云团 **0→2**。平滑碰撞关闭和开启均如此。真正持续直顶平墙的正向原有测试也通过。**影响/修复**：在近墙行驶时渲染出并未发生的尾烟/碎屑；不是要求删掉用户选择的撞墙特效。真实 Battle 快照仅认权威字段；若模拟展台确有遗留快照，给“未提供”和“提供但无碰撞”两种状态。验收：直顶墙持续喷、斜擦墙喷、近墙平行及关闭平滑时不喷、空地不喷。

### P2-02　长鼠标录像导入时同步预播放，且每拍反复扫描全部动作

**依据**：[`crates/tank_client/src/replay_player.rs:279–298`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/replay_player.rs#L279-L298)、[`crates/tank_client/src/replay_player.rs:314–354`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/replay_player.rs#L314-L354) 首次打开就同步推演整段；[`crates/tank_client/src/replay_player.rs:1296–1315`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/replay_player.rs#L1296-L1315) 单独为瞄准检索所有动作；[`crates/tank_core/src/replay.rs:191–202`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_core/src/replay.rs#L191-L202)、[`crates/tank_core/src/replay.rs:238–249`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_core/src/replay.rs#L238-L249)、[`crates/tank_core/src/replay.rs:265–286`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_core/src/replay.rs#L265-L286) 各拍前/后动作又分别扫整表。浏览器读取文件完成后直接进入 Rust 的同步载入，例 [`crates/tank_web/src/play_shell.rs:3517–3531`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_web/src/play_shell.rs#L3517-L3531)。索引 100 拍一份只缩短了之后 seek 的模拟长度，并未使建索引廉价。

**实测**：同一云主机、同一两人初态、单次优化 native 样本；改变的仅是录像是否每拍含一个正常鼠标动作。没有把这组时间当手机跑分。

| 逻辑拍 | 无鼠标动作 | 每拍一个鼠标动作 |
|---:|---:|---:|
| 800 | 1 ms | 6 ms |
| 1,600 | 2 ms | 15 ms |
| 3,200 | 4 ms | 41 ms |
| 6,400（4 分 16 秒） | 9 ms | 117 ms |

随拍数和动作数一起增大，动作检索是 O(T×A)，不包括游戏步进本身。**修复**：载入时为每拍构建区间或稳定索引（保留同拍动作顺序及旧 v2 兼容），顺序播放只推进游标；关键帧保存游标。较长录像可分片预扫描，不阻塞一整帧。验收固定输入下关键帧、杀敌刻度、回放末态不变；相同样本从 3,200 翻倍至 6,400 拍，不应再触发近四倍动作比较。

### P2-03　录像库每次重绘列表都会深拷贝全部内存录像

**依据**：录像 Tab 绘制 [`crates/tank_client/src/ui.rs:6299–6307`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/ui.rs#L6299-L6307)、[`crates/tank_client/src/ui.rs:6335–6348`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/ui.rs#L6335-L6348) 调用 [`crates/tank_client/src/ui.rs:3380–3394`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/ui.rs#L3380-L3394)；后者克隆每条在线记录、逐条克隆本地 `Vec<u8>`，仅用于画列表时也不例外。会话层本身还维护两份同内容字节，另含待上传副本（[`crates/tank_client/src/session.rs:1132–1146`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/session.rs#L1132-L1146)）；本地这两个环各至多 16 条。**触发/影响**：刚打了多局，再打开录像库停在列表，不点播放也会在重绘时分配/复制所有近期录像；单以 8 份各 256 KiB 计，就是每次绘表约 2 MiB 正文，不是把内存泄漏当事实，也不是实测帧率。**修复**：列表只迭代当前页的借用元数据/ID，选中时才取正文；会话存一份共享只读缓冲，渲染和上传引用同一对象。给 `draw_tab_replay` 加计数器，验收滚动或静止绘表不复制录像正文。

### P2-04　接手文档给的 wasm-bindgen CLI 版本与当前 lock 不一致

[`docs/HANDOFF.md:54–58`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/docs/HANDOFF.md#L54-L58) 建议装 CLI **0.2.114**；锁文件 [`Cargo.lock:2610–2613`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/Cargo.lock#L2610-L2613) 为 **0.2.130**。[`tools/build_wasm.cmd:5–20`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/tools/build_wasm.cmd#L5-L20) 只检查“存在”不检查版本；源码先 build，最后才会在 bindgen 配套阶段遇到不兼容。在云端以 **0.2.130** 完成重编且浏览器运行成功；没有安装 .114 假称复现错误。**问题不是随仓 WASM 损坏，而是干净环境照交接说明选错工具。** 修复文档，构建脚本从锁解析版本、开始就校验，加入 `--locked`；记录 rustc/toolchain/目标/CLI 和文件摘要。验收从空工具目录按唯一说明编出能打开的 JS/WASM 对。

### P2-05　黑盒 SDK 发布器把新包叠在旧目录上，没有完整产物清单

**依据**：[`tools/publish_sdk_blackbox.py:597–626`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/tools/publish_sdk_blackbox.py#L597-L626) 接受非空 `--out`，只特判清除一个旧 viewer，随后将新文件逐个复制；[`tools/publish_sdk_blackbox.py:566–594`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/tools/publish_sdk_blackbox.py#L566-L594) 靠少数禁止目录/字符串审查，而不是确认“输出只含这次准许的路径”。**触发/影响**：重复用同一工作目录打包，旧版遗留的无关文件即使当前已不再生成，也可能留到交付目录。这是确定的打包语义、不是声称当前对外分支含秘密或恶意文件。早期“漏复制 sim.wasm”不再成立，当前明确复制。**修复**：用全新 staging 目录过精确路径清单及 hash，再生成分发包，默认拒绝非空的普通输出目录，不对用户目录做递归清理。验收：连续两次打包清单一致；对旧非空目录明确拒绝，不把历史垃圾打进去。没有发布或改动 sdk-blackbox 分支。

## 五、已修什么，哪些不能只凭「测试过」收口

| 项目 | 本次结论 |
|---|---|
| T0.4 Laika 与隐身雷 | 服务器给 Laika 的实际入口确实 `visible_for(None)`，见 [`crates/tank_server/src/room.rs:1660–1666`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_server/src/room.rs#L1660-L1666)，当前测试在构造已潜伏地雷后，用无开局休眠的新 Bot 与未过滤对照拉开差异（[`crates/tank_server/src/room.rs:2324–2367`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_server/src/room.rs#L2324-L2367)），本轮通过。不能算作给原版添加透视。 |
| T0.5 房间开局 | 客户端等席位与队伍的两段回显，服务端开局前核对 `(slot,role,team)`；同席 Bot 被真人替换的回归用例本轮通过。见 [`crates/tank_client/src/net_client.rs:1670–1734`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/net_client.rs#L1670-L1734)、[`crates/tank_client/src/net_client.rs:2366–2442`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_client/src/net_client.rs#L2366-L2442)、[`crates/tank_server/src/room.rs:1171–1201`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_server/src/room.rs#L1171-L1201)。只声称锁住这些字段，与完整身份/配置版本号不同：[`crates/tank_server/src/room.rs:1290–1306`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_server/src/room.rs#L1290-L1306) 不含身份或配置。未证明当前最终需求规定每个同角色换人必须拒绝，故没另造 P1。 |
| T0.7 Bot 回帧与命令行 | 严格核对回帧 tick 的路径与测试存在；本轮非桌面 9 crate 在 `-D warnings` 下通过。Arena/服务器/BotBridge 普通端到端也通过；这与 Mod Bot 收不到队聊是两条不同路径。 |
| T0.8 可见观察模拟 | 两项专项重跑。60 个种子，**16,378 帧 / 723 个差异帧 / 未分类 0**；723 = 对手触发 655 + 墙边随机 58 + 箱子 10。另套八起始武器的差异见下表。不是全武器逐帧等价；分类计数和分项上限是回归门槛，不是数学证明，也不应让 SDK 窥视隐藏状态。见 [`crates/tank_sim_wasm/src/lib.rs:1430–1475`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_sim_wasm/src/lib.rs#L1430-L1475)。 |
| T6.8 录像、断线、输入 | 接管按 40 ms 采样、切菜单/失焦主动发中立、同一标签页令牌、乱斗下次刷箱 tick 快照尾、同角色数量和队伍变化用例、软横屏安全区映射、迷宫缓存命中等代码/对应回归确实在本版，不重复旧报告。纠偏对可见变更可重锚，但不涵盖隐藏状态；保存增加发送箱，不等于任何大小、任何存储退出路径都成功；本地连点队列不等于线上权威边沿。 |
| T6.9/T6.10 与资源 | 默认使用终选特效；现有原生测试覆盖死光三阶段、直顶墙、加特林预热、武器特效以及插值。随仓浏览器十展台均能切换、绘出不同非空画面，**这是功能烟测，不是与 Flash 或真机视觉逐像素相同的证据**。P2-01 是默认效果的触发条件用错，并非退回左侧旧风格。 |
| 桌面、IME、WebAudio、资源回退 | 看到了独立 WebContext 目录与随机端口服务器（[`crates/tank_desktop/src/main.rs:272–282`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_desktop/src/main.rs#L272-L282)、[`crates/tank_desktop/src/main.rs:518–527`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_desktop/src/main.rs#L518-L527)）、隐藏原生输入及 composition 流（[`crates/tank_web/src/play_shell.rs:4325–4394`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_web/src/play_shell.rs#L4325-L4394)）、音效 generation 和默认回退（[`crates/tank_web/src/web_audio.rs:1170–1214`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_web/src/web_audio.rs#L1170-L1214)）、皮肤切换保护（[`crates/tank_web/src/play_shell.rs:3650–3684`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9a0cde11e6908b05585705f83accc8f5a7c7ed62/crates/tank_web/src/play_shell.rs#L3650-L3684)）。烟测没看到网页 panic。此轮没有真实输入法、扬声器、内存长跑、程序跨重启实测，不能宣布 Safari/混合输入/资源寿命全通过。 |

### 云端验证账本（均针对本提交）

1. **原生**：`rustc 1.100.1`，`cargo 1.100.1`，新构建目录（复用下载依赖，不复用前版游戏二进制），`RUSTFLAGS="-D warnings" cargo test --workspace --exclude tank_desktop --all-targets --locked --offline`，**318 passed / 0 failed**。重跑 T0.8 两项是上述测试的子集，不重复计数。尝试 `cargo check -p tank_desktop --locked --offline`：本 Linux 环境缺 `glib-2.0.pc`，未完成。这并不推翻仓库交接所记开发者环境的 322 项，也不对 Windows WebView2 作实测背书。
2. **二进制与 WASM**：源码重编 `tank_server`、`tank_arena`；以 `cargo build -p tank_web -p tank_sim_wasm --target wasm32-unknown-unknown --release --locked --offline` 及配套 wasm-bindgen 0.2.130 生成新前端。SDK 随仓与重编 ABI 版本均为 1、导出函数一致；同一组规则 JSON、四种起始武器（普通弹、激光、追踪、死光）各 60 拍以及状态槽位恢复，246 个输出逐项吻合，答案序列 SHA-256 均为 `8f186c46ebe644186c54aee18d8f7f3d2612d180121270fe6e7317041f006eb2`。**不等于完整交叉平台的 bitwise 证明。**
3. **浏览器**：有图形栈的云端 Linux、headless Chromium 131.0.6778.204。分别加载随仓版和源码重编版，视口 840×580 CSS、DPR 1.25，backing store 1050×725；两版都进入双人、读齐 75 张贴图，开火/菜单、导入 208 拍样例、G 接管、Backspace 返回均通过，无捕获的 pageerror。另在随仓版 960×600 下切换 1…9、0 共十个 VFX 场景，得到十幅不同非空画面，无 pageerror。未测 GPU 驱动间差异、逐像素、帧耗时 P95、十分钟热机或手机真机。
4. **真实进程/协议**：将同一提交的官方 E2E 脚本复制到独立测试目录，改成 Linux 产物路径和测试数据根，不改游戏协议/断言。Arena 四 Bot 两局结束（本次 1,144 拍、55 次射击）；四席 WS 45 拍，三个服务端 Bot 各有非零输入；外部标准 BotBridge 35 拍有非零输入。脚本原有 PASS 文案中即使写着 Windows，**本次跑的仍是 Linux**。正文的定向输入丢失测试另算。
5. **独立定向实验**：无服务器攻击/漏洞验证。使用公开游戏 API 和独立临时 QA 程序，复核正常联机输入、合法权威快照、自然结算的乱斗录像、混合指针、近墙粒子、合法录像长度与同步预扫描。每项已在对应正文注明源码推断或实测；P1-06 的三入口文本互通、P2-03 的设备耗电及 P2-05 的线上发布内容均未声称实测。

| 运行时产物 SHA-256（随仓 / 本轮重编） | 随仓 | 重编 |
|---|---|---|
| Web JS | `85bfbd4e20aff7388c2406f1776c22a73a6c0e8ac7ed6485440aab3ba0e536e1` | `882f0f42935e364e8f1ac414f9e76c0123f841a66c8ee043b338681c0f3ace39` |
| Web WASM | `fafbf48d709f375c484a5caec70f9c5d436db3f9272189388831676c346d2f21` | `21d2f09e9f660e213f08dca7b8e69d7f8281d04321edb80fddf8a0a67ef606cf` |
| SDK WASM | `7510b8ac2976fbc6da4ebe33f6d2e81749f6073c13f4e91b467f7444cd4099a7` | `164341045ce8bfa016aa222fab78f319bcff77de86e036149a582487255bd8ec` |

三者不是逐字节一致，不能说“已经证明发布物可重复生成”，也不能仅据哈希不同指控随仓版本过时。JS 可见差异之一是生成的闭包符号名；Web 只做了配套 JS+WASM 的成对功能验证，未混用两套产物。建议发布时同时归档工具链、构建命令和文件清单。

**T0.8 的另一套八武器起始局统计（可见观察重建，任一字段有差异的帧，不与前述 60 种子数据相加）**：

| 起始武器 | 比较帧 | 任一差异帧 | 占比 |
|---|---:|---:|---:|
| 普通弹 | 4,033 | 177 | 4.39% |
| 激光 | 2,708 | 169 | 6.24% |
| 破片 | 5,420 | 724 | 13.36% |
| 加特林 | 3,541 | 170 | 4.80% |
| 追踪 | 2,870 | 2 | 0.07% |
| 遥控 | 2,277 | 0 | 0.00% |
| 死光 | 1,368 | 357 | 26.10% |
| 地雷 | 5,778 | 578 | 10.00% |

## 六、下一轮验收，只做最值钱的事

1. 先固定本报告的普通场景作回归：seed 78 隐藏状态纠偏、三种子局中切乱斗自然结算；断言完整权威末态而非只断言渲染 checksum。一次改动不能让“普通快照总切段”倒退。
2. 解决权威开火边沿、混合瞄准归属和房间 Mod Bot 双向传话，分别做正对照：本地/网络、高刷与慢帧、真人/桥接/房主添加的 Bot。不要为了修真人边沿去改全员 25 Hz 或加 Bot 延迟。
3. 用一份超过上限的真实格式录像做成 CI 产物：上传失败时试导出、离线后重启，再看本机磁盘与远端浏览器分别如何保留。重构数据结构时一并去掉画列表克隆所有正文；修复性能不必放弃关键帧。
4. **一次联合真机验收，不替用户拍板新功能**：Windows WebView2 冷开 → 改偏好 → 录一局 → 完全退出再开；手机/平板首次手势解锁音频、推杆+连点、多指取消/失焦、软横屏安全区与中文组词粘贴；有外接指针时，先移动它再右推摇杆。记录设备、OS/browser、SHA、CSS 尺寸/DPR、首个失败动作。Safari、Firefox、桌面随机端口跨重启和热机性能没拿到对应证据前继续标“未测”。

**最终判断**：保留当前全 Rust 前端和已经选好的十项美术。把时间花在“用户操作 → 权威一拍 → 完整录像 → 可恢复的文件”这条链上；修完它，用真设备验收兑现平台承诺，比重新拉一条重写分支有效。

