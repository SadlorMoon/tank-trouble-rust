'use strict';

const readline = require('node:readline');
const {performance} = require('node:perf_hooks');
const {FORWARD, BACK, FIRE, DRIVE, SIN, COS, TOP, Maze, angle, heading, diff, bearing, distance,
  steer, driveToward} = require('./physics');
const {HORIZON, forecast, normalize, dangerForecast, riskAt, shotBallistic, shotLaser, shotDeathRay,
  fragCommand, guideRemote} = require('./weapons');
const {verifyEvasions, verifyDuel, wallMoves} = require('./verify');

const state = {};

function reset(obs) {
  state.round = obs.round;
  state.maze = new Maze(obs.maze);
  state.previous = new Map();
  state.sightings = [];
  state.messages = new Map();
  state.motionKeys = 0;
  state.anchor = null;
  state.lastFire = -50;
  state.lastSay = -50;
  state.lastThought = -50;
  state.thought = '';
  state.shots = [];
  state.bank = null;
  state.stalled = 0;
  state.lastPose = null;
}

function tankPose(raw, scale) {
  const t = normalize(raw, scale);
  t.a = heading(t.angle);
  t.nose = TOP[t.equipment?.kind === 'el_toro' ? 'el_toro' : t.weapon] || TOP.bullet;
  return t;
}

function updateMines(obs, me, scale) {
  const visible = (obs.mines || []).map(m => normalize(m, scale));
  for (const mine of visible) {
    if (!mine.settled) continue;
    const known = state.sightings.find(p => distance(p, mine) < .095);
    if (known) Object.assign(known, mine, {seenAt: obs.tick});
    else state.sightings.push({...mine, seenAt: obs.tick});
  }
  for (const event of obs.events || []) {
    if (event.kind !== 'detonated' || event.weapon !== 'mine') continue;
    const place = normalize(event, scale);
    state.sightings = state.sightings.filter(p => distance(p, place) > .18);
  }
  const remembered = state.sightings.filter(p => distance(p, me) < 3 && !visible.some(m => distance(m, p) < .08))
    .map(p => ({...p, deadly_delay: Math.max(0, p.deadly_delay - (obs.tick - p.seenAt))}));
  return [...visible, ...remembered];
}

function readChat(obs, allies) {
  for (const msg of obs.team_msgs || []) {
    if (!allies.some(a => a.id === msg.from)) continue;
    const box = /^我去拿(\d+)列(\d+)行的箱子$/u.exec(msg.text);
    const focus = /^我盯(\d+)号敌车$/u.exec(msg.text);
    const firing = /^我朝(\d+)号开火，注意炮线$/u.exec(msg.text);
    if (box) state.messages.set(msg.from, {box: [Number(box[1]) - 1, Number(box[2]) - 1], expires: obs.tick + 58});
    if (focus) state.messages.set(msg.from, {target: Number(focus[1]) - 1, expires: obs.tick + 52});
    if (firing) state.messages.set(msg.from, {target: Number(firing[1]) - 1, firing: true, expires: obs.tick + 24});
  }
  for (const [id, msg] of state.messages) {
    if (msg.expires < obs.tick || !allies.some(a => a.id === id)) state.messages.delete(id);
  }
}

function missileEscape(ctx) {
  const {me, maze, obs, enemies} = ctx;
  if (!ctx.hazard.guidedNearby) return null;
  const pursuing = (obs.projectiles || []).filter(p => p.kind === 'homing' && p.target === me.id)
    .map(p => normalize(p, maze.scale)).filter(p => maze.routeLength(me, p) < 2.55);
  if (!pursuing.length) return null;
  const ownMissile = obs.projectiles.some(p => p.kind === 'homing' && p.owner === me.id);
  if (!ownMissile && enemies.some(e => distance(me, e) < .95 && e.visible) && me.live_bullets < me.max_bullets) return null;
  const from = maze.cell(me.x, me.y);
  const ranges = maze.distances[from];
  let destination;
  let best = -Infinity;
  for (let i = 0; i < ranges.length; i++) {
    if (ranges[i] < 1 || ranges[i] > 3) continue;
    const p = maze.centers[i];
    let value = Math.min(...pursuing.map(m => maze.routeLength(p, m))) - ranges[i] * .73;
    if (maze.links[i].length < 2) value -= 1.6;
    else if (maze.links[i].length > 2) value += .17;
    if (enemies.some(e => distance(e, p) < .72)) value -= .33;
    if (value > best) {
      best = value;
      destination = p;
    }
  }
  return destination ? maze.waypoint(me, destination) : null;
}

