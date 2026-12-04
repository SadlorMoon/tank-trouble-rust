# TankTrouble Rust — 4399 v4.0 原版高保真复刻（纯净基线）

本分支（`main`）专注且仅保留**最核心的最小目标**：用纯 Rust 1:1 高保真复刻 4399 版《坦克动荡》（TankTrouble v4.0）的原生手感、迷宫、全武器/装备特效、原版音效与 1:1 Laika AI，代码精简干净，作为后续逐步精修和按需增量扩展的纯净基线。

> 历史扩展实验（16 人 AI 竞技场、联机、WASM 网页端、天梯、RL 训练引擎等）完整归档在 `dev-arena` 分支，随时可按需挑选移植。

---

## 目录结构（仅 4 个核心 Crate + 原版素材）

| 目录 | 职责 |
| --- | --- |
| `crates/tank_core` | 固定 25Hz 确定性无头物理内核（5 子步滑墙纠偏、21 碰撞探针、7 子步反弹普通弹、7 种原版特殊武器、护盾/蛮牛、隐形地雷、道具箱、3 秒余震结算） |
| `crates/tank_ai` | 1:1 复刻原版 Laika AI（迷宫距离场、反弹预判、躲弹与全武器使用） |
| `crates/tank_debug_app` | 原生桌面客户端（支持 25Hz 原生 / 60Hz / 120Hz 平滑插值、4399 原版贴图与 30 条原版音效、完整爆炸/烟雾/死光/护盾特效、主菜单与调试沙盒） |
| `crates/tank_parity` | 4399 原版行为一致性校验工具 |
| `local_assets/skins/4399_original` | 4399 原版完整贴图包 |
| `local_assets/sounds/4399_original` | 4399 原版完整 30 条音效包 |

---

## 快速启动

### Windows 一键启动
双击根目录下的 `Start_4399_Classic.cmd`（自动编译发布版并启动，已处理中文路径编译兼容与防输入法弹窗）。

### 命令行启动
```bash
# 运行全部单元测试
cargo test --workspace

# 编译并启动桌面版（默认 60Hz 插值，按 F4 可在 60Hz / 120Hz / 25Hz 原生间切换）
cargo run --release -p tank_debug_app

# 启动默认 120Hz 插值或 25Hz 原生帧率
cargo run --release -p tank_debug_app -- --120hz
cargo run --release -p tank_debug_app -- --25hz
```

---

## 常用键位

- **P1 玩家**：方向键移动，`M` 开火（单人/多人模式自动匹配原版键位）
- **P2 玩家**：`E/S/D/F` 或 `W/A/S/D` 移动，`Q` / `Space` 开火
- **P3 玩家**：鼠标移动 + 左键开火
- **功能键**：
  - `Esc`：打开 / 关闭 4399 主菜单（切换 1P vs Laika、2P、2P+Laika、3P、双 Laika 等模式与武器开关）
  - `F4`：循环切换渲染帧率（`60Hz插值` ➔ `120Hz插值` ➔ `25Hz原生`）
  - `R`：重开当前回合
  - `U`：静音 / 取消静音
  - `V`：切换原版贴图 / 矢量模式
  - `1`–`0`：沙盒快捷切换武器与护盾/蛮牛，`C` 刷箱，`P` 显示碰撞探针
