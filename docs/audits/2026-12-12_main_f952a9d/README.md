# tank-trouble-rust 主分支审查报告

2026 年 12 月 12 日  ·  [SadlorMoon/tank-trouble-rust @ f952a9d](https://github.com/SadlorMoon/tank-trouble-rust/commit/f952a9dac5c7ae3de8156e7c42c701ea53752eac)  ·  Windows x64

[下载复现脚本和脱敏日志](./main-f952a9d-review-evidence.zip?raw=true) · [下载离线网页版](./report.html?raw=true) · [返回审计索引](../README.md)

> 本目录记录审查时的发现，未包含修复。正文引用的 `repro/` 和 `logs/` 位于 ZIP 内。解压后可按 `repro/README.md` 复现，使用 `SHA256SUMS` 核对各文件。

复现包 SHA-256 为 `c4adc49bb7973f734af25e857d747517d9efc66d3fc84d339194c2ba40679e15`。

## 结论

建议先修录像保存和评测可信度，再做大规模 Bot 对比。**有两处“成功”提示不能直接信任**。一处在服务端，保存接口返回成功时新录像可能已经被删。另一处在评测脚本，对手第一拍退出仍能让候选方以 100% 胜率通过。另有两项高优先级问题，涉及 25 ms 时限和本地沙盒录像复现。

本轮列出 **17 项问题，分为 4 项 P1、10 项 P2、3 项 P3**。优先级按本次审查的影响判断。P1 影响数据留存、评测公平或录像一致性，P2 影响特定功能、统计或交付验证，P3 影响易用性和诊断。性能建议另列，未重复计数。

| 处理顺序 | 涉及问题 | 建议验收标准 |
|---|---|---|
| 先保护录像 | 01、04、09 | 收到成功回执后文件可读，手动录像保留，回放末态与实局一致，长局可分段 |
| 再校准评测 | 02、03、07、08、10、13 | 异常对手可识别，超期回复不生效，事件计数与核心一致，结算有完成状态 |
| 恢复 Windows 复测 | 05、06、15 | 新检出后文档测试、冒烟和黑盒打包均按文档通过 |
| 处理联机与显示 | 11、12、14、16、17 | 一次按键只触发一次，重连保留原席位，记录与实际配置一致，性能面板可核对 |

### 哪些现有结果仍可使用

- 经典物理 3 项黄金测试均通过，包括随仓回放指纹。本轮没有发现需要改经典物理常量的证据。
- 在两次盲测的 26 份 JSON 中，18 份包含双方逐席统计，共 36 个席位。逐席检查未发现已经记录的崩溃、无效回复或超时。四份 `final-slot*.json` 中报告的最高延时为 18.609 ms。其余 8 份是汇总格式，无法据此复核对手的全部状态。**现有证据不支持推翻两次盲测的决赛结果。**
- 同一提交在 LF 检出、显式 UTF-8 环境下最终通过 369 项 Rust 测试和 Windows 端到端冒烟。默认 Windows 检出和编码组合仍可失败，见 05、06。一次联机集成测试未读到结算文件，后续单测三轮和全量一轮通过，见 13。
- 本次按 [docs/DECISIONS.md](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/docs/DECISIONS.md)、[docs/HANDOFF.md](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/docs/HANDOFF.md)、[docs/ROADMAP.md](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/docs/ROADMAP.md)、[docs/audits/README.md](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/docs/audits/README.md) 和 [docs/BOT_SDK_4399_指南.md](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/docs/BOT_SDK_4399_%E6%8C%87%E5%8D%97.md) 区分已定规则与异常。保留既有的经典物理、可见性、五键 Bot 输入和有意的视觉偏差。未将待定功能计为缺陷。

## P1 · 建议优先修复

### 01　录像可能刚保存就被删除，HTTP 仍确认成功

**实测复现，Release 服务端。** 在隔离的 `replays` 目录放入 100 份有效录像，命名为 `custom-000.ttrep` 至 `custom-099.ttrep`。连续上传两份不同的有效录像，两次均返回 `HTTP 200` 和 `ok=true`，两次按返回文件名检查都找不到新文件，目录仍为 100 份。

服务端写完后把目录中所有 `.ttrep` 按文件名字典序排序，删除最靠前的超额项。时间戳以数字开头，排在上述字母文件名之前。换一批排序靠前的手动文件，也有误删手动录像的风险。HTTP 层直接回报成功，Web 收到成功状态就确认上传并清掉待重试记录。普通目录只含规范时间戳文件时，不能据此推断每次保存都会出错。

**建议**　让自动录像使用独立目录或受管清单，只清理受管记录。串行完成提交和清理，排除本次写入，并在发回执前确认文件存在。混放 100 份手动录像、100 份自动录像、并发保存及写入失败都应覆盖。校验回执文件的内容摘要，并检查旧手动文件原样保留。

[tank_server/telemetry.rs 99–127](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_server/src/telemetry.rs#L99-L127) · [tank_server/http.rs 384–396](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_server/src/http.rs#L384-L396) · [tank_web/play_shell.rs 3350–3355](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_web/src/play_shell.rs#L3350-L3355)

证据见 `repro/retention.py` 和 `logs/verification.log` 末两行。

### 02　异常对手可以带来满分 PASS，显示 FAIL 时退出码仍可能为 0

**实测复现，Release Arena 和官方评测脚本。** 让测试进程读到第一条观测后正常退出。Arena 标出 `crashed_at=[1,0]`、`timeouts=0`。同样的对手参与种子 1、2 的换边评测，Laika 得到 **4 胜 0 负、100%、PASS，退出码 0**。换成每次返回无效文本的进程，Arena 能记录 10 次无效回复和 0 次超时。另一组让 Dummy 对 Laika，两战全败，脚本明确显示 **FAIL，退出码仍是 0**。

评测脚本把可解析的 Arena 结果直接标为有效，汇总时主要取候选方的超时，未完整读取双方的崩溃和无效回复。退出码只取决于运行错误数。核心在进程退出后沿用上一拍按键已有专门测试，保留这一兼容行为即可。比赛能继续和比赛有资格进入胜率分母是两个独立判断。

**建议**　先逐席保存原始健康字段，再按规则标记正常局、弃权局和无效局。无效对局单列，换边缺一局时明确整组状态。要求用作自动验收时使 FAIL、异常退出、无有效样本返回非零，可给现有只看执行成功的调用方保留兼容模式。同步检查另两套统计脚本，后两者为静态审查。

[tools/benchmarks/eval_4399_bot.py 150–198](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/tools/benchmarks/eval_4399_bot.py#L150-L198) · [tools/benchmarks/eval_4399_bot.py 216–269](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/tools/benchmarks/eval_4399_bot.py#L216-L269) · [tools/benchmarks/eval_4399_bot.py 654](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/tools/benchmarks/eval_4399_bot.py#L654) · [tank_arena/tests.rs 1305–1321](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/tests.rs#L1305-L1321) · [tools/benchmarks/cricket_tournament.py 342–406](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/tools/benchmarks/cricket_tournament.py#L342-L406) · [tools/benchmarks/weapon_drills.py 321–369](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/tools/benchmarks/weapon_drills.py#L321-L369)

证据见 `logs/stop.json`、`logs/invalid.json`、`logs/release-checks.log`、`logs/verdict.log` 和 `logs/archived.log`。

### 03　25 ms 限时下，明确晚发的动作仍可生效

**实测复现，Windows Release。** 测试进程回显正确的 round 和 tick。奇数拍立即回复并松开前进键，偶数拍从收到观测后等待约 25.3 ms，再回复前进。这样可通过录像判断输入是否真正生效，同时排除上拍按键延续造成的混淆。

| 120 拍测试 | 偶数拍实测最短等待 | 偶数拍前进生效 | 奇数拍前进生效 | Arena 超时计数 |
|---|---:|---:|---:|---:|
| 第一轮 | 25.351 ms | 59 / 60 | 0 / 60 | 1 |
| 验证包重跑 | 25.343 ms | 54 / 60 | 0 / 60 | 6 |

读线程向通道发送字符串，未保存整行到达时间。消费线程用剩余时间调用 `recv_timeout`，成功取到消息后只校验回合和拍号。系统调度延迟会改变窗口，具体次数会波动。单看 `max_latency_ms` 超过阈值无法区分晚发、排队和解析耗时，本例还记录了回复方发出前的等待及最终输入。

**建议**　读线程收完整行时记录单调时钟时间戳，与该次请求的绝对截止时间比较。分别记录收到回复和完成解析的耗时，Arena、BotBridge、房间 Bot 共用判定口径。用可控时钟测试截止前、恰好截止和截止后各一条，以及按时入队但延后消费的情况。

两份历史日志分别出现 37.692 ms 和 25.484 ms 峰值且零超时。这个实现能产生类似现象，历史日志缺少收包时刻，无法确定当时原因。联机两条路径本轮只比对了代码，表中比例限于本地 Arena。

[tank_arena/subprocess_bot.rs 321–331](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/subprocess_bot.rs#L321-L331) · [tank_arena/subprocess_bot.rs 423–472](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/subprocess_bot.rs#L423-L472) · [tank_server/room.rs 260–269](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_server/src/room.rs#L260-L269) · [tank_arena/connect.rs 453–466](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/connect.rs#L453-L466) · [docs/blind_tests/第2次.md 22](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/docs/blind_tests/%E7%AC%AC2%E6%AC%A1.md#L22)

证据见 `logs/wait-ms.txt`、`logs/edge.json`、`logs/edges-release.log` 和 `logs/verification.log`。

### 04　本地沙盒录像会遗漏重复操作、失败尝试和最后一拍的即时操作

**实测复现，真实 GameSession → 封存录像 → ReplayPlayer 跳到末尾。** 本地双人、712 × 490、先推进 25 拍。比较完整 `to_state_bytes()`，另以常规校验和作对照。

| 种子 | 之后的操作 | 实局和回放差异 |
|---:|---|---|
| 1 | 依次点按 `8`、`M`、`8`，每次后推进 1 拍 | 到第 28 拍，第二席实局余量 3，回放 2 |
| 1 | 同一拍点按两次 `C`，再推进 1 拍 | 实局 2 箱，回放 1 箱 |
| 78 | 点按一次 `C`，再推进 1 拍 | 两端都是 0 箱，校验和相同，完整状态字节不同 |
| 1 | 通过侧栏对应的即时刷箱方法操作，立刻封存 | 第 25 拍实局 1 箱，回放 0 箱 |
| 1 | 切换乱斗后推进 12 拍，作为对照 | 第 37 拍完整状态一致 |

录制端由操作前后的枚举差异和单个布尔量反推操作，无法表达同类重置或多次尝试。刷箱可能先消耗随机数再失败。侧栏的即时操作还可能落到录像末端 T，旧格式的步前动作在 T 没有输入行，播放端按约定跳过。

**建议**　从实际执行入口逐条记下有状态影响的操作，保留顺序、重复次数和可能消耗随机数的失败尝试。即时动作要么和下一拍一起执行和记录，要么显式编码成已执行的边界动作。保持旧格式 T 处未执行动作的兼容语义。验收时同时覆盖顺播、跳转、切段和立即封存，每例比较完整状态及继续推进后的结果。

[tank_client/input.rs 374–390](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_client/src/input.rs#L374-L390) · [tank_client/session.rs 1163–1223](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_client/src/session.rs#L1163-L1223) · [tank_core/battle.rs 969–979](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_core/src/battle.rs#L969-L979) · [tank_core/tank.rs 551–558](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_core/src/tank.rs#L551-L558) · [tank_core/crate_pickup.rs 536–565](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_core/src/crate_pickup.rs#L536-L565) · [tank_client/ui.rs 3882–3887](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_client/src/ui.rs#L3882-L3887) · [tank_client/session.rs 709–720](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_client/src/session.rs#L709-L720) · [tank_core/replay.rs 176–182](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_core/src/replay.rs#L176-L182) · [tank_client/session.rs 1668–1674](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_client/src/session.rs#L1668-L1674)

证据见 `repro/review_client.rs` 和 `logs/client-check.log`。以上范围限于启用这些操作的本地模式。

## P2 · 功能和验证缺口

### 05　Windows 常见 CRLF 检出会让三项指南校验失败

**双检出实测。** 本机 Git 开启 `core.autocrlf=true`，指南为 `i/lf w/crlf`。完整运行得到 **366 通过、3 失败**。Arena、模拟器按固定 LF 拆 Markdown 围栏，遇到 CRLF 后分别发生索引和解包失败。核心测试直接比较段落内部换行，报告事实表不一致。同一提交按 LF 重新检出，以上三项全部通过。

**建议**　在 `.gitattributes` 给指南固定 `text eol=lf`，测试读取时也将 CRLF 归一化，保留对内容本身的严格比较。找不到示例时给出节名和围栏诊断。用 LF、CRLF 两份等价输入验证均可读，再改掉示例中的一个数字，确认内容漂移仍会被拦住。

[tank_arena/tests.rs 1356–1366](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/tests.rs#L1356-L1366) · [tank_sim_wasm/lib.rs 964–973](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_sim_wasm/src/lib.rs#L964-L973) · [tank_core/sdk_facts.rs 298–307](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_core/src/sdk_facts.rs#L298-L307)

证据见 `logs/all-tests.log`、`logs/lf-results.log` 和 `logs/lf-confirm.log`。

### 06　中文 Windows 上按 README 运行冒烟脚本会读错编码

**双环境实测。** 本机 Python 3.12.10 默认子进程文本编码为 CP936。`py -3 tools/e2e_smoke.py` 在读取含中文的 Arena JSON 时出现 GBK 解码错误，随后 `json.loads` 收到空值。只改为 `py -3 -X utf8 tools/e2e_smoke.py` 即通过全部场景。

**建议**　为产生 UTF-8 的子进程显式设置 `encoding="utf-8"`，或者直接让 `json.loads` 读取 stdout 字节，并单独处理 stderr。增加一条包含中文角色名的默认编码回归。复测当前版本可临时使用 `-X utf8`。

[README.md 63–69](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/README.md#L63-L69) · [tools/e2e_smoke.py 181–185](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/tools/e2e_smoke.py#L181-L185) · [tools/e2e_smoke.py 196–214](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/tools/e2e_smoke.py#L196-L214) · [tools/e2e_smoke.py 320–335](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/tools/e2e_smoke.py#L320-L335)

证据见 `logs/e2e-native.log` 和 `logs/e2e-utf8.log`。

### 07　SDK 模拟器加载残局后可能多模拟几拍

**实测复现，随仓 sim.wasm 与核心对照。** 默认双 Laika、种子 1、第 292 拍，存活席位索引 1，核心处于 `Aftermath { ticks_left: 1 }`。从这条真实观测分别推进一拍空输入、一拍右转。核心已冻结，角度为 10°，Node 调用随仓模拟器得到 20°。

观测只传了阶段名，缺少剩余拍数。WASM 的输入结构没有接收阶段，构造世界时再从人数选择初始阶段。Python、Node 封装相互一致，仍可能与核心产生相同偏差。

**建议**　增加可选的阶段剩余拍数，随阶段一同恢复。在旧观测缺字段时记录近似处理范围。测试覆盖正常、结算倒数一拍、冻结中和切局，比较核心与已打包的模拟器。当前复现范围是跨阶段预测。

[tank_arena/protocol.rs 440–449](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/protocol.rs#L440-L449) · [tank_arena/protocol.rs 946–955](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/protocol.rs#L946-L955) · [tank_sim_wasm/lib.rs 255–281](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_sim_wasm/src/lib.rs#L255-L281) · [tank_sim_wasm/lib.rs 499–515](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_sim_wasm/src/lib.rs#L499-L515) · [tank_core/battle.rs 446–460](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_core/src/battle.rs#L446-L460) · [tank_core/battle.rs 1141–1166](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_core/src/battle.rs#L1141-L1166)

证据见 `repro/review_counts.rs`、`repro/late.js` 和 `logs/verification.log`。

### 08　乱斗额外刷箱未进入 BotBridge 事件，快照延迟时还会晚看一拍

**本地协议复现。** 用真实 `run_connect`、外部 JSON Bot 和受控的本地 WebSocket 对端。种子 4399、10 × 7 迷宫、乱斗、分散出生、最多 10 箱、倍率 1。核心第 502 拍确认产生 1 条 `CrateSpawned`。两次各处理 503 拍，Bot 均无超时。

| 同拍快照延迟 | Bot 观察到的箱子数，第 501 → 502 → 503 拍 | 第 502、503 拍刷箱事件 |
|---|---|---|
| 0 ms | 1 → 2 → 2 | 均为空 |
| 60 ms | 1 → 1 → 2 | 均为空 |

房间在常规步进后额外尝试刷箱。Bridge 保留的是这次操作前的事件，状态快照无法补齐刚发生的事件，同拍查询去重又会跳过迟到快照对应的观测。

**建议**　把这段确定性的额外刷箱和事件生成提取到房间与 Bridge 共用的步进逻辑，或随权威消息携带事件。先更新状态和可见事件再查询 Bot，快照只校正状态。相同种子分别测试立即、延迟、刷箱失败，保证事件恰好一次，并保持隐身信息过滤。

[tank_server/room.rs 2048–2054](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_server/src/room.rs#L2048-L2054) · [tank_arena/connect.rs 1150–1182](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/connect.rs#L1150-L1182) · [tank_arena/connect.rs 1036–1055](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/connect.rs#L1036-L1055) · [tank_arena/connect.rs 432–435](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/connect.rs#L432-L435)

证据见 `logs/bridge.log`、`logs/observations_0.jsonl` 和 `logs/observations_60.jsonl`。没有在公网做延迟注入。

### 09　服务端长局录像超过记录器上限后可能整局丢失

**记录器压力测试加房间代码审查。** 8 个席位每拍改变鼠标坐标。第 7,703 拍开始提示需要切段，第 25,000 拍还能导出。第 25,001 拍超过 200,000 条动作限制，记录器标为溢出，`build_replay` 返回空。按每秒 25 拍计算，这一极端输入约需 16 分 40 秒。实际触发时间取决于输入变化和其他动作。

客户端检查 `needs_segment()`，房间主要在换局时保存和重建。记录器失败后保存函数直接返回空，缺少可见错误。这里没有实际跑一场持续 17 分钟的八人真人联机。

**建议**　服务端在完成整拍及附加动作后检查切段条件，用精确边界状态启动下一段。写盘沿用异步路径，记录房间、局号、段号和失败原因。把上限缩小做回归，拼接多段后与连续运行的完整状态比较。

[tank_server/room.rs 403–416](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_server/src/room.rs#L403-L416) · [tank_server/room.rs 1932–1952](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_server/src/room.rs#L1932-L1952) · [tank_server/room.rs 1985–1987](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_server/src/room.rs#L1985-L1987) · [tank_server/room.rs 2061–2075](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_server/src/room.rs#L2061-L2075) · [tank_core/replay.rs 719–731](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_core/src/replay.rs#L719-L731) · [tank_core/replay.rs 814–838](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_core/src/replay.rs#L814-L838) · [tank_client/session.rs 1226–1229](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_client/src/session.rs#L1226-L1229) · [tank_client/net_client.rs 1330](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_client/src/net_client.rs#L1330)

证据见 `logs/counts.log`。

### 10　Arena 低估部分开火和拾箱次数

**实测复现。** 把 Arena 产出的录像逐拍交给核心重放，直接读取事件，对照 `per_slot`。

- 种子 3，禁用箱子，对手 Dummy。索引 0、2、4、6、8 点按，此后从 10 持续按住。事件发生在 0、2、4、6、8、251，共 6 次，Arena 报 5 次。达到容量时核心不锁住触发状态，腾出位置后持续按住也能触发，统计只看按键上升沿会漏记。
- 种子 1，双 Laika、乱斗刷箱、间隔倍率 0.1，运行 500 拍。核心拾箱数 `[2,1]`，Arena 报 `[1,1]`。索引 125 的护盾拾取未改变当前武器枚举。
- 默认配置双 Laika 种子 1 至 60 的对照组，双方统计合计 333 次开火、1 次拾箱均匹配。默认对照对装备场景的覆盖很低。

**建议**　按 `WeaponFired`、`ToroChargeStart` 和 `CratePicked` 等核心事件统一聚合，明确连续动作计数口径，复核选取精彩录像的评分。以这两条固定种子和默认组做回归。已验证的是统计误差，尚未发现由此直接改变对局胜负。

[tank_arena/runner.rs 774–868](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/runner.rs#L774-L868) · [tank_core/battle.rs 1229–1255](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_core/src/battle.rs#L1229-L1255) · [tank_core/crate_pickup.rs 369–373](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_core/src/crate_pickup.rs#L369-L373)

证据见 `logs/edges-release.log`、`logs/counts.log` 和 `repro/review_edges.rs`。

### 11　桌面模式下一次 F11 发送两条全屏切换指令

**Chromium 隔离环境实测。** 加载仓库中的桌面初始化脚本和随仓 Web 构建，替换 IPC 接收端使其只记录消息。进入双人局后按一次 F11，捕获到两条 `toggle_fullscreen`。初始化脚本在捕获阶段发送一次，Web 键盘处理又通过宿主命令发送一次。桌面层还有独立的窗口按键处理分支。

**建议**　只保留一个主处理入口，其他入口仅在消息尚未消费时接管。验证普通按键、长按重复、输入框焦点及浏览器模式。发布前用原生 WebView2 实测一次进入、再按一次退出。本轮已经测到两条 IPC，未直接观察原生窗口是否闪回。

[tank_desktop/main.rs 41–53](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_desktop/src/main.rs#L41-L53) · [tank_desktop/main.rs 527–530](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_desktop/src/main.rs#L527-L530) · [tank_desktop/main.rs 569–586](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_desktop/src/main.rs#L569-L586) · [tank_client/ui.rs 1903–1907](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_client/src/ui.rs#L1903-L1907) · [tank_web/play_shell.rs 3889–3918](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_web/src/play_shell.rs#L3889-L3918) · [tank_web/play_shell.rs 2749–2769](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_web/src/play_shell.rs#L2749-L2769)

证据见 `logs/browser-result.json` 中的 `normal[1]`。

### 12　重连太早会覆盖原席位凭据，旧连接释放后仍只能观战

**真实本地 Release 服务端、WebSocket 和 NetClient 联合复现。** 测试客户端 A 是座位 0，B 是座位 1。开局后令 A 的新连接先于旧连接关闭抵达。此时服务端保留旧席位并给新连接观战身份。关闭旧连接和观战连接，等待 300 ms 后做两次对照。

| 重连使用的状态 | 返回席位 |
|---|---|
| 客户端收到观战 Welcome 后自动保存的状态 | 无，仍为观战 |
| 初次进入房间时留作对照的原始状态 | 成功回到座位 0 |

服务端只允许已离线座位被认领，这个保护应保留。客户端收到任何 Welcome 都替换凭据，Web 会话保存也沿用新值。正常断开后再重连已有测试通过，风险集中在消息先后顺序。

**建议**　区分原席位、临时观战和主动观战。已有席位暂时忙时保留原凭据，服务端返回可重试状态。仅在成功认领、主动放弃或确认失效后替换。回归覆盖旧连接仍在、刚释放和已失效三种情况，防止两个在线客户端同时控制一席。

[tank_server/room.rs 848–855](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_server/src/room.rs#L848-L855) · [tank_server/room.rs 904–923](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_server/src/room.rs#L904-L923) · [tank_client/net_client.rs 423–435](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_client/src/net_client.rs#L423-L435) · [tank_client/ui.rs 1074–1091](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_client/src/ui.rs#L1074-L1091) · [tank_web/play_shell.rs 2554–2581](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_web/src/play_shell.rs#L2554-L2581)

证据见 `repro/review_rejoin.rs` 和 `logs/verification-final.log` 的 `Live local reconnect` 行。不记录真实凭据值。

### 13　外部 Bot 结算窗口短，合法的收尾写入可能被中断

**独立实测。** 测试 Bot 接到 `end` 先写 `received`，完成工作再写 `completed`。零延迟组完成，100 ms 组只留下 `received`。`send_end` 忽略非阻塞发送结果，随后关闭过程只给约 4 × 5 ms 就可能终止进程。这里验证了收尾中断，尚未复现发送队列满时直接丢失 `end` 的分支。

另在 LF 检出的首次全量运行中，联机集成测试有一次找不到 `receiver_log.json`。它正是在收到 `end` 时写文件。单独重跑 3 轮、最终全量 1 轮均通过。缺少故障当次的写入轨迹，不能把这次偶发失败直接归因于收尾窗口。

**建议**　区分逐拍超时和结算超时。限时等待写线程送出结束消息、关闭输入并等待子进程退出。超时应明确记录，在可控延迟、队列积压、正常退出和永久不退出四种情况做测试。

[tank_arena/subprocess_bot.rs 502–525](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/subprocess_bot.rs#L502-L525) · [tank_server/tests/integration.rs 1903–1906](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_server/tests/integration.rs#L1903-L1906) · [tank_server/tests/integration.rs 2129–2131](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_server/tests/integration.rs#L2129-L2131)

证据见 `repro/end_check.py`、`logs/verification-final.log`、`logs/lf-results.log` 和 `logs/bridge-test-1.log` 至 `bridge-test-3.log`。

### 14　服务端结算日志可能把自定义分队标为混战，漏标外部 Bot

**静态判断，需落盘集成测试。** 显式分队会关闭兼容字段 `team_2v2`。结算生成模式字符串只看该字段和人数，形如 `[0,0,1,1]` 的四人显式分队可能记作 `4p_ffa`。`is_bot` 只看服务端是否创建本地 Bot 实例，外部 BotBridge 席位不在该集合。

**建议**　在开局时固化实际队伍和席位角色，生成结算记录时按真实配置归类。对照普通 1v1、内置 2v2、自定义 2v2、混战和混合 Bot 房间读回日志核验。这一项影响统计分析，未证明会改动核心计分。

[tank_server/room.rs 1623–1636](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_server/src/room.rs#L1623-L1636) · [tank_server/room.rs 1650–1664](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_server/src/room.rs#L1650-L1664) · [tank_server/room.rs 2001–2024](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_server/src/room.rs#L2001-L2024)

## P3 · 文档、参数和诊断

### 15　按文档先构建完整版，再导出黑盒 SDK 会被拒绝

**实测复现。** 普通 Release 构建后的 Arena 含完整版资源。README 和交接文档只指定 `--out`，使用该产物时触发 `full game binary is not publishable`。这个保护是正确的，缺少的是可执行的打包前置步骤。

**建议**　文档显式使用 `--build --platform windows`，并给 SDK 设置独立 `CARGO_TARGET_DIR`，避免覆盖常规 Arena。保留白名单和哈希校验。本轮隔离重建成功，得到 17 个文件及 SHA256SUMS，Python 与 Node 封装对照通过。

[README.md 75–76](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/README.md#L75-L76) · [docs/HANDOFF.md 126–129](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/docs/HANDOFF.md#L126-L129) · [tools/publish_sdk_blackbox.py 698–700](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/tools/publish_sdk_blackbox.py#L698-L700) · [tools/publish_sdk_blackbox.py 799–813](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/tools/publish_sdk_blackbox.py#L799-L813)

证据见 `logs/sdk-default.log`、`logs/sdk-build.log`、`logs/sdk-tests.log`、`logs/sdk-verify.log`、`logs/sdk-sim.log` 和 `logs/sdk-starter.json`。

### 16　Arena 接收零拍比赛和不属于本局的起始席位

**命令行实测和代码核对。** 双 Dummy 搭配 `--max-ticks 0 --start-weapon 7:mine` 正常退出，返回 0 拍、1 平局。参数 7 在两人局中没有对应席位，初始化时被静默跳过，装备选项有相同处理。批量参数写错后，汇总文件看起来仍是正常对局。

**建议**　在创建子进程前统一检查拍数大于零，所有起始配置都落在实际席位范围内。非法参数带上原值、有效范围并非零退出。若确实需要零拍做配置检查，单独标注，不计入比赛统计。

[tank_arena/main.rs 275–282](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/main.rs#L275-L282) · [tank_arena/runner.rs 490–505](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/runner.rs#L490-L505) · [tank_arena/runner.rs 596–604](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/runner.rs#L596-L604) · [tank_arena/runner.rs 921–932](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/runner.rs#L921-L932)

证据见 `logs/release-checks.log`。

### 17　Web 性能报告中的资源字节数明显偏低

**随仓网页实测。** 使用 `?bench=1` 时显示 80 个皮肤文件、1,470 字节、WASM 为 0 字节。磁盘上对应的 80 份 PNG 合计 1,001,179 字节，`tank_web_bg.wasm` 为 1,850,455 字节。磁盘大小只能做原始资源量对照，不能用来推算缓存命中和压缩后的网络流量。

皮肤累计量一直增加，导出字段只在为零时更新，因此容易停在第一个资源大小。WASM 字节数初始为零，标准启动路径未调用赋值入口。

**建议**　统一从累计量读取皮肤数据，单独处理显式覆盖。区分文件原始字节和网络传输量，无法获取时显示未知。用两份不同大小的资源和重复加载检查合计值，再核对冷缓存与热缓存。

[tank_web/lib.rs 493–495](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_web/src/lib.rs#L493-L495) · [tank_web/lib.rs 514–549](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_web/src/lib.rs#L514-L549) · [tank_web/lib.rs 799–803](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_web/src/lib.rs#L799-L803)

证据见 `logs/browser-result.json` 中的 `benchmark.payload` 和 `logs/resources.json`。

## 性能优化建议

### 优先减少批量评测的诊断数据

Release Arena，种子 1，纯内置 Laika，每次 10 局，每组 3 次。计时取完整进程墙钟时间除以总拍数的中位数，含启动、运行和读取标准输出。表中保留原始测试一轮的体积数据，时间字段会带来少量字节波动。

| 席位数 | 总拍数 | 每拍中位耗时 | 原始 JSON | 仅去掉 `pre_death_2s` 后重新序列化 |
|---:|---:|---:|---:|---:|
| 2 | 2,696 | 0.0422 ms | 37,953 B | 889 B |
| 8 | 6,577 | 0.1027 ms | 767,927 B | 3,107 B |

八席样本的输出体积可少约 **99.6%**。目前每拍构建坦克摘要和思考信息，命中时复制关键帧。建议批量胜率评测增加可选简报模式，在采集入口跳过这段工作，保留现有详细模式供复盘。对照固定种子的胜负、录像摘要、超时数和逐席统计完全一致，再测进程总耗时与峰值内存。这个比例只描述数据量。

[tank_arena/runner.rs 563](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/runner.rs#L563) · [tank_arena/runner.rs 680–690](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/runner.rs#L680-L690) · [tank_arena/runner.rs 873–915](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/runner.rs#L873-L915)

原始读数见 `logs/release-checks.log`。

### 再测快照复制、构造观测和逐拍分配

- `visible_for` 克隆整份快照后过滤隐藏内容。Arena 已构造一份可见快照，外部 Bot 构造观测时又过滤并收集墙段。建议按同一拍、相同可见权限复用公共只读数据，单独生成个人和队伍字段。切图时让迷宫缓存失效。先核对隐藏目标、所有者附带计数和队内消息都与现有结果一致。
- 客户端每拍克隆上一帧，有 AI 时再生成过滤后的视图。先测 2 席和 8 席下的分配次数，再评估缩短借用范围、复用暂存区。第 10 项改成核心事件统计后，也可减少每席扫描前后快照的工作。
- 本次没有实测这些改动的加速比。优先比较同种子、相同 Bot 组合下的每拍 P95、P99 和峰值内存，避免只用均值决定是否合并。

[tank_core/snapshot.rs 388–394](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_core/src/snapshot.rs#L388-L394) · [tank_arena/protocol.rs 667–678](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/protocol.rs#L667-L678) · [tank_arena/runner.rs 637–659](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_arena/src/runner.rs#L637-L659) · [tank_client/session.rs 1234](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_client/src/session.rs#L1234) · [tank_client/session.rs 1304–1309](https://github.com/SadlorMoon/tank-trouble-rust/blob/f952a9dac5c7ae3de8156e7c42c701ea53752eac/crates/tank_client/src/session.rs#L1304-L1309)

### 浏览器基线和真机验收

隔离 Chromium，1280 × 720、DPR 1，`?bench=1` 运行约 6.5 秒、474 帧。末尾 300 帧统计中，绘制均值 3.079 ms、P95 为 4.1 ms、P99 为 4.7 ms、最大值 7 ms。动画回调平均间隔 13.804 ms，报告 72.44 FPS。普通双人模式未捕获页面错误，看到一次录像保存 HTTP 200。该回执本身不能证明持久化成功，见第 01 项。

采样时宿主还有编译负载，测试窗口短。绘制时间和实际呈现帧率是不同指标。**这组数字不足以判断 120 Hz、移动端耗电或触控体验。** 建议先修第 17 项，再用实机分别测冷启动、稳定帧率、8 席高负载和后台恢复，每组记录设备、浏览器、DPR、刷新率及丢帧分布。

## 审查范围和验证记录

本次在独立检出中审查同一主分支提交。仓库含 10 个 crate、81 个受版本控制的 Rust 文件，约 94,058 行。按文档、入口、状态流转和可复现风险抽查关键实现，结合全工作区测试、发布版进程、随仓 WASM 和浏览器验证。上述行数是仓库规模，关键路径做了深入审查，其余部分依靠全量测试覆盖。未修改受版本控制的源码，未提交、推送或部署。

| 模块 | 主要检查内容 | 验证边界 |
|---|---|---|
| `tank_core`、`tank_parity` | 经典黄金项、确定性、录像、状态、事件、既有对照用例 | 未新采集 Flash 真机样本 |
| `tank_ai`、`tank_arena` | 可见视图、批量实战、外部进程、统计、时限、评测脚本 | 未评定策略强度上限，未重跑两次完整盲测 |
| `tank_net`、`tank_server` | 消息、重连、补快照、录制、储存、统计 | 本机回环及受控对端，未动线上或局域网实例 |
| `tank_client`、`tank_web`、`tank_desktop` | 输入、回放、IPC、浏览器运行、性能面板 | 未实测 WebView2 窗口、Android、iOS 或真实高刷设备 |
| `tank_sim_wasm`、SDK 和工具 | 交付白名单、示例、跨语言封装、残局预测、指南校验 | 使用随仓 WASM，未从源码重编并比对二进制 |

### 结果汇总

| 项目 | 本轮结果 |
|---|---|
| Windows，Rust 1.100.1，`-D warnings`，全工作区所有目标 | CRLF 366 通过、3 失败。LF 首次 368 通过、1 失败，独立重跑该失败项 3 次均通过，最终 LF 369 / 369 |
| 经典规则 | `two_classic_arsenals_have_fixed_physics`、`two_natural_rounds_first_wave_restart_and_next_round_full_state`、`shipped_replay_fingerprints` 均通过 |
| Release 冒烟 | 默认 CP936 路径失败。UTF-8 通过规则、4 Bot × 2 局共 644 拍、4 人 WebSocket 45 拍和 BotBridge 35 拍 |
| 黑盒 SDK | 打包脚本测试 9 / 9，隔离构建及 17 文件与 SHA256SUMS 验证通过。Python 3.12.10 和 Node 24.22.3 封装对照通过，Python 模板实战 2 局无超时、无效回复或崩溃 |
| 格式和静态检查 | LF 检出下 `cargo fmt --all -- --check` 报 63 个文件存在格式差异。普通 Clippy 完成，短格式日志有 102 行带位置的警告，未按独立缺陷计数。建议分批处理，避免与逻辑修复混在一个大补丁里 |
| 复现工具 | 独立验证包可在已有 Windows 构建上编译和运行，详见 `repro/README.md`。`logs/bundle-verified.log` 为打包前的整套执行结果 |

### 修复后最小回归清单

1. 保留黄金常量，在 LF、CRLF 检出上运行全量测试，检查所有 SDK 指南样例及事实表。默认中文 Windows 编码下直接执行 README 冒烟命令。
2. 保留 100 份手工录像再上传，按返回名读取并校验数据。重复 04 的四组操作，逐一比对顺播、跳转和末帧完整状态。缩小分段阈值覆盖 09。
3. 比较正常、立即退出、无效输出、临界超时和结算延迟的受控进程。确认胜率分母、进程返回码、录像按键和超时计数一致。
4. 对照残局阶段和乱斗事件，复跑重连顺序及统计测试，并确认自定义组队与 BotBridge 角色落盘正确。
5. 在 WebView2 验证 F11 和窗口状态，再用移动端和目标高刷设备采样。保持 WASM 和 SDK 发布物与对应的修复版本同步。

随附 ZIP 含报告、复现脚本和脱敏日志。日志有多次独立运行，调度相关数值可能不同，正文注明了各组的取样来源。代码链接固定到本次提交，后续主分支更新不会改变定位。
