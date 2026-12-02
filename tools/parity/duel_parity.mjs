#!/usr/bin/env node
// Compare the original decision loop and Rust, then check a fixed 30-duel stress matrix.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { closeSync, existsSync, mkdtempSync, openSync, readFileSync, rmdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../..');
const weapons = ['laser', 'frag', 'gatling', 'homing', 'rc_missile', 'death_ray', 'mine'];
const modes = ['bullet', 'laser', 'frag', 'gatling', 'mixed'];
const fixtures = ['homing', 'rc_missile', 'death_ray', 'mine', 'el_toro', 'shield'];
const inputKeys = ['left', 'forward', 'right', 'backward', 'fire'];
const clipShot = new Map([['laser', 0], ['fragbomb', 1], ['gatlingBullet', 3]]);
const weaponNames = { deathRay: 'death_ray', remote: 'rc_missile', elToro: 'el_toro' };
const clipWeapons = { bullet: 'bullet', laser: 'laser', fragbomb: 'frag', fragbombfragment: 'frag',
  gatlingBullet: 'gatling', homingbullet: 'homing', rCMissile: 'rc_missile', deathRay: 'death_ray', mine: 'mine', elToro: 'el_toro' };
const selected = Object.fromEntries(process.argv.slice(2).map(arg => arg.slice(2).split('=')));
const seeds = (selected.seeds ?? '17,42,119').split(',').map(Number);
const ticks = Number(selected.ticks ?? 1500);
const opening = Number(selected.opening ?? 0);
const firstActionTick = 16;
if (!Number.isSafeInteger(ticks) || ticks < 1 || seeds.some(seed => !Number.isSafeInteger(seed) || seed < 0)
    || !Number.isSafeInteger(opening) || opening < 0
    || (selected.only && ![...modes, ...fixtures, 'stress'].includes(selected.only))
    || process.argv.slice(2).some(arg => !/^--(seeds|ticks|only|opening)=.+$/.test(arg))) {
  throw Error('usage: node tools/parity/duel_parity.mjs [--ticks=1500] [--seeds=17,42,119] [--only=mixed] [--opening=16]');
}

// Reuse the existing AS1 host without editing it or adding another physics implementation.
// Its per-tick Runtime is private. Export it in the in-memory module and resolve the original files locally.
const referenceUrl = new URL('./as1_reference.mjs', import.meta.url);
const reference = readFileSync(referenceUrl, 'utf8')
  .replaceAll('import.meta.url', JSON.stringify(referenceUrl.href))
  .replace("join(here, '../../../tank/core_4399')", JSON.stringify(
    [resolve(root, 'core_4399'), resolve(root, '../../core_4399')].find(path => existsSync(join(path, '05_ai_laika.as')))))
  .replace('this.attemptToMove = attemptToMove;',
    'this.attemptToMove = attemptToMove; this.expandedHitCheck = expandedHitCheck;')
  .replaceAll('clip.onEnterFrame?.();', 'this.activeClip = clip; clip.onEnterFrame?.(); this.activeClip = null;');
