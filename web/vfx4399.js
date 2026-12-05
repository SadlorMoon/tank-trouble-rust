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
const MISSILE_SMOKE_CLOUDS = 5;
const MISSILE_LAUNCH_CLOUDS = 15; // 3 * MISSILE_SMOKE_CLOUDS
const TORO_SNORTS = 15;
const TORO_SNORT_TICKS = 5;
const ELTORO_CHARGE_TIME = 10;
const DEATHRAY_WARMUP_TIME = 15;
const DEATHRAY_LIFETIME = 30;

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

const MAX_CLOUDS = 480;
const MAX_CLOUDS_CROWD = 220;
const MAX_DEBRIS = 96;
const MAX_SPARKS = 360;
const MAX_SPARKS_CROWD = 160;
const CLOUD_SPRITE_SIZE = 64;
const CLOUD_SPRITE_RADIUS = 30;
const SHIELD_SPRITE_SIZE = 128;
const SHIELD_SPRITE_RADIUS = 62;
const SHIELD_WAVE_OUTER_RATIO = 0.62;
const SPARK_ALPHA_TEAM = 118 / 255;
const SPARK_ALPHA_CHARCOAL = 118 / 255;
const SPARK_ALPHA_WALL_CHIP = 235 / 255;
const SPARK_ALPHA_EMBER = 192 / 255;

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
    this.prevTankPos = new Map();
    this.prevToroImpacts = new Map();
    this.prevLaserOwners = new Set();
    this.prevBullets = [];
    this.prevProjectiles = [];
    this.prevCrates = [];
    this.prevMines = [];
    this.timeSec = 0;
    this.crowdMode = false;
    this.cloudSpriteCache = new Map(); // `${soft?1:0}|${hex}` -> offscreen canvas
    this.deathRayTileCache = new Map(); // hex -> 64x2 tileable linear gradient canvas
    this.shieldBaseCache = new Map(); // hex -> 128x128 baked shield disc canvas
    this.shieldWaveCache = new Map(); // phaseIdx (0..29) -> 128x128 baked shield wave canvas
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
    this.prevTankPos.clear();
    this.prevToroImpacts.clear();
    this.prevLaserOwners.clear();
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
    const cap = this.crowdMode ? MAX_CLOUDS_CROWD : MAX_CLOUDS;
    if (this.clouds.length >= cap) return;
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

  _pushSpark(x, y, vx, vy, radius, colorHex, baseAlpha, lifetime) {
    const cap = this.crowdMode ? MAX_SPARKS_CROWD : MAX_SPARKS;
    if (this.sparks.length >= cap) return;
    this.sparks.push({
      x,
      y,
      vx,
      vy,
      radius,
      color: colorHex,
      baseAlpha,
      age: 0,
      lifetime,
    });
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
      const isCharcoal = i % 4 === 0;
      const isEmber = !isCharcoal && i % 7 === 0;
      this._pushSpark(
        cx + hx * reach,
        cy + hy * reach,
        hx * spd,
        hy * spd,
        (0.35 + 0.98 * rRand * rRand) * unit,
        isCharcoal ? '#19181B' : isEmber ? '#E7953A' : teamColor,
        isCharcoal ? SPARK_ALPHA_CHARCOAL : isEmber ? SPARK_ALPHA_EMBER : SPARK_ALPHA_TEAM,
        9 + Math.floor(Math.random() * 11)
      );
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
        // Exact Desktop TankColors.debris(track): track ? body : turret
        color: isTrack ? colors.body : colors.vecTurret,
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
      muzzleAngle: angleDeg,
      radius: 3.8 * unit,
      age: 0,
      lifetime: 2.0,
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
      this.crowdMode = Array.isArray(snap.tanks) && snap.tanks.length >= 5;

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

    // 4. Bullet expiry poofs (20 crisp clouds) + newly fired bullet 8-point muzzle flashes
    const curBullets = Array.isArray(snap.bullets) ? snap.bullets : [];
    if (elapsed > 0) {
      const matchedCur = new Array(curBullets.length).fill(false);
      if (this.prevBullets.length > 0) {
        for (const old of this.prevBullets) {
          const speed = Math.hypot(old.vx, old.vy) || 3.4 * unit;
          const reach = speed * elapsed + 5.0 * unit;
          let idx = -1;
          let bestD = Infinity;
          for (let i = 0; i < curBullets.length; i++) {
            if (matchedCur[i] || curBullets[i].owner !== old.owner) continue;
            const d = Math.hypot(Number(curBullets[i].x) - old.x, Number(curBullets[i].y) - old.y);
            if (d <= reach && d < bestD) {
              bestD = d;
              idx = i;
            }
          }
          if (idx >= 0) {
            matchedCur[idx] = true;
          } else if (!nearKill(old.x, old.y)) {
            this._poofSmoke(old.x, old.y, old.vx, old.vy, unit, BULLET_POOF_CLOUDS, 0.5, STYLE_POOF_SMOKE);
          }
        }
      }
      // Newly fired bullets -> 8-point #FFAE39 muzzle star + 3 muzzle smoke clouds (Desktop vfx.rs L1218-1298)
      for (let i = 0; i < curBullets.length; i++) {
        if (matchedCur[i]) continue;
        const b = curBullets[i];
        const ownerTank = tanks.find((t) => t.id === b.owner && t.alive);
        if (!ownerTank) continue;
        const muzzle = localPt(Number(ownerTank.x), Number(ownerTank.y), Number(ownerTank.angle), scale, 0, -4.5 / 16.0);
        const spd = Math.hypot(Number(b.vx) || 0, Number(b.vy) || 0) || 3.4 * unit;
        if (Math.hypot(Number(b.x) - muzzle.x, Number(b.y) - muzzle.y) <= (spd + 2.5 * unit) * elapsed) {
          this._spawnMuzzleFlash(muzzle.x, muzzle.y, Number(ownerTank.angle), unit);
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

    // 4.5. Newly fired lasers -> 8-point muzzle flash star + smoke (Desktop vfx.rs L1300-1312)
    const curLasers = Array.isArray(snap.lasers) ? snap.lasers : [];
    const curLaserOwners = new Set();
    for (const beam of curLasers) {
      const owner = Number(beam.owner) || 0;
      const pts = Array.isArray(beam.points) ? beam.points : [];
      if (pts.length === 0) continue;
      curLaserOwners.add(owner);
      if (elapsed > 0 && !this.prevLaserOwners.has(owner)) {
        const ownerTank = tanks.find((t) => t.id === owner);
        const first = pt(pts[0]);
        if (ownerTank && first) {
          this._spawnMuzzleFlash(first.x, first.y, Number(ownerTank.angle), unit);
        }
      }
    }
    this.prevLaserOwners = curLaserOwners;

    // 5. Special projectiles: missile launch smoke (15 clouds), frag/gatling muzzle flashes,
    //    5-cloud missile exhaust with 50% target tint, gatling/homing ember sparks, gatling poofs
    const curProjs = Array.isArray(snap.projectiles) ? snap.projectiles : [];
    if (elapsed > 0) {
      // Match previous non-fragment projectiles to detect newly fired frag/gatling/missiles
      const matchedPrevProj = new Array(this.prevProjectiles.length).fill(false);
      for (const p of curProjs) {
        const kind = normalizeProjectileKey(p.kind);
        if (kind === 'fragment') continue;
        const px = Number(p.x);
        const py = Number(p.y);
        const pvx = p.vx !== undefined ? Number(p.vx) : px - (p.px !== undefined ? Number(p.px) : px);
        const pvy = p.vy !== undefined ? Number(p.vy) : py - (p.py !== undefined ? Number(p.py) : py);
        const spd = Math.hypot(pvx, pvy) || 4.8 * unit;
        let foundPrev = -1;
        let bestErr = Infinity;
        for (let j = 0; j < this.prevProjectiles.length; j++) {
          const old = this.prevProjectiles[j];
          if (matchedPrevProj[j] || old.owner !== p.owner || old.kind !== kind) continue;
          const reach = Math.max(spd, Math.hypot(old.vx, old.vy)) * elapsed + 2.0 * unit;
          const d = Math.hypot(px - old.x, py - old.y);
          if (d <= reach && d < bestErr) {
            bestErr = d;
            foundPrev = j;
          }
        }
        if (foundPrev >= 0) {
          matchedPrevProj[foundPrev] = true;
          continue;
        }
        // Newly fired special projectile!
        const ownerTank = tanks.find((t) => t.id === p.owner && t.alive);
        if (!ownerTank) continue;
        const muzzle = localPt(Number(ownerTank.x), Number(ownerTank.y), Number(ownerTank.angle), scale, 0, -4.5 / 16.0);
        if (Math.hypot(px - muzzle.x, py - muzzle.y) <= (spd + 2.5 * unit) * elapsed) {
          if (kind === 'homing' || kind === 'remote') {
            const launchOrigin = localPt(Number(ownerTank.x), Number(ownerTank.y), Number(ownerTank.angle), scale, 0, -2.0 / 16.0);
            const back = localPt(0, 0, Number(ownerTank.angle), scale, 0, 0.1);
            for (let i = 0; i < MISSILE_LAUNCH_CLOUDS; i++) {
              const k = Math.random();
              const vx = (Math.random() * 2 - 1) * unit + back.x * k;
              const vy = (Math.random() * 2 - 1) * unit + back.y * k;
              this._pushCloud(launchOrigin.x, launchOrigin.y, vx, vy, unit, randLaunchSmokeHex(), 40, STYLE_MISSILE_LAUNCH);
            }
          }
          this._spawnMuzzleFlash(muzzle.x, muzzle.y, Number(ownerTank.angle), unit);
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

    // Continuous Gatling & Homing tail sparks (Desktop vfx.rs L1332-1355)
    const tickNum = Number(snap.tick) || 0;
    for (const proj of curProjs) {
      const kind = normalizeProjectileKey(proj.kind);
      if (kind !== 'gatling' && kind !== 'homing') continue;
      const isMissile = kind === 'homing';
      const reach = isMissile ? 5.0 : 2.0;
      const px = Number(proj.x);
      const py = Number(proj.y);
      const pvx = proj.vx !== undefined ? Number(proj.vx) : px - (proj.px !== undefined ? Number(proj.px) : px);
      const pvy = proj.vy !== undefined ? Number(proj.vy) : py - (proj.py !== undefined ? Number(proj.py) : py);
      const tail = localPt(px, py, Number(proj.angle) || 0, unit, 0, reach);
      const useTeam = isMissile && tickNum % 2 === 0;
      const col = useTeam ? getTeamColors(proj.owner, aiMask, isTeam2v2).vecTurret : '#E7953A';
      const baseAlpha = useTeam ? SPARK_ALPHA_TEAM : SPARK_ALPHA_EMBER;
      this._pushSpark(
        tail.x + (Math.random() * 2 - 1) * 0.75 * unit,
        tail.y + (Math.random() * 2 - 1) * 0.75 * unit,
        -0.24 * pvx + (Math.random() * 2 - 1) * 0.48 * unit,
        -0.24 * pvy + (Math.random() * 2 - 1) * 0.48 * unit,
        (isMissile ? 1.55 : 0.9) * unit,
        col,
        baseAlpha,
        isMissile ? 7 : 4
      );
    }

    // Continuous 5-cloud missile exhaust with 50% target color tint (Desktop vfx.rs L1356-1391)
    const missileSmokeCount = this.crowdMode ? 3 : MISSILE_SMOKE_CLOUDS;
    const cloudCap = this.crowdMode ? MAX_CLOUDS_CROWD : MAX_CLOUDS;
    for (const proj of curProjs) {
      const kind = normalizeProjectileKey(proj.kind);
      if (kind !== 'homing' && kind !== 'remote') continue;
      const px = Number(proj.x);
      const py = Number(proj.y);
      const pvx = proj.vx !== undefined ? Number(proj.vx) : px - (proj.px !== undefined ? Number(proj.px) : px);
      const pvy = proj.vy !== undefined ? Number(proj.vy) : py - (proj.py !== undefined ? Number(proj.py) : py);
      const backwards = localPt(0, 0, Number(proj.angle) || 0, unit, 0, 8.0);
      for (let m = 0; m < missileSmokeCount; m++) {
        if (this.clouds.length >= cloudCap) break;
        const targetTint =
          kind === 'homing' &&
          proj.locked &&
          proj.target !== null &&
          proj.target !== undefined &&
          Math.random() > 0.5;
        const colorHex = targetTint
          ? getTeamColors(proj.target, aiMask, isTeam2v2).vecTurret
          : randLaunchSmokeHex();
        this._pushCloud(
          px + backwards.x + (Math.random() * 2 - 1) * 2.5 * unit,
          py + backwards.y + (Math.random() * 2 - 1) * 2.5 * unit,
          -0.2 * pvx + (Math.random() * 2 - 1) * 0.5 * unit,
          -0.2 * pvy + (Math.random() * 2 - 1) * 0.5 * unit,
          unit,
          colorHex,
          targetTint ? 58 : 38,
          STYLE_EXHAUST
        );
      }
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

    // 6. El Toro snorts (15/tick), dual-layer running exhaust, horn deflection sparks, AND tank tread dust + kicked pebbles
    const toroByOwner = new Map();
    const curToroImpacts = new Map();
    if (Array.isArray(snap.equipment)) {
      for (const eq of snap.equipment) {
        const k = String(eq.kind || eq.type || '').toLowerCase();
        if (k === 'el_toro' || k === 'eltoro') {
          const owner = Number(eq.owner) || 0;
          toroByOwner.set(owner, eq);
          const left = Number(eq.impacts_left ?? 0);
          curToroImpacts.set(owner, left);
          const prevLeft = this.prevToroImpacts.get(owner);
          if (elapsed > 0 && prevLeft !== undefined && prevLeft > left) {
            // Desktop vfx.rs L1434-1474: 10 team-colored sparks per bullet deflected by El Toro horns
            const hitsNow = prevLeft - left;
            const ownerTank = tanks.find((t) => t.id === owner && t.alive);
            let hitPos = null;
            if (Array.isArray(eq.horns) && eq.horns.length === 2) {
              const h0 = pt(eq.horns[0]);
              const h1 = pt(eq.horns[1]);
              if (h0 && h1) hitPos = { x: (h0.x + h1.x) * 0.5, y: (h0.y + h1.y) * 0.5 };
            }
            if (!hitPos && ownerTank) {
              hitPos = localPt(Number(ownerTank.x), Number(ownerTank.y), Number(ownerTank.angle), unit, 0, -10.5);
            }
            if (hitPos) {
              const teamCol = getTeamColors(owner, aiMask, isTeam2v2).vecTurret;
              for (let s = 0; s < 10 * hitsNow; s++) {
                const ang = Math.random() * Math.PI * 2;
                const spd = (0.5 + Math.random()) * 2.5 * unit;
                const vx = Math.cos(ang) * spd;
                const vy = Math.sin(ang) * spd;
                this._pushSpark(
                  hitPos.x + vx,
                  hitPos.y + vy,
                  vx,
                  vy,
                  (0.4 + 0.8 * Math.random()) * unit,
                  teamCol,
                  SPARK_ALPHA_TEAM,
                  16
                );
              }
            }
          }
        } else if (k === 'shield' && elapsed > 0) {
          // Desktop vfx.rs L1475-1503: 50 team-colored diamond sparks on shield impact (age === 0)
          const owner = Number(eq.owner) || 0;
          const rawImpacts = Array.isArray(eq.impacts) ? eq.impacts : [];
          const teamCol = getTeamColors(owner, aiMask, isTeam2v2).vecTurret;
          for (const imp of rawImpacts) {
            if (!imp) continue;
            const age = Array.isArray(imp) ? Number(imp[2]) : Number(imp.age);
            if (age !== 0) continue;
            const hitX = Array.isArray(imp)
              ? Number(imp[0])
              : Number(eq.x ?? 0) + Number(imp.dx ?? imp.offset?.[0] ?? 0);
            const hitY = Array.isArray(imp)
              ? Number(imp[1])
              : Number(eq.y ?? 0) + Number(imp.dy ?? imp.offset?.[1] ?? 0);
            const shieldSparkCount = this.crowdMode ? 20 : 50;
            for (let s = 0; s < shieldSparkCount; s++) {
              const ang = Math.random() * Math.PI * 2;
              const spd = 3.0 * (0.5 + 2.0 * Math.random()) * unit;
              const vx = Math.cos(ang) * spd;
              const vy = Math.sin(ang) * spd;
              this._pushSpark(
                hitX + vx,
                hitY + vy,
                vx,
                vy,
                (0.45 + 0.9 * Math.random()) * unit,
                teamCol,
                SPARK_ALPHA_TEAM,
                18
              );
            }
          }
        }
      }
    }
    this.prevToroImpacts = curToroImpacts;

    for (const t of tanks) {
      if (!t.alive) {
        this.prevTankPos.delete(t.id);
        continue;
      }
      const tx = Number(t.x);
      const ty = Number(t.y);
      const ang = Number(t.angle) || 0;
      const toro = toroByOwner.get(t.id);
      const phaseStr = toro ? String(toro.phase || '').toLowerCase() : '';
      const ticksLeft = toro ? Number(toro.ticks ?? toro.ticks_left ?? 0) : 0;

      if (toro && (phaseStr.includes('run') || phaseStr.includes('rush') || phaseStr.includes('dash') || phaseStr.includes('active'))) {
        // Desktop vfx.rs L1593-1620: dual-layer steel-blue #7898B5 + white running exhaust
        const strong = ticksLeft % 3 === 0;
        const alpha = strong ? 66 : 30;
        for (const side of [-1, 1]) {
          const p0 = localPt(tx, ty, ang, unit, 5.9 * side, 10.4);
          const v0 = localPt(0, 0, ang, unit, side, 4.8);
          const vx = v0.x + (Math.random() * 2 - 1) * 0.7 * unit;
          const vy = v0.y + (Math.random() * 2 - 1) * 0.7 * unit;
          this._pushCloud(p0.x, p0.y, vx, vy, unit, '#7898B5', alpha, STYLE_TORO_EXHAUST);
          this._pushCloud(p0.x, p0.y, vx, vy, unit, '#FFFFFF', alpha, { ...STYLE_TORO_EXHAUST, diameter: 3.6 });
        }
        this.prevTankPos.set(t.id, { x: tx, y: ty });
        continue;
      }

      if (toro && phaseStr.includes('charg') && ticksLeft > ELTORO_CHARGE_TIME - TORO_SNORT_TICKS) {
        // Desktop vfx.rs L1410-1420 & L1571-1591: 15 soft snort clouds per tick for first 5 charging ticks
        let snortCenter = localPt(tx, ty, ang, unit, 0, -10.5);
        if (Array.isArray(toro.horns) && toro.horns.length === 2) {
          const h0 = pt(toro.horns[0]);
          const h1 = pt(toro.horns[1]);
          if (h0 && h1) snortCenter = { x: (h0.x + h1.x) * 0.5, y: (h0.y + h1.y) * 0.5 };
        }
        const snortTurnDeg = (0.9 * 180) / Math.PI;
        for (let s = 0; s < TORO_SNORTS; s++) {
          const side = Math.random() > 0.5 ? 1 : -1;
          const pos = localPt(snortCenter.x, snortCenter.y, ang, unit, 3.125 * side, 3.125);
          const dir = localPt(0, 0, ang - snortTurnDeg * side, unit, 5.0 * side, 0);
          const vx = dir.x + (Math.random() * 2 - 1) * unit;
          const vy = dir.y + (Math.random() * 2 - 1) * unit;
          const hex = Math.random() > 0.35 ? '#FFFFFF' : '#C5CED7';
          this._pushCloud(pos.x, pos.y, vx, vy, unit, hex, 58, STYLE_SNORT);
        }
      }

      // Desktop vfx.rs L1423-1432 & L1539-1569: moving tank tread dust + 70% kicked-up #4D4D4D stone pebbles
      const prevPos = this.prevTankPos.get(t.id);
      if (elapsed > 0 && prevPos) {
        const mx = tx - prevPos.x;
        const my = ty - prevPos.y;
        const mLen = Math.hypot(mx, my);
        if (mLen > 0.05 * unit && mLen < 18 * unit) {
          const bx = (-3.0 * unit * mx) / mLen;
          const by = (-3.0 * unit * my) / mLen;
          if (!this.crowdMode || ((tickNum + t.id) & 1) === 0) {
            const sides = this.crowdMode ? [(tickNum + t.id) & 2 ? 1 : -1] : [-1, 1];
            for (const side of sides) {
              const p0 = localPt(tx, ty, ang, unit, side * 6.0, 9.0);
              this._pushCloud(
                p0.x,
                p0.y,
                bx + (Math.random() * 2 - 1) * unit,
                by + (Math.random() * 2 - 1) * unit,
                unit,
                DUST_HEX,
                45,
                STYLE_LANDING
              );
            }
          }
          if (Math.random() > (this.crowdMode ? 0.65 : 0.3)) {
            const pvx = bx * (5 / 3) + (Math.random() * 2 - 1) * unit;
            const pvy = by * (5 / 3) + (Math.random() * 2 - 1) * unit;
            const sideJitter = (Math.random() - 0.5) * 4.0;
            const px = tx + pvx * (1 + 3 * Math.random()) - pvy * sideJitter;
            const py = ty + pvy * (1 + 3 * Math.random()) + pvx * sideJitter;
            this._pushSpark(px, py, pvx, pvy, (0.5 + Math.random()) * unit, '#4D4D4D', SPARK_ALPHA_WALL_CHIP, 10);
          }
        }
      }
      this.prevTankPos.set(t.id, { x: tx, y: ty });
    }

    // 7. Death Ray active wall-piercing #4D4D4D stone chips (Desktop vfx.rs L1504-1536)
    const walls = Array.isArray(snap.walls) ? snap.walls : [];
    if (elapsed > 0 && walls.length > 0 && Array.isArray(snap.death_rays)) {
      for (const ray of snap.death_rays) {
        const activeLeft =
          ray.active_left !== undefined
            ? Number(ray.active_left)
            : String(ray.phase || '').toLowerCase() === 'fire'
              ? Math.max(0, DEATHRAY_LIFETIME - (Number(ray.tick) || 0))
              : 0;
        if (activeLeft <= 0) continue;
        const pts = Array.isArray(ray.points) ? ray.points.map(pt).filter(Boolean) : [];
        if (pts.length < 2) continue;
        for (let i = 0; i < pts.length - 1; i++) {
          const pA = pts[i];
          const pB = pts[i + 1];
          for (let wIdx = 0; wIdx < walls.length; wIdx++) {
            const w = walls[wIdx];
            const hit = segmentIntersect(pA, pB, { x: w[0], y: w[1] }, { x: w[2], y: w[3] });
            if (hit && Math.random() <= 0.5) {
              const ang = Math.random() * Math.PI * 2;
              const spd = (0.5 + 2.0 * Math.random()) * unit;
              this._pushSpark(
                hit.x,
                hit.y,
                Math.cos(ang) * spd,
                Math.sin(ang) * spd,
                (0.45 + 0.85 * Math.random()) * unit,
                '#4D4D4D',
                SPARK_ALPHA_WALL_CHIP,
                14
              );
            }
          }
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
      this.shake = Math.min(8.0, this.shake + 7.0);
    } else if (isFragOrMine) {
      this._burstClouds(x, y, unit, FRAG_SMOKE_CLOUDS, STYLE_FRAG_SMOKE);
      this._spawnSparks(x, y, owner, unit, 40, aiMask, isTeam2v2);
      this.flashes.push({ x, y, muzzleAngle: null, radius: 5.2 * unit, age: 0, lifetime: 3.0 });
      this.shake = Math.min(8.0, this.shake + 7.0);
    } else if (isMissile) {
      this._burstClouds(x, y, unit, MISSILE_IMPACT_CLOUDS, STYLE_FRAG_SMOKE);
      this._spawnSparks(x, y, owner, unit, 16, aiMask, isTeam2v2);
      this.flashes.push({ x, y, muzzleAngle: null, radius: 5.2 * unit, age: 0, lifetime: 3.0 });
      this.shake = Math.min(8.0, this.shake + 7.0);
    } else {
      this._burstClouds(x, y, unit, FRAG_SMOKE_CLOUDS, STYLE_FRAG_SMOKE);
      this._spawnSparks(x, y, owner, unit, 12, aiMask, isTeam2v2);
      this.flashes.push({ x, y, muzzleAngle: null, radius: 5.2 * unit, age: 0, lifetime: 3.0 });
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

    // Authentic 4-point velocity-aligned diamond sparks with motion tails (Desktop vfx.rs L1717-1752)
    // Fast path: zero ctx.save/restore, zero atan2, zero hexToRgba string churn per spark.
    if (this.sparks.length > 0) {
      ctx.save();
      ctx.lineCap = 'butt';
      for (let i = 0; i < this.sparks.length; i++) {
        const sp = this.sparks[i];
        const life = 1 - sp.age / sp.lifetime;
        if (life <= 0.01) continue;
        const r = sp.radius * (0.45 + life * 0.55);
        const sx = ox + sp.x * viewScale;
        const sy = oy + sp.y * viewScale;
        const baseAlpha = sp.baseAlpha !== undefined ? sp.baseAlpha : SPARK_ALPHA_TEAM;
        const tailAlpha = baseAlpha * life * 0.22;
        const rs = Math.max(0.7, r * viewScale);

        if (tailAlpha >= 4 / 255) {
          ctx.globalAlpha = tailAlpha;
          ctx.strokeStyle = sp.color;
          ctx.lineWidth = Math.max(0.75, rs);
          ctx.beginPath();
          ctx.moveTo(ox + (sp.x - sp.vx * 0.56) * viewScale, oy + (sp.y - sp.vy * 0.56) * viewScale);
          ctx.lineTo(sx, sy);
          ctx.stroke();
        }

        const vLen = Math.hypot(sp.vx, sp.vy);
        const ux = vLen > 1e-6 ? sp.vx / vLen : 1;
        const uy = vLen > 1e-6 ? sp.vy / vLen : 0;
        const px = -uy;
        const py = ux;

        ctx.globalAlpha = baseAlpha * Math.sqrt(life);
        ctx.fillStyle = sp.color;
        ctx.beginPath();
        ctx.moveTo(sx + ux * 1.27 * rs, sy + uy * 1.27 * rs);
        ctx.lineTo(sx + px * 0.85 * rs, sy + py * 0.85 * rs);
        ctx.lineTo(sx - ux * 1.04 * rs, sy - uy * 1.04 * rs);
        ctx.lineTo(sx - px * 0.72 * rs, sy - py * 0.72 * rs);
        ctx.closePath();
        ctx.fill();
      }
      ctx.restore();
    }

    // Authentic 4-corner spinning tank debris shards (Desktop vfx.rs L1753-1765)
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
      ctx.strokeStyle = '#000000';
      ctx.lineWidth = Math.max(0.8, 0.95 * s);
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';
      ctx.stroke();
      ctx.restore();
    }

    // Authentic 8-point #FFAE39 oriented muzzle flash stars + white core (Desktop vfx.rs L1766-1789)
    for (const fl of this.flashes) {
      if (fl.muzzleAngle === null || fl.muzzleAngle === undefined) continue;
      const progress = Math.min(1, fl.age / fl.lifetime);
      const alpha = 1 - progress;
      if (alpha <= 0.01) continue;
      const sx = ox + fl.x * viewScale;
      const sy = oy + fl.y * viewScale;
      const sr = fl.radius * (1 + progress) * viewScale;
      ctx.save();
      ctx.globalAlpha = alpha;
      ctx.translate(sx, sy);
      ctx.rotate((fl.muzzleAngle * Math.PI) / 180);
      ctx.beginPath();
      ctx.moveTo(0, -1.6 * sr);
      ctx.lineTo(0.24 * sr, -0.4 * sr);
      ctx.lineTo(0.66 * sr, 0.1 * sr);
      ctx.lineTo(0.19 * sr, 0.22 * sr);
      ctx.lineTo(0, 0.65 * sr);
      ctx.lineTo(-0.19 * sr, 0.22 * sr);
      ctx.lineTo(-0.66 * sr, 0.1 * sr);
      ctx.lineTo(-0.24 * sr, -0.4 * sr);
      ctx.closePath();
      ctx.fillStyle = '#FFAE39';
      ctx.fill();
      ctx.beginPath();
      ctx.arc(0, 0, 0.35 * sr, 0, Math.PI * 2);
      ctx.fillStyle = '#FFFFFF';
      ctx.fill();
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
      if (fl.muzzleAngle !== null && fl.muzzleAngle !== undefined) continue;
      const progress = Math.min(1, fl.age / fl.lifetime);
      const alpha = 1 - progress;
      if (alpha <= 0.01) continue;
      const sx = ox + fl.x * viewScale;
      const sy = oy + fl.y * viewScale;
      const sr = fl.radius * (1 + progress) * viewScale;
      ctx.save();
      const grad = ctx.createRadialGradient(sx, sy, 0, sx, sy, sr);
      grad.addColorStop(0.0, `rgba(255,255,255,${alpha.toFixed(3)})`);
      grad.addColorStop(0.22, `rgba(255,237,204,${alpha.toFixed(3)})`);
      grad.addColorStop(0.45, `rgba(255,189,121,${(alpha * 0.5).toFixed(3)})`);
      grad.addColorStop(0.69, `rgba(238,101,64,${(alpha * 0.2).toFixed(3)})`);
      grad.addColorStop(1.0, 'rgba(238,101,64,0)');
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(sx, sy, sr, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    }
  }

  /**
   * Dotted laser aimer flicker matching Desktop render/vfx.rs aimers() with smooth muzzle interpolation.
   */
  drawAimers(ctx, snap, ox, oy, viewScale, tankPoses = null) {
    if (!Array.isArray(snap.aimers) || snap.aimers.length === 0) return;
    const unit = (Number(snap.scale) || 50) / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);
    const tick = Number(snap.tick) || 0;
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];

    for (const aim of snap.aimers) {
      const pts = Array.isArray(aim.points) ? aim.points.map(pt).filter(Boolean) : [];
      if (pts.length < 2) continue;
      const owner = Number(aim.owner) || 0;
      // Anchor pts[0] to interpolated tank muzzle (Desktop vfx.rs L2041-2055)
      if (tankPoses && tankPoses.has(owner)) {
        const tank = tanks.find((t) => t.id === owner);
        const pose = tankPoses.get(owner);
        if (tank && pose) {
          const offX = pts[0].x - Number(tank.x);
          const offY = pts[0].y - Number(tank.y);
          pts[0] = localPt(pose.x, pose.y, pose.angle - Number(tank.angle), 1.0, offX, offY);
        }
      }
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
      ctx.lineWidth = Math.max(2.3, 2.7 * unit) * viewScale;
      ctx.stroke();

      ctx.strokeStyle = color;
      ctx.lineWidth = Math.max(1.5, 1.75 * unit) * viewScale;
      ctx.stroke();
      ctx.restore();
    }
  }

  /**
   * Fired laser beam: exact Desktop 2-layer crisp Flash beam (render/vfx.rs L2027-2035 & L2085-2098).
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
      const color = getTeamColors(owner, aiMask, isTeam2v2).vecTurret;

      ctx.save();
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';
      ctx.beginPath();
      for (let i = 0; i < pts.length; i++) {
        const sx = ox + pts[i].x * viewScale;
        const sy = oy + pts[i].y * viewScale;
        if (i === 0) ctx.moveTo(sx, sy);
        else ctx.lineTo(sx, sy);
      }

      ctx.strokeStyle = 'rgba(0,0,0,0.298)'; // 76 / 255
      ctx.lineWidth = Math.max(2.6, 3.2 * unit) * viewScale;
      ctx.stroke();

      ctx.strokeStyle = color;
      ctx.lineWidth = Math.max(1.8, 2.2 * unit) * viewScale;
      ctx.stroke();
      ctx.restore();
    }
  }

  _getDeathRayWaveTile(rgbHex) {
    let tile = this.deathRayTileCache.get(rgbHex);
    if (tile) return tile;
    if (this.deathRayTileCache.size > 32) this.deathRayTileCache.clear();
    tile = document.createElement('canvas');
    tile.width = 64;
    tile.height = 2;
    const tctx = tile.getContext('2d');
    const grad = tctx.createLinearGradient(0, 0, 64, 0);
    const a = (235 / 255).toFixed(3);
    grad.addColorStop(0.0, `rgba(255,255,255,${a})`);
    grad.addColorStop(0.5, hexToRgba(rgbHex, 235 / 255));
    grad.addColorStop(1.0, `rgba(255,255,255,${a})`);
    tctx.fillStyle = grad;
    tctx.fillRect(0, 0, 64, 2);
    this.deathRayTileCache.set(rgbHex, tile);
    return tile;
  }

  /**
   * 100% Authentic 4399 Flash Death Ray ("死线" — exact port of Desktop render/vfx.rs L2403-2550
   * & DefineSprite_215_deathRay.as L230-413):
   *   - Warmup: blazing core orb + pulsing hollow shock ring + 3..7 growing convergence lightning spokes
   *   - Active: outer glow + #252333 dark contour + team base + DUAL COUNTER-SCROLLING repeating
   *     WHITE <-> energy linear gradients (width & 0.5*width) + 8-segment jagged wall lightning!
   */
  drawDeathRays(ctx, snap, ox, oy, viewScale, alpha = 0) {
    if (!Array.isArray(snap.death_rays) || snap.death_rays.length === 0) return;
    const unit = (Number(snap.scale) || 50) / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);
    const tick = Number(snap.tick) || 0;
    const walls = Array.isArray(snap.walls) ? snap.walls : [];

    for (const ray of snap.death_rays) {
      const owner = Number(ray.owner) || 0;
      const rgb = getTeamColors(owner, aiMask, isTeam2v2).energy;
      const originPt = pt(ray.origin) || (Array.isArray(ray.points) && pt(ray.points[0]));
      if (!originPt) continue;
      const sx0 = ox + originPt.x * viewScale;
      const sy0 = oy + originPt.y * viewScale;

      const phaseStr = String(ray.phase || '').toLowerCase();
      const rayTick = Number(ray.tick) || 0;
      const warmupLeft =
        ray.warmup_left !== undefined
          ? Number(ray.warmup_left)
          : phaseStr.includes('charg') || phaseStr.includes('warm')
            ? Math.max(0, DEATHRAY_WARMUP_TIME - rayTick)
            : 0;
      const activeLeft =
        ray.active_left !== undefined
          ? Number(ray.active_left)
          : phaseStr.includes('fire') || phaseStr.includes('activ')
            ? Math.max(0, DEATHRAY_LIFETIME - rayTick)
            : 0;
      const chargeRadius = Number(ray.charge_radius) || 0;
      const thickness = Number(ray.thickness) || 0;

      // 1. Warmup Energy Orb + Pulsing Hollow Ring + 3..7 Growing Convergence Arcs
      if (chargeRadius > 0) {
        const chargeProgress = clamp(1.0 - warmupLeft / DEATHRAY_WARMUP_TIME, 0.15, 1.0);
        const pulse = 1.0 - (warmupLeft % 4) / 4.0;
        const baseR = Math.max(chargeRadius, 3.5 * unit) * viewScale;
        const outer = baseR * (1.45 + 0.45 * pulse);

        ctx.save();
        // Core blazing orb
        const coreGrad = ctx.createRadialGradient(sx0, sy0, 0, sx0, sy0, outer);
        coreGrad.addColorStop(0.0, 'rgba(255,255,255,1)');
        coreGrad.addColorStop(0.38, `rgba(255,255,255,${(245 / 255).toFixed(3)})`);
        coreGrad.addColorStop(0.60, hexToRgba(rgb, 235 / 255));
        coreGrad.addColorStop(0.82, hexToRgba(rgb, 130 / 255));
        coreGrad.addColorStop(1.0, hexToRgba(rgb, 0));
        ctx.fillStyle = coreGrad;
        ctx.beginPath();
        ctx.arc(sx0, sy0, outer, 0, Math.PI * 2);
        ctx.fill();

        // Pulsing hollow charge shock ring (exact Desktop vfx.rs L2433-2443)
        const ringAlpha = clamp(((150 + 95 * chargeProgress) * (1.0 - 0.35 * pulse)) / 100, 0, 1);
        const ringR = baseR * (1.1 + 0.85 * (1.0 - pulse));
        const ringGrad = ctx.createRadialGradient(sx0, sy0, 0, sx0, sy0, ringR);
        ringGrad.addColorStop(0.0, 'rgba(255,255,255,0)');
        ringGrad.addColorStop(0.64, `rgba(255,255,255,${ringAlpha.toFixed(3)})`);
        ringGrad.addColorStop(0.80, hexToRgba(rgb, ringAlpha * 0.5));
        ringGrad.addColorStop(1.0, hexToRgba(rgb, 0));
        ctx.fillStyle = ringGrad;
        ctx.beginPath();
        ctx.arc(sx0, sy0, ringR, 0, Math.PI * 2);
        ctx.fill();

        // Growing convergence lightning spokes (3 -> 7 spokes as charge builds)
        if (warmupLeft > 0) {
          const rand = hashRng((tick * 977) ^ (owner * 31337) ^ 0xc4a89e11);
          const spokeCount = 3 + Math.floor(chargeProgress * 4);
          ctx.lineCap = 'round';
          ctx.lineJoin = 'round';
          for (let k = 0; k < spokeCount; k++) {
            const a = rand() * Math.PI * 2;
            const reach = outer * (1.15 + 0.75 * rand());
            const midA = a + (rand() - 0.5) * 0.55;
            const midR = reach * 0.55;
            ctx.beginPath();
            ctx.moveTo(sx0 + Math.cos(a) * reach, sy0 + Math.sin(a) * reach);
            ctx.lineTo(sx0 + Math.cos(midA) * midR, sy0 + Math.sin(midA) * midR);
            ctx.lineTo(sx0, sy0);
            ctx.strokeStyle = hexToRgba(rgb, 175 / 255);
            ctx.lineWidth = Math.max(1.1, 1.35 * unit) * viewScale;
            ctx.stroke();
            ctx.strokeStyle = `rgba(255,255,255,${(220 / 255).toFixed(3)})`;
            ctx.lineWidth = Math.max(0.55, 0.65 * unit) * viewScale;
            ctx.stroke();
          }
        }
        ctx.restore();
      }

      // 2. Active Wall-Piercing Plasma Beam (Dual Counter-Scrolling Repeating Gradients!)
      if (thickness <= 0) continue;

      let pts = Array.isArray(ray.points) ? ray.points.map(pt).filter(Boolean) : [];
      if (pts.length < 2 && ray.end) {
        const ep = pt(ray.end);
        if (ep) pts = [originPt, ep];
      }
      if (pts.length < 2) continue;

      const smoothActive = Math.max(0, activeLeft - alpha);
      const widthWorld = thickness * (1.0 + 0.14 * Math.sin(smoothActive * 1.7));
      const width = widthWorld * viewScale;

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

      // Outer aura + dark #252333 Flash contour + solid team energy base (Desktop vfx.rs L2474-2476)
      ctx.strokeStyle = hexToRgba(rgb, 65 / 255);
      ctx.lineWidth = (widthWorld + 2.8 * unit) * viewScale;
      ctx.stroke();

      ctx.strokeStyle = `rgba(37,35,51,${(222 / 255).toFixed(3)})`;
      ctx.lineWidth = (widthWorld + 0.75 * unit) * viewScale;
      ctx.stroke();

      ctx.strokeStyle = hexToRgba(rgb, 235 / 255);
      ctx.lineWidth = width;
      ctx.stroke();

      // Dual Counter-Scrolling WHITE <-> rgb Repeating Linear Gradient Waves (Desktop vfx.rs L2483-2511)
      const dx = pts[1].x - pts[0].x;
      const dy = pts[1].y - pts[0].y;
      const segLen = Math.hypot(dx, dy);
      if (segLen <= 1e-6) {
        ctx.strokeStyle = '#FFFFFF';
        ctx.lineWidth = width * 0.5;
        ctx.stroke();
      } else {
        const hx = dx / segLen;
        const hy = dy / segLen;
        const periodPx = Math.max(8, 55.0 * unit * viewScale);
        const scrollPx = smoothActive * 5.5 * unit * viewScale;
        const tile = this._getDeathRayWaveTile(rgb);
        const canPatternMatrix = typeof DOMMatrix === 'function';

        for (const [dir, strokeW] of [
          [1.0, width],
          [-1.0, width * 0.5],
        ]) {
          const startX = sx0 + hx * dir * scrollPx;
          const startY = sy0 + hy * dir * scrollPx;
          if (canPatternMatrix) {
            const pattern = ctx.createPattern(tile, 'repeat');
            if (pattern && typeof pattern.setTransform === 'function') {
              const angDeg = (Math.atan2(dir * hy, dir * hx) * 180) / Math.PI;
              const mat = new DOMMatrix()
                .translate(startX, startY)
                .rotate(angDeg)
                .scale(periodPx / 64, 1);
              pattern.setTransform(mat);
              ctx.strokeStyle = pattern;
              ctx.lineWidth = strokeW;
              ctx.stroke();
              continue;
            }
          }
          // Fallback multi-stop linear gradient spanning the beam if DOMMatrix unavailable
          const totalPx = Math.max(periodPx, segLen * viewScale);
          const reps = Math.max(1, Math.min(24, Math.ceil(totalPx / periodPx)));
          const gradLen = reps * periodPx;
          const phaseFrac = (((scrollPx * dir) % periodPx) + periodPx) % periodPx;
          const g0x = sx0 - hx * phaseFrac;
          const g0y = sy0 - hy * phaseFrac;
          const g = ctx.createLinearGradient(g0x, g0y, g0x + hx * gradLen, g0y + hy * gradLen);
          const aStr = (235 / 255).toFixed(3);
          for (let r = 0; r < reps; r++) {
            const t0 = r / reps;
            const tm = (r + 0.5) / reps;
            const t1 = (r + 1) / reps;
            g.addColorStop(clamp(t0, 0, 1), `rgba(255,255,255,${aStr})`);
            g.addColorStop(clamp(tm, 0, 1), hexToRgba(rgb, 235 / 255));
            if (r === reps - 1) g.addColorStop(1, `rgba(255,255,255,${aStr})`);
          }
          ctx.strokeStyle = g;
          ctx.lineWidth = strokeW;
          ctx.stroke();
        }
      }

      // 8-Segment Wall-Piercing Jagged Lightning Arcs (Desktop vfx.rs L2513-2548)
      if (activeLeft > 0 && walls.length > 0) {
        const arcRand = hashRng((tick * 1337) ^ (owner * 7919) ^ 0xd3a74a1c);
        for (let i = 0; i < pts.length - 1; i++) {
          const pA = pts[i];
          const pB = pts[i + 1];
          for (let wIdx = 0; wIdx < walls.length; wIdx++) {
            const w = walls[wIdx];
            const hit = segmentIntersect(pA, pB, { x: w[0], y: w[1] }, { x: w[2], y: w[3] });
            if (hit && arcRand() <= 0.5) {
              let cx = ox + hit.x * viewScale;
              let cy = oy + hit.y * viewScale;
              ctx.beginPath();
              ctx.moveTo(cx, cy);
              for (let s = 0; s < 8; s++) {
                cx += (arcRand() * 10 - 5) * unit * viewScale;
                cy += (arcRand() * 10 - 5) * unit * viewScale;
                ctx.lineTo(cx, cy);
              }
              ctx.strokeStyle = hexToRgba(rgb, 175 / 255);
              ctx.lineWidth = Math.max(1.2, 1.5 * unit) * viewScale;
              ctx.stroke();
              ctx.strokeStyle = `rgba(255,255,255,${(215 / 255).toFixed(3)})`;
              ctx.lineWidth = Math.max(0.65, 0.75 * unit) * viewScale;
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
  _getShieldBaseSprite(tintHex) {
    let canvas = this.shieldBaseCache.get(tintHex);
    if (canvas) return canvas;
    if (this.shieldBaseCache.size > 32) this.shieldBaseCache.clear();
    canvas = document.createElement('canvas');
    canvas.width = SHIELD_SPRITE_SIZE;
    canvas.height = SHIELD_SPRITE_SIZE;
    const cctx = canvas.getContext('2d');
    const c = SHIELD_SPRITE_SIZE * 0.5;
    const [r, g, b] = parseHexRgb(tintHex);
    const grad = cctx.createRadialGradient(c, c, 0, c, c, SHIELD_SPRITE_RADIUS);
    grad.addColorStop(0.0, `rgba(${r},${g},${b},${(130 / 255).toFixed(4)})`);
    grad.addColorStop(0.88, `rgba(${r},${g},${b},${(130 / 255).toFixed(4)})`);
    grad.addColorStop(0.98, `rgba(${r},${g},${b},${(115 / 255).toFixed(4)})`);
    grad.addColorStop(1.0, `rgba(${r},${g},${b},0)`);
    cctx.fillStyle = grad;
    cctx.beginPath();
    cctx.arc(c, c, SHIELD_SPRITE_RADIUS, 0, Math.PI * 2);
    cctx.fill();
    this.shieldBaseCache.set(tintHex, canvas);
    return canvas;
  }

  _getShieldWaveSprite(phaseIdx) {
    const idx = ((phaseIdx % 30) + 30) % 30;
    let canvas = this.shieldWaveCache.get(idx);
    if (canvas) return canvas;
    canvas = document.createElement('canvas');
    canvas.width = SHIELD_SPRITE_SIZE;
    canvas.height = SHIELD_SPRITE_SIZE;
    const cctx = canvas.getContext('2d');
    const c = SHIELD_SPRITE_SIZE * 0.5;
    const wavePhase = idx / 30.0;
    const peak = 0.08 + 0.34 * wavePhase;
    const inner = Math.max(0, peak - 0.14);
    const outer = Math.min(0.85, peak + 0.18);
    const cropR = SHIELD_SPRITE_RADIUS * SHIELD_WAVE_OUTER_RATIO;
    const grad = cctx.createRadialGradient(c, c, 0, c, c, SHIELD_SPRITE_RADIUS);
    grad.addColorStop(0.0, `rgba(255,255,255,${(18 / 255).toFixed(4)})`);
    grad.addColorStop(inner, `rgba(255,255,255,${(24 / 255).toFixed(4)})`);
    grad.addColorStop(peak, `rgba(255,255,255,${(148 / 255).toFixed(4)})`);
    grad.addColorStop(outer, 'rgba(255,255,255,0)');
    grad.addColorStop(1.0, 'rgba(255,255,255,0)');
    cctx.fillStyle = grad;
    cctx.beginPath();
    cctx.arc(c, c, cropR, 0, Math.PI * 2);
    cctx.fill();
    this.shieldWaveCache.set(idx, canvas);
    return canvas;
  }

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
      // Exact Desktop TankColors.turret (#E61919 / #19D919 / #1A53FF / #666666), NOT neon raw RGB!
      const tint = colors.vecTurret;
      const impactsLeft = eq.impacts_left !== undefined ? Number(eq.impacts_left) : 2;
      const strength = impactsLeft === 0 ? 0.62 : 1.0;
      const phaseIdx = Math.floor(Number(eq.wave_phase ?? eq.age) || 0);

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

      // 2 & 3. Baked offscreen shield base disc & expanding internal wave (0 radial gradients/frame!)
      const drawR = sr * (SHIELD_SPRITE_SIZE * 0.5 / SHIELD_SPRITE_RADIUS);
      const baseSpr = this._getShieldBaseSprite(tint);
      const waveSpr = this._getShieldWaveSprite(phaseIdx);
      ctx.globalAlpha = strength;
      ctx.drawImage(baseSpr, sx - drawR, sy - drawR, drawR * 2, drawR * 2);
      ctx.drawImage(waveSpr, sx - drawR, sy - drawR, drawR * 2, drawR * 2);
      ctx.globalAlpha = 1.0;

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

  _drawToroHorns(ctx, ox, oy, cx, cy, angleDeg, unit, viewScale, alpha01) {
    if (alpha01 <= 0.01) return;
    const s = unit * viewScale;
    for (const side of [-1, 1]) {
      ctx.save();
      ctx.translate(ox + cx * viewScale, oy + cy * viewScale);
      ctx.rotate((angleDeg * Math.PI) / 180);
      ctx.scale(side * s, s);
      ctx.beginPath();
      ctx.moveTo(10.1, -7.7);
      ctx.quadraticCurveTo(17.3, -12.5, 17.7, -20.0);
      ctx.lineTo(16.8, -25.6);
      ctx.quadraticCurveTo(22.9, -22.4, 24.3, -16.0);
      ctx.quadraticCurveTo(24.4, -9.4, 18.4, -4.0);
      ctx.lineTo(15.4, -3.5);
      ctx.closePath();
      const grad = ctx.createLinearGradient(14.7, -16.2, 22.2, -12.3);
      grad.addColorStop(0.0, hexToRgba('#DBE4E9', alpha01));
      grad.addColorStop(0.42, hexToRgba('#FFFFFF', alpha01));
      grad.addColorStop(0.53, hexToRgba('#F7FAFC', alpha01));
      grad.addColorStop(0.68, hexToRgba('#C3CEDB', alpha01));
      grad.addColorStop(1.0, hexToRgba('#93A4B5', alpha01));
      ctx.fillStyle = grad;
      ctx.fill();
      ctx.strokeStyle = hexToRgba('#171B23', alpha01);
      ctx.lineWidth = 1.36;
      ctx.lineJoin = 'round';
      ctx.stroke();
      ctx.restore();
    }
  }

  /**
   * El Toro charging horn highlight + beveled metallic horn ghost trails (Desktop vfx.rs L2371-2401).
   */
  drawToroTrails(ctx, snap, ox, oy, viewScale) {
    if (!Array.isArray(snap.toro_trails) || snap.toro_trails.length === 0) return;
    const unit = (Number(snap.scale) || 50) / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);

    for (let i = snap.toro_trails.length - 1; i >= 0; i--) {
      const tr = snap.toro_trails[i];
      const alpha =
        tr.age !== undefined
          ? Math.max(0, (108 - Number(tr.age) * 23) / 255)
          : tr.alpha !== undefined
            ? clamp(Number(tr.alpha), 0, 1) * (108 / 255)
            : 0;
      if (alpha <= 0.01) continue;
      const owner = Number(tr.owner) || 0;
      const rgb = getTeamColors(owner, aiMask, isTeam2v2).energy;

      const corners = Array.isArray(tr.corners) ? tr.corners.map(pt).filter(Boolean) : [];
      if (corners.length === 4) {
        const [a, b, c, d] = corners;
        const angleDeg = (Math.atan2(d.y - a.y, d.x - a.x) * 180) / Math.PI;
        const midX = ((a.x + d.x) * 0.5 + (b.x + c.x) * 0.5) * 0.5;
        const midY = ((a.y + d.y) * 0.5 + (b.y + c.y) * 0.5) * 0.5;
        const hornCenter = localPt(midX, midY, angleDeg, unit, 0, -3.125);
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
          ctx.lineWidth = Math.max(0.8, 0.82 * unit * viewScale);
          ctx.lineCap = 'round';
          ctx.stroke();
        }
        ctx.restore();
        this._drawToroHorns(ctx, ox, oy, hornCenter.x, hornCenter.y, angleDeg, unit, viewScale, alpha * 0.5);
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
   * 90-degree 3-band radial radar wave cone for RC Missile (Desktop vfx.rs L2552-2635 & DefineSprite_266_rCSignal.as).
   */
  drawRemoteWaves(ctx, snap, ox, oy, viewScale, tankPoses, alpha = 0) {
    if (!Array.isArray(snap.remote_signals) || snap.remote_signals.length === 0) return;
    const unit = (Number(snap.scale) || 50) / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
    const projs = Array.isArray(snap.projectiles) ? snap.projectiles : [];

    for (const sig of snap.remote_signals) {
      const owner = Number(sig.owner) || 0;
      const rgb = getTeamColors(owner, aiMask, isTeam2v2).energy;
      const pose = tankPoses.get(owner);
      const ownerTank = tanks.find((t) => t.id === owner);
      let fromX = Number(sig.x ?? sig.source?.[0] ?? 0);
      let fromY = Number(sig.y ?? sig.source?.[1] ?? 0);
      if (pose) {
        const tankScale = Number(ownerTank?.tank_scale) || unit * 0.25;
        const ant = localPt(pose.x, pose.y, pose.angle, tankScale, -10.0, 0.0);
        fromX = ant.x;
        fromY = ant.y;
      }

      let angleRad;
      let coneRadius = 36 * unit;
      const rcProj = projs.find((p) => Number(p.owner) === owner && normalizeProjectileKey(p.kind) === 'remote');
      if (rcProj) {
        const px = rcProj.px !== undefined ? Number(rcProj.px) : Number(rcProj.x);
        const py = rcProj.py !== undefined ? Number(rcProj.py) : Number(rcProj.y);
        const tx = px + (Number(rcProj.x) - px) * alpha;
        const ty = py + (Number(rcProj.y) - py) * alpha;
        angleRad = Math.atan2(ty - fromY, tx - fromX);
        coneRadius = Math.max(
          12 * unit,
          Math.min(Number(sig.diameter || 90) * 0.55, Math.hypot(tx - fromX, ty - fromY))
        );
      } else if (sig.tx !== undefined && sig.ty !== undefined) {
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
