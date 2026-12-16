# TankTrouble Rust — 纯正 4399 v4.0 全 Rust 复刻与公平 Bot SDK 竞技场

用纯 Rust 高保真复刻经典 4399 版《坦克动荡》（TankTrouble v4.0）：固定 25 Hz 确定性物理内核（黄金哈希锁死）、原版 10 种武器与装备（普通弹/激光/破片/加特林/追踪/遥控/死光/地雷/护盾/蛮牛）、原版贴图（含 `Tank.swf #304` 侧视坦克，现画在两侧玩家卡片上）与 31 种音效；战斗画面左右各一列玩家卡片（玩家自己上传的竖版静态或动态立绘、分数、道具、Bot 传话与作者），迷宫居中放大；采用**唯一纯 Rust 跨平台网页前端（`tank_client` + `tank_web` 直接驱动硬件加速 2D Canvas，公开 `web/` 手写业务 JS = 0 行）+ 轻量 Windows WebView2 桌面壳 `tank_desktop.exe`**，支持电脑浏览器、手机/平板触屏（无限角速摇杆）、桌面端与外部 SDK Bot（`tank_arena connect`）2～8 人自由编队全友伤对战、比特精确 `.ttrep` v2 回放，以及公平零作弊的黑盒 Bot SDK（`rules --json` + `sdk/sim.wasm`）。

> **AI Agent / 开发者接手先读这里（按优先级排序）**：
> 1. [`docs/DECISIONS.md`](docs/DECISIONS.md) — 单页权威产品边界、明确不做项与原版 4399 有意偏差清单
> 2. [`docs/HANDOFF.md`](docs/HANDOFF.md) — **跨 AI Agent 通用全量交接总手册**（10 个 crate 架构、已完成基线、红线门禁与构建命令）
> 3. [`docs/ROADMAP.md`](docs/ROADMAP.md) — 现状、任务单、`T1` 盲测提示词（附录 A）与最新执行反馈；已完成任务和旧记录在 [`docs/ROADMAP_历史.md`](docs/ROADMAP_历史.md)
> 4. [`AGENTS.md`](AGENTS.md) / [`CLAUDE.md`](CLAUDE.md) — 单主干规范、测试门禁与历史对话归档只读保护
> 5. [`docs/audits/README.md`](docs/audits/README.md) — 独立全仓审计、原版 Flash Player 32 真机视觉拆解、实帧对照图与 `T6.11` 两轮重审报告

---

## 仓库目录地图

```text
tank-trouble-rust/
├── crates/            # Rust 工作区（10 个 crate，详见下表）
├── web/               # 唯一纯 Rust Web 前端宿主（index.html + pkg/tank_web_bg.wasm，手写业务 JS = 0）
├── sdk/               # 面向外部 AI 的零作弊推演模拟器 sim.wasm、客户端封装与入门模板
├── local_assets/      # 4399 原版默认贴图包（含 #304 侧视坦克）与 31 种 WAV 音效
├── mods/              # 文件夹式社区资源扩展（skins/ sounds/ bots/ + 模板）
├── bots/              # 内置参考 Python Bot 与模板
├── backup/            # 2026-12-14 瘦身挪出来的旧东西（旧启动脚本等），游戏不读，见里面的 README
├── sample_replays/    # 黄金回归与演示用 .ttrep 对局回放
├── tools/             # WASM 构建（build_wasm.cmd / build_wasm.sh）、E2E 与浏览器冒烟、黑盒 SDK 打包、天梯与评测脚本
├── docs/              # DECISIONS / HANDOFF / ROADMAP / BOT_SDK 指南 / audits 审计归档 / 历史对话归档
├── Cargo.toml         # Rust 工作区与依赖锁配置
└── AGENTS.md          # 跨 Agent 开发与构建门禁规范（同见 CLAUDE.md）
```

---

## 10 个 Rust Crate 一览

| Crate | 职责 |
| --- | --- |
| `crates/tank_core` | 固定 25 Hz 确定性物理内核（迷宫、10 种武器/装备、2～8 人全友伤自由编队、`visible_for` 公平视野、`SimEvent`、`.ttrep` v1/v2 回放编解码与 `O(T+A)` 预索引） |
| `crates/tank_parity` | 原版 4399 Flash 反编译常量与规则一致性校验套件 |
| `crates/tank_ai` | 内置基准对手 Laika AI（含潜伏前亲眼所见地雷的公平记忆，严格受 `visible_for` 约束不透视隐身雷） |
| `crates/tank_net` | 二进制联机帧同步协议（含 `StartMatchChecked` 原子开局锁、真人鼠标扩展、`BotBridge`、同队 `say` 传话与乱斗快照尾帧） |
| `crates/tank_server` | 权威 25 Hz 多人联机 WebSocket + HTTP 服务器（真人短按开火边沿保护、非真人鼠标剥离、内置 `ModBot` 队聊互通、回环同源 `Origin` 保护配置/回放接口） |
| `crates/tank_arena` | 无头 Bot 竞技场 CLI（`rules --json` 单源规则导出、多子进程对战评测、`tank_arena connect` 外部 Bot 联机接入桥） |
| `crates/tank_sim_wasm` | 黑盒 Bot SDK 推演模拟器源码（产出 `sdk/sim.wasm`，60 种子 `16,378` 帧 `unexplained = 0`） |
| `crates/tank_client` | 纯 Rust 零 OS/浏览器依赖客户端内核（`Painter` 抽象、19 色染色贴图、9 连点队列、无限角速鼠标与触屏摇杆、呈现相机屏震精确逆映射、原版 4 层遮挡特效、`/?vfx=1` 十舞台展台、31 音效状态机、左右玩家卡片与立绘、角落队聊、4-Tab 菜单与百帧关键帧回放器） |
| `crates/tank_web` | `wasm-bindgen` + `web-sys` 浏览器薄壳（真实 DPR 硬件加速 Canvas 2D 合批、Web Audio 混音、透明 `<input>` 中文输入法与 `4 MiB` 可靠回放环） |
| `crates/tank_desktop` | 轻量 Windows WebView2 原生桌面壳（进程内嵌随机回环端口 `tank_server`，双击即玩） |

