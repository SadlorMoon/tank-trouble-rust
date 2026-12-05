// Pure 4399 v4.0 Web & Mobile Client Runtime
// Supports: Local 4399 Play | Online Multiplayer (Desktop-interoperable) | Replay Workshop + Endgame Takeover
// Render Pacing: Auto (Native 60/90/120/144Hz) | 120Hz | 90Hz | 60Hz | 25Hz Native

import {
  Sprites4399,
  WEAPON_LABELS_ZH,
  getTeamColors,
  isLaikaSlot,
  normalizeWeaponKey,
  normalizeProjectileKey,
} from './sprites4399.js';
import { Audio4399 } from './audio4399.js';
import { Vfx4399 } from './vfx4399.js';

const STEP_MS = 40.0; // Authentic 4399 25Hz fixed simulation tick
const PACING_ORDER = ['auto', '120', '90', '60', '25'];
const IS_MOBILE_DEVICE = Boolean(
  (typeof window !== 'undefined' && window.matchMedia && window.matchMedia('(pointer: coarse)').matches) ||
    (typeof navigator !== 'undefined' &&
      /Android|iPhone|iPad|iPod|HarmonyOS|Huawei|Mobile/i.test(navigator.userAgent || ''))
);
const LABEL_MODE_ORDER = ['translucent', 'compact', 'hidden'];
const LABEL_MODE_NAMES = {
  translucent: '透标',
  compact: '精简',
  hidden: '关',
};
const TEXT_ENCODER = new TextEncoder();
const TEXT_DECODER = new TextDecoder('utf-8');
const TRAIL_MAX_TICKS = 28;
const KILL_FEED_DURATION_MS = 3500;
const KILL_FEED_MAX_ITEMS = 4;

const SHORT_WEAPON_LABELS_ZH = {
  bullet: '普通',
  laser: '激光',
  frag: '破片',
  gatling: '加特林',
  homing: '追踪',
  remote: '遥控',
  death_ray: '死光',
  mine: '地雷',
};

// TankInput 5-key bitmask (matches tank_core / tank_wasm contract)
const BIT_FWD = 1;
const BIT_BACK = 2;
const BIT_LEFT = 4;
const BIT_RIGHT = 8;
const BIT_FIRE = 16;

function clamp(v, lo, hi) {
  return v < lo ? lo : v > hi ? hi : v;
}

function isForceLandscapeActive() {
  return Boolean(document.body && document.body.classList.contains('force-landscape'));
}

function getAppViewportSize() {
  const el = document.getElementById('appViewport');
  if (el && el.clientWidth > 0 && el.clientHeight > 0) {
    return { w: el.clientWidth, h: el.clientHeight };
  }
  return {
    w: Math.max(1, window.innerWidth),
    h: Math.max(1, window.innerHeight),
  };
}

function viewportToAppPoint(clientX, clientY) {
  if (isForceLandscapeActive()) {
    const el = document.getElementById('appViewport');
    if (el) {
      const rect = el.getBoundingClientRect();
      return {
        x: clientY - rect.top,
        y: rect.right - clientX,
      };
    }
    return {
      x: clientY,
      y: window.innerWidth - clientX,
    };
  }
  return { x: clientX, y: clientY };
}

function lerp(a, b, t) {
  return a + (b - a) * t;
}

function lerpAngleDeg(a, b, t) {
  const diff = ((((b - a) % 360) + 540) % 360) - 180;
  return a + diff * t;
}

function hexToRgba(hex, alpha01) {
  const a = clamp(alpha01, 0, 1);
  const clean = String(hex || '#333333').replace('#', '');
  const norm = clean.length === 3 ? clean.split('').map((c) => c + c).join('') : clean;
  const n = parseInt(norm, 16) || 0;
  const r = (n >> 16) & 255;
  const g = (n >> 8) & 255;
  const b = n & 255;
  return `rgba(${r},${g},${b},${a.toFixed(3)})`;
}

