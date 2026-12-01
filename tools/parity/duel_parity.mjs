#!/usr/bin/env node
// Usage: node tools/parity/duel_parity.mjs [--ticks=1500] [--seeds=17,42,119] [--only=mixed]
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { closeSync, mkdtempSync, openSync, readFileSync, rmdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../..');
const weapons = ['laser', 'frag', 'gatling', 'homing', 'rc_missile', 'death_ray', 'mine'];
const modes = ['bullet', 'laser', 'frag', 'gatling', 'mixed'];
const inputKeys = ['left', 'forward', 'right', 'backward', 'fire'];
const clipShot = new Map([['laser', 0], ['fragbomb', 1], ['gatlingBullet', 3]]);
const selected = Object.fromEntries(process.argv.slice(2).map(arg => arg.slice(2).split('=')));
const seeds = (selected.seeds ?? '17,42,119').split(',').map(Number);
const ticks = Number(selected.ticks ?? 1500);
if (!Number.isSafeInteger(ticks) || ticks < 1 || seeds.some(seed => !Number.isSafeInteger(seed) || seed < 0)
    || (selected.only && !modes.includes(selected.only))
    || process.argv.slice(2).some(arg => !/^--(seeds|ticks|only)=.+$/.test(arg))) {
  throw Error('usage: node tools/parity/duel_parity.mjs [--ticks=1500] [--seeds=17,42,119] [--only=mixed]');
}

// Reuse the existing AS1 host without editing it or adding another physics implementation.
// Its per-tick Runtime is private. Export it in the in-memory module and resolve the original files locally.
const referenceUrl = new URL('./as1_reference.mjs', import.meta.url);
const reference = readFileSync(referenceUrl, 'utf8')
  .replaceAll('import.meta.url', JSON.stringify(referenceUrl.href))
  .replace("join(here, '../../../tank/core_4399')", "join(here, '../../core_4399')")
  .replace('this.attemptToMove = attemptToMove;',
    'this.attemptToMove = attemptToMove; this.expandedHitCheck = expandedHitCheck;');
const { Runtime, program, scopeFor, randomSource, sourceDir } = await import(
  `data:text/javascript;base64,${Buffer.from(`${reference}\nexport { Runtime, program, scopeFor, randomSource };`).toString('base64')}`
);
const aiSource = readFileSync(join(sourceDir, '05_ai_laika.as'), 'utf8');
// AVM1 reads past an empty action stack or past the maze edge as undefined.
const ai = program(aiSource
  .replaceAll('switch(action.action)', 'switch(action?.action)')
  .replace(/distancesForMaze((?:\[[^\[\]\r\n]+\]){4})/g, (_, fields) =>
    `distancesForMaze${fields.replaceAll('][', ']?.[')}`),
  '05_ai_laika.as', `Object.assign(this, { makeDecisionsAndUpdateGoal, decideActionsToAchieveGoal,
    setInputToDoActions, initTank: tank => { myTank = tank; }, goal: () => myGoal.goal });`);

const decode = mask => Object.fromEntries(inputKeys.map((key, bit) => [key, Boolean(mask & (1 << bit))]));
const encode = tank => [tank.turnLeft, tank.forward, tank.turnRight, tank.backup, tank.fire]
  .reduce((value, pressed, bit) => value | (Number(Boolean(pressed)) << bit), 0);
const cell = (position, scale) => position.map(value => Math.floor(value / scale));

function runAs1(scenario, initial, seed, replay) {
  const fixture = scenario.spawns.map(([x, y, angle_deg]) => ({ position: [x, y], angle_deg, weapon: initial }));
  const runtime = new Runtime(scenario, fixture);
  const flash = runtime.root;
  flash.deadEnds = flash.findDeadEnds(flash.maze, flash.reachable);
  flash.substring = (value, start, count) => String(value).slice(Math.max(start, 0), Math.max(start, 0) + count);
  flash.tankFields = fixture.map(({ position }) => {
    const [x, y] = cell(position, flash.SCALE);
    return { x, y };
  });
  // Keep the original AI's random choices reproducible. The world uses the existing reference stream.
  if (!replay) {
    for (const tank of runtime.tanks()) {
      tank.username = 'Laika';
      const controller = tank.attachMovie('tankTroubleAI', 'AI', tank.getNextHighestDepth());
      const rng = randomSource(seed + tank.playerNumber);
      controller.random = n => rng.integer(n);
      controller.Math = Object.assign(Object.create(Math), { random: () => rng.decimal() });
      ai.call(controller, scopeFor(controller, flash));
      controller.initTank(tank);
      controller.myMaze = flash.maze;
      const apply = controller.setInputToDoActions;
      controller.setInputToDoActions = () => {
        apply();
        tank.duelInput = encode(tank);
      };
    }
  }
  if (scenario.specials.length) {
    // The fixture constructor disables the timer. Restore the stock initial timer for pickup rounds.
    const rng = randomSource(0);
    flash.crateTimer = (flash.CRATESPAWNTIMEBASE + rng.integer(flash.CRATESPAWNTIMERANDOM))
      * flash.settingsCrateSpawnModifier;
    for (const [x, y] of scenario.starting_crates) {
      const index = flash.reachable.findIndex(p => p.x === x && p.y === y);
      if (index === -1) throw Error(`starting crate (${x},${y}) is unreachable in AS1`);
      flash.reachable[index].used = true;
      flash.spawnCrate(index, flash.SCALE);
    }
    runtime.flushInitializers();
  }
  let shots;
  let pickups;
  const attach = runtime.clip.bind(runtime);
  runtime.clip = (parent, kind, name, depth) => {
    const shot = clipShot.get(kind);
    if (shot !== undefined) shots[shot]++;
    return attach(parent, kind, name, depth);
  };
  const setWeapon = flash.setWeapon;
  flash.setWeapon = (owner, weapon) => {
    if (owner.currentWeapon === 'bullet' && weapon !== 'bullet') pickups++;
    return setWeapon(owner, weapon);
  };
  const fireWeapon = flash.fireWeapon;
  flash.fireWeapon = (owner, weapon) => {
    if (weapon === 'frag' && owner.fragFired) shots[2]++;
    return fireWeapon(owner, weapon);
  };

  const frames = [];
  for (let i = 0; i < (replay?.length ?? ticks); i++) {
    const tanks = runtime.tanks();
    for (const tank of tanks) tank.duelInput = 0;
    shots = [0, 0, 0, 0];
    pickups = 0;
    try {
      runtime.step(replay ? replay[i].inputs.map(decode) : [{}, {}]);
      const frame = runtime.frame();
      frames.push({ ...frame, shots, pickups, frozen: frame.phase === 'frozen',
        inputs: replay ? replay[i].inputs : tanks.map(tank => tank.duelInput),
        tanks: frame.tanks.map((tank, id) => ({ ...tank, status: tanks[id].AI?.goal() })) });
      if (frame.phase === 'frozen') break;
    } catch (error) {
      const stack = error.stack.replace(/data:text\/javascript;base64,[\w+/=]+/g, 'as1_reference.mjs');
      throw Error(`AS1 ${initial} seed=${seed}, tick ${i + 1}\n${stack}`);
    }
  }
  return frames;
}

function rustDuel(mode, seed) {
  // Redirect into a file so the runner also works in Windows sandboxes that disallow child pipes.
  const scratch = mkdtempSync(join(tmpdir(), 'tank-duel-'));
  const trace = join(scratch, 'trace.jsonl');
  try {
    const stdout = openSync(trace, 'w');
    try {
      const run = spawnSync('cargo', ['run', '--locked', '--quiet', '-p', 'tank_ai', '--example', 'duel_runner',
        '--', mode, String(seed), String(ticks)], { cwd: root, stdio: ['inherit', stdout, 'inherit'] });
      if (run.error) throw run.error;
      if (run.status !== 0) throw Error(`duel_runner exited ${run.status}`);
    } finally {
      closeSync(stdout);
    }
    const [scenario, ...frames] = readFileSync(trace, 'utf8').trim().split(/\r?\n/).map(line => JSON.parse(line));
    if (!frames.length) throw Error('duel_runner returned no frames');
    scenario.specials = mode === 'mixed' ? weapons : [];
    return { scenario, frames };
  } finally {
    rmSync(trace, { force: true });
    rmdirSync(scratch);
  }
}

function summarize(frames, scenario) {
  const scale = Math.min(400 / (scenario.height + 0.125), 692 / (scenario.width + 0.125));
  const totals = { settled: 0, wins: [0, 0], draws: 0, timeout: 0, kills: [0, 0], self: 0,
    pickups: 0, shots: [0, 0, 0, 0], moving: 0, blocked: 0, longest: 0 };
  let previous = scenario.spawns.map(([x, y]) => ({ position: [x, y], alive: true }));
  const streak = [0, 0];
  for (const frame of frames) {
    totals.pickups += frame.pickups;
    frame.shots.forEach((count, i) => { totals.shots[i] += count; });
    for (const [owner, victim] of frame.hits) {
      if (owner === victim) totals.self++;
      else totals.kills[owner]++;
    }
    for (const [id, tank] of frame.tanks.entries()) {
      const old = previous[id];
      const movement = old.alive && !old.control_locked && Boolean(frame.inputs[id] & 0b01010);
      const distance = Math.hypot(tank.position[0] - old.position[0], tank.position[1] - old.position[1]);
      const blocked = movement && distance < scale * 0.018;
      totals.moving += Number(movement);
      totals.blocked += Number(blocked);
      streak[id] = blocked ? streak[id] + 1 : 0;
      totals.longest = Math.max(totals.longest, streak[id]);
    }
    previous = frame.tanks;
  }
  const end = frames.at(-1);
  if (end.frozen) {
    totals.settled++;
    const winner = end.tanks.find(tank => tank.score > 0);
    if (winner) totals.wins[winner.id]++;
    else totals.draws++;
  } else totals.timeout++;
  return totals;
}

function firstDifference(as1, rust, controls) {
  const angleDelta = (a, b) => Math.abs(((a - b + 540) % 360) - 180);
  const length = Math.min(as1.length, rust.length);
  for (let i = 0; i < length; i++) {
    const a = as1[i];
    const r = rust[i];
    for (const [id, at] of a.tanks.entries()) {
      const rt = r.tanks[id];
      const fields = controls ? (a.inputs[id] !== r.inputs[id] ? ['input'] : [])
        : ['alive', 'weapon', 'score', 'control_locked'].filter(key => at[key] !== rt[key]);
      if (!controls && angleDelta(at.angle_deg, rt.angle_deg) > 0.01) fields.push('angle_deg');
      if (!controls && at.position.some((v, axis) => Math.abs(v - rt.position[axis]) > 0.01)) fields.push('position');
      if (!fields.length) continue;
      const side = (frame, tank) => `${frame.inputs[id]} ${tank.status ?? ''} ${tank.weapon}/${tank.alive ? 'alive' : 'dead'}`
        + ` (${tank.position.map(v => v.toFixed(2)).join(',')},${(((tank.angle_deg + 540) % 360) - 180).toFixed(2)}°)`;
      const values = fields.filter(key => ['score', 'control_locked'].includes(key))
        .map(key => ` ${key}=${at[key]}/${rt[key]}`).join('');
      return `tick ${r.tick} P${id + 1} ${fields.join(',')} AS1=${side(a, at)} Rust=${side(r, rt)}${values}`;
    }
    if (!controls && (a.frozen !== r.frozen || JSON.stringify(a.hits) !== JSON.stringify(r.hits))) {
      return `tick ${r.tick} AS1 hits=${JSON.stringify(a.hits)} frozen=${a.frozen}`
        + ` Rust hits=${JSON.stringify(r.hits)} frozen=${r.frozen}`;
    }
  }
  return as1.length === rust.length ? 'equal' : `trace length AS1=${as1.length} Rust=${rust.length}`;
}

function combine(rows) {
  const result = structuredClone(rows[0]);
  for (const row of rows.slice(1)) {
    for (const [key, value] of Object.entries(row)) {
      if (Array.isArray(value)) value.forEach((n, i) => { result[key][i] += n; });
      else if (key === 'longest') result[key] = Math.max(result[key], value);
      else result[key] += value;
    }
  }
  return result;
}

function format(s) {
  const wall = s.moving ? `${(100 * s.blocked / s.moving).toFixed(1)}%` : 'n/a';
  return `settled=${s.settled} wins=${s.wins.join('/')} draws=${s.draws} timeout=${s.timeout} kills=${s.kills.join('/')}`
    + ` self=${s.self} pickups=${s.pickups} laser/frag/detonate/gatling=${s.shots.join('/')}`
    + ` wall=${wall} (${s.blocked}/${s.moving}, max streak ${s.longest})`;
}

console.log(`AS1 Laika SHA-256 ${createHash('sha256').update(aiSource).digest('hex')}`);
console.log('P1/P2 share seeded passages, starting poses and loadouts. Wall = moving attempts below 0.018 cell.');
console.log('Mixed shares starting crate cells, with each engine handling crate contents and later spawns.');
console.log('Input mask: left=1 forward=2 right=4 backward=8 fire=16. Pose shown after the step.');
for (const mode of modes.filter(mode => !selected.only || mode === selected.only)) {
  const as1Rows = [];
  const rustRows = [];
  for (const seed of seeds) {
    const { scenario, frames: rust } = rustDuel(mode, seed);
    const initial = mode === 'mixed' ? 'bullet' : mode;
    const as1 = runAs1(scenario, initial, seed);
    const replay = runAs1(scenario, initial, seed, rust);
    as1Rows.push(summarize(as1, scenario));
    rustRows.push(summarize(rust, scenario));
    console.log(`${mode} seed=${seed} ticks AS1/Rust=${as1.length}/${rust.length}`);
    console.log(`  first input  ${firstDifference(as1, rust, true)}`);
    console.log(`  first state  ${firstDifference(as1, rust, false)}`);
    console.log(`  Rust replay  ${firstDifference(replay, rust, false)}`);
  }
  console.log(`${mode} AS1  ${format(combine(as1Rows))}`);
  console.log(`${mode} Rust ${format(combine(rustRows))}`);
}
