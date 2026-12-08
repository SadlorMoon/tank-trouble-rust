// Pure 4399 v4.0 Canvas Renderer, Spectator Overlay, HUD Controller & Full Desktop Visual Parity
// Extracted from web/app.js with all 13 Desktop 4399 visual parity upgrades:
//  1. Full crisp DPR (2.5 mobile / 3.0 desktop)
//  2. Exact floored arena floor / wall / 1px outer black border alignment (render.rs:422-441, 708-742)
//  3. Physical-pixel shake & freeze propagation (vfx.getShakePhysicalPixels)
//  4. Smooth shrapnel fragment opacity interpolation (p.popacity -> p.opacity)
//  5. Exact 4399 standard bullet glint & outline (#1E232B @ 245/255, glint @ -0.65u, r=0.85u)
//  6. Custom team & slotName propagation into sprites & VFX
//  7. Tank movement trails cleared on death & drawn underneath dust/crates/aimers/tanks
//  8. Authoritative SimEvent kill feed with color-coded weapon badges
//  9. Round-end winner/draw summary banner + aftermath countdown + live Laika AI state
// 10. Classic 12-tick 6-puff rising score-increment smoke burst
// 11. HiDPI Laika portrait (shown only in 2P matches, matching Desktop)
// 12. World-scaled overhead tank labels (ultra-compact >= 9P, 3-layer glowing special pip, live thought line)
// 13. Collision probe dots & mine trigger rings (P hotkey) + sprite/vector toggle (V hotkey)

import {
  WEAPON_LABELS_ZH,
  CUSTOM_TEAM_PALETTE,
  getTeamColors,
  isLaikaSlot,
  normalizeWeaponKey,
  normalizeProjectileKey,
} from '../sprites4399.js';

export const TRAIL_MAX_TICKS = 30;
export const KILL_FEED_DURATION_MS = 3500;
export const KILL_FEED_MAX_ITEMS = 4;
const SCORE_SMOKE_TICKS = 12;
const SCORE_SMOKE_DURATION_MS = SCORE_SMOKE_TICKS * 40; // 480ms at 25Hz

export const IS_MOBILE_DEVICE = Boolean(
  (typeof window !== 'undefined' && window.matchMedia && window.matchMedia('(pointer: coarse)').matches) ||
    (typeof navigator !== 'undefined' &&
      /Android|iPhone|iPad|iPod|HarmonyOS|Huawei|Mobile/i.test(navigator.userAgent || ''))
);

export const SHORT_WEAPON_LABELS_ZH = {
  bullet: '普通',
  laser: '激光',
  frag: '破片',
  gatling: '加特林',
  homing: '追踪',
  remote: '遥控',
  death_ray: '死光',
  mine: '地雷',
};

export const LAIKA_ACTION_ZH = {
  Idle: '待命',
  Pursuing: '追击',
  Collecting: '拾取',
  Retreating: '撤退',
  Dodging: '规避',
  Recovering: '脱困',
  Aiming: '瞄准',
  Firing: '开火',
};

const KILL_WEAPON_BADGES = {
  bullet: { label: '普通弹', bg: '#EEF2F6', border: '#CBD5E1', text: '#334155' },
  laser: { label: '激光', bg: '#FEE2E2', border: '#FCA5A5', text: '#B91C1C' },
  frag: { label: '破片', bg: '#FFEDD5', border: '#FDBA74', text: '#C2410C' },
  frag_bomb: { label: '破片', bg: '#FFEDD5', border: '#FDBA74', text: '#C2410C' },
  fragment: { label: '破片', bg: '#FFEDD5', border: '#FDBA74', text: '#C2410C' },
  gatling: { label: '加特林', bg: '#FEF3C7', border: '#FCD34D', text: '#92400E' },
  homing: { label: '追踪弹', bg: '#DBEAFE', border: '#93C5FD', text: '#1D4ED8' },
  homing_missile: { label: '追踪弹', bg: '#DBEAFE', border: '#93C5FD', text: '#1D4ED8' },
  remote: { label: '遥控弹', bg: '#E0E7FF', border: '#A5B4FC', text: '#4338CA' },
  rc_missile: { label: '遥控弹', bg: '#E0E7FF', border: '#A5B4FC', text: '#4338CA' },
  rcmissile: { label: '遥控弹', bg: '#E0E7FF', border: '#A5B4FC', text: '#4338CA' },
  death_ray: { label: '死光', bg: '#F3E8FF', border: '#D8B4FE', text: '#7E22CE' },
  deathray: { label: '死光', bg: '#F3E8FF', border: '#D8B4FE', text: '#7E22CE' },
  mine: { label: '地雷', bg: '#DCFCE7', border: '#86EFAC', text: '#15803D' },
  el_toro: { label: '斗牛', bg: '#FFE4E6', border: '#FDA4AF', text: '#BE123C' },
  eltoro: { label: '斗牛', bg: '#FFE4E6', border: '#FDA4AF', text: '#BE123C' },
  toro: { label: '斗牛', bg: '#FFE4E6', border: '#FDA4AF', text: '#BE123C' },
  self: { label: '自爆', bg: '#F1F5F9', border: '#94A3B8', text: '#475569' },
};

const TEAM_PREFIX_NAMES = ['[红]', '[蓝]', '[绿]', '[金]', '[紫]', '[青]', '[粉]', '[碧]'];

// Exact Desktop tank_core/src/tank.rs collision probe local coordinates
const PROBE_REAR = [
  [-30.5, 40.5],
  [-15.25, 40.5],
  [0.0, 40.5],
  [15.25, 40.5],
  [30.5, 40.5],
];
const PROBE_RIGHT = [
  [30.5, -27.0],
  [30.5, -13.5],
  [30.5, 0.0],
  [30.5, 13.5],
  [30.5, 27.0],
];
const PROBE_LEFT = [
  [-30.5, -27.0],
  [-30.5, -13.5],
  [-30.5, 0.0],
  [-30.5, 13.5],
  [-30.5, 27.0],
];
const PROBE_FRONT_CORNERS = [
  [-30.5, -40.5],
  [-15.25, -40.5],
  [15.25, -40.5],
  [30.5, -40.5],
];

// Classic 6-puff rising score smoke template matching Desktop render/hud.rs:929-936
const SCORE_SMOKE_PUFFS = [
  { dx: -12.0, dy: 4.0, size: 8.0, rgb: [0x77, 0x77, 0x77], alpha: 158 / 255 },
  { dx: -8.0, dy: -4.0, size: 9.5, rgb: [0x68, 0x68, 0x68], alpha: 168 / 255 },
  { dx: 2.0, dy: 6.0, size: 9.0, rgb: [0x83, 0x83, 0x83], alpha: 160 / 255 },
  { dx: 10.0, dy: -6.0, size: 8.5, rgb: [0x73, 0x73, 0x73], alpha: 160 / 255 },
  { dx: 14.0, dy: 4.0, size: 7.0, rgb: [0x98, 0x98, 0x98], alpha: 145 / 255 },
  { dx: 1.5, dy: -11.0, size: 6.5, rgb: [0x88, 0x88, 0x88], alpha: 143 / 255 },
];

export function clamp(v, lo, hi) {
  return v < lo ? lo : v > hi ? hi : v;
}

export function lerp(a, b, t) {
  return a + (b - a) * t;
}

export function lerpAngleDeg(a, b, t) {
  const diff = ((((b - a) % 360) + 540) % 360) - 180;
  return a + diff * t;
}

export function hexToRgba(hex, alpha01) {
  const a = clamp(alpha01, 0, 1);
  const clean = String(hex || '#333333').replace('#', '');
  const norm = clean.length === 3 ? clean.split('').map((c) => c + c).join('') : clean;
  const n = parseInt(norm, 16) || 0;
  const r = (n >> 16) & 255;
  const g = (n >> 8) & 255;
  const b = n & 255;
  return `rgba(${r},${g},${b},${a.toFixed(3)})`;
}

export function drawRoundedRect(ctx, x, y, w, h, r) {
  const rad = Math.min(r, w * 0.5, h * 0.5);
  ctx.beginPath();
  ctx.moveTo(x + rad, y);
  ctx.lineTo(x + w - rad, y);
  ctx.quadraticCurveTo(x + w, y, x + w, y + rad);
  ctx.lineTo(x + w, y + h - rad);
  ctx.quadraticCurveTo(x + w, y + h, x + w - rad, y + h);
  ctx.lineTo(x + rad, y + h);
  ctx.quadraticCurveTo(x, y + h, x, y + h - rad);
  ctx.lineTo(x, y + rad);
  ctx.quadraticCurveTo(x, y, x + rad, y);
  ctx.closePath();
}

function distToSegmentSq(px, py, ax, ay, bx, by) {
  const dx = bx - ax;
  const dy = by - ay;
  const lenSq = dx * dx + dy * dy;
  if (lenSq <= 1e-8) {
    const ex = px - ax;
    const ey = py - ay;
    return ex * ex + ey * ey;
  }
  const t = clamp(((px - ax) * dx + (py - ay) * dy) / lenSq, 0, 1);
  const cx = ax + t * dx;
  const cy = ay + t * dy;
  const ex = px - cx;
  const ey = py - cy;
  return ex * ex + ey * ey;
}

function pointDistSqToRect(px, py, x0, y0, x1, y1) {
  const cx = clamp(px, x0, x1);
  const cy = clamp(py, y0, y1);
  const dx = px - cx;
  const dy = py - cy;
  return dx * dx + dy * dy;
}

function drawHaloText(ctx, text, x, y, fillStyle, haloStyle, haloWidth = 2.4) {
  if (haloStyle && haloWidth > 0) {
    ctx.lineJoin = 'round';
    ctx.miterLimit = 2;
    ctx.lineWidth = haloWidth;
    ctx.strokeStyle = haloStyle;
    ctx.strokeText(text, x, y);
  }
  ctx.fillStyle = fillStyle;
  ctx.fillText(text, x, y);
}

export function truncateLabel(text, maxChars = 14) {
  const s = String(text || '');
  return s.length > maxChars ? `${s.slice(0, maxChars - 1)}…` : s;
}

export function getSlotName(snap, tankId) {
  const names = Array.isArray(snap?.names) ? snap.names : [];
  const raw = names[tankId];
  if (typeof raw === 'string' && raw.trim() !== '') {
    return raw.trim();
  }
  return undefined;
}

/**
 * Returns true if the snapshot has explicit team assignments (2v2 or custom multi-team),
 * distinguishing real teams from FFA where `tank_wasm` sets `tank.team = tank.id`.
 */
export function hasExplicitTeams(snap) {
  if (!snap) return false;
  if (snap.team_2v2) return true;
  const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
  if (tanks.length < 2) return false;
  for (let i = 0; i < tanks.length; i++) {
    const t = tanks[i];
    if (t && t.team !== undefined && t.team !== null && Number(t.team) !== Number(t.id)) {
      return true;
    }
  }
  return false;
}

/**
 * Returns the effective teamId to pass into Sprites4399 / getTeamColors,
 * returning `null` in pure FFA so Laika / 16P FFA palette resolves accurately.
 */
export function resolveEffectiveTeamId(snap, tankId) {
  if (!snap || !hasExplicitTeams(snap)) return null;
  const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
  const t = tanks.find((tk) => Number(tk.id) === Number(tankId));
  if (t && t.team !== undefined && t.team !== null) {
    return Number(t.team);
  }
  if (snap.team_2v2) {
    return Number(tankId) < 2 ? 0 : 1;
  }
  return null;
}

export function getTankDisplayName(snap, tankId) {
  const explicit = getSlotName(snap, tankId);
  if (explicit) return explicit;
  const aiMask = Number(snap?.ai_mask) || 0;
  const isTeam2v2 = Boolean(snap?.team_2v2);
  if (isTeam2v2) {
    if (tankId === 0) return 'P1';
    return (aiMask & (1 << tankId)) !== 0 ? `AI${tankId + 1}` : `P${tankId + 1}`;
  }
  return isLaikaSlot(tankId, aiMask, false) ? 'Laika' : `P${tankId + 1}`;
}