function objective(ctx) {
  const {me, maze, obs, enemies, allies} = ctx;
  let target;
  let best = Infinity;
  for (const e of enemies) {
    e.range = maze.routeLength(me, e);
    e.visible = distance(me, e) < 4.5 && maze.clear(me.x, me.y, e.x, e.y);
    let value = e.visible ? distance(me, e) - .37 : e.range;
    if (e.equipment?.kind === 'shield' && me.weapon === 'bullet') value += .55;
    if (e.control_locked && e.weapon !== 'death_ray') value -= .22;
    for (const msg of state.messages.values()) if (msg.target === e.id) value -= msg.firing ? .13 : .32;
    if (value < best) {
      best = value;
      target = e;
    }
  }
  const escape = missileEscape(ctx);
  if (escape) return {kind: 'escape', target, waypoint: escape};
  if (!enemies.length) return {kind: 'wait', waypoint: me};
  if (!target) target = enemies[0];
  const d = distance(me, target);
  if (me.weapon === 'laser' && !target.visible && d < 4.5) {
    const bank = bankAngle(ctx);
    if (bank != null) return {kind: 'bank', target, angle: bank, waypoint: me};
  }
  if (me.weapon === 'bullet' && me.equipment?.kind !== 'el_toro') {
    let crate;
    let cheapest = Infinity;
    for (const raw of obs.crates || []) {
      const item = normalize(raw, maze.scale);
      let cost = maze.routeLength(me, item);
      for (const [id, msg] of state.messages) {
        if (msg.box?.[0] === Math.floor(item.x) && msg.box[1] === Math.floor(item.y)) {
          const ally = allies.find(a => a.id === id);
          if (ally && maze.routeLength(ally, item) < cost + .30) cost += 3.4;
        }
      }
      if (allies.some(a => a.id < me.id && a.weapon === 'bullet' && maze.routeLength(a, item) < cost + .18)) cost += 1.2;
      if (cost < cheapest) {
        cheapest = cost;
        crate = item;
      }
    }
    if (crate && cheapest < (me.equipment ? 2.5 : 5.1)
        && (!target.visible || d > 1.36 || (cheapest < .48 && d > .73))
        && cheapest < Math.max(1.2, target.range + (obs.mode === 'brawl' ? .75 : -.4))) {
      return {kind: 'crate', target, crate, waypoint: maze.waypoint(me, crate)};
    }
  }
  if (me.weapon === 'death_ray' || (target.visible && d < 3.4)) {
    const lead = me.weapon === 'death_ray' ? 15 : me.weapon === 'laser' ? 3 : Math.min(17, Math.max(2, Math.round((d - .27) / .112)));
    const p = target.motion[0][lead];
    const fraction = me.weapon === 'death_ray' ? .65 : .66;
    const aim = {x: target.x + (p.x - target.x) * fraction, y: target.y + (p.y - target.y) * fraction};
    if (me.weapon !== 'death_ray' && !maze.clear(me.x, me.y, aim.x, aim.y)) {
      aim.x = target.x;
      aim.y = target.y;
    }
    const standoff = me.weapon === 'laser' ? 1.34 : me.weapon === 'remote' ? 1.65
      : target.equipment?.kind === 'shield' ? 1.35 : target.weapon === 'frag' ? 1.27 : .89;
    return {kind: 'aim', target, aim, standoff, waypoint: target};
  }
  let waypoint = maze.waypoint(me, target);
  if (state.anchor && obs.tick - state.anchor.tick > 24 && distance(me, waypoint) > .31) {
    const center = maze.centers[maze.cell(me.x, me.y)];
    if (distance(center, me) > .22) waypoint = center;
  }
  return {kind: 'route', target, waypoint};
}

function bankAngle(ctx) {
  const {me, obs, started} = ctx;
  if (state.bank && obs.tick <= state.bank.until) return state.bank.angle;
  state.bank = null;
  if (obs.tick % 4 !== 0) return null;
  let best = 1.28;
  for (const turn of [0, 10, -10, 20, -20, 30, -30, 50, -50]) {
    if (performance.now() - started > 4) break;
    const a = angle(me.a + turn);
    const score = shotLaser(ctx, {path: [me, {...me, a}]}) - Math.abs(turn) * .012;
    if (score > best) {
      best = score;
      state.bank = {angle: a, until: obs.tick + Math.abs(turn) / 10 + 1};
    }
  }
  return state.bank?.angle ?? null;
}

