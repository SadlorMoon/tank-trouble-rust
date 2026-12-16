# 《坦克动荡》(Tank Trouble) 双版本完整抓取与反编译

本轮从浏览器 `http://127.0.0.1:9223` 的两个页面各拉了一条完整链路:

| # | 页面 | 抓到的内容 |
|---|---|---|
| A | `https://www.4399.com/flash/137953_4.htm`(标题「坦克动荡2」) | 4399 中文版:**平台壳 main.swf** + 内嵌引导器 + 游戏本体 **TankTroublev40.swf** |
| B | `https://classic.tanktrouble.com/`(标题「TankTrouble Classic」) | 原作者 **Sublab Games 原版**:`includes/TankTrouble_v4.03.swf` + 全站静态资源 |

两版都是 **SWF v8 / ActionScript 2(AVM1)**,脚本**明文**,无加密、无混淆。全部脚本与美术音频资源已导出为可读文件。

---

## 一、A:4399 中文版(坦克动荡2)加载链

| 步骤 | URL | 说明 |
|---|---|---|
| 1 | `https://www.4399.com/flash/137953_4.htm` | 详情页,`nFlashId=137953` |
| 2 | `https://www.4399.com/flash/137953.htm` | 播放页,`_strGamePath="/upload_swf/ftp14/cwb/20140611/y2/jifen3.htm"` |
| 3 | `https://sda.4399.com/4399swf/upload_swf/ftp14/cwb/20140611/y2/jifen3.htm` | 918 B object 页,`movie="main.swf"` |
| 4 | `.../y2/main.swf`(193,707 B) | **4399 平台壳**(SWF v15 / AS3):登录、支付、存档、防沉迷、控制条 |
| 5 | 壳内嵌 `L4399Main_gamefile`(chid 13,1,913 B) | 引导器 `shell_fla.MainTimeline`,写死 `loader.load(new URLRequest("TankTroublev40.swf"))` |
| 6 | `.../y2/TankTroublev40.swf`(382,713 B) | **游戏本体**,解压后 721,359 B |

> 上一轮从 `FullPlay1.htm?//sda.4399.com/.../y2/jifen3` 进来的就是同一条链 —— `137953`(坦克动荡2)与 `jifen3` 指向同一个文件,已用 SHA-256 复核一致。

## 二、B:原版(classic.tanktrouble.com)

`index.html` 用 `SWFObject` 直接内嵌:`includes/TankTrouble_v4.03.swf`(347,219 B,CWS v8,解压 660,031 B),页面底部 `Copyright Sublab Games 2007`,游戏内右下角显示 `version 4.03`。

同站抓取的配套文件:主页 HTML、`includes/main.css`、`includes/news.css`、`includes/swfobject.js`、`images/menu*.png`(菜单切图)、`images/TankTroubleBanner.png`。

---

## 三、文件清单

### 二进制原件

| 文件 | 字节 | SHA-256 |
|---|---|---|
| `swf/main.swf`(4399 壳) | 193,707 | `8DF6A2F9F19DC5F37ABE3A7FEF682AE0549481C54CBAD99572CDE969862E81CF` |
| `swf/game_inner.swf`(壳内嵌引导器) | 1,913 | `CE5D7210C8CD89F93606E855A68DFE257EEB58DB5E4A298C0565202BE999B8BE` |
| `swf/TankTroublev40.swf`(4399 版本体) | 382,713 | `BEB18E24794449ACF1B94D2EDEC1AFC9F9DE21E360376440AD45704E75DF1C50` |
| `swf/TankTroublev40_uncompressed.swf` | 721,359 | `4A69A345C224CA9308C8E8B08418B5F8AB4F01D8417F01F59110960F7B272C7C` |
| `classic/TankTrouble_v4.03.swf`(原版) | 347,219 | `338F18682243C2DCE9856251671625D0C83707195244FAE3D03B64749325F43C` |
| `classic/TankTrouble_v4.03_uncompressed.swf` | 660,031 | `0389B3D65BD8398B79A3B09E32BABD13112B10816232F2FCD38FFB9C953692B0` |