export function getTankAmmoState(tank, snap) {
  const wKey = normalizeWeaponKey(tank.weapon);
  const maxBullets = clamp(
    Number.isFinite(Number(tank.max_bullets)) ? Math.trunc(Number(tank.max_bullets)) : 5,
    0,
    10
  );
  let liveBullets = Number(tank.live_bullets);
  if (!Number.isFinite(liveBullets)) {
    liveBullets = 0;
    if (Array.isArray(snap?.bullets)) {
      for (const b of snap.bullets) {
        if (Number(b.owner) === tank.id) liveBullets += 1;
      }
    }
  }
  liveBullets = Math.max(0, Math.trunc(liveBullets));

  if (wKey === 'bullet') {
    const liveClamped = Math.min(maxBullets, liveBullets);
    const remaining = Math.max(0, maxBullets - liveClamped);
    return {
      kind: 'bullet',
      weapon: wKey,
      max: maxBullets,
      live: liveClamped,
      rawLive: liveBullets,
      remaining,
      empty: maxBullets > 0 && remaining === 0,
    };
  }

  if (wKey === 'mine') {
    const minesTotal = 3;
    const minesLeft = clamp(
      Number.isFinite(Number(tank.mines_left)) ? Math.trunc(Number(tank.mines_left)) : minesTotal,
      0,
      minesTotal
    );
    return {
      kind: 'mine',
      weapon: wKey,
      max: minesTotal,
      remaining: minesLeft,
      live: Math.max(0, minesTotal - minesLeft),
      rawLive: Math.max(0, minesTotal - minesLeft),
      empty: minesLeft === 0,
    };
  }

  return {
    kind: 'special',
    weapon: wKey,
    inFlight: liveBullets > 0,
    live: liveBullets,
    rawLive: liveBullets,
    empty: false,
  };
}

function resolveKillBadge(weaponRaw, isSelf) {
  if (isSelf) return KILL_WEAPON_BADGES.self;
  const key = String(weaponRaw || 'bullet')
    .toLowerCase()
    .replace(/[\s-]+/g, '_');
  return KILL_WEAPON_BADGES[key] || KILL_WEAPON_BADGES[normalizeWeaponKey(key)] || KILL_WEAPON_BADGES.bullet;
}

function getTankLocalProbes(weaponKey, hasToro, missileLaunched = false) {
  let front;
  if (hasToro) {
    const frontY = (-37.225 * 11.0) / 8.0;
    front = [
      ...PROBE_FRONT_CORNERS,
      [0.0, -40.5],
      [-35.8, frontY],
      [35.8, frontY],
    ];
  } else if (weaponKey === 'laser') {
    front = [
      PROBE_FRONT_CORNERS[0],
      [-61.0 / 2.7, -40.5 * 1.2],
      [61.0 / 2.7, -40.5 * 1.2],
      PROBE_FRONT_CORNERS[3],
      [-15.25, -40.5 * 1.2],
      [15.25, -40.5 * 1.2],
      [0.0, (-87.5 * 11.5) / 16.0],
      [0.0, (-87.5 * 9.0) / 16.0],
    ];
  } else if (missileLaunched) {
    front = [...PROBE_FRONT_CORNERS, [0.0, -40.5]];
  } else {
    let height = 77.5;
    let divisor = 16.0;
    if (weaponKey === 'frag') {
      height = 80.0;
    } else if (weaponKey === 'gatling') {
      height = 89.95;
      divisor = 17.0;
    } else if (weaponKey === 'homing') {
      height = 88.05;
    } else if (weaponKey === 'remote') {
      height = 99.0;
    } else if (weaponKey === 'death_ray') {
      height = 77.75;
      divisor = 17.0;
    } else if (weaponKey === 'mine') {
      height = 50.2;
    }
    front = [
      ...PROBE_FRONT_CORNERS,
      [0.0, (-height * 11.0) / divisor],
      [0.0, (-height * 8.0) / divisor],
    ];
  }
  return [...front, ...PROBE_REAR, ...PROBE_RIGHT, ...PROBE_LEFT];
}

// ============================================================================
// Pure 4399 Spectator Overlay (30-Tick Trails, Authoritative Kill Feed, World-Scaled Labels)
// ============================================================================
export class SpectatorOverlay {
  constructor() {
    this.trails = new Map(); // tankId -> { pts: Array(TRAIL_MAX_TICKS), head: 0, count: 0 }
    this.lastTrailRound = -1;
    this.lastTrailTick = -1;

    this.killFeed = [];
    this.nextKillId = 1;
    this.lastEventSeq = null;
    this.lastKillRound = -1;
    this.lastKillTick = -1;
    this.prevAlive = new Map();
    this.prevScores = new Map();
    this.prevHazards = [];
    this._textWidthCache = new Map();
  }

  _measureWidth(ctx, font, text) {
    if (!text) return 0;
    const key = `${font}|${text}`;
    let w = this._textWidthCache.get(key);
    if (w !== undefined) return w;
    if (this._textWidthCache.size > 512) this._textWidthCache.clear();
    ctx.font = font;
    w = ctx.measureText(text).width;
    this._textWidthCache.set(key, w);
    return w;
  }

  clearTrails() {
    this.trails.clear();
    this.lastTrailRound = -1;
    this.lastTrailTick = -1;
  }

  clearKillFeed() {
    this.killFeed.length = 0;
    this.lastEventSeq = null;
    this.lastKillRound = -1;
    this.lastKillTick = -1;
    this.prevAlive.clear();
    this.prevScores.clear();
    this.prevHazards = [];
  }

  clearAll() {
    this.clearTrails();
    this.clearKillFeed();
  }

  _pushTrailPoint(tankId, x, y, teleportLimit) {
    let ring = this.trails.get(tankId);
    if (!ring) {
      ring = { pts: new Array(TRAIL_MAX_TICKS), head: 0, count: 0 };
      this.trails.set(tankId, ring);
    }
    if (ring.count > 0) {
      const prevIdx = (ring.head - 1 + TRAIL_MAX_TICKS) % TRAIL_MAX_TICKS;
      const prev = ring.pts[prevIdx];
      if (prev) {
        const d = Math.hypot(x - prev.x, y - prev.y);
        if (d > teleportLimit) {
          ring.head = 0;
          ring.count = 0;
        } else if (d < 0.2) {
          // Match Desktop spectator_hud.rs:192-196 moved_enough threshold (>= 0.04 sq)
          return;
        }
      }
    }
    ring.pts[ring.head] = { x, y };
    ring.head = (ring.head + 1) % TRAIL_MAX_TICKS;
    if (ring.count < TRAIL_MAX_TICKS) ring.count += 1;
  }

  _collectHazards(snap) {
    const hazards = [];
    if (Array.isArray(snap.bullets)) {
      for (const b of snap.bullets) {
        hazards.push({ owner: Number(b.owner), x: Number(b.x), y: Number(b.y), weapon: 'bullet' });
      }
    }
    if (Array.isArray(snap.projectiles)) {
      for (const p of snap.projectiles) {
        hazards.push({
          owner: Number(p.owner),
          x: Number(p.x),
          y: Number(p.y),
          weapon: normalizeProjectileKey(p.kind),
        });
      }
    }
    if (Array.isArray(snap.mines)) {
      for (const m of snap.mines) {
        hazards.push({ owner: Number(m.owner), x: Number(m.x), y: Number(m.y), weapon: 'mine' });
      }
    }
    return hazards;
  }

  _inferKillerAndWeapon(snap, victim) {
    const scale = Number(snap.scale) || 50;
    const vx = Number(victim.x);
    const vy = Number(victim.y);
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];

    // 1. Active death-ray or laser beam passing through victim
    const beamRadiusSq = (scale * 0.65) * (scale * 0.65);
    if (Array.isArray(snap.death_rays)) {
      for (const beam of snap.death_rays) {
        const pts = Array.isArray(beam.points) ? beam.points : [];
        for (let i = 1; i < pts.length; i++) {
          const a = pts[i - 1];
          const b = pts[i];
          if (!Array.isArray(a) || !Array.isArray(b)) continue;
          if (distToSegmentSq(vx, vy, Number(a[0]), Number(a[1]), Number(b[0]), Number(b[1])) <= beamRadiusSq) {
            if (Number.isFinite(Number(beam.owner))) return { killerId: Number(beam.owner), weapon: 'death_ray' };
          }
        }
      }
    }
    if (Array.isArray(snap.lasers)) {
      for (const beam of snap.lasers) {
        const pts = Array.isArray(beam.points) ? beam.points : [];
        for (let i = 1; i < pts.length; i++) {
          const a = pts[i - 1];
          const b = pts[i];
          if (!Array.isArray(a) || !Array.isArray(b)) continue;
          if (distToSegmentSq(vx, vy, Number(a[0]), Number(a[1]), Number(b[0]), Number(b[1])) <= beamRadiusSq) {
            if (Number.isFinite(Number(beam.owner))) return { killerId: Number(beam.owner), weapon: 'laser' };
          }
        }
      }
    }

    // 2. El Toro charge trail collision
    if (Array.isArray(snap.toro_trails)) {
      const toroLim = scale * 0.85;
      for (const tr of snap.toro_trails) {
        if (Number(tr.owner) === victim.id) continue;
        if (Math.hypot(vx - Number(tr.x), vy - Number(tr.y)) <= toroLim) {
          return { killerId: Number(tr.owner), weapon: 'el_toro' };
        }
      }
    }

    // 3. Nearest previous-tick bullet / projectile / mine near victim
    let bestOther = null;
    let bestOtherDist = scale * 1.15;
    let bestSelfDist = scale * 0.9;
    let bestSelfWeapon = 'bullet';
    for (const h of this.prevHazards) {
      if (!Number.isFinite(h.owner)) continue;
      const d = Math.hypot(vx - h.x, vy - h.y);
      if (h.owner !== victim.id) {
        if (d < bestOtherDist) {
          bestOtherDist = d;
          bestOther = h;
        }
      } else if (d < bestSelfDist) {
        bestSelfDist = d;
        bestSelfWeapon = h.weapon || 'bullet';
      }
    }
    if (bestOther !== null) return { killerId: bestOther.owner, weapon: bestOther.weapon || 'bullet' };

    // 4. Score delta fallback
    const scorers = [];
    for (const t of tanks) {
      if (t.id === victim.id) continue;
      const prevScore = this.prevScores.get(t.id);
      if (prevScore !== undefined && Number(t.score) > prevScore) {
        scorers.push(t);
      }
    }
    if (scorers.length === 1) {
      return { killerId: scorers[0].id, weapon: normalizeWeaponKey(scorers[0].weapon) };
    }

    if (bestSelfDist < scale * 0.9) return { killerId: victim.id, weapon: bestSelfWeapon };

    // 5. Explosion metadata fallback
    if (Array.isArray(snap.explosions)) {
      for (const ex of snap.explosions) {
        if (ex && ex.owner !== undefined && ex.owner !== null) {
          const d = Math.hypot(vx - Number(ex.x), vy - Number(ex.y));
          if (d <= scale * 0.8) return { killerId: Number(ex.owner), weapon: 'bullet' };
        }
      }
    }