function drawRoundedRect(ctx, x, y, w, h, r) {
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

function drawHaloText(ctx, text, x, y, fillStyle, haloStyle, haloWidth = 2.6) {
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

function formatDurationTicks(ticks) {
  const totalSec = Math.max(0, Number(ticks) || 0) / 25.0;
  if (totalSec < 60) {
    return `${totalSec.toFixed(1)}s`;
  }
  const mins = Math.floor(totalSec / 60);
  const rem = Math.floor(totalSec % 60);
  return `${mins}:${String(rem).padStart(2, '0')}`;
}

function getTankDisplayName(snap, tankId) {
  const names = Array.isArray(snap?.names) ? snap.names : [];
  const raw = names[tankId];
  if (typeof raw === 'string' && raw.trim() !== '') {
    return raw.trim();
  }
  const aiMask = Number(snap?.ai_mask) || 0;
  const isTeam2v2 = Boolean(snap?.team_2v2);
  if (isTeam2v2) {
    if (tankId === 0) return 'P1';
    return (aiMask & (1 << tankId)) !== 0 ? `AI${tankId + 1}` : `P${tankId + 1}`;
  }
  return isLaikaSlot(tankId, aiMask, false) ? 'Laika' : `P${tankId + 1}`;
}

function truncateLabel(text, maxChars = 14) {
  const s = String(text || '');
  return s.length > maxChars ? `${s.slice(0, maxChars - 1)}…` : s;
}

function getTankAmmoState(tank, snap) {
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

function toU64BigInt(v) {
  try {
    if (typeof v === 'bigint') return BigInt.asUintN(64, v);
    if (typeof v === 'string' && v.trim() !== '') return BigInt.asUintN(64, BigInt(v.trim()));
    if (typeof v === 'number' && Number.isFinite(v)) return BigInt.asUintN(64, BigInt(Math.trunc(v)));
  } catch (_) {}
  return 0n;
}

function randomSeedBigInt() {
  const arr = new Uint32Array(2);
  if (window.crypto && window.crypto.getRandomValues) {
    window.crypto.getRandomValues(arr);
  } else {
    arr[0] = (Math.random() * 0xffffffff) >>> 0;
    arr[1] = (Date.now() & 0xffffffff) >>> 0;
  }
  return (BigInt(arr[0]) << 32n) | BigInt(arr[1] || 1);
}

// ============================================================================
// WASM ABI Bridge
// ============================================================================
class WasmBridge {
  constructor() {
    this.exports = null;
    this.ready = false;
  }

  async load(url = './tank_wasm.wasm') {
    const imports = {};
    let instance;
    try {
      if (WebAssembly.instantiateStreaming) {
        const resp = await fetch(url, { cache: 'no-cache' });
        if (!resp.ok) throw new Error(`HTTP ${resp.status} loading ${url}`);
        const ct = resp.headers.get('content-type') || '';
        if (ct.includes('application/wasm')) {
          ({ instance } = await WebAssembly.instantiateStreaming(resp, imports));
        } else {
          const buf = await resp.arrayBuffer();
          ({ instance } = await WebAssembly.instantiate(buf, imports));
        }
      } else {
        const resp = await fetch(url, { cache: 'no-cache' });
        if (!resp.ok) throw new Error(`HTTP ${resp.status} loading ${url}`);
        const buf = await resp.arrayBuffer();
        ({ instance } = await WebAssembly.instantiate(buf, imports));
      }
    } catch (streamErr) {
      const resp = await fetch(url, { cache: 'no-cache' });
      if (!resp.ok) throw new Error(`HTTP ${resp.status} loading ${url}`);
      const buf = await resp.arrayBuffer();
      ({ instance } = await WebAssembly.instantiate(buf, imports));
    }

    this.exports = instance.exports;
    if (typeof this.exports.abi_version !== 'function') {
      throw new Error('tank_wasm.wasm missing abi_version() export');
    }
    this.ready = true;
    return this.exports.abi_version();
  }

  has(name) {
    return Boolean(this.exports && typeof this.exports[name] === 'function');
  }

  _readOutBytes(len) {
    if (!len || !this.exports) return new Uint8Array(0);
    const ptr = this.exports.out_ptr();
    const outLen = len > 0 ? len : this.exports.out_len();
    if (!outLen) return new Uint8Array(0);
    return new Uint8Array(this.exports.memory.buffer, ptr, outLen).slice();
  }

  _readOutJson(len) {
    const bytes = this._readOutBytes(len);
    if (bytes.length === 0) return null;
    try {
      return JSON.parse(TEXT_DECODER.decode(bytes));
    } catch (err) {
      console.error('[WASM] JSON parse error:', err);
      return null;
    }
  }

  _withBytes(bytes, fn) {
    const len = bytes.length;
    const ptr = len > 0 ? this.exports.wasm_alloc(len) : 0;
    try {
      if (len > 0) {
        new Uint8Array(this.exports.memory.buffer, ptr, len).set(bytes);
      }
      return fn(ptr, len);
    } finally {
      if (len > 0) {
        this.exports.wasm_dealloc(ptr, len);
      }
    }
  }

  // Mode 0: Local
  localNew(seedBigInt, tankCount, aiMask) {
    if (!this.has('local_new')) return 0;
    return this.exports.local_new(toU64BigInt(seedBigInt), tankCount >>> 0, aiMask >>> 0);
  }

  localNewConfigured(seedBigInt, tankCount, aiMask, largeMaze = 0, team2v2 = 0) {
    if (this.has('local_new_configured')) {
      return this.exports.local_new_configured(
        toU64BigInt(seedBigInt),
        tankCount >>> 0,
        aiMask >>> 0,
        largeMaze ? 1 : 0,
        team2v2 ? 1 : 0
      );
    }
    return this.localNew(seedBigInt, tankCount, aiMask);
  }

  localStep(p0Byte, p1Byte) {
    if (!this.has('local_step')) return 0;
    return this.exports.local_step(p0Byte & 0xff, p1Byte & 0xff);
  }

  localRestartRound() {
    if (!this.has('local_restart_round')) return 0;
    return this.exports.local_restart_round();
  }

  localSetWeapon(slot, weaponId) {
    if (!this.has('local_set_weapon')) return 0;
    return this.exports.local_set_weapon(slot >>> 0, weaponId >>> 0);
  }

  localSetEquipment(slot, equipId) {
    if (!this.has('local_set_equipment')) return 0;
    return this.exports.local_set_equipment(slot >>> 0, equipId >>> 0);
  }

  localSetBrawl(enabled) {
    if (!this.has('local_set_brawl')) return 0;
    return this.exports.local_set_brawl(enabled ? 1 : 0);
  }

  localSpawnCrate() {
    if (!this.has('local_spawn_crate')) return 0;
    return this.exports.local_spawn_crate();
  }

  // Mode 1: Online Multiplayer
  netReset() {
    if (this.has('net_reset')) this.exports.net_reset();
  }

  netEncodeJoin(room, name, role, hasToken, tokenBigInt) {
    if (!this.has('net_encode_join')) return new Uint8Array(0);
    const roomBytes = TEXT_ENCODER.encode(room);
    const nameBytes = TEXT_ENCODER.encode(name);
    return this._withBytes(roomBytes, (rPtr, rLen) =>
      this._withBytes(nameBytes, (nPtr, nLen) => {
        const len = this.exports.net_encode_join(
          rPtr,
          rLen,
          nPtr,
          nLen,
          role >>> 0,
          hasToken ? 1 : 0,
          toU64BigInt(tokenBigInt)
        );
        return this._readOutBytes(len);
      })
    );
  }

  netEncodeSetReady(ready) {
    if (!this.has('net_encode_set_ready')) return new Uint8Array(0);
    const len = this.exports.net_encode_set_ready(ready ? 1 : 0);
    return this._readOutBytes(len);
  }

  netEncodeHostAddLaika() {
    if (!this.has('net_encode_host_add_laika')) return new Uint8Array(0);
    return this._readOutBytes(this.exports.net_encode_host_add_laika());
  }

  netEncodeHostAddBot(botKind = 0) {
    if (this.has('net_encode_host_add_bot')) {
      return this._readOutBytes(this.exports.net_encode_host_add_bot(botKind >>> 0));
    }
    return this.netEncodeHostAddLaika();
  }

  netEncodeHostRemoveLaika() {
    if (!this.has('net_encode_host_remove_laika')) return new Uint8Array(0);
    return this._readOutBytes(this.exports.net_encode_host_remove_laika());
  }

  netEncodeHostStart(hasSeed = false, seedBigInt = 0n) {
    if (!this.has('net_encode_host_start')) return new Uint8Array(0);
    const len = this.exports.net_encode_host_start(hasSeed ? 1 : 0, toU64BigInt(seedBigInt));
    return this._readOutBytes(len);
  }

  netEncodeHostRestart() {
    if (!this.has('net_encode_host_restart')) return new Uint8Array(0);
    return this._readOutBytes(this.exports.net_encode_host_restart());
  }

  netEncodeHostConfig(maxTanks, maxBullets, brawlMode, largeMaze, team2v2) {
    if (!this.has('net_encode_host_config')) return new Uint8Array(0);
    const len = this.exports.net_encode_host_config(
      maxTanks >>> 0,
      maxBullets >>> 0,
      brawlMode ? 1 : 0,
      largeMaze ? 1 : 0,
      team2v2 ? 1 : 0
    );
    return this._readOutBytes(len);
  }

  netEncodeInput(inputByte) {
    if (!this.has('net_encode_input')) return new Uint8Array(0);
    return this._readOutBytes(this.exports.net_encode_input(inputByte & 0xff));
  }

  netEncodeRequestSnapshot() {
    if (!this.has('net_encode_request_snapshot')) return new Uint8Array(0);
    return this._readOutBytes(this.exports.net_encode_request_snapshot());
  }

  netEncodePing(clientTimeMsBigInt) {
    if (!this.has('net_encode_ping')) return new Uint8Array(0);
    return this._readOutBytes(this.exports.net_encode_ping(toU64BigInt(clientTimeMsBigInt)));
  }

  netOnServerMsg(uint8) {
    if (!this.has('net_on_server_msg')) return null;
    return this._withBytes(uint8, (ptr, len) => {
      const outLen = this.exports.net_on_server_msg(ptr, len);
      return this._readOutJson(outLen);
    });
  }

  netLobbyJson() {
    if (!this.has('net_lobby_json')) return null;
    const len = this.exports.net_lobby_json();
    return this._readOutJson(len);
  }

  // Mode 2: Replay & Endgame Takeover
  replayLoad(uint8) {
    if (!this.has('replay_load')) return 0;
    return this._withBytes(uint8, (ptr, len) => this.exports.replay_load(ptr, len));
  }

  replayInfoJson() {
    if (!this.has('replay_info_json')) return null;
    const len = this.exports.replay_info_json();
    return this._readOutJson(len);
  }

  replaySeek(targetTick) {
    if (!this.has('replay_seek')) return 0;
    return this.exports.replay_seek(targetTick >>> 0);
  }

  replayStep(takeoverInputByte) {
    if (!this.has('replay_step')) return 0;
    return this.exports.replay_step(takeoverInputByte & 0xff);
  }

  replayTakeover(slot) {
    if (!this.has('replay_takeover')) return 0;
    return this.exports.replay_takeover(slot >>> 0);
  }

  replayCancelTakeover() {
    if (!this.has('replay_cancel_takeover')) return 0;
    return this.exports.replay_cancel_takeover();
  }

  // Snapshot
  renderSnapshotJson(mode) {
    if (!this.has('render_snapshot_json')) return null;
    const len = this.exports.render_snapshot_json(mode >>> 0);
    return this._readOutJson(len);
  }
}

// ============================================================================
// Pure 4399 Cyber Cricket Spectator Overlay (Labels, 28-Tick Trails, Kill Feed)
// ============================================================================
class SpectatorOverlay {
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
    if (this._textWidthCache.size > 256) this._textWidthCache.clear();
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
      if (prev && Math.hypot(x - prev.x, y - prev.y) > teleportLimit) {
        ring.head = 0;
        ring.count = 0;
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
        hazards.push({ owner: Number(b.owner), x: Number(b.x), y: Number(b.y) });
      }
    }
    if (Array.isArray(snap.projectiles)) {
      for (const p of snap.projectiles) {
        hazards.push({ owner: Number(p.owner), x: Number(p.x), y: Number(p.y) });
      }
    }
    if (Array.isArray(snap.mines)) {
      for (const m of snap.mines) {
        hazards.push({ owner: Number(m.owner), x: Number(m.x), y: Number(m.y) });
      }
    }
    return hazards;
  }

  _inferKillerId(snap, victim) {
    const scale = Number(snap.scale) || 50;
    const vx = Number(victim.x);
    const vy = Number(victim.y);
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];

    // 1. Score delta on the same tick
    const scorers = [];
    for (const t of tanks) {
      if (t.id === victim.id) continue;
      const prevScore = this.prevScores.get(t.id);
      if (prevScore !== undefined && Number(t.score) > prevScore) {
        scorers.push(t.id);
      }
    }
    if (scorers.length === 1) return scorers[0];

    // 2. Active laser or death-ray beam passing through victim
    const beamRadiusSq = (scale * 0.65) * (scale * 0.65);
    const beams = [];
    if (Array.isArray(snap.lasers)) beams.push(...snap.lasers);
    if (Array.isArray(snap.death_rays)) beams.push(...snap.death_rays);
    for (const beam of beams) {
      const pts = Array.isArray(beam.points) ? beam.points : [];
      for (let i = 1; i < pts.length; i++) {
        const a = pts[i - 1];
        const b = pts[i];
        if (!Array.isArray(a) || !Array.isArray(b)) continue;
        if (distToSegmentSq(vx, vy, Number(a[0]), Number(a[1]), Number(b[0]), Number(b[1])) <= beamRadiusSq) {
          if (Number.isFinite(Number(beam.owner))) return Number(beam.owner);
        }
      }
    }

    // 3. El Toro charge trail collision
    if (Array.isArray(snap.toro_trails)) {
      const toroLim = scale * 0.85;
      for (const tr of snap.toro_trails) {
        if (Number(tr.owner) === victim.id) continue;
        if (Math.hypot(vx - Number(tr.x), vy - Number(tr.y)) <= toroLim) {
          return Number(tr.owner);
        }
      }
    }

    // 4. Nearest previous-tick bullet / projectile / mine near victim
    let bestOtherOwner = null;
    let bestOtherDist = scale * 1.15;
    let bestSelfDist = scale * 0.9;
    for (const h of this.prevHazards) {
      if (!Number.isFinite(h.owner)) continue;
      const d = Math.hypot(vx - h.x, vy - h.y);
      if (h.owner !== victim.id) {
        if (d < bestOtherDist) {
          bestOtherDist = d;
          bestOtherOwner = h.owner;
        }
      } else if (d < bestSelfDist) {
        bestSelfDist = d;
      }
    }
    if (bestOtherOwner !== null) return bestOtherOwner;
    if (bestSelfDist < scale * 0.9) return victim.id;

    // 5. Explosion metadata fallback if owner is present
    if (Array.isArray(snap.explosions)) {
      for (const ex of snap.explosions) {
        if (ex && ex.owner !== undefined && ex.owner !== null) {
          const d = Math.hypot(vx - Number(ex.x), vy - Number(ex.y));
          if (d <= scale * 0.8) return Number(ex.owner);
        }
      }
    }

    return null;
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
    const aiMask = Number(snap.ai_mask) || 0;

    // 1. Update 28-tick ring-buffered trails (reset on round change or backward seek)
    if (this.lastTrailRound !== -1 && (round !== this.lastTrailRound || tick < this.lastTrailTick)) {
      this.clearTrails();
    }
    if (tick !== this.lastTrailTick) {
      this.lastTrailRound = round;
      this.lastTrailTick = tick;
      for (const t of tanks) {
        if (t.alive) {
          this._pushTrailPoint(t.id, Number(t.x), Number(t.y), teleportLimit);
        }
      }
    }

    // 2. Detect alive -> dead transitions on event_seq change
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
      const isTeam2v2 = Boolean(snap.team_2v2);
      const hadPrev = this.prevAlive.size > 0;
      for (const t of tanks) {
        const wasAlive = hadPrev ? this.prevAlive.get(t.id) === true : t.palive === true;
        if (wasAlive && !t.alive) {
          const victimName = truncateLabel(getTankDisplayName(snap, t.id), 14);
          const victimColor = getTeamColors(t.id, aiMask, isTeam2v2).badge;
          const killerId = this._inferKillerId(snap, t);
          let entry;
          if (killerId !== null && killerId !== t.id) {
            entry = {
              id: this.nextKillId++,
              killerName: truncateLabel(getTankDisplayName(snap, killerId), 14),
              killerColor: getTeamColors(killerId, aiMask, isTeam2v2).badge,
              victimName,
              victimColor,
              verb: '击毁',
              createdAt: nowMs,
            };
          } else if (killerId === t.id) {
            entry = {
              id: this.nextKillId++,
              killerName: null,
              killerColor: null,
              victimName,
              victimColor,
              verb: '误伤自爆',
              createdAt: nowMs,
            };
          } else {
            entry = {
              id: this.nextKillId++,
              killerName: null,
              killerColor: null,
              victimName,
              victimColor,
              verb: '已阵亡',
              createdAt: nowMs,
            };
          }
          this.killFeed.unshift(entry);
          if (this.killFeed.length > KILL_FEED_MAX_ITEMS) {
            this.killFeed.length = KILL_FEED_MAX_ITEMS;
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

  drawTrails(ctx, snap, ox, oy, viewScale, tankPoses) {
    if (!snap || !snap.valid || this.trails.size === 0) return;
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);
    const teleportLimit = (Number(snap.scale) || 50) * 1.5;

    ctx.save();
    ctx.lineCap = 'round';
    ctx.lineJoin = 'round';

    for (const t of tanks) {
      const ring = this.trails.get(t.id);
      if (!ring || ring.count === 0) continue;

      const ordered = [];
      const start = (ring.head - ring.count + TRAIL_MAX_TICKS) % TRAIL_MAX_TICKS;
      for (let i = 0; i < ring.count; i++) {
        const pt = ring.pts[(start + i) % TRAIL_MAX_TICKS];
        if (pt) ordered.push(pt);
      }
      const pose = tankPoses.get(t.id);
      if (t.alive && pose) {
        const last = ordered[ordered.length - 1];
        if (!last || Math.hypot(pose.x - last.x, pose.y - last.y) <= teleportLimit) {
          ordered.push({ x: pose.x, y: pose.y });
        }
      }
      if (ordered.length < 2) continue;

      const colors = getTeamColors(t.id, aiMask, isTeam2v2);
      const trailHex = colors.badge;
      const denom = Math.max(1, ordered.length - 1);

      for (let i = 1; i < ordered.length; i++) {
        const a = ordered[i - 1];
        const b = ordered[i];
        if (Math.hypot(b.x - a.x, b.y - a.y) > teleportLimit) continue;
        const frac = i / denom; // 0 (oldest) -> 1 (newest)
        const alpha = 0.05 + frac * frac * 0.30;
        ctx.strokeStyle = hexToRgba(trailHex, alpha);
        ctx.lineWidth = Math.max(1.2, (1.2 + frac * 2.4) * viewScale);
        ctx.beginPath();
        ctx.moveTo(ox + a.x * viewScale, oy + a.y * viewScale);
        ctx.lineTo(ox + b.x * viewScale, oy + b.y * viewScale);
        ctx.stroke();

        // Crisp subtle breadcrumb dot every 2 ticks
        if (i % 2 === 0) {
          ctx.fillStyle = hexToRgba(trailHex, alpha * 1.15);
          ctx.beginPath();
          ctx.arc(
            ox + b.x * viewScale,
            oy + b.y * viewScale,
            Math.max(1.1, (0.9 + frac * 1.35) * viewScale),
            0,
            Math.PI * 2
          );
          ctx.fill();
        }
      }
    }

    ctx.restore();
  }

  drawLabels(ctx, snap, ox, oy, unit, viewScale, tankPoses, cssWidth, cssHeight, labelMode = 'translucent') {
    if (!snap || !snap.valid || labelMode === 'hidden') return;
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);
    const scale = Number(snap.scale) || 50;
    const isCompact = labelMode === 'compact';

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

    const nameFont = '700 10.5px "Microsoft YaHei", "PingFang SC", system-ui, sans-serif';
    const metaFont = '700 9.5px "Microsoft YaHei", "PingFang SC", system-ui, sans-serif';
    const padX = 5;
    const dotR = 2.9;
    const dotGap = 4.5;
    const tagGap = 4.5;
    const pipR = 2.2;
    const pipStep = 6.0;
    const pipSepGap = 5;
    const pillH = isCompact ? 16 : 17.5;
    const margin = 5;
    const gapX = 2.5;
    const gapY = 3;
    const tankOffsetPx = Math.max(13, 17.0 * unit * viewScale);

    // 1. Collect all alive tank label boxes (with top-edge auto-flip below tank)
    const labels = [];
    for (const t of tanks) {
      if (!t.alive) continue;
      const pose = tankPoses.get(t.id);
      if (!pose) continue;

      const colors = getTeamColors(t.id, aiMask, isTeam2v2);
      const isMine = snap.your_slot !== null && snap.your_slot !== undefined && t.id === snap.your_slot;
      const teamPrefix = isTeam2v2 ? (t.id < 2 ? '[红]' : '[蓝]') : '';
      const rawName = truncateLabel(getTankDisplayName(snap, t.id), isCompact ? 8 : 10);
      const nameStr = isMine ? `★${rawName}` : rawName;

      const wKey = normalizeWeaponKey(t.weapon);
      const isSpecial = wKey !== 'bullet';
      const weaponTag = !isCompact && isSpecial ? `[${SHORT_WEAPON_LABELS_ZH[wKey] || '特武'}]` : '';

      const eq = equipByOwner.get(t.id);
      let equipTag = '';
      let equipColor = '#1456C4';
      if (!isCompact && eq) {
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

      const ammo = getTankAmmoState(t, snap);
      const pipCount =
        ammo.kind === 'bullet' ? ammo.max : ammo.kind === 'mine' ? ammo.max : 1;
      const pipsW = pipCount > 0 ? pipSepGap + (pipCount - 1) * pipStep + pipR * 2 : 0;

      const teamW = teamPrefix ? this._measureWidth(ctx, metaFont, teamPrefix) + 2 : 0;
      const weapW = weaponTag ? this._measureWidth(ctx, metaFont, weaponTag) : 0;
      const equipW = equipTag ? this._measureWidth(ctx, metaFont, equipTag) : 0;
      const nameW = this._measureWidth(ctx, nameFont, nameStr);

      let extraW = 0;
      if (weapW > 0) extraW += tagGap + weapW;
      if (equipW > 0) extraW += tagGap + equipW;
      const pillW = Math.ceil(padX + dotR * 2 + dotGap + teamW + nameW + extraW + pipsW + padX);

      const cx = ox + pose.x * viewScale;
      const tankScreenY = oy + pose.y * viewScale;
      const maxX = Math.max(margin, cssWidth - pillW - margin);
      const maxY = Math.max(margin, cssHeight - pillH - margin);
      const x0 = clamp(Math.round(cx - pillW * 0.5), margin, maxX);
      // Auto-flip cleanly below tank hull when near top wall
      const aboveY = tankScreenY - tankOffsetPx - pillH;
      const rawY = aboveY < margin ? tankScreenY + tankOffsetPx : aboveY;
      const y0 = clamp(Math.round(rawY), margin, maxY);

      labels.push({
        id: t.id,
        pose,
        colors,
        teamPrefix,
        teamW,
        nameStr,
        nameW,
        weaponTag,
        weapW,
        equipTag,
        equipW,
        equipColor,
        ammo,
        pipCount,
        isMine,
        pillW,
        pillH,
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

    // Precompute screen-space hazard positions once for close-combat/projectile auto-fade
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
      const myTeam = isTeam2v2 ? (item.id < 2 ? 0 : 1) : -1;
      let minEnemy = Infinity;
      let minAlly = Infinity;
      for (const other of tanks) {
        if (!other.alive || other.id === item.id) continue;
        const op = tankPoses.get(other.id);
        if (!op) continue;
        const d = Math.hypot(op.x - item.pose.x, op.y - item.pose.y);
        const isMate = isTeam2v2 && (other.id < 2 ? 0 : 1) === myTeam;
        if (isMate) minAlly = Math.min(minAlly, d);
        else minEnemy = Math.min(minEnemy, d);
      }
      if (minEnemy < 2.4 * scale || minAlly < 1.1 * scale) {
        return true;
      }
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
      const pipAlpha = faded ? 0.66 : 0.92;
      const haloStyle = `rgba(255, 255, 255, ${haloAlpha.toFixed(2)})`;

      // Frosted translucent backing
      ctx.fillStyle = item.isMine
        ? `rgba(255, 249, 230, ${bgAlpha.toFixed(2)})`
        : `rgba(255, 255, 255, ${bgAlpha.toFixed(2)})`;
      drawRoundedRect(ctx, px, py, item.pillW, item.pillH, 6);
      ctx.fill();

      ctx.strokeStyle = item.isMine
        ? `rgba(230, 126, 34, ${borderAlpha.toFixed(2)})`
        : hexToRgba(item.colors.badge, borderAlpha);
      ctx.lineWidth = item.isMine ? 1.25 : 0.9;
      ctx.stroke();

      const midY = py + item.pillH * 0.5 + 0.5;
      // Team dot
      const dotX = px + padX + dotR;
      ctx.fillStyle = hexToRgba(item.colors.badge, pipAlpha);
      ctx.beginPath();
      ctx.arc(dotX, midY, dotR, 0, Math.PI * 2);
      ctx.fill();

      let curX = dotX + dotR + dotGap;
      ctx.textAlign = 'left';

      // Optional 2v2 [红]/[蓝] prefix
      if (item.teamPrefix) {
        ctx.font = metaFont;
        const teamHex = item.id < 2 ? '#C81616' : '#1445D6';
        drawHaloText(ctx, item.teamPrefix, curX, midY, hexToRgba(teamHex, textAlpha), haloStyle, 2.4);
        curX += item.teamW;
      }

      // Player / Bot name with soft white halo stroke
      ctx.font = nameFont;
      drawHaloText(ctx, item.nameStr, curX, midY, `rgba(22, 28, 36, ${textAlpha.toFixed(2)})`, haloStyle, 2.6);
      curX += item.nameW;

      // Special weapon tag (translucent mode only)
      if (item.weaponTag) {
        curX += tagGap;
        ctx.font = metaFont;
        drawHaloText(ctx, item.weaponTag, curX, midY, `rgba(198, 26, 26, ${textAlpha.toFixed(2)})`, haloStyle, 2.4);
        curX += item.weapW;
      }

      // Compact shield / El Toro indicator (translucent mode only)
      if (item.equipTag) {
        curX += tagGap;
        ctx.font = metaFont;
        drawHaloText(ctx, item.equipTag, curX, midY, hexToRgba(item.equipColor, textAlpha), haloStyle, 2.4);
        curX += item.equipW;
      }

      // Mini ammo pips (filled = ready, hollow = live in flight / laid)
      if (item.pipCount > 0) {
        let pipX = curX + pipSepGap + pipR;
        const pipY = py + item.pillH * 0.5;
        const teamHex = item.colors.badge;
        const ringStroke = item.ammo.empty ? '#D9480F' : teamHex;
        const ringFill = item.ammo.empty ? `rgba(217, 72, 15, ${(0.18 * pipAlpha).toFixed(2)})` : hexToRgba(teamHex, 0.16 * pipAlpha);
        for (let i = 0; i < item.pipCount; i++) {
          const isFilled =
            item.ammo.kind === 'special' ? !item.ammo.inFlight : i < item.ammo.remaining;
          ctx.beginPath();
          ctx.arc(pipX, pipY, pipR, 0, Math.PI * 2);
          if (isFilled) {
            ctx.fillStyle = hexToRgba(teamHex, pipAlpha);
            ctx.fill();
            ctx.strokeStyle = `rgba(255, 255, 255, ${(0.55 * pipAlpha).toFixed(2)})`;
            ctx.lineWidth = 0.7;
            ctx.stroke();
          } else {
            ctx.fillStyle = ringFill;
            ctx.fill();
            ctx.strokeStyle = hexToRgba(ringStroke, pipAlpha);
            ctx.lineWidth = 1.15;
            ctx.stroke();
          }
          pipX += pipStep;
        }
      }
    }

    ctx.restore();
  }

  drawKillFeed(ctx, cssWidth, nowMs, rightInset = 92) {
    if (this.killFeed.length === 0) return;

    ctx.save();
    ctx.textBaseline = 'middle';
    const fontBold = '800 11.5px "Microsoft YaHei", "PingFang SC", system-ui, sans-serif';
    const fontVerb = '700 11px "Microsoft YaHei", "PingFang SC", system-ui, sans-serif';
    const cardH = 26;
    const gap = 6;
    const rightMargin = Math.max(10, rightInset);
    let y = 10;

    for (const item of this.killFeed) {
      const ageMs = Math.max(0, nowMs - item.createdAt);
      if (ageMs >= KILL_FEED_DURATION_MS) continue;

      const enterT = clamp(ageMs / 160, 0, 1);
      const fadeOutT =
        ageMs > KILL_FEED_DURATION_MS - 900
          ? clamp((KILL_FEED_DURATION_MS - ageMs) / 900, 0, 1)
          : 1.0;
      const alpha = enterT * fadeOutT;
      const slideX = (1 - enterT) * 16;

      ctx.font = fontBold;
      const killerW = item.killerName ? ctx.measureText(item.killerName).width : 0;
      const victimW = ctx.measureText(item.victimName).width;
      ctx.font = fontVerb;
      const verbW = ctx.measureText(item.verb).width;

      const padLeft = 11;
      const padRight = 10;
      const gapText = 6;
      const contentW = item.killerName
        ? killerW + gapText + verbW + gapText + victimW
        : victimW + gapText + verbW;
      const cardW = Math.ceil(padLeft + contentW + padRight);
      const x = Math.round(cssWidth - rightMargin - cardW + slideX);

      ctx.globalAlpha = alpha;

      // Soft drop shadow + Pure 4399 translucent light card
      ctx.fillStyle = 'rgba(0, 0, 0, 0.08)';
      drawRoundedRect(ctx, x, y + 2, cardW, cardH, 6);
      ctx.fill();

      ctx.fillStyle = 'rgba(255, 255, 255, 0.93)';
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
      let tx = x + padLeft;
      ctx.textAlign = 'left';

      if (item.killerName) {
        ctx.font = fontBold;
        ctx.fillStyle = item.killerColor || '#1E1E1E';
        ctx.fillText(item.killerName, tx, midY);
        tx += killerW + gapText;

        ctx.font = fontVerb;
        ctx.fillStyle = '#555555';
        ctx.fillText(item.verb, tx, midY);
        tx += verbW + gapText;

        ctx.font = fontBold;
        ctx.fillStyle = item.victimColor || '#1E1E1E';
        ctx.fillText(item.victimName, tx, midY);
      } else {
        ctx.font = fontBold;
        ctx.fillStyle = item.victimColor || '#1E1E1E';
        ctx.fillText(item.victimName, tx, midY);
        tx += victimW + gapText;

        ctx.font = fontVerb;
        ctx.fillStyle = '#555555';
        ctx.fillText(item.verb, tx, midY);
      }

      y += cardH + gap;
    }

    ctx.restore();
  }
}

// ============================================================================
// Pure 4399 Canvas Renderer with Offscreen Maze Cache & Smooth Interpolation
// ============================================================================
class Renderer4399 {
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

  resize() {
    this._needsResize = false;
    // Cap DPR at 1.5 on phones/coarse touch devices (2.8x fewer pixels on Mate 60 Pro / 3x screens -> much cooler!)
    const maxDpr = IS_MOBILE_DEVICE ? 1.5 : 2.0;
    const dpr = Math.min(window.devicePixelRatio || 1, maxDpr);
    const rawW = this.canvas.clientWidth || getAppViewportSize().w;
    const rawH = this.canvas.clientHeight || getAppViewportSize().h;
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
      this.arenaKey = ''; // Force maze cache rebuild
    }
  }

  _computeLayout(snap, replayDockVisible = false) {
    const dims = Array.isArray(snap.dimensions) ? snap.dimensions : [10, 7];
    const scale = Number(snap.scale) || 50;
    const worldW = dims[0] * scale;
    const worldH = dims[1] * scale;
    const halfWall = Math.floor(scale / 16);
    const pad = halfWall + 4;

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
      leftPad = 166;
      rightPad = 92;
      topPad = 10;
      bottomPad = replayDockVisible ? 58 : 10;
    } else {
      leftPad = 136;
      rightPad = 78;
      topPad = 6;
      bottomPad = replayDockVisible ? 52 : 6;
    }

    const availW = Math.max(120, this.cssWidth - leftPad - rightPad);
    const availH = Math.max(120, this.cssHeight - topPad - bottomPad);
    const viewScale = Math.min(availW / (worldW + pad * 2), availH / (worldH + pad * 2));
    const drawW = worldW * viewScale;
    const drawH = worldH * viewScale;
    const padPx = pad * viewScale;

    // Keep battlefield dead-centered horizontally whenever it fits cleanly between side rails!
    const idealOx = (this.cssWidth - drawW) * 0.5;
    const minOx = leftPad + padPx;
    const maxOx = this.cssWidth - rightPad - drawW - padPx;
    const ox = minOx <= maxOx ? clamp(idealOx, minOx, maxOx) : leftPad + (availW - drawW) * 0.5;
    const oy = topPad + (availH - drawH) * 0.5;
    return { worldW, worldH, scale, halfWall, viewScale, ox, oy, rightPad };
  }

  _ensureArenaCache(snap, layout) {
    const walls = Array.isArray(snap.walls) ? snap.walls : [];
    const dims = Array.isArray(snap.dimensions) ? snap.dimensions : [10, 7];
    const key = `${snap.round}|${dims[0]}x${dims[1]}|${walls.length}|${this.canvas.width}x${this.canvas.height}|${snap.scale}`;
    if (this.arenaKey === key) return;
    this.arenaKey = key;

    this.arenaCache.width = this.canvas.width;
    this.arenaCache.height = this.canvas.height;
    const c = this.arenaCacheCtx;
    c.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);

    // Pure 4399 outer white canvas
    c.fillStyle = '#FFFFFF';
    c.fillRect(0, 0, this.cssWidth, this.cssHeight);

    const { ox, oy, worldW, worldH, viewScale, halfWall } = layout;
    const borderPx = (halfWall + 1) * viewScale;
    const drawW = worldW * viewScale;
    const drawH = worldH * viewScale;

    // 1px outer black frame + #E6E6E6 classic 4399 maze floor
    c.fillStyle = '#000000';
    c.fillRect(ox - borderPx, oy - borderPx, drawW + 2 * borderPx, drawH + 2 * borderPx);
    c.fillStyle = '#E6E6E6';
    c.fillRect(ox, oy, drawW, drawH);

    // #4D4D4D square-cap walls matching Desktop render.rs draw_arena() (2 * floor(scale / 16))
    if (walls.length > 0) {
      const wallThick = Math.max(2, halfWall * 2);
      c.strokeStyle = '#4D4D4D';
      c.lineWidth = Math.max(1.5, wallThick * viewScale);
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
    this._ensureArenaCache(snap, layout);

    const shake = this.vfx.getShakePixels(layout.viewScale);
    const ox = layout.ox + shake.x;
    const oy = layout.oy + shake.y;
    const viewScale = layout.viewScale;
    const unit = layout.scale / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);
    const teleportLimit = layout.scale * 1.5;

    // 1. Blit cached static arena background with screen shake
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    if (shake.x !== 0 || shake.y !== 0) {
      ctx.fillStyle = '#FFFFFF';
      ctx.fillRect(0, 0, this.canvas.width, this.canvas.height);
    }
    ctx.drawImage(this.arenaCache, Math.round(shake.x * this.dpr), Math.round(shake.y * this.dpr));

    // Switch to logical CSS coordinates for vector & sprite layers
    ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);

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

    // 4.5. Optional Cyber Cricket breadcrumb trails (X)
    if (spectatorCtx && spectatorCtx.showTrails && spectatorCtx.overlay) {
      spectatorCtx.overlay.drawTrails(ctx, snap, ox, oy, viewScale, tankPoses);
    }

    // 5. El Toro charge trails
    this.vfx.drawToroTrails(ctx, snap, ox, oy, viewScale);

    // 6. Alive tanks (hull + turret + optional El Toro charging horn highlight)
    for (const t of tanks) {
      if (!t.alive) continue;
      const pose = tankPoses.get(t.id);
      const toroEq = toroByOwner.get(t.id);
      const hasToro = Boolean(toroEq);
      const tankScale = Number(t.tank_scale) || (unit * 0.25);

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
        isTeam2v2
      );

      if (hasToro) {
        const phaseStr = String(toroEq.phase || '').toLowerCase();
        if (phaseStr.includes('charg') || Number(toroEq.ticks ?? toroEq.ticks_left) > 0) {
          this.vfx.drawToroHighlight(ctx, ox, oy, pose.x, pose.y, pose.angle, unit, viewScale);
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
        ctx.fillStyle = getTeamColors(t.id, aiMask, isTeam2v2).badge;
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

    // 9. Mines (warning pulse + blinking sprite)
    if (Array.isArray(snap.mines)) {
      for (const mine of snap.mines) {
        this.vfx.drawMineWarning(ctx, mine, ox, oy, unit, aiMask, viewScale, isTeam2v2);
        this.sprites.drawMine(ctx, ox, oy, mine, unit, aiMask, viewScale, isTeam2v2);
      }
    }

    // 10. Shields (translucent team disc + hex impact ripple + wave)
    this.vfx.drawShields(ctx, snap, ox, oy, viewScale, tankPoses);

    // 11. Air smoke clouds, sparks & hull debris
    this.vfx.drawAirParticles(ctx, ox, oy, viewScale);

    // 12. Standard bullets (smoothly interpolated, always team-colored for instant 2P-8P attribution)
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
        this._drawTeamBullet(ctx, ox, oy, ix, iy, b.owner, aiMask, unit, viewScale, isTeam2v2);
      }
      ctx.restore();
    }

    // 13. Special projectiles (Frag, Fragment, Gatling, Homing, RC Missile)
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
        this.sprites.drawProjectile(ctx, ox, oy, p, ix, iy, ia, unit, aiMask, viewScale, isTeam2v2);
      }
    }

    // 14. Blast flashes
    this.vfx.drawBlastFlashes(ctx, ox, oy, viewScale);

    // 15. Fired laser beams
    this.vfx.drawLasers(ctx, snap, ox, oy, viewScale);

    // 15.5. Ultra-translucent overhead name & weapon tags (L cycles 透标 -> 精简 -> 关)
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

    // 16. Auto Kill Feed toast (kept clear of Right Side Rail, 3.5s fade)
    if (spectatorCtx && spectatorCtx.overlay) {
      spectatorCtx.overlay.drawKillFeed(
        ctx,
        this.cssWidth,
        spectatorCtx.nowMs || performance.now(),
        (layout.rightPad || 88) + 8
      );
    }
  }

  _drawTeamBullet(ctx, ox, oy, x, y, owner, aiMask, unit, viewScale, isTeam2v2 = false) {
    const sx = ox + x * viewScale;
    const sy = oy + y * viewScale;
    const s = unit * viewScale;
    const laika = isLaikaSlot(owner, aiMask, isTeam2v2);
    const colors = getTeamColors(owner, aiMask, isTeam2v2);
    const bodyColor = laika ? '#3D4552' : (colors.vecTurret || colors.badge);
    const specColor = laika ? '#E6EDF5' : 'rgba(255, 255, 255, 0.90)';

    // Crisp dark outer outline
    ctx.beginPath();
    ctx.arc(sx, sy, 3.05 * s, 0, Math.PI * 2);
    ctx.fillStyle = '#1E232B';
    ctx.fill();

    // Vivid team-colored core
    ctx.beginPath();
    ctx.arc(sx, sy, 2.25 * s, 0, Math.PI * 2);
    ctx.fillStyle = bodyColor;
    ctx.fill();

    // Upper-left specular highlight
    ctx.beginPath();
    ctx.arc(sx - 0.72 * s, sy - 0.72 * s, 0.8 * s, 0, Math.PI * 2);
    ctx.fillStyle = specColor;
    ctx.fill();
  }
}

