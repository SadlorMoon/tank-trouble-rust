// Pure 4399 v4.0 Visual Effects Engine (60/90/120Hz smooth particles & authentic 4399 shaders)
// Strictly aligned with Desktop crates/tank_debug_app/src/render/vfx.rs.

import { getTeamColors, normalizeProjectileKey } from './sprites4399.js';

function pt(p) {
  if (!p) return null;
  if (Array.isArray(p)) return { x: Number(p[0]) || 0, y: Number(p[1]) || 0 };
  if (typeof p === 'object') return { x: Number(p.x) || 0, y: Number(p.y) || 0 };
  return null;
}

function clamp(v, lo, hi) {
  return v < lo ? lo : v > hi ? hi : v;
}

function parseHexRgb(hex) {
  const clean = String(hex || '#FFFFFF').replace('#', '');
  const norm = clean.length === 3 ? clean.split('').map((c) => c + c).join('') : clean;
  const n = parseInt(norm, 16) || 0;
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function hexToRgba(hex, alpha01) {
  const a = clamp(alpha01, 0, 1);
  const [r, g, b] = parseHexRgb(hex);
  return `rgba(${r},${g},${b},${a.toFixed(3)})`;
}

function rgbIntToHex(rgb) {
  const v = (rgb >>> 0) & 0xffffff;
  return '#' + v.toString(16).padStart(6, '0');
}

function localPt(cx, cy, angleDeg, scale, lx, ly) {
  const rad = (angleDeg * Math.PI) / 180;
  const s = Math.sin(rad);
  const c = Math.cos(rad);
  return {
    x: cx + scale * (c * lx - s * ly),
    y: cy + scale * (s * lx + c * ly),
  };
}

// Deterministic fast PRNG for per-tick laser aimer flicker, shield hex jitter & death-ray lightning
function hashRng(seed) {
  let s = (seed >>> 0) || 0x43991337;
  return () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function segmentIntersect(a1, a2, b1, b2) {
  const rx = a2.x - a1.x;
  const ry = a2.y - a1.y;
  const sx = b2.x - b1.x;
  const sy = b2.y - b1.y;
  const denom = rx * sy - ry * sx;
  if (Math.abs(denom) <= 1e-7) return null;
  const qpx = b1.x - a1.x;
  const qpy = b1.y - a1.y;
  const t = (qpx * sy - qpy * sx) / denom;
  const u = (qpx * ry - qpy * rx) / denom;
  if (t >= 0 && t <= 1 && u >= 0 && u <= 1) {
    return { x: a1.x + rx * t, y: a1.y + ry * t };
  }
  return null;
}

// Authentic Desktop CloudStyle constants (crates/tank_debug_app/src/render/vfx.rs L46-L138)
const DUST_HEX = '#AAAAAA';
const GRAY_STEP = 0x111111;

const TANK_SMOKE_CLOUDS = 10;
const TANK_FRAGMENTS = 8;
const FRAG_SMOKE_CLOUDS = 10;
const BULLET_POOF_CLOUDS = 20;
const GATLING_POOF_CLOUDS = 10;
const MISSILE_IMPACT_CLOUDS = 20;
const CRATE_DUST_CLOUDS = 20;
const CRATE_PUFF_CLOUDS = 10;
const MISSILE_LAUNCH_CLOUDS = 15; // 3 * MISSILE_SMOKE_CLOUDS

const STYLE_EXPLOSION = {
  diameter: 16.0,
  growth: 0.032,
  damping: 0.93,
  fadeBase: 3.0,
  fadeRand: 2.0,
  ground: false,
  soft: false,
  wallDamp: false,
};

const STYLE_FRAG_SMOKE = {
  diameter: 15.0,
  growth: 0.03,
  damping: 0.93,
  fadeBase: 3.0,
  fadeRand: 2.0,
  ground: false,
  soft: false,
  wallDamp: false,
};

const STYLE_POOF_SMOKE = {
  diameter: 5.0,
  growth: 0.02,
  damping: 0.93,
  fadeBase: 15.0,
  fadeRand: 2.0,
  ground: false,
  soft: false,
  wallDamp: true,
};

const STYLE_GATLING_POOF = {
  diameter: 2.2,
  growth: 0.02,
  damping: 0.93,
  fadeBase: 15.0,
  fadeRand: 2.0,
  ground: false,
  soft: false,
  wallDamp: true,
};

const STYLE_LANDING = {
  diameter: 10.0,
  growth: 0.02,
  damping: 0.85,
  fadeBase: 4.0,
  fadeRand: 2.0,
  ground: true,
  soft: false,
  wallDamp: false,
};

const STYLE_PUFF = {
  diameter: 15.0,
  growth: 0.02,
  damping: 0.85,
  fadeBase: 8.0,
  fadeRand: 5.0,
  ground: true,
  soft: false,
  wallDamp: false,
};

const STYLE_DEBRIS_SMOKE = {
  diameter: 3.5,
  growth: 0.032,
  damping: 0.90,
  fadeBase: 3.4,
  fadeRand: 1.4,
  ground: false,
  soft: false,
  wallDamp: false,
};

const STYLE_EXHAUST = {
  diameter: 5.2,
  growth: 0.036,
  damping: 0.96,
  fadeBase: 2.1,
  fadeRand: 2.5,
  ground: false,
  soft: false,
  wallDamp: false,
};

const STYLE_MUZZLE_SMOKE = {
  diameter: 5.2,
  growth: 0.036,
  damping: 0.96,
  fadeBase: 9.0,
  fadeRand: 4.0,
  ground: false,
  soft: false,
  wallDamp: false,
};

const STYLE_MISSILE_LAUNCH = {
  diameter: 8.0,
  growth: 0.02,
  damping: 0.90,
  fadeBase: 4.0,
  fadeRand: 3.0,
  ground: false,
  soft: false,
  wallDamp: false,
};

const STYLE_SNORT = {
  diameter: 6.0,
  growth: 0.065,
  damping: 0.85,
  fadeBase: 10.0,
  fadeRand: 10.0,
  ground: true,
  soft: true,
  wallDamp: false,
};

const STYLE_TORO_EXHAUST = {
  diameter: 7.0,
  growth: 0.065,
  damping: 0.83,
  fadeBase: 8.2,
  fadeRand: 1.4,
  ground: true,
  soft: true,
  wallDamp: false,
};

const MAX_CLOUDS = 320;
const MAX_DEBRIS = 96;
const MAX_SPARKS = 220;
const CLOUD_SPRITE_SIZE = 64;
const CLOUD_SPRITE_RADIUS = 30;
const SHIELD_WAVE_OUTER_RATIO = 0.62;

function randCharcoalHex() {
  const step = Math.floor(Math.random() * 4);
  return rgbIntToHex(step * GRAY_STEP); // #000000, #111111, #222222, #333333
}

function randLaunchSmokeHex() {
  const step = 6 + Math.floor(Math.random() * 4);
  return rgbIntToHex(step * GRAY_STEP); // #666666 .. #999999
}

export class Vfx4399 {
  constructor() {
    this.clouds = [];
    this.debris = [];
    this.flashes = [];
    this.sparks = [];
    this.shake = 0;
    this.shakeOffset = { x: 0, y: 0 };
    this.lastEventSeq = -1;
    this.lastTick = -1;
    this.lastRound = -1;
    this.prevAlive = new Map();
    this.prevBullets = [];
    this.prevProjectiles = [];
    this.prevCrates = [];
    this.prevMines = [];
    this.timeSec = 0;
    this.cloudSpriteCache = new Map(); // `${soft?1:0}|${hex}` -> offscreen canvas
  }

  reset() {
    this.clouds.length = 0;
    this.debris.length = 0;
    this.flashes.length = 0;
    this.sparks.length = 0;
    this.shake = 0;
    this.shakeOffset = { x: 0, y: 0 };
    this.lastEventSeq = -1;
    this.lastTick = -1;
    this.lastRound = -1;
    this.prevAlive.clear();
    this.prevBullets = [];
    this.prevProjectiles = [];
    this.prevCrates = [];
    this.prevMines = [];
  }

  _hitWall(snap, x, y) {
    const walls = snap?.walls;
    if (!Array.isArray(walls) || walls.length === 0) return false;
    const scale = Number(snap.scale) || 50;
    const half = (Number(snap.wall_thickness) > 0 ? Number(snap.wall_thickness) : scale / 8.0) * 0.5;
    for (let i = 0; i < walls.length; i++) {
      const w = walls[i];
      const x0 = w[0] <= w[2] ? w[0] : w[2];
      const x1 = w[0] <= w[2] ? w[2] : w[0];
      const y0 = w[1] <= w[3] ? w[1] : w[3];
      const y1 = w[1] <= w[3] ? w[3] : w[1];
      if (x >= x0 - half && x <= x1 + half && y >= y0 - half && y <= y1 + half) {
        return true;
      }
    }
    return false;
  }

  _pushCloud(x, y, vx, vy, unit, colorHex, alpha, style) {
    if (this.clouds.length >= MAX_CLOUDS) return;
    let radius = (style.diameter * unit) * 0.5;
    let growth = radius * style.growth;
    if (style.soft) {
      const size = 0.48 + Math.random() * 0.73;
      radius *= size;
      growth *= size;
    }
    this.clouds.push({
      x,
      y,
      vx,
      vy,
      radius,
      growth,
      damping: style.damping,
      alpha,
      fadeBase: style.fadeBase,
      fadeRand: style.fadeRand,
      color: colorHex,
      ground: style.ground,
      soft: style.soft,
      wallDamp: style.wallDamp,
    });
  }

  _burstClouds(cx, cy, unit, count, style) {
    for (let i = 0; i < count; i++) {
      if (this.clouds.length >= MAX_CLOUDS) break;
      const speed = style.ground ? unit : 2.15 * unit;
      const vx = (Math.random() * 2 - 1) * speed;
      const vy = (Math.random() * 2 - 1) * speed;
      let px;
      let py;
      let colorHex;
      if (style.ground) {
        const dx = (Math.random() * 2 - 1) * unit;
        const dy = (Math.random() * 2 - 1) * unit;
        px = cx + vx * (1.0 + 3.0 * Math.random()) + dx;
        py = cy + vy * (1.0 + 3.0 * Math.random()) + dy;
        colorHex = DUST_HEX;
      } else {
        const s1 = 1 + Math.floor(Math.random() * 6);
        const s2 = 1 + Math.floor(Math.random() * 6);
        px = cx + vx * s1 + unit * (Math.floor(Math.random() * 2) - 1);
        py = cy + vy * s2 + unit * (Math.floor(Math.random() * 2) - 1);
        colorHex = randCharcoalHex();
      }
      const alpha = 48 + Math.floor(Math.random() * 26);
      this._pushCloud(px, py, vx, vy, unit, colorHex, alpha, style);
    }
  }

  _poofSmoke(cx, cy, baseVx, baseVy, unit, count, spreadScale, style) {
    for (let i = 0; i < count; i++) {
      if (this.clouds.length >= MAX_CLOUDS) break;
      const vx = baseVx + spreadScale * (Math.random() * 8.0 - 4.0) * unit;
      const vy = baseVy + spreadScale * (Math.random() * 8.0 - 4.0) * unit;
      const alpha = 10 + Math.floor(Math.random() * 20);
      this._pushCloud(cx, cy, vx, vy, unit, randCharcoalHex(), alpha, style);
    }
  }

  _spawnSparks(cx, cy, owner, unit, count, aiMask, isTeam2v2) {
    const teamColor = getTeamColors(owner, aiMask, isTeam2v2).vecTurret;
    const rot = Math.random();
    for (let i = 0; i < count; i++) {
      if (this.sparks.length >= MAX_SPARKS) break;
      const angle = Math.PI * 2 * (rot + (i + Math.random()) / count);
      const hx = Math.cos(angle);
      const hy = Math.sin(angle);
      const spd = (2.1 + Math.random() * 5.8) * unit;
      const reach = (2.0 + Math.random() * 15.0) * unit;
      const rRand = Math.random();
      this.sparks.push({
        x: cx + hx * reach,
        y: cy + hy * reach,
        vx: hx * spd,
        vy: hy * spd,
        radius: (0.35 + 0.98 * rRand * rRand) * unit,
        color: i % 4 === 0 ? '#222222' : i % 7 === 0 ? '#E7953A' : teamColor,
        age: 0,
        lifetime: 9 + Math.floor(Math.random() * 11),
      });
    }
  }

  _spawnTankDebris(cx, cy, owner, unit, aiMask, isTeam2v2) {
    const colors = getTeamColors(owner, aiMask, isTeam2v2);
    for (let i = 0; i < TANK_FRAGMENTS; i++) {
      if (this.debris.length >= MAX_DEBRIS) break;
      const dir = Math.random() * Math.PI * 2;
      const speed = (1.0 + Math.random() * 3.0) * (unit / 1.5);
      const vx = Math.cos(dir) * speed;
      const vy = Math.sin(dir) * speed;
      const raw = [];
      let avgX = 0;
      let avgY = 0;
      for (let k = 0; k < 4; k++) {
        const rx = Math.floor(Math.random() * 10) - 5;
        const ry = Math.floor(Math.random() * 10) - 5;
        raw.push({ x: rx, y: ry });
        avgX += rx;
        avgY += ry;
      }
      avgX *= 0.25;
      avgY *= 0.25;
      const corners = raw.map((p) => ({ x: p.x - avgX, y: p.y - avgY }));
      const isTrack = Math.random() > 0.4;
      this.debris.push({
        x: cx + vx * (2 + Math.floor(Math.random() * 5)),
        y: cy + vy * (2 + Math.floor(Math.random() * 5)),
        vx,
        vy,
        angle: Math.floor(Math.random() * 360),
        spin: (Math.random() * 2 - 1) * 60,
        corners,
        color: isTrack ? '#333333' : colors.vecTurret,
        alpha: 100,
        age: 0,
        lastSmokeTick: -1,
        active: true,
        unit,
      });
    }
  }

  _spawnMuzzleFlash(cx, cy, angleDeg, unit) {
    this.flashes.push({
      x: cx,
      y: cy,
      radius: 3.8 * unit,
      age: 0,
      lifetime: 2.2,
    });
    const dir = localPt(0, 0, angleDeg, unit, 0, -1.5);
    for (let i = 0; i < 3; i++) {
      const vx = dir.x + (Math.random() * 2 - 1) * unit;
      const vy = dir.y + (Math.random() * 2 - 1) * unit;
      this._pushCloud(cx, cy, vx, vy, unit, '#666666', 25, STYLE_MUZZLE_SMOKE);
    }
  }

  update(dtSec, snap) {
    const dt = Math.min(0.08, Math.max(0, dtSec));
    this.timeSec += dt;
    const dtTicks = dt * 25.0; // Normalized to 25Hz 4399 simulation units

    if (snap && snap.valid) {
      const round = Number(snap.round) || 0;
      const tick = Number(snap.tick) || 0;
      if (this.lastRound !== -1 && (round !== this.lastRound || tick < this.lastTick - 2)) {
        this.reset();
      }
      this.lastRound = round;

      const unit = (Number(snap.scale) || 50) / 50.0;
      const aiMask = Number(snap.ai_mask) || 0;
      const isTeam2v2 = Boolean(snap.team_2v2);

      // Consume discrete explosion events once per event_seq
      const seq = snap.event_seq;
      const isNewSeq = seq === undefined || seq === null ? tick !== this.lastTick : seq !== this.lastEventSeq;
      if (isNewSeq) {
        if (seq !== undefined && seq !== null) this.lastEventSeq = seq;
        if (Array.isArray(snap.explosions)) {
          for (const ex of snap.explosions) {
            this._spawnExplosion(ex, unit, aiMask, isTeam2v2);
          }
        }
      }

      // Detect per-tick transitions (crate landing/pickup, bullet/gatling poofs, missile launch, exhaust)
      if (tick !== this.lastTick) {
        const elapsed = this.lastTick >= 0 ? Math.max(1, tick - this.lastTick) : 0;
        this.lastTick = tick;
        this._emitTickTrails(snap, unit, aiMask, isTeam2v2, elapsed);
      }
    }

    // Advance particles continuously at render refresh rate (60/90/120Hz smooth!)
    const damp93 = Math.pow(0.93, dtTicks);
    const damp97 = Math.pow(0.97, dtTicks);
    const damp89 = Math.pow(0.89, dtTicks);

    for (let i = this.clouds.length - 1; i >= 0; i--) {
      const c = this.clouds[i];
      const damp = c.damping === 0.93 ? damp93 : Math.pow(c.damping, dtTicks);
      c.radius += c.growth * dtTicks;
      const fadeStep = c.fadeBase - Math.random() * c.fadeRand;
      c.alpha -= fadeStep * dtTicks;
      c.x += c.vx * dtTicks;
      c.y += c.vy * dtTicks;
      c.vx *= damp;
      c.vy *= damp;
      if (c.wallDamp && snap && this._hitWall(snap, c.x, c.y)) {
        const wd = Math.pow(0.25, dtTicks);
        c.vx *= wd;
        c.vy *= wd;
      }
      if (c.alpha <= 0) {
        this.clouds.splice(i, 1);
      }
    }

    for (let i = this.debris.length - 1; i >= 0; i--) {
      const d = this.debris[i];
      const prevAgeTick = Math.floor(d.age);
      d.age += dtTicks;
      const curAgeTick = Math.floor(d.age);

      if (d.active) {
        // Emit charcoal smoke trail 2 out of every 3 logic ticks (matching Desktop vfx.rs L870)
        if (curAgeTick > prevAgeTick && curAgeTick !== d.lastSmokeTick && (curAgeTick % 3) !== 0) {
          d.lastSmokeTick = curAgeTick;
          const svx = (Math.random() * 2 - 1) * 0.5 * d.unit;
          const svy = (Math.random() * 2 - 1) * 0.5 * d.unit;
          this._pushCloud(d.x, d.y, svx, svy, d.unit, randCharcoalHex(), 30, STYLE_DEBRIS_SMOKE);
        }

        const nx = d.x + d.vx * dtTicks;
        const ny = d.y + d.vy * dtTicks;
        const nAngle = d.angle + d.spin * 0.97 * dtTicks;
        let hit = false;
        if (snap && snap.walls && snap.walls.length > 0) {
          for (let k = 0; k < d.corners.length; k++) {
            const cp = localPt(nx, ny, nAngle, d.unit, d.corners[k].x, d.corners[k].y);
            if (this._hitWall(snap, cp.x, cp.y)) {
              hit = true;
              break;
            }
          }
        }
        if (hit) {
          d.active = false;
        } else {
          d.x = nx;
          d.y = ny;
          d.angle = nAngle;
        }
        d.vx *= damp97;
        d.vy *= damp97;
        d.spin *= damp97;
      }

      if (!d.active || d.age >= 100 || Math.hypot(d.vx, d.vy) < 0.6 * d.unit) {
        d.alpha -= 5.0 * dtTicks;
      }
      if (d.alpha <= 0) {
        this.debris.splice(i, 1);
      }
    }

    for (let i = this.sparks.length - 1; i >= 0; i--) {
      const sp = this.sparks[i];
      sp.age += dtTicks;
      sp.x += sp.vx * dtTicks;
      sp.y += sp.vy * dtTicks;
      sp.vx *= damp89;
      sp.vy *= damp89;
      if (sp.age >= sp.lifetime) {
        this.sparks.splice(i, 1);
      }
    }

    for (let i = this.flashes.length - 1; i >= 0; i--) {
      const fl = this.flashes[i];
      fl.age += dtTicks;
      if (fl.age >= fl.lifetime) {
        this.flashes.splice(i, 1);
      }
    }

    if (this.shake > 0) {
      this.shake = Math.max(0, this.shake - 0.5 * dtTicks);
      const amp = this.shake * 0.5;
      this.shakeOffset.x = (Math.random() * 2 - 1) * amp;
      this.shakeOffset.y = (Math.random() * 2 - 1) * amp;
    } else {
      this.shakeOffset.x = 0;
      this.shakeOffset.y = 0;
    }
  }

  _emitTickTrails(snap, unit, aiMask, isTeam2v2 = false, elapsed = 1) {
    const scale = Number(snap.scale) || 50;
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
    const killedPositions = [];

    // 1. Track tank deaths
    for (const t of tanks) {
      const wasAlive = this.prevAlive.get(t.id);
      this.prevAlive.set(t.id, Boolean(t.alive));
      if (wasAlive === true && !t.alive) {
        killedPositions.push({ x: Number(t.x), y: Number(t.y) });
        const hasExplicit =
          Array.isArray(snap.explosions) &&
          snap.explosions.some((e) => e.owner === t.id && String(e.kind).toLowerCase().includes('tank'));
        if (!hasExplicit) {
          this._spawnExplosion({ x: t.x, y: t.y, owner: t.id, kind: 'tank' }, unit, aiMask, isTeam2v2);
        }
      }
    }
    const nearKill = (x, y) => killedPositions.some((kp) => Math.hypot(x - kp.x, y - kp.y) <= 28.0 * unit);

    // 2. Crate spawn puff, landing dust (20 ground clouds) & pickup puff (10 ground clouds)
    const curCrates = Array.isArray(snap.crates) ? snap.crates : [];
    if (elapsed > 0) {
      for (const c of curCrates) {
        const old = this.prevCrates.find(
          (o) => Math.hypot(o.x - c.x, o.y - c.y) < 2.0 * unit && Math.abs((o.angle ?? 0) - (c.angle ?? 0)) < 2
        );
        const nowLanded = c.landed !== undefined ? Boolean(c.landed) : Number(c.scale) >= 0.96;
        const wasLanded = old ? (old.landed !== undefined ? Boolean(old.landed) : Number(old.scale) >= 0.96) : false;
        if (!old) {
          this._burstClouds(Number(c.x), Number(c.y), unit, CRATE_PUFF_CLOUDS, STYLE_PUFF);
        }
        if (nowLanded && !wasLanded) {
          this._burstClouds(Number(c.x), Number(c.y), unit, CRATE_DUST_CLOUDS, STYLE_LANDING);
        }
      }
      // Vanished crates (picked up) -> pickup puff
      for (const old of this.prevCrates) {
        const stillThere = curCrates.some((c) => Math.hypot(c.x - old.x, c.y - old.y) < 2.0 * unit);
        if (!stillThere) {
          this._burstClouds(Number(old.x), Number(old.y), unit, CRATE_PUFF_CLOUDS, STYLE_PUFF);
        }
      }
    }
    this.prevCrates = curCrates.map((c) => ({
      x: Number(c.x),
      y: Number(c.y),
      angle: Number(c.angle ?? c.angle_deg ?? 0),
      scale: Number(c.scale) || 0,
      landed: c.landed,
    }));

    // 3. Mine landing dust (10 ground clouds)
    const curMines = Array.isArray(snap.mines) ? snap.mines : [];
    if (elapsed > 0) {
      for (const m of curMines) {
        if (!m.settled) continue;
        const wasSettled = this.prevMines.some(
          (o) => o.owner === m.owner && Math.hypot(o.x - m.x, o.y - m.y) <= 4.0 * unit && o.settled
        );
        if (!wasSettled) {
          this._burstClouds(Number(m.x), Number(m.y), unit, CRATE_DUST_CLOUDS / 2, STYLE_LANDING);
        }
      }
    }
    this.prevMines = curMines.map((m) => ({
      owner: m.owner,
      x: Number(m.x),
      y: Number(m.y),
      settled: Boolean(m.settled),
    }));

    // 4. Bullet expiry poofs (20 crisp clouds)
    const curBullets = Array.isArray(snap.bullets) ? snap.bullets : [];
    if (elapsed > 0 && this.prevBullets.length > 0) {
      const used = new Array(curBullets.length).fill(false);
      for (const old of this.prevBullets) {
        const speed = Math.hypot(old.vx, old.vy) || 3.4 * unit;
        const reach = speed * elapsed + 5.0 * unit;
        let idx = -1;
        let bestD = Infinity;
        for (let i = 0; i < curBullets.length; i++) {
          if (used[i] || curBullets[i].owner !== old.owner) continue;
          const d = Math.hypot(Number(curBullets[i].x) - old.x, Number(curBullets[i].y) - old.y);
          if (d <= reach && d < bestD) {
            bestD = d;
            idx = i;
          }
        }
        if (idx >= 0) {
          used[idx] = true;
        } else if (!nearKill(old.x, old.y)) {
          this._poofSmoke(old.x, old.y, old.vx, old.vy, unit, BULLET_POOF_CLOUDS, 0.5, STYLE_POOF_SMOKE);
        }
      }
    }
    this.prevBullets = curBullets.map((b) => {
      const x = Number(b.x);
      const y = Number(b.y);
      const px = b.px !== undefined ? Number(b.px) : x;
      const py = b.py !== undefined ? Number(b.py) : y;
      return {
        owner: b.owner,
        x,
        y,
        vx: b.vx !== undefined ? Number(b.vx) : x - px,
        vy: b.vy !== undefined ? Number(b.vy) : y - py,
      };
    });

    // 5. Special projectiles: missile launch smoke (15 clouds), exhaust trail, gatling poofs (10 clouds)
    const curProjs = Array.isArray(snap.projectiles) ? snap.projectiles : [];
    if (elapsed > 0) {
      // Newly launched missiles -> 15 rear-jet launch clouds
      for (const p of curProjs) {
        const kind = normalizeProjectileKey(p.kind);
        if (kind !== 'homing' && kind !== 'remote') continue;
        const existed = this.prevProjectiles.some((o) => o.owner === p.owner && o.kind === kind);
        if (!existed) {
          const ownerTank = tanks.find((t) => t.id === p.owner && t.alive);
          if (ownerTank) {
            const launchOrigin = localPt(Number(ownerTank.x), Number(ownerTank.y), Number(ownerTank.angle), scale, 0, -2.0 / 16.0);
            const back = localPt(0, 0, Number(ownerTank.angle), scale, 0, 0.1);
            for (let i = 0; i < MISSILE_LAUNCH_CLOUDS; i++) {
              const k = Math.random();
              const vx = (Math.random() * 2 - 1) * unit + back.x * k;
              const vy = (Math.random() * 2 - 1) * unit + back.y * k;
              this._pushCloud(launchOrigin.x, launchOrigin.y, vx, vy, unit, randLaunchSmokeHex(), 40, STYLE_MISSILE_LAUNCH);
            }
            const muzzle = localPt(Number(ownerTank.x), Number(ownerTank.y), Number(ownerTank.angle), scale, 0, -4.5 / 16.0);
            this._spawnMuzzleFlash(muzzle.x, muzzle.y, Number(ownerTank.angle), unit);
          }
        }
      }

      // Expired gatling rounds -> 10 crisp gatling poof clouds
      const curGatling = curProjs.filter((p) => normalizeProjectileKey(p.kind) === 'gatling');
      const usedG = new Array(curGatling.length).fill(false);
      for (const old of this.prevProjectiles) {
        if (old.kind !== 'gatling') continue;
        const speed = Math.hypot(old.vx, old.vy) || 4.8 * unit;
        const reach = speed * elapsed + 5.0 * unit;
        let idx = -1;
        for (let i = 0; i < curGatling.length; i++) {
          if (usedG[i] || curGatling[i].owner !== old.owner) continue;
          if (Math.hypot(Number(curGatling[i].x) - old.x, Number(curGatling[i].y) - old.y) <= reach) {
            idx = i;
            break;
          }
        }
        if (idx >= 0) {
          usedG[idx] = true;
        } else if (!nearKill(old.x, old.y)) {
          this._poofSmoke(old.x, old.y, old.vx, old.vy, unit, GATLING_POOF_CLOUDS, 0.25, STYLE_GATLING_POOF);
        }
      }
    }

    // Continuous missile exhaust smoke
    for (const proj of curProjs) {
      const kind = normalizeProjectileKey(proj.kind);
      if (kind !== 'homing' && kind !== 'remote') continue;
      if (this.clouds.length >= MAX_CLOUDS) break;
      const rad = ((Number(proj.angle) || 0) * Math.PI) / 180;
      const bx = Number(proj.x) - Math.sin(rad) * 4.5 * unit;
      const by = Number(proj.y) + Math.cos(rad) * 4.5 * unit;
      let colorHex = '#888888';
      if (kind === 'homing' && proj.locked && proj.target !== null && proj.target !== undefined) {
        colorHex = getTeamColors(proj.target, aiMask, isTeam2v2).vecTurret;
      }
      this._pushCloud(
        bx + (Math.random() - 0.5) * 1.4 * unit,
        by + (Math.random() - 0.5) * 1.4 * unit,
        (Math.random() - 0.5) * 0.5 * unit,
        (Math.random() - 0.5) * 0.5 * unit,
        unit,
        colorHex,
        62,
        STYLE_EXHAUST
      );
    }

    this.prevProjectiles = curProjs.map((p) => {
      const x = Number(p.x);
      const y = Number(p.y);
      const px = p.px !== undefined ? Number(p.px) : x;
      const py = p.py !== undefined ? Number(p.py) : y;
      return {
        kind: normalizeProjectileKey(p.kind),
        owner: p.owner,
        x,
        y,
        vx: p.vx !== undefined ? Number(p.vx) : x - px,
        vy: p.vy !== undefined ? Number(p.vy) : y - py,
      };
    });

    // 6. El Toro snort / charge exhaust (soft clouds!)
    if (Array.isArray(snap.equipment)) {
      for (const eq of snap.equipment) {
        const k = String(eq.kind || eq.type || '').toLowerCase();
        if (k !== 'el_toro' && k !== 'eltoro') continue;
        const ownerTank = tanks.find((t) => t.id === eq.owner && t.alive);
        if (!ownerTank) continue;
        const phaseStr = String(eq.phase || '').toLowerCase();
        if (phaseStr.includes('charg') && (Number(snap.tick) || 0) % 5 === 0) {
          for (const side of [-1, 1]) {
            const p0 = localPt(Number(ownerTank.x), Number(ownerTank.y), Number(ownerTank.angle), unit, side * 3.5, -10);
            const v = localPt(0, 0, Number(ownerTank.angle), unit, side * 1.8, -0.8);
            this._pushCloud(p0.x, p0.y, v.x, v.y, unit, '#EEEEEE', 65, STYLE_SNORT);
          }
        } else if (phaseStr.includes('rush') || phaseStr.includes('dash') || phaseStr.includes('active')) {
          const back = localPt(Number(ownerTank.x), Number(ownerTank.y), Number(ownerTank.angle), unit, 0, 10);
          this._pushCloud(back.x, back.y, (Math.random() - 0.5) * unit, (Math.random() - 0.5) * unit, unit, '#DDDDDD', 58, STYLE_TORO_EXHAUST);
        }
      }
    }
  }

  _spawnExplosion(ex, unit, aiMask, isTeam2v2 = false) {
    const x = Number(ex.x) || 0;
    const y = Number(ex.y) || 0;
    const owner = Number(ex.owner) || 0;
    const kind = String(ex.kind || 'tank').toLowerCase();

    if (kind.includes('gatling')) {
      this._poofSmoke(x, y, 0, 0, unit, GATLING_POOF_CLOUDS, 0.25, STYLE_GATLING_POOF);
      return;
    }

    if (kind.includes('poof') || kind.includes('bullet')) {
      this._poofSmoke(x, y, 0, 0, unit, BULLET_POOF_CLOUDS, 0.5, STYLE_POOF_SMOKE);
      return;
    }

    if (kind.includes('crate_land') || kind.includes('landing')) {
      this._burstClouds(x, y, unit, CRATE_DUST_CLOUDS, STYLE_LANDING);
      return;
    }

    if (kind.includes('crate')) {
      this._burstClouds(x, y, unit, CRATE_PUFF_CLOUDS, STYLE_PUFF);
      return;
    }

    const isTank = kind.includes('tank');
    const isFragOrMine = kind.includes('frag') || kind.includes('mine');
    const isMissile = kind.includes('missile') || kind.includes('homing') || kind.includes('remote');

    if (isTank) {
      this._burstClouds(x, y, unit, TANK_SMOKE_CLOUDS, STYLE_EXPLOSION);
      this._spawnTankDebris(x, y, owner, unit, aiMask, isTeam2v2);
      this._spawnSparks(x, y, owner, unit, 18, aiMask, isTeam2v2);
      this.flashes.push({ x, y, radius: 11.5 * unit, age: 0, lifetime: 4.5 });
      this.shake = Math.min(8.0, this.shake + 7.0);
    } else if (isFragOrMine) {
      this._burstClouds(x, y, unit, FRAG_SMOKE_CLOUDS, STYLE_FRAG_SMOKE);
      this._spawnSparks(x, y, owner, unit, 32, aiMask, isTeam2v2);
      this.flashes.push({ x, y, radius: 6.2 * unit, age: 0, lifetime: 3.5 });
      this.shake = Math.min(8.0, this.shake + 6.0);
    } else if (isMissile) {
      this._burstClouds(x, y, unit, MISSILE_IMPACT_CLOUDS, STYLE_FRAG_SMOKE);
      this._spawnSparks(x, y, owner, unit, 16, aiMask, isTeam2v2);
      this.flashes.push({ x, y, radius: 5.5 * unit, age: 0, lifetime: 3.2 });
      this.shake = Math.min(8.0, this.shake + 5.0);
    } else {
      this._burstClouds(x, y, unit, FRAG_SMOKE_CLOUDS, STYLE_FRAG_SMOKE);
      this._spawnSparks(x, y, owner, unit, 12, aiMask, isTeam2v2);
      this.flashes.push({ x, y, radius: 5.2 * unit, age: 0, lifetime: 3.0 });
      this.shake = Math.min(8.0, this.shake + 3.0);
    }
  }

  getShakePixels(viewScale) {
    return {
      x: Math.round(this.shakeOffset.x * viewScale),
      y: Math.round(this.shakeOffset.y * viewScale),
    };
  }

  drawGroundClouds(ctx, ox, oy, viewScale) {
    this._drawClouds(ctx, ox, oy, viewScale, true);
  }

  drawAirParticles(ctx, ox, oy, viewScale) {
    this._drawClouds(ctx, ox, oy, viewScale, false);

    // Sparks
    for (const sp of this.sparks) {
      const life = Math.max(0, 1 - sp.age / sp.lifetime);
      const r = sp.radius * (0.45 + life * 0.55) * viewScale;
      const sx = ox + sp.x * viewScale;
      const sy = oy + sp.y * viewScale;
      ctx.save();
      ctx.globalAlpha = life * 0.88;
      ctx.fillStyle = sp.color;
      ctx.beginPath();
      ctx.arc(sx, sy, Math.max(0.9, r), 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    }

    // Authentic 4-corner spinning tank debris shards
    for (const d of this.debris) {
      const alpha = clamp(d.alpha / 100, 0, 1);
      if (alpha <= 0.01) continue;
      const sx = ox + d.x * viewScale;
      const sy = oy + d.y * viewScale;
      ctx.save();
      ctx.globalAlpha = alpha;
      ctx.translate(sx, sy);
      ctx.rotate((d.angle * Math.PI) / 180);
      const s = d.unit * viewScale;
      ctx.beginPath();
      for (let i = 0; i < d.corners.length; i++) {
        const c = d.corners[i];
        if (i === 0) ctx.moveTo(c.x * s, c.y * s);
        else ctx.lineTo(c.x * s, c.y * s);
      }
      ctx.closePath();
      ctx.fillStyle = d.color;
      ctx.fill();
      ctx.strokeStyle = '#111111';
      ctx.lineWidth = Math.max(0.8, 0.85 * s);
      ctx.stroke();
      ctx.restore();
    }
  }

  /**
   * Baked Flash-style cloud sprite cache matching Desktop bake_cloud_sprite_radius():
   *   Non-soft (crisp Flash): (0.0: 1.0, 0.68: 0.875, 0.92: 0.60, 1.0: 0.0)
   *   Soft (SNORT/TORO):      (0.0: 1.0, 0.26: 0.75,  0.71: 0.165, 1.0: 0.0)
   */
  _getCloudSprite(soft, colorHex) {
    const key = `${soft ? '1' : '0'}|${colorHex}`;
    let canvas = this.cloudSpriteCache.get(key);
    if (canvas) return canvas;

    if (this.cloudSpriteCache.size > 96) {
      this.cloudSpriteCache.clear();
    }
    canvas = document.createElement('canvas');
    canvas.width = CLOUD_SPRITE_SIZE;
    canvas.height = CLOUD_SPRITE_SIZE;
    const cctx = canvas.getContext('2d');
    const c = CLOUD_SPRITE_SIZE * 0.5;
    const [r, g, b] = parseHexRgb(colorHex);
    const grad = cctx.createRadialGradient(c, c, 0, c, c, CLOUD_SPRITE_RADIUS);
    if (soft) {
      grad.addColorStop(0.0, `rgba(${r},${g},${b},1)`);
      grad.addColorStop(0.26, `rgba(${r},${g},${b},0.75)`);
      grad.addColorStop(0.71, `rgba(${r},${g},${b},0.165)`);
      grad.addColorStop(1.0, `rgba(${r},${g},${b},0)`);
    } else {
      grad.addColorStop(0.0, `rgba(${r},${g},${b},1)`);
      grad.addColorStop(0.68, `rgba(${r},${g},${b},0.875)`);
      grad.addColorStop(0.92, `rgba(${r},${g},${b},0.6)`);
      grad.addColorStop(1.0, `rgba(${r},${g},${b},0)`);
    }
    cctx.fillStyle = grad;
    cctx.beginPath();
    cctx.arc(c, c, CLOUD_SPRITE_RADIUS, 0, Math.PI * 2);
    cctx.fill();

    this.cloudSpriteCache.set(key, canvas);
    return canvas;
  }

  _drawClouds(ctx, ox, oy, viewScale, groundOnly) {
    ctx.save();
    for (const c of this.clouds) {
      if (c.ground !== groundOnly) continue;
      const alpha = clamp(c.alpha / 100, 0, 1);
      if (alpha <= 0.01 || c.radius <= 0) continue;
      const sx = ox + c.x * viewScale;
      const sy = oy + c.y * viewScale;
      const sr = c.radius * viewScale;
      if (sr < 0.7) continue;

      const spr = this._getCloudSprite(c.soft, c.color);
      const drawR = sr * (CLOUD_SPRITE_SIZE * 0.5 / CLOUD_SPRITE_RADIUS);
      ctx.globalAlpha = alpha;
      ctx.drawImage(spr, sx - drawR, sy - drawR, drawR * 2, drawR * 2);
    }
    ctx.restore();
  }

  drawBlastFlashes(ctx, ox, oy, viewScale) {
    for (const fl of this.flashes) {
      const progress = Math.min(1, fl.age / fl.lifetime);
      const alpha = 1 - progress;
      if (alpha <= 0.01) continue;
      const sx = ox + fl.x * viewScale;
      const sy = oy + fl.y * viewScale;
      const sr = fl.radius * (1 + progress) * viewScale;
      ctx.save();
      const grad = ctx.createRadialGradient(sx, sy, 0, sx, sy, sr);
      grad.addColorStop(0, `rgba(255,255,255,${alpha.toFixed(3)})`);
      grad.addColorStop(0.24, `rgba(255,237,204,${alpha.toFixed(3)})`);
      grad.addColorStop(0.48, `rgba(255,189,121,${(alpha * 0.55).toFixed(3)})`);
      grad.addColorStop(0.75, `rgba(238,101,64,${(alpha * 0.22).toFixed(3)})`);
      grad.addColorStop(1, 'rgba(238,101,64,0)');
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(sx, sy, sr, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    }
  }

  /**
   * Dotted laser aimer flicker matching desktop render/vfx.rs aimers().
   */
  drawAimers(ctx, snap, ox, oy, viewScale) {
    if (!Array.isArray(snap.aimers) || snap.aimers.length === 0) return;
    const unit = (Number(snap.scale) || 50) / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);
    const tick = Number(snap.tick) || 0;

    for (const aim of snap.aimers) {
      const pts = Array.isArray(aim.points) ? aim.points.map(pt).filter(Boolean) : [];
      if (pts.length < 2) continue;
      const owner = Number(aim.owner) || 0;
      const color = getTeamColors(owner, aiMask, isTeam2v2).vecTurret;
      const rand = hashRng((tick * 2654435761) ^ (owner * 1013904223));

      const stride = 2.0 * unit;
      let remaining = 0;
      let lit = false;
      let run = 0;
      let segments = 0;

      ctx.save();
      ctx.lineCap = 'butt';
      ctx.lineJoin = 'round';
      ctx.beginPath();

      for (let i = 0; i < pts.length - 1; i++) {
        const p0 = pts[i];
        const p1 = pts[i + 1];
        const len = Math.hypot(p1.x - p0.x, p1.y - p0.y);
        if (len <= 1e-6) continue;
        let covered = 0;
        while (covered + 1e-6 < len) {
          if (remaining <= 1e-6) {
            if (segments >= 100) break;
            segments++;
            remaining = stride;
            lit = rand() > 0.69 && run < 2;
            run = lit ? run + 1 : 0;
            if (lit) {
              const f = covered / len;
              ctx.moveTo(
                ox + (p0.x + (p1.x - p0.x) * f) * viewScale,
                oy + (p0.y + (p1.y - p0.y) * f) * viewScale
              );
            }
          }
          const step = Math.min(remaining, len - covered);
          covered += step;
          remaining -= step;
          const visible = Math.max(0, Math.min(step, remaining + step - 0.48 * unit));
          if (lit && visible > 1e-6) {
            const f = (covered - step + visible) / len;
            ctx.lineTo(
              ox + (p0.x + (p1.x - p0.x) * f) * viewScale,
              oy + (p0.y + (p1.y - p0.y) * f) * viewScale
            );
          }
        }
        if (segments >= 100) break;
      }

      ctx.strokeStyle = 'rgba(0,0,0,0.36)';
      ctx.lineWidth = Math.max(2.0, 2.7 * unit * viewScale);
      ctx.stroke();

      ctx.strokeStyle = color;
      ctx.lineWidth = Math.max(1.3, 1.75 * unit * viewScale);
      ctx.stroke();
      ctx.restore();
    }
  }

  /**
   * Fired laser beam with shadow & smooth decay.
   */
  drawLasers(ctx, snap, ox, oy, viewScale) {
    if (!Array.isArray(snap.lasers) || snap.lasers.length === 0) return;
    const unit = (Number(snap.scale) || 50) / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);

    for (const beam of snap.lasers) {
      const pts = Array.isArray(beam.points) ? beam.points.map(pt).filter(Boolean) : [];
      if (pts.length < 2) continue;
      const owner = Number(beam.owner) || 0;
      const age = Number(beam.age) || 0;
      const fade = Math.max(0.25, 1 - age * 0.06);
      const color = getTeamColors(owner, aiMask, isTeam2v2).vecTurret;

      ctx.save();
      ctx.globalAlpha = fade;
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';
      ctx.beginPath();
      for (let i = 0; i < pts.length; i++) {
        const sx = ox + pts[i].x * viewScale;
        const sy = oy + pts[i].y * viewScale;
        if (i === 0) ctx.moveTo(sx, sy);
        else ctx.lineTo(sx, sy);
      }

      ctx.strokeStyle = 'rgba(0,0,0,0.32)';
      ctx.lineWidth = Math.max(2.6, 3.3 * unit * viewScale);
      ctx.stroke();

      ctx.strokeStyle = color;
      ctx.lineWidth = Math.max(1.8, 2.2 * unit * viewScale);
      ctx.stroke();

      ctx.strokeStyle = 'rgba(255,255,255,0.45)';
      ctx.lineWidth = Math.max(0.8, 0.85 * unit * viewScale);
      ctx.stroke();
      ctx.restore();
    }
  }

  /**
   * Death Ray charging energy orb + dual-scroll wall-piercing blazing beam + wall lightning arcs.
   */
  drawDeathRays(ctx, snap, ox, oy, viewScale) {
    if (!Array.isArray(snap.death_rays) || snap.death_rays.length === 0) return;
    const unit = (Number(snap.scale) || 50) / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);
    const tick = Number(snap.tick) || 0;
    const walls = Array.isArray(snap.walls) ? snap.walls : [];

    for (const ray of snap.death_rays) {
      const owner = Number(ray.owner) || 0;
      const c = getTeamColors(owner, aiMask, isTeam2v2);
      const rgb = c.energy;
      const originPt = pt(ray.origin) || (Array.isArray(ray.points) && pt(ray.points[0]));
      if (!originPt) continue;
      const sx0 = ox + originPt.x * viewScale;
      const sy0 = oy + originPt.y * viewScale;

      const phaseStr = String(ray.phase || '').toLowerCase();
      const rayTick = Number(ray.tick ?? ray.warmup_left ?? 0);
      const isCharging = phaseStr.includes('charg') || phaseStr.includes('warm') || Number(ray.warmup_left) > 0;
      const isActive =
        phaseStr.includes('activ') ||
        phaseStr.includes('fire') ||
        Number(ray.thickness) > 0 ||
        (Array.isArray(ray.points) && ray.points.length >= 2 && !isCharging);

      if (isCharging || Number(ray.charge_radius) > 0) {
        const pulse = 0.5 + 0.5 * Math.sin(this.timeSec * 36);
        const baseR = (Number(ray.charge_radius) || 4.5 * unit) * viewScale;
        const outer = baseR * (1.45 + 0.45 * pulse);

        ctx.save();
        const grad = ctx.createRadialGradient(sx0, sy0, 0, sx0, sy0, outer);
        grad.addColorStop(0, 'rgba(255,255,255,1)');
        grad.addColorStop(0.38, 'rgba(255,255,255,0.95)');
        grad.addColorStop(0.62, hexToRgba(rgb, 0.9));
        grad.addColorStop(0.84, hexToRgba(rgb, 0.45));
        grad.addColorStop(1, hexToRgba(rgb, 0));
        ctx.fillStyle = grad;
        ctx.beginPath();
        ctx.arc(sx0, sy0, outer, 0, Math.PI * 2);
        ctx.fill();

        const rand = hashRng((tick * 977) ^ (owner * 31337) ^ 0xc4a8);
        const spokes = 5;
        ctx.lineCap = 'round';
        ctx.lineJoin = 'round';
        for (let k = 0; k < spokes; k++) {
          const a = rand() * Math.PI * 2;
          const reach = outer * (1.2 + 0.75 * rand());
          const midA = a + (rand() - 0.5) * 0.55;
          const midR = reach * 0.55;
          ctx.beginPath();
          ctx.moveTo(sx0 + Math.cos(a) * reach, sy0 + Math.sin(a) * reach);
          ctx.lineTo(sx0 + Math.cos(midA) * midR, sy0 + Math.sin(midA) * midR);
          ctx.lineTo(sx0, sy0);
          ctx.strokeStyle = hexToRgba(rgb, 0.72);
          ctx.lineWidth = Math.max(1.2, 1.35 * unit * viewScale);
          ctx.stroke();
          ctx.strokeStyle = 'rgba(255,255,255,0.9)';
          ctx.lineWidth = Math.max(0.6, 0.65 * unit * viewScale);
          ctx.stroke();
        }
        ctx.restore();
      }

      if (!isActive) continue;

      let pts = Array.isArray(ray.points) ? ray.points.map(pt).filter(Boolean) : [];
      if (pts.length < 2 && ray.end) {
        const ep = pt(ray.end);
        if (ep) pts = [originPt, ep];
      }
      if (pts.length < 2) continue;

      const baseThick = Number(ray.thickness) || 5.2 * unit;
      const width = baseThick * (1 + 0.14 * Math.sin(this.timeSec * 42 + rayTick)) * viewScale;

      ctx.save();
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';
      ctx.beginPath();
      for (let i = 0; i < pts.length; i++) {
        const px = ox + pts[i].x * viewScale;
        const py = oy + pts[i].y * viewScale;
        if (i === 0) ctx.moveTo(px, py);
        else ctx.lineTo(px, py);
      }

      ctx.strokeStyle = hexToRgba(rgb, 0.28);
      ctx.lineWidth = width + 3.0 * unit * viewScale;
      ctx.stroke();

      ctx.strokeStyle = 'rgba(37,35,51,0.85)';
      ctx.lineWidth = width + 0.8 * unit * viewScale;
      ctx.stroke();

      ctx.strokeStyle = hexToRgba(rgb, 0.94);
      ctx.lineWidth = width;
      ctx.stroke();

      ctx.strokeStyle = 'rgba(225,244,255,0.95)';
      ctx.lineWidth = width * 0.56;
      ctx.stroke();

      ctx.strokeStyle = '#FFFFFF';
      ctx.lineWidth = width * 0.28;
      ctx.stroke();

      if (walls.length > 0) {
        const arcRand = hashRng((tick * 1337) ^ (owner * 7919) ^ 0xd3a7);
        for (let i = 0; i < pts.length - 1; i++) {
          const pA = pts[i];
          const pB = pts[i + 1];
          for (let wIdx = 0; wIdx < walls.length; wIdx++) {
            const w = walls[wIdx];
            const hit = segmentIntersect(pA, pB, { x: w[0], y: w[1] }, { x: w[2], y: w[3] });
            if (hit && arcRand() <= 0.55) {
              let cx = ox + hit.x * viewScale;
              let cy = oy + hit.y * viewScale;
              ctx.beginPath();
              ctx.moveTo(cx, cy);
              for (let s = 0; s < 6; s++) {
                cx += (arcRand() * 10 - 5) * unit * viewScale;
                cy += (arcRand() * 10 - 5) * unit * viewScale;
                ctx.lineTo(cx, cy);
              }
              ctx.strokeStyle = hexToRgba(rgb, 0.72);
              ctx.lineWidth = Math.max(1.2, 1.45 * unit * viewScale);
              ctx.stroke();
              ctx.strokeStyle = 'rgba(255,255,255,0.88)';
              ctx.lineWidth = Math.max(0.65, 0.7 * unit * viewScale);
              ctx.stroke();
            }
          }
        }
      }
      ctx.restore();
    }
  }

  /**
   * 100% Authentic 4399 Flash Shield (strictly aligned with Desktop render/vfx.rs shields(),
   * bake_shield_base_radius(), bake_shield_wave_radius(), and draw_shield_hex_grid()):
   *   1. Hit-only jittering hexagonal ripple grid (age < 12)
   *   2. Translucent team-tinted disc (0.0..0.88: 130/255, 0.98: 115/255, 1.0: 0)
   *   3. Expanding white internal energy wave cropped at 0.62 * radius (peak 0.08 + 0.34*phase, alpha 148/255)
   *   4. 3-layer bright directional shockwave arc (#FFF1DE / #FFFFFF / #FFFFFF)
   */
  drawShields(ctx, snap, ox, oy, viewScale, tankPoses) {
    if (!Array.isArray(snap.equipment) || snap.equipment.length === 0) return;
    const unit = (Number(snap.scale) || 50) / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);
    const tick = Number(snap.tick) || 0;

    for (const eq of snap.equipment) {
      const kind = String(eq.kind || eq.type || '').toLowerCase();
      if (kind !== 'shield') continue;
      const radius = Number(eq.radius) || 0;
      if (radius <= 0.5) continue;
      const owner = Number(eq.owner) || 0;
      const pose = tankPoses.get(owner);
      const cx = pose ? pose.x : Number(eq.x ?? eq.center?.[0] ?? 0);
      const cy = pose ? pose.y : Number(eq.y ?? eq.center?.[1] ?? 0);
      const sx = ox + cx * viewScale;
      const sy = oy + cy * viewScale;
      const sr = radius * viewScale;
      if (sr < 1.0) continue;

      const colors = getTeamColors(owner, aiMask, isTeam2v2);
      const tint = colors.turret || colors.vecTurret;
      const impactsLeft = eq.impacts_left !== undefined ? Number(eq.impacts_left) : 2;
      const strength = impactsLeft === 0 ? 0.62 : 1.0;
      const wavePhase = ((Number(eq.wave_phase ?? eq.age) || 0) % 30) / 30.0;

      const rawImpacts = Array.isArray(eq.impacts) ? eq.impacts.filter(Boolean) : [];
      const rawCx = Number(eq.x ?? eq.center?.[0] ?? cx);
      const rawCy = Number(eq.y ?? eq.center?.[1] ?? cy);
      const impacts = rawImpacts.map((imp) => {
        if (Array.isArray(imp)) {
          return {
            dx: Number(imp[0]) - rawCx,
            dy: Number(imp[1]) - rawCy,
            age: Number(imp[2]) || 0,
          };
        }
        return {
          dx: Number(imp.dx ?? imp.offset?.[0] ?? imp.x ?? 1),
          dy: Number(imp.dy ?? imp.offset?.[1] ?? imp.y ?? 0),
          age: Number(imp.age) || 0,
        };
      });
      const activeImpacts = impacts.filter((imp) => (Number(imp.age) || 0) < 12);

      ctx.save();

      // 1. Hit-only jittering hexagonal ripple grid (drawn before translucent disc like Desktop)
      if (activeImpacts.length > 0) {
        this._drawShieldHexGrid(ctx, sx, sy, sr, unit * viewScale, tint, strength, tick, activeImpacts, viewScale);
      }

      // 2. Authentic base disc: (0.0: 130/255, 0.88: 130/255, 0.98: 115/255, 1.0: 0) * strength
      const baseAlphaInner = (130 / 255) * strength;
      const baseAlphaEdge = (115 / 255) * strength;
      const discGrad = ctx.createRadialGradient(sx, sy, 0, sx, sy, sr);
      discGrad.addColorStop(0.0, hexToRgba(tint, baseAlphaInner));
      discGrad.addColorStop(0.88, hexToRgba(tint, baseAlphaInner));
      discGrad.addColorStop(0.98, hexToRgba(tint, baseAlphaEdge));
      discGrad.addColorStop(1.0, hexToRgba(tint, 0));
      ctx.fillStyle = discGrad;
      ctx.beginPath();
      ctx.arc(sx, sy, sr, 0, Math.PI * 2);
      ctx.fill();

      // 3. Authentic expanding white internal energy wave cropped at 0.62 * radius
      const peak = 0.08 + 0.34 * wavePhase;
      const inner = Math.max(0, peak - 0.14);
      const outer = Math.min(0.85, peak + 0.18);
      const cropR = Math.max(1.5, sr * SHIELD_WAVE_OUTER_RATIO);
      const waveGrad = ctx.createRadialGradient(sx, sy, 0, sx, sy, sr);
      waveGrad.addColorStop(0.0, `rgba(255,255,255,${((18 / 255) * strength).toFixed(3)})`);
      waveGrad.addColorStop(inner, `rgba(255,255,255,${((24 / 255) * strength).toFixed(3)})`);
      waveGrad.addColorStop(peak, `rgba(255,255,255,${((148 / 255) * strength).toFixed(3)})`);
      waveGrad.addColorStop(outer, 'rgba(255,255,255,0)');
      waveGrad.addColorStop(1.0, 'rgba(255,255,255,0)');
      ctx.fillStyle = waveGrad;
      ctx.beginPath();
      ctx.arc(sx, sy, cropR, 0, Math.PI * 2);
      ctx.fill();

      // 4. 3-layer bright directional shockwave arc (#FFF1DE / #FFFFFF / #FFFFFF)
      ctx.lineCap = 'round';
      for (const imp of activeImpacts) {
        const age = Number(imp.age) || 0;
        const t = age / 12.0;
        const ang = Math.atan2(imp.dy, imp.dx);
        const waveR = Math.max(0.5, sr * (0.80 - 0.26 * t));
        const sweep = 0.38 + 0.87 * t;
        const light = (212 / 255) * (1 - t) * (1 - t);

        ctx.beginPath();
        ctx.arc(sx, sy, waveR, ang - sweep, ang + sweep);
        ctx.strokeStyle = `rgba(255,241,222,${(light * 0.25).toFixed(3)})`;
        ctx.lineWidth = Math.max(1.0, sr * 0.12);
        ctx.stroke();

        ctx.strokeStyle = `rgba(255,255,255,${(light * 0.5).toFixed(3)})`;
        ctx.lineWidth = Math.max(0.8, sr * 0.064);
        ctx.stroke();

        ctx.strokeStyle = `rgba(255,255,255,${light.toFixed(3)})`;
        ctx.lineWidth = Math.max(0.6, sr * 0.028);
        ctx.stroke();
      }
      ctx.restore();
    }
  }

  _drawShieldHexGrid(ctx, sx, sy, sr, pxUnit, tint, strength, tick, activeImpacts, viewScale) {
    const hexSize = 13.5 * pxUnit;
    if (hexSize <= 1.2 || sr <= 2.0) return;
    const rowStep = hexSize * 0.85;
    const minRow = Math.floor((sy - sr) / rowStep) - 1;
    const maxRow = Math.ceil((sy + sr) / rowStep) + 1;
    const minCol = Math.floor((sx - sr) / hexSize) - 1;
    const maxCol = Math.ceil((sx + sr) / hexSize) + 1;

    const baseFillAlpha = (34 / 255) * strength;
    const baseStrokeAlpha = (52 / 255) * strength;
    const jitterRng = hashRng((tick * 0x9e3779b1) ^ 0x5e1ed6e0);

    ctx.lineWidth = Math.max(0.75, 0.9 * pxUnit);
    ctx.lineJoin = 'round';
    for (let row = minRow; row <= maxRow; row++) {
      const odd = ((row % 2) + 2) % 2 === 1;
      const rowOff = odd ? hexSize * 0.25 : -hexSize * 0.25;
      const hy = row * rowStep;
      for (let col = minCol; col <= maxCol; col++) {
        const hx = col * hexSize + rowOff;
        const dist = Math.hypot(hx - sx, hy - sy);
        if (dist >= sr) continue;
        const edgeScale = clamp((sr - dist) / (hexSize * 0.55), 0, 1);
        const half = hexSize * 0.5 * edgeScale;
        if (half < 1.0) continue;

        let shake = 0;
        for (const imp of activeImpacts) {
          const age = Number(imp.age) || 0;
          const hitX = sx + imp.dx * viewScale;
          const hitY = sy + imp.dy * viewScale;
          const waveDist = Math.hypot(hx - hitX, hy - hitY);
          const waveFront = age * hexSize * 0.65;
          if (Math.abs(waveDist - waveFront) < hexSize * 0.9) {
            shake = Math.max(shake, 5.0 * (1.0 - age / 12.0));
          }
        }
        if (shake <= 0) continue;

        const jx = shake * (jitterRng() - 0.5) * pxUnit;
        const jy = shake * (jitterRng() - 0.5) * pxUnit;
        const ripple = clamp(shake / 5.0, 0, 1);

        ctx.beginPath();
        for (let k = 0; k < 6; k++) {
          const a = (k / 6) * Math.PI * 2;
          const px = hx + jx + Math.sin(a) * half;
          const py = hy + jy + Math.cos(a) * half;
          if (k === 0) ctx.moveTo(px, py);
          else ctx.lineTo(px, py);
        }
        ctx.closePath();
        ctx.fillStyle = hexToRgba(tint, baseFillAlpha * ripple);
        ctx.fill();
        ctx.strokeStyle = `rgba(255,255,255,${(baseStrokeAlpha * ripple).toFixed(3)})`;
        ctx.stroke();
      }
    }
  }

  /**
   * El Toro charging horn highlight + ghost charge trails.
   */
  drawToroTrails(ctx, snap, ox, oy, viewScale) {
    if (!Array.isArray(snap.toro_trails) || snap.toro_trails.length === 0) return;
    const unit = (Number(snap.scale) || 50) / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);

    for (let i = snap.toro_trails.length - 1; i >= 0; i--) {
      const tr = snap.toro_trails[i];
      const alpha =
        tr.alpha !== undefined
          ? clamp(Number(tr.alpha), 0, 1) * 0.44
          : Math.max(0, (108 - (Number(tr.age) || 0) * 23) / 255);
      if (alpha <= 0.01) continue;
      const owner = Number(tr.owner) || 0;
      const rgb = getTeamColors(owner, aiMask, isTeam2v2).energy;

      const corners = Array.isArray(tr.corners) ? tr.corners.map(pt).filter(Boolean) : [];
      if (corners.length === 4) {
        const [a, b, c, d] = corners;
        const angleDeg = (Math.atan2(d.y - a.y, d.x - a.x) * 180) / Math.PI;
        ctx.save();
        for (const [back, front, side] of [
          [a, b, -1],
          [d, c, 1],
        ]) {
          const s1 = localPt(front.x, front.y, angleDeg, unit, 2.8 * side, 0);
          const s2 = localPt(front.x, front.y, angleDeg, unit, 0, -2.4);
          ctx.beginPath();
          ctx.moveTo(ox + back.x * viewScale, oy + back.y * viewScale);
          ctx.lineTo(ox + s1.x * viewScale, oy + s1.y * viewScale);
          ctx.lineTo(ox + s2.x * viewScale, oy + s2.y * viewScale);
          ctx.closePath();
          ctx.fillStyle = hexToRgba(rgb, alpha);
          ctx.fill();

          ctx.beginPath();
          ctx.moveTo(ox + back.x * viewScale, oy + back.y * viewScale);
          ctx.lineTo(ox + front.x * viewScale, oy + front.y * viewScale);
          ctx.strokeStyle = `rgba(255,255,255,${alpha.toFixed(3)})`;
          ctx.lineWidth = Math.max(1.0, 0.85 * unit * viewScale);
          ctx.lineCap = 'round';
          ctx.stroke();
        }
        ctx.restore();
      } else if (tr.x !== undefined && tr.y !== undefined) {
        const sx = ox + Number(tr.x) * viewScale;
        const sy = oy + Number(tr.y) * viewScale;
        ctx.save();
        ctx.translate(sx, sy);
        ctx.rotate(((Number(tr.angle) || 0) * Math.PI) / 180);
        ctx.fillStyle = hexToRgba(rgb, alpha);
        ctx.fillRect(-6 * unit * viewScale, -9 * unit * viewScale, 12 * unit * viewScale, 18 * unit * viewScale);
        ctx.restore();
      }
    }
  }

  drawToroHighlight(ctx, ox, oy, x, y, angleDeg, unit, viewScale) {
    const pulse = 0.22 + 0.34 * Math.abs(Math.sin(this.timeSec * 24));
    for (const side of [-1, 1]) {
      const tip = localPt(x, y, angleDeg, unit, side * 4.1, -12.2);
      const sx = ox + tip.x * viewScale;
      const sy = oy + tip.y * viewScale;
      const r = 1.9 * unit * viewScale;
      const grad = ctx.createRadialGradient(sx, sy, 0, sx, sy, r);
      grad.addColorStop(0, `rgba(255,255,255,${pulse.toFixed(3)})`);
      grad.addColorStop(0.5, `rgba(255,255,255,${(pulse * 0.5).toFixed(3)})`);
      grad.addColorStop(1, 'rgba(255,255,255,0)');
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(sx, sy, r, 0, Math.PI * 2);
      ctx.fill();
    }
  }

  /**
   * 90-degree 3-band radial radar wave cone for RC Missile (matches DefineSprite_266_rCSignal.as).
   */
  drawRemoteWaves(ctx, snap, ox, oy, viewScale, tankPoses) {
    if (!Array.isArray(snap.remote_signals) || snap.remote_signals.length === 0) return;
    const unit = (Number(snap.scale) || 50) / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);

    for (const sig of snap.remote_signals) {
      const owner = Number(sig.owner) || 0;
      const rgb = getTeamColors(owner, aiMask, isTeam2v2).energy;
      const pose = tankPoses.get(owner);
      const fromX = pose ? pose.x : Number(sig.x ?? sig.source?.[0] ?? 0);
      const fromY = pose ? pose.y : Number(sig.y ?? sig.source?.[1] ?? 0);

      let angleRad;
      let coneRadius = 36 * unit;
      if (sig.tx !== undefined && sig.ty !== undefined) {
        const tx = Number(sig.tx);
        const ty = Number(sig.ty);
        angleRad = Math.atan2(ty - fromY, tx - fromX);
        coneRadius = Math.max(
          12 * unit,
          Math.min(Number(sig.diameter || 90) * 0.55, Math.hypot(tx - fromX, ty - fromY))
        );
      } else if (sig.target) {
        const tp = pt(sig.target);
        angleRad = Math.atan2(tp.y - fromY, tp.x - fromX);
        coneRadius = Math.max(
          12 * unit,
          Math.min(Number(sig.diameter || 90) * 0.55, Math.hypot(tp.x - fromX, tp.y - fromY))
        );
      } else {
        angleRad = ((Number(sig.angle) || 0) - 90) * (Math.PI / 180);
      }

      const sx = ox + fromX * viewScale;
      const sy = oy + fromY * viewScale;
      const sr = coneRadius * viewScale;
      const phase = (((Number(sig.phase) || 0) % 1) + 1) % 1;
      const halfAngle = Math.PI / 4;

      ctx.save();
      ctx.beginPath();
      ctx.moveTo(sx, sy);
      ctx.arc(sx, sy, sr, angleRad - halfAngle, angleRad + halfAngle);
      ctx.closePath();

      const bands = [0, 1 / 3, 2 / 3].map((off) => (phase + off) % 1).sort((a, b) => a - b);
      const grad = ctx.createRadialGradient(sx, sy, 0, sx, sy, sr);
      grad.addColorStop(0, hexToRgba(rgb, 0));
      for (const p of bands) {
        const centerT = 0.08 + 0.84 * p;
        const low = Math.max(0.01, centerT - 0.06);
        const high = Math.min(0.99, centerT + 0.06);
        const peakAlpha = 0.8 * (1 - p * 0.72);
        grad.addColorStop(low, hexToRgba(rgb, 0));
        grad.addColorStop(centerT, hexToRgba(rgb, peakAlpha));
        grad.addColorStop(high, hexToRgba(rgb, 0));
      }
      grad.addColorStop(1, hexToRgba(rgb, 0));
      ctx.fillStyle = grad;
      ctx.fill();
      ctx.restore();
    }
  }

  /**
   * Pulsing radial warning ring when a mine has triggered its detonation countdown.
   */
  drawMineWarning(ctx, mine, ox, oy, unit, aiMask, viewScale, isTeam2v2 = false) {
    const countdown = mine.countdown ?? mine.detonation_left;
    if (countdown === null || countdown === undefined || countdown < 0) return;
    const opacity = mine.opacity !== undefined ? Number(mine.opacity) : 1.0;
    if (opacity <= 0.01) return;

    const maxTicks = 15;
    const pulse = clamp((maxTicks - Math.min(maxTicks, Number(countdown))) / maxTicks, 0, 1);
    const rgb = getTeamColors(mine.owner, aiMask, isTeam2v2).energy;
    const sx = ox + mine.x * viewScale;
    const sy = oy + mine.y * viewScale;
    const sr = (8 + 4 * pulse) * unit * viewScale;
    const a = opacity * (0.2 + 0.52 * pulse);

    ctx.save();
    const grad = ctx.createRadialGradient(sx, sy, 0, sx, sy, sr);
    grad.addColorStop(0, hexToRgba(rgb, a * 0.33));
    grad.addColorStop(0.6, hexToRgba(rgb, 0));
    grad.addColorStop(0.84, hexToRgba(rgb, a));
    grad.addColorStop(1, hexToRgba(rgb, 0));
    ctx.fillStyle = grad;
    ctx.beginPath();
    ctx.arc(sx, sy, sr, 0, Math.PI * 2);
    ctx.fill();
    ctx.restore();
  }
}