    return { killerId: null, weapon: 'bullet' };
  }

  _pushKillEntry(snap, killerId, victimId, weaponRaw, nowMs) {
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);
    const victimName = truncateLabel(getTankDisplayName(snap, victimId), 12);
    const victimTeam = resolveEffectiveTeamId(snap, victimId);
    const victimColor = getTeamColors(victimId, aiMask, isTeam2v2, victimTeam, getSlotName(snap, victimId)).badge;

    const isSelf = killerId !== null && killerId !== undefined && Number(killerId) === Number(victimId);
    const hasKiller = killerId !== null && killerId !== undefined && !isSelf;
    const badge = resolveKillBadge(weaponRaw, isSelf);

    let killerName = null;
    let killerColor = null;
    if (hasKiller) {
      const kId = Number(killerId);
      killerName = truncateLabel(getTankDisplayName(snap, kId), 12);
      const kTeam = resolveEffectiveTeamId(snap, kId);
      killerColor = getTeamColors(kId, aiMask, isTeam2v2, kTeam, getSlotName(snap, kId)).badge;
    }

    this.killFeed.unshift({
      id: this.nextKillId++,
      killerName,
      killerColor,
      victimName,
      victimColor,
      badge: hasKiller || isSelf ? badge : { label: '阵亡', bg: '#F1F5F9', border: '#CBD5E1', text: '#475569' },
      isSelf,
      createdAt: nowMs,
    });
    if (this.killFeed.length > KILL_FEED_MAX_ITEMS) {
      this.killFeed.length = KILL_FEED_MAX_ITEMS;
    }
  }

  update(snap, nowMs) {
    // Expire old kill feed items smoothly
    while (this.killFeed.length > 0 && nowMs - this.killFeed[this.killFeed.length - 1].createdAt >= KILL_FEED_DURATION_MS) {
      this.killFeed.pop();
    }

    if (!snap || !snap.valid) return;

    const round = Number(snap.round) || 0;
    const tick = Number(snap.tick) || 0;
    const scale = Number(snap.scale) || 50;
    const teleportLimit = scale * 1.5;
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];

    // 1. Update 30-tick ring-buffered trails; IMMEDIATELY clear dead tanks' trails upon death (Desktop parity!)
    if (this.lastTrailRound !== -1 && (round !== this.lastTrailRound || tick < this.lastTrailTick)) {
      this.clearTrails();
    }
    if (tick !== this.lastTrailTick) {
      this.lastTrailRound = round;
      this.lastTrailTick = tick;
      for (const t of tanks) {
        if (t.alive) {
          this._pushTrailPoint(t.id, Number(t.x), Number(t.y), teleportLimit);
        } else {
          this.trails.delete(t.id);
        }
      }
    }

    // 2. Process authoritative SimEvent kills (or fallback to heuristic if snap.events absent)
    const seq = snap.event_seq;
    const roundOrSeekReset =
      this.lastKillRound !== -1 && (round !== this.lastKillRound || tick < this.lastKillTick);
    if (roundOrSeekReset) {
      this.prevAlive.clear();
      this.prevScores.clear();
      for (const t of tanks) {
        this.prevAlive.set(t.id, Boolean(t.alive));
        this.prevScores.set(t.id, Number(t.score) || 0);
      }
      this.prevHazards = this._collectHazards(snap);
      this.lastEventSeq = seq ?? null;
      this.lastKillRound = round;
      this.lastKillTick = tick;
      return;
    }

    const isNewSeq =
      seq !== undefined && seq !== null ? seq !== this.lastEventSeq : tick !== this.lastKillTick;

    if (isNewSeq) {
      const hasEventsArray = Array.isArray(snap.events);
      const handledVictims = new Set();

      if (hasEventsArray) {
        for (const ev of snap.events) {
          if (!ev || String(ev.kind || '').toLowerCase() !== 'kill') continue;
          const victimId = Number(ev.victim);
          const ownerId = ev.owner !== undefined && ev.owner !== null ? Number(ev.owner) : null;
          if (!Number.isFinite(victimId)) continue;
          handledVictims.add(victimId);
          this._pushKillEntry(snap, ownerId, victimId, ev.weapon, nowMs);
        }
      }

      // Heuristic fallback ONLY when snap.events is absent (e.g. legacy snapshots)
      if (!hasEventsArray) {
        const hadPrev = this.prevAlive.size > 0;
        for (const t of tanks) {
          if (handledVictims.has(t.id)) continue;
          const wasAlive = hadPrev ? this.prevAlive.get(t.id) === true : t.palive === true;
          if (wasAlive && !t.alive) {
            const { killerId, weapon } = this._inferKillerAndWeapon(snap, t);
            this._pushKillEntry(snap, killerId, t.id, weapon, nowMs);
          }
        }
      }

      this.prevAlive.clear();
      this.prevScores.clear();
      for (const t of tanks) {
        this.prevAlive.set(t.id, Boolean(t.alive));
        this.prevScores.set(t.id, Number(t.score) || 0);
      }
      this.prevHazards = this._collectHazards(snap);
      this.lastEventSeq = seq ?? null;
      this.lastKillRound = round;
      this.lastKillTick = tick;
    }
  }

  /**
   * Draws Desktop-parity breadcrumb movement dots scaled by `unit`:
   * radius = (1.1 + 1.65 * t) * unit, alpha = (18 + 96 * t^2) / 255.
   * Rendered UNDERNEATH ground dust clouds, crates, aimers, and tanks!
   */
  drawTrails(ctx, snap, ox, oy, unit, viewScale) {
    if (!snap || !snap.valid || this.trails.size === 0) return;
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);

    ctx.save();
    for (const t of tanks) {
      if (!t.alive) continue;
      const ring = this.trails.get(t.id);
      if (!ring || ring.count === 0) continue;

      const teamId = resolveEffectiveTeamId(snap, t.id);
      const colors = getTeamColors(t.id, aiMask, isTeam2v2, teamId, getSlotName(snap, t.id));
      const trailHex = colors.badge;
      const start = (ring.head - ring.count + TRAIL_MAX_TICKS) % TRAIL_MAX_TICKS;
      const len = ring.count;

      for (let i = 0; i < len; i++) {
        const pt = ring.pts[(start + i) % TRAIL_MAX_TICKS];
        if (!pt) continue;
        const frac = (i + 1) / len; // oldest -> newest
        const alpha = clamp((18 + 96 * frac * frac) / 255, 12 / 255, 125 / 255);
        const radius = (1.1 + 1.65 * frac) * unit * viewScale;
        ctx.fillStyle = hexToRgba(trailHex, alpha);
        ctx.beginPath();
        ctx.arc(ox + pt.x * viewScale, oy + pt.y * viewScale, Math.max(0.8, radius), 0, Math.PI * 2);
        ctx.fill();
      }
    }
    ctx.restore();
  }

  /**
   * Draws world-scaled overhead tank labels with:
   * - Proportional scaling with `viewScale` & `unit`
   * - Ultra-compact mode for >= 9P matches (matching Desktop spectator_hud.rs:716-724)
   * - 3-layer glowing ready special-weapon pip (halo + core + white glint)
   * - Live Chinese AI thought line when available (in translucent mode)
   */
  drawLabels(ctx, snap, ox, oy, unit, viewScale, tankPoses, cssWidth, cssHeight, labelMode = 'translucent') {
    if (!snap || !snap.valid || labelMode === 'hidden') return;
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);
    const hasTeams = hasExplicitTeams(snap);
    const scale = Number(snap.scale) || 50;
    const isCompact = labelMode === 'compact';
    const ultraCompact = tanks.length >= 9;

    // Proportional world scaling factor (anchored around Desktop 1x viewScale ~ 1.15-1.45)
    const worldScaleFactor = clamp(viewScale * Math.pow(unit, 0.35), 0.72, 1.55);

    const equipByOwner = new Map();
    if (Array.isArray(snap.equipment)) {
      for (const eq of snap.equipment) {
        if (eq && eq.owner !== undefined && eq.owner !== null) {
          equipByOwner.set(Number(eq.owner), eq);
        }
      }
    }

    ctx.save();
    ctx.textBaseline = 'middle';

    const nameSize = clamp((ultraCompact ? 8.8 : 10.2) * worldScaleFactor, 8.2, 13.5);
    const metaSize = clamp((ultraCompact ? 8.0 : 9.2) * worldScaleFactor, 7.5, 12.0);
    const thoughtSize = clamp((ultraCompact ? 7.8 : 8.8) * worldScaleFactor, 7.5, 11.5);
    const nameFont = `700 ${nameSize.toFixed(1)}px "Microsoft YaHei", "PingFang SC", system-ui, sans-serif`;
    const metaFont = `700 ${metaSize.toFixed(1)}px "Microsoft YaHei", "PingFang SC", system-ui, sans-serif`;
    const thoughtFont = `700 ${thoughtSize.toFixed(1)}px "Microsoft YaHei", "PingFang SC", system-ui, sans-serif`;

    const padX = (ultraCompact ? 3.5 : 4.8) * worldScaleFactor;
    const dotR = (ultraCompact ? 2.1 : 2.6) * worldScaleFactor;
    const dotGap = (ultraCompact ? 3.4 : 4.2) * worldScaleFactor;
    const tagGap = (ultraCompact ? 3.2 : 4.0) * worldScaleFactor;
    const pipR = (ultraCompact ? 1.7 : 2.1) * worldScaleFactor;
    const pipStep = (ultraCompact ? 4.4 : 5.4) * worldScaleFactor;
    const pipSepGap = (ultraCompact ? 3.6 : 4.6) * worldScaleFactor;
    const basePillH = (ultraCompact ? 13.5 : isCompact ? 15.2 : 16.5) * worldScaleFactor;
    const thoughtRowH = (ultraCompact ? 10.5 : 12.0) * worldScaleFactor;
    const margin = 5;
    const gapX = 2.5;
    const gapY = 3;
    const tankOffsetPx = Math.max(11, 0.58 * scale * viewScale);

    // 1. Collect all alive tank label boxes (with top-edge auto-flip below tank)
    const labels = [];
    for (const t of tanks) {
      if (!t.alive) continue;
      const pose = tankPoses.get(t.id);
      if (!pose) continue;

      const slotName = getSlotName(snap, t.id);
      const teamId = resolveEffectiveTeamId(snap, t.id);
      const colors = getTeamColors(t.id, aiMask, isTeam2v2, teamId, slotName);
      const isMine = snap.your_slot !== null && snap.your_slot !== undefined && t.id === snap.your_slot;

      let teamPrefix = '';
      let teamHex = colors.badge;
      if (isTeam2v2) {
        teamPrefix = t.id < 2 ? '[红]' : '[蓝]';
        teamHex = t.id < 2 ? '#C81616' : '#1445D6';
      } else if (hasTeams && teamId !== null) {
        teamPrefix = TEAM_PREFIX_NAMES[teamId % TEAM_PREFIX_NAMES.length] || `[队${teamId + 1}]`;
        teamHex = CUSTOM_TEAM_PALETTE[teamId % CUSTOM_TEAM_PALETTE.length].badge;
      }

      const rawName = truncateLabel(getTankDisplayName(snap, t.id), ultraCompact ? 6 : isCompact ? 8 : 10);
      const nameStr = isMine ? `★${rawName}` : rawName;

      const wKey = normalizeWeaponKey(t.weapon);
      const isSpecial = wKey !== 'bullet';
      const weaponTag = !isCompact && !ultraCompact && isSpecial ? `[${SHORT_WEAPON_LABELS_ZH[wKey] || '特武'}]` : '';

      const eq = equipByOwner.get(t.id);
      let equipTag = '';
      let equipColor = '#1456C4';
      if (!isCompact && !ultraCompact && eq) {
        const k = String(eq.kind || eq.type || '').toLowerCase();
        if (k === 'shield') {
          const left = eq.impacts_left !== undefined ? Number(eq.impacts_left) : 2;
          equipTag = `盾${left}`;
          equipColor = left <= 1 ? '#C45100' : '#1456C4';
        } else if (k === 'el_toro' || k === 'eltoro') {
          equipTag = '蛮牛';
          equipColor = '#B85200';
        }
      }

      // Live Chinese AI thought line (from snapshot thoughts or live Laika action)
      let thoughtStr = '';
      if (!isCompact) {
        const rawThought =
          (typeof t.thought === 'string' && t.thought.trim()) ||
          (Array.isArray(snap.thoughts) && typeof snap.thoughts[t.id] === 'string' && snap.thoughts[t.id].trim()) ||
          '';
        if (rawThought) {
          thoughtStr = truncateLabel(rawThought, ultraCompact ? 14 : 22);
        } else if (
          !ultraCompact &&
          snap.laika_action &&
          isLaikaSlot(t.id, aiMask, isTeam2v2, slotName) &&
          LAIKA_ACTION_ZH[snap.laika_action]
        ) {
          thoughtStr = `AI · ${LAIKA_ACTION_ZH[snap.laika_action]}`;
        }
      }

      const ammo = getTankAmmoState(t, snap);
      const pipCount = ammo.kind === 'bullet' ? ammo.max : ammo.kind === 'mine' ? ammo.max : 1;
      const pipsW =
        pipCount > 0
          ? pipSepGap + (ammo.kind === 'special' ? pipR * 2 + 2.4 * worldScaleFactor : (pipCount - 1) * pipStep + pipR * 2)
          : 0;

      const teamW = teamPrefix ? this._measureWidth(ctx, metaFont, teamPrefix) + 2 : 0;
      const weapW = weaponTag ? this._measureWidth(ctx, metaFont, weaponTag) : 0;
      const equipW = equipTag ? this._measureWidth(ctx, metaFont, equipTag) : 0;
      const nameW = this._measureWidth(ctx, nameFont, nameStr);
      const thoughtW = thoughtStr ? this._measureWidth(ctx, thoughtFont, thoughtStr) : 0;

      let extraW = 0;
      if (weapW > 0) extraW += tagGap + weapW;
      if (equipW > 0) extraW += tagGap + equipW;
      const headerContentW = dotR * 2 + dotGap + teamW + nameW + extraW + pipsW;
      const pillW = Math.ceil(Math.max(headerContentW, thoughtW) + padX * 2);
      const pillH = Math.ceil(thoughtStr ? basePillH + thoughtRowH : basePillH);

      const cx = ox + pose.x * viewScale;
      const tankScreenY = oy + pose.y * viewScale;
      const maxX = Math.max(margin, cssWidth - pillW - margin);
      const maxY = Math.max(margin, cssHeight - pillH - margin);
      const x0 = clamp(Math.round(cx - pillW * 0.5), margin, maxX);
      const aboveY = tankScreenY - tankOffsetPx - pillH;
      const rawY = aboveY < margin ? tankScreenY + tankOffsetPx : aboveY;
      const y0 = clamp(Math.round(rawY), margin, maxY);

      labels.push({
        id: t.id,
        teamId,
        pose,
        colors,
        teamPrefix,
        teamHex,
        teamW,
        nameStr,
        nameW,
        weaponTag,
        weapW,
        equipTag,
        equipW,
        equipColor,
        thoughtStr,
        ammo,
        pipCount,
        isMine,
        pillW,
        pillH,
        basePillH,
        x0,
        y0,
        x1: x0 + pillW,
        y1: y0 + pillH,
      });
    }

    // 2. Deterministic vertical + horizontal anti-overlap nudge (mirrors desktop spectator_hud.rs)
    labels.sort((a, b) => a.y0 - b.y0 || a.x0 - b.x0 || a.id - b.id);
    const overlapsAny = (x0, y0, w, h, placed) => {
      const x1 = x0 + w;
      const y1 = y0 + h;
      for (const p of placed) {
        if (x0 < p.x1 + gapX && x1 + gapX > p.x0 && y0 < p.y1 + gapY && y1 + gapY > p.y0) {
          return true;
        }
      }
      return false;
    };

    const placed = [];
    for (const item of labels) {
      const minX = margin;
      const maxX = Math.max(margin, cssWidth - item.pillW - margin);
      const minY = margin;
      const maxY = Math.max(margin, cssHeight - item.pillH - margin);
      if (overlapsAny(item.x0, item.y0, item.pillW, item.pillH, placed)) {
        const desiredX = item.x0;
        const desiredY = item.y0;
        const stepY = item.pillH + gapY;
        const candidates = [];
        for (const p of placed) {
          candidates.push([desiredX, p.y0 - stepY]);
          candidates.push([desiredX, p.y1 + gapY]);
          const leftX = p.x0 - item.pillW - gapX;
          const rightX = p.x1 + gapX;
          candidates.push([leftX, desiredY]);
          candidates.push([rightX, desiredY]);
          candidates.push([leftX, p.y0]);
          candidates.push([rightX, p.y0]);
        }
        for (let k = 1; k <= placed.length + 2; k++) {
          candidates.push([desiredX, desiredY - k * stepY]);
          candidates.push([desiredX, desiredY + k * stepY]);
        }
        candidates.push([desiredX, minY], [desiredX, maxY]);

        let best = null;
        let bestScore = Infinity;
        for (const [rawX, rawY] of candidates) {
          if (rawX < minX - 0.5 || rawX > maxX + 0.5 || rawY < minY - 0.5 || rawY > maxY + 0.5) continue;
          const cx = Math.round(clamp(rawX, minX, maxX));
          const cy = Math.round(clamp(rawY, minY, maxY));
          if (overlapsAny(cx, cy, item.pillW, item.pillH, placed)) continue;
          const dx = Math.abs(cx - desiredX);
          const dy = Math.abs(cy - desiredY);
          const score = Math.hypot(dx * 0.9, dy) + (cy > desiredY ? 0.25 : 0);
          if (score < bestScore) {
            bestScore = score;
            best = [cx, cy];
          }
        }

        if (best) {
          item.x0 = best[0];
          item.y0 = best[1];
          item.x1 = item.x0 + item.pillW;
          item.y1 = item.y0 + item.pillH;
        }
      }
      placed.push(item);
    }

    // Precompute screen-space hazard positions for close-combat / projectile auto-fade
    const hazardThreshPx = 1.35 * scale * viewScale;
    const hazardThreshSq = hazardThreshPx * hazardThreshPx;
    const hazardsScreen = [];
    if (Array.isArray(snap.bullets)) {
      for (const b of snap.bullets) {
        hazardsScreen.push({ x: ox + Number(b.x) * viewScale, y: oy + Number(b.y) * viewScale });
      }
    }
    if (Array.isArray(snap.projectiles)) {
      for (const p of snap.projectiles) {
        hazardsScreen.push({ x: ox + Number(p.x) * viewScale, y: oy + Number(p.y) * viewScale });
      }
    }
    if (Array.isArray(snap.mines)) {
      for (const m of snap.mines) {
        const op = m.opacity !== undefined ? Number(m.opacity) : 1.0;
        if (op > 0.01) {
          hazardsScreen.push({ x: ox + Number(m.x) * viewScale, y: oy + Number(m.y) * viewScale });
        }
      }
    }

    const shouldFadeLabel = (item) => {
      let minEnemy = Infinity;
      let minAlly = Infinity;
      for (const other of tanks) {
        if (!other.alive || other.id === item.id) continue;
        const op = tankPoses.get(other.id);
        if (!op) continue;
        const d = Math.hypot(op.x - item.pose.x, op.y - item.pose.y);
        const otherTeam = resolveEffectiveTeamId(snap, other.id);
        const isMate = item.teamId !== null && otherTeam !== null && item.teamId === otherTeam;
        if (isMate) minAlly = Math.min(minAlly, d);
        else minEnemy = Math.min(minEnemy, d);
      }
      if (minEnemy < 2.4 * scale || minAlly < 1.1 * scale) return true;
      for (const h of hazardsScreen) {
        if (pointDistSqToRect(h.x, h.y, item.x0, item.y0, item.x1, item.y1) < hazardThreshSq) {
          return true;
        }
      }
      return false;
    };

    // 3. Draw ultra-translucent anti-obstruction overhead pills
    for (const item of placed) {
      const px = item.x0;
      const py = item.y0;
      const faded = shouldFadeLabel(item);

      const bgAlpha = faded ? 0.08 : 0.28;
      const borderAlpha = faded ? 0.15 : item.isMine ? 0.56 : 0.42;
      const textAlpha = faded ? 0.68 : 0.94;
      const haloAlpha = faded ? 0.52 : 0.78;
      const pipAlpha = faded ? 0.66 : 0.94;
      const haloStyle = `rgba(255, 255, 255, ${haloAlpha.toFixed(2)})`;

      ctx.fillStyle = item.isMine
        ? `rgba(255, 249, 230, ${bgAlpha.toFixed(2)})`
        : `rgba(255, 255, 255, ${bgAlpha.toFixed(2)})`;
      drawRoundedRect(ctx, px, py, item.pillW, item.pillH, 5 * worldScaleFactor);
      ctx.fill();

      ctx.strokeStyle = item.isMine
        ? `rgba(230, 126, 34, ${borderAlpha.toFixed(2)})`
        : hexToRgba(item.colors.badge, borderAlpha);
      ctx.lineWidth = item.isMine ? 1.2 : 0.85;
      ctx.stroke();

      const headerMidY = py + item.basePillH * 0.5 + 0.4;
      const dotX = px + padX + dotR;
      ctx.fillStyle = hexToRgba(item.colors.badge, pipAlpha);
      ctx.beginPath();
      ctx.arc(dotX, headerMidY, dotR, 0, Math.PI * 2);
      ctx.fill();

      let curX = dotX + dotR + dotGap;
      ctx.textAlign = 'left';

      if (item.teamPrefix) {
        ctx.font = metaFont;
        drawHaloText(ctx, item.teamPrefix, curX, headerMidY, hexToRgba(item.teamHex, textAlpha), haloStyle, 2.2);
        curX += item.teamW;
      }

      ctx.font = nameFont;
      drawHaloText(ctx, item.nameStr, curX, headerMidY, `rgba(22, 28, 36, ${textAlpha.toFixed(2)})`, haloStyle, 2.4);
      curX += item.nameW;

      if (item.weaponTag) {
        curX += tagGap;
        ctx.font = metaFont;
        drawHaloText(ctx, item.weaponTag, curX, headerMidY, `rgba(198, 26, 26, ${textAlpha.toFixed(2)})`, haloStyle, 2.2);
        curX += item.weapW;
      }

      if (item.equipTag) {
        curX += tagGap;
        ctx.font = metaFont;
        drawHaloText(ctx, item.equipTag, curX, headerMidY, hexToRgba(item.equipColor, textAlpha), haloStyle, 2.2);
        curX += item.equipW;
      }

      // Mini ammo pips (including 3-layer glowing special-weapon pip!)
      if (item.pipCount > 0) {
        const teamHex = item.colors.badge;
        const pipY = py + item.basePillH * 0.5;
        if (item.ammo.kind === 'special') {
          const pipX = curX + pipSepGap + pipR + 1.1 * worldScaleFactor;
          if (!item.ammo.inFlight) {
            // Desktop spectator_hud.rs:1045-1055: 3-layer glowing ready special-weapon pip!
            ctx.beginPath();
            ctx.arc(pipX, pipY, pipR + 1.25 * worldScaleFactor, 0, Math.PI * 2);
            ctx.fillStyle = hexToRgba(teamHex, (75 / 255) * pipAlpha);
            ctx.fill();

            ctx.beginPath();
            ctx.arc(pipX, pipY, pipR + 0.15 * worldScaleFactor, 0, Math.PI * 2);
            ctx.fillStyle = hexToRgba(teamHex, pipAlpha);
            ctx.fill();

            ctx.beginPath();
            ctx.arc(
              pipX - 0.55 * worldScaleFactor,
              pipY - 0.55 * worldScaleFactor,
              Math.max(0.6, 0.72 * worldScaleFactor),
              0,
              Math.PI * 2
            );
            ctx.fillStyle = `rgba(255, 255, 255, ${((185 / 255) * pipAlpha).toFixed(3)})`;
            ctx.fill();
          } else {
            ctx.beginPath();
            ctx.arc(pipX, pipY, pipR, 0, Math.PI * 2);
            ctx.fillStyle = hexToRgba(teamHex, (36 / 255) * pipAlpha);
            ctx.fill();
            ctx.strokeStyle = hexToRgba(teamHex, pipAlpha);
            ctx.lineWidth = 1.1;
            ctx.stroke();
          }
        } else {
          let pipX = curX + pipSepGap + pipR;
          const ringStroke = item.ammo.empty ? '#E04F16' : teamHex;
          const ringFill = item.ammo.empty
            ? `rgba(224, 79, 22, ${(0.2 * pipAlpha).toFixed(2)})`
            : hexToRgba(teamHex, 0.14 * pipAlpha);
          for (let i = 0; i < item.pipCount; i++) {
            const isFilled = i < item.ammo.remaining;
            ctx.beginPath();
            ctx.arc(pipX, pipY, pipR, 0, Math.PI * 2);
            if (isFilled) {
              ctx.fillStyle = hexToRgba(teamHex, pipAlpha);
              ctx.fill();
              ctx.strokeStyle = `rgba(30, 35, 43, ${(0.24 * pipAlpha).toFixed(2)})`;
              ctx.lineWidth = 0.65;
              ctx.stroke();
            } else {
              ctx.fillStyle = ringFill;
              ctx.fill();
              ctx.strokeStyle = hexToRgba(ringStroke, pipAlpha);
              ctx.lineWidth = 1.1;
              ctx.stroke();
            }
            pipX += pipStep;
          }
        }
      }

      // Optional live Chinese AI thought line (2nd row inside translucent pill)
      if (item.thoughtStr) {
        const thoughtY = py + item.basePillH + thoughtRowH * 0.42;
        ctx.font = thoughtFont;
        drawHaloText(
          ctx,
          item.thoughtStr,
          px + padX,
          thoughtY,
          `rgba(34, 48, 68, ${textAlpha.toFixed(2)})`,
          haloStyle,
          2.0
        );
      }
    }

    ctx.restore();
  }

  /**
   * Draws authoritative Kill Feed toasts with color-coded Weapon Badges:
   * `[Killer] [WeaponTag] [Victim]` or `[Victim] [自爆]`
   */
  drawKillFeed(ctx, cssWidth, nowMs, rightInset = 92) {
    if (this.killFeed.length === 0) return;

    ctx.save();
    ctx.textBaseline = 'middle';
    const fontBold = '800 11.5px "Microsoft YaHei", "PingFang SC", system-ui, sans-serif';
    const fontBadge = '800 10px "Microsoft YaHei", "PingFang SC", system-ui, sans-serif';
    const cardH = 26;
    const badgeH = 17;
    const badgePadX = 6;
    const gap = 6;
    const rightMargin = Math.max(10, rightInset);
    let y = 10;

    for (const item of this.killFeed) {
      const ageMs = Math.max(0, nowMs - item.createdAt);
      if (ageMs >= KILL_FEED_DURATION_MS) continue;

      const enterT = clamp(ageMs / 160, 0, 1);
      const fadeOutT =
        ageMs > KILL_FEED_DURATION_MS - 900 ? clamp((KILL_FEED_DURATION_MS - ageMs) / 900, 0, 1) : 1.0;
      const alpha = enterT * fadeOutT;
      const slideX = (1 - enterT) * 16;

      ctx.font = fontBold;
      const killerW = item.killerName ? ctx.measureText(item.killerName).width : 0;
      const victimW = ctx.measureText(item.victimName).width;
      const badge = item.badge || KILL_WEAPON_BADGES.bullet;
      ctx.font = fontBadge;
      const badgeTextW = ctx.measureText(badge.label).width;
      const badgeW = Math.ceil(badgeTextW + badgePadX * 2);

      const padLeft = 11;
      const padRight = 10;
      const gapText = 6;
      const contentW = item.killerName
        ? killerW + gapText + badgeW + gapText + victimW
        : victimW + gapText + badgeW;
      const cardW = Math.ceil(padLeft + contentW + padRight);
      const x = Math.round(cssWidth - rightMargin - cardW + slideX);

      ctx.globalAlpha = alpha;

      // Soft drop shadow + Pure 4399 translucent light card
      ctx.fillStyle = 'rgba(0, 0, 0, 0.08)';
      drawRoundedRect(ctx, x, y + 2, cardW, cardH, 6);
      ctx.fill();

      ctx.fillStyle = 'rgba(255, 255, 255, 0.94)';
      drawRoundedRect(ctx, x, y, cardW, cardH, 6);
      ctx.fill();

      ctx.strokeStyle = 'rgba(77, 77, 77, 0.35)';
      ctx.lineWidth = 1;
      ctx.stroke();

      // Colored left accent stripe
      const accentColor = item.killerColor || item.victimColor || '#E61919';
      ctx.fillStyle = accentColor;
      drawRoundedRect(ctx, x, y, 4, cardH, 3);
      ctx.fill();

      const midY = y + cardH * 0.5 + 0.5;
      const badgeY = y + (cardH - badgeH) * 0.5;
      let tx = x + padLeft;
      ctx.textAlign = 'left';

      const drawWeaponPill = (bx) => {
        ctx.fillStyle = badge.bg;
        drawRoundedRect(ctx, bx, badgeY, badgeW, badgeH, 4);
        ctx.fill();
        ctx.strokeStyle = badge.border;
        ctx.lineWidth = 1;
        ctx.stroke();
        ctx.font = fontBadge;
        ctx.fillStyle = badge.text;
        ctx.textAlign = 'center';
        ctx.fillText(badge.label, bx + badgeW * 0.5, midY);
        ctx.textAlign = 'left';
      };

      if (item.killerName) {
        ctx.font = fontBold;
        ctx.fillStyle = item.killerColor || '#1E1E1E';
        ctx.fillText(item.killerName, tx, midY);
        tx += killerW + gapText;

        drawWeaponPill(tx);
        tx += badgeW + gapText;

        ctx.font = fontBold;
        ctx.fillStyle = item.victimColor || '#1E1E1E';
        ctx.fillText(item.victimName, tx, midY);
      } else {
        ctx.font = fontBold;
        ctx.fillStyle = item.victimColor || '#1E1E1E';
        ctx.fillText(item.victimName, tx, midY);
        tx += victimW + gapText;

        drawWeaponPill(tx);
      }

      y += cardH + gap;
    }

    ctx.restore();
  }
}

