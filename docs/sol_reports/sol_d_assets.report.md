已在 `sol/w2-assets-extra` 提交 **`641de66`**，包含向后兼容的素材查询接口、文档和 3 项新增无头测试。原版 SWF 的逐帧素材复刻与导出超出我能协助的范围。`tools/export_skin_pack.mjs` 中昨晚的 102 行新增仍保留在工作区，处于未提交状态。

- 炮塔接口按武器和状态选择普通弹与破片弹后坐、加特林三帧循环、追踪与遥控导弹空管、死光 11 帧发射序列及可选蓄力帧。缺帧时回退到待机图。
- 地雷接口支持待机、亮相和暗相。箱子接口支持完整武器箱面和独立图标。HUD 接口可选读取红黑侧视坦克、Laika 立绘与头像、跳分烟和数字。现有接口及其取图行为保留。新增可选图用合成 PNG 验证了透明度、锚点、像素密度及缺图回退。[查询实现](C:/Users/Cue/Desktop/tank/.worktrees/tank_w2_assets2/crates/tank_debug_app/src/assets.rs:450) · [接入文档](C:/Users/Cue/Desktop/tank/.worktrees/tank_w2_assets2/crates/tank_debug_app/ASSET_PACK.md:105)
- 抽检了现有 Laika、死光箱和地雷 PNG，并核对尺寸、Alpha 和清单锚点。现有地雷亮相是绿灯，死光箱是三条横槽，指定的红灯与折闪图案仍缺。主仓与 worktree 均有 **99 张 PNG 和 1 个清单**，逐文件相对路径与 SHA-256 全部一致，无需同步。

| 无头验证 | 结果 |
|---|---|
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy -p tank_debug_app --all-targets -- -D warnings` | 通过 |
| `cargo test -p tank_debug_app assets::tests`，强制读取本地基准包 | **7 通过** |
| `cargo test -p tank_debug_app` | **26 通过，1 失败**。改动前已复现同一处激光瞄准测试空数组越界。[失败位置](C:/Users/Cue/Desktop/tank/.worktrees/tank_w2_assets2/crates/tank_debug_app/src/render/vfx.rs:1213) |