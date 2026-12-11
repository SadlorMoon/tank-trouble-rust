# 坦克动荡 Rust｜T6 独立只读审计

**审计对象：** [main 固定提交 9ffb0b8776dcca4de78efd5be81e1ef540cfb533](https://github.com/SadlorMoon/tank-trouble-rust/tree/9ffb0b8776dcca4de78efd5be81e1ef540cfb533)。画面、键盘手感基线是 [2af1767 的 tank_debug_app](https://github.com/SadlorMoon/tank-trouble-rust/tree/2af1767ead2ebf8119736c976e2804c165d8a8ce/crates/tank_debug_app)，旧网页生命周期参考 [af6d8d8](https://github.com/SadlorMoon/tank-trouble-rust/tree/af6d8d858569f920845f62a5fd573c8034f0fd92/web)，不是早期 dev-arena，也没有拿老报告推定新代码有问题。

## 发布决定

**保留全 Rust 客户端；先修输入和存档，不建议推倒渲染器重写。** 最值得拦版本的不是 19 色贴图，也不是能否把 WASM 编出来，而是三件玩家马上能感知的事：**开联机菜单时服务器可能继续按住上一个键、残局接管的短按随屏幕刷新率消失、权威快照已把实战纠正但导出的回放还是旧局面。** 此外，正常刷新网页会丢重连凭据，录像退页/补传不是可靠交付，局域网偏好设置会互相覆盖。

**P0：无已证实项。** P1 是影响正常输入、身份、游戏状态或用户数据的缺陷；P2 是局部表现、性能、生命周期或测试质量问题。没有把未测设备推成 P0，也没有把“290 项通过”解释为全平台验收。以下 **逻辑实测** 是实际运行指定版本代码；**浏览器实测** 是云端 Linux 的 Chromium 131 无头；**静态** 是调用链可确认但未在相应设备/时序复现。代码链接均固定版本。

### 优先级与依赖

1. **本轮先修 A1–A4**：让输入有明确释放、按模拟 tick 消费；让权威修正能被录像描述；让补传先持久化后确认。A4 不依赖改协议，可先落地。
2. **再修 A5–A8**：把重连键、乱斗时钟、自动房间身份和偏好存储的归属理清。重连、迟入和录像测试应一起跑。
3. **A9 与 P2 同步验证**：旋转安全区改动小可尽早落；渲染/性能优化须对比测量，不要以追求数字替代真机试玩。

## P1｜正常使用会受影响

### A1　联机菜单/后台不能保证给服务器发「全部松开」〔静态〕

- **证据：** [`crates/tank_client/src/ui.rs:878–888`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/ui.rs#L878-L888)、[`crates/tank_client/src/ui.rs:2127–2136`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/ui.rs#L2127-L2136)、[`crates/tank_client/src/ui.rs:2921–2943`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/ui.rs#L2921-L2943)；隐藏页面取消 rAF：[`crates/tank_web/src/play_shell.rs:2589–2614`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L2589-L2614)；服务端保存并逐 tick 重用最后输入：[`crates/tank_server/src/room.rs:962–974`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_server/src/room.rs#L962-L974)、[`crates/tank_server/src/room.rs:1647–1654`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_server/src/room.rs#L1647-L1654)。
- **触发/影响：** 真人上一包仍是前进、转身或持续扳机，此时按 Esc 开菜单，或保持 WebSocket 连接切后台。客户端虽然清了本机状态，但菜单直接跳过发输入，隐藏页不再靠 rAF 发包；没有断线时，服务器仍可继续用旧输入。单纯失焦但仍正常绘帧，后续中性包可能迅速补上，不能把三种情况混成一个。
- **修复：** 在进入菜单、编辑/失焦、隐藏时立即向本局真人席发送中性键和清瞄准，不等下一渲染帧；恢复前拦截被按住的旧键。服务端提供适合后台客户端的输入过期保护。双端测试“按住→菜单/隐藏→连续 3 个服务器 tick”，断言对端广播的真人输入为 0。

### A2　残局接管在渲染帧而非模拟 tick 消耗短按〔逻辑实测〕

- **证据：** [`crates/tank_client/src/ui.rs:3032–3068`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/ui.rs#L3032-L3068)、[`crates/tank_client/src/replay_player.rs:647–668`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/replay_player.rs#L647-L668)；祖先 [`2af1767:crates/tank_debug_app/src/main.rs:1584–1597`](https://github.com/SadlorMoon/tank-trouble-rust/blob/2af1767ead2ebf8119736c976e2804c165d8a8ce/crates/tank_debug_app/src/main.rs#L1584-L1597)，既有测试 [`crates/tank_client/src/ui.rs:8368–8392`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/ui.rs#L8368-L8392) 每次恰喂 40 ms，掩盖问题。
- **实测：** 随仓 `01_master_vs_laika.ttrep`，进入 G 接管，按下并释放 A，再累计 40 ms。单帧 40 ms 得校验和 **2306536659640941914**；5 帧 × 8 ms 为 **13216823416294767962**，与不按键的 **13216823416294767962** 相同。没有用浏览器合成 key latency 充当硬件性能数据。
- **原因与影响：** 第一短帧已将边沿出队，接管计时器尚未满 40 ms；真正迈一步时取到的是空输入。反向的慢帧又可能让多个模拟步共用同一输入样本。这是接管路径的真实回归，不是本地 25 Hz 键盘队列本身失效。
- **修复：** 把键盘、触控、鼠标采样移入接管用的每个 40 ms 模拟步，渲染只读；用相同带时间戳的九连按在 40、16+16+8、5×8 及一次补两步的节奏下逐 tick 比对。

### A3　纠偏修好了联机画面，却没有修好回放历史〔逻辑实测〕

- **证据：** [`crates/tank_client/src/net_client.rs:1144–1187`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/net_client.rs#L1144-L1187)、[`crates/tank_core/src/replay.rs:718–735`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_core/src/replay.rs#L718-L735)。原测试 [`crates/tank_client/src/net_client.rs:1688–1733`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/net_client.rs#L1688-L1733) 只验证当前 Battle，不验证随后生成的录像。
- **实测：** 在原测试的正常快照纠偏场景额外导出 `.ttrep` 并 seek 到 tick 1：恢复后的实战/权威校验和为 **11782897200814666317**，录像为 **3572870799033813946**。相同 tick/round、有已录帧时，保留了旧起点和输入，录像中不存在此次纠正。同一局、不同 tick 走另一分支时，直接建立新 recorder，旧段也未先封存。
- **修复：** 兼容 v2 最简单的是先封段、标记中断，再从权威快照开新段；要交付单个逐帧还原文件，得有权威校正记录/受控的新格式，并对齐舍弃的区间。门禁应同时校验恢复后实战、导出再读、跨校正点 seek，区分同 tick 修正与跨 tick 跳转。

### A4　退页和离线补传是「尽力发送」，不是可靠保存〔静态；旧网页对照〕

- **证据：** [`crates/tank_web/src/play_shell.rs:40–43`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L40-L43)、[`crates/tank_web/src/play_shell.rs:1926–1964`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L1926-L1964)、[`crates/tank_web/src/play_shell.rs:1997–2023`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L1997-L2023)、[`crates/tank_web/src/play_shell.rs:2049–2072`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L2049-L2072)；本地与联机的退页分支 [`crates/tank_client/src/ui.rs:1004–1009`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/ui.rs#L1004-L1009)。旧页 [`af6d8d8:web/app.js:3925–3935`](https://github.com/SadlorMoon/tank-trouble-rust/blob/af6d8d858569f920845f62a5fd573c8034f0fd92/web/app.js#L3925-L3935) 是在尝试 beacon **之前** 先加入待传队列。
- **触发/影响：** ① `sendBeacon(true)` 只表示浏览器收下，未确认 HTTP 成功，当前代码不留本地副本。② 下次打开时先删整个本地队列再异步 POST；请求完成前关页就可能没有任何副本。③ 单项超过 192 KiB 直接不保存，最多五项，存储失败也不告知。④ 联机时退页直接返回 None，不会像本地局一样截取未完回合。服务端可能独有另一份正式录像，不能承诺当前页面已保存这段。
- **修复：** 用持久 outbox，以内容摘要做幂等键；生成字节就写，服务端明确确认才删，beacon 仅优化时效；超配额时给可见的导出选项。桌面随机端口不能只靠旧 origin 的 localStorage 找回。覆盖断网、5xx、回复前关页、重复投递、超 192 KiB、联机尚未完局退页。不要把无上限持久保存当作默认：有上限就明确提示。

### A5　刷新网页后无法按原席位重连〔静态；有明确前身〕

- **证据：** 旧页按服务器与房间写/读 sessionStorage：[`af6d8d8:web/app.js:3131–3135`](https://github.com/SadlorMoon/tank-trouble-rust/blob/af6d8d858569f920845f62a5fd573c8034f0fd92/web/app.js#L3131-L3135)、[`af6d8d8:web/app.js:3175–3184`](https://github.com/SadlorMoon/tank-trouble-rust/blob/af6d8d858569f920845f62a5fd573c8034f0fd92/web/app.js#L3175-L3184)、[`af6d8d8:web/app.js:3358–3364`](https://github.com/SadlorMoon/tank-trouble-rust/blob/af6d8d858569f920845f62a5fd573c8034f0fd92/web/app.js#L3358-L3364)。当前凭据只在 `NetClient` 字段和 Join/Welcome 中流转：[`crates/tank_client/src/net_client.rs:140–148`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/net_client.rs#L140-L148)、[`crates/tank_client/src/net_client.rs:328–339`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/net_client.rs#L328-L339)、[`crates/tank_client/src/net_client.rs:385–393`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/net_client.rs#L385-L393)、[`crates/tank_client/src/net_client.rs:405–420`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/net_client.rs#L405-L420)；新页重建 ClientApp：[`crates/tank_web/src/play_shell.rs:928–939`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L928-L939)。掉线时服务端确会保留席位：[`crates/tank_server/src/room.rs:530–540`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_server/src/room.rs#L530-L540)。
- **触发/影响：** 活跃对局刷新或标签被系统回收重载；仅同一个 WASM 实例内的断线重连尚可重用该字段。重新加载后同一昵称不等于原凭据，不能保证返回自己的车。当前切换不同服务器同名房间也没有按完整服务器+房间维度管理凭据。
- **修复：** 宿主按规范化的服务器地址+房间保存标签页级会话凭据，换房/离房清理；不要写入分享链接或公共偏好文件。验收区分同实例断网、刷新、换服务器同房名、已失效凭据。

### A6　乱斗刷箱时钟不在权威恢复数据中〔静态〕

- **证据：** 服务端的 `next_brawl_crate_tick` 是活动比赛的独立字段而非 Battle：[`crates/tank_server/src/room.rs:296–306`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_server/src/room.rs#L296-L306)，首波后按到期 tick 追加刷箱 [`crates/tank_server/src/room.rs:1854–1872`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_server/src/room.rs#L1854-L1872)；发送快照只序列化 Battle：[`crates/tank_server/src/room.rs:828–839`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_server/src/room.rs#L828-L839)。客户端 [`crates/tank_client/src/net_client.rs:1064–1085`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/net_client.rs#L1064-L1085) 自推同一时钟；[`crates/tank_client/src/net_client.rs:1144–1187`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/net_client.rs#L1144-L1187) 恢复时没有服务端的 due tick。
- **触发/影响：** 首波已经发生、下一次额外刷箱尚未到时，中途加入/重连或跳过若干 tick；新客户端在自己的第一步重新排“现在 + 50”，已有客户端则可能沿用旧 due。二者都不能保证等于服务端已排好的时间。结果是额外箱的尝试、RNG、checksum 有机会再次分岔。注意：正常同步开局并非每 50 tick 都错。
- **修复：** 把该时钟纳入有版本的权威快照，或改成让服务端广播确定性的刷箱尝试（失败也要同步）。在首波后的非整 50 tick 插入观战/重连，跨过至少两次额外刷箱逐步校验实战与回放。

### A7　T0.5 两阶段回显能防常规乱序，不能确认入座的仍是计划里的对象〔逻辑实测〕

- **证据：** [`crates/tank_client/src/net_client.rs:785–807`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/net_client.rs#L785-L807)、[`crates/tank_client/src/net_client.rs:823–861`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/net_client.rs#L823-L861)。等待 Bot 阶段只存预期人数和队伍表；回显阶段对比人数和队伍值，没有比对席位身份/角色/配置版本。主机权变与服务端明确报错有取消路径（:814–817、:467–470），这两项不该重复报错。
- **实测：** 基于原四席回显用例 [`crates/tank_client/src/net_client.rs:1388–1429`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/net_client.rs#L1388-L1429)，末次回显把计划的 Master4399 Bot 换作同队真人 P2，保持人数和队色不变。客户端仍然发出 StartMatch，没有错误。这里验证的是**客户端错误放行**，不是声称服务器在任意 ready 状态都会接受，也不等于随机联机必定退成 FFA。
- **修复：** 等待对象至少保存占用席位 ID、角色/指定 Bot、配置及成员集合版本；队表与那份成员集合绑定。成员替换、配置不一致时明确取消重排；长期等不到合格回显时可取消/重试，不要用固定延时开局。

### A8　支持 WebView2 随机端口的配置 API，在普通联网浏览器也共用一份私人偏好〔静态〕

- **证据：** [`crates/tank_web/src/play_shell.rs:1077–1082`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L1077-L1082)、[`crates/tank_web/src/play_shell.rs:1767–1779`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L1767-L1779)、[`crates/tank_web/src/play_shell.rs:1799–1818`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L1799-L1818)、[`crates/tank_web/src/play_shell.rs:1840–1859`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L1840-L1859)；后端唯一文件 [`crates/tank_server/src/http.rs:1044–1067`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_server/src/http.rs#L1044-L1067)。配置含音量、皮肤、昵称、触屏布局 [`crates/tank_client/src/ui.rs:1418–1457`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/ui.rs#L1418-L1457)；桌面明确支持 `--lan`：[`crates/tank_desktop/src/main.rs:30–35`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_desktop/src/main.rs#L30-L35)。[`docs/frontend_inventory.md:243–246`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/docs/frontend_inventory.md#L243-L246) 的本意是桌面壳跨端口保存。
- **触发/影响：** 两台设备正常使用同一房主/服务器提供的网页：一人改设置，另一人下一次加载时可将同一份服务端偏好覆盖到自己浏览器，包括昵称、键位布局与音量。单用户桌面使用 HTTP 落盘是合理的，不能以删除整个功能来修。
- **修复：** 普通网页使用每个浏览器自己的偏好；桌面原生壳使用仅供该用户的持久存储。服务端同时区分共享部署与桌面私有配置接口，而不是只隐藏一个前端按钮。回归覆盖两浏览器各自独立，同时保留桌面随机端口重启恢复。未对任何线上服务或真实用户数据进行探测。

### A9　手机软横屏：点击坐标转对了，刘海/系统手势留白转反了〔静态几何核对〕

- **证据：** 顺时针 +90° CSS：[`web/index.html:33–46`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/web/index.html#L33-L46)；指针/触摸正确逆映射为 `(x,y)=(物理 y, W−物理 x)`：[`crates/tank_web/src/play_shell.rs:410–429`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L410-L429)、[`crates/tank_client/src/touch.rs:252–278`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/touch.rs#L252-L278)；但安全区传入顺序是 `(左,上,右,下)`：[`crates/tank_web/src/play_shell.rs:683–707`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L683-L707)。接收方参数的确是逻辑上右下左：[`crates/tank_client/src/ui.rs:1266–1273`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/ui.rs#L1266-L1273)。
- **触发/影响：** 强制软横屏且物理四边 inset 不对称，逻辑左应按物理上（刘海）留空，当前会按物理下留空；逻辑上实际上对应物理右。对称屏、无 inset 或原生横屏会掩盖问题，不能据此推论一般触控命中也坏。
- **修复：** 从同一个逆变换导出四边，逻辑 `(上,右,下,左)=(物理右,下,左,上)`。用物理 `[47,2,34,0]` 断言逻辑 `[2,34,0,47]`，再上 iPhone/iPad 真机看两拇指能否够到、系统手势会否抢占。

## P2｜可见的小偏差、可维护性与性能

### B1　联网真 Laika 的名牌能识别身份，但车身/专属配色链路丢了该信息〔静态〕

- **证据/条件：** 联网 1v1 无队伍的 Laika 专用判断 [`crates/tank_client/src/net_client.rs:241–275`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/net_client.rs#L241-L275) 有结果；[`crates/tank_client/src/ui.rs:2977–3005`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/ui.rs#L2977-L3005) 将它传给头顶标签，交世界绘制的 `RenderOptions.laika_status` 却恒为 None。[`crates/tank_client/src/render.rs:329–345`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/render.rs#L329-L345) 据此传递 `laika=false`；同文件 [`crates/tank_client/src/render.rs:620–627`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/render.rs#L620-L627)、[`crates/tank_client/src/render.rs:704–714`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/render.rs#L704-L714) 决定贴图/弹体颜色。不是所有 2P 都应该是深灰，也不是要求给外部 Bot 伪造 Laika 思考。
- **影响/修复：** 真正的联机 Laika，HUD 可认对人，世界贴图/专属色仍走普通玩家路径。将“绘制 Laika 外观”与“本地可取 Laika 思考状态”分成独立字段；用真假 Laika + 自由组队三场渲染对照，不要用同一个可选 AI 状态充当两项条件。

### B2　静态迷宫底图命中缓存前仍每渲染帧扫描所有墙〔静态；无真机帧耗数据〕

- **证据/条件：** [`crates/tank_client/src/render.rs:158–185`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/render.rs#L158-L185) 混合全部墙端点，[`crates/tank_client/src/render.rs:301–325`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/render.rs#L301-L325) 每次 render 都调用；Canvas 缓存确实存在，[`crates/tank_web/src/canvas2d_painter.rs:929–953`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/canvas2d_painter.rs#L929-L953) 命中时不重绘。大迷宫和高刷新率下，单局不换墙也重复这项工作。
- **影响/修复：** 是可以明确删除的每呈现帧 O(墙数) CPU 成本，不等于已经证实某款 Android 卡顿。实体迷宫变化时算一次内容指纹，渲染键只拼指纹、静态绘制参数和 backing。保留同大小/同墙数不同结构、换皮、窗口/跨屏 DPR 回归，再用 P95/P99 评是否值得进一步优化。

### B3　导出的网页 boot 接口不幂等，重复挂载会叠加整个应用〔静态；非默认单次开页〕

- **证据/条件：** [`crates/tank_web/src/play_shell.rs:904–925`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L904-L925) 直接创建实例，[`crates/tank_web/src/play_shell.rs:1032–1078`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L1032-L1078) 的 rAF 强持有状态且回调被 forget，[`crates/tank_web/src/play_shell.rs:2436–2449`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L2436-L2449) 将 DOM 监听器永久挂在目标；默认 HTML 只主动启动一次。本项适用于同一文档重挂、宿主重复初始化，而非“每玩一局都漏”。
- **影响/修复：** 新状态替换当前指针不能释放旧 rAF/监听器；同一输入可落到多套实例，画布与资源随之滞留。最小改动是检测已启动实例并返回；若要允许重挂，返还 dispose 句柄并移除监听器、取消 rAF、关闭 WS/音频。不要把 Promise 一次性回调笼统算泄漏：成对退役与下一轮清理是已有实现，见 [`crates/tank_web/src/play_shell.rs:603–626`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L603-L626)、[`crates/tank_web/src/play_shell.rs:1434–1465`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L1434-L1465)。

### B4　T0.8 的「unexplained=0」不是所有武器任意帧零误差，也不是所有统计都有门禁〔逻辑实测〕

- **证据/条件：** [`crates/tank_sim_wasm/src/lib.rs:1467–1497`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_sim_wasm/src/lib.rs#L1467-L1497) 对 60 种子和三个已知窗口有有效断言；另一个八武器测例 [`crates/tank_sim_wasm/src/lib.rs:1766–1803`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_sim_wasm/src/lib.rs#L1766-L1803) 打全表，只对 Bullet 的指定类别及 Homing 的非随机姿态建立硬门槛。两种试验使用的样本/分类不同。
- **影响/修复：** 激光、碎弹、机枪、遥控、死光、地雷的特定指标变差时，表格可能变红而 CI 仍绿。保留隐藏信息造成的合理误差；对无歧义字段按武器增加硬断言，对已命名误差做有容限的固定样本预算，对 other 保存最小情景和差异字段。不要将下表的 26.10% 直接报成死光武器失效，更不要把所有观测缺失都当产品 Bug。

## 重新构建与验证账本

| 检查 | 本次做了什么、实际得到什么 | 不能证明什么 |
|---|---|---|
| 版本/范围 | 匿名克隆，`HEAD=9ffb0b8776dcca4de78efd5be81e1ef540cfb533`；祖先 `2af1767ead2ebf8119736c976e2804c165d8a8ce`。列出全部 **322** 个跟踪文件；逐模块对照核心 Rust、宿主边界、旧输入/回放、协议、SDK、网页与包装。按指定顺序读取 DECISIONS（46 行）、ROADMAP（550）、frontend_inventory（339）、Part 2（868 行，包括 21 条用户消息）；没有用“旧方案”替代最终决定。 | 全树纳入范围不等于对每行、每个像素、每个第三方依赖做形式验证。二进制以重编、哈希与行为核对；并未逐条反汇编。 |
| 原生单测 | Linux，Rust 1.100.1，锁文件，`RUSTFLAGS="-D warnings" cargo test --workspace --exclude tank_desktop --all-targets --locked`，独立构建目录，dev opt-level=1、debug=0。**9 个 crate，290 项通过、0 失败**。后续诊断用例不计入 290。 | 单独尝试 `cargo test -p tank_desktop --all-targets --locked`，因环境缺 `glib-2.0.pc >=2.70` 在 glib-sys 止步；不是证明源码编译错误。没有“十 crate 全绿”的结论。 |
| 云端 E2E | 使用同一提交的 `tools/e2e_smoke.py` 正常流程，仅在内存里替换硬编码 Windows .exe 路径为云端 Linux 调试配置可执行体：规则导出正常；4 bot × 2 局、644 ticks；真 WebSocket 4 席收到 45 广播；外部 Python 模板通过 `tank_arena connect` 35 帧中有 6 帧非零输入。 | 脚本打印的 “Windows” 是固定字样；**并没有运行 Windows 安装包/GUI**。短场非公网延迟、断线风暴或 8 台真机压力测试。 |
| 两套网页产物 | `cargo build --release --target wasm32-unknown-unknown -p tank_web -p tank_sim_wasm --locked`，web 用 **wasm-bindgen 0.2.130** 重新生成匹配胶水。云端无头 Chromium **131.0.6778.204**，真实 Rust 服务器，先随仓再重编，各完成 2 人本地局、Esc 菜单、加载 75 份皮肤文件、导入随仓 208 tick 录像、G 接管、Backspace 退出，两个页面均未报告 pageerror。840×580 CSS、DPR 1.25，两份都生成 1050×725 backing。 | 无头桌面短场没看到 panic ≠ 所有回调绝无重入；不是图像逐像素对齐、扬声器听测、iOS 音频解锁、120 Hz 性能验收。 |
| SDK 二进制 | 随仓/重编 WebAssembly 均 ABI 1、相同公共导出；Node 分别实例化各自的 WASM。普通炮、激光、追踪弹、死光四套演算，每套 60 步，含规则、存槽恢复，**246 项输出**逐项一致，摘要 `8f186c46ebe644186c54aee18d8f7f3d2612d180121270fe6e7317041f006eb2`。 | 样本一致不是所有输入等价，也不是字节一致。 |
| 特殊反向对照 | 另外在隔离副本中运行 A2、A3、A7 的诊断用例；针对 T0.4，仅将房间 Laika 可见视图替换为完整快照，原测试按预期从绿转红。固定提交的原 checkout 保持干净。 | 诊断副本不是修复补丁，不包含在提交中。 |

### 文件哈希：不要误读“重编一致”

| 文件 | 随仓 SHA-256 | 本次源码重编 SHA-256 |
|---|---|---|
| `web/pkg/tank_web_bg.wasm` | `5ff8253b8e7688a54e215b6da4b139eb2b584ab9835b672c90a6524b220041cb` | `8caed948a570096a19fcadb7a89c2edf1009d68f685c2fed6b1af1a144fe3da4` |
| `web/pkg/tank_web.js` | `92ea2aca6cd228632569277b6d8fc34b9af99cc911a04192e96f10455a0cc3a5` | `5a066c948587b8cbf7934e27da70c472faaad5d8f2b6afc564cf27a4b0985c83` |
| `sdk/sim.wasm` | `839e71312388098fba39da91e4eaeb23ee4b786e967a5856e003c007e6deccae` | `9569c58d3c5e77abd49aee26156cd2365081244bfbc10b76ae0ddb3a03a9a192` |

两套网页分别使用各自匹配的 JS+WASM。**既不能因为 SHA 不同就宣布旧包，也不能因为运行得一样就宣布字节可复现。** 建议随发布保存 rustc、目标、bindgen、优化器及参数、产物哈希；CI 用同一固定流水线做干净重建并跑浏览器加载和 SDK 行为金样本。

## T0 四项是否闭环？

| 项 | 本次判断 | 证据与边界 |
|---|---|---|
| **T0.4 隐身雷/服务器 Laika** | **针对已报问题闭环。** | 调用点 [`crates/tank_server/src/room.rs:1614–1625`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_server/src/room.rs#L1614-L1625)；独立构造隐藏雷并做正反两条视图断言的测试 [`crates/tank_server/src/room.rs:2276–2337`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_server/src/room.rs#L2276-L2337) 原状通过，撤过滤后该测试单独失败。支持“该服务端 Laika 分支只吃可见视图”，不推广成已验证任意 Mod 的一切可见性。 |
| **T0.5 编队开局** | **老错误已修；成员替换和录制恢复未闭环。** | 正常顺序为先配置/入座，再服务端确认队伍，才开局；人数错、全同阵营、明确错误有拦截，见 [`crates/tank_client/src/net_client.rs:823–920`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/net_client.rs#L823-L920)、[`crates/tank_client/src/net_client.rs:1316–1431`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/net_client.rs#L1316-L1431)。A7 是不同的边界。A3/A6 则是开局后的在线纠偏/补快照，不能仅拿开局绿色测试覆盖。 |
| **T0.7 Linux 警告、参数别名、迟到 tick** | **列明的路径通过；不是整个 Windows 产品验收。** | 9 个原生 crate 在 -D warnings 下无警告；[`crates/tank_arena/src/main.rs:332–349`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_arena/src/main.rs#L332-L349) 保留别名；[`crates/tank_arena/src/subprocess_bot.rs:450–470`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_arena/src/subprocess_bot.rs#L450-L470) 对有 round 者先比 round，有 tick 者用 != 丢过早/过晚，旧无标签回复仍是兼容模式；相关原生 Bot 用例 [`crates/tank_arena/src/tests.rs:459–483`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_arena/src/tests.rs#L459-L483) 随测试运行。缺失 round 就不能从数值本身识别刚好同 tick 的上一局，不应宣传无标签协议可严格对齐。 |
| **T0.8 SDK 单步** | **指定 60 种子与已知窗口闭环；“所有武器严格零漂移”不成立。** | 16,378 帧，723 项差异分类为：对手隐藏扳机 655、撞墙随机分支 58、刷箱 10、special_partial 0、unexplained 0；seed 36 的 12 帧、49 的 5 帧姿态漂移均 0，52 的指定帧 unexplained_pose 0。见 [`crates/tank_sim_wasm/src/lib.rs:1467–1497`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_sim_wasm/src/lib.rs#L1467-L1497) 和 B4。 |

八种起始武器（每种 12 局，关闭刷箱）的任一字段差异帧数 / 总帧数，属于**独立样本**：

| 普通弹 | 激光 | 碎弹 | 加特林 | 追踪 | 遥控 | 死光 | 地雷 |
|---|---|---|---|---|---|---|---|
| 177/4033 (4.39%) | 169/2708 (6.24%) | 724/5420 (13.36%) | 170/3541 (4.80%) | 2/2870 (0.07%) | 0/2277 | 357/1368 (26.10%) | 578/5778 (10.00%) |

其中普通弹非随机姿态差为 0，追踪弹为 0，死光有 3 帧被记为非随机姿态差；加特林的 other 17 帧。**“0 unexplained”有精确样本与分类边界。** 数字并不否认引擎同源；从受限 Bot 观测恢复出的模拟器不是从完整引擎快照恢复。

## 覆盖清单：哪些保住了、哪些没测

- **实现与资料。** 先按产品拍板与 T6 清单确定是“必须继承/有意变化/待定”；对照祖先的 input、interpolate、render、audio、replay/UI，既看模块也追调用者：例如 A2 是合格的键盘队列被外层在错误时机调用，A3 是 Battle 正确但 recorder 未随之修正。[`docs/DECISIONS.md:8–21`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/docs/DECISIONS.md#L8-L21)、[`docs/DECISIONS.md:36–46`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/docs/DECISIONS.md#L36-L46)、[`docs/ROADMAP.md:488–511`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/docs/ROADMAP.md#L488-L511)、[`docs/frontend_inventory.md:295–339`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/docs/frontend_inventory.md#L295-L339)。
- **`tank_client` / 本地。** 三区键盘、子帧边沿、共享扳机、鼠标真人槽、同一游戏循环的 Battle、插值、VFX、音效事件、回放 100-tick 关键帧与 G/Backspace 都有实际实现；本地鼠标输入进引擎已统一 f32 [`crates/tank_core/src/battle.rs:1009–1024`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_core/src/battle.rs#L1009-L1024)，不复报旧精度问题。关键帧除 Battle 外保存持续瞄准状态，见 [`crates/tank_client/src/replay_player.rs:246–270`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/replay_player.rs#L246-L270)、[`crates/tank_client/src/replay_player.rs:313–367`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_client/src/replay_player.rs#L313-L367)。本次没有做全部武器帧与原 Flash 的逐像素、逐样本听感比对。
- **`tank_web` / `web/`。** 入口是 Canvas、真正的 DOM input、文件输入以及模块初始化，见 [`web/index.html:49–70`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/web/index.html#L49-L70)，不是另一套手写业务 JS。19 色染色和 75 份原版皮肤资源、离屏迷宫底图、全武器 VFX 的绘制通路与 31 音效定义/测试均在；无头实测加载 75 份不等于拿 19 个颜色逐一验收。普通局中的 Promise 成对退役、换皮清 sprite/layer、失焦停止音效循环均可在源码追到；本次没有证实普通单次启动会一直泄漏离屏 Canvas 或稳定触发 RefCell panic。**不把“未发现”写成“无泄漏”。** 见 [`crates/tank_web/src/canvas2d_painter.rs:328–333`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/canvas2d_painter.rs#L328-L333)、[`crates/tank_web/src/play_shell.rs:754–774`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L754-L774)、[`crates/tank_web/src/play_shell.rs:2396–2405`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L2396-L2405)。
- **输入法、触屏、音频和 Mod。** 真 DOM 组词与 229 保护、焦点/剪贴板退路、pointer capture/cancel、+90° 触点逆映射存在；A9 特指安全边距，不是指针逆映射失效。音频有资源清单、按手势恢复、代次判别、单项解码失败退回默认；代码可追踪并非证明 iOS 中断恢复可用。见 [`crates/tank_web/src/play_shell.rs:1193–1234`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L1193-L1234)、[`crates/tank_web/src/play_shell.rs:2420–2432`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L2420-L2432)、[`crates/tank_web/src/play_shell.rs:2920–2981`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/play_shell.rs#L2920-L2981)、[`crates/tank_web/src/web_audio.rs:1145–1182`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_web/src/web_audio.rs#L1145-L1182)。未遍测每个 Mod 破图/坏音频、四指操作与所有系统输入法。
- **`tank_net` / `tank_server` / `tank_arena`。** 2–8 席、任意队伍、BotBridge、分队消息收发和限流不是纯菜单占位；原生真实连接用例包括带真人鼠标与队内消息的对局 [`crates/tank_server/tests/integration.rs:1844–1881`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_server/tests/integration.rs#L1844-L1881)、[`crates/tank_server/src/room.rs:2401–2433`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_server/src/room.rs#L2401-L2433)。后端按实际队伍过滤并录队聊，是要保留的；网页由真人怎么显示/发送还在等拍板，**不列缺陷**。不声称已经在公网用八台设备实际跑过。
- **`tank_core` / `tank_ai` / `tank_parity` / `tank_sim_wasm`。** 分开判断原版手感、多人规则扩展、Laika 的受限观测与仿真黑盒。全友伤以最终决定为准，普通弹与蛮牛已有明确回归 [`crates/tank_core/src/battle.rs:2473–2499`](https://github.com/SadlorMoon/tank-trouble-rust/blob/9ffb0b8776dcca4de78efd5be81e1ef540cfb533/crates/tank_core/src/battle.rs#L2473-L2499)。AI/golden/模拟器/协议一起纳入测试，但没有以覆盖了两类武器冒充所有装备所有排列都被独立实测；仿真器的不确定性用上面的分项数据陈述。
- **`tank_desktop`、SDK/随仓产物、外围文件。** 核过随机 loopback 端口、LAN 绑定、宿主注入、存储路径和静态资源部署分界；web/pkg 与 sdk/sim.wasm 见产物表。外围 bots、样例回放、launchers、tools、mods、资源清单纳入树盘点；四 bot、样例回放、BotBridge 实际走通。未做 Windows 安装面板、双开、Defender、WebView2 冷启动测试；未给所有素材与教学文档做逐字校对。

**明确排除的误报：** 蛮牛的撞墙修复、冲锋撞杀和车头反弹范围；自定义地图/Mod/联机/多人；全武器全友伤；T7 展示方案与队聊网页样式；按最终要求删除“坦克移动观战尾迹”。烟雾、导弹尾烟、蛮牛武器特效不是那项已删除的移动尾迹。用户决定提前切默认网页，也不等于当时已经做完设备验收。

## 建议只设三道放行门

1. **确定性门（CI）：** 不改随机种子的情况下，固定 40 ms 累积时间但改变 25/60/120 Hz 渲染切片；覆盖九连按、接管、Esc/隐藏、中性包。在线第二客户端同步观察；逐 tick 比较原始输入、实战与导入录像的 checksum，不仅检查“可播放”。
2. **数据门（CI + 桌面壳）：** 刷新重连到原位；乱斗在两次额外箱之间重连；4 人房最后时刻更换同队角色。保存断网、关页、重复提交、随机端口冷启、两个浏览器不同偏好。给出可见的保存状态，分别验证服务器文件、客户端待传记录与导入的录像，而不是只查 HTTP 200。
3. **真机门（人验；本次未测）：** iPhone/iPad Safari 的不对称安全区、中文组词/粘贴、双指转向开火和系统中断；macOS Retina Safari；Android Chrome 60 与 120 Hz；Firefox；Windows 实际 `tank_desktop.exe`/WebView2 125% 与 150% 缩放及随机端口重启。每组记 CSS/backing/DPR、前后台、连续十局缓存/内存、冷/热、P95/P99 帧耗与可听音效；保留同场景祖先参考图。未拿到这些数据前，可标“功能候选版”，不要标“全平台清晰流畅已验收”。

*未连接用户电脑，未使用本地 Codex 或本地插件，未新建独立 Work/Codex 任务；只在云端临时目录执行构建、回环实测及诊断，未向仓库提交或推送。*