// ============================================================================
// Pure 4399 Canvas Renderer with Offscreen Maze Cache, Score Smoke & Parity Overlays
// ============================================================================
export class Renderer4399 {
  constructor(canvas, sprites, vfx) {
    this.canvas = canvas;
    this.ctx = canvas.getContext('2d', { alpha: false });
    this.sprites = sprites;
    this.vfx = vfx;

    this.arenaCache = document.createElement('canvas');
    this.arenaCacheCtx = this.arenaCache.getContext('2d', { alpha: false });
    this.arenaKey = '';
    this.cssWidth = 800;
    this.cssHeight = 520;
    this.dpr = 1;
    this.showProbes = false; // Toggled via P hotkey (Desktop parity!)
    this._needsResize = true;
    const markDirty = () => {
      this._needsResize = true;
    };
    window.addEventListener('resize', markDirty, { passive: true });
    window.addEventListener('orientationchange', markDirty, { passive: true });
    if (typeof ResizeObserver !== 'undefined') {
      this._resizeObserver = new ResizeObserver(markDirty);
      this._resizeObserver.observe(canvas);
    }
  }

  _getViewportSize() {
    const el = document.getElementById('appViewport');
    if (el && el.clientWidth > 0 && el.clientHeight > 0) {
      return { w: el.clientWidth, h: el.clientHeight };
    }
    return {
      w: Math.max(1, window.innerWidth),
      h: Math.max(1, window.innerHeight),
    };
  }