// ============================================================================
// Input Controller (Desktop Keyboard + Agile Single-Stick Mobile Touch Controls)
// ============================================================================
const PAD_MODES = ['smart', 'heading'];
const DEFAULT_TOUCH_LAYOUT_LANDSCAPE = {
  stick: { xPct: 14, yPct: 73 },
  fire: { xPct: 87, yPct: 76 },
  stickScale: 1.0,
  fireScale: 1.0,
  railScale: 1.0,
  opacity: 0.85,
};
const DEFAULT_TOUCH_LAYOUT_PORTRAIT = {
  stick: { xPct: 24, yPct: 82 },
  fire: { xPct: 80, yPct: 82 },
  stickScale: 1.0,
  fireScale: 1.0,
  railScale: 1.0,
  opacity: 0.85,
};

class InputController {
  constructor(dom, audio, onToast = null, onEnterDragEdit = null) {
    this.dom = dom;
    this.audio = audio;
    this.onToast = onToast;
    this.onEnterDragEdit = onEnterDragEdit;
    this.keys = new Set();

    // Touch state
    this.touchEnabled = false;
    this.editMode = false;
    this.padMode = this._loadSavedPadMode();
    this.floatingStick = this._loadSavedFloatingStick();
    this.smartInReverse = false;
    this.joyPointerId = null;
    this.joySourceEl = null;
    this.joyOriginAppPt = null;
    this.joyVec = { x: 0, y: 0 };
    this.firePointers = new Set();
    this.fireTapPending = false;
    this.layout = this._loadOrientationLayout();

    this._bindKeyboard();
    this._bindTouch();
    this._bindLayoutEditor();
    this._applyPadModeUi();
    this._applyTouchLayout();
  }

  _loadSavedPadMode() {
    try {
      const v = localStorage.getItem('tt4399_pad_mode');
      if (PAD_MODES.includes(v)) return v;
    } catch (_) {}
    return 'smart';
  }

  _loadSavedFloatingStick() {
    try {
      const v = localStorage.getItem('tt4399_floating_stick');
      if (v === '0' || v === 'false') return false;
    } catch (_) {}
    return true;
  }

  _isLandscape() {
    return isForceLandscapeActive() || window.innerWidth >= window.innerHeight;
  }

  _layoutStorageKey() {
    return this._isLandscape() ? 'tt4399_touch_layout_landscape_v2' : 'tt4399_touch_layout_portrait_v2';
  }

  _defaultLayoutForOrientation() {
    const src = this._isLandscape() ? DEFAULT_TOUCH_LAYOUT_LANDSCAPE : DEFAULT_TOUCH_LAYOUT_PORTRAIT;
    return {
      stick: { ...src.stick },
      fire: { ...src.fire },
      stickScale: src.stickScale,
      fireScale: src.fireScale,
      railScale: src.railScale,
      opacity: src.opacity,
    };
  }

  _loadOrientationLayout() {
    const def = this._defaultLayoutForOrientation();
    try {
      const raw = localStorage.getItem(this._layoutStorageKey());
      if (!raw) return def;
      const parsed = JSON.parse(raw);
      const legacyScale = Number(parsed?.scale);
      return {
        stick: {
          xPct: clamp(Number(parsed?.stick?.xPct) || def.stick.xPct, 6, 94),
          yPct: clamp(Number(parsed?.stick?.yPct) || def.stick.yPct, 10, 92),
        },
        fire: {
          xPct: clamp(Number(parsed?.fire?.xPct) || def.fire.xPct, 6, 94),
          yPct: clamp(Number(parsed?.fire?.yPct) || def.fire.yPct, 10, 92),
        },
        stickScale: clamp(Number(parsed?.stickScale) || legacyScale || def.stickScale, 0.6, 1.6),
        fireScale: clamp(Number(parsed?.fireScale) || legacyScale || def.fireScale, 0.6, 1.6),
        railScale: clamp(Number(parsed?.railScale) || def.railScale, 0.65, 1.5),
        opacity: clamp(Number(parsed?.opacity) || def.opacity, 0.3, 1.0),
      };
    } catch (_) {
      return def;
    }
  }

  _saveOrientationLayout() {
    try {
      localStorage.setItem(this._layoutStorageKey(), JSON.stringify(this.layout));
    } catch (_) {}
  }

  reloadLayoutForOrientation() {
    this.layout = this._loadOrientationLayout();
    this._applyTouchLayout();
  }

  _applyTouchLayout() {
    const stickEl = this.dom.touchStickCluster;
    const fireEl = this.dom.touchFireCluster;
    if (stickEl && this.layout.stick && this.joyOriginAppPt === null) {
      stickEl.style.left = `${this.layout.stick.xPct.toFixed(2)}%`;
      stickEl.style.top = `${this.layout.stick.yPct.toFixed(2)}%`;
    }
    if (fireEl && this.layout.fire) {
      fireEl.style.left = `${this.layout.fire.xPct.toFixed(2)}%`;
      fireEl.style.top = `${this.layout.fire.yPct.toFixed(2)}%`;
    }
    const stickStr = this.layout.stickScale.toFixed(2);
    const fireStr = this.layout.fireScale.toFixed(2);
    const railStr = this.layout.railScale.toFixed(2);
    const opStr = this.layout.opacity.toFixed(2);

    if (this.dom.touchLayer) {
      this.dom.touchLayer.style.setProperty('--stick-scale', stickStr);
      this.dom.touchLayer.style.setProperty('--fire-scale', fireStr);
      this.dom.touchLayer.style.setProperty('--touch-opacity', opStr);
      this.dom.touchLayer.classList.toggle('floating-stick', Boolean(this.floatingStick));
    }
    document.documentElement.style.setProperty('--rail-scale', railStr);

    const syncSlider = (rangeEl, valEl, num) => {
      if (rangeEl) rangeEl.value = String(num);
      if (valEl) valEl.textContent = `${Math.round(num * 100)}%`;
    };
    syncSlider(this.dom.touchStickScaleRange, this.dom.touchStickScaleVal, this.layout.stickScale);
    syncSlider(this.dom.touchFireScaleRange, this.dom.touchFireScaleVal, this.layout.fireScale);
    syncSlider(this.dom.touchRailScaleRange, this.dom.touchRailScaleVal, this.layout.railScale);
    syncSlider(this.dom.touchOpacityRange, this.dom.touchOpacityVal, this.layout.opacity);

    syncSlider(this.dom.modalStickScaleRange, this.dom.modalStickScaleVal, this.layout.stickScale);
    syncSlider(this.dom.modalFireScaleRange, this.dom.modalFireScaleVal, this.layout.fireScale);
    syncSlider(this.dom.modalRailScaleRange, this.dom.modalRailScaleVal, this.layout.railScale);
    syncSlider(this.dom.modalTouchOpacityRange, this.dom.modalTouchOpacityVal, this.layout.opacity);

    if (this.dom.chkTouchEnabled) {
      this.dom.chkTouchEnabled.checked = Boolean(this.touchEnabled);
    }
    if (this.dom.chkFloatingStick) {
      this.dom.chkFloatingStick.checked = Boolean(this.floatingStick);
    }
  }

  _applyPadModeUi() {
    const isSmart = this.padMode === 'smart';
    if (this.dom.btnStickModeSmart) {
      this.dom.btnStickModeSmart.classList.toggle('selected-preset', isSmart);
      this.dom.btnStickModeSmart.setAttribute('aria-pressed', String(isSmart));
    }
    if (this.dom.btnStickModeHeading) {
      this.dom.btnStickModeHeading.classList.toggle('selected-preset', !isSmart);
      this.dom.btnStickModeHeading.setAttribute('aria-pressed', String(!isSmart));
    }
  }

  _setPadMode(mode) {
    if (!PAD_MODES.includes(mode)) return;
    this.padMode = mode;
    try {
      localStorage.setItem('tt4399_pad_mode', this.padMode);
    } catch (_) {}
    this._clearTouchActiveInputs();
    this._applyPadModeUi();
  }

  _setFloatingStick(enabled) {
    this.floatingStick = Boolean(enabled);
    try {
      localStorage.setItem('tt4399_floating_stick', this.floatingStick ? '1' : '0');
    } catch (_) {}
    this._clearTouchActiveInputs();
    this._applyTouchLayout();
  }

  _restoreStickHomePos() {
    this.joyOriginAppPt = null;
    if (this.dom.touchStickCluster && this.layout.stick) {
      this.dom.touchStickCluster.style.left = `${this.layout.stick.xPct.toFixed(2)}%`;
      this.dom.touchStickCluster.style.top = `${this.layout.stick.yPct.toFixed(2)}%`;
    }
  }

  _clearTouchActiveInputs() {
    this.joyPointerId = null;
    this.joySourceEl = null;
    this.joyVec = { x: 0, y: 0 };
    this.smartInReverse = false;
    this.firePointers.clear();
    this.fireTapPending = false;
    this._restoreStickHomePos();
    this._updateJoystickVisual(0, 0);
    this.dom.joystickKnob?.classList.remove('reversing');
    this.dom.btnTouchFire?.classList.remove('active');
  }

  setEditMode(enabled) {
    const next = Boolean(enabled);
    if (next && !this.touchEnabled) {
      this.setTouchVisible(true);
    }
    this.editMode = next;
    this._clearTouchActiveInputs();
    this.dom.touchLayer?.classList.toggle('touch-editing', this.editMode);
    this.dom.touchEditorBar?.classList.toggle('hidden', !this.editMode);
    this.dom.btnEditTouch?.classList.toggle('active', this.editMode);
    if (this.editMode) {
      this._applyTouchLayout();
    } else {
      this._saveOrientationLayout();
    }
  }

  _bindKeyboard() {
    window.addEventListener('keydown', (e) => {
      this.audio.unlock();
      if (this._isTypingTarget(e.target)) return;
      this.keys.add(e.code);
      if (['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Space'].includes(e.code)) {
        e.preventDefault();
      }
    });

    window.addEventListener('keyup', (e) => {
      this.keys.delete(e.code);
    });

    window.addEventListener('blur', () => {
      this.keys.clear();
      this._clearTouchActiveInputs();
    });
  }

  _isTypingTarget(el) {
    if (!el) return false;
    const tag = el.tagName;
    return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || el.isContentEditable;
  }

  _bindTouch() {
    // Auto-enable touch controls on phones/tablets; desktop stays clean unless toggled
    const coarse = window.matchMedia && window.matchMedia('(pointer: coarse)').matches;
    const noHover = window.matchMedia && window.matchMedia('(hover: none)').matches;
    if (coarse && noHover) {
      this.setTouchVisible(true);
    }

    this.dom.btnTouchToggle?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      if (this.touchEnabled && this.editMode) {
        this.setEditMode(false);
      }
      this.setTouchVisible(!this.touchEnabled);
    });

    this.dom.chkTouchEnabled?.addEventListener('change', () => {
      this.setTouchVisible(Boolean(this.dom.chkTouchEnabled.checked));
    });

    this.dom.chkFloatingStick?.addEventListener('change', () => {
      this._setFloatingStick(Boolean(this.dom.chkFloatingStick.checked));
    });

    this.dom.btnStickModeSmart?.addEventListener('click', () => {
      this.audio.playUiClick();
      this._setPadMode('smart');
    });

    this.dom.btnStickModeHeading?.addEventListener('click', () => {
      this.audio.playUiClick();
      this._setPadMode('heading');
    });

    // Agile single analog joystick (supports both fixed zone AND left-side floating spawn)
    const joyZone = this.dom.joystickZone;
    const stickCatcher = this.dom.touchStickCatcher;
    const updateJoy = (clientX, clientY) => {
      const rect = joyZone.getBoundingClientRect();
      const maxRadius = Math.max(24, Math.min(rect.width, rect.height) * 0.32);
      const center =
        this.joyOriginAppPt ||
        viewportToAppPoint(rect.left + rect.width * 0.5, rect.top + rect.height * 0.5);
      const pt = viewportToAppPoint(clientX, clientY);
      let dx = pt.x - center.x;
      let dy = pt.y - center.y;
      const dist = Math.hypot(dx, dy);
      if (dist > maxRadius) {
        dx = (dx / dist) * maxRadius;
        dy = (dy / dist) * maxRadius;
      }
      this.joyVec.x = dx / maxRadius;
      this.joyVec.y = dy / maxRadius;
      const invScale = 1 / Math.max(0.5, this.layout.stickScale || 1);
      this._updateJoystickVisual(dx * invScale, dy * invScale);
    };

    const startJoy = (e, sourceEl, spawnAtTouch) => {
      if (this.editMode) return;
      this.audio.unlock();
      if (this.joyPointerId !== null) return;
      this.joyPointerId = e.pointerId;
      this.joySourceEl = sourceEl;
      sourceEl.setPointerCapture(e.pointerId);
      if (spawnAtTouch && this.dom.touchStickCluster) {
        const { w: vw, h: vh } = getAppViewportSize();
        const pt = viewportToAppPoint(e.clientX, e.clientY);
        const cxPct = clamp((pt.x / Math.max(1, vw)) * 100, 9, 46);
        const cyPct = clamp((pt.y / Math.max(1, vh)) * 100, 22, 90);
        this.dom.touchStickCluster.style.left = `${cxPct.toFixed(2)}%`;
        this.dom.touchStickCluster.style.top = `${cyPct.toFixed(2)}%`;
        this.joyOriginAppPt = { x: (cxPct / 100) * vw, y: (cyPct / 100) * vh };
      } else {
        this.joyOriginAppPt = null;
      }
      updateJoy(e.clientX, e.clientY);
      e.preventDefault();
    };

    const moveJoy = (e) => {
      if (this.editMode || e.pointerId !== this.joyPointerId) return;
      updateJoy(e.clientX, e.clientY);
      e.preventDefault();
    };

    const releaseJoy = (e) => {
      if (e.pointerId !== this.joyPointerId) return;
      this.joyPointerId = null;
      this.joySourceEl = null;
      this.joyVec = { x: 0, y: 0 };
      this.smartInReverse = false;
      this._restoreStickHomePos();
      this._updateJoystickVisual(0, 0);
      this.dom.joystickKnob?.classList.remove('reversing');
    };

    joyZone?.addEventListener('pointerdown', (e) => startJoy(e, joyZone, false));
    joyZone?.addEventListener('pointermove', moveJoy);
    joyZone?.addEventListener('pointerup', releaseJoy);
    joyZone?.addEventListener('pointercancel', releaseJoy);

    stickCatcher?.addEventListener('pointerdown', (e) => {
      if (!this.floatingStick) return;
      startJoy(e, stickCatcher, true);
    });
    stickCatcher?.addEventListener('pointermove', moveJoy);
    stickCatcher?.addEventListener('pointerup', releaseJoy);
    stickCatcher?.addEventListener('pointercancel', releaseJoy);

    // Fire button (multi-touch independent + 1-tick tap latch so quick phone taps NEVER drop shots!)
    const fireBtn = this.dom.btnTouchFire;
    fireBtn?.addEventListener('pointerdown', (e) => {
      if (this.editMode) return;
      this.audio.unlock();
      fireBtn.setPointerCapture(e.pointerId);
      this.firePointers.add(e.pointerId);
      this.fireTapPending = true;
      fireBtn.classList.add('active');
      if (navigator.vibrate) navigator.vibrate(12);
      e.preventDefault();
    });
    const releaseFire = (e) => {
      this.firePointers.delete(e.pointerId);
      if (this.firePointers.size === 0) fireBtn?.classList.remove('active');
    };
    fireBtn?.addEventListener('pointerup', releaseFire);
    fireBtn?.addEventListener('pointercancel', releaseFire);
  }

  _bindLayoutEditor() {
    this.dom.btnEditTouch?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.setEditMode(!this.editMode);
    });

    this.dom.btnTouchEnterDrag?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      if (this.onEnterDragEdit) this.onEnterDragEdit();
      this.setEditMode(true);
    });

    this.dom.btnTouchDoneEdit?.addEventListener('click', () => {
      this.audio.playUiClick();
      this.setEditMode(false);
      if (this.onToast) this.onToast('已保存当前方向键位与按钮大小', 'ok', 1800);
    });

    const resetAll = () => {
      this.audio.playUiClick();
      this.layout = this._defaultLayoutForOrientation();
      this._applyTouchLayout();
      this._saveOrientationLayout();
      if (this.onToast) this.onToast('已恢复默认键位与按钮大小', '', 1600);
    };
    this.dom.btnTouchResetLayout?.addEventListener('click', resetAll);
    this.dom.btnTouchModalReset?.addEventListener('click', resetAll);

    const bindRange = (els, key, lo, hi) => {
      for (const el of els) {
        el?.addEventListener('input', () => {
          this.layout[key] = clamp(Number(el.value) || 1.0, lo, hi);
          this._applyTouchLayout();
          this._saveOrientationLayout();
        });
      }
    };
    bindRange([this.dom.touchStickScaleRange, this.dom.modalStickScaleRange], 'stickScale', 0.6, 1.6);
    bindRange([this.dom.touchFireScaleRange, this.dom.modalFireScaleRange], 'fireScale', 0.6, 1.6);
    bindRange([this.dom.touchRailScaleRange, this.dom.modalRailScaleRange], 'railScale', 0.65, 1.5);
    bindRange([this.dom.touchOpacityRange, this.dom.modalTouchOpacityRange], 'opacity', 0.3, 1.0);

    const clusters = [
      ['stick', this.dom.touchStickCluster],
      ['fire', this.dom.touchFireCluster],
    ];
    for (const [key, el] of clusters) {
      if (!el) continue;
      let dragPid = null;
      let startX = 0;
      let startY = 0;
      let origXPct = 50;
      let origYPct = 50;

      el.addEventListener(
        'pointerdown',
        (e) => {
          if (!this.editMode) return;
          dragPid = e.pointerId;
          const pt = viewportToAppPoint(e.clientX, e.clientY);
          startX = pt.x;
          startY = pt.y;
          origXPct = this.layout[key].xPct;
          origYPct = this.layout[key].yPct;
          el.classList.add('dragging');
          el.setPointerCapture(e.pointerId);
          e.preventDefault();
          e.stopPropagation();
        },
        true
      );

      el.addEventListener(
        'pointermove',
        (e) => {
          if (!this.editMode || e.pointerId !== dragPid) return;
          const { w: vw, h: vh } = getAppViewportSize();
          const pt = viewportToAppPoint(e.clientX, e.clientY);
          const dxPct = ((pt.x - startX) / Math.max(1, vw)) * 100;
          const dyPct = ((pt.y - startY) / Math.max(1, vh)) * 100;
          this.layout[key].xPct = clamp(origXPct + dxPct, 6, 94);
          this.layout[key].yPct = clamp(origYPct + dyPct, 10, 92);
          el.style.left = `${this.layout[key].xPct.toFixed(2)}%`;
          el.style.top = `${this.layout[key].yPct.toFixed(2)}%`;
          e.preventDefault();
          e.stopPropagation();
        },
        true
      );

      const finishDrag = (e) => {
        if (e.pointerId !== dragPid) return;
        dragPid = null;
        el.classList.remove('dragging');
        this._saveOrientationLayout();
      };
      el.addEventListener('pointerup', finishDrag, true);
      el.addEventListener('pointercancel', finishDrag, true);
    }
  }

  setTouchVisible(visible) {
    this.touchEnabled = Boolean(visible);
    this.dom.touchLayer?.classList.toggle('hidden', !this.touchEnabled);
    this.dom.btnTouchToggle?.classList.toggle('active', this.touchEnabled);
    if (this.dom.chkTouchEnabled) {
      this.dom.chkTouchEnabled.checked = this.touchEnabled;
    }
    if (!this.touchEnabled) {
      this._clearTouchActiveInputs();
    }
  }

  _updateJoystickVisual(dx = 0, dy = 0) {
    if (this.dom.joystickKnob) {
      this.dom.joystickKnob.style.transform = `translate(${dx.toFixed(1)}px, ${dy.toFixed(1)}px)`;
    }
  }

  /**
   * Agile Single-Joystick translator -> legal 5-bit 4399 TankInput byte.
   *   - Light push (0.14 <= mag < 0.36): pure in-place precision rotation (no unwanted forward creep!).
   *   - Full push (mag >= 0.36):
   *       * 'smart': <= 55° drives forward + steers; 55°..118° pivots sharply in place (zero wall-slam!);
   *                  >= 118° (exit <= 96°) seamlessly drives in reverse with tail aligned to stick!
   *       * 'heading': always turns nose to stick (<= 55° drives forward; > 55° pivots sharply in place).
   */
  _joystickToBitmask(snap, controlledSlot) {
    const mag = Math.hypot(this.joyVec.x, this.joyVec.y);
    if (mag < 0.14) {
      this.smartInReverse = false;
      this.dom.joystickKnob?.classList.remove('reversing');
      return 0;
    }

    // 4399 angle convention: 0 deg = Up (-Y), 90 deg = Right (+X), 180 deg = Down (+Y), 270 deg = Left (-X)
    const desiredDeg = ((Math.atan2(this.joyVec.x, -this.joyVec.y) * 180) / Math.PI + 360) % 360;

    let curDeg = null;
    let controllingRc = false;
    if (snap && snap.valid) {
      const tank = Array.isArray(snap.tanks) ? snap.tanks.find((t) => t.id === controlledSlot) : null;
      if (tank && tank.control_locked && Array.isArray(snap.projectiles)) {
        const rc = snap.projectiles.find(
          (p) => p.owner === controlledSlot && normalizeProjectileKey(p.kind) === 'remote'
        );
        if (rc) {
          curDeg = Number(rc.angle) || 0;
          controllingRc = true;
        }
      }
      if (curDeg === null && tank && tank.alive) {
        curDeg = Number(tank.angle) || 0;
      }
    }

    // Fallback when tank angle unavailable: direct 4-way
    if (curDeg === null) {
      this.dom.joystickKnob?.classList.remove('reversing');
      let bits = 0;
      if (this.joyVec.y < -0.22) bits |= BIT_FWD;
      if (this.joyVec.y > 0.22) bits |= BIT_BACK;
      if (this.joyVec.x < -0.25) bits |= BIT_LEFT;
      if (this.joyVec.x > 0.25) bits |= BIT_RIGHT;
      return bits;
    }

    const delta = ((((desiredDeg - curDeg) % 360) + 540) % 360) - 180;
    const absDelta = Math.abs(delta);

    // RC missile flies continuously forward — only steer left/right with crisp 5° deadzone
    if (controllingRc) {
      this.smartInReverse = false;
      this.dom.joystickKnob?.classList.remove('reversing');
      let bits = BIT_FWD;
      if (delta > 5) bits |= BIT_RIGHT;
      else if (delta < -5) bits |= BIT_LEFT;
      return bits;
    }

    // Inner precision aim ring: light thumb tilt rotates tank cleanly in place without creeping into walls!
    if (mag < 0.36) {
      this.smartInReverse = false;
      this.dom.joystickKnob?.classList.remove('reversing');
      let bits = 0;
      if (delta > 5) bits |= BIT_RIGHT;
      else if (delta < -5) bits |= BIT_LEFT;
      return bits;
    }

    // Pure nose-following mode ('heading'): never auto-reverses; pivots cleanly > 55° so corners never slam walls
    if (this.padMode === 'heading') {
      this.smartInReverse = false;
      this.dom.joystickKnob?.classList.remove('reversing');
      let bits = 0;
      if (delta > 5) bits |= BIT_RIGHT;
      else if (delta < -5) bits |= BIT_LEFT;
      if (absDelta <= 55) bits |= BIT_FWD;
      return bits;
    }

    // Default 'smart' agile bi-directional single stick:
    //   - Enter reverse cleanly when pulling behind tank (>= 118°), exit hysteresis at <= 96°
    if (!this.smartInReverse && absDelta >= 118) {
      this.smartInReverse = true;
    } else if (this.smartInReverse && absDelta <= 96) {
      this.smartInReverse = false;
    }
    this.dom.joystickKnob?.classList.toggle('reversing', this.smartInReverse);

    let bits = 0;
    if (!this.smartInReverse) {
      if (delta > 5) bits |= BIT_RIGHT;
      else if (delta < -5) bits |= BIT_LEFT;
      // Only drive forward once aligned within 55° so sharp turns pivot in place cleanly!
      if (absDelta <= 55) bits |= BIT_FWD;
    } else {
      const revDeg = (desiredDeg + 180) % 360;
      const revDelta = ((((revDeg - curDeg) % 360) + 540) % 360) - 180;
      const absRevDelta = Math.abs(revDelta);
      if (revDelta > 5) bits |= BIT_RIGHT;
      else if (revDelta < -5) bits |= BIT_LEFT;
      if (absRevDelta <= 58) bits |= BIT_BACK;
    }
    return bits;
  }

  sampleP1(allowArrows, snap, controlledSlot = 0) {
    let bits = 0;
    if (this.keys.has('KeyW')) bits |= BIT_FWD;
    if (this.keys.has('KeyS')) bits |= BIT_BACK;
    if (this.keys.has('KeyA')) bits |= BIT_LEFT;
    if (this.keys.has('KeyD')) bits |= BIT_RIGHT;
    if (this.keys.has('Space') || this.keys.has('KeyQ') || this.keys.has('KeyJ')) bits |= BIT_FIRE;

    if (allowArrows) {
      if (this.keys.has('ArrowUp')) bits |= BIT_FWD;
      if (this.keys.has('ArrowDown')) bits |= BIT_BACK;
      if (this.keys.has('ArrowLeft')) bits |= BIT_LEFT;
      if (this.keys.has('ArrowRight')) bits |= BIT_RIGHT;
      if (this.keys.has('KeyM') || this.keys.has('Enter')) bits |= BIT_FIRE;
    }

    // Never drive or fire via touch while editing custom touch button layout!
    if (this.touchEnabled && !this.editMode) {
      bits |= this._joystickToBitmask(snap, controlledSlot);
      if (this.firePointers.size > 0 || this.fireTapPending) {
        bits |= BIT_FIRE;
        this.fireTapPending = false;
      }
    }
    return bits;
  }

  sampleP2() {
    let bits = 0;
    if (this.keys.has('ArrowUp')) bits |= BIT_FWD;
    if (this.keys.has('ArrowDown')) bits |= BIT_BACK;
    if (this.keys.has('ArrowLeft')) bits |= BIT_LEFT;
    if (this.keys.has('ArrowRight')) bits |= BIT_RIGHT;
    if (this.keys.has('KeyM') || this.keys.has('Enter') || this.keys.has('Numpad0')) bits |= BIT_FIRE;
    return bits;
  }
}

