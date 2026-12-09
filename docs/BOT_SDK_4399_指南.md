# Tank Trouble 纯正 4399 v4.0 Bot SDK 规范与接口文档

本文档定义 **Tank Trouble（坦克动荡）纯正 4399 v4.0** 的 Bot 通信协议、客观物理规则与零作弊推演模拟器（`sdk/sim.wasm`）。文档仅描述客观规则与接口，不包含策略建议；所有物理与武器常量以 `tank_arena rules --json` 导出的 JSON 为唯一权威来源。

---

## 1. 竞技公平与核心约束

1. **输入通道**：Bot 统一使用 **5 键输入**（前进 / 后退 / 左转 / 右转 / 开火）。经典鼠标仅向人类玩家开放，Bot 协议不包含鼠标瞄准。
2. **反应延迟**：**0 帧延迟**（不人为削弱 AI，直接以 25 Hz 帧步进硬碰硬）。
3. **视野公平**：所有 AI（包括内置 Laika 与外部子进程 Bot）仅接收 `visible_for` 过滤后的公开观测；潜伏隐身的地雷（`opacity <= 0.0`）不会出现在观测中，随机种子与对手思考文本不会暴露给其他槽位。
4. **人数与组队规则**：支持 `2..=8` 人对局（自由混战或通过 `--teams` 自由编队）。**全友伤生效**——所有武器（含普通弹、特殊武器、死光、蛮牛冲锋）均会击毁队友；同队仅决定胜负结算、颜色标识与 AI 友军识别。
5. **单源规则真值**：运行以下命令即可从 `tank_core` 实时导出全部物理与武器常数（JSON）：
   ```bash
   ./target/release/tank_arena rules --json
   ```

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

# 2v2 团队战（0&1 红队 vs 2&3 蓝队）
./target/release/tank_arena \
  --bot "cmd:python bots/my_bot.py" --bot laika \
  --bot laika --bot laika \
  --team-2v2 --spread-spawns --maze 10x7 --rounds 5
```

> **Windows 提示**：若系统默认 `python` 指向 Microsoft Store 占位程序，请使用 `py -3` 或完整 Python 路径。每帧输出 JSON 后必须刷新缓冲区（Python 中 `print(..., flush=True)`）。

---

## 3. JSON-Lines 协议（Protocol v1）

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
    "team": null,
    "x": 120.0,
    "y": 200.0,
    "angle": 90.0,
    "alive": true,
    "weapon": "bullet",
    "mines_left": 0,
    "live_bullets": 1,
    "max_bullets": 5,
    "control_locked": false,
    "trigger_latched": false,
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
  "equipment": []
}
```

对局结束时，引擎发送结束帧并关闭 `stdin`：
```json
{"protocol": 1, "type": "end", "scores": [3, 2]}
```

### 3.2 Bot 回复给引擎的每帧动作（`BotAction`）

**强烈建议在回复中同时回显当前观测的 `round` 与 `tick` 字段**，引擎会据此严格丢弃上一局或上一帧超时的迟到旧回复，防止跨局/跨帧错位（未携带 `tick` 的旧模板按兼容模式直接接收最新输出）：

```json
{"round": 1, "tick": 42, "forward": true, "backward": false, "left": false, "right": true, "fire": false, "thought": "可选短注"}
```

兼容简写别名：`f` / `b` / `l` / `r` / `shoot`。`thought` 最多保留 120 字符，仅用于回放/排错，不会发给其他 Bot。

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
6. **蛮牛冲锋 (`el_toro`)**：仅在主武器为普通弹时可装备并由 `fire` 触发（10 tick 蓄力 + 15 tick 冲锋），车头牛角区域可反弹飞来弹体，冲锋可撞毁敌车。
7. **地雷 (`mine`)**：落地静止并完成潜伏后 `opacity` 变为 `0.0` 并从观测中消失，直到任意坦克进入触发圈显形并进入 6 tick 倒计时引爆。
8. **每帧结算顺序**：输入与瞄准 → 坦克移动与蛮牛冲锋 → 武器开火 → 普通弹步进与命中 → 特殊弹体 / 激光 / 死光 / 地雷 → 道具箱刷新与拾取 → 回合结束与计分。
9. **无头截断规则**：`tank_arena` 默认每局最多 `1500` tick（可通过 `--max-ticks` 修改），超时未分胜负判平局。

---

## 5. 零作弊物理推演模拟器（`sdk/sim.wasm`）

为避免参赛 Bot 把算力和开发额度浪费在手抄碰撞几何上，仓库直接提供由核心引擎编译的 **`sdk/sim.wasm`**（外加可选 Python 封装 [sdk/sim_client.py](../sdk/sim_client.py)）：

- **严格零作弊**：只能通过 `sim_load_obs` 加载公开可见的 `TickObservation` JSON（固定中性沙盘种子、关闭随机刷箱、严格拒绝 `opacity <= 0.0` 的隐身雷），绝不泄露实局隐藏信息。
- **同源物理引擎**：底层直接运行 `tank_core::Battle::step_into` 与 `bullet::bounce_step`。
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