  resize() {
    this._needsResize = false;
    // Full crisp DPR: up to 2.5x on mobile Retina & 3.0x on desktop HiDPI!
    const maxDpr = IS_MOBILE_DEVICE ? 2.5 : 3.0;
    const dpr = Math.min(window.devicePixelRatio || 1, maxDpr);
    const rawW = this.canvas.clientWidth || this._getViewportSize().w;
    const rawH = this.canvas.clientHeight || this._getViewportSize().h;
    const w = Math.max(240, Math.round(rawW));
    const h = Math.max(180, Math.round(rawH));
    const bw = Math.round(w * dpr);
    const bh = Math.round(h * dpr);
    if (
      this.canvas.width !== bw ||
      this.canvas.height !== bh ||
      this.cssWidth !== w ||
      this.cssHeight !== h ||
      this.dpr !== dpr
    ) {
      this.canvas.width = bw;
      this.canvas.height = bh;
      this.cssWidth = w;
      this.cssHeight = h;
      this.dpr = dpr;
      this.resetArenaCache();
    }
  }

  resetArenaCache() {
    this.arenaKey = '';
  }

  /**
   * Exact floored arena layout matching Desktop render.rs:422-441, 708-742.
   */
  _computeLayout(snap, replayDockVisible = false) {
    const dims = Array.isArray(snap.dimensions) ? snap.dimensions : [10, 7];
    const scale = Number(snap.scale) || 50;
    const worldW = Math.floor(dims[0] * scale);
    const worldH = Math.floor(dims[1] * scale);
    const halfWall = Math.floor(scale / 16);
    const border = halfWall + 1;
    const pad = border + 4;

    const isPortrait = this.cssWidth < 700 && this.cssHeight > this.cssWidth;
    let leftPad;
    let rightPad;
    let topPad;
    let bottomPad;
    if (isPortrait) {
      leftPad = 10;
      rightPad = 76;
      topPad = 94;
      bottomPad = replayDockVisible ? 64 : 16;
    } else if (this.cssWidth >= 1024 && this.cssHeight > 540) {
      leftPad = 176;
      rightPad = 104;
      topPad = 10;
      bottomPad = replayDockVisible ? 58 : 10;
    } else {
      leftPad = 148;
      rightPad = 86;
      topPad = 6;
      bottomPad = replayDockVisible ? 52 : 6;
    }

    // Dynamically honor actual scaled .left-rail and .right-rail widths so wide mazes & Kill Feed never overlap HUD!
    if (!isPortrait && typeof document !== 'undefined') {
      const lr = document.querySelector('.left-rail');
      if (lr) {
        const rect = lr.getBoundingClientRect();
        if (rect.width > 0 && rect.right < this.cssWidth * 0.42) {
          leftPad = Math.max(leftPad, Math.ceil(rect.right) + 12);
        }
      }
      const rr = document.querySelector('.right-rail');
      if (rr) {
        const rect = rr.getBoundingClientRect();
        if (rect.width > 0 && rect.left > this.cssWidth * 0.58) {
          rightPad = Math.max(rightPad, Math.ceil(this.cssWidth - rect.left) + 12);
        }
      }
    }

    const availW = Math.max(120, this.cssWidth - leftPad - rightPad);
    const availH = Math.max(120, this.cssHeight - topPad - bottomPad);
    const viewScale = Math.min(availW / (worldW + pad * 2), availH / (worldH + pad * 2));
    const drawW = worldW * viewScale;
    const drawH = worldH * viewScale;
    const padPx = pad * viewScale;

    // Snap integer ox/oy to eliminate sub-pixel seams between floor, walls, and 1px outer black frame!
    const idealOx = (this.cssWidth - drawW) * 0.5;
    const minOx = leftPad + padPx;
    const maxOx = this.cssWidth - rightPad - drawW - padPx;
    const ox = Math.round(minOx <= maxOx ? clamp(idealOx, minOx, maxOx) : leftPad + (availW - drawW) * 0.5);
    const oy = Math.round(topPad + (availH - drawH) * 0.5);
    return { worldW, worldH, scale, halfWall, border, viewScale, ox, oy, drawW, drawH, rightPad };
  }

  _ensureArenaCache(snap, layout) {
    const walls = Array.isArray(snap.walls) ? snap.walls : [];
    const dims = Array.isArray(snap.dimensions) ? snap.dimensions : [10, 7];
    let h1 = 0x811c9dc5;
    let h2 = 0x9e3779b9;
    for (let i = 0; i < walls.length; i++) {
      const w = walls[i];
      const x0 = Math.round(w[0]) | 0;
      const y0 = Math.round(w[1]) | 0;
      const x1 = Math.round(w[2]) | 0;
      const y1 = Math.round(w[3]) | 0;

      h1 = Math.imul(h1 ^ x0, 0x01000193);
      h1 = Math.imul(h1 ^ y0, 0x01000193);
      h1 = Math.imul(h1 ^ x1, 0x01000193);
      h1 = Math.imul(h1 ^ y1, 0x01000193);

      h2 = Math.imul(h2 ^ (x0 + Math.imul(i + 1, 0x85ebca6b)), 0xc2b2ae35);
      h2 = ((h2 << 13) | (h2 >>> 19)) ^ y0;
      h2 = Math.imul(h2 ^ x1, 0x27d4eb2f);
      h2 = ((h2 << 15) | (h2 >>> 17)) ^ y1;
      h2 = Math.imul(h2, 0x165667b1);
    }
    h1 ^= h1 >>> 16;
    h1 = Math.imul(h1, 0x85ebca6b);
    h1 ^= h1 >>> 13;
    h2 ^= h2 >>> 16;
    h2 = Math.imul(h2, 0xc2b2ae35);
    h2 ^= h2 >>> 13;
    const wallHash = `${(h1 >>> 0).toString(36)}_${(h2 >>> 0).toString(36)}`;
    const key = `${snap.round}|${dims[0]}x${dims[1]}|${walls.length}|${wallHash}|${this.canvas.width}x${this.canvas.height}|${snap.scale}|${layout.ox},${layout.oy}`;
    if (this.arenaKey === key) return;
    this.arenaKey = key;

    this.arenaCache.width = this.canvas.width;
    this.arenaCache.height = this.canvas.height;
    const c = this.arenaCacheCtx;
    c.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);

    // Pure 4399 outer white canvas
    c.fillStyle = '#FFFFFF';
    c.fillRect(0, 0, this.cssWidth, this.cssHeight);

    const { ox, oy, worldW, worldH, viewScale, halfWall, border } = layout;
    const drawW = worldW * viewScale;
    const drawH = worldH * viewScale;
    // Exact Desktop render.rs:714-741 proportions: wall width = 2 * floor(scale/16),
    // outer black border = halfWall + 1, ensuring the 1px outer black frame is NEVER swallowed by walls!
    const wallWidthPx = Math.max(1, 2 * halfWall * viewScale);
    const outerExtraPx = Math.max(1 / this.dpr, (border - halfWall) * viewScale);
    const borderPx = wallWidthPx * 0.5 + outerExtraPx;

    c.fillStyle = '#000000';
    c.fillRect(ox - borderPx, oy - borderPx, drawW + 2 * borderPx, drawH + 2 * borderPx);
    c.fillStyle = '#E6E6E6';
    c.fillRect(ox, oy, drawW, drawH);