// ============================================================================
// Built-in 1v1 Bot Catalog (enriched dynamically from GET /api/bots)
// ============================================================================
const DEFAULT_BOT_CATALOG = [
  {
    kind: 0,
    id: 'laika',
    name: 'Laika',
    title: '原版 4399 AI',
    desc: '经典官方 AI，本地 WASM 秒开零延迟，也可联机添加',
    badge: '本地秒开',
    available: true,
  },
  {
    kind: 1,
    id: 'master',
    name: 'Master4399',
    title: '全武器大师 · S级',
    desc: '精通激光折射、死光预判与走位闪避的顶级大师',
    badge: 'S 级',
    available: true,
  },
  {
    kind: 2,
    id: 'sniper',
    name: 'Sniper',
    title: '折射狙击手',
    desc: '擅长卡角折射、远距穿墙反弹与精准预判射击',
    badge: '狙击',
    available: true,
  },
  {
    kind: 3,
    id: 'rusher',
    name: 'Rusher',
    title: '狂暴突击手',
    desc: '高速贴脸压迫、积极抢箱与近距压制打法',
    badge: '突击',
    available: true,
  },
  {
    kind: 4,
    id: 'trapper',
    name: 'Trapper',
    title: '诡雷控场师',
    desc: '擅长关键通道布雷、道具控场与反手围堵',
    badge: '控场',
    available: true,
  },
];

// ============================================================================
// Main Application Controller
// ============================================================================
class Tank4399App {
  constructor() {
    this.dom = this._collectDom();
    this.wasm = new WasmBridge();
    this.sprites = new Sprites4399('/assets/skins');
    this.audio = new Audio4399('/assets/sounds');
    this.vfx = new Vfx4399();
    this.spectator = new SpectatorOverlay();
    this.renderer = new Renderer4399(this.dom.canvas, this.sprites, this.vfx);
    this.input = new InputController(
      this.dom,
      this.audio,
      (msg, style, ms) => this.showToast(msg, style, ms),
      () => this.closeMenu()
    );

    // Active gameplay engine mode: 'local' (0), 'online' (1), 'replay' (2)
    this.activeTab = 'local';
    // Floating modal state (independent of activeTab so opening/browsing menu never squishes or resets canvas!)
    this.menuOpen = false;
    this.menuTab = 'duel';

    this.localPreset = '1p_laika';
    this.localBrawlMode = false;
    this.latestSnap = null;

    // 1v1 Bot Opponent Selector state
    this.botCatalog = DEFAULT_BOT_CATALOG.map((b) => ({ ...b }));
    this.selectedDuelBotKind = 0;
    this.duelBrawlMode = false;
    this.duelLargeMaze = false;
    // Custom Multiplayer (FFA 2-8P / 2v2 Team) Roster Builder state
    this.multiTeam2v2 = false;
    this.multiBotSlots = [1, 2, 3]; // Default 4P All-Star: Master4399 + Sniper + Rusher
    this.multiBrawlMode = false;
    this.multiLargeMaze = true;
    this.pendingDuel = null;
    this.activeDuelBotName = null;
    this.toastTimer = null;
    this._landscapeEnteredFullscreen = false;
    this._nativeLandscapeLocked = false;

    // Cyber Cricket Spectator Overlays (L Labels: translucent -> compact -> hidden, X Trails)
    this.labelMode = 'hidden';
    this.showTrails = false;
    this.labelsManualOverride = false;

    // Pacing & Telemetry (default 60Hz on mobile for thermal comfort; 90/120/Auto always selectable!)
    this.pacingMode = this._loadSavedPacingMode();
    if (this.dom.pacingSelect) {
      this.dom.pacingSelect.value = this.pacingMode;
    }
    this.logicAccumMs = 0;
    this.lastFramePerfMs = performance.now();
    this.lastRenderPerfMs = 0;
    this.frameTimestamps = [];
    this.tickTimestamps = [];
    this.lastTelemetryUpdate = 0;
    this._localTelemetryRound = -1;
    this._localTelemetryStartTick = 0;
    this._localTelemetryPrevScores = [];

    // HUD cache to avoid redundant DOM rebuilds at 120Hz
    this.lastScoreKey = '';
    this.lastLaikaPose = '';
    this.lastRailModeText = '';

    // Online Multiplayer state
    this.ws = null;
    this.netConnected = false;
    this.netJoined = false;
    this.netYourSlot = null;
    this.netIsHost = false;
    this.netReady = false;
    this.netDesyncCount = 0;
    this.netRttMs = null;
    this.netPingTimer = null;
    this.netLastTickPerfMs = performance.now();
    this.netLastInputSentAt = 0;
    this.netLastInputByte = -1;
    this.netLastSnapTick = -1;
    this.netInviteToastTimer = null;
    this.netConfig = {
      max_tanks: 4,
      max_bullets: 5,
      brawl_mode: false,
      large_maze: false,
      team_2v2: false,
    };

    // Replay & Endgame Takeover state
    this.replayInfo = null;
    this.replayPlaying = false;
    this.replaySpeed = 1.0;
    this.curatedReplays = [];
    this.activeCuratedFile = null;
    this.activeReplayTitle = '';
    this.replayLoadSeq = 0;

    this._initDefaults();
    this._applyUrlParams();
    this._renderBotCatalog();
    this._bindUiEvents();
    this.labelMode = this._defaultLabelModeForContext();
    this._syncOverlayButtons();
    this._syncBrawlButton();
    this._syncOnlineRuleUi();
    this._syncReplayDockVisibility();
    this._syncRotateButton();
  }

  _collectDom() {
    const byId = (id) => document.getElementById(id);
    return {
      appViewport: byId('appViewport'),
      // Side Rails
      leftRail: byId('leftRail'),
      railModePill: byId('railModePill'),
      teamScorePill: byId('teamScorePill'),
      scoreCards: byId('scoreCards'),
      laikaBox: byId('laikaBox'),
      laikaPortraitCanvas: byId('laikaPortraitCanvas'),
      laikaMood: byId('laikaMood'),
      rightRail: byId('rightRail'),
      btnOpenMenu: byId('btnOpenMenu'),
      btnQuickDuel: byId('btnQuickDuel'),
      btnLocalRestart: byId('btnLocalRestart'),
      btnLocalBrawl: byId('btnLocalBrawl'),
      btnToggleLabels: byId('btnToggleLabels'),
      btnTouchToggle: byId('btnTouchToggle'),
      btnEditTouch: byId('btnEditTouch'),
      btnMute: byId('btnMute'),
      btnRotateLandscape: byId('btnRotateLandscape'),
      btnFullscreen: byId('btnFullscreen'),
      telemetryPill: byId('telemetryPill'),
      fpsReadout: byId('fpsReadout'),
      tpsReadout: byId('tpsReadout'),
      rttWrap: byId('rttWrap'),
      rttReadout: byId('rttReadout'),
      // Floating Menu Modal
      menuModal: byId('menuModal'),
      menuBackdrop: byId('menuBackdrop'),
      btnCloseMenu: byId('btnCloseMenu'),
      tabBtns: Array.from(document.querySelectorAll('.tab-btn')),
      panelDuel: byId('panelDuel'),
      panelLocal: byId('panelLocal'),
      panelOnline: byId('panelOnline'),
      panelReplay: byId('panelReplay'),
      panelTouch: byId('panelTouch'),
      // Mobile Touch Settings Tab
      btnStickModeSmart: byId('btnStickModeSmart'),
      btnStickModeHeading: byId('btnStickModeHeading'),
      chkTouchEnabled: byId('chkTouchEnabled'),
      chkFloatingStick: byId('chkFloatingStick'),
      modalStickScaleRange: byId('modalStickScaleRange'),
      modalStickScaleVal: byId('modalStickScaleVal'),
      modalFireScaleRange: byId('modalFireScaleRange'),
      modalFireScaleVal: byId('modalFireScaleVal'),
      modalRailScaleRange: byId('modalRailScaleRange'),
      modalRailScaleVal: byId('modalRailScaleVal'),
      modalTouchOpacityRange: byId('modalTouchOpacityRange'),
      modalTouchOpacityVal: byId('modalTouchOpacityVal'),
      btnTouchEnterDrag: byId('btnTouchEnterDrag'),
      btnTouchModalReset: byId('btnTouchModalReset'),
      // Duel 1v1 Tab
      duelBotGrid: byId('duelBotGrid'),
      duelRuleClassic: byId('duelRuleClassic'),
      duelRuleBrawl: byId('duelRuleBrawl'),
      duelLargeMaze: byId('duelLargeMaze'),
      btnStartDuel: byId('btnStartDuel'),
      duelStatusText: byId('duelStatusText'),
      // Local & Custom Multiplayer Tab
      multiModeFfa: byId('multiModeFfa'),
      multiMode2v2: byId('multiMode2v2'),
      multiTemplateBtns: Array.from(document.querySelectorAll('[data-multi-template]')),
      multiSlotList: byId('multiSlotList'),
      btnMultiAddSlot: byId('btnMultiAddSlot'),
      multiBrawlMode: byId('multiBrawlMode'),
      multiLargeMaze: byId('multiLargeMaze'),
      btnStartMulti: byId('btnStartMulti'),
      multiStatusText: byId('multiStatusText'),
      presetBtns: Array.from(document.querySelectorAll('[data-preset]')),
      btnLocalModalRestart: byId('btnLocalModalRestart'),
      btnLocalModalBrawl: byId('btnLocalModalBrawl'),
      btnLocalSpawnCrate: byId('btnLocalSpawnCrate'),
      btnWeaponDrawer: byId('btnWeaponDrawer'),
      weaponDrawer: byId('weaponDrawer'),
      pacingSelect: byId('pacingSelect'),
      btnToggleTrails: byId('btnToggleTrails'),
      // Online Tab
      netWsUrl: byId('netWsUrl'),
      netRoomId: byId('netRoomId'),
      netNickname: byId('netNickname'),
      netRole: byId('netRole'),
      btnNetConnect: byId('btnNetConnect'),
      btnNetCopyInvite: byId('btnNetCopyInvite'),
      netStatusBadge: byId('netStatusBadge'),
      netSyncBadge: byId('netSyncBadge'),
      btnNetResync: byId('btnNetResync'),
      netLobbyBar: byId('netLobbyBar'),
      netSeatList: byId('netSeatList'),
      netHostRules: byId('netHostRules'),
      netMaxTanksSelect: byId('netMaxTanksSelect'),
      btnNetRuleBrawl: byId('btnNetRuleBrawl'),
      btnNetRuleLargeMaze: byId('btnNetRuleLargeMaze'),
      btnNetRuleTeam2v2: byId('btnNetRuleTeam2v2'),
      netRuleBadge: byId('netRuleBadge'),
      btnNetReady: byId('btnNetReady'),
      netBotSelect: byId('netBotSelect'),
      btnNetAddBot: byId('btnNetAddBot'),
      btnNetAddLaika: byId('btnNetAddLaika'),
      netQuickBotBtns: Array.from(document.querySelectorAll('[data-quick-bot]')),
      btnNetRemoveLaika: byId('btnNetRemoveLaika'),
      btnNetStart: byId('btnNetStart'),
      btnNetRestart: byId('btnNetRestart'),
      // Replay Tab & Slim Floating Replay Dock
      replayDock: byId('replayDock'),
      btnReplayOpenMenu: byId('btnReplayOpenMenu'),
      btnReplayWatchNow: byId('btnReplayWatchNow'),
      replayFileInput: byId('replayFileInput'),
      btnReplayPlay: byId('btnReplayPlay'),
      btnReplayStepBack: byId('btnReplayStepBack'),
      btnReplayStepFwd: byId('btnReplayStepFwd'),
      replaySpeed: byId('replaySpeed'),
      takeoverSlot: byId('takeoverSlot'),
      btnTakeover: byId('btnTakeover'),
      btnCancelTakeover: byId('btnCancelTakeover'),
      curatedStrip: byId('curatedStrip'),
      curatedPills: byId('curatedPills'),
      btnRefreshReplays: byId('btnRefreshReplays'),
      replayTickText: byId('replayTickText'),
      replayScrubber: byId('replayScrubber'),
      killMarkers: byId('killMarkers'),
      replayKillBadge: byId('replayKillBadge'),
      replayMetaText: byId('replayMetaText'),
      // Stage
      stageWrap: byId('stageWrap'),
      dropHint: byId('dropHint'),
      wasmStatusBanner: byId('wasmStatusBanner'),
      toastBanner: byId('toastBanner'),
      takeoverBanner: byId('takeoverBanner'),
      takeoverSlotLabel: byId('takeoverSlotLabel'),
      canvas: byId('gameCanvas'),
      // Customizable Mobile Touch Controls (Single Stick + Fire + Independent Button Sizes)
      touchLayer: byId('touchLayer'),
      touchStickCatcher: byId('touchStickCatcher'),
      touchEditorBar: byId('touchEditorBar'),
      touchStickScaleRange: byId('touchStickScaleRange'),
      touchStickScaleVal: byId('touchStickScaleVal'),
      touchFireScaleRange: byId('touchFireScaleRange'),
      touchFireScaleVal: byId('touchFireScaleVal'),
      touchRailScaleRange: byId('touchRailScaleRange'),
      touchRailScaleVal: byId('touchRailScaleVal'),
      touchOpacityRange: byId('touchOpacityRange'),
      touchOpacityVal: byId('touchOpacityVal'),
      btnTouchResetLayout: byId('btnTouchResetLayout'),
      btnTouchDoneEdit: byId('btnTouchDoneEdit'),
      touchStickCluster: byId('touchStickCluster'),
      touchFireCluster: byId('touchFireCluster'),
      joystickZone: byId('joystickZone'),
      joystickKnob: byId('joystickKnob'),
      btnTouchFire: byId('btnTouchFire'),
    };
  }

  _initDefaults() {
    const proto = location.protocol === 'https:' ? 'wss' : 'ws';
    if (location.host) {
      this.dom.netWsUrl.value = `${proto}://${location.host}/ws`;
    } else {
      this.dom.netWsUrl.value = 'ws://127.0.0.1:11111/ws';
    }
  }

  _applyUrlParams() {
    try {
      const params = new URLSearchParams(location.search);
      const room = params.get('room');
      const name = params.get('name');
      const ws = params.get('ws');
      const tab = (params.get('tab') || '').toLowerCase();

      if (room && room.trim()) {
        this.dom.netRoomId.value = room.trim().slice(0, 32);
      }
      if (name && name.trim()) {
        this.dom.netNickname.value = name.trim().slice(0, 16);
      }
      if (ws && ws.trim()) {
        this.dom.netWsUrl.value = ws.trim();
      }
      if (tab === 'online' || tab === 'replay' || tab === 'local' || tab === 'duel') {
        this.initialUrlTab = tab;
      } else if (room && room.trim()) {
        this.initialUrlTab = 'online';
      } else {
        this.initialUrlTab = null;
      }
    } catch (_) {
      this.initialUrlTab = null;
    }
  }

  showToast(text, style = '', durationMs = 2400) {
    const el = this.dom.toastBanner;
    if (!el) return;
    el.textContent = text;
    el.className = 'toast-banner' + (style ? ` ${style}` : '');
    if (this.toastTimer) clearTimeout(this.toastTimer);
    if (durationMs > 0) {
      this.toastTimer = window.setTimeout(() => {
        el.classList.add('hidden');
        this.toastTimer = null;
      }, durationMs);
    }
  }

  openMenu(tab = null) {
    if (this.input.editMode) {
      this.input.setEditMode(false);
    }
    this.menuOpen = true;
    this.dom.menuModal?.classList.remove('hidden');
    if (tab) {
      this.setMenuTab(tab);
    } else {
      this.setMenuTab(this.menuTab);
    }
    const body = this.dom.menuModal?.querySelector('.menu-body');
    if (body) body.scrollTop = 0;
  }

  closeMenu() {
    this.menuOpen = false;
    this.dom.menuModal?.classList.add('hidden');
  }

  setMenuTab(tab) {
    const valid = ['duel', 'local', 'online', 'replay', 'touch'].includes(tab) ? tab : 'duel';
    this.menuTab = valid;
    for (const btn of this.dom.tabBtns) {
      const active = btn.dataset.tab === valid;
      btn.classList.toggle('active', active);
      btn.setAttribute('aria-selected', String(active));
    }
    this.dom.panelDuel?.classList.toggle('active', valid === 'duel');
    this.dom.panelLocal?.classList.toggle('active', valid === 'local');
    this.dom.panelOnline?.classList.toggle('active', valid === 'online');
    this.dom.panelReplay?.classList.toggle('active', valid === 'replay');
    this.dom.panelTouch?.classList.toggle('active', valid === 'touch');
  }

  _syncReplayDockVisibility() {
    const show = this.activeTab === 'replay';
    this.dom.replayDock?.classList.toggle('hidden', !show);
    this.dom.btnReplayWatchNow?.classList.toggle('hidden', !(this.replayInfo?.loaded));
  }

  async fetchBotCatalog() {
    try {
      const resp = await fetch('/api/bots', { cache: 'no-cache' });
      if (!resp.ok) return;
      const data = await resp.json();
      const list = Array.isArray(data?.bots) ? data.bots : [];
      if (list.length === 0) return;
      const byKind = new Map(DEFAULT_BOT_CATALOG.map((b) => [b.kind, b]));
      this.botCatalog = list.map((b) => {
        const k = Number(b.kind) || 0;
        const fallback = byKind.get(k) || {};
        return {
          kind: k,
          id: b.id || fallback.id || `bot${k}`,
          name: b.name || fallback.name || `Bot ${k}`,
          title: b.title || fallback.title || '',
          desc: b.desc || fallback.desc || '',
          badge: fallback.badge || (k === 0 ? '本地秒开' : '联机 AI'),
          available: b.available !== false,
        };
      });
      this._renderBotCatalog();
    } catch (_) {
      // Keep built-in fallback catalog seamlessly
    }
  }

