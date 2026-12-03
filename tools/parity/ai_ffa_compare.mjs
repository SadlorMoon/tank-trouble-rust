#!/usr/bin/env node
// Pure-4399 AI-vs-AI FFA (2-tank & 3-tank) automated parity comparison tool.
// Runs unmodified core_4399/ AS1 + Laika AI to generate realistic FFA combat inputs,
// replays the exact same maze/spawns/inputs on Rust `tank_parity`, and reports
// the first divergence tick and field across seeds and tank counts.
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../..');
const ALL_ORIGINAL_WEAPONS = ['laser', 'frag', 'gatling', 'homing', 'rc_missile', 'death_ray', 'mine'];
const POS_TOL = 0.05;
const ANG_TOL = 0.05;

const opts = Object.fromEntries(
  process.argv.slice(2).map(arg => {
    const [k, v = 'true'] = arg.replace(/^--/, '').split('=');
    return [k, v];
  })
);
const tankCounts = (opts.tanks ?? '2,3').split(',').map(Number);
const seeds = (opts.seeds ?? '17,42,119,2026').split(',').map(Number);
const ticks = Number(opts.ticks ?? 300);
const poolName = opts.pool ?? 'all'; // 'all' (7 original weapons) | 'classic' (laser only)
const specials = poolName === 'classic' ? ['laser'] : ALL_ORIGINAL_WEAPONS;

if (
  tankCounts.some(n => n !== 2 && n !== 3) ||
  seeds.some(s => !Number.isSafeInteger(s) || s < 0) ||
  !Number.isSafeInteger(ticks) || ticks < 1 ||
  !['all', 'classic'].includes(poolName)
) {
  console.error('Usage: node tools/parity/ai_ffa_compare.mjs [--tanks=2,3] [--seeds=17,42,119,2026] [--ticks=300] [--pool=all|classic]');
  process.exit(1);
}

// Import Runtime & AI cleanly from unmodified as1_reference.mjs without editing it.
const referenceUrl = new URL('./as1_reference.mjs', import.meta.url);
const reference = readFileSync(referenceUrl, 'utf8')
  .replaceAll('import.meta.url', JSON.stringify(referenceUrl.href))
  .replace(
    'this.attemptToMove = attemptToMove;',
    'this.attemptToMove = attemptToMove; this.expandedHitCheck = expandedHitCheck;'
  )
  .replaceAll('clip.onEnterFrame?.();', 'this.activeClip = clip; clip.onEnterFrame?.(); this.activeClip = null;');
const { Runtime, program, scopeFor, randomSource, sourceDir } = await import(
  `data:text/javascript;base64,${Buffer.from(`${reference}\nexport { Runtime, program, scopeFor, randomSource };`).toString('base64')}`
);

const aiSource = readFileSync(join(sourceDir, '05_ai_laika.as'), 'utf8');
const aiProgram = program(
  aiSource
    .replaceAll('switch(action.action)', 'switch(action?.action)')
    .replace(/distancesForMaze((?:\[[^\[\]\r\n]+\]){4})/g, (_, fields) =>
      `distancesForMaze${fields.replaceAll('][', ']?.[')}`
    ),
  '05_ai_laika.as',
  'Object.assign(this, { makeDecisionsAndUpdateGoal, decideActionsToAchieveGoal, setInputToDoActions, initTank: tank => { myTank = tank; } });'
);

// Build tank_parity binary once before running scenarios.
const build = spawnSync('cargo', ['build', '--quiet', '-p', 'tank_parity'], { cwd: root, encoding: 'utf8' });
if (build.status !== 0) {
  console.error('Failed to build tank_parity:\n', build.stderr);
  process.exit(1);
}
const parityBin = join(root, 'target', 'debug', process.platform === 'win32' ? 'tank_parity.exe' : 'tank_parity');