### 外部共享库(ImportAssets2 引用的 4 个 SWF)

两版主 SWF 各有 4 个 `ImportAssets2`(tag 71),引用的都是相对路径 `Assets/*.swf`:

| 文件 | 导入符号 | 4399 版 | 原版 v4.03 | 差异 |
|---|---|---|---|---|
| `Assets/GameTank.swf` | `gameTank` | 10,126 B | 10,351 B | 原版含 `destroy()` 定义 |
| `Assets/Tank.swf` | `tank` | 137,672 B(1,020 tags,2 个 DoAction) | 188,223 B(5,794 tags,19 个 DoAction) | 4399 版明显精简 |
| `Assets/Crate.swf` | `crate` | 2,357 B | 2,357 B | 完全一致 |
| `Assets/Laika.swf` | `Laika` | 18,335 B | 18,335 B | 完全一致 |

已下载保存:`swf/Assets/`(4399)、`classic/Assets/`(原版)。SHA-256:

```
4399  GameTank   D1E004D4C60E2C19A5F7219C3E1FC57F535A3FFDAFE8B3784D1AD25A06076FBD
4399  Tank       51D440C0B290C463C0A1C1018E0DAB3F50A969E9DEF24DA74BA91E3B94B9DF90
4399  Crate      19C320EA8E28095699C5B32BF70CF8A2F5D343F8E892F2FE909F7D049B035F36
4399  Laika      C5BAFD71685FCA0D5B133827529EE307E7DB39DB7FD5361C306905BB8609B65E
原版  GameTank   2A0D9276C96202FAD8DB597E802CE183D09B61AEADCCDED98F6C10E9BAC89E13
原版  Tank       CC116DB1C16F14E5EB0BD2501FDDF6D8E9D2324E38F7387DCBE1BAEBD3D84C1F
原版  Crate      19C320EA8E28095699C5B32BF70CF8A2F5D343F8E892F2FE909F7D049B035F36
原版  Laika      C5BAFD71685FCA0D5B133827529EE307E7DB39DB7FD5361C306905BB8609B65E
```

注意:主 SWF 脚本里搜不到任何 `Assets` 字面量或 `loadMovie` 调用,这四个库不是被脚本显式加载的;`ImportAssets2` 只声明符号来源,符号能否解析取决于对应 SWF 是否被加载进同一 ApplicationDomain。实际浏览器运行时由谁引入,未在静态代码中找到,属于未观测项。

### 全量导出

**A. `export_game/` — 4399 版,799 个文件 / 4.15 MB**

| 目录 | 数量 | 内容 |
|---|---|---|
| `scripts/` | 105 个 `.as` | 明文 AS2,**15,910 行 / 508 KB** |
| `sprites/` | 343 张 PNG | 135 个 DefineSprite 的逐帧画面 |
| `frames/` | 58 张 PNG | 主时间轴帧快照 |
| `shapes/` | 160 个 SVG | 矢量图形 |
| `images/` | 20 张 | 位图(JPEG3 + alpha) |
| `sounds/` | 31 个 | 全部音效 |
| `fonts/` | 5 个 TTF | 内嵌字体 |
| `buttons/` | 24 个 | 按钮 AS2 事件代码 |
| `texts/` | 52 个 | 静态文本 |

**B. `classic/export/` — 原版,710 个文件 / 3.22 MB**(`classic/site/` 另有站点静态资源 9 个)

