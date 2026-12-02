已提交到 `sol/w2-parity-audit`，提交为 `e8de11a`（`test(parity): audit AS1 wall matching and headless rendering`）。工作树干净，提交仅包含审计工具、墙段测试、文档和无头渲染示例。

- `cargo fmt` 和 Clippy 均通过。`cargo test -p tank_parity` 成功退出，该 crate 当前有 0 个 Rust 测试。Node 墙段测试 **3/3 通过**。
- AS1 对拍跑完全部 **22** 个场景，结果为 **8 PASS、14 DIFF、0 ERROR**。已验证默认源码查找、`AS1_SOURCE_DIR` 覆盖，以及无效路径下的错误报告。[本次对拍报告](C:/Users/Cue/Desktop/tank/.worktrees/tank_w2_parity/crates/tank_parity/target/PARITY_DIFF_REPORT.w2-verified.md)
- 无参考模式生成了 **9 张** 998 × 692 PNG。从本地归档读取参考图后，生成了 **5 张**并排图，并逐像素核对左右画面。临时图片目录已删除，提交未包含任何生成报告或 PNG。

额外复测确认，现有桌面渲染激光单测仍会在瞄准线生成前索引空数组。该单测及生产渲染代码均在本次提交范围之外。 [失败位置](C:/Users/Cue/Desktop/tank/.worktrees/tank_w2_parity/crates/tank_debug_app/src/render/vfx.rs:1213)