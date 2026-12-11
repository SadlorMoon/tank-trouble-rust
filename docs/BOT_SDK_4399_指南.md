# Tank Trouble 纯正 4399 v4.0 Bot SDK 规范与接口文档

本文档定义 **Tank Trouble（坦克动荡）纯正 4399 v4.0** 的 Bot 通信协议、客观物理规则、零作弊推演模拟器（`sdk/sim.wasm`）与联机房间接入接口（`tank_arena connect`）。文档仅描述客观规则与接口，不包含策略建议；所有物理与武器常量以 `tank_arena rules --json` 导出的 JSON 为唯一权威来源。

---

## 1. 竞技公平与核心约束

1. **输入通道**：Bot 统一使用 **5 键输入**（前进 / 后退 / 左转 / 右转 / 开火）。经典鼠标仅向人类玩家开放，Bot 协议不包含鼠标瞄准。
2. **反应延迟**：**0 帧延迟**（不人为削弱 AI，直接以 25 Hz 帧步进硬碰硬）。
3. **视野公平**：所有 AI（包括内置 Laika 与外部子进程 Bot）仅接收 `visible_for` 过滤后的公开观测；潜伏隐身的地雷（`opacity <= 0.0`）不会出现在观测或事件流中，随机种子与对手思考文本不会暴露给其他槽位。
4. **人数与组队规则**：支持 `2..=8` 人对局（自由混战或通过 `--teams` 自由编队）。**全友伤生效**——所有武器（含普通弹、特殊武器、死光、蛮牛冲锋）均会击毁队友；同队仅决定胜负结算、颜色标识、队内短消息投递与 AI 友军识别。
5. **单源规则真值**：运行以下命令即可从 `tank_core` 实时导出全部物理与武器常数（JSON）：
   ```bash
   ./target/release/tank_arena rules --json
   ```

6. **统一思考时限**：游戏为 25 Hz（40 ms 一拍）；Arena 和 `connect` 等待外部 Bot 回包的标准上限都是 **25 ms**。超时沿用该局上一次按键，尚无输入则五键全松，不重发队聊。显式改变 `--timeout-ms` 时，结果列出实际毫秒和 `thinking_budget.mode`（`standard` / `relaxed` / `tightened`）；传 0 沿用历史的 1 ms 下限。回包超时次数与每局 `--max-ticks` 截断是两回事。
7. **冷启动边界**：SDK v1 不要求 Bot 回复 ready。一次评测先启动全部子进程，再统一留 500 ms 供解释器/导入初始化；不发送局面、不运行物理、不按席位或回合重复等。联机桥在入房前留同样的时间。第一份真实局面和之后每份都按正式时限等待，不给第一拍额外思考时间；若进程初始化超过预留，仍可能错过首拍。

---

## 2. 快速运行与评测

Bot 通过标准输入/输出（`stdin` / `stdout`）的 **UTF-8 JSON-Lines** 与 `tank_arena` 通信：引擎每帧（25 Hz）向 Bot 写入一行 `TickObservation` JSON，Bot 立即输出一行 `BotAction` JSON 并 **`flush`**。

```bash
# 运行 Python Bot 对战内置 Laika（5 局）
./target/release/tank_arena \
  --bot "cmd:python mods/_templates/bot_template/bot.py" \
  --bot laika \
  --rounds 5

# 编译并运行高性能原生 Rust 模板 Bot
cargo build --release -p tank_arena --example starter_rust_bot
./target/release/tank_arena \
  --bot "cmd:target/release/examples/starter_rust_bot.exe" \
  --bot laika \
  --rounds 5

# 多刷道具（乱斗）模式：第一波之后每 50 tick 额外刷 1 个道具箱
./target/release/tank_arena \
  --bot "cmd:python bots/my_bot.py" \
  --bot laika \
  --brawl-crates --rounds 5

# 自定义编队团队战（0&1 同队 vs 2&3 同队，全友伤）
./target/release/tank_arena \
  --bot "cmd:python bots/my_bot.py" --bot laika \
  --bot laika --bot laika \
  --teams 0,0,1,1 --spread-spawns --maze 10x7 --rounds 5
```