const { Runtime, program, scopeFor, randomSource, sourceDir } = await import(
  `data:text/javascript;base64,${Buffer.from(`${reference}\nexport { Runtime, program, scopeFor, randomSource };`).toString('base64')}`
);
const aiSource = readFileSync(join(sourceDir, '05_ai_laika.as'), 'utf8');
// AVM1 reads past an empty action stack or past the maze edge as undefined.
const ai = program(aiSource
  .replaceAll('_loc3_ = checkBulletPath(_loc2_);', '_loc3_ = checkBulletPath(_loc2_); this.recordProbe?.(_loc2_, _loc3_);')
  .replaceAll('switch(action.action)', 'switch(action?.action)')
  .replace(/distancesForMaze((?:\[[^\[\]\r\n]+\]){4})/g, (_, fields) =>
    `distancesForMaze${fields.replaceAll('][', ']?.[')}`),
  '05_ai_laika.as', `Object.assign(this, { makeDecisionsAndUpdateGoal, decideActionsToAchieveGoal,
    setInputToDoActions, initTank: tank => { myTank = tank; }, goal: () => myGoal.goal,
    decision: () => ({ id: myGoal.id, period: myGoal.period, priority: myGoal.priority,
      aggression: currentAggresiveness, continuous: myGoal.updateContinuously,
      actions: myActionsForGoal?.map(action => ({ ...action })) }) });`);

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
      if (opening) {
        controller.recordProbe = (angle, result) => tank.duelProbes.push({ angle, ...result });
      }
      ai.call(controller, scopeFor(controller, flash));
      if (opening) {
        const decide = controller.makeDecisionsAndUpdateGoal;
        controller.makeDecisionsAndUpdateGoal = () => {
          if (runtime.tick === opening) {
            tank.duelBefore = { angle: tank._rotation, decision: controller.decision(), aimers: runtime.tanks()
              .filter(other => other !== tank && other.currentEquipment === 'aimer')
              .map(other => {
                const a = other.equipment;
                return { hit: a.hit?.playerNumber, end: [a._x + a.x, a._y + a.y],
                  speed: [a.xSpeed, a.ySpeed] };
              }) };
          }
          return decide();
        };
      }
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
  let events;
  let hitKinds;
  const attach = runtime.clip.bind(runtime);
  runtime.clip = (parent, kind, name, depth) => {
    const shot = clipShot.get(kind);
    if (shot !== undefined) shots[shot]++;
    const clip = attach(parent, kind, name, depth);
    if (kind === 'fragbombfragment') clip.duelWeapon = runtime.activeClip?.kind === 'mine' ? 'mine' : 'frag';
    else if (clipWeapons[kind] && kind !== 'elToro') events.push(['fire', clipWeapons[kind]]);
    return clip;
  };
  const registerHit = flash.registerHit;
  flash.registerHit = (owner, victim) => {
    const source = runtime.activeClip;
    hitKinds.push(source?.duelWeapon ?? clipWeapons[source?.kind] ?? 'unknown');
    return registerHit(owner, victim);
  };
  const setWeapon = flash.setWeapon;
  flash.setWeapon = (owner, weapon) => {
    if (owner.currentWeapon === 'bullet' && weapon !== 'bullet') {
      pickups++;
      events.push(['pickup', weaponNames[weapon] ?? weapon, owner.playerNumber]);
    }
    return setWeapon(owner, weapon);
  };
  const fireWeapon = flash.fireWeapon;
  flash.fireWeapon = (owner, weapon) => {
    if (weapon === 'frag' && owner.fragFired) {
      shots[2]++;
      events.push(['detonate', 'frag', owner.playerNumber]);
    }
    if (weapon === 'elToro') events.push(['fire', 'el_toro', owner.playerNumber]);
    return fireWeapon(owner, weapon);
  };

  const frames = [];
  for (let i = 0; i < (replay?.length ?? ticks); i++) {
    const tanks = runtime.tanks();
    for (const tank of tanks) {
      tank.duelInput = 0;
      if (opening) tank.duelProbes = [];
    }
    shots = [0, 0, 0, 0];
    pickups = 0;
    events = [];
    hitKinds = [];
    try {
      const shieldCounts = runtime.clips.filter(clip => clip.kind === 'shield' && clip.trace_hitCount !== undefined)
        .map(clip => [clip, clip.trace_hitCount]);
      runtime.step(replay ? replay[i].inputs.map(decode) : [{}, {}]);
      for (const [clip, before] of shieldCounts) {
        for (let impact = before; impact < clip.trace_hitCount; impact++) events.push(['block', 'shield', clip.owner.playerNumber]);
      }
      const frame = runtime.frame();
      frames.push({ ...frame, shots, pickups, events, hitKinds, playing: frame.phase === 'playing', frozen: frame.phase === 'frozen',
        inputs: replay ? replay[i].inputs : tanks.map(tank => tank.duelInput),
        tanks: frame.tanks.map((tank, id) => ({ ...tank, status: tanks[id].AI?.goal(),
          ...(opening === i + 1 && !replay
            ? { decision: tanks[id].AI.decision(), before: tanks[id].duelBefore, probes: tanks[id].duelProbes } : {}) })) });
      if (frame.phase === 'frozen') break;
    } catch (error) {
      const stack = error.stack.replace(/data:text\/javascript;base64,[\w+/=]+/g, 'as1_reference.mjs');
      throw Error(`AS1 ${initial} seed=${seed}, tick ${i + 1}\n${stack}`);
    }
  }
  return frames;
}