function drivingPolicy(ctx, p) {
  const {intent, me} = ctx;
  if (intent.kind === 'wait') return 0;
  if (intent.kind === 'bank') return steer(p.a, intent.angle);
  if (intent.kind !== 'aim') return driveToward(p, intent.waypoint);
  const aim = bearing(intent.aim.x - p.x, intent.aim.y - p.y);
  const turn = steer(p.a, aim);
  if (me.weapon === 'death_ray') return turn;
  const gap = distance(p, intent.target);
  const error = Math.abs(diff(aim, p.a));
  if (error > 42) return turn;
  if (gap > intent.standoff + .14) return turn | FORWARD;
  if (gap < intent.standoff - .18) return turn | BACK;
  return turn;
}

function positionValue(ctx, p) {
  const {intent, me} = ctx;
  if (intent.kind === 'wait') return -distance(p, me) * .29;
  if (intent.kind === 'bank') return -Math.abs(diff(intent.angle, p.a)) / 72 - distance(p, me) * .75;
  if (intent.kind !== 'aim') {
    const d = distance(p, intent.waypoint);
    const direction = bearing(intent.waypoint.x - p.x, intent.waypoint.y - p.y);
    const err = Math.abs(diff(direction, p.a));
    return -d * 1.27 - (d > .16 ? Math.min(err, (180 - err) * 1.15 + 14) / 285 : 0);
  }
  const direction = bearing(intent.aim.x - p.x, intent.aim.y - p.y);
  const err = Math.abs(diff(direction, p.a));
  const d = distance(p, intent.target);
  const room = me.weapon === 'death_ray' ? 0 : Math.abs(d - intent.standoff) * .72;
  return -room - err / (me.weapon === 'death_ray' ? 62 : 125);
}

function rollout(ctx, keys, style) {
  const {me, maze, hazard} = ctx;
  const p = {x: me.x, y: me.y, a: me.a, nose: me.nose};
  const path = [{...p}];
  const inputs = [];
  let score = 0;
  let risk = 0;
  for (let t = 1; t <= HORIZON; t++) {
    let next = keys;
    if (t > 1) {
      if (style === 0 || t > 8) next = drivingPolicy(ctx, p);
      else if (t > 4) next &= FORWARD | BACK;
      else if (style === 2 && t === 2) next &= ~(FORWARD | BACK);
    }
    if (t === 1 && ctx.exactMoves) Object.assign(p, ctx.exactMoves.get(keys));
    else maze.drive(p, next, me.nose);
    inputs.push(next);
    path.push({...p});
    if (hazard.active) risk += riskAt(p, t, hazard, me);
    if (t === 1) {
      score += positionValue(ctx, p) * .32;
      if (ctx.nearWall && (keys & (FORWARD | BACK)) && distance(me, p) < .008) score -= .14;
    }
    if (t === 5) score += positionValue(ctx, p) * .50;
    if (t === 10) score += positionValue(ctx, p) * .35;
    if (t === HORIZON) score += positionValue(ctx, p) * .31;
  }
  if (keys !== state.motionKeys) score -= .023;
  if (keys !== 0) score -= .015;
  return {keys, path, inputs, value: score - risk, risk};
}

function planMove(ctx) {
  const plans = [];
  ctx.exactMoves = wallMoves(ctx);
  for (const keys of DRIVE) {
    let plan = rollout(ctx, keys, 0);
    if (ctx.hazard.active && !ctx.urgent && performance.now() - ctx.started < 6) {
      const alternative = rollout(ctx, keys, 1);
      if (alternative.value > plan.value) plan = alternative;
    }
    if (ctx.hazard.guidedNearby && !ctx.urgent && performance.now() - ctx.started < 4.9) {
      const brake = rollout(ctx, keys, 2);
      if (brake.value > plan.value) plan = brake;
    }
    plans.push(plan);
  }
  return plans.sort((a, b) => b.value - a.value);
}

function shouldDropMine(ctx, plan) {
  const {obs, me, maze, intent} = ctx;
  if (obs.tick - state.lastFire < 6 || intent.kind === 'wait') return false;
  const p = plan.path[1];
  const behindX = p.x - SIN[p.a] * .43;
  const behindY = p.y - COS[p.a] * .43;
  if (ctx.allies.some(a => distance(a, {x: behindX, y: behindY}) < .75)) return false;
  const safe = !intent.target.visible || distance(me, intent.target) > 1.65;
  const movesAway = (plan.keys & FORWARD) && distance(p, plan.path[7]) > .23;
  return movesAway || (safe && (obs.mode === 'item' || !maze.blocked(behindX, behindY)));
}