    // #4D4D4D square-cap walls snapped to floored world endpoints
    if (walls.length > 0) {
      c.strokeStyle = '#4D4D4D';
      c.lineWidth = wallWidthPx;
      c.lineCap = 'square';
      c.beginPath();
      for (let i = 0; i < walls.length; i++) {
        const w = walls[i];
        c.moveTo(ox + Math.floor(w[0]) * viewScale, oy + Math.floor(w[1]) * viewScale);
        c.lineTo(ox + Math.floor(w[2]) * viewScale, oy + Math.floor(w[3]) * viewScale);
      }
      c.stroke();
    }
  }

  render(snap, alpha, modeLabel, emptyMessage, spectatorCtx = null) {
    if (this._needsResize || this.canvas.width === 0) {
      this.resize();
    }
    const ctx = this.ctx;

    if (!snap || !snap.valid) {
      ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
      ctx.fillStyle = '#F7F7F7';
      ctx.fillRect(0, 0, this.cssWidth, this.cssHeight);
      ctx.fillStyle = '#555555';
      ctx.font = '700 15px "Microsoft YaHei", system-ui, sans-serif';
      ctx.textAlign = 'center';
      ctx.fillText(emptyMessage || '等待战场状态...', this.cssWidth * 0.5, this.cssHeight * 0.5);
      return;
    }

    const replayDockVisible = Boolean(spectatorCtx && spectatorCtx.replayDockVisible);
    const layout = this._computeLayout(snap, replayDockVisible);
    this.lastLayout = layout;
    this._ensureArenaCache(snap, layout);

    // Physical-pixel snapped shake matching Desktop vfx.rs:850-856 (zero sub-pixel drift!)
    const physShake =
      typeof this.vfx.getShakePhysicalPixels === 'function'
        ? this.vfx.getShakePhysicalPixels(layout.viewScale, this.dpr)
        : { x: 0, y: 0 };
    const ox = layout.ox + physShake.x / this.dpr;
    const oy = layout.oy + physShake.y / this.dpr;
    const viewScale = layout.viewScale;
    const unit = layout.scale / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);
    const teleportLimit = layout.scale * 1.5;

    // 1. Blit cached static arena background at exact snapped physical pixels
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    if (physShake.x !== 0 || physShake.y !== 0) {
      ctx.fillStyle = '#FFFFFF';
      ctx.fillRect(0, 0, this.canvas.width, this.canvas.height);
    }
    ctx.drawImage(this.arenaCache, physShake.x, physShake.y);

    // Switch to logical CSS coordinates for vector & sprite layers
    ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);

    // 1.5. Tank movement trails UNDERNEATH ground dust clouds, crates, aimers, and tanks (Desktop parity!)
    if (spectatorCtx && spectatorCtx.showTrails && spectatorCtx.overlay) {
      spectatorCtx.overlay.drawTrails(ctx, snap, ox, oy, unit, viewScale);
    }

    // 2. Ground dust clouds
    this.vfx.drawGroundClouds(ctx, ox, oy, viewScale);

    // 3. Crates (smoothly interpolated landing bounce scale!)
    if (Array.isArray(snap.crates)) {
      for (const crate of snap.crates) {
        this.sprites.drawCrate(ctx, ox, oy, crate, unit, viewScale, alpha);
      }
    }

    // Build El Toro lookup map from equipment
    const toroByOwner = new Map();
    if (Array.isArray(snap.equipment)) {
      for (const eq of snap.equipment) {
        const k = String(eq.kind || eq.type || '').toLowerCase();
        if (k === 'el_toro' || k === 'eltoro') {
          toroByOwner.set(Number(eq.owner) || 0, eq);
        }
      }
    }

    // Compute smoothly interpolated tank poses
    const tankPoses = new Map();
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
    for (const t of tanks) {
      const px = t.px !== undefined ? Number(t.px) : Number(t.x);
      const py = t.py !== undefined ? Number(t.py) : Number(t.y);
      const pa = t.pangle !== undefined ? Number(t.pangle) : Number(t.angle);
      const x = Number(t.x);
      const y = Number(t.y);
      const a = Number(t.angle);
      const jumped = Math.hypot(x - px, y - py) > teleportLimit || (t.palive === false && t.alive);
      const ix = jumped ? x : lerp(px, x, alpha);
      const iy = jumped ? y : lerp(py, y, alpha);
      const ia = jumped ? a : lerpAngleDeg(pa, a, alpha);
      tankPoses.set(t.id, { x: ix, y: iy, angle: ia });
    }

    // 4. Laser aimer dotted reflection (interpolated muzzle!)
    this.vfx.drawAimers(ctx, snap, ox, oy, viewScale, tankPoses);

    // 5. El Toro charge trails
    this.vfx.drawToroTrails(ctx, snap, ox, oy, viewScale);

    // 6. Alive tanks (hull + turret + optional El Toro charging horn highlight)
    for (const t of tanks) {
      if (!t.alive) continue;
      const pose = tankPoses.get(t.id);
      const toroEq = toroByOwner.get(t.id);
      const hasToro = Boolean(toroEq);
      const tankScale = Number(t.tank_scale) || unit * 0.25;
      const teamId = resolveEffectiveTeamId(snap, t.id);
      const slotName = getSlotName(snap, t.id);

      this.sprites.drawTank(
        ctx,
        ox,
        oy,
        pose.x,
        pose.y,
        pose.angle,
        tankScale,
        t.weapon,
        t.turret_variant,
        hasToro,
        t.id,
        aiMask,
        viewScale,
        isTeam2v2,
        teamId,
        slotName
      );

      if (hasToro) {
        const phaseStr = String(toroEq.phase || '').toLowerCase();
        if (phaseStr.includes('charg')) {
          this.vfx.drawToroHighlight(ctx, ox, oy, pose.x, pose.y, pose.angle, unit, viewScale, toroEq);
        }
      }

      // Subtle indicator arrow above local player's tank in online/multiplayer matches (when labels are off)
      if (
        !(spectatorCtx && spectatorCtx.labelMode && spectatorCtx.labelMode !== 'hidden') &&
        snap.your_slot !== null &&
        snap.your_slot !== undefined &&
        t.id === snap.your_slot &&
        tanks.length > 2
      ) {
        const sx = ox + pose.x * viewScale;
        const sy = oy + (pose.y - 16 * unit) * viewScale;
        ctx.save();
        ctx.fillStyle = getTeamColors(t.id, aiMask, isTeam2v2, teamId, slotName).badge;
        ctx.strokeStyle = '#FFFFFF';
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.moveTo(sx, sy + 5);
        ctx.lineTo(sx - 5, sy - 3);
        ctx.lineTo(sx + 5, sy - 3);
        ctx.closePath();
        ctx.fill();
        ctx.stroke();
        ctx.restore();
      }
    }

    // 7. Remote RC signal waves (antenna-anchored + interpolated missile target!)
    this.vfx.drawRemoteWaves(ctx, snap, ox, oy, viewScale, tankPoses, alpha);

    // 8. Death rays (exact Desktop dual counter-scrolling plasma waves + wall lightning!)
    this.vfx.drawDeathRays(ctx, snap, ox, oy, viewScale, alpha);

    // 9. Mines (optional P-probe trigger ring + warning pulse + blinking sprite with teamId & slotName)
    if (Array.isArray(snap.mines)) {
      for (const mine of snap.mines) {
        const ownerId = Number(mine.owner) || 0;
        const mTeam = resolveEffectiveTeamId(snap, ownerId);
        const mSlotName = getSlotName(snap, ownerId);
        if (this.showProbes) {
          this._drawMineProbe(ctx, mine, ox, oy, unit, viewScale);
        }
        this.vfx.drawMineWarning(ctx, mine, ox, oy, unit, aiMask, viewScale, isTeam2v2, mTeam, mSlotName);
        this.sprites.drawMine(ctx, ox, oy, mine, unit, aiMask, viewScale, isTeam2v2, mTeam, mSlotName);
      }
    }

    // 10. Shields (translucent team disc + hex impact ripple + wave)
    this.vfx.drawShields(ctx, snap, ox, oy, viewScale, tankPoses);

    // 11. Air smoke clouds, sparks & hull debris
    this.vfx.drawAirParticles(ctx, ox, oy, viewScale);

    // 12. Standard bullets (exact Desktop 4399 outline + glint!)
    if (Array.isArray(snap.bullets) && snap.bullets.length > 0) {
      ctx.save();
      for (const b of snap.bullets) {
        const px = b.px !== undefined ? Number(b.px) : Number(b.x);
        const py = b.py !== undefined ? Number(b.py) : Number(b.y);
        const x = Number(b.x);
        const y = Number(b.y);
        const jumped = Math.hypot(x - px, y - py) > teleportLimit;
        const ix = jumped ? x : lerp(px, x, alpha);
        const iy = jumped ? y : lerp(py, y, alpha);
        const ownerId = Number(b.owner) || 0;
        const bTeam = resolveEffectiveTeamId(snap, ownerId);
        const bSlotName = getSlotName(snap, ownerId);
        this._drawTeamBullet(ctx, ox, oy, ix, iy, ownerId, aiMask, unit, viewScale, isTeam2v2, bTeam, bSlotName);
      }
      ctx.restore();
    }

    // 13. Special projectiles (smooth fragment popacity -> opacity interpolation + teamId & slotName!)
    if (Array.isArray(snap.projectiles)) {
      for (const p of snap.projectiles) {
        const px = p.px !== undefined ? Number(p.px) : Number(p.x);
        const py = p.py !== undefined ? Number(p.py) : Number(p.y);
        const pa = p.pangle !== undefined ? Number(p.pangle) : Number(p.angle || 0);
        const x = Number(p.x);
        const y = Number(p.y);
        const a = Number(p.angle || 0);
        const jumped = Math.hypot(x - px, y - py) > teleportLimit;
        const ix = jumped ? x : lerp(px, x, alpha);
        const iy = jumped ? y : lerp(py, y, alpha);
        const ia = jumped ? a : lerpAngleDeg(pa, a, alpha);

        const opNow = p.opacity !== undefined ? Number(p.opacity) : 1.0;
        const opPrev = p.popacity !== undefined ? Number(p.popacity) : opNow;
        const interpOp = jumped ? opNow : lerp(opPrev, opNow, alpha);
        const drawProj = interpOp === opNow ? p : { ...p, opacity: interpOp };

        const ownerId = Number(p.owner) || 0;
        const pTeam = resolveEffectiveTeamId(snap, ownerId);
        const pSlotName = getSlotName(snap, ownerId);
        this.sprites.drawProjectile(
          ctx,
          ox,
          oy,
          drawProj,
          ix,
          iy,
          ia,
          unit,
          aiMask,
          viewScale,
          isTeam2v2,
          pTeam,
          pSlotName
        );
      }
    }

    // 14. Blast flashes
    this.vfx.drawBlastFlashes(ctx, ox, oy, viewScale);

    // 15. Fired laser beams
    this.vfx.drawLasers(ctx, snap, ox, oy, viewScale);

    // 15.2. Optional Collision Probe dots (P hotkey, matching Desktop render.rs:1048-1054)
    if (this.showProbes) {
      this._drawTankProbes(ctx, tanks, tankPoses, toroByOwner, ox, oy, unit, viewScale);
    }

    // 15.3. Authentic 4399 Mouse Control Reticle (scopeCross + 60px tethered scopeCircle)
    if (
      spectatorCtx &&
      spectatorCtx.mouseControl &&
      spectatorCtx.mouseSlot !== null &&
      spectatorCtx.mouseSlot !== undefined
    ) {
      const mSlot = spectatorCtx.mouseSlot;
      const mTeam = resolveEffectiveTeamId(snap, mSlot);
      const mName = getSlotName(snap, mSlot);
      const mColor = getTeamColors(mSlot, aiMask, isTeam2v2, mTeam, mName).badge;
      spectatorCtx.mouseControl.drawScope(
        ctx,
        snap,
        layout,
        tankPoses,
        mSlot,
        mColor,
        this.sprites
      );
    }

    // 15.5. World-scaled overhead tank labels (L cycles 透标 -> 精简 -> 关)
    if (spectatorCtx && spectatorCtx.labelMode && spectatorCtx.labelMode !== 'hidden' && spectatorCtx.overlay) {
      spectatorCtx.overlay.drawLabels(
        ctx,
        snap,
        ox,
        oy,
        unit,
        viewScale,
        tankPoses,
        this.cssWidth,
        this.cssHeight,
        spectatorCtx.labelMode
      );
    }

    // 16. Authoritative Kill Feed toast with weapon badges (kept clear of Right Side Rail, 3.5s fade)
    if (spectatorCtx && spectatorCtx.overlay) {
      spectatorCtx.overlay.drawKillFeed(
        ctx,
        this.cssWidth,
        spectatorCtx.nowMs || performance.now(),
        (layout.rightPad || 104) + 6
      );
    }

    // 17. Round-end Winner / Draw Summary Banner (Desktop menus.rs:2265-2295 parity!)
    this._drawRoundSummaryBanner(ctx, snap, layout);

    // 18. Classic 12-tick 6-puff Score-Increment Smoke Burst over HUD score cards!
    if (spectatorCtx && spectatorCtx.hudController) {
      spectatorCtx.hudController.drawScoreSmokes(ctx, spectatorCtx.nowMs || performance.now(), this.canvas);
    }
  }

  /**
   * Exact Desktop 4399 standard bullet (render.rs:915-933):
   * - Outer ring: #1E232B @ alpha 245/255, r = 3.05 * unit
   * - Core: team color (or Laika #3D4552) @ alpha 255/255, r = 2.25 * unit
   * - Glint: (-0.65 * unit, -0.65 * unit), r = 0.85 * unit, white @ 215/255 (Laika) / 165/255 (standard)
   */
  _drawTeamBullet(ctx, ox, oy, x, y, owner, aiMask, unit, viewScale, isTeam2v2 = false, teamId = null, slotName = undefined) {
    const sx = ox + x * viewScale;
    const sy = oy + y * viewScale;
    const s = unit * viewScale;
    const laika = teamId === null && isLaikaSlot(owner, aiMask, isTeam2v2, slotName);
    const colors = getTeamColors(owner, aiMask, isTeam2v2, teamId, slotName);
    const bodyColor = laika ? '#3D4552' : colors.vecTurret || colors.badge;
    const glintAlpha = laika ? 215 / 255 : 165 / 255;

    // Outer ring (#1E232B @ 245/255)
    ctx.beginPath();
    ctx.arc(sx, sy, 3.05 * s, 0, Math.PI * 2);
    ctx.fillStyle = 'rgba(30, 35, 43, 0.961)';
    ctx.fill();

    // Vivid team-colored core
    ctx.beginPath();
    ctx.arc(sx, sy, 2.25 * s, 0, Math.PI * 2);
    ctx.fillStyle = bodyColor;
    ctx.fill();

    // Upper-left specular highlight (-0.65*u, -0.65*u, r = 0.85*u)
    ctx.beginPath();
    ctx.arc(sx - 0.65 * s, sy - 0.65 * s, 0.85 * s, 0, Math.PI * 2);
    ctx.fillStyle = `rgba(255, 255, 255, ${glintAlpha.toFixed(3)})`;
    ctx.fill();
  }

  _drawMineProbe(ctx, mine, ox, oy, unit, viewScale) {
    const sx = ox + Number(mine.x) * viewScale;
    const sy = oy + Number(mine.y) * viewScale;
    const trigR = Number(mine.trigger_radius);
    ctx.save();
    if (Number.isFinite(trigR) && trigR > 0) {
      ctx.beginPath();
      ctx.arc(sx, sy, trigR * viewScale, 0, Math.PI * 2);
      ctx.strokeStyle = 'rgba(174, 71, 23, 0.686)'; // PROBE 0xAE4717 @ 175/255
      ctx.lineWidth = Math.max(1, unit * viewScale);
      ctx.stroke();
    }
    if ((Number(mine.opacity) || 0) <= 0.01) {
      ctx.beginPath();
      ctx.arc(sx, sy, Math.max(1.5, 1.3 * unit * viewScale), 0, Math.PI * 2);
      ctx.fillStyle = 'rgba(174, 71, 23, 0.804)'; // PROBE @ 205/255
      ctx.fill();
    }
    ctx.restore();
  }

  _drawTankProbes(ctx, tanks, tankPoses, toroByOwner, ox, oy, unit, viewScale) {
    ctx.save();
    ctx.fillStyle = '#AE4717'; // Desktop render.rs PROBE = 0xAE4717
    const dotR = Math.max(1.4, 1.5 * viewScale);
    for (const t of tanks) {
      if (!t.alive) continue;
      const pose = tankPoses.get(t.id);
      if (!pose) continue;
      const tankScale = Number(t.tank_scale) || unit * 0.25;
      const wKey = normalizeWeaponKey(t.weapon);
      const hasToro = toroByOwner.has(t.id);
      const spent =
        (wKey === 'homing' || wKey === 'remote') &&
        typeof t.turret_variant === 'string' &&
        t.turret_variant.includes('spent');
      const localPts = getTankLocalProbes(wKey, hasToro, spent);
      const rad = (pose.angle * Math.PI) / 180;
      const sin = Math.sin(rad);
      const cos = Math.cos(rad);
      for (let i = 0; i < localPts.length; i++) {
        const lx = localPts[i][0];
        const ly = localPts[i][1];
        const wx = pose.x + tankScale * (cos * lx - sin * ly);
        const wy = pose.y + tankScale * (sin * lx + cos * ly);
        ctx.beginPath();
        ctx.arc(ox + wx * viewScale, oy + wy * viewScale, dotR, 0, Math.PI * 2);
        ctx.fill();
      }
    }
    ctx.restore();
  }

  /**
   * Desktop-style crisp centered white rounded round-end summary banner (menus.rs:2265-2295).
   * Shown during settlement/frozen (`snap.frozen || snap.phase === 'frozen' || snap.phase === 'reset' || snap.phase === 'ending'`).
   */
  _drawRoundSummaryBanner(ctx, snap, layout) {
    const phase = String(snap.phase || '').toLowerCase();
    const isEnd = Boolean(snap.frozen || phase === 'frozen' || phase === 'reset' || phase === 'ending');
    if (!isEnd) return;

    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);
    const hasTeams = hasExplicitTeams(snap);

    let winnerLabel = null;
    let accentHex = '#E61919';
    let isDraw = false;

    const aliveTanks = tanks.filter((t) => t.alive);
    if (hasTeams && aliveTanks.length > 0) {
      const aliveTeams = new Set(aliveTanks.map((t) => resolveEffectiveTeamId(snap, t.id)));
      if (aliveTeams.size === 1) {
        const winTeam = Array.from(aliveTeams)[0];
        const teamMeta = CUSTOM_TEAM_PALETTE[winTeam % CUSTOM_TEAM_PALETTE.length];
        winnerLabel = `${teamMeta ? teamMeta.name : `队伍 ${winTeam + 1}`} 获胜`;
        accentHex = teamMeta ? teamMeta.badge : '#E61919';
      } else {
        isDraw = true;
      }
    } else if (snap.winner_slot !== null && snap.winner_slot !== undefined) {
      const wid = Number(snap.winner_slot);
      const wName = truncateLabel(getTankDisplayName(snap, wid), 14);
      const wTeam = resolveEffectiveTeamId(snap, wid);
      const wCol = getTeamColors(wid, aiMask, isTeam2v2, wTeam, getSlotName(snap, wid));
      winnerLabel = `${wName} 获胜`;
      accentHex = wCol.badge || '#E61919';
    } else if (aliveTanks.length === 1) {
      const sole = aliveTanks[0];
      const wName = truncateLabel(getTankDisplayName(snap, sole.id), 14);
      const wTeam = resolveEffectiveTeamId(snap, sole.id);
      const wCol = getTeamColors(sole.id, aiMask, isTeam2v2, wTeam, getSlotName(snap, sole.id));
      winnerLabel = `${wName} 获胜`;
      accentHex = wCol.badge || '#E61919';
    } else {
      isDraw = true;
    }

    const label = isDraw ? '平局' : winnerLabel || '平局';
    const highlight = isDraw ? '#595959' : accentHex;

    ctx.save();
    const font = '900 18px "Microsoft YaHei", "PingFang SC", system-ui, sans-serif';
    ctx.font = font;
    const textW = ctx.measureText(label).width;
    const bannerH = 44;
    const badgeSize = 28;
    const bannerW = Math.max(204, Math.ceil(textW + badgeSize + 44));
    const bx = Math.round(layout.ox + (layout.drawW - bannerW) * 0.5);
    const by = Math.max(14, Math.round(layout.oy + 18));

    // Soft drop shadow (menus.rs:2284)
    ctx.fillStyle = 'rgba(0, 0, 0, 0.14)';
    drawRoundedRect(ctx, bx, by + 3, bannerW, bannerH, 9);
    ctx.fill();

    // Crisp white rounded card + colored border (menus.rs:2285)
    ctx.fillStyle = 'rgba(255, 255, 255, 0.965)';
    drawRoundedRect(ctx, bx, by, bannerW, bannerH, 9);
    ctx.fill();
    ctx.strokeStyle = highlight;
    ctx.lineWidth = 2;
    ctx.stroke();

    // Left colored badge square with white ✓ or = symbol (menus.rs:2286-2287)
    const badgeX = bx + 10;
    const badgeY = by + (bannerH - badgeSize) * 0.5;
    ctx.fillStyle = highlight;
    drawRoundedRect(ctx, badgeX, badgeY, badgeSize, badgeSize, 6);
    ctx.fill();

    const cx = badgeX + badgeSize * 0.5;
    const cy = badgeY + badgeSize * 0.5;
    ctx.strokeStyle = '#FFFFFF';
    ctx.lineWidth = 2.4;
    ctx.lineCap = 'round';
    ctx.lineJoin = 'round';
    ctx.beginPath();
    if (isDraw) {
      ctx.moveTo(cx - 5.5, cy - 2.8);
      ctx.lineTo(cx + 5.5, cy - 2.8);
      ctx.moveTo(cx - 5.5, cy + 2.8);
      ctx.lineTo(cx + 5.5, cy + 2.8);
    } else {
      ctx.moveTo(cx - 5.5, cy + 0.2);
      ctx.lineTo(cx - 1.5, cy + 4.4);
      ctx.lineTo(cx + 6.2, cy - 4.8);
    }
    ctx.stroke();

    // Centered bold label text
    ctx.fillStyle = '#1E1E1E';
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    const textCenterX = badgeX + badgeSize + (bx + bannerW - (badgeX + badgeSize)) * 0.5;
    ctx.fillText(label, textCenterX, by + bannerH * 0.5 + 0.5);
    ctx.restore();
  }
}

