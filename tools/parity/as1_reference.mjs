import { createHash } from 'node:crypto';
import { existsSync, readFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Script } from 'node:vm';

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const files = {
  gameTank: '03_tank_physics_and_controls.as',
  crate: '04_crate_pickup.as',
  bullet: 'bullet',
  laser: 'laser',
  aimer: 'laser_aimer',
  fragbomb: 'frag_bomb',
  fragbombfragment: 'frag_fragment',
  gatling: 'gatling_controller',
  gatlingBullet: 'gatling_bullet',
  homingbullet: 'homing_missile',
  rCMissile: 'rc_missile',
  deathRay: 'death_ray',
  mine: 'mine',
  elToro: 'eq_el_toro',
  shield: 'eq_shield',
};
for (const symbol of Object.keys(files)) {
  if (!files[symbol].endsWith('.as')) {
    files[symbol] = `06_weapons_and_equipment/${files[symbol]}.as`;
  }
}
const mainFile = '02_main_loop_and_maze.as';
const settingsFile = '01_init_defaults_and_modes/settings_defaults.as';
const sourceFiles = [mainFile, settingsFile, ...Object.values(files)];

function findSourceDir() {
  if (process.env.AS1_SOURCE_DIR) return resolve(process.env.AS1_SOURCE_DIR);

  // A linked worktree may use the ignored AS1 files in the enclosing checkout.
  for (let root = repoRoot; ; root = dirname(root)) {
    const candidate = join(root, 'core_4399');
    if (sourceFiles.every(name => existsSync(join(candidate, name)))) return candidate;
    if (dirname(root) === root) return join(repoRoot, 'core_4399');
  }
}

export const sourceDir = findSourceDir();
const read = name => readFileSync(join(sourceDir, name), 'utf8');
const noop = () => {};
const sound = { start: noop, stop: noop };
const mask = (1n << 64n) - 1n;

// Deterministic replacement for Flash's unspecified PRNG. Generation shares a stream
// with Maze::generate. During battle this stream sees the original AS1 call order.
function randomSource(seed) {
  let state = BigInt(seed);
  const next = () => {
    state = (state + 0x9e3779b97f4a7c15n) & mask;
    let n = ((state ^ (state >> 30n)) * 0xbf58476d1ce4e5b9n) & mask;
    n = ((n ^ (n >> 27n)) * 0x94d049bb133111ebn) & mask;
    return n ^ (n >> 31n);
  };
  return {
    decimal: () => Number(next() >> 11n) / 2 ** 53,
    integer: limit => {
      const bound = BigInt(Math.floor(limit));
      if (bound <= 0n) return 0;
      const threshold = (1n << 64n) % bound;
      let value = next();
      while (value < threshold) value = next();
      return Number(value % bound);
    },
  };
}

const frames = {
  1: [45, 77.5, -55],
  5: [47.9, 87.5, -65],
  7: [45, 80, -57.5],
  13: [45, 89.95, -57.45],
  17: [45, 88.05, -65.55],
  18: [45, 45, -22.5],
  20: [45, 77.75, -55.25],
  33: [61, 81, -55],
  35: [57.3, 50.2, -27.7],
  37: [45, 99, -65.55],
  38: [45, 56, -22.5],
};
const rectangle = (x, y, right, bottom) => [[x, y], [right, y], [right, bottom], [x, bottom]];
const hull = rectangle(-30.5, -40.5, 30.5, 40.5);
const turretShape = ([width, height, nose]) => {
  const half = width / 2;
  const rear = nose + height;
  const barrel = Math.min(8, half);
  return [[-barrel, nose], [barrel, nose], [barrel, -23], [half, -10], [half * .72, rear],
    [-half * .72, rear], [-half, -10], [-barrel, -23]];
};
const pos = clip => [clip._x, clip._y];
const vec = (x, y) => ({ x, y });
const coords = ({ x, y }) => [x, y];
const turn = angle => ((angle % 360 + 540) % 360) - 180;
const position = clip => vec(...pos(clip));