function selectAttack(ctx, plans) {
  const {me, intent, obs, enemies, maze} = ctx;
  const best = plans[0];
  if (!enemies.length) return {plan: best, fire: false};
  const weapon = me.equipment?.kind === 'el_toro' ? 'el_toro' : me.weapon;
  if (weapon !== 'gatling' && me.trigger_latched) return {plan: best, fire: false};
  if (weapon === 'frag') {
    const linked = fragCommand(ctx, best);
    if (linked === true) return {plan: best, fire: true};
    if (linked === false) {
      const safe = plans.slice(1, 4).find(p => best.value - p.value < .4 && fragCommand(ctx, p));
      return safe ? {plan: safe, fire: true} : {plan: best, fire: false};
    }
  }
  if (weapon === 'homing' && obs.projectiles?.some(p => p.kind === 'homing' && p.owner === me.id)) return {plan: best, fire: false};
  if (weapon === 'mine') return {plan: best, fire: shouldDropMine(ctx, best)};
  if (weapon === 'bullet' && me.live_bullets >= me.max_bullets) return {plan: best, fire: false};
  if (weapon !== 'death_ray' && weapon !== 'laser' && !enemies.some(e => distance(e, me) < 4.3)) {
    return {plan: best, fire: false};
  }

  let threshold = {bullet: .38, laser: 1.10, frag: .50, death_ray: 1.42,
    homing: .51, remote: .71, el_toro: .82, gatling: .27}[weapon] ?? .65;
  if (weapon === 'bullet' && me.live_bullets + 1 >= me.max_bullets
      && !enemies.some(e => e.visible && distance(e, me) < 1.28)) threshold = .66;
  let chosen = best;
  let top = best.value;
  let fire = false;
  for (const plan of plans) {
    if (plan.value < best.value - 2.1 || performance.now() - ctx.started > 7.2) break;
    let shot;
    if (weapon === 'laser') shot = shotLaser(ctx, plan);
    else if (weapon === 'death_ray') shot = shotDeathRay(ctx, plan);
    else shot = shotBallistic(ctx, plan, weapon);
    if (weapon === 'bullet' && shot < 1.57 && state.shots.some(s => (obs.tick - s.tick < 9)
        && Math.abs(diff(s.angle, plan.path[1].a)) < 5 && distance(s, plan.path[1]) < .48)) shot *= .50;
    if (weapon === 'gatling' && shot >= 0 && !me.gatling?.active && intent.target?.range < 2.5
        && maze.clear(plan.path[1].x, plan.path[1].y,
          plan.path[1].x + SIN[plan.path[1].a] * .64, plan.path[1].y + COS[plan.path[1].a] * .64)) shot = Math.max(shot, .32);
    if (weapon === 'el_toro' && shot >= -.01 && intent.kind === 'route' && distance(me, intent.target) > 1.7) {
      const p = plan.path[1];
      const direction = bearing(intent.waypoint.x - p.x, intent.waypoint.y - p.y);
      const corridor = maze.clear(p.x, p.y, p.x + SIN[p.a] * 1.2, p.y + COS[p.a] * 1.2, .19);
      const roomToCharge = !ctx.allies.some(a => distance(a, p) < 2.7) && !ctx.hazard.active;
      if (roomToCharge && Math.abs(diff(direction, p.a)) < 17 && (corridor || obs.tick > 34)) shot = Math.max(shot, .94);
      if (roomToCharge && obs.mode === 'item' && obs.tick >= 13 && intent.target.range > 3.0) shot = Math.max(shot, 1.03);
    }
    if (shot <= threshold) continue;
    const value = plan.value + .76 * (shot - threshold) + .07;
    if (value > top) {
      top = value;
      chosen = plan;
      fire = true;
    }
  }
  return {plan: chosen, fire};
}

function publish(obs, action, thought, say = null) {
  const result = {round: obs.round, tick: obs.tick, f: !!(action & 1), b: !!(action & 2),
    l: !!(action & 4), r: !!(action & 8), fire: !!(action & FIRE)};
  if (obs.tick - state.lastThought >= 5 && (thought !== state.thought || obs.tick - state.lastThought >= 36)) {
    result.thought = thought;
    state.thought = thought;
    state.lastThought = obs.tick;
  }
  if (say && obs.tick - state.lastSay >= 20) {
    result.say = say;
    state.lastSay = obs.tick;
  }
  return result;
}