// ============================================================================
// HUD Strip, Score-Increment 6-Puff Smoke Tracker & HiDPI Laika Portrait Controller
// ============================================================================
export class HudController {
  constructor(dom, sprites) {
    this.dom = dom;
    this.sprites = sprites;
    this.lastScoreKey = '';
    this.lastLaikaPose = '';
    this.lastLaikaDpr = 0;
    this.lastRailModeText = '';
    this.prevScores = new Map(); // tankId -> score
    this.scoreSmokes = new Map(); // tankId -> startMs (12-tick 6-puff burst!)
  }

  reset() {
    this.lastScoreKey = '';
    this.lastLaikaPose = '';
    this.prevScores.clear();
    this.scoreSmokes.clear();
  }

  update(snap, ctxState) {
    const nowMs = ctxState.nowMs || performance.now();
    if (!snap || !snap.valid) {
      if (this.lastScoreKey !== '__empty__') {
        this.lastScoreKey = '__empty__';
        this.dom.scoreCards?.replaceChildren();
        this.dom.laikaBox?.classList.add('hidden');
        this.dom.teamScorePill?.classList.add('hidden');
        this.prevScores.clear();
      }
      return;
    }

    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
    const names = Array.isArray(snap.names) ? snap.names : [];
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);
    const hasTeams = hasExplicitTeams(snap);

    // Detect score increments -> trigger classic 12-tick 6-puff smoke burst!
    for (const t of tanks) {
      const score = Number(t.score) || 0;
      const prev = this.prevScores.get(t.id);
      if (prev !== undefined && score > prev) {
        this.scoreSmokes.set(t.id, nowMs);
      }
      this.prevScores.set(t.id, score);
    }

    const equipByOwner = new Map();
    if (Array.isArray(snap.equipment)) {
      for (const eq of snap.equipment) {
        if (eq && eq.owner !== undefined && eq.owner !== null) {
          equipByOwner.set(Number(eq.owner), eq);
        }
      }
    }

    // Status pill: Round + Mode + Live Aftermath Countdown + Live Laika AI Action!
    if (this.dom.railModePill) {
      const roundNum = Number(snap.round) || 1;
      let modeTag = '经典';
      if (ctxState.activeTab === 'replay') {
        modeTag = ctxState.replayInfo?.takeover ? '残局接管' : '回放';
      } else if (isTeam2v2) {
        modeTag = '2v2团队';
      } else if (hasTeams) {
        modeTag = '团队战';
      } else if (snap.brawl_mode) {
        modeTag = '护盾乱斗';
      } else if (ctxState.activeDuelBotName) {
        modeTag = `vs ${ctxState.activeDuelBotName}`;
      } else if (ctxState.activeTab === 'online') {
        modeTag = '在线联机';
      } else if (ctxState.localPreset === '2p_local') {
        modeTag = '双人同屏';
      } else if (ctxState.localPreset === '3p_local') {
        modeTag = '3人同屏(含鼠标)';
      } else if (ctxState.localPreset === '4p_large') {
        modeTag = '4P大迷宫';
      } else {
        modeTag = '经典1v1';
      }

      const extras = [];
      const aftermathTicks = Number(snap.aftermath_ticks_left) || 0;
      if (aftermathTicks > 0) {
        const secs = (aftermathTicks / 25.0).toFixed(1);
        extras.push(`余震 ${secs} 秒`);
      } else if (snap.laika_action && LAIKA_ACTION_ZH[snap.laika_action]) {
        extras.push(`Laika:${LAIKA_ACTION_ZH[snap.laika_action]}`);
      }

      const pillText =
        extras.length > 0 ? `R${roundNum} · ${modeTag} · ${extras.join(' · ')}` : `R${roundNum} · ${modeTag}`;
      if (pillText !== this.lastRailModeText) {
        this.lastRailModeText = pillText;
        this.dom.railModePill.textContent = pillText;
      }
    }

    const redTeamScore = Number(tanks[0]?.score) || 0;
    const blueTeamScore = Number(tanks[2]?.score) || 0;

