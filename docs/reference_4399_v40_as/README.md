# Original 4399 Tank Trouble v4.0 Decompiled ActionScript Reference

本目录保存从 4399 原版 `TankTroublev40.swf` 及其 4 个外部素材 SWF（`Assets/GameTank.swf`、`Assets/Crate.swf`、`Assets/Laika.swf`、`Assets/Tank.swf`）完整反编译出的 ActionScript 1.0/2.0 明文源码，供对照审计 `crates/tank_core`、`crates/tank_ai`、`crates/tank_wasm` 与 `web/` 是否 100% 对齐原版行为。

> 仅包含文本反编译代码，不包含二进制 `.swf` 原文件。

## 源文件清单（SHA-256）

| SWF 模块 | 版本 / FPS | 大小 (bytes) | SHA-256 | 导出脚本数 |
|---|---:|---:|---|---:|
| `TankTroublev40` (`4399_TankTroublev40.swf`) | SWF8 / 25Hz | 382,713 | `beb18e24794449ac...` | 60 |
| `Assets_GameTank` (`4399_Assets_GameTank.swf`) | SWF9 / 12Hz | 10,126 | `d1e004d4c60e2c19...` | 2 |
| `Assets_Crate` (`4399_Assets_Crate.swf`) | SWF9 / 12Hz | 2,357 | `19c320ea8e280956...` | 1 |
| `Assets_Laika` (`4399_Assets_Laika.swf`) | SWF15 / 24Hz | 18,335 | `c5bafd71685fca0d...` | 1 |
| `Assets_Tank` (`4399_Assets_Tank.swf`) | SWF9 / 30Hz | 137,672 | `51d440c0b290c463...` | 5 |

## 核心模块对照地图（给审计 AI 的快速索引）

| 原版 4399 脚本 | 内容 | 对应本仓库实现 |
|---|---|---|
| `TankTroublev40/frame_01.as` | 全局常量（速度/寿命/尺寸/默认设置 `settingsUseNewMouseControl=false`） | `crates/tank_core/src/{config,tank,bullet,special,equipment}.rs` |
| `TankTroublev40/frame_53.as` | 迷宫生成、主循环、刷箱、开火、击杀/余震/冻结/重置状态机、计分与音效 | `crates/tank_core/src/{maze,battle,crate_pickup,special}.rs` |
| `Assets_GameTank/sprites/gameTank.as` | 坦克移动 5 子步、平滑贴墙纠偏、经典/新版鼠标控制、炮塔探针与开火触发 | `crates/tank_core/src/tank.rs`, `web/js/mouse_control.js` |
| `TankTroublev40/sprites/bullet.as` | 普通弹反射、子步、致死延迟与寿命 | `crates/tank_core/src/bullet.rs` |
| `TankTroublev40/sprites/{laser,aimer,fragbomb,fragbombfragment,gatling,gatlingBullet,homingbullet,mine,rCMissile,rCSignal,deathRay}.as` | 全部 7 种特殊武器逻辑与弹道 | `crates/tank_core/src/special.rs` & `crates/tank_core/src/special/*` |
| `TankTroublev40/sprites/{shield,shieldGraphic,elToro}.as` | 护盾与蛮牛（El Toro）装备逻辑 | `crates/tank_core/src/equipment.rs` |
| `TankTroublev40/sprites/tankTroubleAI.as` | 原版 Laika AI（寻路、瞄准、躲弹、拾箱） | `crates/tank_ai/src/*` |

## 全部反编译文件列表