| 目录 | 数量 | 内容 |
|---|---|---|
| `scripts/` | 82 个 `.as` | 明文 AS2,**11,513 行 / 369 KB** |
| `sprites/` | 331 张 PNG | 125 个 DefineSprite 画面 |
| `frames/` | 41 张 PNG | 主时间轴帧快照 |
| `shapes/` | 154 个 SVG | 矢量图形 |
| `images/` | 20 张 | 位图 |
| `sounds/` | 31 个 | 音效 |
| `fonts/` | 2 个 TTF | 内嵌字体 |
| `buttons/` | 16 个 | 按钮代码 |
| `texts/` | 32 个 | 静态文本 |

**C. 外部共享库导出**

| 目录 | 4399 版 `export_game_assets/` | 原版 `classic/export_assets/` |
|---|---|---|
| `Tank/` | 454 文件 / 1.79 MB,12 个 `.as` | 4,787 文件 / 3.01 MB,39 个 `.as` |
| `GameTank/` | 117 文件 / 270 KB,4 个 `.as` | 117 文件 / 270 KB,4 个 `.as` |
| `Laika/` | 42 文件 / 306 KB,1 个 `.as` | 42 文件 / 306 KB,1 个 `.as` |
| `Crate/` | 26 文件 / 19.8 KB,1 个 `.as` | 26 文件 / 19.8 KB,1 个 `.as` |

**其它**

- `shell_export/`(279 个文件 / 1.31 MB)— 4399 壳的 AS3 源码(`L4399Main`、`System4399Manager`、`PayMoneyVar`、`Decryption`、`prefor.*`、`unit4399.*`)与素材。
- `export_inner/` — 引导器 `shell_fla.MainTimeline` 的 AS2 源码。
- `xml/TankTroublev40.xml`(5.4 MB)、`xml/TankTrouble_v4.03.xml`(7.5 MB)— `-swf2xml` 全标签 dump,含原始字节,可用 `-xml2swf` 还原。
- `dump_tank.txt`(1,674 行)、`classic/dump_classic.txt` — `-dumpSWF` 标签表。
- `platform/` — 4399 注入的运营组件:`ctrl_mo_v5.swf`、`A4399dv_base.swf`、`zwsf2-3.gif`、`flash_ctrl_version.xml`。
- `sources/` — 三个入口页的原始 HTML(详情页、播放页、原版首页),证据链留档。
- `ffdec/` — JPEXS Free Flash Decompiler 26.5.0(全部导出由它完成)。

---

## 四、技术画像

| 项目 | 4399 版 v40 | 原版 v4.03 |
|---|---|---|
| SWF 版本 / 压缩 | v8,CWS(zlib) | v8,CWS(zlib) |
| 脚本 | AS2(AVM1),明文 | AS2(AVM1),明文 |
| 主时间轴帧数 | 401 | 372 |
| DefineSprite | 135 | 125 |
| DefineSound | 30 | 30 |
| DefineBitsJPEG3 | 20 | 20 |
| 脚本文件 / 行数 | 105 / 15,910 | 82 / 11,513 |
| 唯一函数名 | 177 | 85 |
| 尺寸 | 712 × 490 | 712 × 490 |
| 外层 | 多一层 4399 平台壳 | 无 |

帧标签:
- 4399:`chat gamechat privatechat error info Great Britain Germany Denmark New Zealand "United States, CA" players join controls1Player controls2Player controls3Player mode2 game onlineGame`
- 原版:同上去掉 `mode2`、`onlineGame`,其余一致。

## 五、两版差异(实测)