  _renderBotCatalog() {
    const grid = this.dom.duelBotGrid;
    if (grid) {
      const frag = document.createDocumentFragment();
      for (const bot of this.botCatalog) {
        const card = document.createElement('button');
        card.type = 'button';
        card.className = 'bot-card' + (bot.kind === this.selectedDuelBotKind ? ' selected' : '');
        card.dataset.botKind = String(bot.kind);
        card.setAttribute('role', 'radio');
        card.setAttribute('aria-checked', String(bot.kind === this.selectedDuelBotKind));

        const top = document.createElement('div');
        top.className = 'bot-card-top';
        const nm = document.createElement('span');
        nm.className = 'bot-name';
        nm.textContent = bot.name;
        const badge = document.createElement('span');
        badge.className = 'bot-badge';
        badge.textContent = bot.badge || (bot.kind === 0 ? '本地秒开' : '联机 AI');
        top.appendChild(nm);
        top.appendChild(badge);

        const title = document.createElement('span');
        title.className = 'bot-title';
        title.textContent = bot.title || '';

        const desc = document.createElement('span');
        desc.className = 'bot-desc';
        desc.textContent = bot.desc || '';

        card.appendChild(top);
        if (bot.title) card.appendChild(title);
        if (bot.desc) card.appendChild(desc);

        card.addEventListener('click', () => {
          this.audio.unlock();
          this.audio.playUiClick();
          this.selectedDuelBotKind = bot.kind;
          this._renderBotCatalog();
          this._syncDuelStatusText();
        });
        frag.appendChild(card);
      }
      grid.replaceChildren(frag);
    }

    // Also populate Online Lobby Bot selector
    if (this.dom.netBotSelect) {
      const prev = this.dom.netBotSelect.value;
      const frag = document.createDocumentFragment();
      for (const bot of this.botCatalog) {
        const opt = document.createElement('option');
        opt.value = String(bot.kind);
        opt.textContent = bot.title ? `${bot.name} (${bot.title})` : bot.name;
        frag.appendChild(opt);
      }
      this.dom.netBotSelect.replaceChildren(frag);
      if (prev) this.dom.netBotSelect.value = prev;
    }

    this._syncDuelStatusText();
    this._renderMultiRoster();
  }

  _botEntryByKind(kind) {
    return this.botCatalog.find((b) => b.kind === kind) || this.botCatalog[0] || DEFAULT_BOT_CATALOG[0];
  }

  _renderMultiRoster() {
    const container = this.dom.multiSlotList;
    if (!container) return;

    const is2v2 = Boolean(this.multiTeam2v2);
    if (is2v2) {
      while (this.multiBotSlots.length < 3) this.multiBotSlots.push(0);
      if (this.multiBotSlots.length > 3) this.multiBotSlots = this.multiBotSlots.slice(0, 3);
    } else {
      if (this.multiBotSlots.length < 1) this.multiBotSlots = [0];
      if (this.multiBotSlots.length > 7) this.multiBotSlots = this.multiBotSlots.slice(0, 7);
    }

    const totalTanks = 1 + this.multiBotSlots.length;
    const aiMask = ((1 << totalTanks) - 1) & ~1;
    const frag = document.createDocumentFragment();

    // Slot 0: P1 (Human)
    const p1Card = document.createElement('div');
    p1Card.className = 'multi-slot-card is-human' + (is2v2 ? ' team-red' : '');
    const p1Head = document.createElement('div');
    p1Head.className = 'multi-slot-head';
    const p1Title = document.createElement('span');
    p1Title.className = 'multi-slot-title';
    const p1Dot = document.createElement('span');
    p1Dot.className = 'multi-slot-dot';
    p1Dot.style.background = getTeamColors(0, aiMask, is2v2).badge;
    p1Title.appendChild(p1Dot);
    p1Title.appendChild(document.createTextNode('1号位 · P1'));
    const p1Role = document.createElement('span');
    p1Role.className = 'multi-slot-role' + (is2v2 ? ' red' : '');
    p1Role.textContent = is2v2 ? '红队1 (你)' : '玩家 (你)';
    p1Head.appendChild(p1Title);
    p1Head.appendChild(p1Role);
    const p1Tag = document.createElement('div');
    p1Tag.className = 'multi-slot-human-tag';
    p1Tag.textContent = '本地操控 (WASD / 摇杆)';
    p1Card.appendChild(p1Head);
    p1Card.appendChild(p1Tag);
    frag.appendChild(p1Card);

    // Slots 1..N: Configurable AI Bots
    this.multiBotSlots.forEach((botKind, idx) => {
      const slot = idx + 1;
      const card = document.createElement('div');
      card.className =
        'multi-slot-card' + (is2v2 ? (slot < 2 ? ' team-red' : ' team-blue') : '');

      const head = document.createElement('div');
      head.className = 'multi-slot-head';

      const title = document.createElement('span');
      title.className = 'multi-slot-title';
      const dot = document.createElement('span');
      dot.className = 'multi-slot-dot';
      dot.style.background = getTeamColors(slot, aiMask, is2v2).badge;
      title.appendChild(dot);
      title.appendChild(document.createTextNode(`${slot + 1}号位`));

      const rightBox = document.createElement('span');
      rightBox.style.display = 'inline-flex';
      rightBox.style.alignItems = 'center';
      rightBox.style.gap = '4px';

      const roleTag = document.createElement('span');
      roleTag.className =
        'multi-slot-role' + (is2v2 ? (slot < 2 ? ' red' : ' blue') : '');
      roleTag.textContent = is2v2
        ? slot === 1
          ? '红队队友'
          : `蓝队${slot - 1}`
        : `对手 ${slot}`;
      rightBox.appendChild(roleTag);

      if (!is2v2 && this.multiBotSlots.length > 1) {
        const rmBtn = document.createElement('button');
        rmBtn.type = 'button';
        rmBtn.className = 'multi-slot-remove';
        rmBtn.title = '移除此对手';
        rmBtn.textContent = '×';
        rmBtn.addEventListener('click', () => {
          this.audio.playUiClick();
          this.multiBotSlots.splice(idx, 1);
          this._renderMultiRoster();
        });
        rightBox.appendChild(rmBtn);
      }

      head.appendChild(title);
      head.appendChild(rightBox);

      const sel = document.createElement('select');
      sel.className = 'arcade-select multi-slot-select';
      sel.setAttribute('aria-label', `${slot + 1}号位 AI 选择`);
      for (const bot of this.botCatalog) {
        const opt = document.createElement('option');
        opt.value = String(bot.kind);
        opt.textContent = bot.title ? `${bot.name} · ${bot.title}` : bot.name;
        if (bot.kind === botKind) opt.selected = true;
        sel.appendChild(opt);
      }
      sel.addEventListener('change', () => {
        this.multiBotSlots[idx] = Number(sel.value) || 0;
        this._syncMultiStatusText();
        sel.blur();
      });

      card.appendChild(head);
      card.appendChild(sel);
      frag.appendChild(card);
    });

    container.replaceChildren(frag);
    this._syncMultiStatusText();
  }

  _syncMultiStatusText() {
    const is2v2 = Boolean(this.multiTeam2v2);
    if (this.dom.multiModeFfa) {
      this.dom.multiModeFfa.classList.toggle('selected-preset', !is2v2);
      this.dom.multiModeFfa.setAttribute('aria-pressed', String(!is2v2));
    }
    if (this.dom.multiMode2v2) {
      this.dom.multiMode2v2.classList.toggle('selected-preset', is2v2);
      this.dom.multiMode2v2.setAttribute('aria-pressed', String(is2v2));
    }
    if (this.dom.btnMultiAddSlot) {
      const canAdd = !is2v2 && this.multiBotSlots.length < 7;
      this.dom.btnMultiAddSlot.classList.toggle('hidden', is2v2);
      this.dom.btnMultiAddSlot.disabled = !canAdd;
      this.dom.btnMultiAddSlot.textContent = canAdd
        ? `+ 添加对手 (${1 + this.multiBotSlots.length}/8)`
        : '已达最大 8 人';
    }
    if (this.dom.multiBrawlMode) {
      this.dom.multiBrawlMode.checked = Boolean(this.multiBrawlMode);
    }
    if (this.dom.multiLargeMaze) {
      this.dom.multiLargeMaze.checked = Boolean(this.multiLargeMaze);
    }
    if (this.dom.multiStatusText) {
      const botNames = this.multiBotSlots.map((k) => this._botEntryByKind(k).name);
      const allLaikaLocal = this.multiBotSlots.every((k) => k === 0) && 1 + this.multiBotSlots.length <= 4;
      const modeDesc = is2v2
        ? `2v2 团队 · 红(P1+${botNames[0] || 'Laika'}) vs 蓝(${botNames[1] || 'Laika'}+${botNames[2] || 'Laika'})`
        : `${1 + this.multiBotSlots.length}人混战 · P1 vs ${botNames.join(' + ')}`;
      const extras = [];
      if (this.multiBrawlMode) extras.push('护盾乱斗');
      if (this.multiLargeMaze) extras.push('10×7大迷宫');
      extras.push(allLaikaLocal ? '本地秒开' : '联机AI房');
      this.dom.multiStatusText.textContent = `${modeDesc} · ${extras.join(' · ')}`;
    }
  }

  applyMultiTemplate(tpl) {
    if (tpl === 'ffa3_elite') {
      this.multiTeam2v2 = false;
      this.multiBotSlots = [1, 2]; // Master4399 + Sniper
      this.multiLargeMaze = false;
    } else if (tpl === 'ffa4_allstar') {
      this.multiTeam2v2 = false;
      this.multiBotSlots = [1, 2, 3]; // Master4399 + Sniper + Rusher
      this.multiLargeMaze = true;
    } else if (tpl === 'team2v2_elite') {
      this.multiTeam2v2 = true;
      this.multiBotSlots = [1, 2, 4]; // P1+Master vs Sniper+Trapper
      this.multiLargeMaze = true;
    } else if (tpl === 'ffa4_laika') {
      this.multiTeam2v2 = false;
      this.multiBotSlots = [0, 0, 0];
      this.multiLargeMaze = true;
    }
    this._renderMultiRoster();
  }

  startCustomMultiMatch() {
    if (!this.wasm.ready) {
      this.showToast('WASM 核心尚未加载完成', 'warn');
      return;
    }
    const is2v2 = Boolean(this.multiTeam2v2);
    const botKinds = is2v2
      ? [
          this.multiBotSlots[0] ?? 0,
          this.multiBotSlots[1] ?? 0,
          this.multiBotSlots[2] ?? 0,
        ]
      : this.multiBotSlots.slice(0, 7);
    if (botKinds.length === 0) botKinds.push(0);

    const totalTanks = 1 + botKinds.length;
    const brawl = Boolean(this.multiBrawlMode);
    const largeMaze = is2v2 ? true : Boolean(this.multiLargeMaze);
    const allLaikaLocal = botKinds.every((k) => k === 0) && totalTanks <= 4;

    if (allLaikaLocal) {
      // Zero-latency local WASM match!
      this._clearPendingDuel();
      if (this.netConnected) this.disconnectOnline();
      this.activeDuelBotName = null;
      this.localBrawlMode = brawl;
      this._syncBrawlButton();
      this.wasm.localSetBrawl(brawl ? 1 : 0);
      this.switchTab('local');
      this.localPreset = is2v2 ? 'team_2v2' : totalTanks >= 4 ? '4p_large' : totalTanks === 3 ? '1p_2laika' : '1p_laika';
      const aiMask = ((1 << totalTanks) - 1) & ~1;
      this.wasm.localNewConfigured(randomSeedBigInt(), totalTanks, aiMask, largeMaze ? 1 : 0, is2v2 ? 1 : 0);
      this.logicAccumMs = 0;
      this.vfx.reset();
      this.spectator.clearAll();
      this.audio.resetSequence();
      this.lastScoreKey = '';
      if (!this.labelsManualOverride) {
        this.labelMode = totalTanks > 2 || brawl ? 'translucent' : 'hidden';
        this._syncOverlayButtons();
      }
      this._refreshSnapshot(0);
      this.closeMenu();
      this.showToast(
        is2v2 ? '开始本地 2v2 团队战 (全 Laika)' : `开始本地 ${totalTanks}人混战 (全 Laika)`,
        'ok',
        1800
      );
      return;
    }

    // Server-powered custom multi-bot room (2-8P FFA or 2v2 with any mix of Master4399 / Sniper / Rusher / Trapper / Laika)
    const botNames = botKinds.map((k) => this._botEntryByKind(k).name);
    const summaryName = is2v2
      ? `2v2 (${botNames[0]} vs ${botNames[1]}+${botNames[2]})`
      : `${totalTanks}P (${botNames.join('+')})`;
    const randHex = Math.floor(Math.random() * 0xffff)
      .toString(16)
      .padStart(4, '0');
    const roomId = `${is2v2 ? 't2v2' : `ffa${totalTanks}`}_${randHex}`;
    const proto = location.protocol === 'https:' ? 'wss' : 'ws';
    const wsUrl =
      (this.dom.netWsUrl?.value || '').trim() ||
      (location.host ? `${proto}://${location.host}/ws` : 'ws://127.0.0.1:11111/ws');

    this._clearPendingDuel();
    this.dom.netWsUrl.value = wsUrl;
    this.dom.netRoomId.value = roomId;
    this.dom.netRole.value = '0';
    this.activeDuelBotName = summaryName;
    this.pendingDuel = {
      botKinds,
      maxTanks: totalTanks,
      team2v2: is2v2,
      name: summaryName,
      brawl,
      largeMaze,
      stage: 'connecting',
      startTimer: null,
    };

    this.switchTab('online');
    this.closeMenu();
    this.showToast(`正在组建 ${summaryName}...`, '', 4000);
    this.connectOnline();
  }

  _syncDuelStatusText() {
    const bot = this.botCatalog.find((b) => b.kind === this.selectedDuelBotKind) || this.botCatalog[0];
    if (this.dom.duelRuleClassic) {
      this.dom.duelRuleClassic.classList.toggle('selected-preset', !this.duelBrawlMode);
      this.dom.duelRuleClassic.setAttribute('aria-pressed', String(!this.duelBrawlMode));
    }
    if (this.dom.duelRuleBrawl) {
      this.dom.duelRuleBrawl.classList.toggle('selected-preset', this.duelBrawlMode);
      this.dom.duelRuleBrawl.setAttribute('aria-pressed', String(this.duelBrawlMode));
    }
    if (this.dom.duelStatusText && bot) {
      const ruleName = this.duelBrawlMode ? '护盾道具乱斗 1v1' : '经典原版 1v1';
      const mazeStr = this.duelLargeMaze ? ' · 10×7大迷宫' : '';
      this.dom.duelStatusText.textContent = `已选：${bot.name} · ${ruleName}${mazeStr}`;
    }
  }

  startDuel1v1() {
    if (!this.wasm.ready) {
      this.showToast('WASM 核心尚未加载完成', 'warn');
      return;
    }
    const bot = this.botCatalog.find((b) => b.kind === this.selectedDuelBotKind) || this.botCatalog[0];
    const brawl = Boolean(this.duelBrawlMode);
    const largeMaze = Boolean(this.duelLargeMaze);

    if (bot.kind === 0) {
      // Instant zero-latency local WASM 1v1 vs Laika
      this._clearPendingDuel();
      if (this.netConnected) this.disconnectOnline();
      this.activeDuelBotName = 'Laika';
      this.localBrawlMode = brawl;
      this._syncBrawlButton();
      this.wasm.localSetBrawl(brawl ? 1 : 0);
      this.switchTab('local');
      this.localPreset = '1p_laika';
      for (const btn of this.dom.presetBtns) {
        btn.classList.toggle('selected-preset', btn.dataset.preset === '1p_laika');
      }
      this.wasm.localNewConfigured(randomSeedBigInt(), 2, 0b10, largeMaze ? 1 : 0, 0);
      this.logicAccumMs = 0;
      this.vfx.reset();
      this.spectator.clearAll();
      this.audio.resetSequence();
      this.lastScoreKey = '';
      this._refreshSnapshot(0);
      this.closeMenu();
      this.showToast(`开始 1v1：vs Laika (${brawl ? '护盾乱斗' : '经典原版'})`, 'ok', 1800);
      return;
    }

    // Server-powered 1v1 Bot duel (Master4399 / Sniper / Rusher / Trapper)
    const randHex = Math.floor(Math.random() * 0xffff)
      .toString(16)
      .padStart(4, '0');
    const roomId = `duel_${bot.id}_${randHex}`;
    const proto = location.protocol === 'https:' ? 'wss' : 'ws';
    const wsUrl = (this.dom.netWsUrl?.value || '').trim() || (location.host ? `${proto}://${location.host}/ws` : 'ws://127.0.0.1:11111/ws');

    this._clearPendingDuel();
    this.dom.netWsUrl.value = wsUrl;
    this.dom.netRoomId.value = roomId;
    this.dom.netRole.value = '0';
    this.activeDuelBotName = bot.name;
    this.pendingDuel = {
      kind: bot.kind,
      botKinds: [bot.kind],
      maxTanks: 2,
      team2v2: false,
      id: bot.id,
      name: bot.name,
      brawl,
      largeMaze,
      stage: 'connecting',
      startTimer: null,
    };

    this.switchTab('online');
    this.closeMenu();
    this.showToast(`正在召唤 ${bot.name}...`, '', 4000);
    this.connectOnline();
  }

  _clearPendingDuel() {
    if (this.pendingDuel?.startTimer) {
      clearTimeout(this.pendingDuel.startTimer);
    }
    this.pendingDuel = null;
  }

  restartActiveMatch() {
    if (!this.wasm.ready) return;
    if (this.activeTab === 'online') {
      if (this.netConnected && this.netIsHost) {
        this._sendWsBytes(this.wasm.netEncodeHostRestart());
        this.showToast('正在开启下一局...', '', 1400);
      } else {
        this.showToast('联机模式下仅房主可重开下一局', 'warn', 1800);
      }
      return;
    }
    if (this.activeTab === 'replay') {
      if (this.replayInfo?.loaded) {
        if (this.replayInfo.takeover) this.cancelTakeover();
        this.wasm.replaySeek(0);
        this.vfx.reset();
        this.spectator.clearAll();
        this.audio.resetSequence();
        this.replayPlaying = true;
        this._syncReplayState();
      }
      return;
    }
    this.wasm.localRestartRound();
    this.vfx.reset();
    this.spectator.clearAll();
    this.audio.resetSequence();
    this._refreshSnapshot(0);
  }

  async start() {
    // Unlock audio on first pointer interaction anywhere
    const unlockOnce = () => this.audio.unlock();
    window.addEventListener('pointerdown', unlockOnce, { passive: true });
    window.addEventListener('click', unlockOnce, { passive: true });

    // Load original 4399 sprites + 30 sounds + WASM core + Bot Catalog + Curated Replay Gallery in parallel
    this.fetchBotCatalog();
    this.fetchCuratedReplays();
    const [wasmResult] = await Promise.allSettled([
      this.wasm.load('./tank_wasm.wasm'),
      this.sprites.init(),
      this.audio.init(),
    ]);

    if (wasmResult.status === 'fulfilled') {
      this.dom.wasmStatusBanner.classList.add('hidden');
      if (this.localBrawlMode) {
        this.wasm.localSetBrawl(1);
      }
      this.startLocalPreset('1p_laika');
      if (this.initialUrlTab === 'online') {
        this.switchTab('online');
        this.openMenu('online');
      } else if (this.initialUrlTab === 'replay') {
        this.openMenu('replay');
      } else if (this.initialUrlTab === 'duel') {
        this.openMenu('duel');
      }
    } else {
      this.dom.wasmStatusBanner.textContent =
        '未找到或无法加载 tank_wasm.wasm — 请先运行 tools\\build_wasm.cmd 编译核心';
      this.dom.wasmStatusBanner.classList.add('error');
      console.error('[App] WASM load failed:', wasmResult.reason);
    }

    this.lastFramePerfMs = performance.now();
    requestAnimationFrame((t) => this._loop(t));
  }