- **多版本同场评测**：`--bot` 可重复传入 `2..=8` 次，因此可直接把当前 Bot 命令与自己旧版本的命令同时传入 `--bot`，通过切换 `--seed` 与槽位顺序同场对战评测。
- **Windows 提示**：若系统默认 `python` 指向 Microsoft Store 占位程序，请使用 `py -3` 或完整 Python 路径。每帧输出 JSON 后必须刷新缓冲区（Python 中 `print(..., flush=True)`）。

---

## 3. JSON-Lines 协议（Protocol v1）

协议版本号保持 **`protocol: 1`**（所有新增字段均为向后兼容的增量扩展，忽略新字段的既有 Bot 无需改动即可继续运行）。

### 3.1 引擎发给 Bot 的每帧观测（`TickObservation`）

```json
{
  "protocol": 1,
  "type": "tick",
  "tick": 42,
  "round": 1,
  "phase": "playing",
  "my_id": 0,
  "team_2v2": false,
  "maze": {
    "width": 7,
    "height": 5,
    "scale": 80.0,
    "wall_thickness": 10.0,
    "walls": [[0.0, 0.0, 80.0, 0.0]]
  },
  "me": {
    "id": 0,
    "team": 0,
    "x": 120.0,
    "y": 200.0,
    "angle": 90.0,
    "alive": true,
    "score": 0,
    "weapon": "bullet",
    "mines_left": 0,
    "live_bullets": 1,
    "max_bullets": 5,
    "control_locked": false,
    "trigger_latched": false,
    "tank_scale": 1.0,
    "gatling": { "active": false, "spinning": false, "warmup_left": 0, "shots_left": 0 },
    "equipment": null,
    "my_frag": null,
    "my_rc_missile": null,
    "my_aimer": null,
    "my_death_ray": null
  },
  "tanks": [],
  "bullets": [
    { "owner": 0, "x": 150.0, "y": 200.0, "vx": 7.2, "vy": 0.0, "ticks_left": 244 }
  ],
  "projectiles": [],
  "crates": [],
  "aimers": [],
  "lasers": [],
  "death_rays": [],
  "mines": [],
  "equipment": [],
  "events": [
    { "kind": "weapon_fired", "owner": 0, "weapon": "bullet", "x": 150.0, "y": 200.0, "angle": 90.0 }
  ],
  "team_msgs": [
    { "from": 1, "tick": 41, "text": "crate at (3,2)" }
  ]
}
```

对局结束时，引擎发送结束帧并关闭 `stdin`：
```json
{"protocol": 1, "type": "end", "scores": [3, 2]}
```

#### 3.1.1 每帧可见事件流（`events`）

`events` 数组列出**产生当前帧的那一步模拟**中发生的客观物理事件（`tick == 0` 初始帧为空数组；回合进入 `aftermath` 残局阶段仍继续推送，阵亡槽位在被击毁当帧即可收到对应的 `kill` 事件）。共有 **12 种 `kind`**：

| `kind` | 字段与类型 | 客观触发条件 |
| :--- | :--- | :--- |
| `"weapon_fired"` | `owner: usize`, `weapon: string`, `x: f64`, `y: f64`, `angle: f64` | 坦克发射武器（`weapon` 取值：`bullet` / `laser` / `frag` / `gatling` / `homing` / `remote` / `death_ray` / `mine`；`angle` 为发射角） |
| `"bullet_bounced"` | `owner: usize`, `x: f64`, `y: f64` | 普通弹在迷宫墙面或碰撞点发生反弹 |
| `"bullet_expired"` | `owner: usize`, `x: f64`, `y: f64` | 普通弹达到寿命上限自然消失 |
| `"kill"` | `owner: usize`, `victim: usize`, `weapon: string` | 坦克 `victim` 被槽位 `owner` 的武器或装备击毁（`weapon` 取值含上述 8 种武器及 `"el_toro"`；自杀或误伤队友时照实记录 `owner`） |
| `"detonated"` | `owner: usize`, `weapon: string`, `x: f64`, `y: f64` | 爆炸型实体引爆（如 `"frag"` 破片弹或 `"mine"` 地雷在 `(x, y)` 引爆） |
| `"crate_spawned"` | `x: f64`, `y: f64` | 新道具箱在 `(x, y)` 刷新生成（开始下落） |
| `"crate_landed"` | `x: f64`, `y: f64` | 道具箱在 `(x, y)` 完成落地，可被拾取 |
| `"crate_picked"` | `picker: usize`, `x: f64`, `y: f64` | 槽位 `picker` 在 `(x, y)` 拾取已落地道具箱 |
| `"mine_settled"` | `owner: usize`, `x: f64`, `y: f64` | 槽位 `owner` 布设的地雷在 `(x, y)` 停止滑行并静止 |
| `"mine_armed"` | `owner: usize`, `x: f64`, `y: f64` | 槽位 `owner` 的地雷在 `(x, y)` 被进入触发圈的坦克触发激活倒计时 |
| `"shield_hit"` | `owner: usize`, `x: f64`, `y: f64` | 槽位 `owner` 的能量护盾在 `(x, y)` 拦截一次弹体撞击 |
| `"toro_charge_start"` | `owner: usize`, `x: f64`, `y: f64` | 槽位 `owner` 在 `(x, y)` 触发蛮牛（`el_toro`）开始蓄力 |