function rustDuel(mode, seed, layout = 'classic') {
  // Redirect into a file so the runner also works in Windows sandboxes that disallow child pipes.
  const scratch = mkdtempSync(join(tmpdir(), 'tank-duel-'));
  const trace = join(scratch, 'trace.jsonl');
  try {
    const stdout = openSync(trace, 'w');
    try {
      const run = spawnSync('cargo', ['run', '--locked', '--quiet', '-p', 'tank_ai', '--example', 'duel_runner',
        '--', mode, String(seed), String(ticks), layout], { cwd: root, stdio: ['inherit', stdout, 'inherit'] });
      if (run.error) throw run.error;
      if (run.status !== 0) throw Error(`duel_runner exited ${run.status}`);
    } finally {
      closeSync(stdout);
    }
    const [scenario, ...frames] = readFileSync(trace, 'utf8').trim().split(/\r?\n/).map(line => JSON.parse(line));
    if (!frames.length) throw Error('duel_runner returned no frames');
    scenario.specials = mode === 'mixed' ? weapons : [];
    if (mode === 'el_toro' || mode === 'shield') scenario.equipment = [mode, mode];
    return { scenario, frames };
  } finally {
    rmSync(trace, { force: true });
    rmdirSync(scratch);
  }
}

function segmentDistance(p, a, b) {
  const dx = b[0] - a[0];
  const dy = b[1] - a[1];
  const t = Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy || 1)));
  return Math.hypot(p[0] - a[0] - t * dx, p[1] - a[1] - t * dy);
}

function rustHitKind(previous, frame, owner, victim, scale, explosions) {
  const p = frame.tanks[victim].position;
  const kinds = new Set();
  for (const [kind, id, x, y, vx, vy] of previous.sources ?? []) {
    if (id !== owner || segmentDistance(p, [x, y], [x + vx, y + vy]) > scale * 0.36) continue;
    if (kind !== 'fragment') {
      kinds.add(kind);
      continue;
    }
    const origins = explosions.filter(e => e.owner === owner && Math.hypot(x - e.x, y - e.y) <= scale * 3.2);
    if (!origins.length) kinds.add('fragment');
    for (const origin of origins) kinds.add(origin.kind);
  }
  for (const [kind, id, points] of [...previous.beams ?? [], ...frame.beams ?? []]) {
    if (id === owner && points.slice(1).some((end, i) => segmentDistance(p, points[i], end) < scale * 0.34)) kinds.add(kind);
  }
  if (frame.rams?.includes(owner)) kinds.add('el_toro');
  return kinds.size === 1 ? [...kinds][0] : 'unknown';
}

function rememberExplosions(previous, frame, scale, explosions) {
  for (const [owner, x, y] of previous.mines ?? []) {
    if (!frame.mines.some(([id, nx, ny]) => id === owner && Math.hypot(nx - x, ny - y) < scale * 0.14)) {
      explosions.push({ kind: 'mine', owner, x, y, tick: frame.tick });
    }
  }
  for (const [kind, owner, x, y] of previous.sources ?? []) {
    if (kind === 'frag' && !frame.sources.some(([type, id]) => type === kind && id === owner)) {
      explosions.push({ kind, owner, x, y, tick: frame.tick });
    }
  }
  return explosions.filter(e => frame.tick - e.tick <= 40);
}