  _bindUiEvents() {
    // Floating Overlay Menu open/close/tabs
    this.dom.btnOpenMenu?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      if (this.menuOpen) this.closeMenu();
      else this.openMenu();
    });

    this.dom.btnQuickDuel?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.openMenu('duel');
    });

    this.dom.btnCloseMenu?.addEventListener('click', () => {
      this.audio.playUiClick();
      this.closeMenu();
    });

    this.dom.menuBackdrop?.addEventListener('click', () => {
      this.audio.playUiClick();
      this.closeMenu();
    });

    for (const btn of this.dom.tabBtns) {
      btn.addEventListener('click', () => {
        this.audio.unlock();
        this.audio.playUiClick();
        this.setMenuTab(btn.dataset.tab);
      });
    }

    // 1v1 Duel Tab controls
    this.dom.duelRuleClassic?.addEventListener('click', () => {
      this.audio.playUiClick();
      this.duelBrawlMode = false;
      this._syncDuelStatusText();
    });

    this.dom.duelRuleBrawl?.addEventListener('click', () => {
      this.audio.playUiClick();
      this.duelBrawlMode = true;
      this._syncDuelStatusText();
    });

    this.dom.duelLargeMaze?.addEventListener('change', () => {
      this.duelLargeMaze = Boolean(this.dom.duelLargeMaze.checked);
      this._syncDuelStatusText();
    });

    this.dom.btnStartDuel?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.startDuel1v1();
    });

    // Custom Multiplayer Roster Builder controls
    this.dom.multiModeFfa?.addEventListener('click', () => {
      this.audio.playUiClick();
      this.multiTeam2v2 = false;
      this._renderMultiRoster();
    });

    this.dom.multiMode2v2?.addEventListener('click', () => {
      this.audio.playUiClick();
      this.multiTeam2v2 = true;
      this.multiLargeMaze = true;
      this._renderMultiRoster();
    });

    for (const btn of this.dom.multiTemplateBtns || []) {
      btn.addEventListener('click', () => {
        this.audio.playUiClick();
        this.applyMultiTemplate(btn.dataset.multiTemplate);
      });
    }

    this.dom.btnMultiAddSlot?.addEventListener('click', () => {
      this.audio.playUiClick();
      if (!this.multiTeam2v2 && this.multiBotSlots.length < 7) {
        // Cycle through distinct elite bots as default when adding a slot
        const nextKind = ((this.multiBotSlots.length) % 4) + 1;
        this.multiBotSlots.push(nextKind);
        if (1 + this.multiBotSlots.length >= 4) {
          this.multiLargeMaze = true;
        }
        this._renderMultiRoster();
      }
    });

    this.dom.multiBrawlMode?.addEventListener('change', () => {
      this.multiBrawlMode = Boolean(this.dom.multiBrawlMode.checked);
      this._syncMultiStatusText();
    });

    this.dom.multiLargeMaze?.addEventListener('change', () => {
      this.multiLargeMaze = Boolean(this.dom.multiLargeMaze.checked);
      this._syncMultiStatusText();
    });

    this.dom.btnStartMulti?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.startCustomMultiMatch();
    });

    // Pacing selector
    this.dom.pacingSelect?.addEventListener('change', () => {
      this.pacingMode = this.dom.pacingSelect.value;
      try {
        localStorage.setItem('tt4399_pacing_mode', this.pacingMode);
      } catch (_) {}
      this.lastRenderPerfMs = 0;
      this.dom.pacingSelect.blur();
    });

    // Spectator Overlay Toggles (L Labels, X Trails)
    this.dom.btnToggleLabels?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.toggleLabels();
    });

    this.dom.btnToggleTrails?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.toggleTrails();
    });

    // Mute toggle
    this.dom.btnMute?.addEventListener('click', () => {
      this.audio.unlock();
      const muted = this.audio.toggleMute();
      this.dom.btnMute.textContent = muted ? '音效:关' : '音效:开';
      this.dom.btnMute.classList.toggle('active', muted);
    });

    // One-tap Landscape toggle (native orientation lock + CSS 90° soft-landscape fallback for WeChat/iOS)
    this.dom.btnRotateLandscape?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.toggleForceLandscape();
    });

    // Fullscreen toggle
    this.dom.btnFullscreen?.addEventListener('click', () => {
      this.audio.unlock();
      if (!document.fullscreenElement) {
        document.documentElement.requestFullscreen?.().catch(() => {});
      } else {
        document.exitFullscreen?.().catch(() => {});
      }
    });

    const handleViewportResize = () => {
      if (isForceLandscapeActive() && window.innerWidth > window.innerHeight) {
        document.body.classList.remove('force-landscape');
        this._syncRotateButton();
        this.showToast('已切换为设备自然横屏', '', 1600);
      }
      this.input.reloadLayoutForOrientation();
      this.renderer.arenaKey = '';
      requestAnimationFrame(() => this.renderer.resize());
    };
    window.addEventListener('resize', handleViewportResize, { passive: true });
    window.addEventListener('orientationchange', handleViewportResize, { passive: true });
    document.addEventListener('fullscreenchange', () => {
      if (!document.fullscreenElement && this._nativeLandscapeLocked) {
        this._nativeLandscapeLocked = false;
        this._landscapeEnteredFullscreen = false;
        try {
          screen.orientation?.unlock?.();
        } catch (_) {}
        this._syncRotateButton();
      }
    });

    // Local presets
    for (const btn of this.dom.presetBtns) {
      btn.addEventListener('click', () => {
        this.audio.unlock();
        this.audio.playUiClick();
        if (this.netConnected) this.disconnectOnline();
        this._clearPendingDuel();
        this.activeDuelBotName = null;
        this.switchTab('local');
        this.startLocalPreset(btn.dataset.preset);
        this.closeMenu();
      });
    }

    this.dom.btnLocalRestart?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.restartActiveMatch();
    });

    this.dom.btnLocalModalRestart?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.switchTab('local');
      this.restartActiveMatch();
      this.closeMenu();
    });

    const handleBrawlClick = () => {
      this.audio.unlock();
      this.audio.playUiClick();
      if (this.activeTab === 'online' && this.netConnected && this.netIsHost) {
        this._sendOnlineRuleToggle({ brawl_mode: !this.netConfig.brawl_mode });
        this.showToast(this.netConfig.brawl_mode ? '联机房已开启护盾乱斗' : '联机房已切回经典模式', '', 1600);
      } else {
        this.toggleLocalBrawl();
      }
    };
    this.dom.btnLocalBrawl?.addEventListener('click', handleBrawlClick);
    this.dom.btnLocalModalBrawl?.addEventListener('click', handleBrawlClick);

    this.dom.btnLocalSpawnCrate?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.spawnLocalCrate();
    });

    this.dom.btnWeaponDrawer?.addEventListener('click', () => {
      this.audio.unlock();
      const hidden = this.dom.weaponDrawer.classList.toggle('hidden');
      this.dom.btnWeaponDrawer.textContent = hidden ? '武器/装备测试 ▾' : '武器/装备测试 ▴';
    });

    this.dom.weaponDrawer?.addEventListener('click', (e) => {
      const btn = e.target.closest('button');
      if (!btn || !this.wasm.ready) return;
      this.audio.unlock();
      this.audio.playUiClick();
      if (btn.dataset.weapon !== undefined) {
        this.wasm.localSetWeapon(0, Number(btn.dataset.weapon));
        this._refreshSnapshot(0);
      } else if (btn.dataset.equip !== undefined) {
        this.wasm.localSetEquipment(0, Number(btn.dataset.equip));
        this._refreshSnapshot(0);
      }
    });

    // Online controls
    this.dom.netRole?.addEventListener('change', () => {
      if (!this.labelsManualOverride) {
        this.labelMode = this._defaultLabelModeForContext();
        this._syncOverlayButtons();
      }
      this.dom.netRole.blur();
    });

    this.dom.btnNetConnect?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this._clearPendingDuel();
      this.activeDuelBotName = null;
      if (this.netConnected) {
        this.disconnectOnline();
      } else {
        this.switchTab('online');
        this.connectOnline();
      }
    });

    this.dom.btnNetCopyInvite?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this._copyInviteLink();
    });

    this.dom.netMaxTanksSelect?.addEventListener('change', () => {
      const nextMax = clamp(Number(this.dom.netMaxTanksSelect.value) || 4, 2, 8);
      const patch = { max_tanks: nextMax };
      if (nextMax >= 4) patch.large_maze = true;
      this._sendOnlineRuleToggle(patch);
      this.dom.netMaxTanksSelect.blur();
    });

    this.dom.btnNetRuleBrawl?.addEventListener('click', () => {
      this.audio.playUiClick();
      this._sendOnlineRuleToggle({ brawl_mode: !this.netConfig.brawl_mode });
    });

    this.dom.btnNetRuleLargeMaze?.addEventListener('click', () => {
      this.audio.playUiClick();
      this._sendOnlineRuleToggle({ large_maze: !this.netConfig.large_maze });
    });

    this.dom.btnNetRuleTeam2v2?.addEventListener('click', () => {
      this.audio.playUiClick();
      const next2v2 = !this.netConfig.team_2v2;
      const patch = { team_2v2: next2v2 };
      if (next2v2) {
        patch.large_maze = true;
        patch.max_tanks = Math.max(4, Number(this.netConfig.max_tanks) || 4);
      }
      this._sendOnlineRuleToggle(patch);
    });

    this.dom.btnNetReady?.addEventListener('click', () => {
      this.audio.playUiClick();
      this.netReady = !this.netReady;
      this._sendWsBytes(this.wasm.netEncodeSetReady(this.netReady));
      this._updateOnlineButtons();
    });

    this.dom.btnNetAddBot?.addEventListener('click', () => {
      this.audio.playUiClick();
      const kind = Number(this.dom.netBotSelect?.value) || 0;
      this._sendWsBytes(this.wasm.netEncodeHostAddBot(kind));
    });

    this.dom.btnNetAddLaika?.addEventListener('click', () => {
      this.audio.playUiClick();
      this._sendWsBytes(this.wasm.netEncodeHostAddLaika());
    });

    for (const btn of this.dom.netQuickBotBtns || []) {
      btn.addEventListener('click', () => {
        this.audio.playUiClick();
        const kind = Number(btn.dataset.quickBot) || 0;
        this._sendWsBytes(this.wasm.netEncodeHostAddBot(kind));
      });
    }

    this.dom.btnNetRemoveLaika?.addEventListener('click', () => {
      this.audio.playUiClick();
      this._sendWsBytes(this.wasm.netEncodeHostRemoveLaika());
    });

    this.dom.btnNetStart?.addEventListener('click', () => {
      this.audio.playUiClick();
      this._sendWsBytes(this.wasm.netEncodeHostStart(false, 0n));
      this.closeMenu();
    });

    this.dom.btnNetRestart?.addEventListener('click', () => {
      this.audio.playUiClick();
      this._sendWsBytes(this.wasm.netEncodeHostRestart());
      this.closeMenu();
    });

    this.dom.btnNetResync?.addEventListener('click', () => {
      this.audio.playUiClick();
      this._sendWsBytes(this.wasm.netEncodeRequestSnapshot());
    });

    // Replay controls
    this.dom.btnReplayOpenMenu?.addEventListener('click', () => {
      this.audio.playUiClick();
      this.openMenu('replay');
    });

    this.dom.btnReplayWatchNow?.addEventListener('click', () => {
      this.audio.playUiClick();
      this.switchTab('replay');
      this.closeMenu();
    });

    this.dom.btnRefreshReplays?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.fetchCuratedReplays(true);
    });

    this.dom.replayFileInput?.addEventListener('change', (e) => {
      const file = e.target.files?.[0];
      if (file) {
        this.switchTab('replay');
        this.loadReplayFile(file);
        this.closeMenu();
      }
      e.target.value = '';
    });

    this.dom.btnReplayPlay?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.toggleReplayPlayback();
    });

    this.dom.btnReplayStepBack?.addEventListener('click', () => {
      if (!this.replayInfo?.loaded || this.replayInfo.takeover) return;
      this.replayPlaying = false;
      const target = Math.max(0, (this.replayInfo.current_tick || 0) - 1);
      this.wasm.replaySeek(target);
      this.vfx.reset();
      this.spectator.clearAll();
      this._syncReplayState();
    });

    this.dom.btnReplayStepFwd?.addEventListener('click', () => {
      if (!this.replayInfo?.loaded || this.replayInfo.takeover) return;
      this.replayPlaying = false;
      this.wasm.replayStep(0);
      this._syncReplayState();
    });

    this.dom.replaySpeed?.addEventListener('change', () => {
      this.replaySpeed = Number(this.dom.replaySpeed.value) || 1.0;
      this.dom.replaySpeed.blur();
    });

    this.dom.takeoverSlot.addEventListener('change', () => {
      this.dom.takeoverSlot.blur();
    });

    this.dom.replayScrubber.addEventListener('input', () => {
      if (!this.replayInfo?.loaded || this.replayInfo.takeover) return;
      this.replayPlaying = false;
      const target = Number(this.dom.replayScrubber.value) || 0;
      this.wasm.replaySeek(target);
      this.vfx.reset();
      this.spectator.clearAll();
      this.audio.resetSequence();
      this._syncReplayState();
    });

    this.dom.replayScrubber.addEventListener('change', () => {
      this.dom.replayScrubber.blur();
    });

    this.dom.btnTakeover.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.triggerTakeover();
    });

    this.dom.btnCancelTakeover.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.cancelTakeover();
    });

    // Drag & Drop .ttrep files onto stage
    const stage = this.dom.stageWrap;
    let dragDepth = 0;
    stage.addEventListener('dragenter', (e) => {
      e.preventDefault();
      dragDepth++;
      this.dom.dropHint.classList.remove('hidden');
    });
    stage.addEventListener('dragover', (e) => e.preventDefault());
    stage.addEventListener('dragleave', () => {
      dragDepth = Math.max(0, dragDepth - 1);
      if (dragDepth === 0) this.dom.dropHint.classList.add('hidden');
    });
    stage.addEventListener('drop', (e) => {
      e.preventDefault();
      dragDepth = 0;
      this.dom.dropHint.classList.add('hidden');
      const file = e.dataTransfer?.files?.[0];
      if (file) {
        this.switchTab('replay');
        this.loadReplayFile(file);
      }
    });

    // Global hotkeys (R, F4, U, L, X, G, Backspace, Space in replay)
    document.addEventListener('click', (e) => {
      const btn = e.target && e.target.closest ? e.target.closest('button') : null;
      if (btn) btn.blur();
    });
    window.addEventListener('keydown', (e) => {
      if (e.code === 'Escape') {
        if (this.input.editMode) {
          this.input.setEditMode(false);
          e.preventDefault();
          return;
        }
        if (this.menuOpen) {
          this.closeMenu();
          e.preventDefault();
          return;
        }
      }
      if (this.input._isTypingTarget(e.target)) return;
      if (e.code === 'F4') {
        e.preventDefault();
        this.cyclePacingMode();
      } else if (e.code === 'KeyU') {
        const muted = this.audio.toggleMute();
        this.dom.btnMute.textContent = muted ? '音效:关' : '音效:开';
        this.dom.btnMute.classList.toggle('active', muted);
      } else if (e.code === 'KeyL') {
        e.preventDefault();
        this.toggleLabels();
      } else if (e.code === 'KeyX') {
        e.preventDefault();
        this.toggleTrails();
      } else if (e.code === 'KeyR' && this.wasm.ready) {
        if (!e.repeat && (this.activeTab === 'local' || (this.activeTab === 'online' && this.netConnected && this.netIsHost))) {
          this.restartActiveMatch();
        }
      } else if (e.code === 'KeyB') {
        if (!e.repeat) {
          e.preventDefault();
          this.audio.unlock();
          this.audio.playUiClick();
          if (this.activeTab === 'online' && this.netConnected && this.netIsHost) {
            this._sendOnlineRuleToggle({ brawl_mode: !this.netConfig.brawl_mode });
          } else if (this.activeTab === 'local') {
            this.toggleLocalBrawl();
          }
        }
      } else if (e.code === 'KeyC' && this.activeTab === 'local' && this.wasm.ready) {
        if (!e.repeat) {
          e.preventDefault();
          this.audio.unlock();
          this.audio.playUiClick();
          this.spawnLocalCrate();
        }
      } else if (e.code === 'KeyG' && this.activeTab === 'replay' && this.replayInfo?.loaded && !this.replayInfo.takeover) {
        e.preventDefault();
        this.triggerTakeover();
      } else if (e.code === 'Backspace' && this.activeTab === 'replay' && this.replayInfo?.takeover) {
        e.preventDefault();
        this.cancelTakeover();
      } else if (e.code === 'Space' && this.activeTab === 'replay' && this.replayInfo?.loaded && !this.replayInfo.takeover) {
        e.preventDefault();
        this.toggleReplayPlayback();
      }
    });
  }

  toggleReplayPlayback() {
    if (!this.replayInfo?.loaded || this.replayInfo.takeover) return;
    if (!this.replayPlaying) {
      const total = Number(this.replayInfo.total_ticks) || 0;
      const cur = Number(this.replayInfo.current_tick) || 0;
      if (total > 0 && cur >= total) {
        this.wasm.replaySeek(0);
        this.vfx.reset();
        this.spectator.clearAll();
        this.audio.resetSequence();
        this.logicAccumMs = 0;
        this.replayPlaying = true;
        this._syncReplayState();
        return;
      }
    }
    this.replayPlaying = !this.replayPlaying;
    this._updateReplayUi();
  }

  _isOnlineSpectator() {
    if (this.activeTab !== 'online') return false;
    return Number(this.dom.netRole.value) === 3 || (this.netJoined && this.netYourSlot === null);
  }

  _defaultLabelModeForContext() {
    if (this.activeTab === 'replay') return 'translucent';
    if (this.activeTab === 'online') return 'translucent';
    if (this.activeTab === 'local') {
      if (
        this.localBrawlMode ||
        this.localPreset === '1p_2laika' ||
        this.localPreset === '3laika' ||
        this.localPreset === '4p_large' ||
        this.localPreset === 'team_2v2'
      ) {
        return 'translucent';
      }
    }
    return 'hidden';
  }

  _syncOverlayButtons() {
    if (this.dom.btnToggleLabels) {
      const labelName = LABEL_MODE_NAMES[this.labelMode] || '透标';
      this.dom.btnToggleLabels.textContent = `名牌:${labelName}`;
      this.dom.btnToggleLabels.classList.toggle('active', this.labelMode !== 'hidden');
    }
    if (this.dom.btnToggleTrails) {
      this.dom.btnToggleTrails.textContent = this.showTrails ? '轨迹: 开' : '轨迹: 关';
      this.dom.btnToggleTrails.classList.toggle('active', this.showTrails);
    }
  }

  _syncRotateButton() {
    const btn = this.dom.btnRotateLandscape;
    if (!btn) return;
    const active = isForceLandscapeActive() || this._nativeLandscapeLocked;
    btn.classList.toggle('active', active);
    btn.setAttribute('aria-pressed', String(active));
    btn.textContent = active ? '竖屏' : '横屏';
    btn.title = active
      ? '退出横屏，恢复竖屏视图'
      : '一键切换横屏（适配微信/内置浏览器）';
  }

  _activateSoftLandscape() {
    document.body.classList.add('force-landscape');
    const coarse = Boolean(window.matchMedia && window.matchMedia('(pointer: coarse)').matches);
    if (!this.input.touchEnabled && (coarse || window.innerWidth <= 700)) {
      this.input.setTouchVisible(true);
    }
    this.input._clearTouchActiveInputs();
    this.input.reloadLayoutForOrientation();
    this.renderer.arenaKey = '';
    this.renderer.resize();
    requestAnimationFrame(() => {
      this.renderer.arenaKey = '';
      this.renderer.resize();
    });
    this._syncRotateButton();
    this.showToast('已切换横屏模式（适配微信/内置浏览器，再点切回）', 'ok', 2400);
  }

  async toggleForceLandscape() {
    if (this._rotatingLandscape) return;

    // 1. Turning OFF soft-landscape or native landscape lock
    if (isForceLandscapeActive() || this._nativeLandscapeLocked) {
      document.body.classList.remove('force-landscape');
      this._nativeLandscapeLocked = false;
      try {
        screen.orientation?.unlock?.();
      } catch (_) {}
      if (this._landscapeEnteredFullscreen && document.fullscreenElement) {
        this._landscapeEnteredFullscreen = false;
        try {
          await document.exitFullscreen?.();
        } catch (_) {}
      } else {
        this._landscapeEnteredFullscreen = false;
      }
      this.input._clearTouchActiveInputs();
      this.input.reloadLayoutForOrientation();
      this.renderer.arenaKey = '';
      this.renderer.resize();
      requestAnimationFrame(() => {
        this.renderer.arenaKey = '';
        this.renderer.resize();
      });
      this._syncRotateButton();
      this.showToast('已恢复竖屏模式', '', 1600);
      return;
    }

    // 2. Already physically landscape (desktop / rotated tablet)
    if (window.innerWidth > window.innerHeight) {
      this.showToast('当前已是横屏视图', '', 1600);
      return;
    }

    // 3. Portrait screen: WeChat/in-app/iOS/no-fullscreen browsers go straight to instant CSS 90° soft-landscape
    const ua = navigator.userAgent || '';
    const isRestrictedBrowser = /MicroMessenger|QQ\/|Weibo|Alipay|DingTalk|iPhone|iPad|iPod|Electron/i.test(ua);
    const hasOrientationLock = Boolean(screen.orientation && typeof screen.orientation.lock === 'function');
    const canFullscreen = Boolean(
      document.fullscreenEnabled !== false && document.documentElement.requestFullscreen
    );
    const isAndroidMobile = /Android/i.test(ua);

    if (isRestrictedBrowser || !hasOrientationLock || !canFullscreen || !isAndroidMobile) {
      this._activateSoftLandscape();
      return;
    }

    // 4. On Android Chrome/Edge: try native fullscreen + screen.orientation.lock('landscape') with strict 280ms timeout
    const raceTimeout = (promise, ms = 280) =>
      Promise.race([
        Promise.resolve(promise),
        new Promise((_, reject) => window.setTimeout(() => reject(new Error('timeout')), ms)),
      ]);

    this._rotatingLandscape = true;
    let nativeRotated = false;
    try {
      if (!document.fullscreenElement) {
        await raceTimeout(document.documentElement.requestFullscreen(), 280);
        if (document.fullscreenElement) {
          this._landscapeEnteredFullscreen = true;
        }
      }
      await raceTimeout(screen.orientation.lock('landscape'), 280);
      await new Promise((resolve) => window.setTimeout(resolve, 120));
      if (window.innerWidth > window.innerHeight) {
        nativeRotated = true;
        this._nativeLandscapeLocked = true;
        this.input.reloadLayoutForOrientation();
        this.renderer.arenaKey = '';
        this.renderer.resize();
        this._syncRotateButton();
        this.showToast('已锁定系统横屏（再点可切回）', 'ok', 2000);
      }
    } catch (_) {
      nativeRotated = false;
    } finally {
      this._rotatingLandscape = false;
    }

    if (!nativeRotated) {
      if (this._landscapeEnteredFullscreen && document.fullscreenElement) {
        this._landscapeEnteredFullscreen = false;
        try {
          await raceTimeout(document.exitFullscreen?.(), 200);
        } catch (_) {}
      }
      this._activateSoftLandscape();
    }
  }

  toggleLabels() {
    this.labelsManualOverride = true;
    const idx = LABEL_MODE_ORDER.indexOf(this.labelMode);
    this.labelMode = LABEL_MODE_ORDER[(idx + 1) % LABEL_MODE_ORDER.length];
    this._syncOverlayButtons();
  }

  toggleTrails() {
    this.showTrails = !this.showTrails;
    this._syncOverlayButtons();
  }

  cyclePacingMode() {
    const idx = PACING_ORDER.indexOf(this.pacingMode);
    this.pacingMode = PACING_ORDER[(idx + 1) % PACING_ORDER.length];
    this.dom.pacingSelect.value = this.pacingMode;
    this.lastRenderPerfMs = 0;
  }

  switchTab(tab) {
    if (this.activeTab === tab) {
      this._syncReplayDockVisibility();
      return;
    }
    this.activeTab = tab;
    this.dom.rttWrap?.classList.toggle('hidden', tab !== 'online' || this.netRttMs === null);
    this.dom.takeoverBanner?.classList.toggle('hidden', !(tab === 'replay' && this.replayInfo?.takeover));
    this._syncReplayDockVisibility();
    this._syncBrawlButton();

    this.logicAccumMs = 0;
    this.vfx.reset();
    this.spectator.clearAll();
    this.audio.resetSequence();
    this.lastScoreKey = '';

    this.labelsManualOverride = false;
    this.labelMode = this._defaultLabelModeForContext();
    this._syncOverlayButtons();

    if (this.wasm.ready) {
      const modeId = tab === 'local' ? 0 : tab === 'online' ? 1 : 2;
      this._refreshSnapshot(modeId);
    }
  }

  // ---- Tab 1: Local 4399 Play ----
  _syncBrawlButton() {
    const on =
      this.activeTab === 'online'
        ? Boolean(this.netConfig?.brawl_mode)
        : Boolean(this.localBrawlMode);
    if (this.dom.btnLocalBrawl) {
      this.dom.btnLocalBrawl.classList.toggle('brawl-active', on);
      this.dom.btnLocalBrawl.setAttribute('aria-pressed', String(on));
      this.dom.btnLocalBrawl.textContent = on ? '乱斗:开' : '乱斗';
      this.dom.btnLocalBrawl.title = on
        ? '护盾道具乱斗已开启：全员护盾可抵挡2次任意致命伤害 + 随机道具 (B 关闭)'
        : '开局全员护盾 + 随机原版4399道具 + 定时刷箱 (B)';
    }
    if (this.dom.btnLocalModalBrawl) {
      const localOn = Boolean(this.localBrawlMode);
      this.dom.btnLocalModalBrawl.classList.toggle('brawl-active', localOn);
      this.dom.btnLocalModalBrawl.classList.toggle('active', localOn);
      this.dom.btnLocalModalBrawl.setAttribute('aria-pressed', String(localOn));
      this.dom.btnLocalModalBrawl.textContent = localOn ? '护盾道具乱斗 · 全伤2次 (B)' : '护盾道具乱斗 (B)';
    }
  }

  toggleLocalBrawl() {
    this.localBrawlMode = !this.localBrawlMode;
    this._syncBrawlButton();
    if (!this.labelsManualOverride) {
      this.labelMode = this._defaultLabelModeForContext();
      this._syncOverlayButtons();
    }
    if (this.wasm.ready) {
      this.wasm.localSetBrawl(this.localBrawlMode ? 1 : 0);
      this.lastScoreKey = '';
      this._refreshSnapshot(0);
    }
  }

  spawnLocalCrate() {
    if (!this.wasm.ready) return;
    if (this.wasm.localSpawnCrate()) {
      this._refreshSnapshot(0);
    }
  }

  startLocalPreset(preset, opts = {}) {
    this.localPreset = preset;
    for (const btn of this.dom.presetBtns) {
      btn.classList.toggle('selected-preset', btn.dataset.preset === preset);
    }
    this._syncBrawlButton();
    if (!this.labelsManualOverride) {
      this.labelMode = this._defaultLabelModeForContext();
      this._syncOverlayButtons();
    }
    if (!this.wasm.ready) return;

    let tankCount = 2;
    let aiMask = 0b10;
    let largeMaze = 0;
    let team2v2 = 0;
    if (preset === '2p_local') {
      tankCount = 2;
      aiMask = 0;
    } else if (preset === '1p_2laika') {
      tankCount = 3;
      aiMask = 0b110;
    } else if (preset === '3laika') {
      tankCount = 3;
      aiMask = 0b111;
    } else if (preset === '4p_large') {
      tankCount = 4;
      aiMask = 0b1110;
      largeMaze = 1;
      team2v2 = 0;
    } else if (preset === 'team_2v2') {
      tankCount = 4;
      aiMask = 0b1110;
      largeMaze = 1;
      team2v2 = 1;
    }

    this.wasm.localNewConfigured(randomSeedBigInt(), tankCount, aiMask, largeMaze, team2v2);
    this.logicAccumMs = 0;
    this.vfx.reset();
    this.spectator.clearAll();
    this.audio.resetSequence();
    this.lastScoreKey = '';
    this._refreshSnapshot(0);
  }

  // ---- Tab 2: Online Multiplayer ----
  _tokenStorageKey(wsUrl, roomId) {
    return `tt4399_reconnect_${wsUrl}_${roomId}`;
  }

  connectOnline() {
    if (!this.wasm.ready) {
      this._setNetStatus('WASM 未加载', 'warn');
      return;
    }
    const wsUrl = this.dom.netWsUrl.value.trim();
    const roomId = this.dom.netRoomId.value.trim() || 'room4399';
    const nickname = this.dom.netNickname.value.trim() || 'WebP1';
    const role = Number(this.dom.netRole.value) || 0;

    if (!wsUrl) {
      this._setNetStatus('请输入服务器地址', 'warn');
      return;
    }

    this.disconnectOnline();
    this.wasm.netReset();
    this.netDesyncCount = 0;
    this.netReady = false;
    this.netJoined = false;
    this.netYourSlot = null;
    this.netIsHost = false;
    this.netRttMs = null;
    this.netLastInputByte = -1;
    this.netLastSnapTick = -1;
    this.vfx.reset();
    this.spectator.clearAll();
    this.audio.resetSequence();

    this._setNetStatus('连接中...', '');
    this.dom.btnNetConnect.textContent = '断开连接';

    try {
      const ws = new WebSocket(wsUrl);
      ws.binaryType = 'arraybuffer';
      this.ws = ws;

      ws.onopen = () => {
        if (this.ws !== ws) return;
        this.netConnected = true;
        this._setNetStatus('已连接，加入房间...', 'ok');

        const savedTok = sessionStorage.getItem(this._tokenStorageKey(wsUrl, roomId));
        const hasTok = Boolean(savedTok && savedTok !== '0');
        const joinFrame = this.wasm.netEncodeJoin(
          roomId,
          nickname,
          role,
          hasTok,
          hasTok ? toU64BigInt(savedTok) : 0n
        );
        this._sendWsBytes(joinFrame);

        // Start periodic RTT ping
        this.netPingTimer = window.setInterval(() => {
          if (this.ws && this.ws.readyState === WebSocket.OPEN) {
            this._sendWsBytes(this.wasm.netEncodePing(BigInt(Date.now())));
          }
        }, 2000);
      };

      ws.onmessage = (ev) => {
        if (this.ws !== ws) return;
        if (ev.data instanceof ArrayBuffer) {
          this._handleServerBinary(new Uint8Array(ev.data), wsUrl, roomId);
        } else if (ev.data instanceof Blob) {
          ev.data.arrayBuffer().then((buf) => {
            if (this.ws === ws) this._handleServerBinary(new Uint8Array(buf), wsUrl, roomId);
          });
        }
      };

      ws.onerror = () => {
        if (this.ws !== ws) return;
        this._setNetStatus('连接出错 (检查服务器是否已启动)', 'warn');
        if (this.pendingDuel) {
          this.showToast(`无法连接服务器召唤 ${this.pendingDuel.name}，请确认 tank_server 已运行`, 'warn', 3500);
          this._clearPendingDuel();
        }
      };

      ws.onclose = () => {
        if (this.ws !== ws) return;
        if (this.pendingDuel) {
          this.showToast(`与服务器断开连接 (${this.pendingDuel.name})`, 'warn', 3000);
          this._clearPendingDuel();
        }
        this._cleanupSocketState('已断开');
      };
    } catch (err) {
      this._cleanupSocketState('无法创建连接');
      console.error('[Online] WebSocket error:', err);
    }
  }

  disconnectOnline() {
    if (this.ws) {
      const old = this.ws;
      this.ws = null;
      try {
        old.close();
      } catch (_) {}
    }
    this._cleanupSocketState('未连接');
  }

  _cleanupSocketState(label) {
    if (this.netPingTimer !== null) {
      clearInterval(this.netPingTimer);
      this.netPingTimer = null;
    }
    this.ws = null;
    this.netConnected = false;
    this.netJoined = false;
    this.netRttMs = null;
    this.dom.btnNetConnect.textContent = '连接房间';
    this.dom.netLobbyBar.classList.add('hidden');
    this.dom.netSyncBadge.classList.add('hidden');
    this.dom.btnNetResync.classList.add('hidden');
    this.dom.rttWrap.classList.add('hidden');
    this._setNetStatus(label, '');
  }

  _copyInviteLink() {
    const roomId = this.dom.netRoomId.value.trim() || 'room4399';
    const base = location.origin && location.origin !== 'null' ? `${location.origin}${location.pathname}` : location.href.split('?')[0];
    const inviteUrl = `${base}?tab=online&room=${encodeURIComponent(roomId)}`;

    const showCopied = () => {
      const btn = this.dom.btnNetCopyInvite;
      if (!btn) return;
      btn.textContent = '已复制!';
      btn.classList.add('copied');
      if (this.netInviteToastTimer) clearTimeout(this.netInviteToastTimer);
      this.netInviteToastTimer = window.setTimeout(() => {
        btn.textContent = '复制邀请链接';
        btn.classList.remove('copied');
        this.netInviteToastTimer = null;
      }, 1800);
    };

    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(inviteUrl).then(showCopied).catch(() => {
        this._fallbackCopyText(inviteUrl);
        showCopied();
      });
    } else {
      this._fallbackCopyText(inviteUrl);
      showCopied();
    }
  }

  _fallbackCopyText(text) {
    try {
      const ta = document.createElement('textarea');
      ta.value = text;
      ta.setAttribute('readonly', '');
      ta.style.position = 'fixed';
      ta.style.opacity = '0';
      document.body.appendChild(ta);
      ta.select();
      document.execCommand('copy');
      document.body.removeChild(ta);
    } catch (_) {}
  }

  _sendOnlineRuleToggle(patch) {
    if (!this.netConnected || !this.netIsHost || !this.wasm.ready) return;
    const next = { ...this.netConfig, ...patch };
    this.netConfig = next;
    this._syncOnlineRuleUi();
    const frame = this.wasm.netEncodeHostConfig(
      Number(next.max_tanks) || 4,
      Number(next.max_bullets) || 5,
      next.brawl_mode ? 1 : 0,
      next.large_maze ? 1 : 0,
      next.team_2v2 ? 1 : 0
    );
    this._sendWsBytes(frame);
  }

  _syncOnlineRuleUi() {
    const cfg = this.netConfig || {};
    const brawl = Boolean(cfg.brawl_mode);
    const large = Boolean(cfg.large_maze);
    const t2v2 = Boolean(cfg.team_2v2);

    if (this.dom.btnNetRuleBrawl) {
      this.dom.btnNetRuleBrawl.classList.toggle('active', brawl);
      this.dom.btnNetRuleBrawl.setAttribute('aria-pressed', String(brawl));
    }
    if (this.dom.btnNetRuleLargeMaze) {
      this.dom.btnNetRuleLargeMaze.classList.toggle('active', large);
      this.dom.btnNetRuleLargeMaze.classList.toggle('rule-dark', large);
      this.dom.btnNetRuleLargeMaze.setAttribute('aria-pressed', String(large));
    }
    if (this.dom.btnNetRuleTeam2v2) {
      this.dom.btnNetRuleTeam2v2.classList.toggle('active', t2v2);
      this.dom.btnNetRuleTeam2v2.classList.toggle('rule-blue', t2v2);
      this.dom.btnNetRuleTeam2v2.setAttribute('aria-pressed', String(t2v2));
    }
    if (this.dom.netMaxTanksSelect) {
      this.dom.netMaxTanksSelect.value = String(clamp(Number(cfg.max_tanks) || 4, 2, 8));
    }
    if (this.dom.netRuleBadge) {
      const parts = [`${Number(cfg.max_tanks) || 4}人上限`];
      if (brawl) parts.push('护盾乱斗');
      if (large) parts.push('10×7大迷宫');
      if (t2v2) parts.push('2v2');
      this.dom.netRuleBadge.textContent = `模式: ${parts.join(' · ')}`;
    }
    this._syncBrawlButton();
  }

  _sendWsBytes(bytes) {
    if (!this.ws || this.ws.readyState !== WebSocket.OPEN || !bytes || bytes.length === 0) return;
    this.ws.send(bytes);
  }

  _handleServerBinary(bytes, wsUrl, roomId) {
    const evt = this.wasm.netOnServerMsg(bytes);
    if (!evt) return;

    if (evt.reconnect_token !== undefined && evt.reconnect_token !== null && String(evt.reconnect_token) !== '0') {
      sessionStorage.setItem(this._tokenStorageKey(wsUrl, roomId), String(evt.reconnect_token));
    }
    if (evt.your_slot !== undefined && evt.your_slot !== null) {
      this.netYourSlot = evt.your_slot;
    }
    if (typeof evt.is_host === 'boolean') {
      this.netIsHost = evt.is_host;
    }

    const type = String(evt.type || '').toLowerCase();
    if (type.includes('welcome') || type.includes('join')) {
      this.netJoined = true;
      this._setNetStatus(`已加入 ${evt.room_id || roomId}`, 'ok');
      this.dom.netLobbyBar.classList.remove('hidden');
      this.dom.netSyncBadge.classList.remove('hidden');
      this.dom.btnNetResync.classList.remove('hidden');
      if (!this.labelsManualOverride) {
        this.labelMode = this._defaultLabelModeForContext();
        this._syncOverlayButtons();
      }
      // Automated 1v1 / Custom Multi-Bot Match bootstrap: configure room + summon all chosen Bots + auto-start!
      if (this.pendingDuel && this.pendingDuel.stage === 'connecting' && this.netIsHost) {
        const duel = this.pendingDuel;
        duel.stage = 'adding_bot';
        const botKinds = Array.isArray(duel.botKinds) && duel.botKinds.length > 0 ? duel.botKinds : [duel.kind ?? 0];
        const maxTanks = Math.max(2, Number(duel.maxTanks) || 1 + botKinds.length);
        this._sendWsBytes(
          this.wasm.netEncodeHostConfig(
            maxTanks,
            5,
            duel.brawl ? 1 : 0,
            duel.largeMaze ? 1 : 0,
            duel.team2v2 ? 1 : 0
          )
        );
        for (const kind of botKinds) {
          this._sendWsBytes(this.wasm.netEncodeHostAddBot(kind));
        }
        duel.startTimer = window.setTimeout(() => {
          if (this.pendingDuel === duel && duel.stage === 'adding_bot') {
            duel.stage = 'starting';
            this._sendWsBytes(this.wasm.netEncodeHostStart(false, 0n));
          }
        }, 420);
      }
    } else if (type === 'pong' && evt.client_time_ms) {
      const rtt = Math.max(0, Date.now() - Number(evt.client_time_ms));
      this.netRttMs = rtt;
      this.dom.rttReadout.textContent = `${rtt}ms`;
      if (this.activeTab === 'online') this.dom.rttWrap.classList.remove('hidden');
    } else if (type === 'error') {
      this._setNetStatus(`错误: ${evt.message || evt.code || 'unknown'}`, 'warn');
      if (this.pendingDuel) {
        this.showToast(`召唤 ${this.pendingDuel.name} 失败: ${evt.message || evt.code || 'error'}`, 'warn', 3200);
        this._clearPendingDuel();
      }
    }

    if (evt.desync) {
      this.netDesyncCount += 1;
      this.dom.netSyncBadge.textContent = `${this.netDesyncCount} 不同步`;
      this.dom.netSyncBadge.className = 'status-badge warn';
      // Automatically request authoritative snapshot on desync
      this._sendWsBytes(this.wasm.netEncodeRequestSnapshot());
    } else if (this.netJoined && this.netDesyncCount === 0) {
      this.dom.netSyncBadge.textContent = '0 不同步';
      this.dom.netSyncBadge.className = 'status-badge ok';
    }

    // Update lobby UI whenever lobby or seat state arrives
    const lobby = this.wasm.netLobbyJson();
    if (lobby) this._renderLobby(lobby);

    // Refresh online battle snapshot
    if (this.activeTab === 'online') {
      const snap = this.wasm.renderSnapshotJson(1);
      if (snap && snap.valid) {
        if (this.pendingDuel) {
          const name = this.pendingDuel.name;
          const isMulti = (this.pendingDuel.botKinds?.length || 1) > 1;
          this._clearPendingDuel();
          this.showToast(isMulti ? `多人对战开始：${name}` : `1v1 对决开始：vs ${name}`, 'ok', 1800);
        }
        if (snap.tick !== this.netLastSnapTick) {
          this.netLastSnapTick = snap.tick;
          this.netLastTickPerfMs = performance.now();
          this.tickTimestamps.push(this.netLastTickPerfMs);
        }
        this.latestSnap = snap;
        this.audio.playSnapshotSounds(snap);
      }
    }
  }

  _renderLobby(lobby) {
    if (typeof lobby.is_host === 'boolean') this.netIsHost = lobby.is_host;
    if (lobby.your_slot !== undefined && lobby.your_slot !== null) this.netYourSlot = lobby.your_slot;
    if (lobby.config && typeof lobby.config === 'object') {
      this.netConfig = {
        max_tanks: Number(lobby.config.max_tanks) || this.netConfig.max_tanks || 4,
        max_bullets: Number(lobby.config.max_bullets) || this.netConfig.max_bullets || 5,
        brawl_mode: Boolean(lobby.config.brawl_mode),
        large_maze: Boolean(lobby.config.large_maze),
        team_2v2: Boolean(lobby.config.team_2v2),
      };
    }

    const isTeam2v2 = Boolean(this.netConfig.team_2v2);
    const allSeats = Array.isArray(lobby.seats) ? lobby.seats : [];
    const seats = allSeats.filter((s) => s.occupied !== false);
    const aiMask = seats.reduce(
      (acc, s) =>
        s.is_ai || String(s.role || '').toLowerCase().includes('laika') ? acc | (1 << (s.slot ?? 0)) : acc,
      0
    );

    const frag = document.createDocumentFragment();
    for (const seat of seats) {
      const slot = seat.slot ?? seat.id ?? 0;
      const chip = document.createElement('div');
      chip.className = 'seat-chip' + (slot === this.netYourSlot ? ' me' : '');
      const dot = document.createElement('span');
      dot.className = 'seat-dot';
      dot.style.background = getTeamColors(slot, aiMask, isTeam2v2).badge;

      const label = document.createElement('span');
      const tags = [];
      if (isTeam2v2) tags.push(slot < 2 ? '红队' : '蓝队');
      if (seat.is_host || (lobby.is_host && slot === this.netYourSlot)) tags.push('房主');
      if (seat.is_ai || String(seat.role || '').toLowerCase().includes('laika')) tags.push('AI');
      if (seat.ready) tags.push('已准备');
      if (seat.connected === false) tags.push('断线');
      const name = seat.name || `P${slot + 1}`;
      label.textContent = tags.length ? `${name} (${tags.join('/')})` : name;

      chip.appendChild(dot);
      chip.appendChild(label);
      frag.appendChild(chip);

      if (slot === this.netYourSlot && typeof seat.ready === 'boolean') {
        this.netReady = seat.ready;
      }
    }
    this.dom.netSeatList.replaceChildren(frag);
    this._syncOnlineRuleUi();
    this._updateOnlineButtons();

    // If a 1v1 or Custom Multi-Bot match just seated all opponents, start immediately!
    const expectedSeats = this.pendingDuel
      ? 1 + (Array.isArray(this.pendingDuel.botKinds) ? this.pendingDuel.botKinds.length : 1)
      : 2;
    if (this.pendingDuel && this.pendingDuel.stage === 'adding_bot' && seats.length >= expectedSeats && this.netIsHost) {
      const duel = this.pendingDuel;
      if (duel.startTimer) {
        clearTimeout(duel.startTimer);
        duel.startTimer = null;
      }
      duel.stage = 'starting';
      this._sendWsBytes(this.wasm.netEncodeHostStart(false, 0n));
    }
  }

  _updateOnlineButtons() {
    this.dom.btnNetReady.textContent = this.netReady ? '取消准备' : '准备';
    this.dom.btnNetReady.classList.toggle('primary', !this.netReady);
    const hostEls = [
      this.dom.netHostRules,
      this.dom.netBotSelect,
      this.dom.btnNetAddBot,
      this.dom.btnNetAddLaika,
      ...(this.dom.netQuickBotBtns || []),
      this.dom.btnNetRemoveLaika,
      this.dom.btnNetStart,
      this.dom.btnNetRestart,
    ];
    for (const el of hostEls) {
      if (el) el.classList.toggle('hidden', !this.netIsHost);
    }
  }

  _setNetStatus(text, style) {
    this.dom.netStatusBadge.textContent = text;
    this.dom.netStatusBadge.className = 'status-badge' + (style ? ` ${style}` : '');
  }

  // ---- Tab 3: Replay Workshop, Curated Gallery & Endgame Takeover ----
  async fetchCuratedReplays(isManualRefresh = false) {
    if (!this.dom.curatedPills) return;
    if (isManualRefresh) {
      this.dom.btnRefreshReplays.disabled = true;
      this.dom.btnRefreshReplays.textContent = '刷新中...';
    }
    try {
      const resp = await fetch('/api/replays', { cache: 'no-cache' });
      if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
      const data = await resp.json();
      const list = Array.isArray(data?.replays) ? data.replays : [];
      this.curatedReplays = list;
      this._renderCuratedPills();
    } catch (err) {
      this.curatedReplays = [];
      this.dom.curatedPills.replaceChildren();
      const empty = document.createElement('span');
      empty.className = 'curated-empty';
      empty.textContent = '暂无在线精选列表 (可拖入 .ttrep 或点击打开)';
      this.dom.curatedPills.appendChild(empty);
    } finally {
      if (isManualRefresh) {
        this.dom.btnRefreshReplays.disabled = false;
        this.dom.btnRefreshReplays.textContent = '↻ 刷新';
      }
    }
  }

  _renderCuratedPills() {
    const container = this.dom.curatedPills;
    if (!container) return;
    container.replaceChildren();

    if (!Array.isArray(this.curatedReplays) || this.curatedReplays.length === 0) {
      const empty = document.createElement('span');
      empty.className = 'curated-empty';
      empty.textContent = '暂无预置录像 (可将 .ttrep 放入 sample_replays/ 或直接拖入画布)';
      container.appendChild(empty);
      return;
    }

    const frag = document.createDocumentFragment();
    for (const item of this.curatedReplays) {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'curated-pill' + (this.activeCuratedFile === item.file ? ' active' : '');
      btn.dataset.replayFile = item.file;
      btn.setAttribute('role', 'listitem');
      const sizeKb = item.size_bytes ? `${Math.max(1, Math.round(item.size_bytes / 1024))}KB` : '';
      btn.title = [item.title, item.subtitle, sizeKb].filter(Boolean).join(' · ');

      const titleSpan = document.createElement('span');
      titleSpan.textContent = item.title || item.file;
      btn.appendChild(titleSpan);

      if (item.subtitle) {
        const subSpan = document.createElement('span');
        subSpan.className = 'curated-pill-sub';
        subSpan.textContent = truncateLabel(item.subtitle, 16);
        btn.appendChild(subSpan);
      }

      btn.addEventListener('click', () => {
        this.audio.unlock();
        this.audio.playUiClick();
        this.loadCuratedReplay(item, btn);
      });
      frag.appendChild(btn);
    }
    container.appendChild(frag);
  }

  _updateActiveCuratedPill() {
    if (!this.dom.curatedPills) return;
    const pills = this.dom.curatedPills.querySelectorAll('.curated-pill');
    for (const pill of pills) {
      pill.classList.toggle('active', Boolean(this.activeCuratedFile) && pill.dataset.replayFile === this.activeCuratedFile);
    }
  }

  async loadCuratedReplay(item, pillEl = null) {
    if (!this.wasm.ready) {
      this.dom.replayMetaText.textContent = 'WASM 核心尚未加载完成';
      return;
    }
    const seq = ++this.replayLoadSeq;
    const label = item.title || item.file;
    this.dom.replayMetaText.textContent = `正在加载精选录像: ${label}...`;
    if (pillEl) pillEl.classList.add('loading');

    try {
      const resp = await fetch(item.url, { cache: 'no-cache' });
      if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
      const buf = await resp.arrayBuffer();
      if (seq !== this.replayLoadSeq) return;
      const loaded = this._loadReplayBytes(new Uint8Array(buf), label, {
        autoPlay: true,
        curatedFile: item.file,
        subtitle: item.subtitle || '',
      });
      if (loaded) {
        this.switchTab('replay');
        this.closeMenu();
      }
    } catch (err) {
      if (seq !== this.replayLoadSeq) return;
      this.dom.replayMetaText.textContent = `加载精选录像失败 (${label}): ${err.message}`;
    } finally {
      if (pillEl) pillEl.classList.remove('loading');
    }
  }

  _loadReplayBytes(bytes, displayTitle, opts = {}) {
    if (!this.wasm.ready) return false;
    const ok = this.wasm.replayLoad(bytes);
    if (!ok) {
      this.dom.replayMetaText.textContent = `无法解析录像文件: ${displayTitle}`;
      return false;
    }
    this.activeCuratedFile = opts.curatedFile || null;
    this.activeReplayTitle = displayTitle;
    this._updateActiveCuratedPill();

    this.replayPlaying = Boolean(opts.autoPlay);
    this.logicAccumMs = 0;
    this.vfx.reset();
    this.spectator.clearAll();
    this.audio.resetSequence();
    this._syncReplayState();
    this._populateReplaySlotsAndMarkers(displayTitle, opts.subtitle || '');
    return true;
  }

  async loadReplayFile(file) {
    if (!this.wasm.ready) return;
    const seq = ++this.replayLoadSeq;
    try {
      const buf = await file.arrayBuffer();
      if (seq !== this.replayLoadSeq) return;
      this._loadReplayBytes(new Uint8Array(buf), file.name, {
        autoPlay: false,
        curatedFile: null,
      });
    } catch (err) {
      this.dom.replayMetaText.textContent = `读取失败: ${err.message}`;
    }
  }

  _populateReplaySlotsAndMarkers(displayTitle, subtitle = '') {
    const info = this.replayInfo;
    if (!info || !info.loaded) return;

    // Populate takeover slot selector
    const names = Array.isArray(info.names) ? info.names : [];
    const count = Number(info.tank_count) || names.length || 2;
    this.dom.takeoverSlot.replaceChildren();
    for (let i = 0; i < count; i++) {
      const opt = document.createElement('option');
      opt.value = String(i);
      opt.textContent = `接管 ${names[i] || `P${i + 1}`}`;
      this.dom.takeoverSlot.appendChild(opt);
    }

    // Populate kill_ticks red markers on scrubber
    this.dom.killMarkers.replaceChildren();
    const total = Math.max(1, Number(info.total_ticks) || 1);
    const kills = Array.isArray(info.kill_ticks) ? info.kill_ticks : [];
    for (const kt of kills) {
      const tick = Number(kt);
      if (!Number.isFinite(tick)) continue;
      const mark = document.createElement('span');
      mark.className = 'kill-tick';
      mark.style.left = `${clamp((tick / total) * 100, 0, 100).toFixed(2)}%`;
      mark.title = `击毁时刻: T${tick} (${formatDurationTicks(tick)})`;
      this.dom.killMarkers.appendChild(mark);
    }

    const durationStr = formatDurationTicks(info.total_ticks || 0);
    if (this.dom.replayKillBadge) {
      this.dom.replayKillBadge.textContent = `击杀点: ${kills.length} · ${durationStr}`;
      this.dom.replayKillBadge.classList.remove('hidden');
    }

    const metaParts = [displayTitle, `${count}辆坦克`];
    if (subtitle) metaParts.push(subtitle);
    this.dom.replayMetaText.textContent = metaParts.join(' · ');
    this.dom.replayMetaText.title = metaParts.join(' · ');
  }

  _syncReplayState() {
    this.replayInfo = this.wasm.replayInfoJson();
    this._refreshSnapshot(2);
    this._updateReplayUi();
  }

  _updateReplayUi() {
    const info = this.replayInfo;
    const loaded = Boolean(info && info.loaded);
    const takeover = Boolean(loaded && info.takeover);

    this.dom.btnReplayPlay.disabled = !loaded || takeover;
    this.dom.btnReplayPlay.textContent = this.replayPlaying ? '暂停' : '播放';
    this.dom.btnReplayStepBack.disabled = !loaded || takeover;
    this.dom.btnReplayStepFwd.disabled = !loaded || takeover;
    this.dom.replayScrubber.disabled = !loaded || takeover;
    this.dom.takeoverSlot.disabled = !loaded || takeover;
    this.dom.btnTakeover.disabled = !loaded || takeover;
    this.dom.btnTakeover.classList.toggle('hidden', takeover);
    this.dom.btnCancelTakeover.classList.toggle('hidden', !takeover);
    this.dom.takeoverBanner.classList.toggle('hidden', !(this.activeTab === 'replay' && takeover));
    this.dom.btnReplayWatchNow?.classList.toggle('hidden', !loaded);

    if (loaded) {
      const total = Number(info.total_ticks) || 0;
      const cur = Number(info.current_tick) || 0;
      this.dom.replayScrubber.max = String(total);
      this.dom.replayScrubber.value = String(clamp(cur, 0, total));
      this.dom.replayTickText.textContent = takeover ? `接管 T${cur}` : `${cur} / ${total}`;
      if (takeover) {
        const slot = Number(info.takeover_slot) || 0;
        const name = (Array.isArray(info.names) && info.names[slot]) || `P${slot + 1}`;
        this.dom.takeoverSlotLabel.textContent = name;
      }
    }
  }

  triggerTakeover() {
    if (!this.replayInfo?.loaded || this.replayInfo.takeover) return;
    const slot = Number(this.dom.takeoverSlot.value) || 0;
    this.wasm.replayTakeover(slot);
    this.replayPlaying = true;
    this.logicAccumMs = 0;
    this._syncReplayState();
  }

  cancelTakeover() {
    if (!this.replayInfo?.takeover) return;
    this.wasm.replayCancelTakeover();
    this.replayPlaying = false;
    this.logicAccumMs = 0;
    this.vfx.reset();
    this.spectator.clearAll();
    this.audio.resetSequence();
    this._syncReplayState();
  }

  _loadSavedPacingMode() {
    try {
      const saved = localStorage.getItem('tt4399_pacing_mode');
      if (PACING_ORDER.includes(saved)) return saved;
    } catch (_) {}
    return IS_MOBILE_DEVICE ? '60' : 'auto';
  }

  _trackLocalRoundTelemetry(snap) {
    if (this.activeTab !== 'local' || !snap || !snap.valid) return;
    const round = Number(snap.round) || 0;
    const tick = Number(snap.tick) || 0;
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
    const curScores = tanks.map((t) => Number(t.score) || 0);

    if (this._localTelemetryRound < 0 || round < this._localTelemetryRound || tick < this._localTelemetryStartTick) {
      this._localTelemetryRound = round;
      this._localTelemetryStartTick = tick;
      this._localTelemetryPrevScores = curScores;
      return;
    }

    if (round > this._localTelemetryRound) {
      const aiMask = Number(snap.ai_mask) || 0;
      const isTeam2v2 = Boolean(snap.team_2v2);
      const winners = [];
      for (let i = 0; i < tanks.length; i++) {
        const prev = this._localTelemetryPrevScores[i] || 0;
        if (curScores[i] > prev) {
          winners.push(getTankDisplayName(snap, tanks[i].id));
        }
      }
      const payload = {
        mode: isTeam2v2 ? '2v2' : this.localPreset || 'local',
        brawl_mode: Boolean(snap.brawl_mode),
        team_2v2: isTeam2v2,
        round: this._localTelemetryRound,
        duration_ticks: Math.max(0, tick - this._localTelemetryStartTick),
        tank_count: tanks.length,
        winner: winners.length > 0 ? winners.join(' & ') : null,
        device: IS_MOBILE_DEVICE ? 'mobile' : 'desktop',
        players: tanks.map((t, idx) => ({
          name: getTankDisplayName(snap, t.id),
          score: curScores[idx] || 0,
          is_bot: (aiMask & (1 << t.id)) !== 0,
        })),
      };
      this._sendClientTelemetry(payload);
      this._localTelemetryRound = round;
      this._localTelemetryStartTick = tick;
      this._localTelemetryPrevScores = curScores;
    }
  }

  _sendClientTelemetry(payload) {
    if (location.protocol !== 'http:' && location.protocol !== 'https:') return;
    try {
      const body = JSON.stringify(payload);
      if (navigator.sendBeacon) {
        const blob = new Blob([body], { type: 'application/json' });
        navigator.sendBeacon('/api/telemetry', blob);
      } else if (typeof fetch === 'function') {
        fetch('/api/telemetry', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body,
          keepalive: true,
        }).catch(() => {});
      }
    } catch (_) {}
  }

  // ---- Snapshot, Score Strip & Laika Portrait ----
  _refreshSnapshot(modeId) {
    const snap = this.wasm.renderSnapshotJson(modeId);
    if (snap) {
      this.latestSnap = snap;
      this.audio.playSnapshotSounds(snap);
      if (modeId === 0) {
        this._trackLocalRoundTelemetry(snap);
      }
    }
    return snap;
  }

  _updateHudStrip(snap) {
    if (!snap || !snap.valid) {
      if (this.lastScoreKey !== '__empty__') {
        this.lastScoreKey = '__empty__';
        this.dom.scoreCards.replaceChildren();
        this.dom.laikaBox.classList.add('hidden');
        this.dom.teamScorePill?.classList.add('hidden');
      }
      return;
    }
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
    const names = Array.isArray(snap.names) ? snap.names : [];
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);
    const equipByOwner = new Map();
    if (Array.isArray(snap.equipment)) {
      for (const eq of snap.equipment) {
        if (eq && eq.owner !== undefined && eq.owner !== null) {
          equipByOwner.set(Number(eq.owner), eq);
        }
      }
    }

    if (this.dom.railModePill) {
      const roundNum = Number(snap.round) || 1;
      let modeTag = '经典';
      if (this.activeTab === 'replay') {
        modeTag = this.replayInfo?.takeover ? '残局接管' : '回放';
      } else if (isTeam2v2) {
        modeTag = '2v2团队';
      } else if (snap.brawl_mode) {
        modeTag = '护盾乱斗';
      } else if (this.activeDuelBotName) {
        modeTag = `vs ${this.activeDuelBotName}`;
      } else if (this.activeTab === 'online') {
        modeTag = '在线联机';
      } else if (this.localPreset === '2p_local') {
        modeTag = '双人同屏';
      } else if (this.localPreset === '4p_large') {
        modeTag = '4P大迷宫';
      } else {
        modeTag = '经典1v1';
      }
      const pillText = `R${roundNum} · ${modeTag}`;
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
          return `${t.id}:${t.score}:${t.alive ? 1 : 0}:${t.weapon}:${t.live_bullets ?? 0}:${t.max_bullets ?? 5}:${t.mines_left ?? 0}:${eqTag}:${names[t.id] || ''}`;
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
        const colors = getTeamColors(t.id, aiMask, isTeam2v2);
        const card = document.createElement('div');
        card.className = 'score-card' + (!t.alive ? ' dead' : '') + (t.id === snap.your_slot ? ' mine' : '');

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
        }
        const defaultName = isTeam2v2
          ? t.id === 0
            ? 'P1'
            : (aiMask & (1 << t.id)) !== 0
              ? `AI${t.id + 1}`
              : `P${t.id + 1}`
          : isLaikaSlot(t.id, aiMask, false)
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
                i < ammo.remaining
                  ? 'ammo-pip ready'
                  : 'ammo-pip live' + (ammo.empty ? ' empty' : '');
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
                i < ammo.remaining
                  ? 'ammo-pip mine ready'
                  : 'ammo-pip mine live' + (ammo.empty ? ' empty' : '');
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
      this.dom.scoreCards.replaceChildren(frag);
    }

    // Authentic 4399 Laika animated expression portrait only when classic Laika (not Master4399/Sniper/Rusher/Trapper or 2v2) is in slot 1
    const slot1Name = tanks.length >= 2 ? getTankDisplayName(snap, 1) : '';
    const hasLaika =
      !isTeam2v2 &&
      (aiMask & (1 << 1)) !== 0 &&
      tanks.length >= 2 &&
      slot1Name.toLowerCase().startsWith('laika');
    this.dom.laikaBox.classList.toggle('hidden', !hasLaika);
    if (hasLaika) {
      const laikaTank = tanks[1];
      const oppDead = tanks.some((t) => t.id !== 1 && !t.alive);
      let pose = 'idle';
      let mood = '作战中';
      if (laikaTank && !laikaTank.alive) {
        pose = 'growl';
        mood = '恼怒!';
      } else if (oppDead) {
        pose = 'scoff';
        mood = '得意';
      } else if ((Number(snap.tick) || 0) % 90 < 3) {
        pose = 'blink';
        mood = '作战中';
      }

      if (pose !== this.lastLaikaPose || this.sprites.ready) {
        const sprite = this.sprites.getLaikaPortrait(pose);
        if (sprite && (pose !== this.lastLaikaPose || this.lastLaikaPose === '')) {
          this.lastLaikaPose = pose;
          this.dom.laikaMood.textContent = mood;
          const lc = this.dom.laikaPortraitCanvas;
          const lctx = lc.getContext('2d');
          lctx.clearRect(0, 0, lc.width, lc.height);
          // Mirror horizontally to face left like 4399 original (_xscale = -40%)
          const img = sprite.image;
          const scale = Math.min(lc.width / img.width, (lc.height * 1.45) / img.height);
          lctx.save();
          lctx.translate(lc.width * 0.5, 4);
          lctx.scale(-scale, scale);
          lctx.drawImage(img, -img.width * 0.5, 0);
          lctx.restore();
        }
      }
    }
  }

  // ---- Main Decoupled 25Hz Logic + 25/60/90/120Hz/Auto Render Loop ----
  _loop(now) {
    const dtMs = clamp(now - this.lastFramePerfMs, 0, 160);
    this.lastFramePerfMs = now;

    // 1. Advance fixed 25Hz simulation logic
    let alpha = 1.0;

    if (this.wasm.ready) {
      if (this.activeTab === 'local') {
        this.logicAccumMs += dtMs;
        let stepped = false;
        let guard = 0;
        while (this.logicAccumMs >= STEP_MS && guard < 4) {
          this.logicAccumMs -= STEP_MS;
          const allowArrowsForP1 = this.localPreset !== '2p_local';
          const p0 = this.localPreset === '3laika' ? 0 : this.input.sampleP1(allowArrowsForP1, this.latestSnap, 0);
          const p1 = this.localPreset === '2p_local' ? this.input.sampleP2() : 0;
          this.wasm.localStep(p0, p1);
          this.tickTimestamps.push(now);
          stepped = true;
          guard++;
        }
        if (stepped || !this.latestSnap) {
          this._refreshSnapshot(0);
        }
        alpha = this.pacingMode === '25' ? 1.0 : clamp(this.logicAccumMs / STEP_MS, 0, 1);
      } else if (this.activeTab === 'online') {
        // Send local player's 5-key input at 25Hz (or immediately on change) while connected
        if (this.netConnected && this.netJoined && this.netYourSlot !== null) {
          const inp = this.input.sampleP1(true, this.latestSnap, this.netYourSlot);
          if (inp !== this.netLastInputByte || now - this.netLastInputSentAt >= STEP_MS) {
            this.netLastInputByte = inp;
            this.netLastInputSentAt = now;
            this._sendWsBytes(this.wasm.netEncodeInput(inp));
          }
        }
        alpha =
          this.pacingMode === '25'
            ? 1.0
            : clamp((now - this.netLastTickPerfMs) / STEP_MS, 0, 1);
      } else if (this.activeTab === 'replay') {
        if (this.replayInfo?.loaded) {
          const isTakeover = Boolean(this.replayInfo.takeover);
          if (this.replayPlaying || isTakeover) {
            const speed = isTakeover ? 1.0 : this.replaySpeed;
            this.logicAccumMs += dtMs * speed;
            let stepped = false;
            let guard = 0;
            while (this.logicAccumMs >= STEP_MS && guard < 6) {
              this.logicAccumMs -= STEP_MS;
              const takeoverSlot = Number(this.replayInfo.takeover_slot) || 0;
              const inp = isTakeover ? this.input.sampleP1(true, this.latestSnap, takeoverSlot) : 0;
              const res = this.wasm.replayStep(inp);
              this.tickTimestamps.push(now);
              stepped = true;
              guard++;
              if (!isTakeover && res === 0) {
                this.replayPlaying = false;
                this.logicAccumMs = 0;
                break;
              }
            }
            if (stepped) {
              this._syncReplayState();
            }
            alpha = this.pacingMode === '25' ? 1.0 : clamp(this.logicAccumMs / STEP_MS, 0, 1);
          } else {
            alpha = 1.0;
          }
        }
      }
    }

    // 2. Render pacing check (Auto / 120Hz / 90Hz / 60Hz / 25Hz)
    let shouldRender = true;
    if (this.pacingMode !== 'auto') {
      const targetHz = Number(this.pacingMode) || 60;
      const budgetMs = 1000.0 / targetHz;
      if (now - this.lastRenderPerfMs < budgetMs * 0.85) {
        shouldRender = false;
      }
    }

    if (shouldRender) {
      const renderDtSec = this.lastRenderPerfMs > 0 ? (now - this.lastRenderPerfMs) / 1000.0 : dtMs / 1000.0;
      this.lastRenderPerfMs = now;
      this.frameTimestamps.push(now);

      this.vfx.update(renderDtSec, this.latestSnap);
      this.spectator.update(this.latestSnap, now);

      const modeLabel =
        this.pacingMode === 'auto'
          ? 'Auto'
          : this.pacingMode === '25'
            ? '25Hz原生'
            : `${this.pacingMode}Hz插值`;

      const emptyMsg =
        this.activeTab === 'online'
          ? this.pendingDuel
            ? `正在召唤 ${this.pendingDuel.name}...`
            : this.netConnected
              ? '已进入联机大厅 — 点击右侧“菜单”或等待房主开始对战'
              : '点击右侧“菜单”进入在线联机大厅，或点击“1v1选敌”开战'
          : this.activeTab === 'replay'
            ? '点击右侧“菜单”选择精选斗蛐蛐录像，或直接拖入 .ttrep 文件'
            : '正在初始化 Pure 4399 战场...';

      this.renderer.render(this.latestSnap, alpha, modeLabel, emptyMsg, {
        overlay: this.spectator,
        labelMode: this.labelMode,
        showTrails: this.showTrails,
        replayDockVisible: this.activeTab === 'replay',
        nowMs: now,
      });
      this._updateHudStrip(this.latestSnap);
    }

    // 3. Telemetry rolling 1-second FPS & TPS readout
    if (now - this.lastTelemetryUpdate >= 250) {
      this.lastTelemetryUpdate = now;
      const cutoff = now - 1000;
      while (this.frameTimestamps.length > 0 && this.frameTimestamps[0] < cutoff) {
        this.frameTimestamps.shift();
      }
      while (this.tickTimestamps.length > 0 && this.tickTimestamps[0] < cutoff) {
        this.tickTimestamps.shift();
      }
      this.dom.fpsReadout.textContent = `${this.frameTimestamps.length} FPS`;
      this.dom.tpsReadout.textContent = `${this.tickTimestamps.length} TPS`;
    }

    requestAnimationFrame((t) => this._loop(t));
  }
}

// Boot
const app = new Tank4399App();
app.start();