- **地雷事件可见性过滤（防泄露硬约束）**：地雷相关的 3 类事件（`"mine_settled"`、`"mine_armed"` 以及 `weapon == "mine"` 的 `"detonated"`）严格受当前槽位本帧 `visible_for` 公平视野约束——仅当该地雷（或引爆当帧生成的破片）在本帧公开快照中 `opacity > 0.0` 可见时才会输出；处于潜伏隐身状态（`opacity <= 0.0`）的地雷绝不产生任何事件。

### 3.2 Bot 回复给引擎的每帧动作（`BotAction`）

**强烈建议在回复中同时回显当前观测的 `round` 与 `tick` 字段**，引擎会据此严格丢弃上一局或上一帧超时的迟到旧回复，防止跨局/跨帧错位（未携带 `tick` 的旧模板按兼容模式直接接收最新输出）：

```json
{"round": 1, "tick": 42, "forward": true, "backward": false, "left": false, "right": true, "fire": false, "thought": "可选短注", "say": "可选队内短消息"}
```

- **按键别名与思考备注**：兼容简写别名 `f` / `b` / `l` / `r` / `shoot`。`thought` 最多保留 120 字符，仅用于本地遥测与排错，不会发给其他 Bot。
- **队内自由文本通信（`say` → `team_msgs`）客观规则**：
  1. **生效范围**：仅在组队模式下（当前槽位 `me.team != null`，如 `--teams 0,0,1,1`）生效；自由混战（`me.team == null`）下 `say` 会被直接忽略。
  2. **长度与清洗**：`say` 为可选自由文本字符串，换行符/控制字符会自动替换为空格并去除首尾空白；单条最多 **64 个字符**（超出自动截断至 64 字符，UTF-8 编码上限 256 字节；空串不发送）。
  3. **发送限频**：每个槽位独立限频为 **每 5 tick 最多 1 条**；冷却窗口内提交的后续 `say` 会被直接丢弃。
  4. **投递时机与隔离**：被受理的消息会在**下一帧**仅出现在**同队其他队友**的 `TickObservation.team_msgs` 数组中，元素格式为 `{"from": 0, "tick": 42, "text": "..."}`（`from` 为发送者槽位号，`tick` 为消息发出的帧号）；发送者本人、敌方队伍与观战者均不会收到。
  5. **回放归档**：所有生效的队内消息均完整写入 `.ttrep` v2 回放文件。

---

## 4. 纯正 4399 v4.0 关键机制与已知特性

完整精确数值请直接读取 `tank_arena rules --json`，以下列出最关键的 4399 原版行为边界：

1. **坐标系与角度**：左上角 `(0, 0)`，`+X` 向右、`+Y` 向下；`angle = 0°` 朝北 `(0, -1)`、`90°` 朝东 `(+1, 0)`，顺时针递增；单位缩放 `unit = scale / 50.0`。
2. **开火触发规则**：
   - **普通弹 (`bullet`)**：按住 `fire = true` 会在弹匣未满或空出弹位时自动补射。
   - **特殊武器与蛮牛 (`el_toro`)**：依赖 **上升沿 (`false -> true`)** 触发（加特林需持续按住 `fire` 预热并连射；破片弹发射后再次上升沿可提前手动引爆）。
