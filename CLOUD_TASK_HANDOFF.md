# Cloud Task Handoff (`tank-trouble-rust`)

本仓库是从本地 4399 经典坦克动荡 Rust 复刻项目同步上来的交接快照。`main` 分支保留了 Wave-1 稳定整合基线（附带无头参考资产与本交接说明），而昨晚与今日由并行编码代理产出的全部 Wave-2 成果分别存放在 9 个远端分支 `origin/sol/w2-*` 上。

## 1. 仓库资产分布（均已在 `main` 随仓携带）

- `crates/tank_core/`：核心物理、迷宫生成、寻路距离场、8 种武器与装备逻辑。
- `crates/tank_ai/`：Laika AI 导航、反弹躲避、特殊武器策略与对拍 runner。
- `crates/tank_debug_app/`：渲染、HUD、音效、菜单与 `F2` 双 Laika 对战调试程序。
- `crates/tank_parity/` & `tools/parity/`：AS1 参考器与 22 场景逐 tick 数值/视觉对拍工具。
- `core_4399/`：4399 原版 ActionScript 源码参考（纯文本 `.as`，约 0.26 MB）。
- `ref_classic_v403_diff/`：经典版本差异参考说明。
- `local_assets/skins/4399_original/`：已导出的 99 张原版 PNG 贴图与 `manifest.json`。
- `local_assets/sounds/4399_original/`：已导出的 31 个原版 WAV 音效与 `manifest.json`。
- `local_assets/visual_parity_archive/`：历史并排 Flash vs Rust 视觉对比 PNG（14 张）。
- `local_assets/flash_2laika/` & `local_assets/{crate,gametank,main}_sprites/`：网页双 Laika SWF 测试包及拆解精灵贴图。
- `tools/serve_flash_2laika.mjs`：本地双 Laika Flash 对战服务脚本。
- `docs/CONVERSATION_MESSAGES.md`：本轮完整开发对话记录（175 条核心问答与里程碑汇报，约 244 KB）。
- `docs/raw_transcript/transcript.jsonl`：原始全量交互事件日志（3.56 MB，便于追查工具命令与精确上下文）。
- `docs/坦克动荡逆向与复刻讨论_对话记录.md` & `docs/坦克动荡项目_文件位置与目标要点导出.md`：前期逆向分析与目标要点导出。
- `docs/gui_tank_README.md`、`docs/gui_tank_dump.txt`、`docs/PARITY_DIFF_REPORT.md`、`docs/sol_reports/`：原版抓包清单说明与各路测试报告。
- **全量原始备份分支 `origin/archive/gui-tank-full`**：完整存放原版只读备份目录 `C:\Users\Cue\Desktop\桂\tank` 的全部 7,531 个文件（约 94.33 MB，含 `classic/`、`export_game/`、`export_game_assets/`、`xml/`、`swf/`、`ffdec` 等）。因单分支超过 5,000 文件会影响部分平台 `Import code` 限制，故拆至独立归档分支存放，按需 `git fetch origin archive/gui-tank-full` 即可完整取用。

## 2. 待合入的 9 个远端分支清单（`origin/sol/w2-*`）

请先执行 `git fetch origin --prune` 拉全分支，再按推荐顺序逐一合入并验证：