1. **界面语言**:原版主菜单是英文 `1 PLAYER / vs. LAIKA`、`2 PLAYERS / BATTLE ON THIS COMPUTER`、`3 PLAYERS`、`ONLINE ALPHA`、`EXCLUSIVE SNEAK PEEK`、右下角 `version 4.03`;4399 版全部换成中文(`单人玩家 电脑对战`、`双人对战`、`三人对战`、`坦克动荡` logo)。
2. **在线联机系统**:4399 版多出约 90 个函数,全部是在线大厅与回合同步 —— `requestGames`、`getGameWithId`、`createScoreboard`、`generateMasterMazeAndStartCountdown`、`sendPlayerUpdateToSlaves`、`sendPlayerUpdateToMaster`、`updateSlavePlayer`、`sendBulletUpdateToSlaves`、`sendKillToServer`、`sendRoundStarted/RoundEnded`、`spawnSlaveCrate`、`sendMazeToSlaves`、`checkJoinResult`、`requestAuthenticatedPlayerInfo`,以及 `MazeDataFetcher`、`MazeDataLoader`、`Base64` 一套(地图从服务器拉取,并用 Base64 + 字段乱序 `shuffleMessage` 传参)。
3. **成就与统计**:4399 版有 `unlockAchievement`、`achievementProgress`、`multipleAchievementProgress`、`uploadGameStatistics`,原版没有。
4. **原版独有**:仅 `destroy` 一个函数名。除此之外原版函数集基本是 4399 版的子集 —— 即 4399 版是在原版基础上叠加在线功能与中文化的再发行版本。
5. **4399 壳额外注入**:登录(UniLogin)、4399 支付与货币(`PayMoneyVar`)、云存档、排行榜、防沉迷、广告控制条;壳内还带一个 `Decryption` 类(循环密钥 XOR),但本游戏未启用。

## 六、源码索引

两版的战斗逻辑都完整保留;4399 版集中在 `frame_53` / `frame_58`,原版拆在 `frame_41` 与各 DefineSprite 中。

| 4399 版路径 | 原版对应 | 作用 |
|---|---|---|
| `export_game/scripts/frame_53/DoAction.as`(99 KB) | 原版同名函数分散 | `createMaze` 迷宫生成、`calcReachable`/`findDeadEnds`/`calcDistances`/`getShortestPath*`/`optimizeShortestPath` 寻路、`drawMaze`/`drawTanks`/`drawPath`、`deployTank`/`destroyTank`、`fireWeapon`/`fireBullet`/`fireLaser`/`fireDeathRay`/`fireGatling`/`fireHoming`/`fireFrag`/`fireElectric`/`fireRemote`、`layMine`、`spawnCrate` |
| `export_game/scripts/frame_58/DoAction.as`(94 KB) | 原版无对应联机层 | `doCountdown`、`sendPlayerUpdateToSlaves`/`updateSlavePlayer`、`sendKillToServer`、`sendRoundEndedToServer`、`insertChatPanel`、`insertGamePanel`、`updateScoreboards` |
| `export_game/scripts/DefineSprite_272_tankTroubleAI/`(52 KB) | `classic/export/scripts/DefineSprite_32_tankTroubleAI/` | AI 坦克(`LAIKA`)寻敌/瞄准/走位 |
| `export_game/scripts/frame_1/DoAction.as`(16 KB) | `classic/export/scripts/frame_1/DoAction.as` | `Base64.Decode`、`decodeMessage`、`shuffleMessage`、`squaredDistanceToLine`、`uploadGameStatistics` |
| `DefineSprite_212_bullet` `216_electricbullet` `217_fragbomb` `219_fragbombfragment` `220_gatling` `221_gatlingBullet` `225_homingbullet` `226_laser` `234_mine` `237_rCMissile` `266_rCSignal` `270_shield` `271_shieldGraphic` `213/214/215_deathRay` `202_elToro` `32_aimer` | 原版同名精灵(编号不同:`98_bullet` `94_electricbullet` `93_fragbomb` `92_fragbombfragment` `90_gatling` `89_gatlingBullet` `87_homingbullet` `84_laser` `83_mine` `75_rCMissile` `44_rCSignal` `34_shield` `33_shieldGraphic` `95/96/97_deathRay` `107_elToro` `278_aimer`) | 全部武器与道具 |
| `DefineSprite_203_fluidDiffuse` `204_fluidLBM` `205_fluid` | `106_fluidDiffuse` `105_fluidLBM` `104_fluid` | 烟雾/流体格子模拟(Lattice Boltzmann) |
| `DefineSprite_139_gamePanel` `167_scoreboardPanel` `200_settingsPanel` `54_countdownPanel` `48_chatPanel` `41_chatMessagesPanel` `146_multiplayerInfo` `157_newGamePanel` `163_randomGamePanel` `129_flagAndTextPanel` | 原版同名精灵(编号不同) | 全部 UI |
| `__Packages/Base64.as` `MazeDataFetcher.as` `MazeDataLoader.as` | 无 | 4399 版的网络封装 |