    const key =
      tanks
        .map((t) => {
          const eq = equipByOwner.get(t.id);
          const eqTag = eq ? `${eq.kind}:${eq.impacts_left ?? 0}` : '';
          return `${t.id}:${t.team ?? ''}:${t.score}:${t.alive ? 1 : 0}:${t.weapon}:${t.live_bullets ?? 0}:${t.max_bullets ?? 5}:${t.mines_left ?? 0}:${eqTag}:${names[t.id] || ''}`;
        })
        .join('|') + `|ai=${aiMask}|me=${snap.your_slot}|2v2=${isTeam2v2 ? 1 : 0}`;

    if (key !== this.lastScoreKey) {
      this.lastScoreKey = key;

      if (this.dom.teamScorePill) {
        if (isTeam2v2) {
          this.dom.teamScorePill.classList.remove('hidden');
          const redSpan = document.createElement('span');
          redSpan.className = 'team-score-red';
          redSpan.textContent = `红队 ${redTeamScore}`;
          const sepSpan = document.createElement('span');
          sepSpan.className = 'team-score-sep';
          sepSpan.textContent = ':';
          const blueSpan = document.createElement('span');
          blueSpan.className = 'team-score-blue';
          blueSpan.textContent = `${blueTeamScore} 蓝队`;
          this.dom.teamScorePill.replaceChildren(redSpan, sepSpan, blueSpan);
        } else {
          this.dom.teamScorePill.classList.add('hidden');
        }
      }

      const frag = document.createDocumentFragment();
      for (const t of tanks) {
        const slotName = getSlotName(snap, t.id);
        const teamId = resolveEffectiveTeamId(snap, t.id);
        const colors = getTeamColors(t.id, aiMask, isTeam2v2, teamId, slotName);
        const card = document.createElement('div');
        card.className = 'score-card' + (!t.alive ? ' dead' : '') + (t.id === snap.your_slot ? ' mine' : '');
        card.dataset.tankId = String(t.id);

        const sw = document.createElement('div');
        sw.className = 'score-swatch';
        sw.style.background = colors.badge;

        const info = document.createElement('div');
        info.className = 'score-info';

        const nm = document.createElement('span');
        nm.className = 'score-name';
        if (isTeam2v2) {
          const teamBadge = document.createElement('span');
          teamBadge.className = 'team-tag ' + (t.id < 2 ? 'red' : 'blue');
          teamBadge.textContent = t.id < 2 ? '[红]' : '[蓝]';
          nm.appendChild(teamBadge);
        } else if (hasTeams && teamId !== null) {
          const teamBadge = document.createElement('span');
          teamBadge.className = 'team-tag';
          teamBadge.style.color = colors.badge;
          teamBadge.textContent = TEAM_PREFIX_NAMES[teamId % TEAM_PREFIX_NAMES.length] || `[队${teamId + 1}]`;
          nm.appendChild(teamBadge);
        }

        const defaultName = isTeam2v2
          ? t.id === 0
            ? 'P1'
            : (aiMask & (1 << t.id)) !== 0
              ? `AI${t.id + 1}`
              : `P${t.id + 1}`
          : isLaikaSlot(t.id, aiMask, false, slotName)
            ? 'Laika AI'
            : `P${t.id + 1}`;
        nm.appendChild(document.createTextNode(names[t.id] || defaultName));

        const wp = document.createElement('span');
        wp.className = 'score-weapon';
        const wKey = normalizeWeaponKey(t.weapon);
        if (!t.alive) {
          wp.textContent = '已击毁';
        } else {
          wp.appendChild(document.createTextNode(WEAPON_LABELS_ZH[wKey] || '普通炮弹'));
          const eq = equipByOwner.get(t.id);
          if (eq) {
            const k = String(eq.kind || eq.type || '').toLowerCase();
            if (k === 'shield') {
              const left = eq.impacts_left !== undefined ? Number(eq.impacts_left) : 2;
              const badge = document.createElement('span');
              badge.className = 'equip-tag ' + (left <= 1 ? 'shield-low' : 'shield');
              badge.textContent = `盾×${left}`;
              wp.appendChild(badge);
            } else if (k === 'el_toro' || k === 'eltoro') {
              const badge = document.createElement('span');
              badge.className = 'equip-tag toro';
              badge.textContent = '蛮牛';
              wp.appendChild(badge);
            }
          }
        }

        info.appendChild(nm);
        info.appendChild(wp);

        if (t.alive) {
          const ammo = getTankAmmoState(t, snap);
          const ammoRow = document.createElement('div');
          ammoRow.className = 'ammo-row' + (ammo.empty ? ' empty' : '');
          ammoRow.style.setProperty('--team-color', colors.badge);
          ammoRow.style.setProperty('--team-tint', hexToRgba(colors.badge, 0.16));

          if (ammo.kind === 'bullet') {
            ammoRow.title = ammo.empty
              ? `空仓 · 飞${ammo.rawLive}`
              : `剩余 ${ammo.remaining}/${ammo.max} 发 · 飞${ammo.rawLive}`;
            const pips = document.createElement('span');
            pips.className = 'ammo-pips';
            for (let i = 0; i < ammo.max; i++) {
              const pip = document.createElement('span');
              pip.className =
                i < ammo.remaining ? 'ammo-pip ready' : 'ammo-pip live' + (ammo.empty ? ' empty' : '');
              pips.appendChild(pip);
            }
            const readout = document.createElement('span');
            readout.className = 'ammo-text' + (ammo.empty ? ' empty' : '');
            readout.textContent = ammo.empty ? '空仓' : `余${ammo.remaining}/${ammo.max}`;
            ammoRow.appendChild(pips);
            ammoRow.appendChild(readout);
          } else if (ammo.kind === 'mine') {
            ammoRow.title = `剩余地雷 ${ammo.remaining}/${ammo.max} · 已布${ammo.live}`;
            const pips = document.createElement('span');
            pips.className = 'ammo-pips';
            for (let i = 0; i < ammo.max; i++) {
              const pip = document.createElement('span');
              pip.className =
                i < ammo.remaining ? 'ammo-pip mine ready' : 'ammo-pip mine live' + (ammo.empty ? ' empty' : '');
              pips.appendChild(pip);
            }
            const readout = document.createElement('span');
            readout.className = 'ammo-text' + (ammo.empty ? ' empty' : '');
            readout.textContent = `雷 ${ammo.remaining}/${ammo.max}`;
            ammoRow.appendChild(pips);
            ammoRow.appendChild(readout);
          } else {
            ammoRow.title = ammo.inFlight ? `特殊武器飞行中 (${ammo.live})` : '特殊武器就绪';
            const badge = document.createElement('span');
            badge.className = 'ammo-status ' + (ammo.inFlight ? 'in-flight' : 'ready');
            const pip = document.createElement('span');
            pip.className = ammo.inFlight ? 'ammo-pip live pulsing' : 'ammo-pip ready';
            const lbl = document.createElement('span');
            lbl.textContent = ammo.inFlight ? '飞行中' : '就绪';
            badge.appendChild(pip);
            badge.appendChild(lbl);
            ammoRow.appendChild(badge);
          }

          info.appendChild(ammoRow);
        }

        const val = document.createElement('span');
        val.className = 'score-val';
        const shownScore = isTeam2v2 ? (t.id < 2 ? redTeamScore : blueTeamScore) : t.score ?? 0;
        val.textContent = String(shownScore);

        card.appendChild(sw);
        card.appendChild(info);
        card.appendChild(val);
        frag.appendChild(card);
      }
      this.dom.scoreCards?.replaceChildren(frag);
    }

    // HiDPI Laika Portrait: ONLY show when Laika is in a 2P match (`tanks.length === 2`), matching Desktop render.rs:265!
    const slot1Name = tanks.length === 2 ? getTankDisplayName(snap, 1) : '';
    const hasLaika =
      !isTeam2v2 &&
      tanks.length === 2 &&
      (aiMask & (1 << 1)) !== 0 &&
      slot1Name.toLowerCase().startsWith('laika');

    this.dom.laikaBox?.classList.toggle('hidden', !hasLaika);
    if (hasLaika && this.dom.laikaPortraitCanvas) {
      const laikaTank = tanks[1];
      const oppDead = tanks.some((t) => t.id !== 1 && !t.alive);
      const actionZh = snap.laika_action ? LAIKA_ACTION_ZH[snap.laika_action] || '' : '';
      let pose = 'idle';
      let mood = actionZh || '作战中';
      if (laikaTank && !laikaTank.alive) {
        pose = 'growl';
        mood = '恼怒!';
      } else if (oppDead) {
        pose = 'scoff';
        mood = '得意';
      } else if ((Number(snap.effect_tick ?? snap.tick) || 0) % 90 < 3) {
        pose = 'blink';
        mood = actionZh || '作战中';
      }

      if (this.dom.laikaMood && this.dom.laikaMood.textContent !== mood) {
        this.dom.laikaMood.textContent = mood;
      }

      const dpr = Math.min(window.devicePixelRatio || 1, 3.0);
      const targetW = Math.round(68 * dpr);
      const targetH = Math.round(58 * dpr);
      const lc = this.dom.laikaPortraitCanvas;
      const sizeChanged = lc.width !== targetW || lc.height !== targetH || this.lastLaikaDpr !== dpr;
      if (sizeChanged) {
        lc.width = targetW;
        lc.height = targetH;
        lc.style.width = '68px';
        lc.style.height = '58px';
        this.lastLaikaDpr = dpr;
      }

      if (pose !== this.lastLaikaPose || sizeChanged || this.lastLaikaPose === '') {
        const sprite = this.sprites.getLaikaPortrait(pose);
        if (sprite) {
          this.lastLaikaPose = pose;
          const lctx = lc.getContext('2d');
          lctx.setTransform(dpr, 0, 0, dpr, 0, 0);
          lctx.clearRect(0, 0, 68, 58);
          lctx.imageSmoothingEnabled = true;
          if ('imageSmoothingQuality' in lctx) lctx.imageSmoothingQuality = 'high';
          // Mirror horizontally to face left like 4399 original (_xscale = -40%)
          const img = sprite.image;
          const scale = Math.min(68 / img.width, (58 * 1.45) / img.height);
          lctx.save();
          lctx.translate(34, 4);
          lctx.scale(-scale, scale);
          lctx.drawImage(img, -img.width * 0.5, 0);
          lctx.restore();
        }
      }
    }
  }

  /**
   * Draws classic 12-tick 6-puff rising score-increment smoke bursts on the main canvas,
   * anchored cleanly over the scoring player's score readout in `#scoreCards`.
   */
  drawScoreSmokes(ctx, nowMs, canvasEl) {
    if (this.scoreSmokes.size === 0 || !canvasEl) return;
    const canvasRect = canvasEl.getBoundingClientRect();
    const expired = [];

    ctx.save();
    for (const [tankId, startMs] of this.scoreSmokes.entries()) {
      const elapsed = nowMs - startMs;
      if (elapsed >= SCORE_SMOKE_DURATION_MS || elapsed < 0) {
        expired.push(tankId);
        continue;
      }
      const age = clamp(elapsed / SCORE_SMOKE_DURATION_MS, 0, 1);
      const opacity = (1 - age) * (1 - age);

      // Anchor directly over the player's score number in the left rail
      let anchorX = 134;
      let anchorY = 66 + tankId * 48;
      const card = this.dom.scoreCards?.querySelector(`.score-card[data-tank-id="${tankId}"] .score-val`);
      if (card) {
        const r = card.getBoundingClientRect();
        if (r.width > 0 && r.height > 0) {
          anchorX = r.left - canvasRect.left + r.width * 0.5;
          anchorY = r.top - canvasRect.top + r.height * 0.5;
        }
      }

      for (const puff of SCORE_SMOKE_PUFFS) {
        const px = anchorX + puff.dx * (1 + 0.45 * age);
        const py = anchorY + puff.dy - 7.0 * age;
        const radius = puff.size * (1 + 0.45 * age);
        const a = puff.alpha * opacity;
        if (a <= 0.01) continue;
        const [r, g, b] = puff.rgb;
        const grad = ctx.createRadialGradient(px, py, 0, px, py, radius);
        grad.addColorStop(0.0, `rgba(${r},${g},${b},${a.toFixed(3)})`);
        grad.addColorStop(0.55, `rgba(${r},${g},${b},${(a * 0.55).toFixed(3)})`);
        grad.addColorStop(1.0, `rgba(${r},${g},${b},0)`);
        ctx.fillStyle = grad;
        ctx.beginPath();
        ctx.arc(px, py, radius, 0, Math.PI * 2);
        ctx.fill();
      }
    }
    ctx.restore();

    for (const id of expired) {
      this.scoreSmokes.delete(id);
    }
  }
}

if (typeof window !== 'undefined') {
  window.SpectatorOverlay = SpectatorOverlay;
  window.Renderer4399 = Renderer4399;
  window.HudController = HudController;
}