| 推荐合并顺序 | 分支名 | 最新 Commit | 主要修改文件 | 已知状态与注意事项 |
| :---: | :--- | :--- | :--- | :--- |
| 1 | `sol/w2-core-gaps` | `490f07c` | `crates/tank_core/**` | 两轮提交完备。首轮 `f86aece` 通过 79 项 `tank_core` 单测与 `clippy`；次轮 `490f07c` 增加普通弹上限与箱子配置支持，合入后需重跑 `tank_core` 全测与 `run_parity.mjs`。 |
| 2 | `sol/w2-assets-extra` | `b03246c` | `crates/tank_debug_app/src/assets.rs`, `ASSET_PACK.md`, `tools/export_skin_pack.mjs` | `641de66` 已提交向后兼容的炮塔多帧/地雷/箱面/HUD 查询 API（`assets::tests` 7 项通过）；`b03246c` 为 `export_skin_pack.mjs` 扩展导出 WIP（本地运行会报 `Laika idle pixel difference: 246`，待修该校验）。 |
| 3 | `sol/w2-audio-4399` | `57e77a2` | `crates/tank_debug_app/src/audio.rs`, `SOUND_PACK.md`, `examples/sound_pack_check.rs`, `tests/sound_pack_*`, `tools/export_sound_pack.mjs` | 31 组音效路由与无音频设备降级封装完成，尚未接入 `main.rs` 主循环（合入后按 `SOUND_PACK.md` 接入并补跑 `cargo test`）。 |
| 4 | `sol/w2-menus-4399` | `f3ea204` | `crates/tank_debug_app/src/menus.rs`, `examples/menus_preview.rs`, `MENUS_4399_COMPARISON.md` | **已验收通过**：无头预览 `menus_preview` 8 项测试通过，`fmt` / `clippy` 通过。尚未挂入 `main.rs`。 |
| 5 | `sol/w2-hud-visual` | `da0ad21` | `crates/tank_debug_app/src/render/hud.rs` | **已验收通过**：侧视红黑坦克、内侧比分与 12 tick 跳分灰烟（8 项渲染/HUD 测试与 `clippy` 通过）。另保留了 `backup/w2-hud-pre-polish` 备份。 |
| 6 | `sol/w2-render-vfx` | `bd06a00` | `crates/tank_debug_app/src/render.rs`, `render/tank.rs`, `render/vfx.rs` | 已完成护盾/蛮牛/破片/击毁烟/激光虚线/抗锯齿精修，在独跑分支测试时 **30 passed** 与严格 `clippy` 通过；注意合入 `main` 时与 `main` 上 `vfx.rs` 的 2 行测试修复有轻微冲突，以本分支为最新并确认单测过关。 |
| 7 | `sol/w2-feel` | `ba99303` | `crates/tank_debug_app/src/input.rs`, `interpolate.rs`, `main.rs` | 828 行点射排队与 60Hz 插值平滑；独跑时除基线 `vfx.rs:1213` 外 **39 passed**。合入时请在 `main.rs` 顺带挂上 `audio.rs`、`menus.rs`、并清理/串联 `assets.rs` 与 `hud.rs`。 |
| 8 | `sol/w2-ai-fix` | `3dcb467` | `crates/tank_ai/**`, `tools/parity/duel_parity.mjs` | 包含 `opening.rs` 与 30 局双 Laika 压力矩阵；目前已知 `seeded_laser_stops_steering_for_the_trigger_and_beam`（`crates/tank_ai/tests/battle.rs:631`）存在 1 项失败，需合入后排查修复。 |
| 9 | `sol/w2-parity-audit` | `5a99695` | `tools/parity/*`, `crates/tank_parity/*`, `crates/tank_debug_app/examples/visual_parity.rs` | `e8de11a` 已过 `wall_matching.test.mjs` **3/3** 与 22 场景 **8 PASS / 14 DIFF**；`5a99695` 新增 `death_ray`/`rc_missile`/`mine_field`/`gatling_homing` 抓帧，待跑一次验证生成无头图无报错。 |

## 3. Cloud Task 接手后的标准操作流

1. **逐一合并与冲突处理**：从 `main` 拉新集成分支（如 `git checkout -b integrate/w2-all`），按上表 `1 -> 9` 顺序合并，解决 `main.rs`、`vfx.rs` 与 `tank_core` 新接口衔接（如让 `battle_settings` 把普通弹与箱子设置传给 `tank_core`，让 `main.rs` 接入 `audio` 与 `menus`）。
2. **修复已知遗留单测与脚本小问题**：
   - 修复 `tank_ai::tests::battle::seeded_laser_stops_steering_for_the_trigger_and_beam`；
   - 如合入后 `tank_core` 对拍与 `tank_ai` 因物理更新产生微调，顺手更新并重跑 22 场景 `node tools/parity/run_parity.mjs` 及 30 局 `node tools/parity/duel_parity.mjs`；
   - 修复 `tools/export_skin_pack.mjs` 中的 `Laika idle pixel difference: 246`（如果环境装有 Java + FFDec jar；无头环境下主要确保 `assets::tests` 全绿即可）。
3. **全量无头验收命令（禁止弹出 GUI 窗口）**：
   ```bash
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   cargo test -p tank_debug_app --example menus_preview
   cargo run -p tank_debug_app --example visual_parity -- --out target/visual_verify
   cargo run -p tank_debug_app --example sound_pack_check
   node --test crates/tank_parity/wall_matching.test.mjs
   node tools/parity/run_parity.mjs
   node tools/parity/duel_parity.mjs
   ```
4. **交付方式**：完成后请将最终修改导出为 `git diff` 补丁或 push 到集成新分支，不要改写 `core_4399/` 原版参考源码。