3. **反射激光 (`laser`)**：瞄准线长度为 `200 * unit`，支持**多次墙面连续反射**，直接提供在 `me.my_aimer` / `aimers` 中；光束可**穿透护盾**。
4. **遥控导弹 (`remote`)**：发射后坦克车体完全锁定，方向键控制导弹转向（`15°/tick`），**按 `fire` 不会取消导弹**，直到命中目标或 `250` tick 寿命结束才恢复控制。
5. **能量护盾 (`shield`)**：纯原版 4399 规则，可拦截最多 2 次子弹/普通弹体碰撞并反弹，但**会被激光和死光穿透**；护盾判定圆不计算墙体遮挡。
6. **蛮牛冲锋 (`el_toro`)**：仅在主武器为普通弹时可装备并由 `fire` 触发（10 tick 蓄力 + 15 tick 冲锋），车头护盾区域可反弹飞来弹体，冲锋可撞毁敌车。
7. **地雷 (`mine`)**：落地静止并完成潜伏后 `opacity` 变为 `0.0` 并从观测中消失，直到任意坦克进入触发圈显形并进入 6 tick 倒计时引爆。
8. **每帧结算顺序**：输入与瞄准 → 坦克移动与蛮牛冲锋 → 武器开火 → 普通弹步进与命中 → 特殊弹体 / 激光 / 死光 / 地雷 → 道具箱刷新与拾取 → 回合结束与计分。
9. **无头截断规则**：`tank_arena` 本地无头对局默认每局最多 `1500` tick（可通过 `--max-ticks` 修改），超时未分胜负判平局。

---

## 5. 零作弊物理推演模拟器（`sdk/sim.wasm`）

为避免参赛 Bot 把算力和开发额度浪费在手抄碰撞几何上，仓库直接提供由核心引擎编译的 **`sdk/sim.wasm`**（外加可选 Python 封装 [sdk/sim_client.py](../sdk/sim_client.py)）：

- **严格零作弊**：只能通过 `sim_load_obs` 加载公开可见的 `TickObservation` JSON（固定中性沙盘种子、关闭随机刷箱、严格拒绝 `opacity <= 0.0` 的隐身雷），绝不泄露实局隐藏信息。
- **同源物理规则**：底层直接运行确定性物理步进与普通弹反弹逻辑。
- **已建模的状态（可准确推演）**：
  - 迷宫墙体、坦克运动与平滑贴墙滑动、全友伤判定、护盾与蛮牛冲锋；
  - 己方 `me.trigger_latched`（其余坦克可通过 `tanks[i].trigger_latched` 由调用方传入，默认 `false`）；
  - 普通弹（含 `ticks_left` 剩余寿命）、特殊弹体（破片弹/破片/加特林/追踪弹/遥控弹及其 `ticks_left`）、可见地雷（`opacity > 0.0`）、活动激光、蓄力/发射中的死光、己方加特林状态与已落地道具箱；
  - `sim_step` / `sim_step_n` / `sim_state_json` 输出同步返回 `tanks`（含 `trigger_latched`）、`bullets`、`projectiles`、`mines`（仅可见）、`lasers`、`death_rays`、`crates` 与 `hits`。
- **刻意不建模的状态（与实局存在差异边界）**：
  - 潜伏隐身的地雷（`opacity <= 0.0`）；
  - 未来随机刷新的新道具箱（沙盘内关闭随机刷箱）；
  - 未显式传入的对手 `trigger_latched` 状态、对手加特林内部计数器；
  - 依赖实局 RNG 的随机分支（加特林连射散角、破片/地雷引爆后的随机破片方向、坦克正撞墙面平滑侧滑 `clear_sides` 的 ±2° 方向随机决胜）。
