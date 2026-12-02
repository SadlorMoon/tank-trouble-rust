# 4399 原版音效包

来源为 4399 内层 `TankTroublev40` SWF。以 FFDec 的 `xml/TankTroublev40.xml`、`export_game/sounds/` 和 `export_game/scripts/` 为准，与 `core_4399` 中的游戏逻辑交叉核对。SWF 为 25 帧/秒，包含 30 个已链接的 `DefineSound`、133 个零样本流头，以及 0 个音频流块和时间轴音效触发标签。

## 音轨与触发

| SWF ID | 链接名 | WAV 文件 | 原版触发 |
| --- | --- | --- | --- |
| 2 | `soundMineLand` | `mine_land.wav` | 地雷落地 |
| 3 | `soundHomingFire` | `homing_fire.wav` | 跟踪和遥控导弹发射，脚本变量为 `soundHoming3` |
| 4 | `soundHoming2` | `homing_ping.wav` | 跟踪导弹按迷宫距离发出提示 |
| 5 | `pingpong` | `bounce_0.wav` | 反弹版本 0，源 PCM 为静音 |
| 6 | `pingpong2` | `bounce_1.wav` | 反弹版本 1，源 PCM 为静音 |
| 7 | `soundPoof` | `poof.wav` | 普通炮弹、跟踪导弹和遥控导弹自然到期 |
| 8 | `soundLaser` | `laser.wav` | 激光发射 |
| 9 | `soundFragBomb` | `burst.wav` | 破片弹和地雷各叠放三次，蛮牛撞墙放一次，脚本变量为 `soundExplosion3` |
| 10 | `soundMineActivate` | `mine_activate.wav` | 地雷的激活提示 |
| 11 | `soundFragmentHit` | `fragment_hit_0.wav` | 破片触墙版本 0 |
| 12 | `soundFragmentHit2` | `fragment_hit_1.wav` | 破片触墙版本 1 |
| 13 | `soundCrateLand` | `crate_land.wav` | 箱子落地 |
| 14 | `explosion5` | `explosion.wav` | 坦克击毁第一层，脚本变量为 `soundExplosion` |
| 15 | `soundRemoteSignal` | `remote_signal.wav` | 遥控发射后的出站信号 |
| 16 | `soundBullet` | `bullet.wav` | 普通炮弹开火和投放地雷 |
| 17 | `soundFragment` | `frag_fire.wav` | 破片弹发射 |
| 18 | `soundMineDetonateCharge` | `mine_countdown.wav` | 地雷倒计时，脚本变量为 `soundMineDetonate` |
| 19 | `click` | `click.wav` | 两种设置滑块操作，源 PCM 为静音 |
| 20 | `explosion3` | `explosion_layer.wav` | 坦克击毁第二层，脚本变量为 `soundExplosion2` |
| 21 | `soundMineArm` | `mine_arm.wav` | 地雷感应到坦克，同时停止激活提示 |
| 22 | `explosion4` | `explosion_alt.wav` | SWF 保留的备用音轨，已核对的脚本无绑定或播放调用 |
| 23 | `soundHoming` | `homing_lock.wav` | 跟踪导弹首次锁定或更换目标 |
| 24 | `crateSpawn` | `crate_spawn.wav` | 箱子生成，脚本变量为 `soundCrate`，源 PCM 为静音 |
| 25 | `soundDeathRayCharge` | `death_ray_charge.wav` | 死光蓄力，从轨道第 1 秒开始 |
| 26 | `soundDeathRayFire` | `death_ray_fire.wav` | 死光发射，同时停止蓄力音 |
| 27 | `soundGatlingMotor` | `gatling_motor.wav` | 加特林转速达到 `GATLINGSPINSPEED - 1` 时进入循环 |
| 28 | `soundGatlingMotorStart` | `gatling_start.wav` | 加特林按下扳机开始升速 |
| 29 | `soundGatlingMotorStop` | `gatling_stop.wav` | 松开扳机，按释放时的转速计算播放起点 |
| 30 | `soundGatlingShot` | `gatling_shot.wav` | 加特林每 3 tick 一发，源 PCM 为静音 |
| 31 | `load` | `ui_click.wav` | 箱子拾取和模式界面的点击，脚本变量为 `soundClick` |
| — | — | `empty_stream.wav` | FFDec 的 `-1.wav` 来自空流头，导出成单帧静音占位 |

反弹还覆盖破片弹本体、加特林弹、两种导弹、滚动地雷和蛮牛弹开炮弹。激光折返、蛮牛蓄力与起跑，以及护盾展开、命中和收起在对应脚本中均无音效调用。加特林弹匣耗尽后的 `soundExposion` 是未绑定的拼写错误。原版实验性电击弹复用开火、反弹和到期音轨，当前 `tank_core` 没有此武器的快照。菜单用 `UiClick`，设置滑块用 `SliderClick`，备用音轨可按需用 `SoundEvent::Clip` 播放。