AS2 反编译产物是按时间轴帧 / 精灵组织的 `DoAction.as`,不是按类拆的工程;`_loc1_`、`_loc2_` 是 AVM1 寄存器槽位,函数名、属性名、字符串常量均保留原名。

## 六之二、外部共享库里的逻辑

`__Packages/Tank` 类(两版 `Tank.as` 完全一致,3,042 B / 115 行):

- `Tank()` 构造:`turretColor = new Color(this.turret.background)`、`tracksColor = new Color(this.tracks.background)`,然后 `setup(0xFFFFFF, 0xFFFFFF, 0,0,0,0,0,0,0)`
- `setup(turretColor, tracksColor, turret, tracks, turretAccessory, barrelAccessory, frontAccessory, backAccessory, badge)` 一次设定全部外观
- `setTurretColor(color)` / `setTracksColor(color)` → `Color.setRGB`
- `setTurret(n)` / `setTracks(n)` → `gotoAndStop(n+1)` 后重设颜色(换皮肤时保住车体色)
- `setTurretAccessory` / `setBarrelAccessory` / `setFrontAccessory` / `setBackAccessory` / `setBadge` → 参数 0 时 `_visible=false`,否则 `gotoAndStop` 并隐藏 `background` 层

`destroy()` 不在 Tank 类里,而是定义在主 SWF 的 `gameTank` 剪辑上:

- 原版:`classic/export_assets/GameTank/scripts/DefineSprite_69_gameTank/frame_1/DoAction.as:44`
- 4399 版:该库被精简,`GameTank` 的 4 个 `.as` 里没有 `destroy`;主 SWF 侧改用 `frame_53/DoAction.as:921` 与 `frame_58/DoAction.as:1553` 的 `destroyTank(number)`

主 SWF 调用点(原版):`frame_41/DoAction.as:913`、`:1938`、`:1946` 的 `_root.game["tank" + i].destroy()`。

## 七、怎么继续用

```powershell
# 起 GUI 看/改脚本
java -jar tank\ffdec\ffdec.jar
# 命令行重导脚本
java -jar tank\ffdec\ffdec.jar -export script <outdir> <file.swf>
# 从 XML 还原 SWF
java -jar tank\ffdec\ffdec.jar -xml2swf tank\xml\TankTrouble_v4.03.xml out.swf
```

离线运行:SWF v8 / AS2,用 Flash Player Projector 最稳;Ruffle 对 AS2 覆盖度有限。

## 八、边界

- 已抓:两条链路上的全部 SWF(含壳内嵌引导器)、两版 100% 脚本与 100% 资源、**两版各 4 个 `Assets/*.swf` 外部共享库及其反编译产物**、完整 XML 结构 dump、原版站点静态资源、4399 注入的 4 个运营组件。
- 未观测:主 SWF 脚本里没有 `loadMovie`/`Assets` 字面量,四个共享库在浏览器运行时由谁加载进 ApplicationDomain 未确认(静态代码无证据,需抓 Flash 插件的网络请求才能定论)。
- 未抓:4399 版在线功能调用的 `pixvi.net/*.php`(`updateGameStatistics.php`、`achievement.php`、`loadMaze.php`、`getUserAuthentication.php`)与 4399 登录/支付后端,均为服务端代码。
- 未发现:本地 SharedObject 存档(`%APPDATA%\Macromedia\Flash Player\#SharedObjects` 为空)。
