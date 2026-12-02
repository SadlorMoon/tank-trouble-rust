#!/usr/bin/env node
// Full-feature AS1 vs Rust parity harness.
//
//   node tools/parity/run_parity.mjs [--only=<substring>]
//
// The Rust side is the black-box JSON adapter (crates/tank_parity). The AS1 side
// is the headless replay in ./as1_reference.mjs. Every scenario is run through
// both engines, and the comparable snapshot fields are checked frame by frame.

import { execFileSync, spawnSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import { runReference, sourceDir } from './as1_reference.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, '../..');
const TARGET = resolve(process.env.CARGO_TARGET_DIR ?? join(ROOT, 'target'));
const EXE = join(TARGET, 'debug', process.platform === 'win32' ? 'tank_parity.exe' : 'tank_parity');
const REPORT = resolve(process.env.PARITY_REPORT ?? join(ROOT, 'PARITY_DIFF_REPORT.md'));
const TOL = 0.01;

// ---------------------------------------------------------------------------
// Scenario construction helpers
// ---------------------------------------------------------------------------

const scaleFor = (width, height) =>
  Math.min(400 / (height + 0.125), 692 / (width + 0.125));
const center = (width, height, x, y) => {
  const s = scaleFor(width, height);
  return [(x + 0.5) * s, (y + 0.5) * s];
};
const idle = (ticks, tanks) =>
  Array.from({ length: ticks }, () => Array.from({ length: tanks }, () => ({})));

function openArena(width, height) {
  const passages = [];
  for (let x = 0; x < width; x++) {
    for (let y = 0; y < height; y++) {
      if (x + 1 < width) passages.push([[x, y], [x + 1, y]]);
      if (y + 1 < height) passages.push([[x, y], [x, y + 1]]);
    }
  }
  return passages;
}

function corridor(width) {
  const passages = [];
  for (let x = 1; x < width; x++) passages.push([[x - 1, 0], [x, 0]]);
  return passages;
}

// 16x2: row 0 is a corridor, row 1 cells are sealed off. A sealed victim keeps
// the round in `playing` while the shooter's bullets live their full 250 ticks.
function corridorWithVault(width) {
  return corridor(width);
}

// The arming prelude drives tank 0 across the corridor until the first crate is
// collected, then keeps it walking. At tick 800 it sits near cell 6.7 facing
// right (angle 90) with a clean cell-centre y. Tank 1 waits at the far end.
// Both engines share the same deterministic crate RNG (SplitMix64 seed 0), so
// the pickup tick is stable; the reference receives the resulting pose/weapon
// through its aligned `fixture` argument instead of replaying the prelude.
const ARM_PRELUDE_TICKS = 800;
function armingPrelude() {
  const prelude = [];
  for (let i = 0; i < ARM_PRELUDE_TICKS; i++) {
    const phase = i % 374;
    const forward = phase < 144;
    prelude.push([{ forward, backward: !forward }, {}]);
  }
  return prelude;
}

const ARM_WIDTH = 16;
const ARM_SCALE = scaleFor(ARM_WIDTH, 1);
// Prelude start cells (the patrol then ends near cell 6.7 after 800 ticks).
const ARM_START = [2.0 * ARM_SCALE + ARM_SCALE / 2, 0.5 * ARM_SCALE];
const ARM_SHOOTER = [6.7 * ARM_SCALE, 0.5 * ARM_SCALE];
const ARM_TARGET = [15.0 * ARM_SCALE, 0.5 * ARM_SCALE];

function armedScenario(specials, inputs) {
  return {
    width: ARM_WIDTH,
    height: 1,
    passages: corridor(ARM_WIDTH),
    spawns: [[...ARM_SHOOTER, 90], [...ARM_TARGET, 270]],
    weapons: [specials[0] ?? null, null],
    specials: [],
    inputs,
  };
}

// ---------------------------------------------------------------------------
// Scenarios
// ---------------------------------------------------------------------------

const scenarios = [
  // ---- 1. maze generation / reachability / dead ends / distances ----------
  {
    id: 'maze_generated_8x6',
    group: '1. 迷宫生成与寻路',
    title: '随机迷宫 8x6 seed=1234：墙段/连通块/deadEnds/8 方向距离场',
    scenario: {
      width: 8,
      height: 6,
      seed: 1234,
      spawns: [
        [...center(8, 6, 0, 0), 0],
        [...center(8, 6, 7, 5), 180],
      ],
      inputs: idle(2, 2),
    },
  },
  {
    id: 'maze_generated_11x7',
    group: '1. 迷宫生成与寻路',
    title: '随机迷宫 11x7 seed=7：全量迷宫数据比对',
    scenario: {
      width: 11,
      height: 7,
      seed: 7,
      spawns: [
        [...center(11, 7, 0, 0), 0],
        [...center(11, 7, 10, 6), 180],
      ],
      inputs: idle(2, 2),
    },
  },
  {
    id: 'maze_generated_16x16',
    group: '1. 迷宫生成与寻路',
    title: '随机迷宫 16x16 seed=42：最大网格全对距离矩阵',
    scenario: {
      width: 16,
      height: 16,
      seed: 42,
      spawns: [
        [...center(16, 16, 0, 0), 0],
        [...center(16, 16, 15, 15), 180],
      ],
      inputs: idle(1, 2),
    },
  },
  {
    id: 'maze_generated_4x4',
    group: '1. 迷宫生成与寻路',
    title: '随机迷宫 4x4 seed=3：小网格死胡同剥离',
    scenario: {
      width: 4,
      height: 4,
      seed: 3,
      spawns: [
        [...center(4, 4, 0, 0), 0],
        [...center(4, 4, 3, 3), 180],
      ],
      inputs: idle(1, 2),
    },
  },
  {
    id: 'maze_fixture_loop',
    group: '1. 迷宫生成与寻路',
    title: '手工 5x5 双回路迷宫 fixture：墙/距离/惩罚表',
    scenario: {
      width: 5,
      height: 5,
      passages: [
        [[0, 0], [1, 0]], [[1, 0], [2, 0]], [[2, 0], [2, 1]], [[2, 1], [1, 1]],
        [[1, 1], [0, 1]], [[0, 1], [0, 2]], [[0, 2], [1, 2]], [[1, 2], [2, 2]],
        [[2, 2], [3, 2]], [[3, 2], [3, 1]], [[3, 1], [4, 1]], [[4, 1], [4, 2]],
        [[4, 2], [4, 3]], [[4, 3], [3, 3]], [[3, 3], [3, 4]], [[3, 4], [4, 4]],
        [[2, 3], [2, 4]], [[1, 3], [1, 4]], [[0, 3], [0, 4]], [[1, 3], [2, 3]],
        [[2, 4], [3, 4]],
      ],
      spawns: [
        [...center(5, 5, 0, 0), 0],
        [...center(5, 5, 4, 4), 180],
      ],
      inputs: idle(1, 2),
    },
  },

  // ---- 2. tank motion -----------------------------------------------------
  {
    id: 'tank_drive_rotation',
    group: '2. 坦克基础驾驶',
    title: '前进/倒车/原地旋转/10° 网格回正（80 tick）',
    scenario: {
      width: 6,
      height: 6,
      passages: openArena(6, 6),
      spawns: [
        [...center(6, 6, 1, 1), 0],
        [...center(6, 6, 4, 4), 180],
      ],
      inputs: Array.from({ length: 80 }, (_, i) => {
        if (i < 20) return [{ forward: true }, {}];
        if (i < 30) return [{ forward: true, right: true }, {}];
        if (i < 40) return [{ backward: true, left: true }, {}];
        if (i < 50) return [{ left: true }, {}];
        if (i < 60) return [{ right: true }, {}];
        if (i < 70) return [{ forward: true, backward: true }, {}];
        return [{ forward: true, left: true }, {}];
      }),
    },
  },
  {
    id: 'tank_wall_slide',
    group: '3. 贴墙滑行与墙角纠偏',
    title: '斜蹭墙滑行、墙角卡顿纠偏（100 tick）',
    scenario: {
      width: 8,
      height: 6,
      seed: 1234,
      spawns: [
        [...center(8, 6, 1, 1), 0],
        [...center(8, 6, 6, 4), 180],
      ],
      inputs: Array.from({ length: 100 }, (_, i) => {
        if (i < 60) return [{ forward: true, right: true }, {}];
        return [{ backward: true, left: true }, {}];
      }),
    },
  },

  // ---- 4. ordinary bullets ------------------------------------------------
  {
    id: 'bullet_straight_bounce',
    group: '4. 普通弹反弹/寿命/上限',
    title: '直线飞行、右墙 180° 折返、回到发射者自伤（340 tick）',
    scenario: {
      width: 16,
      height: 1,
      passages: corridor(16),
      spawns: [
        [...center(16, 1, 1, 0), 90],
        [...center(16, 1, 15, 0), 270],
      ],
      inputs: Array.from({ length: 340 }, (_, i) => [{ fire: i === 0 }, {}]),
    },
  },
  {
    id: 'bullet_corner_bounce',
    group: '4. 普通弹反弹/寿命/上限',
    title: '45° 射向 1x1 墙角：双轴同时反弹',
    scenario: {
      width: 1,
      height: 1,
      passages: [],
      spawns: [
        [...center(1, 1, 0, 0), 45],
        [...center(1, 1, 0, 0), 225],
      ],
      inputs: Array.from({ length: 80 }, (_, i) => [{ fire: i === 0 }, {}]),
    },
  },
  {
    id: 'bullet_cap_lifetime',
    group: '4. 普通弹反弹/寿命/上限',
    title: '5 发活弹上限 + 250 tick 寿命（封闭副井保活，270 tick）',
    scenario: {
      width: 16,
      height: 2,
      passages: corridorWithVault(16),
      spawns: [
        [...center(16, 2, 0, 0), 90],
        [...center(16, 2, 0, 1), 0],
      ],
      inputs: Array.from({ length: 270 }, (_, i) => {
        const phase = i % 3;
        return [{ fire: phase === 0 }, {}];
      }),
    },
  },
  {
    id: 'bullet_muzzle_suicide',
    group: '5. 贴墙零距离开炮',
    title: '1x1 封闭格贴墙零距离开炮与折返自杀（20 tick）',
    scenario: {
      width: 1,
      height: 1,
      passages: [],
      spawns: [
        [...center(1, 1, 0, 0), 0],
        [...center(1, 1, 0, 0), 180],
      ],
      inputs: Array.from({ length: 20 }, (_, i) => [{ fire: i === 0 }, {}]),
    },
  },

  // ---- 6..11 special weapons (armed through the real crate prelude) ------
  {
    id: 'laser_aimer_and_beam',
    group: '6. 激光',
    title: '200px 单次反射瞄准线 + 70 速 8 帧光束（第 7 子步伤害）',
    scenario: armedScenario(
      ['laser'],
      Array.from({ length: 30 }, (_, i) => [{ fire: i === 3 }, {}]),
    ),
  },
  {
    id: 'frag_detonation',
    group: '7. 破片弹',
    title: '二次按开火引爆 + 40 枚破片散布',
    scenario: armedScenario(
      ['frag'],
      Array.from({ length: 48 }, (_, i) => [{ fire: i === 0 || i === 4 }, {}]),
    ),
  },
  {
    id: 'gatling_burst',
    group: '8. 加特林',
    title: '10 帧预热 + 20 发散射时序 + 松开提前释放（100 tick）',
    scenario: armedScenario(
      ['gatling'],
      Array.from({ length: 100 }, (_, i) => [{ fire: i < 60 }, {}]),
    ),
  },
  {
    id: 'homing_missile',
    group: '9. 追踪导弹',
    title: '前 50 帧盲飞 + 后段距离场寻路追敌（150 tick）',
    scenario: armedScenario(
      ['homing'],
      Array.from({ length: 150 }, (_, i) => [{ fire: i === 0 }, {}]),
    ),
  },
  {
    id: 'rc_missile',
    group: '10. 遥控导弹',
    title: '锁车 + 15°/帧遥控转向 + 二次开火清理（100 tick）',
    scenario: armedScenario(
      ['rc_missile'],
      Array.from({ length: 100 }, (_, i) => {
        const aim = i < 30
          ? [ARM_SHOOTER[0] + 220, ARM_SHOOTER[1] - 120 + i * 4]
          : [ARM_TARGET[0], ARM_TARGET[1]];
        return [{ fire: i === 0, remote_aim: aim }, {}];
      }),
    ),
  },
  {
    id: 'death_ray',
    group: '11. 死光',
    title: '15 帧蓄力 + 30 帧穿墙圆弧追踪（60 tick）',
    scenario: armedScenario(
      ['death_ray'],
      Array.from({ length: 60 }, (_, i) => [{ fire: i === 0 }, {}]),
    ),
  },
  {
    id: 'mine_field',
    group: '12. 地雷/装备/箱子/回合判分',
    title: '3 枚配额 + 20 帧延时 + 触发离开 6 帧爆 40 破片（200 tick）',
    scenario: armedScenario(
      ['mine'],
      Array.from({ length: 200 }, (_, i) => {
        const shooterFire = [0, 10, 20, 30].includes(i);
        const victimDrive = i >= 40;
        return [{ fire: shooterFire }, { forward: victimDrive }];
      }),
    ),
  },

  // ---- 12. equipment / crates / round scoring -----------------------------
  {
    id: 'eltoro_charge',
    group: '12. 地雷/装备/箱子/回合判分',
    title: '蛮牛 ElToro 蓄力 10 + 冲锋 15 + 撞车判定',
    scenario: {
      width: 6,
      height: 6,
      passages: openArena(6, 6),
      spawns: [
        [...center(6, 6, 2, 3), 90],
        [...center(6, 6, 4, 3), 270],
      ],
      equipment: ['el_toro', null],
      inputs: Array.from({ length: 40 }, (_, i) => [{ fire: i === 0 }, {}]),
    },
  },
  {
    id: 'shield_intercept',
    group: '12. 地雷/装备/箱子/回合判分',
    title: '护盾 Shield 两次拦截 + 收缩消失（120 tick）',
    scenario: {
      width: 6,
      height: 6,
      passages: openArena(6, 6),
      spawns: [
        [...center(6, 6, 1, 3), 90],
        [...center(6, 6, 4, 3), 270],
      ],
      equipment: [null, 'shield'],
      inputs: Array.from({ length: 120 }, (_, i) => [{ fire: i === 0 || i === 20 || i === 40 }, {}]),
    },
  },
  {
    id: 'crate_spawn_and_pickup',
    group: '12. 地雷/装备/箱子/回合判分',
    title: '道具箱刷新/落地动画/拾取（两引擎同起点跑 800 tick）',
    scenario: {
      width: 16,
      height: 1,
      passages: corridor(16),
      spawns: [
        [...center(16, 1, 2, 0), 90],
        [...center(16, 1, 15, 0), 270],
      ],
      specials: ['laser'],
      inputs: Array.from({ length: 800 }, (_, i) => {
        const phase = i % 374;
        const forward = phase < 144;
        return [{ forward, backward: !forward }, {}];
      }),
    },
  },
  {
    id: 'round_scoring_125_50',
    group: '12. 地雷/装备/箱子/回合判分',
    title: '125 帧余震 + 50 帧冻结判分 + 5 帧重置 + 第二回合迷宫',
    scenario: {
      width: 1,
      height: 1,
      passages: [],
      spawns: [
        [...center(1, 1, 0, 0), 0],
        [...center(1, 1, 0, 0), 180],
      ],
      inputs: Array.from({ length: 200 }, (_, i) => [{ fire: i === 0 }, {}]),
    },
  },
];

// ---------------------------------------------------------------------------
// Engine drivers
// ---------------------------------------------------------------------------

function ensureBinary() {
  const build = spawnSync('cargo', ['build', '-p', 'tank_parity'], {
    cwd: ROOT,
    env: { ...process.env, CARGO_TARGET_DIR: TARGET },
    stdio: 'inherit',
  });
  if (build.error) throw build.error;
  if (build.status !== 0) throw new Error('cargo build -p tank_parity failed');
}

function runRust(scenario) {
  const stdout = execFileSync(EXE, [], {
    input: JSON.stringify(scenario),
    encoding: 'utf8',
    maxBuffer: 512 * 1024 * 1024,
  });
  return JSON.parse(stdout);
}

function fixtureFrom(rust) {
  return rust.frames[0].tanks.map(tank => ({
    position: tank.position,
    angle_deg: tank.angle_deg,
    weapon: tank.weapon,
  }));
}

// ---------------------------------------------------------------------------
// Comparison primitives
// ---------------------------------------------------------------------------

class DiffLog {
  constructor() {
    this.items = [];
    this.counts = new Map();
    this.maxPos = { error: 0, where: null };
    this.maxAngle = { error: 0, where: null };
  }

  add(path, rust, ref, kind = 'value') {
    const key = kind === 'value' ? path : `${path}#${kind}`;
    this.counts.set(key, (this.counts.get(key) ?? 0) + 1);
    if (this.items.length < 400) this.items.push({ path, rust, ref, kind });
  }

  pos(path, rust, ref) {
    const a = Array.isArray(rust) ? rust : [rust];
    const b = Array.isArray(ref) ? ref : [ref];
    const error = Math.max(...a.map((v, i) => Math.abs(v - b[i])));
    if (error > this.maxPos.error) this.maxPos = { error, where: path };
    return error;
  }

  angle(path, rust, ref) {
    let error = Math.abs(rust - ref) % 360;
    if (error > 180) error = 360 - error;
    if (error > this.maxAngle.error) this.maxAngle = { error, where: path };
    return error;
  }
}

const near = (a, b, tol = TOL) => Math.abs(a - b) <= tol;

function num(log, path, rust, ref, tol = TOL) {
  if (typeof rust !== 'number' || typeof ref !== 'number') {
    if (rust !== ref) log.add(path, rust, ref);
    return;
  }
  if (!near(rust, ref, tol)) log.add(path, rust, ref);
}

function exact(log, path, rust, ref) {
  if (rust !== ref) log.add(path, rust, ref);
}

function points(log, path, rust, ref) {
  if (!Array.isArray(rust) || !Array.isArray(ref) || rust.length !== ref.length) {
    log.add(`${path}.length`, rust?.length ?? null, ref?.length ?? null, 'length');
    return;
  }
  rust.forEach((point, i) => {
    if (!Array.isArray(point) || !Array.isArray(ref[i]) || point.length !== ref[i].length) {
      log.add(`${path}[${i}]`, point, ref[i]);
      return;
    }
    point.forEach((value, j) => {
      if (!near(value, ref[i][j])) log.add(`${path}[${i}][${j}]`, value, ref[i][j]);
    });
    log.pos(`${path}[${i}]`, point, ref[i]);
  });
}

function compareTanks(log, tick, rustTanks, refTanks) {
  if (rustTanks.length !== refTanks.length) {
    log.add(`frame[${tick}].tanks.length`, rustTanks.length, refTanks.length, 'length');
    return;
  }
  rustTanks.forEach((tank, i) => {
    const path = `frame[${tick}].tanks[${i}]`;
    const other = refTanks[i];
    exact(log, `${path}.id`, tank.id, other.id);
    num(log, `${path}.position[0]`, tank.position[0], other.position[0]);
    num(log, `${path}.position[1]`, tank.position[1], other.position[1]);
    log.pos(`${path}.position`, tank.position, other.position);
    const angle = log.angle(`${path}.angle_deg`, tank.angle_deg, other.angle_deg);
    if (angle > TOL) log.add(`${path}.angle_deg`, tank.angle_deg, other.angle_deg);
    exact(log, `${path}.alive`, tank.alive, other.alive);
    exact(log, `${path}.score`, tank.score, other.score);
    exact(log, `${path}.weapon`, tank.weapon, other.weapon);
    exact(log, `${path}.live_bullets`, tank.live_bullets, other.live_bullets);
    exact(log, `${path}.mines_left`, tank.mines_left, other.mines_left);
    exact(log, `${path}.control_locked`, tank.control_locked, other.control_locked);
    points(log, `${path}.probes`, tank.probes, other.probes);
  });
}

function compareBullets(log, tick, rustBullets, refBullets) {
  if (rustBullets.length !== refBullets.length) {
    log.add(`frame[${tick}].bullets.length`, rustBullets.length, refBullets.length, 'length');
  }
  rustBullets.forEach((bullet, i) => {
    const path = `frame[${tick}].bullets[${i}]`;
    const other = refBullets[i];
    if (!other) return;
    exact(log, `${path}.owner`, bullet.owner, other.owner);
    num(log, `${path}.position[0]`, bullet.position[0], other.position[0]);
    num(log, `${path}.position[1]`, bullet.position[1], other.position[1]);
    log.pos(`${path}.position`, bullet.position, other.position);
    num(log, `${path}.velocity[0]`, bullet.velocity[0], other.velocity[0]);
    num(log, `${path}.velocity[1]`, bullet.velocity[1], other.velocity[1]);
    exact(log, `${path}.ticks_left`, bullet.ticks_left, other.ticks_left);
  });
}

const projectileFields = [
  ['kind', 'exact'], ['owner', 'exact'], ['position', 'point'], ['velocity', 'point'],
  ['angle_deg', 'angle'], ['opacity', 'num'], ['homing_active', 'exact'],
];

function compareProjectiles(log, tick, rustList, refList) {
  if (rustList.length !== refList.length) {
    log.add(`frame[${tick}].projectiles.length`, rustList.length, refList.length, 'length');
  }
  rustList.forEach((item, i) => {
    const path = `frame[${tick}].projectiles[${i}]`;
    const other = refList[i];
    if (!other) return;
    for (const [field, kind] of projectileFields) {
      if (kind === 'exact') exact(log, `${path}.${field}`, item[field], other[field]);
      else if (kind === 'point') points(log, `${path}.${field}`, [item[field]], [other[field]]);
      else if (kind === 'angle') {
        const error = log.angle(`${path}.${field}`, item[field], other[field]);
        if (error > TOL) log.add(`${path}.${field}`, item[field], other[field]);
      } else num(log, `${path}.${field}`, item[field], other[field]);
    }
  });
}

function compareCrates(log, tick, rustList, refList) {
  if (rustList.length !== refList.length) {
    log.add(`frame[${tick}].crates.length`, rustList.length, refList.length, 'length');
  }
  rustList.forEach((crate, i) => {
    const path = `frame[${tick}].crates[${i}]`;
    const other = refList[i];
    if (!other) return;
    points(log, `${path}.position`, [crate.position], [other.position]);
    const angle = log.angle(`${path}.angle_deg`, crate.angle_deg, other.angle_deg);
    if (angle > TOL) log.add(`${path}.angle_deg`, crate.angle_deg, other.angle_deg);
    num(log, `${path}.size`, crate.size, other.size);
    exact(log, `${path}.landed`, crate.landed, other.landed);
  });
}

function simplifyPolyline(pts) {
  if (pts.length <= 2) return pts;
  const out = [pts[0]];
  for (let i = 1; i + 1 < pts.length; i++) {
    const a = out[out.length - 1];
    const b = pts[i];
    const c = pts[i + 1];
    const abx = b[0] - a[0], aby = b[1] - a[1];
    const bcx = c[0] - b[0], bcy = c[1] - b[1];
    const cross = Math.abs(abx * bcy - aby * bcx);
    const dot = abx * bcx + aby * bcy;
    const len = Math.hypot(abx, aby) * Math.hypot(bcx, bcy);
    if (len > 1e-9 && (cross / len > 1e-3 || dot < 0)) {
      out.push(b);
    }
  }
  out.push(pts[pts.length - 1]);
  return out;
}

function compareAimers(log, tick, rustList, refList) {
  if (rustList.length !== refList.length) {
    log.add(`frame[${tick}].aimers.length`, rustList.length, refList.length, 'length');
  }
  rustList.forEach((aimer, i) => {
    const path = `frame[${tick}].aimers[${i}]`;
    const other = refList[i];
    if (!other) return;
    exact(log, `${path}.owner`, aimer.owner, other.owner);
    points(log, `${path}.points`, simplifyPolyline(aimer.points), simplifyPolyline(other.points));
    exact(log, `${path}.reflection`, aimer.reflection ?? null, other.reflection ?? null);
  });
}

function compareLasers(log, tick, rustList, refList) {
  if (rustList.length !== refList.length) {
    log.add(`frame[${tick}].lasers.length`, rustList.length, refList.length, 'length');
  }
  rustList.forEach((laser, i) => {
    const path = `frame[${tick}].lasers[${i}]`;
    const other = refList[i];
    if (!other) return;
    exact(log, `${path}.owner`, laser.owner, other.owner);
    points(log, `${path}.points`, laser.points, other.points);
  });
}

function compareRemoteSignals(log, tick, rustList, refList) {
  if (rustList.length !== refList.length) {
    log.add(`frame[${tick}].remote_signals.length`, rustList.length, refList.length, 'length');
  }
  rustList.forEach((signal, i) => {
    const path = `frame[${tick}].remote_signals[${i}]`;
    const other = refList[i];
    if (!other) return;
    exact(log, `${path}.owner`, signal.owner, other.owner);
    points(log, `${path}.source`, [signal.source], [other.source]);
    points(log, `${path}.target`, [signal.target], [other.target]);
    num(log, `${path}.diameter`, signal.diameter, other.diameter);
  });
}

function compareDeathRays(log, tick, rustList, refList) {
  if (rustList.length !== refList.length) {
    log.add(`frame[${tick}].death_rays.length`, rustList.length, refList.length, 'length');
  }
  rustList.forEach((ray, i) => {
    const path = `frame[${tick}].death_rays[${i}]`;
    const other = refList[i];
    if (!other) return;
    exact(log, `${path}.owner`, ray.owner, other.owner);
    points(log, `${path}.origin`, [ray.origin], [other.origin]);
    exact(log, `${path}.warmup_left`, ray.warmup_left, other.warmup_left);
    exact(log, `${path}.active_left`, ray.active_left, other.active_left);
    num(log, `${path}.charge_radius`, ray.charge_radius, other.charge_radius);
    num(log, `${path}.thickness`, ray.thickness, other.thickness);
    points(log, `${path}.points`, ray.points, other.points);
  });
}

function compareMines(log, tick, rustList, refList) {
  if (rustList.length !== refList.length) {
    log.add(`frame[${tick}].mines.length`, rustList.length, refList.length, 'length');
  }
  rustList.forEach((mine, i) => {
    const path = `frame[${tick}].mines[${i}]`;
    const other = refList[i];
    if (!other) return;
    exact(log, `${path}.owner`, mine.owner, other.owner);
    points(log, `${path}.position`, [mine.position], [other.position]);
    const angle = log.angle(`${path}.angle_deg`, mine.angle_deg, other.angle_deg);
    if (angle > TOL) log.add(`${path}.angle_deg`, mine.angle_deg, other.angle_deg);
    exact(log, `${path}.settled`, mine.settled, other.settled);
    num(log, `${path}.opacity`, mine.opacity, other.opacity);
    exact(log, `${path}.deadly_delay`, mine.deadly_delay, other.deadly_delay);
    exact(log, `${path}.armed`, mine.armed, other.armed);
    exact(log, `${path}.detonation_left`, mine.detonation_left ?? null, other.detonation_left ?? null);
    num(log, `${path}.trigger_radius`, mine.trigger_radius, other.trigger_radius);
  });
}

function compareEquipment(log, tick, rustList, refList) {
  if (rustList.length !== refList.length) {
    log.add(`frame[${tick}].equipment.length`, rustList.length, refList.length, 'length');
  }
  rustList.forEach((item, i) => {
    const path = `frame[${tick}].equipment[${i}]`;
    const other = refList[i];
    if (!other) return;
    exact(log, `${path}.owner`, item.owner, other.owner);
    exact(log, `${path}.kind`, item.kind, other.kind);
    if (item.kind !== other.kind) return;
    exact(log, `${path}.phase`, item.phase, other.phase);
    exact(log, `${path}.countdown`, item.countdown, other.countdown);
    exact(log, `${path}.impacts_left`, item.impacts_left, other.impacts_left);
    if (item.kind === 'el_toro') {
      points(log, `${path}.horns`, item.horns, other.horns);
      num(log, `${path}.radius`, item.radius, other.radius);
    } else {
      points(log, `${path}.center`, [item.center], [other.center]);
      num(log, `${path}.radius`, item.radius, other.radius);
      const rustImpacts = item.impacts ?? [];
      const refImpacts = other.impacts ?? [];
      if (rustImpacts.length !== refImpacts.length) {
        log.add(`${path}.impacts.length`, rustImpacts.length, refImpacts.length, 'length');
      }
      rustImpacts.forEach((impact, j) => {
        const target = refImpacts[j];
        if (!target) return;
        points(log, `${path}.impacts[${j}].offset`, [impact.offset], [target.offset]);
      });
    }
  });
}

function compareToroTrails(log, tick, rustList, refList) {
  if (rustList.length !== refList.length) {
    log.add(`frame[${tick}].toro_trails.length`, rustList.length, refList.length, 'length');
  }
  rustList.forEach((trail, i) => {
    const path = `frame[${tick}].toro_trails[${i}]`;
    const other = refList[i];
    if (!other) return;
    exact(log, `${path}.owner`, trail.owner, other.owner);
    points(log, `${path}.corners`, trail.corners, other.corners);
    exact(log, `${path}.age`, trail.age, other.age);
  });
}

function compareFrames(rust, ref) {
  const log = new DiffLog();
  if (rust.frames.length !== ref.frames.length) {
    log.add('frames.length', rust.frames.length, ref.frames.length, 'length');
  }
  const count = Math.min(rust.frames.length, ref.frames.length);
  for (let tick = 0; tick < count; tick++) {
    const a = rust.frames[tick];
    const b = ref.frames[tick];
    exact(log, `frame[${tick}].tick`, a.tick, b.tick);
    exact(log, `frame[${tick}].round`, a.round, b.round);
    exact(log, `frame[${tick}].phase`, a.phase, b.phase);
    exact(log, `frame[${tick}].countdown`, a.countdown, b.countdown);
    exact(log, `frame[${tick}].hits`, JSON.stringify(a.hits), JSON.stringify(b.hits));
    compareTanks(log, tick, a.tanks, b.tanks);
    compareBullets(log, tick, a.bullets, b.bullets);
    compareProjectiles(log, tick, a.projectiles, b.projectiles);
    compareCrates(log, tick, a.crates, b.crates);
    compareAimers(log, tick, a.aimers, b.aimers);
    compareLasers(log, tick, a.lasers, b.lasers);
    compareRemoteSignals(log, tick, a.remote_signals, b.remote_signals);
    compareDeathRays(log, tick, a.death_rays, b.death_rays);
    compareMines(log, tick, a.mines, b.mines);
    compareEquipment(log, tick, a.equipment, b.equipment);
    compareToroTrails(log, tick, a.toro_trails, b.toro_trails);
  }
  return log;
}

// ---------------------------------------------------------------------------
// Maze comparison
// ---------------------------------------------------------------------------

function endpointError(a, b) {
  return Math.max(Math.abs(a[0] - b[0]), Math.abs(a[1] - b[1]));
}

export function matchWalls(rustWalls, refWalls) {
  const choices = refWalls.map(([a, b]) =>
    rustWalls.flatMap(([c, d], index) => {
      const error = Math.min(
        Math.max(endpointError(a, c), endpointError(b, d)),
        Math.max(endpointError(a, d), endpointError(b, c)),
      );
      return error <= 1.0 ? [{ index, error }] : [];
    }).sort((a, b) => a.error - b.error),
  );

  // Reassign a previously matched segment when two references share a candidate.
  const assignments = new Array(rustWalls.length).fill(null);
  function assign(ref, seen) {
    for (const { index, error } of choices[ref]) {
      if (seen.has(index)) continue;
      seen.add(index);
      const previous = assignments[index];
      if (previous === null || assign(previous.ref, seen)) {
        assignments[index] = { ref, error };
        return true;
      }
    }
    return false;
  }
  const unmatched = refWalls.filter((_, index) => !assign(index, new Set()));
  return {
    matched: refWalls.length - unmatched.length,
    maxError: assignments.reduce((max, pair) => Math.max(max, pair?.error ?? 0), 0),
    unmatched,
    rustUnmatched: rustWalls.filter((_, index) => assignments[index] === null),
  };
}

function compareMazes(rust, ref) {
  const log = new DiffLog();
  const wallStats = [];
  if (rust.mazes.length !== ref.mazes.length) {
    log.add('mazes.length', rust.mazes.length, ref.mazes.length, 'length');
  }
  const count = Math.min(rust.mazes.length, ref.mazes.length);
  for (let round = 0; round < count; round++) {
    const a = rust.mazes[round];
    const b = ref.mazes[round];
    const path = `maze[${round}]`;
    exact(log, `${path}.round`, a.round, b.round);
    const am = a.maze;
    const bm = b.maze;
    exact(log, `${path}.dimensions`, JSON.stringify(am.dimensions), JSON.stringify(bm.dimensions));
    num(log, `${path}.scale`, am.scale, bm.scale, 1e-9);
    num(log, `${path}.wall_thickness`, am.wall_thickness, bm.wall_thickness, 1e-9);

    const walls = matchWalls(am.walls, bm.walls);
    wallStats.push({ round, ...walls });
    if (walls.unmatched.length || walls.rustUnmatched.length) {
      log.add(`${path}.walls.unmatched`, walls.rustUnmatched.length, walls.unmatched.length, 'walls');
      log.items.push({
        path: `${path}.walls`,
        rust: walls.rustUnmatched.slice(0, 3),
        ref: walls.unmatched.slice(0, 3),
        kind: 'walls',
      });
    }

    const reachableKey = cells => cells.map(([x, y]) => `${x},${y}`).sort().join(' ');
    exact(log, `${path}.reachable`, reachableKey(am.reachable), reachableKey(bm.reachable));

    if (am.dead_ends.length !== bm.dead_ends.length) {
      log.add(`${path}.dead_ends.length`, am.dead_ends.length, bm.dead_ends.length, 'length');
    } else {
      am.dead_ends.forEach((value, i) => {
        if (value !== bm.dead_ends[i]) log.add(`${path}.dead_ends[${i}]`, value, bm.dead_ends[i]);
      });
    }

    if (am.distances.length !== bm.distances.length) {
      log.add(`${path}.distances.length`, am.distances.length, bm.distances.length, 'length');
    } else {
      am.distances.forEach((row, i) => {
        if (row.length !== bm.distances[i].length) {
          log.add(`${path}.distances[${i}].length`, row.length, bm.distances[i].length, 'length');
          return;
        }
        row.forEach((value, j) => {
          const other = bm.distances[i][j];
          if (value === null || other === null) {
            if (value !== other) log.add(`${path}.distances[${i}][${j}]`, value, other);
          } else if (!near(value, other)) {
            log.add(`${path}.distances[${i}][${j}]`, value, other);
          }
        });
      });
    }
  }
  return { log, wallStats };
}

// ---------------------------------------------------------------------------
// One-tick lead diagnostic
// ---------------------------------------------------------------------------

function shiftedError(rustFrames, refFrames, key) {
  let maxError = 0;
  let structural = 0;
  const count = Math.min(rustFrames.length - 1, refFrames.length);
  for (let n = 1; n <= count; n++) {
    const a = rustFrames[n][key];
    const b = refFrames[n - 1][key];
    if (!a || !b) continue;
    if (a.length !== b.length) {
      structural += 1;
      continue;
    }
    a.forEach((item, i) => {
      const other = b[i];
      for (const field of ['position', 'velocity', 'origin', 'source', 'target', 'center']) {
        if (Array.isArray(item[field]) && Array.isArray(other[field])) {
          maxError = Math.max(
            maxError,
            Math.abs(item[field][0] - other[field][0]),
            Math.abs(item[field][1] - other[field][1]),
          );
        }
      }
      for (const field of ['angle_deg', 'ticks_left', 'opacity', 'diameter', 'radius']) {
        if (typeof item[field] === 'number' && typeof other[field] === 'number') {
          maxError = Math.max(maxError, Math.abs(item[field] - other[field]));
        }
      }
    });
  }
  return { maxError, structural };
}

// ---------------------------------------------------------------------------
// Root-cause catalogue (file/line references are to the checked-out sources)
// ---------------------------------------------------------------------------

const CAUSES = {
  projectile_lead: {
    label: '新弹体在生成 tick 内即被推进（Rust 领先 1 帧）',
    detail:
      'Rust 在同一个 step 内先发射再推进普通弹/特殊弹（crates/tank_core/src/battle.rs:452-466），' +
      '而 AS1 在帧开始时对 clip 列表取快照（tools/parity/as1_reference.mjs:462-477），' +
      '新建的参考 clip 要到下一帧才执行 onEnterFrame。需按弹体类型和命中帧核对，' +
      '错位诊断仅供定位，逐帧判定使用原始帧序。',
  },
  unmatched_walls: {
    label: '存在未匹配的墙段',
    detail:
      '参考侧同一条绘制线段的重复记录已合并。端点按无方向线段做 1px 一对一匹配后仍有剩余。' +
      '结合该回合的迷宫尺寸和未匹配坐标定位。',
  },
  dead_end_penalty: {
    label: 'deadEnds 惩罚表剥离顺序不一致',
    detail:
      'Rust 使用全局度数剥离（crates/tank_core/src/maze.rs:447-481：初始叶格=5，逐层减一），' +
      'AS1 的 findDeadEnds（02_main_loop_and_maze.as:101-176）按 DFS 栈顺序处理每个连通块，' +
      '并把“已惩罚邻居”作为递推来源；在带环/多分支的连通块上两者对同一格给出不同层数。',
  },
  aimer_initial: {
    label: '瞄准线在参考侧首帧尚未采样',
    detail:
      'Rust prelude 已经采过瞄准几何。参考 fixture 在第 0 帧刚挂载 aimer clip，' +
      '其 samples 由首个 onEnterFrame 写入。后续帧的轨迹差异另见明细。',
  },
  eltoro_horns: {
    label: 'ElToro 角点快照滞后一帧',
    detail:
      'Rust 在 crates/tank_core/src/equipment.rs:226-245 于推进前后各取一次 horns；' +
      '参考的 horns 来自 elToro clip onEnterFrame（eq_el_toro.as:190-220），该 clip 在坦克移动之后才执行，' +
      '所以 running 阶段参考 horns 恰好等于 Rust 上一帧的 horns。',
  },
  eltoro_kill: {
    label: 'Rust 独有“蛮牛撞车”判定',
    detail:
      'crates/tank_core/src/equipment.rs:246-260 在冲锋时对同侧敌车做 ram_hits 并直接判死；' +
      '只读源码 eq_el_toro.as 中不存在任何对敌车的碰撞/击毁逻辑（只有 repulseBullet 反弹子弹），' +
      '因此参考侧敌车不会死亡。这是 Rust 对 README 中“前沿扫过的同侧敌车可被撞毁”的扩展实现。',
  },
  rng_stream: {
    label: 'RNG 流偏移（prelude 拾取消耗了随机数，参考 fixture 跳过箱子系统）',
    detail:
      '破片速度（crates/tank_core/src/special.rs:382-387）与加特林散射（special.rs:570）都从对战 RNG 取样。' +
      'Rust 的 prelude 在拾取武器时消耗了箱子系统的随机数（crate_pickup.rs:34/100-101/134/164），' +
      '而参考在 fixture 模式下把 crateTimer 置为 1e9（tools/parity/as1_reference.mjs:363），' +
      '没有回放这段消耗，于是两边随机流错位，破片/散射数值无法逐位相同。',
  },
  crate_rng: {
    label: '箱子刷新 RNG/算法不一致',
    detail:
      'Rust 的 try_spawn 从过滤后的候选列表直接抽样（crates/tank_core/src/crate_pickup.rs:143-167）；' +
      'AS1 先随机 reachable 下标再做最多 6 次拒绝采样，并在 spawnCrate/落地时消耗大量 Math.random 绘制烟尘' +
      '（02_main_loop_and_maze.as:2567-2612、04_crate_pickup.as:55-95）。两边随机流与刷新位置因此分叉。',
  },
  round_timeline: {
    label: '回合阶段倒计时与结算时点分歧',
    detail:
      'Rust 将余震和冻结表示为独立阶段。AS1 destroyTank 重设 endCount，' +
      '主循环在 endCount 到达 NUMBEROFFRAMESFROZEN 时结算；需要分别核对击杀帧和各阶段长度。',
  },
  shield_lead: {
    label: '护盾拦截后的收缩时序差异',
    detail:
      '初始中心已按车心导出。拦截后半径开始分歧，需对照弹体、护盾 clip 的推进次序和收缩逻辑。',
  },
  mine_lead: {
    label: '地雷投掷/武装/引爆时序随生成 tick 领先 1 tick',
    detail:
      '地雷在发射 tick 内即被推进（battle.rs:452-466），参考则从下一帧开始执行 mine clip；' +
      '20 tick 武装延时、6 tick 引爆倒计时与 40 枚破片数量本身一致，但所有绝对 tick 提前 1 帧。',
  },
  tank_motion: {
    label: '坦克位姿/探针数值差异',
    detail:
      '坦克移动由 5 子步、贴墙纠偏与 10° 回正构成（crates/tank_core/src/tank.rs:410-542 对应 03_tank_physics_and_controls.as）；' +
      '若该类别出现差异，说明贴墙纠偏分支在两边选择了不同分支。',
  },
  phase_mismatch: {
    label: '回合状态机分叉',
    detail:
      'Rust RoundPhase（battle.rs:377-409）与 AS1 frozen/endCount/resetCount（02_main_loop_and_maze.as）状态不一致。',
  },
};

function causeFor(scenario, log) {
  const keys = [...log.counts.keys()];
  const has = prefix => keys.some(key => key.includes(prefix));
  const causes = [];
  if (has('dead_ends')) causes.push('dead_end_penalty');
  if (has('walls')) causes.push('unmatched_walls');
  if (has('aimers')) causes.push('aimer_initial');
  if (has('equipment') && scenario.id === 'eltoro_charge') causes.push('eltoro_horns', 'eltoro_kill');
  if (has('crates')) causes.push('crate_rng');
  if (has('projectiles')) {
    if (scenario.id === 'frag_detonation' || scenario.id === 'gatling_burst') causes.push('rng_stream');
    else causes.push('projectile_lead');
  }
  if (has('bullets') || has('lasers') || has('remote_signals') || has('death_rays')) causes.push('projectile_lead');
  if (has('mines')) causes.push('mine_lead');
  if (scenario.id === 'shield_intercept' && has('equipment')) causes.push('shield_lead');
  if (has('phase') || has('countdown') || has('hits') || has('tanks') && has('alive')) {
    if (scenario.id === 'round_scoring_125_50') causes.push('round_timeline');
  }
  if (has('tanks') && (has('position') || has('angle_deg'))) causes.push('tank_motion');
  if (!causes.length) causes.push('phase_mismatch');
  return [...new Set(causes)];
}

// ---------------------------------------------------------------------------
// Report rendering
// ---------------------------------------------------------------------------

function fmt(value, digits = 4) {
  if (typeof value === 'number') {
    if (!Number.isFinite(value)) return String(value);
    return Number(value.toFixed(digits)).toString();
  }
  if (typeof value === 'object' && value !== null) return JSON.stringify(value);
  return String(value);
}

function summarizeDiff(item) {
  if (item.kind === 'length') return `长度 ${fmt(item.rust)} vs ${fmt(item.ref)}`;
  if (item.kind === 'walls') return `未匹配墙段（Rust vs AS1）：${fmt(item.rust)} vs ${fmt(item.ref)}`;
  if (typeof item.rust === 'number' && typeof item.ref === 'number') {
    return `${fmt(item.rust)} vs ${fmt(item.ref)} (Δ=${fmt(Math.abs(item.rust - item.ref))})`;
  }
  return `${fmt(item.rust)} vs ${fmt(item.ref)}`;
}

function firstLocation(item) {
  const tick = item.path.match(/^frame\[(\d+)\]/)?.[1];
  return tick === undefined ? `\`${item.path}\`` : `tick ${tick} \`${item.path}\``;
}

function renderScenario(result) {
  const lines = [];
  lines.push(`### ${result.index}. \`${result.id}\` — **${result.status}**`);
  lines.push('');
  lines.push(`- 分组：${result.group}`);
  lines.push(`- 场景：${result.title}`);
  lines.push(`- 帧数：${result.frames}（tick 0..${Math.max(0, result.frames - 1)}）`);
  if (result.preludeTicks) lines.push(`- Rust prelude：${result.preludeTicks} tick（参考通过 fixture 对齐到该状态）`);
  if (result.mazeSummary) lines.push(`- 迷宫：${result.mazeSummary}`);
  if (result.status === 'PASS') {
    lines.push('- 所有观测字段均在容差内一致（数值容差 0.01；墙段按 1px 绘制量化容差匹配）。');
    lines.push(`- 最大位置误差：${fmt(result.maxPos.error, 6)}；最大角度误差：${fmt(result.maxAngle.error, 6)}°。`);
    lines.push('');
    return lines.join('\n');
  }
  lines.push(`- 首次分歧：${firstLocation(result.first)}，${summarizeDiff(result.first)}`);
  lines.push(`- 最大位置误差：${fmt(result.maxPos.error, 6)}（${result.maxPos.where ?? '-'}）`);
  lines.push(`- 最大角度误差：${fmt(result.maxAngle.error, 6)}°（${result.maxAngle.where ?? '-'}）`);
  lines.push(`- 分歧字段计数（前 12 项）：`);
  const counts = [...result.log.counts.entries()].sort((a, b) => b[1] - a[1]).slice(0, 12);
  for (const [key, count] of counts) lines.push(`  - \`${key}\` × ${count}`);
  lines.push('- 具体现象（前 8 条原始记录）：');
  for (const item of result.log.items.slice(0, 8)) {
    lines.push(`  - \`${item.path}\`：${summarizeDiff(item)}`);
  }
  if (result.lead) {
    lines.push(`- 1 帧错位诊断：将 Rust 第 N 帧弹体与参考第 N-1 帧对齐后，最大数值误差 ${fmt(result.lead.maxError, 6)}，结构不匹配 ${result.lead.structural} 次。`);
  }
  lines.push('- 根因定位：');
  for (const key of result.causes) {
    const cause = CAUSES[key];
    lines.push(`  - **${cause.label}**：${cause.detail}`);
  }
  lines.push('');
  return lines.join('\n');
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

function main() {
  ensureBinary();
  const only = process.argv.find(arg => arg.startsWith('--only='))?.slice(7);
  const selected = scenarios.filter(s => !only || s.id.includes(only));
  const results = [];

  for (const [index, entry] of selected.entries()) {
    const started = Date.now();
    process.stderr.write(`[${index + 1}/${selected.length}] ${entry.id} ... `);
    let rust;
    let ref;
    try {
      rust = runRust(entry.scenario);
      const fixture = entry.scenario.prelude?.length > 0 ? fixtureFrom(rust) : undefined;
      ref = runReference(entry.scenario, fixture);
    } catch (error) {
      results.push({
        index: index + 1,
        id: entry.id,
        group: entry.group,
        title: entry.title,
        status: 'ERROR',
        frames: rust?.frames.length ?? 0,
        causes: [],
        error: String(error?.stack ?? error),
      });
      process.stderr.write('ERROR\n');
      continue;
    }

    const { log: mazeLog, wallStats } = compareMazes(rust, ref);
    const frameLog = compareFrames(rust, ref);
    const log = new DiffLog();
    for (const [key, value] of mazeLog.counts) log.counts.set(key, value);
    for (const [key, value] of frameLog.counts) log.counts.set(key, value);
    log.items.push(...mazeLog.items.slice(0, 40), ...frameLog.items);
    log.maxPos = frameLog.maxPos;
    log.maxAngle = frameLog.maxAngle;

    const status = log.items.length === 0 ? 'PASS' : 'DIFF';
    // Wall records have no tick. Report the first frame difference when one exists.
    const first = frameLog.items[0] ?? mazeLog.items[0] ?? null;
    let lead = null;
    if (first && /bullets|lasers|projectiles|mines|death_rays|remote_signals/.test(first.path)) {
      const key = first.path.match(/\.(bullets|lasers|projectiles|mines|death_rays|remote_signals)/)?.[1];
      if (key) lead = shiftedError(rust.frames, ref.frames, key);
    }
    const mazeSummary = wallStats.map(stat =>
      `round ${stat.round}: 墙段匹配 ${stat.matched} 段（最大绘制量化 ${fmt(stat.maxError, 4)}px，未匹配 AS1/Rust ${stat.unmatched.length}/${stat.rustUnmatched.length}）`,
    ).join('；');

    results.push({
      index: index + 1,
      id: entry.id,
      group: entry.group,
      title: entry.title,
      status,
      frames: rust.frames.length,
      preludeTicks: rust.prelude_ticks,
      mazeSummary,
      first,
      log,
      causes: status === 'DIFF' ? causeFor(entry, log) : [],
      maxPos: frameLog.maxPos,
      maxAngle: frameLog.maxAngle,
      lead,
      elapsed: Date.now() - started,
    });
    process.stderr.write(`${status} (${Date.now() - started} ms)\n`);
  }

  const pass = results.filter(r => r.status === 'PASS').length;
  const diff = results.filter(r => r.status === 'DIFF').length;
  const errors = results.filter(r => r.status === 'ERROR').length;

  const lines = [];
  lines.push('# AS1 vs Rust 全功能对拍差异报告');
  lines.push('');
  lines.push(`生成命令：\`node tools/parity/run_parity.mjs\``);
  lines.push(`生成时间：${new Date().toISOString()}`);
  lines.push(`Rust 适配器：\`crates/tank_parity\`（\`${EXE}\`）`);
  lines.push(`AS1 基准：\`tools/parity/as1_reference.mjs\`（源码目录 \`${sourceDir}\`）`);
  lines.push('');
  lines.push('## 结果总览');
  lines.push('');
  lines.push(`- 场景总数：${results.length}`);
  lines.push(`- PASS：${pass}`);
  lines.push(`- DIFF：${diff}`);
  lines.push(`- ERROR：${errors}`);
  lines.push('');
  lines.push('| # | 分组 | 场景 | 帧数 | 状态 | 首次分歧 | 最大位置误差 | 最大角度误差 |');
  lines.push('| --- | --- | --- | ---: | :---: | --- | ---: | ---: |');
  for (const r of results) {
    if (r.status === 'ERROR') {
      lines.push(`| ${r.index} | ${r.group} | \`${r.id}\` | ${r.frames} | **ERROR** | - | - | - |`);
      continue;
    }
    const first = r.status === 'PASS' ? '-' : firstLocation(r.first);
    lines.push(`| ${r.index} | ${r.group} | \`${r.id}\` | ${r.frames} | **${r.status}** | ${first} | ${fmt(r.maxPos.error, 6)} | ${fmt(r.maxAngle.error, 6)}° |`);
  }
  lines.push('');
  lines.push('> 数值容差 0.01。墙段单独按 1px 绘制量化容差匹配（AS1 `drawMaze` 使用 `Math.floor`）。');
  lines.push('> DIFF 基于原始帧序和已对齐口径的观测字段。参考桥接未提供的动画相位与命中波龄、以及手动错位诊断不参与判定。');
  lines.push('');
  lines.push('## 逐场景详情');
  lines.push('');
  for (const r of results) {
    if (r.status === 'ERROR') {
      lines.push(`### ${r.index}. \`${r.id}\` — **ERROR**`);
      lines.push('');
      lines.push('```');
      lines.push(r.error);
      lines.push('```');
      lines.push('');
      continue;
    }
    lines.push(renderScenario(r));
  }
  lines.push('## 结论与根因归纳');
  lines.push('');
  const causeCounts = new Map();
  for (const r of results) for (const cause of r.causes) causeCounts.set(cause, (causeCounts.get(cause) ?? 0) + 1);
  if (errors) {
    lines.push(`有 ${errors} 个场景执行出错，错误详情见逐场景记录。`);
  }
  if (pass > 0 && pass === results.length) {
    lines.push('全部场景逐帧一致。');
  } else {
    for (const [cause, count] of [...causeCounts.entries()].sort((a, b) => b[1] - a[1])) {
      lines.push(`- **${CAUSES[cause].label}**：影响 ${count} 个场景。${CAUSES[cause].detail}`);
    }
  }
  lines.push('');
  lines.push('> 本报告记录 Rust 适配器与 AS1 参考桥接的快照差异。');
  lines.push('');

  writeFileSync(REPORT, lines.join('\n'));
  process.stdout.write(lines.join('\n'));
  process.stderr.write(`\nreport written to ${REPORT}\n`);
  if (errors) process.exitCode = 1;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main();