function decide(obs, started) {
  if (obs.round !== state.round || obs.tick <= state.tick) reset(obs);
  state.tick = obs.tick;
  if (!obs.me.alive) return publish(obs, 0, '');
  if (obs.phase !== 'playing' && obs.phase !== 'aftermath') return publish(obs, 0, '等结算');
  const maze = state.maze;
  const me = tankPose(obs.me, maze.scale);
  const others = obs.tanks.filter(t => t.alive && t.id !== me.id).map(t => tankPose(t, maze.scale));
  const allies = others.filter(t => me.team != null && t.team === me.team);
  const enemies = others.filter(t => me.team == null || t.team !== me.team);
  state.shots = state.shots.filter(s => obs.tick - s.tick < 9);
  for (const e of obs.events || []) {
    if (e.kind === 'weapon_fired' && e.owner === me.id && e.weapon === 'bullet') {
      state.shots.push({...normalize(e, maze.scale), tick: obs.tick});
    }
  }
  for (const t of others) forecast(maze, t, state.previous.get(t.id));
  state.previous = new Map(others.map(t => [t.id, t]));
  if (!state.anchor || distance(state.anchor, me) > .27) state.anchor = {x: me.x, y: me.y, tick: obs.tick};
  if (state.lastPose && (state.motionKeys & (FORWARD | BACK)) && distance(state.lastPose, me) < .017) state.stalled++;
  else state.stalled = 0;
  state.lastPose = me;
  readChat(obs, allies);
  const nearWall = (state.stalled >= 4 || me.a % 10 !== 0) && maze.blocked(me.x, me.y, .30);
  const ctx = {obs, maze, me, allies, enemies, others, started, nearWall, urgent: others.length > 5};
  if (me.control_locked) {
    const guided = me.weapon === 'remote';
    const thought = guided ? '引导导弹' : me.weapon === 'death_ray' ? '死光蓄射'
      : me.equipment?.kind === 'el_toro' ? '蛮牛蓄力' : '激光扫过';
    return publish(obs, guided ? guideRemote(ctx) : 0, thought);
  }
  ctx.mines = updateMines(obs, me, maze.scale);
  ctx.hazard = dangerForecast(ctx);
  ctx.intent = objective(ctx);
  const plans = verifyEvasions(ctx, planMove(ctx));
  const {plan, fire} = verifyDuel(ctx, plans, selectAttack(ctx, plans));
  state.motionKeys = plan.keys;
  if (fire) state.lastFire = obs.tick;
  const {intent} = ctx;
  const dodging = ctx.hazard.active && plans.some(p => p.risk > plan.risk + 2.8);
  const thought = fire ? '开火' : dodging ? '躲开来弹' : intent.kind === 'crate' ? '去捡道具'
    : intent.kind === 'bank' ? '找反弹角' : intent.kind === 'escape' ? '甩开导弹'
    : intent.kind === 'aim' ? '瞄准敌车' : intent.kind === 'route' ? '沿路追击' : '守住残局';
  let say;
  if (allies.length) {
    if (intent.kind === 'crate') say = `我去拿${Math.floor(intent.crate.x) + 1}列${Math.floor(intent.crate.y) + 1}行的箱子`;
    else if (fire && intent.target?.visible && allies.some(a => distance(a, me) < 2.1)) say = `我朝${intent.target.id + 1}号开火，注意炮线`;
    else if (dodging && obs.tick - state.lastSay >= 38) say = '有弹飞来，先躲一下';
    else if (intent.target) say = `我盯${intent.target.id + 1}号敌车`;
  }
  return publish(obs, plan.keys | (fire ? FIRE : 0), thought, say);
}

function warmUp() {
  const base = {type: 'tick', protocol: 1, phase: 'playing', round: 0, mode: 'classic',
    maze: {width: 3, height: 3, scale: 128, wall_thickness: 16, walls: []},
    bullets: [{owner: 1, x: 160, y: 210, vx: 11.52, vy: 0, ticks_left: 244}]};
  const me = {id: 0, x: 192, y: 184, angle: 30, alive: true, weapon: 'bullet', max_bullets: 5, live_bullets: 0};
  const other = {id: 1, x: 176, y: 268, angle: 0, alive: true, weapon: 'bullet', live_bullets: 1};
  for (let tick = 0; tick < 14; tick++) {
    me.x += 1.9;
    other.y -= .7;
    decide({...base, tick, me, tanks: [me, other]}, performance.now());
  }
}

warmUp();

const input = readline.createInterface({input: process.stdin, crlfDelay: Infinity, terminal: false});
input.on('line', (line) => {
  if (!line) return;
  const started = performance.now();
  const obs = JSON.parse(line);
  if (obs.type === 'end') {
    input.close();
    return;
  }
  process.stdout.write(`${JSON.stringify(decide(obs, started))}\n`);
});
