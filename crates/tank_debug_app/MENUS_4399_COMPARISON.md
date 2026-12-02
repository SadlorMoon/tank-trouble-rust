# 4399 菜单与独立模块对照

| 参考 | 模块行为 |
| --- | --- |
| `core_4399/01_init_defaults_and_modes/settings_defaults.as` | 默认启用七种特殊武器，普通弹 5 发、箱子 3 个、生成间隔倍率 1×、平滑碰撞开启。 |
| `mode_1p_vs_ai.as`、`mode_2p_local.as`、`mode_3p_local.as` | 提供 1P 对战 Laika、2P 本地、3P 本地。参战者顺序与坦克 ID 对应，颜色沿用履带色。双 Laika 观战为扩展模式，两辆坦克都标记为 AI。 |
| `core_4399/02_main_loop_and_maze.as` 第 820–858 行 | 名条横向跟随车心，纵向锚定迷宫局部 `max(10, y - 0.55 * scale)`，显示 18 px 队伍色文字，配深色描边与向下偏移 3 px 的黑色投影。开局 tick 0–49 全亮，tick 50 开始每 tick 减 10 个百分点，tick 59 归零。源码只为排名玩家创建名条，死亡会提前开始淡出。本模块为所选模式的所有参战者创建名条，并在死亡当 tick 隐藏。 |
| `DefineSprite_157_newGamePanel`、`DefineSprite_200_settingsPanel` 与 `openSettingsPanel` | 模式页采用原创布局，设置使用原创矢量图形和系统中文字体。开面板时请求暂停逻辑步进，应用后交还给上一界面。七种武器在四种模式都可独立选择。参考设置精灵在人机模式关闭激光以外的特殊武器。 |

## 设置如何生效

- `battle_settings()` 传出选择的普通弹上限和贴墙碰撞开关。当前内核在开火时额外封顶 5 发，选择 6–10 仍按 5 发执行。
- `new_random_battle()` 设置武器奖池。箱子上限为 0 时，通过空奖池关闭箱子。正数上限及自动刷新间隔仍由内核固定规则决定，面板会保存所选值。`crate_spawn_delay()` 可以按 AS2 的首箱及后续间隔公式计算倍率后的等待 tick。
- 随机开局默认关闭，开启后从勾选的武器均匀抽取。快速乱斗取 0.05× 等待时间，增设蛮牛抽签，其余特殊武器开局独立以 20% 概率附加护盾。抽签使用比赛种子与回合编号构造独立随机流。蛮牛和护盾共用内核的装备槽。

## 接入接口

1. 将鼠标位置反变换到 692 × 480 的舞台坐标后调用 `click()`。模式页支持 1–4 直接启动对应模式和 Enter 启动当前模式。已有对战时，Esc 返回对战。F4 打开或应用设置，设置页也可用 Enter 应用、Esc 放弃草稿。宿主根据 `pauses_battle()` 暂停逻辑 tick。
2. 收到 `StartMatch(mode)` 后，使用 `preferences().new_random_battle(...)` 创建对战，并依据 `mode.participants()` 分配本地输入与 AI。收到 `ApplySettings` 时，箱子奖池和开局装备可在新回合应用，普通弹设置与碰撞设置随新 `Battle` 构造。
3. 新比赛调用 `start_match()`。检测到自动回合切换或手动重开后，先 `configure_new_round()` 再取快照。每个逻辑 tick 用 `observe_snapshot()` 更新计时。`draw_name_tags()` 可接收与坦克相同的插值坐标和迷宫原点。结算冻结和重置阶段调用 `draw_round_summary()` 绘制胜负结果。

## 无头预览与测试

`cargo run -p tank_debug_app --example menus_preview` 向工作区的 `target/menus_preview/` 输出三张 1384 × 960 PNG。`mode_menu.png` 展示四种模式和对应键位，`settings_panel.png` 展示七种武器图标及勾选状态，`round_summary.png` 展示真实对战快照的胜利、平局与开局名条。预览使用系统中文字体，Windows 优先选择微软雅黑粗体。

独立模块由示例目标编译。运行 `cargo test -p tank_debug_app --example menus_preview menus` 检查菜单状态、设置、淡出曲线及结算绘制。