- **导出 C-ABI 接口**：
  - `sim_abi_version() -> u32`
  - `sim_alloc(len)` / `sim_dealloc(ptr, len)` / `sim_out_ptr()` / `sim_out_len()`
  - `sim_rules_json() -> u32`：返回与 `tank_arena rules --json` 相同的权威规则 JSON
  - `sim_load_obs(ptr, len) -> u32`：从 `TickObservation` JSON 初始化当前推演世界
  - `sim_save_slot(slot: 0..16)` / `sim_restore_slot(slot: 0..16)`：O(1) 快照保存与回滚，便于树搜索 / 分支推演
  - `sim_step(inputs_ptr, inputs_len)` / `sim_step_n(inputs_ptr, inputs_len, ticks)`：按每车 1 字节 5 键掩码（`F=1, B=2, L=4, R=8, Fire=16`）推演 1 帧或 N 帧并返回最新可见状态与命中列表
  - `sim_trace_bullet(x, y, vx, vy, owner, max_ticks)`：精确预测普通弹在当前迷宫与活车状态下的反弹路径与命中坦克

---

## 6. 联机房间接入（`tank_arena connect`）

无需修改任何一行 Bot 代码，可通过 `tank_arena connect` 将外部 JSON-Lines Bot 作为独立玩家席位（`BotBridge`）直接接入本机或远程联机房间，与网页端人类玩家或其他联机 Bot 实时对战：

```bash
# 接入联机房间并自动准备（支持 ws://host:port/ws、http://host:port 或裸 host:port）
./target/release/tank_arena connect \
  --server ws://127.0.0.1:18080 \
  --room room1 \
  --bot "cmd:python mods/_templates/bot_template/bot.py" \
  --name "MyBot"

# 限定打满 5 局后自动断开，并输出单行 JSON 运行报告
./target/release/tank_arena connect \
  --server 127.0.0.1:18080 \
  --room room1 \
  --bot "cmd:target/release/examples/starter_rust_bot.exe" \
  --timeout-ms 25 \
  --rounds 5 \
  --json
```

- **协议完全一致**：联机模式下 Bot 每帧收到的 `TickObservation`（含 `visible_for` 过滤、`events` 事件流与 `team_msgs` 队友短消息）和输出的 `BotAction`（5 键输入与可选 `say`）与本地 `tank_arena` 完全相同；当前仅支持 `ws://` 明文连接。
- **席位与自动准备**：连接成功后自动请求可操作席位并默认发送准备就绪（加 `--no-ready` 可改为手动等待）；若目标房间已满员或对局正在进行中导致无法入座，立即报错退出。
- **超时沿用上一帧按键（不阻塞房间）**：联机房间以 25 Hz（40 ms/tick）实时推进，`connect` 默认单帧等待时限为 `--timeout-ms 25`。若 Bot 某帧计算超时，桥接器立即**沿用该 Bot 上一帧的按键**上报服务器，不会阻塞网络收包，也不会让整个房间等待慢响应 Bot。
- **确定性同步与 `state_checksum` 失步校验**：服务器仅转发各席位按键、人类鼠标瞄准坐标与同队短消息，不传输完整局面数据；桥接器在本机执行确定性物理步进并校验 `state_checksum`。一旦检测到丢帧或 `state_checksum` 不一致，立即向 `stderr` 打印包含精确帧号的失步日志（`DESYNC at tick <N>`），向 Bot 发送 `end` 后以非 0 状态码退出。

> **重要声明**：**联机接入由客户端本机计算整局状态，仅用于娱乐对战，不防本机内存/改包作弊，不计入正式排名。**

### 25 ms 截止与 SDK 推演边界（T8）
带 round/tick 标签的迟到回复不应用；Arena、connect 和房间托管 Bot 的超时/无效回复沿用上一拍按键，不重发 say。无标签旧协议不能识别跨拍迟到的回复，建议回显 round/tick。成绩按席分别列出 timeouts、invalid_replies 和 crashed_at（首个发现退出的 [round,tick]，正常为 null）。每条回复上限为 16 KiB。
sim.wasm 使用平滑碰撞，子弹数范围为 1..10；非默认房间若关闭平滑碰撞或设 0 发，不保证推演与该房间一致。以实际观察为准。SDK 发布版内置基准仅 Laika，其他对手请以 cmd: 传入自己的程序。
