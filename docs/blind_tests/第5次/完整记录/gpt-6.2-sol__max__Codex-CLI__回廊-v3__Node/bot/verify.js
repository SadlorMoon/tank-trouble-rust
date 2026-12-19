'use strict';

const {performance} = require('node:perf_hooks');
const {SimClient} = require('./sim_client');
const {DRIVE, FORWARD, BACK, LEFT, FIRE, TOP, distance, bearing, diff, heading, steer} = require('./physics');

const sim = new SimClient();
let available = true;

function load(obs) {
  if (!available) return false;
  try {
    sim.load_obs(obs);
    return true;
  } catch (error) {
    available = false;
    process.stderr.write(`Physics preview disabled: ${error.message}\n`);
    return false;
  }
}

function wallMoves(ctx) {
  const {obs, me, maze, started} = ctx;
  if (!ctx.nearWall || performance.now() - started > 3.1) return null;
  const raw = {...obs.me, id: 0};
  const inert = {id: 1, x: maze.scale / 2, y: maze.scale / 2, angle: 0, alive: false};
  if (!load({protocol: 1, type: 'tick', round: obs.round, tick: obs.tick, phase: 'playing',
    maze: obs.maze, my_id: 0, me: raw, tanks: [raw, inert]})) return null;
  sim.save_slot(0);
  const poses = new Map();
  for (const keys of DRIVE) {
    sim.restore_slot(0);
    const t = sim.step([keys]).tanks[0];
    poses.set(keys, {x: t.x / maze.scale, y: t.y / maze.scale, a: heading(t.angle), nose: me.nose || TOP.bullet});
  }
  return poses;
}

// Check the most promising evasions with the SDK's collision rules when a shell is close.
// Opponent inputs are estimated from observed driving, with no speculative new shots.
function verifyEvasions(ctx, plans) {
  const {obs, me, hazard, started} = ctx;
  if (!hazard.active || performance.now() - started > 4.4) return plans;
  if (!hazard.guidedNearby && (plans[0].risk < .75 || !hazard.clouds[2].length)) return plans;
  if (obs.tanks.length > 4 && (obs.projectiles?.length || 0) > 14) return plans;
  const count = obs.tanks.length > 4 ? 4 : 7;
  const depth = obs.tanks.length > 4 ? 8 : 12;
  const candidates = plans.slice(0, count);
  const predictions = Array.from({length: depth}, (_, t) => {
    const row = Array(obs.tanks.length).fill(0);
    for (const other of ctx.others) row[other.id] = other.move | (t < 2 ? other.rotate : 0);
    return row;
  });
  const keys = candidates.map(p => predictions.map((base, t) => {
    const row = base.slice();
    row[me.id] = p.inputs[t];
    return row;
  }));
  if (!load(obs)) return plans;
  const exact = sim.probe(keys, me.id);
  if (exact.every(x => x.hit_tick != null)) {
    for (let i = 0; i < candidates.length; i++) candidates[i].value -= Math.max(1.2, 8.4 - exact[i].hit_tick * .69);
    return plans.sort((a, b) => b.value - a.value);
  }
  for (let i = 0; i < candidates.length; i++) {
    const hit = exact[i].hit_tick;
    if (hit != null) candidates[i].value -= Math.max(4.5, 18 - hit);
    else candidates[i].value += Math.min(1.7, candidates[i].risk * .19);
  }
  return plans.sort((a, b) => b.value - a.value);
}

function verifyDuel(ctx, plans, base) {
  const {obs, me, enemies, maze, started} = ctx;
  if (obs.tanks.length !== 2 || !enemies.length || obs.phase !== 'playing'
      || me.weapon !== 'bullet' || me.equipment?.kind === 'el_toro' || (obs.projectiles?.length || 0) > 5
      || performance.now() - started > 4.7) return base;
  const enemy = enemies[0];
  if (enemy.weapon !== 'bullet' || enemy.equipment?.kind === 'el_toro' || distance(me, enemy) > 1.25
      || !maze.clear(me.x, me.y, enemy.x, enemy.y, .005)) return base;

  const ready = !me.trigger_latched && me.live_bullets < me.max_bullets;
  const variants = [base];
  for (const plan of plans.slice(0, 7)) {
    if (plan !== base.plan || base.fire) variants.push({plan, fire: false});
    const p = plan.path[1];
    if (ready && variants.length < 14 && Math.abs(diff(bearing(enemy.x - p.x, enemy.y - p.y), p.a)) < 55
        && (plan !== base.plan || !base.fire)) variants.push({plan, fire: true});
  }
  const simulations = [];
  const hadFire = obs.events?.some(e => e.kind === 'weapon_fired' && e.owner === enemy.id);
  for (const option of variants) {
    for (const press of [false, true]) {
      let enemyAngle = enemy.a;
      const rows = [];
      for (let t = 0; t < 8; t++) {
        const row = [0, 0];
        const pose = option.plan.path[t + 1];
        let keys = option.plan.inputs[t];
        if (t === 0 ? option.fire : (t % 2 === 0 && Math.abs(diff(bearing(enemy.x - pose.x, enemy.y - pose.y), pose.a)) < 13)) keys |= FIRE;
        row[me.id] = keys;
        const aim = bearing(pose.x - enemy.x, pose.y - enemy.y);
        const error = Math.abs(diff(aim, enemyAngle));
        let other = enemy.move | (t < 2 ? enemy.rotate : 0);
        if (press) {
          const turn = steer(enemyAngle, aim);
          other = turn | (error < 34 ? (distance(me, enemy) > .65 ? FORWARD : BACK) : 0);
          if (turn) enemyAngle = heading(enemyAngle + (turn === LEFT ? -10 : 10));
        }
        if (t % 2 === (hadFire ? 1 : 0) && (press ? error < 30 : error < 19)) other |= FIRE;
        row[enemy.id] = other;
        rows.push(row);
      }
      simulations.push(rows);
    }
  }
  if (!load(obs)) return base;
  const exact = sim.probe(simulations, me.id);
  let win = base;
  let most = -Infinity;
  for (let i = 0; i < variants.length; i++) {
    const option = variants[i];
    let value = option.plan.value + (option === base ? .10 : 0) - (option.fire ? .17 : 0);
    for (let j = 0; j < 2; j++) {
      const result = exact[i * 2 + j];
      if (result.hit_tick != null) value -= 4.2 - result.hit_tick * .36;
      const kill = result.hits.find(x => x.owner === me.id && x.victim === enemy.id);
      if (kill) value += 1.75 - kill.tick * .105;
    }
    if (value > most) {
      most = value;
      win = option;
    }
  }
  return win;
}

module.exports = {verifyEvasions, verifyDuel, wallMoves};