const metrics = ['pickup', 'fire', 'hit', 'self', 'block', 'detonate'];
const kinds = ['bullet', ...weapons, 'el_toro', 'shield', 'fragment', 'unknown'];
const emptyWeapons = () => Object.fromEntries(kinds.map(kind => [kind, metrics.map(() => 0)]));

function summarize(frames, scenario) {
  const scale = Math.min(400 / (scenario.height + 0.125), 692 / (scenario.width + 0.125));
  const totals = { settled: 0, wins: [0, 0], draws: 0, timeout: 0, kills: [0, 0], self: 0,
    pickups: 0, shots: [0, 0, 0, 0], moving: 0, blocked: 0, longest: 0,
    ticks: frames.length, maxTicks: frames.length, stalled: 0, circling: 0, idle: 0, byWeapon: emptyWeapons() };
  let previous = { tanks: scenario.spawns.map(([x, y, angle_deg]) => ({ position: [x, y], angle_deg, alive: true })) };
  const streak = [0, 0];
  const local = [[], []];
  let explosions = [];
  const incidents = [new Set(), new Set()];
  const count = (event, kind) => { totals.byWeapon[kind in totals.byWeapon ? kind : 'unknown'][metrics.indexOf(event)]++; };
  for (const frame of frames) {
    totals.pickups += frame.pickups;
    frame.shots.forEach((count, i) => { totals.shots[i] += count; });
    for (const [event, kind] of frame.events) count(event, kind);
    if (frame.sources) explosions = rememberExplosions(previous, frame, scale, explosions);
    for (const [index, [owner, victim]] of frame.hits.entries()) {
      const kind = frame.hitKinds?.[index] ?? rustHitKind(previous, frame, owner, victim, scale, explosions);
      count(owner === victim ? 'self' : 'hit', kind);
      if (owner === victim) totals.self++;
      else totals.kills[owner]++;
    }
    for (const [id, tank] of frame.tanks.entries()) {
      const old = previous.tanks[id];
      const movement = old.alive && !old.control_locked && Boolean(frame.inputs[id] & 0b01010);
      const distance = Math.hypot(tank.position[0] - old.position[0], tank.position[1] - old.position[1]);
      const blocked = movement && distance < scale * 0.018;
      totals.moving += Number(movement);
      totals.blocked += Number(blocked);
      streak[id] = blocked ? streak[id] + 1 : 0;
      totals.longest = Math.max(totals.longest, streak[id]);
      if (!frame.playing || old.control_locked || !tank.alive) {
        local[id].length = 0;
        continue;
      }
      if (streak[id] >= 40) incidents[id].add('stalled');
      const rotation = Math.abs(((tank.angle_deg - old.angle_deg + 540) % 360) - 180);
      const history = local[id];
      history.push({ p: tank.position, rotation, distance });
      if (history.length > 100) history.shift();
      if (history.length === 100) {
        if (history.every(({ p }) => Math.hypot(p[0] - history[0].p[0], p[1] - history[0].p[1]) < scale * 0.6)
            && history.reduce((sum, step) => sum + step.rotation, 0) >= 720) incidents[id].add('circling');
        if (history.reduce((sum, step) => sum + step.distance, 0) < scale * 0.20
            && history.reduce((sum, step) => sum + step.rotation, 0) < 30) incidents[id].add('idle');
      }
    }
    previous = frame;
  }
  for (const incident of incidents.flatMap(set => [...set])) totals[incident]++;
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

function recordWindow(totals, as1, rust, from, to) {
  let equalPrefix = as1.length >= to && rust.length >= to;
  for (let i = 0; i < Math.min(to, as1.length, rust.length); i++) {
    for (const [id, input] of as1[i].inputs.entries()) {
      const equal = input === rust[i].inputs[id];
      equalPrefix &&= equal;
      if (i + 1 < from) continue;
      totals.slots++;
      totals.equalSlots += Number(equal);
    }
  }
  totals.equalPrefixes += Number(equalPrefix);
}

function combine(rows) {
  const result = structuredClone(rows[0]);
  for (const row of rows.slice(1)) {
    for (const [key, value] of Object.entries(row)) {
      if (key === 'byWeapon') {
        for (const [kind, counts] of Object.entries(value)) counts.forEach((n, i) => { result[key][kind][i] += n; });
      } else if (Array.isArray(value)) value.forEach((n, i) => { result[key][i] += n; });
      else if (key === 'longest' || key === 'maxTicks') result[key] = Math.max(result[key], value);
      else result[key] += value;
    }
  }
  return result;
}

function format(s) {
  const wall = s.moving ? `${(100 * s.blocked / s.moving).toFixed(1)}%` : 'n/a';
  return `settled=${s.settled} wins=${s.wins.join('/')} draws=${s.draws} timeout=${s.timeout} kills=${s.kills.join('/')}`
    + ` self=${s.self} pickups=${s.pickups} laser/frag/detonate/gatling=${s.shots.join('/')}`
    + ` wall=${wall} (${s.blocked}/${s.moving}, max streak ${s.longest})`
    + ` stall/spin/idle=${s.stalled}/${s.circling}/${s.idle} maxTicks=${s.maxTicks}`;
}

function printWeapons(label, totals) {
  const rows = Object.entries(totals.byWeapon).filter(([, counts]) => counts.some(Boolean));
  console.log(`${label} pickup/fire/hit/self/block/detonate ${rows.map(([kind, counts]) => `${kind}=${counts.join('/')}`).join(' ')}`);
}

console.log(`AS1 Laika SHA-256 ${createHash('sha256').update(aiSource).digest('hex')}`);
console.log('P1/P2 share seeded passages, starting poses and loadouts. Wall = moving attempts below 0.018 cell.');
console.log('Mixed shares starting crate cells, with each engine handling crate contents and later spawns.');
console.log('Input mask: left=1 forward=2 right=4 backward=8 fire=16. Pose shown after the step.');
let openings = 0;
let matchingOpenings = 0;
let slots = 0;
let matchingSlots = 0;
const windows = [20, 27, 32, 40, 50].map(end => ({ end, slots: 0, equalSlots: 0, equalPrefixes: 0 }));
const classic = [];
const extra = [];
let duels = 0;
let as1Self = 0;
let rustSelf = 0;
for (const mode of [...modes, ...fixtures].filter(mode => !selected.only || mode === selected.only)) {
  const as1Rows = [];
  const rustRows = [];
  for (const seed of fixtures.includes(mode) && !selected.seeds ? [42] : seeds) {
    const { scenario, frames: rust } = rustDuel(mode, seed);
    const initial = ['mixed', 'el_toro', 'shield'].includes(mode) ? 'bullet' : mode;
    const as1 = runAs1(scenario, initial, seed);
    const replay = runAs1(scenario, initial, seed, rust);
    if (modes.includes(mode) && as1.length >= firstActionTick && rust.length >= firstActionTick) {
      const a = as1.slice(0, firstActionTick);
      const r = rust.slice(0, firstActionTick);
      openings++;
      matchingOpenings += Number(firstDifference(a, r, true) === 'equal'
        && firstDifference(a, r, false) === 'equal');
      for (const [id, input] of a.at(-1).inputs.entries()) {
        slots++;
        matchingSlots += Number(input === r.at(-1).inputs[id]);
      }
    }
    const aTotal = summarize(as1, scenario);
    const rTotal = summarize(rust, scenario);
    as1Rows.push(aTotal);
    rustRows.push(rTotal);
    if (modes.includes(mode)) {
      as1Self += aTotal.self;
      rustSelf += rTotal.self;
      duels++;
      classic.push([aTotal, rTotal]);
      for (const window of windows) recordWindow(window, as1, rust, firstActionTick + 1, window.end);
    } else extra.push([aTotal, rTotal]);
    console.log(`${mode} seed=${seed} ticks AS1/Rust=${as1.length}/${rust.length}`);
    console.log(`  first input  ${firstDifference(as1, rust, true)}`);
    console.log(`  first state  ${firstDifference(as1, rust, false)}`);
    console.log(`  Rust replay  ${firstDifference(replay, rust, false)}`);
    const selfTicks = frames => frames.flatMap(frame => frame.hits
      .filter(([owner, victim]) => owner === victim).map(([owner]) => `${frame.tick}:P${owner + 1}`));
    console.log(`  self hits    AS1=${aTotal.self} [${selfTicks(as1)}] Rust=${rTotal.self} [${selfTicks(rust)}]`);
    if (opening && as1[opening - 1] && rust[opening - 1]) {
      const a = as1[opening - 1];
      const r = rust[opening - 1];
      for (const [id, tank] of a.tanks.entries()) {
        console.log(`  tick ${opening} P${id + 1} AS1=${a.inputs[id]} ${tank.status}`
          + ` ${JSON.stringify(tank.decision)} before=${JSON.stringify(tank.before)} probes=${JSON.stringify(tank.probes)}`
          + ` Rust=${r.inputs[id]} ${r.tanks[id].status}`);
      }
    }
  }
  console.log(`${mode} AS1  ${format(combine(as1Rows))}`);
  console.log(`${mode} Rust ${format(combine(rustRows))}`);
}
if (openings) {
  console.log(`Matching through tick ${firstActionTick} (input and state): ${matchingOpenings}/${openings}`
    + `. Matching slot inputs at tick ${firstActionTick}: ${matchingSlots}/${slots}.`);
}
for (const { end, slots, equalSlots, equalPrefixes } of windows) {
  if (duels && end <= ticks) console.log(`Matching inputs through tick ${end}: ${equalPrefixes}/${duels} duels;`
    + ` slot inputs on ticks ${firstActionTick + 1}–${end}: ${equalSlots}/${slots}.`);
}
if (duels) console.log(`Total self hits AS1/Rust=${as1Self}/${rustSelf} in ${duels} duels.`);
for (const [label, rows] of [['Classic', classic], ['Special fixtures', extra]]) {
  if (!rows.length) continue;
  printWeapons(`${label} AS1`, combine(rows.map(([as1]) => as1)));
  printWeapons(`${label} Rust`, combine(rows.map(([, rust]) => rust)));
}

if (!selected.only || selected.only === 'stress') {
  const matrix = [
    ['open', 'bullet', [17, 42, 119, 193, 277, 419, 593, 881]],
    ['open', 'mixed', [29, 67, 151, 227, 311, 463, 631, 919]],
    ['corridor', 'bullet', [37, 83, 167, 239, 347, 521, 701]],
    ['corridor', 'mixed', [53, 107, 181, 263, 373, 557, 773]],
  ];
  const all = [];
  for (const [layout, mode, seeds] of matrix) {
    const rows = [];
    for (const seed of seeds) {
      const { scenario, frames } = rustDuel(mode, seed, layout);
      const row = summarize(frames, scenario);
      rows.push(row);
      console.log(`Stress ${layout}/${mode} seed=${seed} ${format(row)}`);
    }
    const totals = combine(rows);
    all.push(totals);
    console.log(`Stress ${layout}/${mode} ${format(totals)}`);
  }
  const totals = combine(all);
  console.log(`Stress Rust ${format(totals)}`);
  printWeapons('Stress Rust', totals);
  if (totals.timeout || totals.stalled || totals.circling || totals.idle) process.exitCode = 1;
}
