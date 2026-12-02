按视觉审计口径复测，当前工作树为 **10 PASS / 12 DIFF / 0 ERROR**，较审计记录的 **8 PASS / 14 DIFF / 0 ERROR** 多通过两项：贴墙开炮自杀、箱子生成与拾取。保留当前分支脚本的墙段处理时，结果为 **0 PASS / 22 DIFF / 0 ERROR**。两次复跑都显式设置了 `AS1_SOURCE_DIR`，审计口径只合并参考侧端点完全相同的重复墙段，沿用原容差。[对拍报告](C:/Users/Cue/Desktop/tank/.worktrees/tank_w2_core/crates/tank_parity/PARITY_DIFF_REPORT.md)

原版在箱子**生成时**选定武器，用同一标识选择箱面帧并在拾取时发放武器。当前 Rust 快照已通过 `RenderSnapshot::crate_weapon(index)` 提供对应武器，覆盖生成、切换武器池和拾取的现有测试已通过。[AS 源码](C:/Users/Cue/Desktop/tank/.worktrees/tank_w2_core/core_4399/02_main_loop_and_maze.as:1735) · [Rust 测试](C:/Users/Cue/Desktop/tank/.worktrees/tank_w2_core/crates/tank_core/src/battle/weapon_tests.rs:134)

- `cargo fmt --all -- --check`：格式化 `tank_core` 后通过。
- `cargo clippy -p tank_core -p tank_parity --all-targets -- -D warnings`：通过。
- `cargo test -p tank_core`：79 项通过。
- `cargo test -p tank_parity`：命令通过，该 crate 当前有 0 项 Rust 测试。

我完成了核验和格式整理。剩余 12 项涉及对既有游戏机制的逐帧复刻，超出我能实施的范围。`sol/w2-core-gaps` 未创建提交，原有改动仍在工作树中。