| 模块 | 文件 | 行数 |
|---|---|---:|
| `TankTroublev40` | `TankTroublev40/frame_01.as` | 401 |
| `TankTroublev40` | `TankTroublev40/frame_07.as` | 53 |
| `TankTroublev40` | `TankTroublev40/frame_13.as` | 2 |
| `TankTroublev40` | `TankTroublev40/frame_19.as` | 66 |
| `TankTroublev40` | `TankTroublev40/frame_25.as` | 2 |
| `TankTroublev40` | `TankTroublev40/frame_31.as` | 93 |
| `TankTroublev40` | `TankTroublev40/frame_37.as` | 2 |
| `TankTroublev40` | `TankTroublev40/frame_43.as` | 82 |
| `TankTroublev40` | `TankTroublev40/frame_49.as` | 2 |
| `TankTroublev40` | `TankTroublev40/frame_50.as` | 3 |
| `TankTroublev40` | `TankTroublev40/frame_53.as` | 2415 |
| `TankTroublev40` | `TankTroublev40/frame_54.as` | 3 |
| `TankTroublev40` | `TankTroublev40/frame_57.as` | 125 |
| `TankTroublev40` | `TankTroublev40/frame_58.as` | 2518 |
| `TankTroublev40` | `TankTroublev40/init_Packages.Base64.as` | 219 |
| `TankTroublev40` | `TankTroublev40/init_Packages.MazeDataFetcher.as` | 187 |
| `TankTroublev40` | `TankTroublev40/init_Packages.MazeDataLoader.as` | 32 |
| `TankTroublev40` | `TankTroublev40/main_clip_events.as` | 1009 |
| `TankTroublev40` | `TankTroublev40/sprites/aimer.as` | 100 |
| `TankTroublev40` | `TankTroublev40/sprites/chatMessagesPanel.as` | 84 |
| `TankTroublev40` | `TankTroublev40/sprites/chatPanel.as` | 200 |
| `TankTroublev40` | `TankTroublev40/sprites/countdownPanel.as` | 23 |
| `TankTroublev40` | `TankTroublev40/sprites/gamePanel.as` | 218 |
| `TankTroublev40` | `TankTroublev40/sprites/multiplayerInfo.as` | 2 |
| `TankTroublev40` | `TankTroublev40/sprites/sprite_156.as` | 100 |
| `TankTroublev40` | `TankTroublev40/sprites/newGamePanel.as` | 121 |
| `TankTroublev40` | `TankTroublev40/sprites/randomGamePanel.as` | 125 |
| `TankTroublev40` | `TankTroublev40/sprites/sprite_166.as` | 106 |
| `TankTroublev40` | `TankTroublev40/sprites/scoreboardPanel.as` | 29 |
| `TankTroublev40` | `TankTroublev40/sprites/sliderEnabler.as` | 72 |
| `TankTroublev40` | `TankTroublev40/sprites/settingsPanelCloseButton.as` | 17 |
| `TankTroublev40` | `TankTroublev40/sprites/settingsPanelDefaultButton.as` | 17 |
| `TankTroublev40` | `TankTroublev40/sprites/settingsPanel.as` | 114 |
| `TankTroublev40` | `TankTroublev40/sprites/sliderChoice.as` | 72 |
| `TankTroublev40` | `TankTroublev40/sprites/elToro.as` | 206 |
| `TankTroublev40` | `TankTroublev40/sprites/fluidDiffuse.as` | 137 |
| `TankTroublev40` | `TankTroublev40/sprites/fluidLBM.as` | 184 |
| `TankTroublev40` | `TankTroublev40/sprites/fluid.as` | 136 |
| `TankTroublev40` | `TankTroublev40/sprites/scopeCircle.as` | 2 |
| `TankTroublev40` | `TankTroublev40/sprites/bullet.as` | 154 |
| `TankTroublev40` | `TankTroublev40/sprites/deathRay_temp.as` | 258 |
| `TankTroublev40` | `TankTroublev40/sprites/deathRay_dfgkdhg.as` | 363 |
| `TankTroublev40` | `TankTroublev40/sprites/deathRay.as` | 372 |
| `TankTroublev40` | `TankTroublev40/sprites/electricbullet.as` | 184 |
| `TankTroublev40` | `TankTroublev40/sprites/fragbomb.as` | 163 |
| `TankTroublev40` | `TankTroublev40/sprites/fragbombfragment.as` | 55 |
| `TankTroublev40` | `TankTroublev40/sprites/gatling.as` | 81 |
| `TankTroublev40` | `TankTroublev40/sprites/gatlingBullet.as` | 132 |
| `TankTroublev40` | `TankTroublev40/sprites/homingbullet.as` | 329 |
| `TankTroublev40` | `TankTroublev40/sprites/laser.as` | 125 |
| `TankTroublev40` | `TankTroublev40/sprites/mine.as` | 268 |
| `TankTroublev40` | `TankTroublev40/sprites/rCMissile.as` | 236 |
| `TankTroublev40` | `TankTroublev40/sprites/sprite_258.as` | 2 |
| `TankTroublev40` | `TankTroublev40/sprites/sprite_264.as` | 2 |
| `TankTroublev40` | `TankTroublev40/sprites/rCSignal.as` | 160 |
| `TankTroublev40` | `TankTroublev40/sprites/serverInfo.as` | 2 |
| `TankTroublev40` | `TankTroublev40/sprites/shield.as` | 102 |
| `TankTroublev40` | `TankTroublev40/sprites/shieldGraphic.as` | 249 |
| `TankTroublev40` | `TankTroublev40/sprites/tankTroubleAI.as` | 1222 |
| `TankTroublev40` | `TankTroublev40/sprites/leaveGame.as` | 2 |
| `Assets_GameTank` | `Assets_GameTank/sprites/sprite_68.as` | 6 |
| `Assets_GameTank` | `Assets_GameTank/sprites/gameTank.as` | 570 |
| `Assets_Crate` | `Assets_Crate/sprites/crate.as` | 81 |
| `Assets_Laika` | `Assets_Laika/sprites/sprite_28.as` | 2 |
| `Assets_Tank` | `Assets_Tank/frame_01.as` | 199 |
| `Assets_Tank` | `Assets_Tank/init_tank.as` | 2 |
| `Assets_Tank` | `Assets_Tank/init_Packages.Tank.as` | 84 |
| `Assets_Tank` | `Assets_Tank/sprites/accessoryBoxes.as` | 64 |
| `Assets_Tank` | `Assets_Tank/sprites/tank.as` | 10 |