function makeScenario(tanks, seed) {
  let s = (seed ^ 0x9e3779b9) >>> 0;
  const nextInt = bound => {
    s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
    return s % bound;
  };
  const width = tanks === 3 ? 8 : 6;
  const height = tanks === 3 ? 6 : 5;
  const scale = Math.min(400 / (height + 0.125), 692 / (width + 0.125));
  // Find largest connected component in the AS1 maze so all spawns are mutually reachable.
  const probe = new Runtime({ width, height, seed, spawns: [[0.5 * scale, 0.5 * scale, 0]], specials: [] }, null);
  let pool = [];
  for (let x = 0; x < width; x++) {
    for (let y = 0; y < height; y++) {
      const comp = probe.root.calcReachable(probe.root.maze, x, y);
      if (comp.length > pool.length) pool = comp.map(p => [p.x, p.y]);
    }
  }
  const used = new Set();
  const spawns = [];
  while (spawns.length < tanks && used.size < pool.length) {
    const idx = nextInt(pool.length);
    if (used.has(idx)) continue;
    used.add(idx);
    const [cx, cy] = pool[idx];
    const angle = nextInt(36) * 10;
    spawns.push([(cx + 0.5) * scale, (cy + 0.5) * scale, angle]);
  }
  return { width, height, seed, spawns, specials };
}

function runAs1Ffa(scenario, maxTicks) {
  const runtime = new Runtime(scenario, null);
  const flash = runtime.root;
  flash.deadEnds = flash.findDeadEnds(flash.maze, flash.reachable);
  flash.substring = (v, s, c) => String(v).slice(Math.max(s, 0), Math.max(s, 0) + c);
  flash.tankFields = scenario.spawns.map(([x, y]) => ({
    x: Math.floor(x / flash.SCALE),
    y: Math.floor(y / flash.SCALE),
  }));
  for (const tank of runtime.tanks()) {
    tank.AItank = true;
    tank.ffaInput = { forward: false, backward: false, left: false, right: false, fire: false };
    const controller = tank.attachMovie('tankTroubleAI', 'AI', tank.getNextHighestDepth());
    const rng = randomSource(scenario.seed + tank.playerNumber);
    controller.random = n => rng.integer(n);
    controller.Math = Object.assign(Object.create(Math), { random: () => rng.decimal() });
    aiProgram.call(controller, scopeFor(controller, flash));
    controller.initTank(tank);
    controller.myMaze = flash.maze;
    const apply = controller.setInputToDoActions;
    controller.setInputToDoActions = () => {
      apply();
      tank.ffaInput = {
        forward: Boolean(tank.forward),
        backward: Boolean(tank.backup),
        left: Boolean(tank.turnLeft),
        right: Boolean(tank.turnRight),
        fire: Boolean(tank.fire),
      };
    };
  }
  runtime.flushInitializers();

  const frames = [runtime.frame()];
  const inputs = [];
  const idle = Array.from({ length: scenario.spawns.length }, () => ({}));
  const passages = extractPassages(flash.maze);
  for (let t = 0; t < maxTicks; t++) {
    const active = runtime.tanks();
    for (const tank of active) {
      tank.ffaInput = { forward: false, backward: false, left: false, right: false, fire: false };
    }
    runtime.step(idle);
    if (runtime.round > 1) break;
    const byId = new Map(active.map(tank => [tank.playerNumber, { ...tank.ffaInput }]));
    inputs.push(
      Array.from({ length: scenario.spawns.length }, (_, id) =>
        byId.get(id) ?? { forward: false, backward: false, left: false, right: false, fire: false }
      )
    );
    frames.push(runtime.frame());
  }
  return { frames, inputs, passages };
}

function extractPassages(maze) {
  const width = maze.length;
  const height = maze[0].length;
  const passages = [];
  for (let x = 0; x < width; x++) {
    for (let y = 0; y < height; y++) {
      const [, bottom, left] = maze[x][y];
      if (y + 1 < height && bottom === 0) passages.push([[x, y], [x, y + 1]]);
      if (x > 0 && left === 0) passages.push([[x - 1, y], [x, y]]);
    }
  }
  return passages;
}

function angleDiff(a, b) {
  return Math.abs((((a - b) % 360) + 540) % 360 - 180);
}

