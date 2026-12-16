# Cloud Task Handoff (`tank-trouble-rust`, 单一默认分支 `main`)

本项目全部源码、9 路并行开发成果、原版反编译参考资产、历史对拍图、本轮完整对话记录以及 `C:\Users\USR\Desktop\WORK\tank` 全量原始归档均**已全部合入并保存在默认分支 `main` 上**（远端只保留唯一默认分支 `main`）。

## 1. `main` 目录结构总览

- `crates/tank_core/`：核心物理、迷宫生成、寻路距离场、8 种武器与装备逻辑（含可配普通弹上限与箱子设置）。
- `crates/tank_ai/`：Laika AI 导航、开局（`opening.rs`）、反弹躲避、特殊武器策略与 30 局对拍压测。
- `crates/tank_debug_app/`：渲染、视觉特效、HUD（侧视坦克 + 12 tick 跳分灰烟）、音效（`audio.rs` 31 组路由）、菜单（`menus.rs`）、输入排队与 60Hz 插值（`input.rs`、`interpolate.rs`）。
- `crates/tank_parity/` & `tools/parity/`：AS1 参考器、墙段匹配与 22 场景/多武器无头对比示例（`visual_parity.rs`）。
- `core_4399/` & `ref_classic_v403_diff/`：提取整理好的 4399 ActionScript 源码与 Classic v4.03 差异笔记。
- `gui_tank_original/`：完整来自本地只读参考目录 `C:\Users\USR\Desktop\WORK\tank` 的全部 7,531 个文件（含 `classic/`、`export_game/`、`export_game_assets/`、`swf/`、`xml/`、`shell_export/`、`ffdec/`、`ffdec.zip`、`TankTroublev40.swf`、`TankTrouble_dump_4399_and_classic.zip`、`dump_tank.txt`、`README.md`）。
- `local_assets/`：已导出的原版 PNG 皮肤包（`skins/4399_original/`）、31 个 WAV 音效（`sounds/4399_original/`）、历史 Flash vs Rust 并排对比图（`visual_parity_archive/`）、网页双 Laika Flash 包（`flash_2laika/`）与拆解精灵图。
- `docs/`：
  - `docs/CONVERSATION_MESSAGES.md`：本轮完整开发对话记录（175 条主交互）；
  - `docs/raw_transcript/transcript.jsonl`：原始全量交互事件日志；
  - `docs/坦克动荡逆向与复刻讨论_对话记录.md` & `docs/坦克动荡项目_文件位置与目标要点导出.md`；
  - `docs/gui_tank_README.md`、`docs/gui_tank_dump.txt`、`docs/PARITY_DIFF_REPORT.md`、`docs/sol_reports/`。

## 2. 合并后当前基线实测结果（`cargo check --workspace --all-targets` 全编译通过）

9 个 Wave-2 功能分支均已成功合入 `main`，合并后 `cargo test --workspace --no-fail-fast` 实测数据：
- `tank_core`：**86 passed / 0 failed**
- `tank_debug_app`（bin 单元测试）：**51 passed / 0 failed**
- `tank_debug_app`（`tests/sound_pack_audio.rs`）：**26 passed / 1 failed**（仅 `frag_fire_burst_and_wall_hits` 报 `0 wall hits`，需随 `tank_core` 新破片/碰撞逻辑适配）
- `tank_ai`（lib 单元测试）：**2 passed / 0 failed**
- `tank_ai`（`tests/battle.rs`）：**19 passed / 3 failed**（`dodges_a_visible_laser_aimer_before_the_player_pulls_the_trigger`、`seeded_laser_stops_steering_for_the_trigger_and_beam`、`p0_and_p1_duel_for_three_thousand_ticks_with_all_crate_weapons`，均受新合入的 `tank_core` 武器/箱子步进变化影响）

## 3. Cloud Task 接手后的待完成收尾清单

1. **修复上述 4 项合并后跨模块适配测试**：
   - 排查并修复 `tank_ai/tests/battle.rs` 的 3 个失败用例；
   - 排查并适配 `tank_debug_app/tests/sound_pack_audio.rs::frag_fire_burst_and_wall_hits`。
2. **完成桌面端主程序串联（`crates/tank_debug_app/src/main.rs` 及配套模块）**：
   - 把已合入的 `audio.rs`（`SOUND_PACK.md` 有接线方法）、`menus.rs`（`MENUS_4399_COMPARISON.md` 有接线接口）、`assets.rs` 扩展帧查询（`ASSET_PACK.md`）与 `hud.rs`、`tank_core` 可配置普通弹上限/箱子参数全部真正串进 `main.rs` 与 `render.rs`。
3. **继续推进对拍精修与验证（禁止启动 GUI 弹窗）**：
   - 如需要重新导出扩展贴图，修复 `tools/export_skin_pack.mjs` 中的 `Laika idle pixel difference: 246`；
   - 跑通以下无头全检并继续消减 `PARITY_DIFF_REPORT` 差异与视觉差距：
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
4. **交付方式**：完成后在 `main`（或推送更新分支/导出 `git diff` 补丁）交付结果，不要修改 `core_4399/` 与 `gui_tank_original/` 原始参考文件。