function contains(poly, x, y) {
  let inside = false;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const [ax, ay] = poly[j];
    const [bx, by] = poly[i];
    const dx = bx - ax;
    const dy = by - ay;
    if (Math.abs(dx * (y - ay) - dy * (x - ax)) < 1e-9
      && x >= Math.min(ax, bx) && x <= Math.max(ax, bx)
      && y >= Math.min(ay, by) && y <= Math.max(ay, by)) return true;
    if ((ay > y) !== (by > y) && x < ax + (y - ay) * dx / dy) inside = !inside;
  }
  return inside;
}

function strokeHit({ a, b, width, cap }, x, y) {
  const radius = width / 2;
  const dx = b[0] - a[0];
  const dy = b[1] - a[1];
  const length = Math.hypot(dx, dy);
  const px = x - a[0];
  const py = y - a[1];
  if (!length) return Math.hypot(px, py) <= radius;
  const along = (px * dx + py * dy) / length;
  const cross = (py * dx - px * dy) / length;
  if (cap === 'square') return Math.abs(cross) <= radius && along >= -radius && along <= length + radius;
  const extension = along - Math.max(0, Math.min(length, along));
  return cross * cross + extension * extension <= radius * radius;
}

class Clip {
  constructor(runtime, parent, kind, name, depth) {
    Object.assign(this, {
      runtime, parent, kind, name, depth, activeClip: true, _x: 0, _y: 0, _xscale: 100,
      _yscale: 100, _alpha: 100, _visible: true, _currentframe: 1,
      strokes: [], fills: [], cursor: [0, 0], style: null, fill: null, background: {}, playing: false,
    });
  }
  get _X() { return this._x; }
  set _X(value) { this._x = value; }
  get _Y() { return this._y; }
  set _Y(value) { this._y = value; }
  get _rotation() { return this.rotation ?? 0; }
  set _rotation(value) { this.rotation = turn(value); }
  get _xmouse() {
    const p = { ...this.runtime.mouse };
    this.globalToLocal(p);
    return p.x;
  }
  get _ymouse() {
    const p = { ...this.runtime.mouse };
    this.globalToLocal(p);
    return p.y;
  }
  get _width() { return this.kind === 'base' ? 61 : this.turretDimensions[0]; }
  get _height() { return this.kind === 'base' ? 81 : this.turretDimensions[1]; }
  get turretDimensions() { return frames[this._currentframe] ?? frames[1]; }
  getDepth() { return this.depth; }
  getNextHighestDepth() { return ++this.runtime.depth; }
  attachMovie(kind, name, depth) { return this.runtime.clip(this, kind, name, depth); }
  createEmptyMovieClip(name, depth) { return this.attachMovie('empty', name, depth); }
  removeMovieClip() {
    this.activeClip = false;
    if (this.parent?.[this.name] === this) delete this.parent[this.name];
  }
  swapDepths(other) {
    if (typeof other === 'number') this.depth = other;
    else [this.depth, other.depth] = [other.depth, this.depth];
  }
  stop() { this.playing = false; }
  play() { this.playing = true; }
  gotoAndStop(frame) { this._currentframe = frame; this.stop(); }
  gotoAndPlay(frame) { this._currentframe = frame; this.play(); }
  lineGradientStyle() {}
  lineStyle(width, _color, _alpha, _hint, _scale, cap) {
    this.style = width === undefined ? null : { width: width || .05, cap };
  }
  moveTo(x, y) { this.cursor = [x, y]; }
  lineTo(x, y) {
    const b = [x, y];
    if (this.style) this.strokes.push({ ...this.style, a: this.cursor, b });
    this.fill?.push(b);
    this.cursor = b;
  }
  beginFill() { this.fill = [this.cursor]; }
  endFill() { if (this.fill) this.fills.push(this.fill); this.fill = null; }
  clear() { this.strokes = []; this.fills = []; this.style = null; }
  localToGlobal(point) {
    const a = this._rotation * Math.PI / 180;
    const x = point.x * this._xscale / 100;
    const y = point.y * this._yscale / 100;
    point.x = this._x + Math.cos(a) * x - Math.sin(a) * y;
    point.y = this._y + Math.sin(a) * x + Math.cos(a) * y;
    this.parent?.localToGlobal(point);
  }
  globalToLocal(point) {
    this.parent?.globalToLocal(point);
    const a = -this._rotation * Math.PI / 180;
    const x = point.x - this._x;
    const y = point.y - this._y;
    point.x = (Math.cos(a) * x - Math.sin(a) * y) * 100 / this._xscale;
    point.y = (Math.sin(a) * x + Math.cos(a) * y) * 100 / this._yscale;
  }
  hitTest(x, y, shape) {
    if (this.kind === 'gameTank' && !shape) {
      const corners = [...hull, ...turretShape(this.turret.turretDimensions)].map(([x, y]) => {
        const p = vec(x, y);
        this.localToGlobal(p);
        return p;
      });
      return x >= Math.min(...corners.map(p => p.x)) && x <= Math.max(...corners.map(p => p.x))
        && y >= Math.min(...corners.map(p => p.y)) && y <= Math.max(...corners.map(p => p.y));
    }
    if (this.kind === 'gameTank') return this.base.hitTest(x, y, true) || this.turret.hitTest(x, y, true);
    const p = vec(x, y);
    this.globalToLocal(p);
    const fill = this.kind === 'base' ? [hull]
      : this.kind === 'turret' ? [turretShape(this.turretDimensions)] : this.fills;
    return fill.some(poly => contains(poly, p.x, p.y))
      || this.strokes.some(stroke => strokeHit(stroke, p.x, p.y));
  }
}

