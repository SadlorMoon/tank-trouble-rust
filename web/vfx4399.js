// Pure 4399 v4.0 Visual Effects Engine (60/90/120Hz smooth particles, authentic 4399 shaders & declarative VFX mods)
// Strictly aligned with Desktop crates/tank_debug_app/src/render/vfx.rs.

import { getTeamColors, normalizeProjectileKey, normalizeWeaponKey } from './sprites4399.js';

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

function isColorString(v) {
  return typeof v === 'string' && v.trim().length > 0;
}

function pickColorOverride(opt, fallbackFn) {
  if (Array.isArray(opt) && opt.length > 0) {
    const valid = opt.filter(isColorString);
    if (valid.length > 0) {
      return valid[Math.floor(Math.random() * valid.length)];
    }
  } else if (isColorString(opt)) {
    return opt.trim();
  }
  return fallbackFn();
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

// Deterministic fast PRNG for per-tick laser aimer flicker, shield hex jitter, death-ray lightning & 25Hz shake
function hashRng(seed) {
  let s = (seed >>> 0) || 0x43991337;
  return () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function getEffectTick(snap) {
  if (!snap) return 0;
  if (snap.effect_tick !== undefined && snap.effect_tick !== null) {
    const et = Number(snap.effect_tick);
    if (Number.isFinite(et)) return et;
  }
  return Number(snap.tick) || 0;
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

const MAX_CLOUDS = 700;
const SOFT_AMBIENT_CLOUD_LIMIT = 600;
const MAX_DEBRIS = 160;
const MAX_SPARKS = 500;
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

function resolveTeamColors(snap, owner, aiMask, isTeam2v2) {
  let teamId = null;
  let slotName;
  if (snap) {
    if (Array.isArray(snap.tanks)) {
      for (let i = 0; i < snap.tanks.length; i++) {
        const t = snap.tanks[i];
        if (t && Number(t.id) === Number(owner)) {
          if (t.team !== undefined && t.team !== null) teamId = t.team;
          if (t.name !== undefined && t.name !== null) slotName = t.name;
          break;
        }
      }
    }
    if (slotName === undefined && Array.isArray(snap.names) && snap.names[owner] !== undefined) {
      slotName = snap.names[owner];
    }
  }
  return getTeamColors(owner, aiMask, isTeam2v2, teamId, slotName);
}

function normalizeVfxMod(raw) {
  if (!raw || typeof raw !== 'object') return null;
  const groups = {
    ...(raw.events && typeof raw.events === 'object' ? raw.events : {}),
    ...(raw.overrides && typeof raw.overrides === 'object' ? raw.overrides : {}),
  };
  for (const key of ['explosion', 'laser', 'death_ray', 'shield', 'toro', 'muzzle', 'bullet_poof']) {
    if (raw[key] && typeof raw[key] === 'object' && !groups[key]) {
      groups[key] = raw[key];
    }
  }
  const pScale = Number(raw.particle_scale);
  const sScale = Number(raw.shake_scale);
  return {
    id: raw.id || raw.name || 'custom_vfx',
    particleScale: Number.isFinite(pScale) ? clamp(pScale, 0.1, 4.0) : 1.0,
    shakeScale: Number.isFinite(sScale) ? clamp(sScale, 0.0, 4.0) : 1.0,
    explosion: groups.explosion && typeof groups.explosion === 'object' ? groups.explosion : null,
    laser: groups.laser && typeof groups.laser === 'object' ? groups.laser : null,
    deathRay: groups.death_ray && typeof groups.death_ray === 'object' ? groups.death_ray : null,
    shield: groups.shield && typeof groups.shield === 'object' ? groups.shield : null,
    toro: groups.toro && typeof groups.toro === 'object' ? groups.toro : null,
    muzzle: groups.muzzle && typeof groups.muzzle === 'object' ? groups.muzzle : null,
    bulletPoof: groups.bullet_poof && typeof groups.bullet_poof === 'object' ? groups.bullet_poof : null,
    raw,
  };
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
    this.lastEffectTick = -1;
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
    this.mod = null;
    // Cached latest-snapshot El Toro states so drawToroHighlight enforces charging-only
    // and exact ticks_left pulse even when called by unmodified web/app.js.
    this._latestToroStates = [];
    this._hasLatestToroSnap = false;
    this.cloudSpriteCache = new Map(); // `${soft?1:0}|${hex}` -> offscreen canvas
    this.deathRayTileCache = new Map(); // `${coreHex}|${waveHex}` -> 64x2 tileable linear gradient canvas
    this.shieldBaseCache = new Map(); // hex -> 128x128 baked shield disc canvas
    this.shieldWaveCache = new Map(); // phaseIdx (0..29) -> 128x128 baked shield wave canvas
  }

  /**
   * Apply a declarative VFX Mod Pack (`vfx.json`). Pass `null` to restore exact Classic 4399 defaults.
   */
  setVfxMod(modConfig) {
    this.mod = normalizeVfxMod(modConfig);
    this.cloudSpriteCache.clear();
    this.deathRayTileCache.clear();
    this.shieldBaseCache.clear();
    this.shieldWaveCache.clear();
    return Boolean(this.mod);
  }

  getVfxMod() {
    return this.mod ? this.mod.raw : null;
  }

  async loadVfxMod(url) {
    if (!url) {
      this.setVfxMod(null);
      return true;
    }
    try {
      const resp = await fetch(url, { cache: 'no-cache' });
      if (!resp.ok) {
        console.warn('[Vfx4399] Failed to fetch VFX mod:', resp.status, url);
        return false;
      }
      const cfg = await resp.json();
      this.setVfxMod(cfg);
      return true;
    } catch (err) {
      console.warn('[Vfx4399] Failed to load VFX mod:', url, err);
      return false;
    }
  }

  _scaledCount(baseCount, groupScale = 1.0) {
    const pScale = this.mod ? this.mod.particleScale : 1.0;
    const gScale = Number.isFinite(Number(groupScale)) && Number(groupScale) > 0 ? Number(groupScale) : 1.0;
    const total = baseCount * pScale * gScale;
    if (total <= 0) return 0;
    return Math.max(1, Math.round(total));
  }

  _shakeScale() {
    return this.mod ? this.mod.shakeScale : 1.0;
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
    this.lastEffectTick = -1;
    this.lastRound = -1;
    this.prevAlive.clear();
    this.prevTankPos.clear();
    this.prevToroImpacts.clear();
    this.prevLaserOwners.clear();
    this.prevBullets = [];
    this.prevProjectiles = [];
    this.prevCrates = [];
    this.prevMines = [];
    this._latestToroStates = [];
    this._hasLatestToroSnap = false;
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

  _pushCloud(x, y, vx, vy, unit, colorHex, alpha, style, sizeScale = 1.0) {
    if (this.clouds.length >= MAX_CLOUDS) return;
    const radius = (style.diameter * unit) * 0.5 * sizeScale;
    const growth = radius * style.growth;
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
      curFade: style.fadeBase - Math.random() * style.fadeRand,
      ageTicks: 0,
      color: colorHex,
      ground: style.ground,
      soft: style.soft,
      wallDamp: style.wallDamp,
    });
  }

  _burstClouds(cx, cy, unit, count, style, colorOverride = null) {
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
        colorHex = pickColorOverride(colorOverride, () => DUST_HEX);
      } else {
        const s1 = 1 + Math.floor(Math.random() * 6);
        const s2 = 1 + Math.floor(Math.random() * 6);
        px = cx + vx * s1 + unit * (Math.floor(Math.random() * 2) - 1);
        py = cy + vy * s2 + unit * (Math.floor(Math.random() * 2) - 1);
        colorHex = pickColorOverride(colorOverride, randCharcoalHex);
      }
      const alpha = 48 + Math.floor(Math.random() * 26);
      // Desktop vfx.rs:969-973: soft size jitter ONLY inside burst(), never in snort/toro_exhaust!
      const sizeScale = style.soft ? 0.48 + Math.random() * 0.73 : 1.0;
      this._pushCloud(px, py, vx, vy, unit, colorHex, alpha, style, sizeScale);
    }
  }

  _poofSmoke(cx, cy, baseVx, baseVy, unit, count, spreadScale, style) {
    const poofMod = this.mod?.bulletPoof;
    const total = this._scaledCount(count, poofMod?.count_scale ?? 1.0);
    for (let i = 0; i < total; i++) {
      if (this.clouds.length >= MAX_CLOUDS) break;
      const vx = baseVx + spreadScale * (Math.random() * 8.0 - 4.0) * unit;
      const vy = baseVy + spreadScale * (Math.random() * 8.0 - 4.0) * unit;
      const alpha = 10 + Math.floor(Math.random() * 20);
      const col = pickColorOverride(poofMod?.smoke_color, randCharcoalHex);
      this._pushCloud(cx, cy, vx, vy, unit, col, alpha, style);
    }
  }

  _pushSpark(x, y, vx, vy, radius, colorHex, baseAlpha, lifetime) {
    if (this.sparks.length >= MAX_SPARKS) return;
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

  _spawnSparks(snap, cx, cy, owner, unit, count, aiMask, isTeam2v2) {
    const teamColor = resolveTeamColors(snap, owner, aiMask, isTeam2v2).vecTurret;
    const expMod = this.mod?.explosion;
    const total = this._scaledCount(count, expMod?.count_scale ?? 1.0);
    const rot = Math.random();
    for (let i = 0; i < total; i++) {
      if (this.sparks.length >= MAX_SPARKS) break;
      const angle = Math.PI * 2 * (rot + (i + Math.random()) / total);
      const hx = Math.cos(angle);
      const hy = Math.sin(angle);
      const spd = (2.1 + Math.random() * 5.8) * unit;
      const reach = (2.0 + Math.random() * 15.0) * unit;
      const rRand = Math.random();
      const isCharcoal = i % 4 === 0;
      const isEmber = !isCharcoal && i % 7 === 0;
      const defaultCol = isCharcoal ? '#19181B' : isEmber ? '#E7953A' : teamColor;
      const col = expMod?.spark_color ? pickColorOverride(expMod.spark_color, () => defaultCol) : defaultCol;
      this._pushSpark(
        cx + hx * reach,
        cy + hy * reach,
        hx * spd,
        hy * spd,
        (0.35 + 0.98 * rRand * rRand) * unit,
        col,
        isCharcoal ? SPARK_ALPHA_CHARCOAL : isEmber ? SPARK_ALPHA_EMBER : SPARK_ALPHA_TEAM,
        9 + Math.floor(Math.random() * 11)
      );
    }
  }

  _spawnShieldImpactSparks(snap, hitX, hitY, owner, unit, aiMask, isTeam2v2) {
    const teamCol = resolveTeamColors(snap, owner, aiMask, isTeam2v2).vecTurret;
    const sparkOverride = this.mod?.shield?.impact_spark_color;
    const total = this._scaledCount(50);
    for (let s = 0; s < total; s++) {
      if (this.sparks.length >= MAX_SPARKS) break;
      const ang = Math.random() * Math.PI * 2;
      const spd = 3.0 * (0.5 + 2.0 * Math.random()) * unit;
      const vx = Math.cos(ang) * spd;
      const vy = Math.sin(ang) * spd;
      const col = pickColorOverride(sparkOverride, () => teamCol);
      this._pushSpark(
        hitX + vx,
        hitY + vy,
        vx,
        vy,
        (0.45 + 0.9 * Math.random()) * unit,
        col,
        SPARK_ALPHA_TEAM,
        18
      );
    }
  }

  _spawnTankDebris(snap, cx, cy, owner, unit, aiMask, isTeam2v2) {
    const colors = resolveTeamColors(snap, owner, aiMask, isTeam2v2);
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
    const muzMod = this.mod?.muzzle;
    this.flashes.push({
      x: cx,
      y: cy,
      muzzleAngle: angleDeg,
      radius: 3.8 * unit,
      age: 0,
      lifetime: 2.0,
    });
    const dir = localPt(0, 0, angleDeg, unit, 0, -1.5);
    const smokeCount = this._scaledCount(3);
    for (let i = 0; i < smokeCount; i++) {
      const vx = dir.x + (Math.random() * 2 - 1) * unit;
      const vy = dir.y + (Math.random() * 2 - 1) * unit;
      const col = pickColorOverride(muzMod?.smoke_color, () => '#666666');
      this._pushCloud(cx, cy, vx, vy, unit, col, 25, STYLE_MUZZLE_SMOKE);
    }
  }

  _spawnMissileLaunchSmoke(cx, cy, angleDeg, scale, unit) {
    const launchOrigin = localPt(cx, cy, angleDeg, scale, 0, -2.0 / 16.0);
    const back = localPt(0, 0, angleDeg, scale, 0, 0.1);
    const count = this._scaledCount(MISSILE_LAUNCH_CLOUDS);
    const smokeOverride = this.mod?.muzzle?.smoke_color;
    for (let i = 0; i < count; i++) {
      const k = Math.random();
      const vx = (Math.random() * 2 - 1) * unit + back.x * k;
      const vy = (Math.random() * 2 - 1) * unit + back.y * k;
      const col = pickColorOverride(smokeOverride, randLaunchSmokeHex);
      this._pushCloud(launchOrigin.x, launchOrigin.y, vx, vy, unit, col, 40, STYLE_MISSILE_LAUNCH);
    }
  }

  _updateShakeOffset(effectTick) {
    const scale = this._shakeScale();
    if (this.shake > 0 && scale > 0) {
      const shakeRng = hashRng((effectTick ^ 0xb9b3) >>> 0);
      const amp = this.shake * 0.5 * scale;
      this.shakeOffset.x = (shakeRng() * 2 - 1) * amp;
      this.shakeOffset.y = (shakeRng() * 2 - 1) * amp;
    } else {
      this.shakeOffset.x = 0;
      this.shakeOffset.y = 0;
    }
  }

  _cacheToroStates(snap) {
    this._latestToroStates = [];
    this._hasLatestToroSnap = Boolean(snap && snap.valid);
    if (!snap || !Array.isArray(snap.equipment)) return;
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
    for (const eq of snap.equipment) {
      const k = String(eq.kind || eq.type || '').toLowerCase();
      if (k !== 'el_toro' && k !== 'eltoro') continue;
      const owner = Number(eq.owner) || 0;
      const t = tanks.find((tk) => Number(tk.id) === owner);
      this._latestToroStates.push({
        owner,
        x: t ? Number(t.x) : NaN,
        y: t ? Number(t.y) : NaN,
        phase: String(eq.phase || '').toLowerCase(),
        ticksLeft: Number(eq.ticks ?? eq.ticks_left ?? 0),
      });
    }
  }

  /**
   * Consume authoritative SimEvent stream (`snap.events`) once per event_seq.
   * Returns deduplication sets so snap.explosions and fallback diffing never double-emit.
   */
  _consumeSimEvents(snap, unit, aiMask, isTeam2v2) {
    const handled = {
      killedVictims: new Set(),
      detonatedKeys: new Set(),
      shieldHits: false,
      weaponFired: false,
      bulletExpired: false,
      crates: false,
      mineSettled: false,
    };
    const events = snap?.events;
    if (!Array.isArray(events)) return handled;

    const scale = Number(snap.scale) || 50;
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];

    for (let i = 0; i < events.length; i++) {
      const ev = events[i];
      if (!ev || !ev.kind) continue;
      const kind = String(ev.kind).toLowerCase();
      const x = Number(ev.x) || 0;
      const y = Number(ev.y) || 0;

      if (kind === 'weapon_fired') {
        handled.weaponFired = true;
        const wKey = normalizeWeaponKey(ev.weapon);
        const angle = Number(ev.angle ?? ev.angle_deg ?? 0);
        if (wKey === 'homing' || wKey === 'remote') {
          const ownerTank = tanks.find((t) => Number(t.id) === Number(ev.owner));
          if (ownerTank) {
            this._spawnMissileLaunchSmoke(Number(ownerTank.x), Number(ownerTank.y), angle, scale, unit);
          } else {
            this._spawnMissileLaunchSmoke(x, y, angle, scale, unit);
          }
          this._spawnMuzzleFlash(x, y, angle, unit);
        } else if (wKey === 'bullet' || wKey === 'frag' || wKey === 'gatling' || wKey === 'laser') {
          this._spawnMuzzleFlash(x, y, angle, unit);
        }
      } else if (kind === 'bullet_expired') {
        handled.bulletExpired = true;
        // Inherit previous bullet velocity when available for authentic directional poof drift.
        let vx = 0;
        let vy = 0;
        let bestD = 12.0 * unit;
        for (let j = 0; j < this.prevBullets.length; j++) {
          const b = this.prevBullets[j];
          if (b.owner !== ev.owner) continue;
          const d = Math.hypot(b.x - x, b.y - y);
          if (d < bestD) {
            bestD = d;
            vx = b.vx;
            vy = b.vy;
          }
        }
        this._poofSmoke(x, y, vx, vy, unit, BULLET_POOF_CLOUDS, 0.5, STYLE_POOF_SMOKE);
      } else if (kind === 'crate_spawned') {
        handled.crates = true;
        this._burstClouds(x, y, unit, this._scaledCount(CRATE_PUFF_CLOUDS), STYLE_PUFF);
      } else if (kind === 'crate_landed') {
        handled.crates = true;
        this._burstClouds(x, y, unit, this._scaledCount(CRATE_DUST_CLOUDS), STYLE_LANDING);
      } else if (kind === 'mine_settled') {
        handled.mineSettled = true;
        this._burstClouds(x, y, unit, this._scaledCount(CRATE_DUST_CLOUDS / 2), STYLE_LANDING);
      } else if (kind === 'detonated') {
        const wKey = normalizeWeaponKey(ev.weapon);
        const owner = Number(ev.owner) || 0;
        const detKey = `${owner}|${Math.round(x)}|${Math.round(y)}`;
        handled.detonatedKeys.add(detKey);
        this._spawnExplosion(snap, { x, y, owner, kind: wKey || 'frag' }, unit, aiMask, isTeam2v2);
      } else if (kind === 'shield_hit') {
        handled.shieldHits = true;
        this._spawnShieldImpactSparks(snap, x, y, Number(ev.owner) || 0, unit, aiMask, isTeam2v2);
      } else if (kind === 'kill') {
        const victim = Number(ev.victim);
        if (Number.isFinite(victim)) {
          handled.killedVictims.add(victim);
          const victimTank = tanks.find((t) => Number(t.id) === victim);
          const kx = victimTank ? Number(victimTank.x) : x;
          const ky = victimTank ? Number(victimTank.y) : y;
          this._spawnExplosion(snap, { x: kx, y: ky, owner: victim, kind: 'tank' }, unit, aiMask, isTeam2v2);
        }
      }
      // Note: `crate_picked` intentionally emits NO extra puff (matches Desktop & original 4399).
    }

    return handled;
  }

  update(dtSec, snap, paused = false) {
    const dt = Math.min(0.08, Math.max(0, Number(dtSec) || 0));

    // Check round/seek resets even while paused or frozen so replay scrubbing stays clean.
    if (snap && snap.valid) {
      this._cacheToroStates(snap);
      const round = Number(snap.round) || 0;
      const tick = Number(snap.tick) || 0;
      if (this.lastRound !== -1 && (round !== this.lastRound || tick < this.lastTick - 2)) {
        this.reset();
        this._cacheToroStates(snap);
      }
      this.lastRound = round;
    }

    // Strictly freeze all particle physics, animations & camera shake when paused or snap.frozen!
    const isFrozen = Boolean(paused || snap?.frozen);
    if (isFrozen) {
      return;
    }

    this.timeSec += dt;
    const dtTicks = dt * 25.0; // Normalized to 25Hz 4399 simulation units

    // 1. Advance existing particles FIRST (matching Desktop vfx.rs:778-793) so newly spawned
    //    poof clouds (alpha 10..29) and short flashes (lifetime 2) always render their birth frame!
    const damp93 = Math.pow(0.93, dtTicks);
    const damp97 = Math.pow(0.97, dtTicks);
    const damp89 = Math.pow(0.89, dtTicks);

    for (let i = this.clouds.length - 1; i >= 0; i--) {
      const c = this.clouds[i];
      const damp = c.damping === 0.93 ? damp93 : Math.pow(c.damping, dtTicks);
      const prevIntTick = Math.floor(c.ageTicks);
      c.ageTicks += dtTicks;
      const curIntTick = Math.floor(c.ageTicks);
      // 25Hz tick-paced fade rate re-sampling for identical fade curves at 25/60/120Hz
      if (curIntTick > prevIntTick) {
        c.curFade = c.fadeBase - Math.random() * c.fadeRand;
      }
      c.radius += c.growth * dtTicks;
      c.alpha -= c.curFade * dtTicks;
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

        // Swept sub-step corner wall collision (matching Desktop vfx.rs:212-234)
        const dx = d.vx * dtTicks;
        const dy = d.vy * dtTicks;
        const dAngle = d.spin * 0.97 * dtTicks;
        const nx = d.x + dx;
        const ny = d.y + dy;
        const nAngle = d.angle + dAngle;
        let hit = false;
        if (snap && snap.walls && snap.walls.length > 0) {
          const travel = Math.hypot(dx, dy) / Math.max(0.01, d.unit);
          const spinTravel = Math.abs((dAngle * Math.PI) / 180) * 7.0;
          const steps = Math.max(1, Math.min(32, Math.ceil(2.0 * (travel + spinTravel))));
          for (let step = 1; step <= steps; step++) {
            const frac = step / steps;
            const px = d.x + dx * frac;
            const py = d.y + dy * frac;
            const pa = d.angle + dAngle * frac;
            for (let k = 0; k < d.corners.length; k++) {
              const cp = localPt(px, py, pa, d.unit, d.corners[k].x, d.corners[k].y);
              if (this._hitWall(snap, cp.x, cp.y)) {
                hit = true;
                break;
              }
            }
            if (hit) break;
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

    // 2. Consume authoritative SimEvents / explosions & emit new tick trails + update 25Hz shake
    let activeSimTicks = 0;
    let shakeChanged = false;
    let effectTick = this.lastEffectTick >= 0 ? this.lastEffectTick : 0;

    if (snap && snap.valid) {
      const tick = Number(snap.tick) || 0;
      effectTick = getEffectTick(snap);
      const unit = (Number(snap.scale) || 50) / 50.0;
      const aiMask = Number(snap.ai_mask) || 0;
      const isTeam2v2 = Boolean(snap.team_2v2);

      const oldShake = this.shake;
      const hasAuthoritativeEvents = Array.isArray(snap.events);
      const seq = snap.event_seq;
      const isNewSeq = seq === undefined || seq === null ? tick !== this.lastTick : seq !== this.lastEventSeq;

      let eventHandled = {
        killedVictims: new Set(),
        detonatedKeys: new Set(),
        shieldHits: false,
        weaponFired: false,
        bulletExpired: false,
        crates: false,
        mineSettled: false,
      };

      if (tick !== this.lastTick) {
        activeSimTicks = this.lastEffectTick >= 0 ? Math.max(0, effectTick - this.lastEffectTick) : 0;
        if (activeSimTicks === 0 && this.lastTick >= 0 && tick > this.lastTick) {
          activeSimTicks = tick - this.lastTick;
        }
        // Deterministic 25Hz shake decay matching Desktop vfx.rs:789
        if (activeSimTicks > 0 && this.shake > 0) {
          this.shake = Math.max(0, this.shake - 0.5 * activeSimTicks);
        }
      }

      if (isNewSeq) {
        if (seq !== undefined && seq !== null) this.lastEventSeq = seq;
        if (hasAuthoritativeEvents) {
          eventHandled = this._consumeSimEvents(snap, unit, aiMask, isTeam2v2);
        }
        if (Array.isArray(snap.explosions)) {
          for (const ex of snap.explosions) {
            const exKind = String(ex.kind || 'tank').toLowerCase();
            if (exKind.includes('tank') && eventHandled.killedVictims.has(Number(ex.owner))) {
              continue;
            }
            if (exKind.includes('frag') || exKind.includes('mine')) {
              const detKey = `${Number(ex.owner) || 0}|${Math.round(Number(ex.x) || 0)}|${Math.round(Number(ex.y) || 0)}`;
              if (eventHandled.detonatedKeys.has(detKey)) continue;
            }
            this._spawnExplosion(snap, ex, unit, aiMask, isTeam2v2);
          }
        }
      }

      // Per-tick trails & fallback transitions
      if (tick !== this.lastTick) {
        const elapsed = this.lastTick >= 0 ? Math.max(1, tick - this.lastTick) : 0;
        this.lastTick = tick;
        this.lastEffectTick = effectTick;
        this._emitTickTrails(snap, unit, aiMask, isTeam2v2, elapsed, hasAuthoritativeEvents, eventHandled);
      }

      if (this.shake !== oldShake) {
        shakeChanged = true;
      }
      // Update shake offset ONCE per simulation tick (or new kick) using deterministic hash(effectTick ^ 0xB9B3)
      if (activeSimTicks > 0 || shakeChanged) {
        this._updateShakeOffset(effectTick);
      }
    } else if (this.shake > 0) {
      // Fallback decay if no snapshot is active
      this.shake = Math.max(0, this.shake - 0.5 * dtTicks);
      if (this.shake <= 0) {
        this.shakeOffset.x = 0;
        this.shakeOffset.y = 0;
      }
    }
  }

  _emitTickTrails(
    snap,
    unit,
    aiMask,
    isTeam2v2 = false,
    elapsed = 1,
    hasAuthoritativeEvents = false,
    eventHandled = null
  ) {
    const scale = Number(snap.scale) || 50;
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
    const killedPositions = [];

    // 1. Track tank deaths
    for (const t of tanks) {
      const wasAlive = this.prevAlive.get(t.id);
      this.prevAlive.set(t.id, Boolean(t.alive));
      if (wasAlive === true && !t.alive) {
        killedPositions.push({ x: Number(t.x), y: Number(t.y) });
        const handledByEvent = eventHandled && eventHandled.killedVictims.has(Number(t.id));
        const hasExplicit =
          handledByEvent ||
          (Array.isArray(snap.explosions) &&
            snap.explosions.some((e) => Number(e.owner) === Number(t.id) && String(e.kind).toLowerCase().includes('tank')));
        if (!hasExplicit) {
          this._spawnExplosion(snap, { x: t.x, y: t.y, owner: t.id, kind: 'tank' }, unit, aiMask, isTeam2v2);
        }
      }
    }
    const nearKill = (x, y) => killedPositions.some((kp) => Math.hypot(x - kp.x, y - kp.y) <= 28.0 * unit);

    // 2. Crate spawn puff & landing dust (NO extra pickup puff — matches Desktop & original 4399!)
    const curCrates = Array.isArray(snap.crates) ? snap.crates : [];
    if (elapsed > 0 && !hasAuthoritativeEvents) {
      for (const c of curCrates) {
        const old = this.prevCrates.find(
          (o) => Math.hypot(o.x - c.x, o.y - c.y) < 2.0 * unit && Math.abs((o.angle ?? 0) - (c.angle ?? 0)) < 2
        );
        const nowLanded = c.landed !== undefined ? Boolean(c.landed) : Number(c.scale) >= 0.96;
        const wasLanded = old ? (old.landed !== undefined ? Boolean(old.landed) : Number(old.scale) >= 0.96) : false;
        if (!old) {
          this._burstClouds(Number(c.x), Number(c.y), unit, this._scaledCount(CRATE_PUFF_CLOUDS), STYLE_PUFF);
        }
        if (nowLanded && !wasLanded) {
          this._burstClouds(Number(c.x), Number(c.y), unit, this._scaledCount(CRATE_DUST_CLOUDS), STYLE_LANDING);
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

    // 3. Mine landing dust (10 ground clouds) — fallback when snap.events absent
    const curMines = Array.isArray(snap.mines) ? snap.mines : [];
    if (elapsed > 0 && !hasAuthoritativeEvents) {
      for (const m of curMines) {
        if (!m.settled) continue;
        const wasSettled = this.prevMines.some(
          (o) => o.owner === m.owner && Math.hypot(o.x - m.x, o.y - m.y) <= 4.0 * unit && o.settled
        );
        if (!wasSettled) {
          this._burstClouds(Number(m.x), Number(m.y), unit, this._scaledCount(CRATE_DUST_CLOUDS / 2), STYLE_LANDING);
        }
      }
    }
    this.prevMines = curMines.map((m) => ({
      owner: m.owner,
      x: Number(m.x),
      y: Number(m.y),
      settled: Boolean(m.settled),
    }));

    // 4. Standard bullet expiry poofs & muzzle flashes (fallback when snap.events absent)
    const curBullets = Array.isArray(snap.bullets) ? snap.bullets : [];
    if (elapsed > 0 && !hasAuthoritativeEvents) {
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

    // 4.5. Newly fired lasers -> muzzle flash (fallback when snap.events absent)
    const curLasers = Array.isArray(snap.lasers) ? snap.lasers : [];
    const curLaserOwners = new Set();
    for (const beam of curLasers) {
      const owner = Number(beam.owner) || 0;
      const pts = Array.isArray(beam.points) ? beam.points : [];
      if (pts.length === 0) continue;
      curLaserOwners.add(owner);
      if (elapsed > 0 && !hasAuthoritativeEvents && !this.prevLaserOwners.has(owner)) {
        const ownerTank = tanks.find((t) => t.id === owner);
        const first = pt(pts[0]);
        if (ownerTank && first) {
          this._spawnMuzzleFlash(first.x, first.y, Number(ownerTank.angle), unit);
        }
      }
    }
    this.prevLaserOwners = curLaserOwners;

    // 5. Special projectiles:
    //    - Fallback launch smoke & muzzle flashes when snap.events absent
    //    - Expired Homing & RC Missile poof smoke (20 POOF_SMOKE clouds, Desktop vfx.rs:1030-1063!)
    //    - Expired Gatling round poof smoke (10 GATLING_POOF clouds)
    //    - Continuous Gatling & Homing tail sparks + 5-cloud missile exhaust
    const curProjs = Array.isArray(snap.projectiles) ? snap.projectiles : [];
    if (elapsed > 0) {
      if (!hasAuthoritativeEvents) {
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
          const ownerTank = tanks.find((t) => t.id === p.owner && t.alive);
          if (!ownerTank) continue;
          const muzzle = localPt(Number(ownerTank.x), Number(ownerTank.y), Number(ownerTank.angle), scale, 0, -4.5 / 16.0);
          if (Math.hypot(px - muzzle.x, py - muzzle.y) <= (spd + 2.5 * unit) * elapsed) {
            if (kind === 'homing' || kind === 'remote') {
              this._spawnMissileLaunchSmoke(Number(ownerTank.x), Number(ownerTank.y), Number(ownerTank.angle), scale, unit);
            }
            this._spawnMuzzleFlash(muzzle.x, muzzle.y, Number(ownerTank.angle), unit);
          }
        }
      }

      // Expired Homing & RC Missiles (Desktop vfx.rs:1030-1063):
      // If vanished without killing a tank -> 20 POOF_SMOKE clouds (spread 0.5, inheriting velocity)!
      // If vanished with a tank kill -> missile impact explosion (if not already emitted via snap.explosions).
      for (const old of this.prevProjectiles) {
        if (old.kind !== 'homing' && old.kind !== 'remote') continue;
        const stillPresent = curProjs.some(
          (p) => Number(p.owner) === Number(old.owner) && normalizeProjectileKey(p.kind) === old.kind
        );
        if (stillPresent) continue;
        if (killedPositions.length > 0) {
          const alreadyExploded =
            Array.isArray(snap.explosions) &&
            snap.explosions.some((e) => {
              const ek = String(e.kind || '').toLowerCase();
              return (
                (ek.includes('missile') || ek.includes('homing') || ek.includes('remote')) &&
                Number(e.owner) === Number(old.owner)
              );
            });
          if (!alreadyExploded) {
            this._spawnExplosion(
              snap,
              { x: old.x, y: old.y, owner: old.owner, kind: old.kind },
              unit,
              aiMask,
              isTeam2v2
            );
          }
        } else {
          this._poofSmoke(old.x, old.y, old.vx, old.vy, unit, BULLET_POOF_CLOUDS, 0.5, STYLE_POOF_SMOKE);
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
      const col = useTeam ? resolveTeamColors(snap, proj.owner, aiMask, isTeam2v2).vecTurret : '#E7953A';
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
    const missileSmokeCount = this._scaledCount(MISSILE_SMOKE_CLOUDS);
    for (const proj of curProjs) {
      const kind = normalizeProjectileKey(proj.kind);
      if (kind !== 'homing' && kind !== 'remote') continue;
      const px = Number(proj.x);
      const py = Number(proj.y);
      const pvx = proj.vx !== undefined ? Number(proj.vx) : px - (proj.px !== undefined ? Number(proj.px) : px);
      const pvy = proj.vy !== undefined ? Number(proj.vy) : py - (proj.py !== undefined ? Number(proj.py) : py);
      const backwards = localPt(0, 0, Number(proj.angle) || 0, unit, 0, 8.0);
      for (let m = 0; m < missileSmokeCount; m++) {
        if (this.clouds.length >= MAX_CLOUDS) break;
        const targetTint =
          kind === 'homing' &&
          proj.locked &&
          proj.target !== null &&
          proj.target !== undefined &&
          Math.random() > 0.5;
        const colorHex = targetTint
          ? resolveTeamColors(snap, proj.target, aiMask, isTeam2v2).vecTurret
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

    // 6. El Toro snorts (15/tick), dual-layer running exhaust, horn deflection sparks,
    //    fallback shield impact sparks (50 sparks!), AND tank tread dust + kicked pebbles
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
              const teamCol = resolveTeamColors(snap, owner, aiMask, isTeam2v2).vecTurret;
              const sparkCount = this._scaledCount(10 * hitsNow);
              for (let s = 0; s < sparkCount; s++) {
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
        } else if (k === 'shield' && elapsed > 0 && !hasAuthoritativeEvents) {
          // Fallback when snap.events absent: full 50 team-colored diamond sparks on shield impact (age === 0)
          const owner = Number(eq.owner) || 0;
          const rawImpacts = Array.isArray(eq.impacts) ? eq.impacts : [];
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
            this._spawnShieldImpactSparks(snap, hitX, hitY, owner, unit, aiMask, isTeam2v2);
          }
        }
      }
    }
    this.prevToroImpacts = curToroImpacts;

    const toroMod = this.mod?.toro;
    const toroOuterHex = Array.isArray(toroMod?.exhaust_color)
      ? (isColorString(toroMod.exhaust_color[0]) ? toroMod.exhaust_color[0] : '#7898B5')
      : isColorString(toroMod?.exhaust_color)
        ? toroMod.exhaust_color
        : '#7898B5';
    const toroInnerHex = Array.isArray(toroMod?.exhaust_color) && isColorString(toroMod.exhaust_color[1])
      ? toroMod.exhaust_color[1]
      : '#FFFFFF';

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
        // Desktop vfx.rs L1593-1620: dual-layer steel-blue #7898B5 (7.0) + white (3.6) running exhaust
        const strong = ticksLeft % 3 === 0;
        const alpha = strong ? 66 : 30;
        for (const side of [-1, 1]) {
          const p0 = localPt(tx, ty, ang, unit, 5.9 * side, 10.4);
          const v0 = localPt(0, 0, ang, unit, side, 4.8);
          const vx = v0.x + (Math.random() * 2 - 1) * 0.7 * unit;
          const vy = v0.y + (Math.random() * 2 - 1) * 0.7 * unit;
          this._pushCloud(p0.x, p0.y, vx, vy, unit, toroOuterHex, alpha, STYLE_TORO_EXHAUST);
          this._pushCloud(p0.x, p0.y, vx, vy, unit, toroInnerHex, alpha, { ...STYLE_TORO_EXHAUST, diameter: 3.6 });
        }
        this.prevTankPos.set(t.id, { x: tx, y: ty });
        continue;
      }

      if (toro && phaseStr.includes('charg') && ticksLeft > ELTORO_CHARGE_TIME - TORO_SNORT_TICKS) {
        // Desktop vfx.rs L1410-1420 & L1571-1591: 15 soft snort clouds (exact diameter 6.0) for first 5 charging ticks
        let snortCenter = localPt(tx, ty, ang, unit, 0, -10.5);
        if (Array.isArray(toro.horns) && toro.horns.length === 2) {
          const h0 = pt(toro.horns[0]);
          const h1 = pt(toro.horns[1]);
          if (h0 && h1) snortCenter = { x: (h0.x + h1.x) * 0.5, y: (h0.y + h1.y) * 0.5 };
        }
        const snortTurnDeg = (0.9 * 180) / Math.PI;
        const snortCount = this._scaledCount(TORO_SNORTS);
        for (let s = 0; s < snortCount; s++) {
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
      // Gentle mobile safety valve ONLY if clouds exceed 600 (never slashes 5-8P matches prematurely).
      const prevPos = this.prevTankPos.get(t.id);
      if (elapsed > 0 && prevPos) {
        const mx = tx - prevPos.x;
        const my = ty - prevPos.y;
        const mLen = Math.hypot(mx, my);
        if (mLen > 0.05 * unit && mLen < 18 * unit) {
          const bx = (-3.0 * unit * mx) / mLen;
          const by = (-3.0 * unit * my) / mLen;
          if (this.clouds.length < SOFT_AMBIENT_CLOUD_LIMIT) {
            for (const side of [-1, 1]) {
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
          if (Math.random() > 0.3) {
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

  _spawnExplosion(snap, ex, unit, aiMask, isTeam2v2 = false) {
    const x = Number(ex.x) || 0;
    const y = Number(ex.y) || 0;
    const owner = Number(ex.owner) || 0;
    const kind = String(ex.kind || 'tank').toLowerCase();
    const expMod = this.mod?.explosion;
    const expCountScale = expMod?.count_scale ?? 1.0;

    if (kind.includes('gatling')) {
      this._poofSmoke(x, y, 0, 0, unit, GATLING_POOF_CLOUDS, 0.25, STYLE_GATLING_POOF);
      return;
    }

    if (kind.includes('poof') || kind.includes('bullet')) {
      this._poofSmoke(x, y, 0, 0, unit, BULLET_POOF_CLOUDS, 0.5, STYLE_POOF_SMOKE);
      return;
    }

    if (kind.includes('crate_land') || kind.includes('landing')) {
      this._burstClouds(x, y, unit, this._scaledCount(CRATE_DUST_CLOUDS), STYLE_LANDING);
      return;
    }

    if (kind.includes('crate')) {
      this._burstClouds(x, y, unit, this._scaledCount(CRATE_PUFF_CLOUDS), STYLE_PUFF);
      return;
    }

    const isTank = kind.includes('tank');
    const isFragOrMine = kind.includes('frag') || kind.includes('mine');
    const isMissile = kind.includes('missile') || kind.includes('homing') || kind.includes('remote');

    if (isTank) {
      this._burstClouds(
        x,
        y,
        unit,
        this._scaledCount(TANK_SMOKE_CLOUDS, expCountScale),
        STYLE_EXPLOSION,
        expMod?.smoke_colors
      );
      this._spawnTankDebris(snap, x, y, owner, unit, aiMask, isTeam2v2);
      this.shake = Math.min(8.0, this.shake + 7.0);
    } else if (isFragOrMine) {
      this._burstClouds(
        x,
        y,
        unit,
        this._scaledCount(FRAG_SMOKE_CLOUDS, expCountScale),
        STYLE_FRAG_SMOKE,
        expMod?.smoke_colors
      );
      this._spawnSparks(snap, x, y, owner, unit, 40, aiMask, isTeam2v2);
      this.flashes.push({ x, y, muzzleAngle: null, radius: 5.2 * unit, age: 0, lifetime: 3.0 });
      this.shake = Math.min(8.0, this.shake + 7.0);
    } else if (isMissile) {
      this._burstClouds(
        x,
        y,
        unit,
        this._scaledCount(MISSILE_IMPACT_CLOUDS, expCountScale),
        STYLE_FRAG_SMOKE,
        expMod?.smoke_colors
      );
      this._spawnSparks(snap, x, y, owner, unit, 16, aiMask, isTeam2v2);
      this.flashes.push({ x, y, muzzleAngle: null, radius: 5.2 * unit, age: 0, lifetime: 3.0 });
      this.shake = Math.min(8.0, this.shake + 7.0);
    } else {
      this._burstClouds(
        x,
        y,
        unit,
        this._scaledCount(FRAG_SMOKE_CLOUDS, expCountScale),
        STYLE_FRAG_SMOKE,
        expMod?.smoke_colors
      );
      this._spawnSparks(snap, x, y, owner, unit, 12, aiMask, isTeam2v2);
      this.flashes.push({ x, y, muzzleAngle: null, radius: 5.2 * unit, age: 0, lifetime: 3.0 });
      this.shake = Math.min(8.0, this.shake + 3.0);
    }
  }

  /**
   * Deterministic physical-pixel camera shake matching Desktop vfx.rs:850-856.
   */
  getShakePhysicalPixels(viewScale, dpr = (typeof window !== 'undefined' && window.devicePixelRatio) || 1) {
    const effDpr = Math.max(0.5, Number(dpr) || 1);
    const physScale = viewScale * effDpr;
    return {
      x: Math.round(this.shakeOffset.x * physScale),
      y: Math.round(this.shakeOffset.y * physScale),
    };
  }

  /**
   * Logical CSS-pixel camera shake derived cleanly from snapped physical pixels (phys / dpr),
   * eliminating sub-pixel drift between cached arena bitmap and entity draw layers.
   */
  getShakePixels(viewScale, dpr = (typeof window !== 'undefined' && window.devicePixelRatio) || 1) {
    const effDpr = Math.max(0.5, Number(dpr) || 1);
    const phys = this.getShakePhysicalPixels(viewScale, effDpr);
    return {
      x: phys.x / effDpr,
      y: phys.y / effDpr,
    };
  }

  drawGroundClouds(ctx, ox, oy, viewScale) {
    this._drawClouds(ctx, ox, oy, viewScale, true);
  }

  drawAirParticles(ctx, ox, oy, viewScale) {
    this._drawClouds(ctx, ox, oy, viewScale, false);

    // Authentic 4-point velocity-aligned diamond sparks with motion tails (Desktop vfx.rs L1717-1752)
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
    const muzzleStarCol = isColorString(this.mod?.muzzle?.flash_color) ? this.mod.muzzle.flash_color : '#FFAE39';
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
      ctx.fillStyle = muzzleStarCol;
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
    const rawCols = this.mod?.explosion?.flash_colors;
    const f0 = Array.isArray(rawCols) && isColorString(rawCols[0]) ? rawCols[0] : '#FFFFFF';
    const f1 = Array.isArray(rawCols) && isColorString(rawCols[1]) ? rawCols[1] : '#FFEDCC';
    const f2 = Array.isArray(rawCols) && isColorString(rawCols[2]) ? rawCols[2] : '#FFBD79';
    const f3 = Array.isArray(rawCols) && isColorString(rawCols[3]) ? rawCols[3] : '#EE6540';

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
      grad.addColorStop(0.0, hexToRgba(f0, alpha));
      grad.addColorStop(0.22, hexToRgba(f1, alpha));
      grad.addColorStop(0.45, hexToRgba(f2, alpha * 0.5));
      grad.addColorStop(0.69, hexToRgba(f3, alpha * 0.2));
      grad.addColorStop(1.0, hexToRgba(f3, 0));
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(sx, sy, sr, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    }
  }

  /**
   * Dotted laser aimer flicker matching Desktop render/vfx.rs aimers() with smooth muzzle interpolation
   * and effect_tick seeding (cleanly frozen on round-end freeze frames!).
   */
  drawAimers(ctx, snap, ox, oy, viewScale, tankPoses = null) {
    if (!Array.isArray(snap.aimers) || snap.aimers.length === 0) return;
    const unit = (Number(snap.scale) || 50) / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);
    const tick = getEffectTick(snap);
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
    const laserMod = this.mod?.laser;
    const wScale = Number.isFinite(Number(laserMod?.width_scale)) && Number(laserMod?.width_scale) > 0
      ? Number(laserMod.width_scale)
      : 1.0;

    for (const aim of snap.aimers) {
      const pts = Array.isArray(aim.points) ? aim.points.map(pt).filter(Boolean) : [];
      if (pts.length < 2) continue;
      const owner = Number(aim.owner) || 0;
      if (tankPoses && tankPoses.has(owner)) {
        const tank = tanks.find((t) => t.id === owner);
        const pose = tankPoses.get(owner);
        if (tank && pose) {
          const offX = pts[0].x - Number(tank.x);
          const offY = pts[0].y - Number(tank.y);
          pts[0] = localPt(pose.x, pose.y, pose.angle - Number(tank.angle), 1.0, offX, offY);
        }
      }
      const coreColor = isColorString(laserMod?.core_color)
        ? laserMod.core_color
        : resolveTeamColors(snap, owner, aiMask, isTeam2v2).vecTurret;
      const glowStroke = isColorString(laserMod?.glow_color)
        ? hexToRgba(laserMod.glow_color, 0.45)
        : 'rgba(0,0,0,0.36)';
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

      ctx.strokeStyle = glowStroke;
      ctx.lineWidth = Math.max(2.3, 2.7 * unit) * wScale * viewScale;
      ctx.stroke();

      ctx.strokeStyle = coreColor;
      ctx.lineWidth = Math.max(1.5, 1.75 * unit) * wScale * viewScale;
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
    const laserMod = this.mod?.laser;
    const wScale = Number.isFinite(Number(laserMod?.width_scale)) && Number(laserMod?.width_scale) > 0
      ? Number(laserMod.width_scale)
      : 1.0;

    for (const beam of snap.lasers) {
      const pts = Array.isArray(beam.points) ? beam.points.map(pt).filter(Boolean) : [];
      if (pts.length < 2) continue;
      const owner = Number(beam.owner) || 0;
      const coreColor = isColorString(laserMod?.core_color)
        ? laserMod.core_color
        : resolveTeamColors(snap, owner, aiMask, isTeam2v2).vecTurret;
      const glowStroke = isColorString(laserMod?.glow_color)
        ? hexToRgba(laserMod.glow_color, 0.45)
        : 'rgba(0,0,0,0.298)'; // 76 / 255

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

      ctx.strokeStyle = glowStroke;
      ctx.lineWidth = Math.max(2.6, 3.2 * unit) * wScale * viewScale;
      ctx.stroke();

      ctx.strokeStyle = coreColor;
      ctx.lineWidth = Math.max(1.8, 2.2 * unit) * wScale * viewScale;
      ctx.stroke();
      ctx.restore();
    }
  }

  _getDeathRayWaveTile(coreHex, waveHex) {
    const key = `${coreHex}|${waveHex}`;
    let tile = this.deathRayTileCache.get(key);
    if (tile) return tile;
    if (this.deathRayTileCache.size > 32) this.deathRayTileCache.clear();
    tile = document.createElement('canvas');
    tile.width = 64;
    tile.height = 2;
    const tctx = tile.getContext('2d');
    const grad = tctx.createLinearGradient(0, 0, 64, 0);
    grad.addColorStop(0.0, hexToRgba(coreHex, 235 / 255));
    grad.addColorStop(0.5, hexToRgba(waveHex, 235 / 255));
    grad.addColorStop(1.0, hexToRgba(coreHex, 235 / 255));
    tctx.fillStyle = grad;
    tctx.fillRect(0, 0, 64, 2);
    this.deathRayTileCache.set(key, tile);
    return tile;
  }

  /**
   * 100% Authentic 4399 Flash Death Ray ("死线" — exact port of Desktop render/vfx.rs L2403-2550
   * & DefineSprite_215_deathRay.as L230-413), seeded with effect_tick for crisp freeze-frame parity.
   */
  drawDeathRays(ctx, snap, ox, oy, viewScale, alpha = 0) {
    if (!Array.isArray(snap.death_rays) || snap.death_rays.length === 0) return;
    const unit = (Number(snap.scale) || 50) / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);
    const tick = getEffectTick(snap);
    const walls = Array.isArray(snap.walls) ? snap.walls : [];
    const drMod = this.mod?.deathRay;
    const coreHex = isColorString(drMod?.core_color) ? drMod.core_color : '#FFFFFF';
    const effAlpha = snap.frozen ? 0 : alpha;

    for (const ray of snap.death_rays) {
      const owner = Number(ray.owner) || 0;
      const teamRgb = resolveTeamColors(snap, owner, aiMask, isTeam2v2).energy;
      const rgb = isColorString(drMod?.wave_color) ? drMod.wave_color : teamRgb;
      const boltRgb = isColorString(drMod?.lightning_color) ? drMod.lightning_color : rgb;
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
        const coreGrad = ctx.createRadialGradient(sx0, sy0, 0, sx0, sy0, outer);
        coreGrad.addColorStop(0.0, hexToRgba(coreHex, 1));
        coreGrad.addColorStop(0.38, hexToRgba(coreHex, 245 / 255));
        coreGrad.addColorStop(0.60, hexToRgba(rgb, 235 / 255));
        coreGrad.addColorStop(0.82, hexToRgba(rgb, 130 / 255));
        coreGrad.addColorStop(1.0, hexToRgba(rgb, 0));
        ctx.fillStyle = coreGrad;
        ctx.beginPath();
        ctx.arc(sx0, sy0, outer, 0, Math.PI * 2);
        ctx.fill();

        const ringAlpha = clamp(((150 + 95 * chargeProgress) * (1.0 - 0.35 * pulse)) / 100, 0, 1);
        const ringR = baseR * (1.1 + 0.85 * (1.0 - pulse));
        const ringGrad = ctx.createRadialGradient(sx0, sy0, 0, sx0, sy0, ringR);
        ringGrad.addColorStop(0.0, hexToRgba(coreHex, 0));
        ringGrad.addColorStop(0.64, hexToRgba(coreHex, ringAlpha));
        ringGrad.addColorStop(0.80, hexToRgba(rgb, ringAlpha * 0.5));
        ringGrad.addColorStop(1.0, hexToRgba(rgb, 0));
        ctx.fillStyle = ringGrad;
        ctx.beginPath();
        ctx.arc(sx0, sy0, ringR, 0, Math.PI * 2);
        ctx.fill();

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
            ctx.strokeStyle = hexToRgba(boltRgb, 175 / 255);
            ctx.lineWidth = Math.max(1.1, 1.35 * unit) * viewScale;
            ctx.stroke();
            ctx.strokeStyle = hexToRgba(coreHex, 220 / 255);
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

      const smoothActive = Math.max(0, activeLeft - effAlpha);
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

      ctx.strokeStyle = hexToRgba(rgb, 65 / 255);
      ctx.lineWidth = (widthWorld + 2.8 * unit) * viewScale;
      ctx.stroke();

      ctx.strokeStyle = `rgba(37,35,51,${(222 / 255).toFixed(3)})`;
      ctx.lineWidth = (widthWorld + 0.75 * unit) * viewScale;
      ctx.stroke();

      ctx.strokeStyle = hexToRgba(rgb, 235 / 255);
      ctx.lineWidth = width;
      ctx.stroke();

      const dx = pts[1].x - pts[0].x;
      const dy = pts[1].y - pts[0].y;
      const segLen = Math.hypot(dx, dy);
      if (segLen <= 1e-6) {
        ctx.strokeStyle = coreHex;
        ctx.lineWidth = width * 0.5;
        ctx.stroke();
      } else {
        const hx = dx / segLen;
        const hy = dy / segLen;
        const periodPx = Math.max(8, 55.0 * unit * viewScale);
        const scrollPx = smoothActive * 5.5 * unit * viewScale;
        const tile = this._getDeathRayWaveTile(coreHex, rgb);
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
          const totalPx = Math.max(periodPx, segLen * viewScale);
          const reps = Math.max(1, Math.min(24, Math.ceil(totalPx / periodPx)));
          const gradLen = reps * periodPx;
          const phaseFrac = (((scrollPx * dir) % periodPx) + periodPx) % periodPx;
          const g0x = sx0 - hx * phaseFrac;
          const g0y = sy0 - hy * phaseFrac;
          const g = ctx.createLinearGradient(g0x, g0y, g0x + hx * gradLen, g0y + hy * gradLen);
          for (let r = 0; r < reps; r++) {
            const t0 = r / reps;
            const tm = (r + 0.5) / reps;
            g.addColorStop(clamp(t0, 0, 1), hexToRgba(coreHex, 235 / 255));
            g.addColorStop(clamp(tm, 0, 1), hexToRgba(rgb, 235 / 255));
            if (r === reps - 1) g.addColorStop(1, hexToRgba(coreHex, 235 / 255));
          }
          ctx.strokeStyle = g;
          ctx.lineWidth = strokeW;
          ctx.stroke();
        }
      }

      // 8-Segment Wall-Piercing Jagged Lightning Arcs (seeded with effect_tick!)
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
              ctx.strokeStyle = hexToRgba(boltRgb, 175 / 255);
              ctx.lineWidth = Math.max(1.2, 1.5 * unit) * viewScale;
              ctx.stroke();
              ctx.strokeStyle = hexToRgba(coreHex, 215 / 255);
              ctx.lineWidth = Math.max(0.65, 0.75 * unit) * viewScale;
              ctx.stroke();
            }
          }
        }
      }
      ctx.restore();
    }
  }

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
    const tick = getEffectTick(snap);
    const shMod = this.mod?.shield;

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

      const colors = resolveTeamColors(snap, owner, aiMask, isTeam2v2);
      const tint = isColorString(shMod?.tint_override) ? shMod.tint_override : colors.vecTurret;
      const hexTint = isColorString(shMod?.hex_color) ? shMod.hex_color : tint;
      const hexStroke = isColorString(shMod?.hex_color) ? shMod.hex_color : '#FFFFFF';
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

      // 1. Hit-only jittering hexagonal ripple grid in WORLD SPACE (never slides during camera shake!)
      if (activeImpacts.length > 0) {
        this._drawShieldHexGrid(
          ctx,
          ox,
          oy,
          cx,
          cy,
          radius,
          unit,
          viewScale,
          hexTint,
          hexStroke,
          strength,
          tick,
          activeImpacts
        );
      }

      // 2 & 3. Baked offscreen shield base disc & expanding internal wave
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

  /**
   * World-space hex lattice (matching Desktop render/vfx.rs:2264-2343).
   * Lattice coordinates are anchored to arena world space before ox/oy shake translation.
   */
  _drawShieldHexGrid(ctx, ox, oy, cx, cy, radius, unit, viewScale, fillHex, strokeHex, strength, tick, activeImpacts) {
    const hexSize = 13.5 * unit;
    if (hexSize <= 1.0 || radius <= 2.0) return;
    const rowStep = hexSize * 0.85;
    const minRow = Math.floor((cy - radius) / rowStep) - 1;
    const maxRow = Math.ceil((cy + radius) / rowStep) + 1;
    const minCol = Math.floor((cx - radius) / hexSize) - 1;
    const maxCol = Math.ceil((cx + radius) / hexSize) + 1;

    const baseFillAlpha = (34 / 255) * strength;
    const baseStrokeAlpha = (52 / 255) * strength;
    const jitterRng = hashRng((tick * 0x9e3779b1) ^ 0x5e1ed6e0);

    ctx.lineWidth = Math.max(0.75, 0.9 * unit) * viewScale;
    ctx.lineJoin = 'round';
    for (let row = minRow; row <= maxRow; row++) {
      const odd = ((row % 2) + 2) % 2 === 1;
      const rowOff = odd ? hexSize * 0.25 : -hexSize * 0.25;
      const hy = row * rowStep;
      for (let col = minCol; col <= maxCol; col++) {
        const hx = col * hexSize + rowOff;
        const dist = Math.hypot(hx - cx, hy - cy);
        if (dist >= radius) continue;
        const edgeScale = clamp((radius - dist) / (hexSize * 0.55), 0, 1);
        const half = hexSize * 0.5 * edgeScale;
        if (half < 1.0) continue;

        let shake = 0;
        for (const imp of activeImpacts) {
          const age = Number(imp.age) || 0;
          const hitX = cx + imp.dx;
          const hitY = cy + imp.dy;
          const waveDist = Math.hypot(hx - hitX, hy - hitY);
          const waveFront = age * hexSize * 0.65;
          if (Math.abs(waveDist - waveFront) < hexSize * 0.9) {
            shake = Math.max(shake, 5.0 * (1.0 - age / 12.0));
          }
        }
        if (shake <= 0) continue;

        const jx = shake * (jitterRng() - 0.5) * unit;
        const jy = shake * (jitterRng() - 0.5) * unit;
        const ripple = clamp(shake / 5.0, 0, 1);

        ctx.beginPath();
        for (let k = 0; k < 6; k++) {
          const a = (k / 6) * Math.PI * 2;
          const wx = hx + jx + Math.sin(a) * half;
          const wy = hy + jy + Math.cos(a) * half;
          const px = ox + wx * viewScale;
          const py = oy + wy * viewScale;
          if (k === 0) ctx.moveTo(px, py);
          else ctx.lineTo(px, py);
        }
        ctx.closePath();
        ctx.fillStyle = hexToRgba(fillHex, baseFillAlpha * ripple);
        ctx.fill();
        ctx.strokeStyle = hexToRgba(strokeHex, baseStrokeAlpha * ripple);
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
   * El Toro beveled metallic horn ghost trails (Desktop vfx.rs L2369-2399).
   */
  drawToroTrails(ctx, snap, ox, oy, viewScale) {
    if (!Array.isArray(snap.toro_trails) || snap.toro_trails.length === 0) return;
    const unit = (Number(snap.scale) || 50) / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);
    const trailOverride = this.mod?.toro?.trail_color;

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
      const rgb = isColorString(trailOverride)
        ? trailOverride
        : resolveTeamColors(snap, owner, aiMask, isTeam2v2).energy;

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

  /**
   * El Toro charging horn glow (Desktop vfx.rs:2345-2367):
   * - ONLY renders during `charging` phase (`phaseStr.includes('charg')`), NEVER during `running` dash!
   * - Exact `1.6 * unit` radius and `ticks_left`-driven pulse `(48 + |sin(ticksLeft * 1.1)| * 84) / 255`.
   */
  drawToroHighlight(ctx, ox, oy, x, y, angleDeg, unit, viewScale, toroEq = null) {
    let ticksLeft = null;
    if (toroEq && typeof toroEq === 'object') {
      const phaseStr = String(toroEq.phase || '').toLowerCase();
      if (!phaseStr.includes('charg')) return;
      ticksLeft = Number(toroEq.ticks ?? toroEq.ticks_left ?? 0);
    } else if (typeof toroEq === 'string') {
      if (!toroEq.toLowerCase().includes('charg')) return;
    } else if (this._hasLatestToroSnap) {
      // Backward-compatible guard for callers (like web/app.js) that don't pass toroEq:
      // match nearest Toro tank from latest snapshot and block drawing unless phase is charging!
      let best = null;
      let bestDist = 24.0 * unit;
      for (let i = 0; i < this._latestToroStates.length; i++) {
        const st = this._latestToroStates[i];
        if (!Number.isFinite(st.x) || !Number.isFinite(st.y)) continue;
        const d = Math.hypot(st.x - x, st.y - y);
        if (d < bestDist) {
          bestDist = d;
          best = st;
        }
      }
      if (!best || !best.phase.includes('charg')) {
        return;
      }
      ticksLeft = best.ticksLeft;
    }

    const effectiveTicks = ticksLeft !== null ? ticksLeft : this.timeSec * 25.0;
    const alpha01 = (48 + Math.floor(Math.abs(Math.sin(effectiveTicks * 1.1)) * 84)) / 255;
    const glowHex = isColorString(this.mod?.toro?.horn_glow_color) ? this.mod.toro.horn_glow_color : '#FFFFFF';
    const r = 1.6 * unit * viewScale;

    for (const side of [-1, 1]) {
      const tip = localPt(x, y, angleDeg, unit, side * 4.1, -12.2);
      const sx = ox + tip.x * viewScale;
      const sy = oy + tip.y * viewScale;
      const grad = ctx.createRadialGradient(sx, sy, 0, sx, sy, r);
      grad.addColorStop(0.0, hexToRgba(glowHex, alpha01));
      grad.addColorStop(0.45, hexToRgba(glowHex, alpha01 * 0.5));
      grad.addColorStop(1.0, hexToRgba(glowHex, 0));
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(sx, sy, r, 0, Math.PI * 2);
      ctx.fill();
    }
  }

  /**
   * 90-degree 3-band radial radar wave cone for RC Missile (Desktop vfx.rs L2550-2633 & DefineSprite_266_rCSignal.as).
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
      const rgb = resolveTeamColors(snap, owner, aiMask, isTeam2v2).energy;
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
   * Exact Desktop vfx.rs:2643 alpha: `opacity * (45 + 125 * pulse) / 255`.
   */
  drawMineWarning(ctx, mine, ox, oy, unit, aiMask, viewScale, isTeam2v2 = false, teamId = null, slotName = undefined) {
    const countdown = mine.countdown ?? mine.detonation_left;
    if (countdown === null || countdown === undefined || countdown < 0) return;
    const opacity = mine.opacity !== undefined ? Number(mine.opacity) : 1.0;
    if (opacity <= 0.01) return;

    const maxTicks = 15;
    const pulse = clamp((maxTicks - Math.min(maxTicks, Number(countdown))) / maxTicks, 0, 1);
    const effTeam = teamId !== null && teamId !== undefined ? teamId : (mine.team ?? null);
    const rgb = getTeamColors(mine.owner, aiMask, isTeam2v2, effTeam, slotName).energy;
    const sx = ox + mine.x * viewScale;
    const sy = oy + mine.y * viewScale;
    const sr = (8 + 4 * pulse) * unit * viewScale;
    const a = opacity * ((45 + 125 * pulse) / 255);

    ctx.save();
    const grad = ctx.createRadialGradient(sx, sy, 0, sx, sy, sr);
    grad.addColorStop(0, hexToRgba(rgb, a / 3));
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

if (typeof window !== 'undefined') {
  window.Vfx4399 = Vfx4399;
}