function firstDivergence(as1Frames, rustFrames) {
  const len = Math.min(as1Frames.length, rustFrames.length);
  for (let i = 0; i < len; i++) {
    const a = as1Frames[i];
    const r = rustFrames[i];
    if (a.phase !== r.phase) {
      return { tick: i, field: 'phase', as1: a.phase, rust: r.phase };
    }
    if (a.tanks.length !== r.tanks.length) {
      return { tick: i, field: 'tanks.length', as1: a.tanks.length, rust: r.tanks.length };
    }
    for (let k = 0; k < a.tanks.length; k++) {
      const at = a.tanks[k];
      const rt = r.tanks[k];
      if (at.alive !== rt.alive) {
        return { tick: i, field: `tank${k}.alive`, as1: at.alive, rust: rt.alive };
      }
      if (at.weapon !== rt.weapon) {
        return { tick: i, field: `tank${k}.weapon`, as1: at.weapon, rust: rt.weapon };
      }
      if (at.live_bullets !== rt.live_bullets) {
        return { tick: i, field: `tank${k}.live_bullets`, as1: at.live_bullets, rust: rt.live_bullets };
      }
      if (at.score !== rt.score) {
        return { tick: i, field: `tank${k}.score`, as1: at.score, rust: rt.score };
      }
      const dx = Math.abs(at.position[0] - rt.position[0]);
      const dy = Math.abs(at.position[1] - rt.position[1]);
      if (dx > POS_TOL || dy > POS_TOL) {
        return {
          tick: i,
          field: `tank${k}.pos`,
          as1: at.position.map(v => +v.toFixed(2)),
          rust: rt.position.map(v => +v.toFixed(2)),
        };
      }
      if (angleDiff(at.angle_deg, rt.angle_deg) > ANG_TOL) {
        return {
          tick: i,
          field: `tank${k}.angle`,
          as1: +at.angle_deg.toFixed(2),
          rust: +rt.angle_deg.toFixed(2),
        };
      }
    }
    if (a.bullets.length !== r.bullets.length) {
      return { tick: i, field: 'bullets.length', as1: a.bullets.length, rust: r.bullets.length };
    }
    if ((a.projectiles?.length ?? 0) !== (r.projectiles?.length ?? 0)) {
      return { tick: i, field: 'projectiles.length', as1: a.projectiles?.length ?? 0, rust: r.projectiles?.length ?? 0 };
    }
    if ((a.lasers?.length ?? 0) !== (r.lasers?.length ?? 0)) {
      return { tick: i, field: 'lasers.length', as1: a.lasers?.length ?? 0, rust: r.lasers?.length ?? 0 };
    }
  }
  return null;
}

const rows = [];
for (const n of tankCounts) {
  for (const seed of seeds) {
    const base = makeScenario(n, seed);
    const as1 = runAs1Ffa(base, ticks);
    const rustPayload = {
      width: base.width,
      height: base.height,
      seed: base.seed,
      passages: as1.passages,
      spawns: base.spawns,
      specials: base.specials,
      inputs: as1.inputs,
    };
    const proc = spawnSync(parityBin, [], {
      cwd: root,
      input: JSON.stringify(rustPayload),
      encoding: 'utf8',
      maxBuffer: 64 * 1024 * 1024,
    });
    if (proc.status !== 0) {
      rows.push({
        label: `${n}P-seed${seed}`,
        ticks: as1.inputs.length,
        status: 'ERROR',
        detail: proc.stderr.trim().slice(0, 120),
      });
      continue;
    }
    const rust = JSON.parse(proc.stdout);
    const diff = firstDivergence(as1.frames, rust.frames);
    rows.push({
      label: `${n}P-seed${seed}`,
      ticks: as1.inputs.length,
      status: diff ? `DIFF@${diff.tick}` : 'PASS',
      detail: diff ? `${diff.field}: AS1=${JSON.stringify(diff.as1)} vs Rust=${JSON.stringify(diff.rust)}` : '0 divergence',
    });
  }
}

console.log(`\nPure-4399 AI FFA Open-Loop Parity (pool=${poolName}, maxTicks=${ticks})`);
console.log('| Scenario | Ticks | Result | First Divergence |');
console.log('|---|---:|---|---|');
for (const r of rows) {
  console.log(`| ${r.label} | ${r.ticks} | ${r.status} | ${r.detail} |`);
}
const passed = rows.filter(r => r.status === 'PASS').length;
console.log(`\nSummary: ${passed}/${rows.length} PASS`);
