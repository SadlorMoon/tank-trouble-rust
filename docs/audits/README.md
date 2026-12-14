# 独立审计、原版 Flash 32 拆解与复审归档索引（`docs/audits/`）

本目录完整归档了 `tank-trouble-rust` 在 **T6 全 Rust 前端重构、原版 4399 v4.0 视觉特效还原与 T6.11 收口**期间的全部外部独立审计、Adobe Flash Player 32 真机拆解、合并修复方案与两轮提交后独立复审报告（供任何接手本仓库的 AI Agent 或开发者直接查阅原始证据链）：

| 日期 | 文件 | 角色与范围 | 核心结论与后续状态 |
|---|---|---|---|
| 2026-12-10 | [2026-12-10_dots_audit_9ffb0b8.md](./2026-12-10_dots_audit_9ffb0b8.md) | `Dots (gpt-6.2-astra / ultra)` 对 `main@9ffb0b8`（T6 刚切默认后）首轮独立全仓审计 | `0 P0 / 9 P1 / 4 P2`；与小克 `T6.8` 审计合并后已在 `main@5e39105` 全部修完，并经小克 `main@472387e` 复查通过。 |
| 2026-12-10 | [2026-12-10_dots_4399_swf_visual_dissection.md](./2026-12-10_dots_4399_swf_visual_dissection.md) | `Dots (gpt-6.2-astra / ultra)` 基于历史 `99a7664` 未修改原版五份 SWF + `Adobe Flash Player 32.0.0.465` 实机抓帧的视觉与时间轴拆解 | 确立 `712×490` 舞台 vs `692×480` 战斗布局、四层遮挡合同、`GameTank#69` 俯视车 vs `Tank#304` 底栏侧视车、平地零尾迹与真撞墙车尾烟/碎石等原版事实基线（注：`#271` 护盾地面六边形在下方视觉对照审计中已进一步核实为初始化门不通过直接 `return` 的未激活死代码）。 |
| 2026-12-11 | [2026-12-11_dots_audit_9a0cde1.md](./2026-12-11_dots_audit_9a0cde1.md) | `Dots (gpt-6.2-astra / ultra)` 对 `main@9a0cde1`（T6.10 定稿后）独立全仓工程审计 | `0 P0 / 6 P1 / 5 P2`（隐藏 RNG 快照纠偏回放重锚、联机真人短按开火边沿、`>512 KiB` 长录像与可靠发送箱、局中切乱斗 `.ttrep` v2 同步、混合输入瞄准仲裁、房间内置 `ModBot` 队聊互通、回放 `O(T+A)` 预索引与白名单 SDK 打包）；已全部并入 `T6.11` 解决。 |
| 2026-12-11 | [2026-12-11_dots_flash32_vs_9a0cde1_visual_audit.md](./2026-12-11_dots_flash32_vs_9a0cde1_visual_audit.md) | `Dots (gpt-6.2-astra / ultra)` 将原版 Flash Player 32 与 Chromium `main@9a0cde1`（正式局 + `/?vfx=1` 十舞台）逐项视觉对照审计 | `0 P0 / 4 P1 / 7 P2`；确认保留 `T6.10` 十项右侧原版 Flash 画法，指出正式局 `11×4` 上对齐构图（`y=11` vs `y=79`）、紧凑窗右侧栏压最右列、近墙平行无碰撞误出烟、经典 1P–3P 底栏 `Tank.swf #304` 立体侧视坦克及展台脚本事件对齐（**注：用户明确拍板不还原 `P2-2` Laika 时间轴微表情**）。配套实帧对照板存放在 [`./images/`](./images/)。 |
| 2026-12-11 | [2026-12-11_unified_t6_11_repair_plan.md](./2026-12-11_unified_t6_11_repair_plan.md) | 综合小克 `T6.11`（`main@472387e`）与 Dots 上述三份报告的 4 阶段 16 项统一修复方案 | 经用户拍板定稿的执行契约（明确锁定红线：保留 T6 全 Rust 前端与 T6.10 右侧十项画法、不还原 Laika 微表情、不画护盾地面六边形、不做未拍板 `T7` UI）。 |
| 2026-12-11 | [2026-12-11_dots_t6_11_exec_and_reaudit.md](./2026-12-11_dots_t6_11_exec_and_reaudit.md) | `Dots` `T6.11` 全量实施 + **两轮提交后独立只读重审放行报告** | 首轮独立重审抓出并修掉“屏震时鼠标逆变换偏移”与“末拍切乱斗立即封存漏应用”两项边界 P1；第二轮独立重审复核通过（**`0 P0 / 0 P1`**，Linux 343 项 + Windows 全工作区 10 crate 全部测试通过、黄金物理指纹反向验证通过、三件 WASM/JS 干净重编逐字节一致）。补丁已于主干 `9b2c8a9` 合入，内容树 `e3a7f61` 完全一致；归档报告保留交付当时的状态。 |
| 2026-12-12 | [主分支工程审查及复现包](./2026-12-12_main_f952a9d/) | Codex 对 `main@f952a9d` 的代码审查与 Windows 实测 | 4 项 P1、10 项 P2、3 项 P3。优先关注录像保存、评测有效性、25 ms 时限和本地回放一致性。归档的是审查时的发现，未包含修复。 |
| 2026-12-14 | [2026-12-14_slim_audit.md](./2026-12-14_slim_audit.md) | 小克对 `main@2d1347a` 的全仓瘦身审计（旧文件、历史代码、网页传输） | 旧启动器等 8 个文件挪进 `backup/`；删掉旧特效画法和新旧对比（17 张图逐字节相同）；wasm 2.06→1.69 MB；服务器加 ETag/304 和局域网 gzip，别的设备首次打开 5.4→3.3 MB、再打开 2.1 MB→4 KB。 |

## 实帧对照板（`docs/audits/images/`，审计前 `main@9a0cde1` vs 原版 Flash Player 32）

- [`images/01-classic.png`](./images/01-classic.png)：原版 Flash 32 正常标题/2P/1P vs Laika 对局 vs `main@9a0cde1`（展示 `T6.11` 修复前的底栏侧坦与构图差异）
- [`images/06-geometry.png`](./images/06-geometry.png)：同 `712×490` 视口 + `11×4` 迷宫几何锚点与侧栏遮挡对照（`T6.11` 已修复上对齐 `y≈10` 与紧凑窗侧栏自动收起至底缘右下角）
- [`images/02-effects.png`](./images/02-effects.png)：死光、护盾、撞墙尾烟、激光、破片弹 — Flash 32 vs 网页展台实帧
- [`images/03-effects.png`](./images/03-effects.png)：加特林、追踪弹、遥控弹、木箱/地雷、蛮牛 — Flash 32 vs 网页展台实帧
- [`images/07-action.png`](./images/07-action.png)：Flash 32 原函数直接触发早期帧 vs 网页展台实帧
