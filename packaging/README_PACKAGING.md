# TankTrouble Rust 跨平台打包与分发指南

本目录提供三套开箱即用的跨平台发布脚手架，覆盖 **Android APK（Capacitor 6）**、**轻量级跨平台桌面包（Tauri v2）** 与 **原生 Rust 高性能二进制分发**。三套方案共享同一套确定性 Rust 内核（`tank_core` + `libm`），确保 Windows / Linux / macOS / Web / Android 全平台比特级一致。

---

## 0. 前置步骤：构建最新 WASM 产物

Android（Capacitor）与桌面壳（Tauri）均直接封装仓库根目录的 [`web/`](../web/) 静态 PWA 资源（含零 CLI 依赖的 `tank_wasm.wasm`，约 537 KB）。打包前请确保已更新 WASM 二进制：

```bat
:: Windows 一键构建并同步到 web\tank_wasm.wasm
tools\build_wasm.cmd
```

Linux / macOS 手动构建：

```bash
rustup target add wasm32-unknown-unknown
cargo build -p tank_wasm --target wasm32-unknown-unknown --release
cp target/wasm32-unknown-unknown/release/tank_wasm.wasm web/tank_wasm.wasm
```

---

## 1. Android APK 打包（Capacitor 6 封装 WASM PWA）

[`capacitor.config.json`](./capacitor.config.json) 已预设：
- `webDir: "../web"`：直接复用 [`web/`](../web/) 下的 HTML5 Canvas2D + WASM 引擎、虚拟摇杆与震动反馈；
- `server.cleartext: true` 与 `android.allowMixedContent: true`：允许局域网内直连 `ws://<LAN-IP>:18080` 自建联机服；
- `SplashScreen` 全屏沉浸式启动页（深色背景 `#0b0f19`）与 `StatusBar` 暗色叠加。

### 构建步骤

1. **初始化 Capacitor 6 工程**（在 `packaging/` 目录下执行，需 Node.js 18+ 与 JDK 17 + Android SDK）：
   ```bash
   cd packaging
   npm init -y
   npm install @capacitor/core@^6 @capacitor/android@^6 @capacitor/splash-screen@^6 @capacitor/status-bar@^6
   npm install -D @capacitor/cli@^6
   npx cap add android
   ```

2. **配置横屏全屏锁定**（编辑生成的 `android/app/src/main/AndroidManifest.xml`）：
   在 `<activity android:name=".MainActivity" ...>` 上添加：
   ```xml
   android:screenOrientation="sensorLandscape"
   android:configChanges="orientation|keyboardHidden|keyboard|screenSize|locale|smallestScreenSize|screenLayout|uiMode"
   ```
   若需隐藏系统导航栏实现真沉浸全屏，可在 `MainActivity.java` 的 `onCreate` 中调用 AndroidX `WindowInsetsControllerCompat` 隐藏 `systemBars()` 并设为 `BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE`。

3. **同步静态资源并构建 APK**：
   ```bash
   npx cap sync android
   # 方式 A：命令行直接打出 Debug APK
   cd android && ./gradlew assembleDebug
   # 产物路径：android/app/build/outputs/apk/debug/app-debug.apk

   # 方式 B：打开 Android Studio 签名打包 Release APK / AAB
   npx cap open android
   ```

> **免安装替代方案**：如果不打包 APK，直接运行根目录 [`Start_Web_Client.cmd`](../Start_Web_Client.cmd)，在手机浏览器访问 `http://<电脑局域网IP>:8080`，选择“添加到主屏幕”即可作为独立 PWA 全屏运行（含 Service Worker 离线缓存）。

---

## 2. 轻量跨平台桌面安装包（Tauri v2）

[`tauri.conf.json`](./tauri.conf.json) 使用系统原生 WebView 封装 [`web/`](../web/)，产物体积极小（约数 MB），支持 Windows（MSI / NSIS）、macOS（DMG / `.app`）与 Linux（AppImage / DEB），且 CSP 已内置 `'wasm-unsafe-eval'` 与 `ws:/wss:` 联机白名单。

### 构建步骤

1. **安装 Tauri v2 CLI 并初始化壳工程**（建议在独立临时目录或 `packaging/src-tauri` 中初始化）：
   ```bash
   cargo install tauri-cli --version "^2"
   cd packaging
   cargo tauri init \
     --app-name "TankTrouble Rust Arena" \
     --window-title "TankTrouble Rust · WASM Arena" \
     --frontend-dist "../web" \
     --dev-url "http://127.0.0.1:8080"
   ```

2. **应用本目录配置文件与图标**：
   - 将 [`tauri.conf.json`](./tauri.conf.json) 覆盖至 `src-tauri/tauri.conf.json`；
   - 由 [`web/icon.svg`](../web/icon.svg) 自动生成全平台图标（Windows `.ico` / macOS `.icns` / PNG）：
     ```bash
     cargo tauri icon ../web/icon.svg
     ```
     并将生成的图标路径填入 `bundle.icon` 字段。

3. **打包发布安装包**：
   ```bash
   cargo tauri build
   ```
   产物位于 `src-tauri/target/release/bundle/` 下对应平台目录。

---

## 3. 原生 Rust 高性能二进制发布（120Hz 桌面端 / 服务端 / CLI）

当需要 **120Hz 原生 `tiny-skia` 桌面观战端**、**外部 Stdio Bot 子进程挂载**、**权威联机与 REST 天梯服**或 **多线程 RL 训练器** 时，直接编译工作区原生 Release 二进制：

```powershell
# Windows 建议固定纯 ASCII 的 CARGO_TARGET_DIR，避免路径含中文时 MinGW ld 报错
$env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\tank-trouble-arena-target"

cargo build --release -p tank_debug_app -p tank_server -p tank_arena -p tank_ladder -p tank_rl
```

### 建议发布包目录结构

```text
TankTrouble-Rust-Release/
├── tank_debug_app(.exe)      # 120Hz 原生桌面客户端 + 回放工坊 + 残局接管 + 本地联机 Bot 桥
├── tank_server(.exe)         # 权威 25Hz WebSocket 联机服 + HTTP REST 天梯/回放 API
├── tank_arena(.exe)          # 无头批量对战器 + .ttrep / .telemetry.json 导出
├── tank_ladder(.exe)         # 四赛道 Glicko-2 天梯 CLI + Laika 守门员试炼 + 回放验真
├── tank_rl(.exe)             # 无锁多线程 VecEnv 吞吐基准与纯 Rust ES 自博弈训练器
├── themes/                   # 4 套声明式视觉主题 JSON（可自由扩充）
├── tools/
│   ├── llm_agent_bridge.py   # 实时大模型战术代理（纯标准库，支持 --mock / OpenAI / DeepSeek / Gemini / Ollama）
│   ├── sample_bots/          # striker_bot.py / support_bot.py 零依赖示例 Bot
│   └── verify_bot.py         # 上线前 2 秒合规与延迟体检脚本
└── docs/
    ├── ARCHITECTURE.md       # 系统架构、协议与防作弊说明
    └── BOT_SDK_黑盒开发指南.md
```

> **独立黑盒 Bot SDK 分发**：如需仅向参赛者分发不含源码的黑盒测试包，可直接运行仓库根目录工具 `python tools/package_bot_sdk.py`。