// AS1 resolves unqualified timeline names against the current clip, then the root.
// The inner function keeps JavaScript var declarations out of the scope proxy.
function program(code, name, exports = '') {
  const boundFunctions = code.replace(/^function (\w+)(\([^\n]*\))\r?\n\{([\s\S]*?)^\}/gm,
    'const $1 = function$2\n{$3}.bind(this);');
  return new Script(`(function(scope, clip) {
    with(scope) { return function() {
      ${boundFunctions}
      ${exports}
    }.call(this); }
  })`, { filename: name }).runInNewContext();
}

function scopeFor(clip, root) {
  return new Proxy(Object.create(null), {
    has: (_, key) => typeof key === 'string',
    get: (_, key) => {
      if (key === Symbol.unscopables) return undefined;
      const source = key in clip ? clip : root;
      const value = source[key];
      return typeof value === 'function' && value === Clip.prototype[key] ? value.bind(source) : value;
    },
    set: (_, key, value) => Reflect.set(clip, key, value),
  });
}

let cachedPrograms;
function compile() {
  if (cachedPrograms) return cachedPrograms;
  const scripts = Object.fromEntries(sourceFiles.map(name => [name, read(name)]));
  const signatures = Object.fromEntries(Object.entries(scripts).map(([name, content]) =>
    [name, createHash('sha256').update(content).digest('hex')]));
  const main = scripts[mainFile];
  const functions = main.slice(0, main.indexOf('MOVIEWIDTH ='));
  const constants = main.slice(main.indexOf('MOVIEWIDTH ='), main.indexOf('var outgoingLc'));
  const frameHandler = main.slice(main.indexOf('_root.onEnterFrame = function()'));
  const names = [...functions.matchAll(/^function (\w+)\(/gm)].map(match => match[1]);
  // AVM1 returns undefined for missing object members. These reads occur in the
  // original boundary checks before the coordinate bound has been tested.
  const safeArrays = functions.replace(/\bmaze(\[[^\[\]\r\n]+\])(\[[^\[\]\r\n]+\])(?=\[)/g, 'maze$1?.$2?.')
    .replace('owner.equipment.removeMovieClip();', 'owner.equipment?.removeMovieClip();');
  const root = program(
    `${scripts[settingsFile]}\n${safeArrays}\n${constants}\n${frameHandler}`,
    mainFile, `Object.assign(_root, {${names.join(',')}});`,
  );
  const exposes = {
    laser: ['linePoints', 'bounces'],
    deathRay: ['curvePoints', 'rayThickness', 'ballSize'],
    elToro: ['elToroPositionA', 'elToroPositionB', 'hitCount'],
    shield: ['size', 'hitCount', 'layers', 'waveFractions'],
  };
  const clips = Object.fromEntries(Object.entries(files).map(([kind, name]) => {
    let code = scripts[name];
    // Null-member reads, and a read-only trace of every aimer step before the
    // cosmetic dashed-line renderer chooses whether to paint it.
    code = code.replaceAll('linePoints[0].', 'linePoints[0]?.')
      .replaceAll('targetPosition.x', 'targetPosition?.x').replaceAll('targetPosition.y', 'targetPosition?.y')
      .replaceAll('target.alive', 'target?.alive').replaceAll('curvePoints[curvePoints.length - 1].', 'curvePoints[curvePoints.length - 1]?.');
    if (kind === 'aimer') {
      code = code.replace('   j = 0;', '   this.samples = [];\n   this.reflections = [];\n   j = 0;')
        .replace('         x = previousX;', '         this.reflections.push(this.samples.length + 1);\n         x = previousX;')
        .replace('      j++;', '      this.samples.push({x:x,y:y});\n      j++;');
    }
    const fields = exposes[kind] ?? [];
    return [kind, program(code, name,
      fields.map(name => `Object.defineProperty(this, "trace_${name}", {get: () => ${name}});`).join('\n')
        + (kind === 'shield' || kind === 'elToro' || kind === 'fragbomb'
          ? `this.${kind === 'fragbomb' ? 'detonate = detonate' : 'repulseBullet = repulseBullet'};` : '')
        + (kind === 'gameTank' ? 'this.attemptToMove = attemptToMove;' : ''))];
  }));
  return cachedPrograms = { root, clips, signatures };
}

const weaponNames = { deathRay: 'death_ray', remote: 'rc_missile', elToro: 'bullet' };
const flashNames = { death_ray: 'deathRay', rc_missile: 'remote' };
const projectileKinds = {
  fragbomb: ['frag', 7], fragbombfragment: ['fragment', 7], gatlingBullet: ['gatling', 7],
  homingbullet: ['homing', 5], rCMissile: ['rc_missile', 5],
};
const isLive = clip => clip.activeClip && (!clip.parent || isLive(clip.parent));
const magnitude = (clip, steps) => [clip.xSpeed * steps, clip.ySpeed * steps];
function projectileAngle(clip) {
  // These two bullets do not rotate their Flash MovieClips. The adapter's
  // angle for them describes flight direction. Fragments retain their own spin.
  return clip.kind === 'fragbomb' || clip.kind === 'gatlingBullet'
    ? turn(Math.atan2(clip.ySpeed, clip.xSpeed) * 180 / Math.PI + 90)
    : clip._rotation;
}

class Runtime {
  constructor(scenario, fixture) {
    this.scripts = compile();
    this.random = randomSource(0);
    this.depth = 0;
    this.clips = [];
    this.hits = [];
    this.tick = 0;
    this.round = 1;
    this.keys = new Set();
    this.mouse = vec(0, 0);
    this.scores = scenario.spawns.map(() => 0);
    const root = this.root = new Clip(this, null, 'root', '_root', 0);
    Object.assign(root, {
      _root: root, Object, Array, Number, parseInt, isNaN, undefined,
      Math: Object.assign(Object.create(Math), { random: () => this.random.decimal() }),
      random: n => this.random.integer(n), trace: noop,
      Key: { isDown: key => this.keys.has(key) },
      Color: class { setRGB() {} },
      DEBUG: false, TANKS: scenario.spawns.length, soundOn: false, AIName: 'Laika',
      loginInfo: { actualRankedPlayers: [], playerNumToControlNum: [0, 1, 0], p1e: 1, p2e: 1, p3e: 1,
        p1n: 'P1', p2n: 'P2', p3n: 'P3' },
      serverInfoQueue: [], serverInfoRotation: 0, outgoingLc: { send: noop },
      unsentScraps: 0, unsentRoundsCompleted: 0, uploadGameStatistics: noop,
      mazeTitle: {}, mazeCreatedBy: {}, tankFields: [], crateSpawnPoints: [],
      scopeCross: { removeMovieClip: noop }, scopeCircle: { removeMovieClip: noop },
    });
    for (const name of ['GatlingMotorStart', 'GatlingMotor', 'GatlingMotorStop', 'MineActivate',
      'MineDetonate', 'DeathRayFire', 'DeathRayCharge']) root[`sound${name}`] = sound;
    for (let id = 0; id < 3; id++) {
      root[`player${id + 1}ScoreBoard`] = {
        score: {}, username: {}, tankIcon: { gotoAndStop: noop, setTurretColor: noop, setTracksColor: noop },
        add: points => { this.scores[id] += points; },
      };
    }
    this.scripts.root.call(root, scopeFor(root, root));
    root.settingsPlayMyCustomMazes = false;
    root.settingsActiveWeapons = (scenario.specials ?? []).map(w => flashNames[w] ?? w);
    root.firstSetup = false;
    root.WIDTH = scenario.width;
    root.HEIGHT = scenario.height;
    root.SCALE = Math.min(400 / (scenario.height + .125), 692 / (scenario.width + .125));
    const { width, height } = scenario;
    if (scenario.passages) {
      root.maze = Array.from({ length: width }, () => Array.from({ length: height }, () => [1, 1, 1]));
      for (const [[ax, ay], [bx, by]] of scenario.passages) {
        if (ax === bx) root.maze[ax][Math.min(ay, by)][1] = 0;
        else root.maze[Math.max(ax, bx)][ay][2] = 0;
      }
    } else {
      const battleRandom = this.random;
      this.random = randomSource(scenario.seed ?? 0);
      root.maze = root.createMaze(width, height);
      this.random = battleRandom;
    }
    // The outer wall is stroked by drawMaze. Path routines already exclude edges.
    for (let x = 0; x < width; x++) root.maze[x][height - 1][1] = 1;
    for (let y = 0; y < height; y++) root.maze[0][y][2] = 1;
    root.createEmptyMovieClip('game', 0);
    root.drawMaze(root.maze, root.SCALE);
    root.numberOfCrates = 0;
    root.aliveCount = root.TANKS;
    root.endCount = root.NUMBEROFFRAMESBEFOREEND + root.NUMBEROFFRAMESFROZEN;
    const spawns = fixture ? fixture.map(t => [...t.position, t.angle_deg]) : scenario.spawns;
    const seedCell = spawns[0].slice(0, 2).map(v => Math.floor(v / root.SCALE));
    root.reachable = root.calcReachable(root.maze, ...seedCell);
    root.distancesForMaze = this.distances();
    if (fixture) root.crateTimer = 1e9;
    for (const [id, [x, y, angle]] of spawns.entries()) {
      const tank = root.game.attachMovie('gameTank', `tank${id}`, root.game.getNextHighestDepth());
      Object.assign(tank, { _x: x, _y: y, _rotation: angle, playerNumber: id, username: `P${id + 1}`,
        _xscale: .55 * root.SCALE, _yscale: .55 * root.SCALE, baseColor: 0, turretColor: 0,
        scoreboard: root[`player${id + 1}ScoreBoard`], mouseTank: false });
      this.init(tank);
      root.setWeapon(tank, flashNames[fixture?.[id].weapon] ?? fixture?.[id].weapon ?? 'bullet');
      if (scenario.equipment?.[id] === 'el_toro') root.setWeapon(tank, 'elToro');
      if (scenario.equipment?.[id] === 'shield') root.setEquipment(tank, 'shield');
    }
    this.flushInitializers();
    this.wireKeys();
    this.patchRoot();
  }
  clip(parent, kind, name, depth) {
    const clip = new Clip(this, parent, kind, name, depth);
    if (kind === 'gameTank') {
      clip.base = new Clip(this, clip, 'base', 'base', 0);
      clip.turret = new Clip(this, clip, 'turret', 'turret', 1);
    }
    if (kind === 'mine') clip.blinker = { stop: noop };
    if (kind === 'shieldGraphic') clip.impact = noop;
    if (kind === 'rCSignal') clip.signalAge = 0;
    parent[name] = clip;
    this.clips.push(clip);
    return clip;
  }
  init(clip) {
    if (!clip.initialized && this.scripts.clips[clip.kind]) {
      clip.initialized = true;
      this.scripts.clips[clip.kind].call(clip, scopeFor(clip, this.root));
    }
  }
  flushInitializers() {
    for (const clip of this.clips) if (isLive(clip)) this.init(clip);
  }
  patchRoot() {
    const root = this.root;
    const registerHit = root.registerHit;
    root.registerHit = (owner, victim) => {
      this.hits.push([owner.playerNumber, victim.playerNumber]);
      registerHit.call(root, owner, victim);
    };
    const destroyTank = root.destroyTank;
    root.destroyTank = id => destroyTank.call(root, id);
    const squaredDistance = root.squaredDistanceToLine;
    root.squaredDistanceToLine = (a, b, p) => a && b ? squaredDistance(a, b, p) : NaN;
  }
  wireKeys() {
    for (const tank of this.tanks()) {
      const base = tank.playerNumber * 10;
      for (const [offset, name] of ['TURNLEFT', 'FORWARD', 'TURNRIGHT', 'BACKUP', 'FIRE'].entries()) {
        tank[`KEY${name}`] = base + offset;
      }
    }
  }
  tanks() {
    return Array.from({ length: this.root.TANKS }, (_, id) => this.root.game?.[`tank${id}`]).filter(Boolean);
  }
  distances() {
    const root = this.root;
    return root.maze.map((column, x) => column.map((_, y) => root.calcDistances(root.maze, x, y)));
  }
  describeMaze() {
    const root = this.root;
    const deadEnds = root.maze.map(column => column.map(() => null));
    const reachable = root.calcReachable(root.maze, 0, 0);
    // findDeadEnds operates on one component at a time. Repeat for all cells.
    for (let x = 0; x < root.maze.length; x++) {
      for (let y = 0; y < root.maze[x].length; y++) {
        if (deadEnds[x][y] !== null) continue;
        const component = root.calcReachable(root.maze, x, y);
        const penalties = root.findDeadEnds(root.maze, component);
        for (const p of component) deadEnds[p.x][p.y] = penalties[p.x][p.y];
      }
    }
    const cells = root.reachable;
    if (cells.length) root.calcReachable(root.maze, cells[0].x, cells[0].y);
    const map = this.distances();
    // drawMaze can emit a boundary stroke twice, with its endpoints reversed.
    const walls = new Map();
    for (const { a, b } of root.game.mazemc.strokes) {
      const key = [a.join(','), b.join(',')].sort().join(':');
      walls.set(key, [a, b]);
    }
    return {
      dimensions: [root.WIDTH, root.HEIGHT], scale: root.SCALE,
      wall_thickness: 2 * Math.floor(root.SCALE / 16),
      walls: [...walls.values()],
      reachable: reachable.map(coords), dead_ends: deadEnds.flat(),
      distances: map.flat().map(field => field.flatMap(column => Array.from(column, d => d ?? null))),
    };
  }
  step(commands) {
    const root = this.root;
    this.tick++;
    this.hits = [];
    this.keys.clear();
    for (const [id, input] of commands.entries()) {
      for (const [offset, key] of ['left', 'forward', 'right', 'backward', 'fire'].entries()) {
        if (input[key]) this.keys.add(id * 10 + offset);
      }
    }
    const currentGame = root.game;
    for (const clip of this.clips.slice()) {
      if (!isLive(clip)) continue;
      if (clip.kind === 'rCMissile' && commands[clip.owner.playerNumber].remote_aim) {
        const p = vec(...commands[clip.owner.playerNumber].remote_aim);
        root.game.localToGlobal(p);
        this.mouse = p;
        clip.owner.mouseTank = true;
        clip.onEnterFrame?.();
        clip.owner.mouseTank = false;
      } else {
        clip.onEnterFrame?.();
      }
      if (clip.kind === 'rCSignal' && !root.frozen) clip.signalAge++;
      if (clip.kind === 'gameTank' && clip.turret.playing && !root.frozen
        && clip.currentWeapon === 'gatling') clip.turret._currentframe++;
    }
    // AS1 permits writes to absent tank2 and reads after cleanUpBattle.
    // The placeholder has no physics or snapshot representation.
    if (root.game && root.TANKS < 3) root.game.tank2 = { turret: { stop: noop } };
    if (!root.game) {
      root.game = { tank0: {}, tank1: {}, tank2: {} };
      root.onEnterFrame.call(root);
      if (!root.game.mazemc) delete root.game;
    } else {
      root.onEnterFrame.call(root);
    }
    if (root.game && root.game !== currentGame) {
      this.round++;
      this.flushInitializers();
      this.wireKeys();
    }
    this.flushInitializers();
    this.clips = this.clips.filter(isLive);
  }
  frame() {
    const root = this.root;
    const select = kind => this.clips.filter(clip => clip.kind === kind && isLive(clip));
    const owner = clip => clip.owner.playerNumber;
    const trace = (clip, path) => path.map(p => [p.x + clip._x, p.y + clip._y]);
    const tanks = this.tanks().filter(tank => tank instanceof Clip).map(tank => ({
      id: tank.playerNumber, position: pos(tank), angle_deg: tank._rotation, alive: tank.alive,
      score: this.scores[tank.playerNumber], weapon: weaponNames[tank.currentWeapon] ?? tank.currentWeapon,
      live_bullets: tank.bulletsFired + this.clips.filter(clip => clip.owner === tank
        && (projectileKinds[clip.kind] || ['laser', 'deathRay', 'mine'].includes(clip.kind))).length,
      mines_left: tank.currentWeapon === 'mine' ? root.MINENUMBER - tank.minesLayed : 0,
      control_locked: root.lockedControl(tank, tank.currentWeapon),
      probes: ['Front', 'Rear', 'Right', 'Left'].flatMap(side => tank[`hitPoints${side}`].map(a => {
        const p = { ...a };
        tank.localToGlobal(p);
        root.game.globalToLocal(p);
        return coords(p);
      })),
    }));
    const phase = !root.game ? 'reset' : root.frozen ? 'frozen' : root.aliveCount <= 1 ? 'aftermath' : 'playing';
    const countdown = { reset: root.resetCount, frozen: root.endCount, aftermath: root.endCount - 50, playing: 0 }[phase];
    return {
      tick: this.tick, round: this.round, phase, countdown, tanks, hits: this.hits,
      bullets: select('bullet').map(b => ({
        owner: owner(b), position: pos(b), velocity: magnitude(b, 7), ticks_left: b.lifetime,
      })),
      projectiles: this.clips.filter(p => projectileKinds[p.kind]).map(p => ({
        kind: projectileKinds[p.kind][0], owner: owner(p), position: pos(p),
        velocity: magnitude(p, projectileKinds[p.kind][1]), angle_deg: projectileAngle(p),
        opacity: p._alpha / 100, homing_active: Boolean(p.homing),
      })),
      crates: select('crate').map(c => ({
        position: pos(c), angle_deg: c._rotation, size: c._xscale / 5, landed: c.landed,
      })),
      aimers: select('aimer').filter(a => a.samples && a.owner.currentEquipment === 'aimer').map(a => ({
        owner: owner(a), points: [pos(a), ...trace(a, a.samples)],
        reflection: a.reflections[0] ?? null, reflections: a.reflections,
      })),
      lasers: select('laser').map(l => ({ owner: owner(l), points: trace(l, l.trace_linePoints) })),
      remote_signals: select('rCSignal').filter(s => s.targetMC.activeClip && s.owner.alive).map(s => ({
        owner: owner(s), source: pos(s.sourceMC), target: pos(s.targetMC),
        phase: null, diameter: root.REMOTESIGNALSIZE * root.SCALE / 50,
      })),
      death_rays: select('deathRay').map(r => ({
        owner: owner(r), origin: pos(r), warmup_left: Math.max(0, r.warmup),
        active_left: r.warmup > 0 ? 0 : r.lifetime, charge_radius: r.trace_ballSize * root.SCALE / 50,
        thickness: r.trace_rayThickness * root.SCALE / 50,
        points: r.trace_curvePoints.length ? [pos(r), ...trace(r, r.trace_curvePoints)] : [],
      })),
      mines: select('mine').map(m => ({
        owner: owner(m), position: pos(m), angle_deg: m._rotation, settled: m.landed, opacity: m._alpha / 100,
        deadly_delay: m.deadly, armed: m.armed, detonation_left: m.detonating ? m.detonateCounter : null,
        trigger_radius: 6.25 * root.SCALE / 50,
      })),
      equipment: [...select('elToro'), ...select('shield')].map(e => e.kind === 'elToro' ? {
        owner: owner(e), kind: 'el_toro', phase: e.charging ? 'charging' : e.running ? 'running' : 'ready',
        countdown: e.charging ? e.chargeCounter : e.running ? e.runCounter : 0,
        horns: [e.trace_elToroPositionA, e.trace_elToroPositionB].filter(Boolean).map(coords),
        radius: root.ELTOROSIZE * root.SCALE / 50, impacts_left: 5 - e.trace_hitCount,
      } : {
        // The clip only receives its position on the first onEnterFrame.
        owner: owner(e), kind: 'shield', center: pos(this.tick === 0 ? e.owner : e),
        radius: e.trace_size * root.SCALE / 100,
        impacts_left: 2 - e.trace_hitCount, wave_phase: null,
        impacts: e.trace_layers.slice(0, e.trace_hitCount).map(layer => ({ offset: coords(layer), age: null })),
      }),
      toro_trails: this.clips.filter(t => t.name.startsWith('elToroTrail-')).map(t => ({
        owner: this.tanks().find(tank => tank.currentWeapon === 'elToro')?.playerNumber ?? 0,
        corners: t.fills[0]?.slice(0, 4) ?? [], age: (80 - t._alpha) / 20,
      })),
    };
  }
}

export function runReference(scenario, fixture) {
  const runtime = new Runtime(scenario, fixture);
  const mazes = [{ round: runtime.round, maze: runtime.describeMaze() }];
  const frames = [runtime.frame()];
  for (const commands of scenario.inputs ?? []) {
    try {
      runtime.step(commands);
    } catch (error) {
      throw new Error(`AS1 frame ${runtime.tick}: ${error.message}`, { cause: error });
    }
    if (runtime.round !== mazes.at(-1).round) mazes.push({ round: runtime.round, maze: runtime.describeMaze() });
    frames.push(runtime.frame());
  }
  return { mazes, frames, source_sha256: runtime.scripts.signatures };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const scenario = JSON.parse(readFileSync(process.argv[2] ?? 0, 'utf8'));
    if (scenario.prelude?.length) throw Error('provide an aligned fixture via runReference for pickup preludes');
    process.stdout.write(`${JSON.stringify(runReference(scenario))}\n`);
  } catch (error) {
    process.stderr.write(`${basename(process.argv[1])}: ${error.stack}\n${error.cause?.stack ?? ''}\n`);
    process.exitCode = 1;
  }
}