战斗的播放边沿来自连续快照，加特林还使用实际传给 `Battle::step` 的输入。连续快照能确认留存弹体的墙面反射。若弹体在同一 tick 消失，或同一 tick 兼有墙面反射和装备偏转，部分快照会缺少中间轨迹，因此只能确认可推导的反弹。跟踪提示用重建的迷宫距离，遥控出站信号在发射后第 3 tick 开始，每 38 tick 重复。回合冻结时终止加特林和死光，回合更换或观测中断时清理待播声音与循环。

## 节流与输出

- 加特林按原版 25 Hz 时序触发。首发前进入马达循环，连发间隔为 120 ms，每次 20 发。按持有者分别停止或取消马达。
- 同一 tick 最多保留两次反弹，破片触墙最多每两个 tick 保留一次。相同类别的变体交替播放。混音最多同时保留 4 个反弹、4 个破片触墙和 8 个加特林单发声部。
- 混音最多 64 个声部，满载优先淘汰旧的高频碰撞或单发声部，并保留循环声部。击毁保留两层，破片弹和地雷引爆保留原版三重叠放。完全静音的 WAV 仍参与查找与验证，播放时跳过。
- Windows 后台线程用 WinMM 播放，每块 20 ms，最多两个设备缓冲。队列塞满会清理过期声音与循环。设备打开失败、设备掉线或无可播放资源时返回 `QueueStatus::Disabled`。非 Windows 平台走静音后端。静音切换会清空播放队列和设备缓冲，重新开声后从新的触发边沿继续。

## 查找与环境变量

运行时按单个 WAV 依次查找以下目录。缺失或无法解码时继续查找。合法的静音 WAV 可以覆盖默认音轨。

1. `TANK_SOUND_DIR` 指定的目录，支持绝对路径，或相对 `AudioEngine::new` 传入的目录。
2. `assets/sounds/custom/`
3. `local_assets/sounds/4399_original/`
4. `crates/tank_debug_app/sounds/4399_original/`
5. `sounds/4399_original/`，适合从 crate 目录启动。
6. `AudioEngine::new` 传入的目录本身，传入 `.` 时即当前目录。

前述相对目录还会在编译时的项目根目录下查找一次。运行时接受 22,050 Hz 或 44,100 Hz 的 16 位整数 PCM WAV，单声道或立体声。`TANK_SOUND_DISABLED=1` 在启动时启用强制静音。

导出需 Node.js 18+ 和 FFmpeg。`TANK_4399_SOURCE` 指向包含 `xml/` 与 `export_game/` 的 4399 提取目录，`TANK_FFMPEG` 可指定 FFmpeg 可执行文件。导出工具将已校验的资源写到脚本所在工作树的 `local_assets/sounds/4399_original/`。它核对 `attachSound`、SWF 中的压缩载荷、MP3 的 seek / 样本区间和 SWF ADPCM 的准确采样率，输出 44,100 Hz 单声道 PCM。`manifest.json` 记录源文件和导出 WAV 的 SHA-256、采样率、帧数及静音标记。

```powershell
node tools/export_sound_pack.mjs
node tools/export_sound_pack.mjs --check
node --test crates/tank_debug_app/tests/sound_pack_manifest.test.mjs
cargo test -p tank_debug_app --test sound_pack_audio
cargo run -p tank_debug_app --example sound_pack_check
```

清单校验与 Rust 解码示例可在无声卡环境运行。示例同时调用 Node.js 校验清单和 SHA-256。Windows 可另用 `cargo run -p tank_debug_app --example sound_pack_check -- --probe-device` 探测 20 ms 静音输出。资源目录被 Git 忽略。

## `main.rs` 接入

在模块区声明 `mod audio;`，在初始化阶段创建引擎。

```rust
let mut audio = audio::AudioEngine::new(std::path::Path::new("."));
```

在固定步长循环中，先完成真人和 AI 输入处理，再用以下四行推进并提交音效。每次模拟更新调用一次。

```rust
let before_audio = snapshots.current().clone();
battle.step(&inputs)?;
snapshots.advance(&battle);
audio::observe_battle_audio(&mut audio, &before_audio, snapshots.current(), &inputs);
```

在 `R` 或模式切换显式重开时调用 `audio.reset()`，自动换局由观测函数处理。静音键在按下边沿调用 `audio.set_muted(!audio.is_muted())`。需要原版菜单音效的动作在确认边沿调用 `audio.play(audio::SoundEvent::UiClick)`。