---

## 快速上手与常用开发命令

### 1. 运行游戏与诊断舞台
- **Windows 原生桌面壳**：`cargo build --release -p tank_desktop` 后双击 `target\release\tank_desktop.exe`；开局域网房间让朋友加入：`tank_desktop.exe --lan`（旧的 `launchers/*.cmd` 已移到 `backup/`）
- **浏览器网页端 / 联机服**：运行 `cargo run --release -p tank_server`（默认监听 `:18080`）
  - 正常对局入口：`http://127.0.0.1:18080/`
  - 纯 Rust 10 舞台特效展台：`http://127.0.0.1:18080/?vfx=1`
  - 8 车高负载 120Hz 性能压测场：`http://127.0.0.1:18080/?bench=1`（显式 `-- --bind 0.0.0.0:8080 --web-dir web` 则用 8080）
  - 局域网 / 外网的浏览器会收到 gzip 压缩的游戏文件（约 0.68 MB，原 2 MB），再次打开只做一次“没变”校验；本机（含桌面壳）不压缩；同一条连接能连续传多个文件，隔着外网打开更快

### 2. 测试、构建 WASM 与打包 SDK

```powershell
# 全工作区测试（Windows 10 crates；Linux/macOS 加 --exclude tank_desktop）
$env:RUSTFLAGS = "-D warnings"
cargo test --workspace --all-targets

# clippy 也是门禁，必须 0 条（改了 tank_client/tank_web/tank_sim_wasm 再按 AGENTS.md 跑一次 wasm 目标）
cargo clippy --workspace --all-targets --locked -- -D warnings

# 跨进程联机 + Arena + BotBridge 端到端冒烟
Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
py -3 tools/e2e_smoke.py

# 重编前端 web/pkg/* 与模拟器 sdk/sim.wasm（需 wasm-bindgen-cli 0.2.130，自动校验 Cargo.lock）
Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
cmd /c tools\build_wasm.cmd        # Linux / macOS：tools/build_wasm.sh

# 导出干净的 19 文件白名单黑盒 Bot SDK 包（目标需为空目录）
# 发布必须单独构建 Laika-only，不能复用含策略的默认 release 目录
$env:CARGO_TARGET_DIR = Join-Path $env:TEMP ("tank-sdk-" + [guid]::NewGuid())
py -3 tools/publish_sdk_blackbox.py --build --platform windows --out .\logs\sdk_blackbox_dist
Remove-Item Env:CARGO_TARGET_DIR
# 盲测训练包另加 --tier saver（省钱档限时 30 分钟）或 --tier free（自由档），两者只差包根的 budget.json；
# 可用 --arena 指向刚构建的同一个程序，再出另一档；发布时两档放进 sdk-blackbox 同一个分支的 省钱档/、自由档/ 两个文件夹，
# 分支根目录的 README.md 和 看进度.bat 用 --branch-root --out <分支根目录> 写出
```

- SDK 模拟器：Python 封装先 `python -m pip install wasmtime`；Node 直接使用 `sdk/sim_client.js`，没有 npm 依赖。黑盒包可以导出录像，但没有回放查看器。
- **Bot SDK 中文指南**：[`docs/BOT_SDK_4399_指南.md`](docs/BOT_SDK_4399_指南.md)

---

## 常用键位速查

| 场景 | 快捷键 |
| --- | --- |
| **本地对战** | **单人**：`WASD` + `Space`/`Q` 与 `方向键` + `M` 双键区通用（或经典鼠标 `Z` 切换） · **2P/3P**：`方向键+M` / `WASD+Q` / `IJKL+O`（或鼠标） |
| **全局控制** | `Esc` 菜单 · `F11` 全屏 · `R` 重开回合 · `U` 静音 · `V` 原版贴图/矢量切换 · `L` 名牌模式（透标/精简/隐藏） · `F4` 帧率信息 |
| **回放播放器** | `Space` 暂停/播放 · `←`/`→` 单帧步进 · `↑`/`↓` 跳到上/下一次击杀前 2 秒（也可点进度条上的击杀标记） · `[`/`]` 五档变速 |
