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
  return isLaikaSlot(tankId, aiMask) ? 'Laika' : `P${tankId + 1}`;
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
      const hadPrev = this.prevAlive.size > 0;
      for (const t of tanks) {
        const wasAlive = hadPrev ? this.prevAlive.get(t.id) === true : t.palive === true;
        if (wasAlive && !t.alive) {
          const victimName = truncateLabel(getTankDisplayName(snap, t.id), 14);
          const victimColor = getTeamColors(t.id, aiMask).badge;
          const killerId = this._inferKillerId(snap, t);
          let entry;
          if (killerId !== null && killerId !== t.id) {
            entry = {
              id: this.nextKillId++,
              killerName: truncateLabel(getTankDisplayName(snap, killerId), 14),
              killerColor: getTeamColors(killerId, aiMask).badge,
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

      const colors = getTeamColors(t.id, aiMask);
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

  drawLabels(ctx, snap, ox, oy, unit, viewScale, tankPoses, cssWidth, cssHeight) {
    if (!snap || !snap.valid) return;
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
    const aiMask = Number(snap.ai_mask) || 0;

    ctx.save();
    ctx.textBaseline = 'middle';

    const nameFont = '700 10.5px "Microsoft YaHei", "PingFang SC", system-ui, sans-serif';
    const weapFont = '700 10px "Microsoft YaHei", "PingFang SC", system-ui, sans-serif';
    const padX = 6;
    const dotR = 3.2;
    const dotGap = 5;
    const sepGap = 8;
    const pipR = 2.4;
    const pipStep = 6.8;
    const pipSepGap = 5;
    const pillH = 18;
    const margin = 6;
    const gapX = 2;
    const gapY = 3;

    // 1. Collect all alive tank label boxes
    const labels = [];
    for (const t of tanks) {
      if (!t.alive) continue;
      const pose = tankPoses.get(t.id);
      if (!pose) continue;

      const colors = getTeamColors(t.id, aiMask);
      const nameStr = truncateLabel(getTankDisplayName(snap, t.id), 12);
      const wKey = normalizeWeaponKey(t.weapon);
      const weaponStr = SHORT_WEAPON_LABELS_ZH[wKey] || '普通';
      const ammo = getTankAmmoState(t, snap);
      const pipCount =
        ammo.kind === 'bullet' ? ammo.max : ammo.kind === 'mine' ? ammo.max : 1;
      const pipsW = pipCount > 0 ? pipSepGap + (pipCount - 1) * pipStep + pipR * 2 : 0;
      const isSpecial = wKey !== 'bullet';
      const isMine = snap.your_slot !== null && snap.your_slot !== undefined && t.id === snap.your_slot;

      ctx.font = nameFont;
      const nameW = ctx.measureText(nameStr).width;
      ctx.font = weapFont;
      const weapW = ctx.measureText(weaponStr).width;
      const pillW = Math.ceil(padX + dotR * 2 + dotGap + nameW + sepGap + weapW + pipsW + padX);

      const cx = ox + pose.x * viewScale;
      const anchorY = oy + (pose.y - 17.5 * unit) * viewScale;
      const x0 = clamp(Math.round(cx - pillW * 0.5), margin, Math.max(margin, cssWidth - pillW - margin));
      const y0 = clamp(Math.round(anchorY - pillH), margin, Math.max(margin, cssHeight - pillH - margin));

      labels.push({
        id: t.id,
        colors,
        nameStr,
        weaponStr,
        ammo,
        pipCount,
        isSpecial,
        isMine,
        nameW,
        weapW,
        pillW,
        pillH,
        x0,
        y0,
        x1: x0 + pillW,
        y1: y0 + pillH,
      });
    }

    // 2. Deterministic top-to-bottom anti-overlap nudge so nearby tank pills never collide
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
      const minY = margin;
      const maxY = Math.max(margin, cssHeight - item.pillH - margin);
      if (overlapsAny(item.x0, item.y0, item.pillW, item.pillH, placed)) {
        const desiredY = item.y0;
        const step = item.pillH + gapY;
        const candidates = [];
        for (const p of placed) {
          candidates.push(p.y0 - step);
          candidates.push(p.y1 + gapY);
        }
        for (let k = 1; k <= placed.length + 2; k++) {
          candidates.push(desiredY - k * step);
          candidates.push(desiredY + k * step);
        }
        candidates.push(minY, maxY);

        let bestY = null;
        let bestScore = Infinity;
        for (const rawY of candidates) {
          if (rawY < minY || rawY > maxY) continue;
          const candY = Math.round(rawY);
          if (overlapsAny(item.x0, candY, item.pillW, item.pillH, placed)) continue;
          const score = Math.abs(candY - desiredY) + (candY > desiredY ? 0.25 : 0);
          if (score < bestScore) {
            bestScore = score;
            bestY = candY;
          }
        }

        if (bestY !== null) {
          item.y0 = clamp(bestY, minY, maxY);
          item.y1 = item.y0 + item.pillH;
        }
      }
      placed.push(item);
    }

    // 3. Draw resolved overhead pills
    for (const item of placed) {
      const px = item.x0;
      const py = item.y0;

      // Light 4399 translucent card
      ctx.fillStyle = 'rgba(255, 255, 255, 0.90)';
      drawRoundedRect(ctx, px, py, item.pillW, item.pillH, 9);
      ctx.fill();

      ctx.strokeStyle = item.isMine ? '#1E1E1E' : hexToRgba(item.colors.badge, 0.85);
      ctx.lineWidth = item.isMine ? 1.8 : 1.25;
      ctx.stroke();

      const midY = py + item.pillH * 0.5 + 0.5;
      // Team dot
      const dotX = px + padX + dotR;
      ctx.fillStyle = item.colors.badge;
      ctx.beginPath();
      ctx.arc(dotX, midY, dotR, 0, Math.PI * 2);
      ctx.fill();

      // Player / Bot name
      let curX = dotX + dotR + dotGap;
      ctx.font = nameFont;
      ctx.textAlign = 'left';
      ctx.fillStyle = '#1A1A1A';
      ctx.fillText(item.nameStr, curX, midY);

      // Subtle divider bar
      curX += item.nameW + sepGap * 0.5;
      ctx.fillStyle = '#B0B0B0';
      ctx.fillRect(curX - 0.5, py + 4, 1, item.pillH - 8);

      // Current weapon tag
      curX += sepGap * 0.5;
      ctx.font = weapFont;
      ctx.fillStyle = item.isSpecial ? '#C61A1A' : '#666666';
      ctx.fillText(item.weaponStr, curX, midY);

      // Mini ammo pips (filled = ready, hollow = live in flight / laid)
      if (item.pipCount > 0) {
        let pipX = curX + item.weapW + pipSepGap + pipR;
        const pipY = py + item.pillH * 0.5;
        const teamHex = item.colors.badge;
        const ringStroke = item.ammo.empty ? '#D9480F' : teamHex;
        const ringFill = item.ammo.empty ? 'rgba(217, 72, 15, 0.16)' : hexToRgba(teamHex, 0.16);
        for (let i = 0; i < item.pipCount; i++) {
          const isFilled =
            item.ammo.kind === 'special' ? !item.ammo.inFlight : i < item.ammo.remaining;
          ctx.beginPath();
          ctx.arc(pipX, pipY, pipR, 0, Math.PI * 2);
          if (isFilled) {
            ctx.fillStyle = teamHex;
            ctx.fill();
          } else {
            ctx.fillStyle = ringFill;
            ctx.fill();
            ctx.strokeStyle = ringStroke;
            ctx.lineWidth = 1.25;
            ctx.stroke();
          }
          pipX += pipStep;
        }
      }
    }

    ctx.restore();
  }

  drawKillFeed(ctx, cssWidth, nowMs) {
    if (this.killFeed.length === 0) return;

    ctx.save();
    ctx.textBaseline = 'middle';
    const fontBold = '800 11.5px "Microsoft YaHei", "PingFang SC", system-ui, sans-serif';
    const fontVerb = '700 11px "Microsoft YaHei", "PingFang SC", system-ui, sans-serif';
    const cardH = 26;
    const gap = 6;
    const rightMargin = 10;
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
  }

  resize() {
    const rect = this.canvas.getBoundingClientRect();
    const dpr = Math.min(window.devicePixelRatio || 1, 2.5);
    const w = Math.max(240, Math.round(rect.width));
    const h = Math.max(180, Math.round(rect.height));
    const bw = Math.round(w * dpr);
    const bh = Math.round(h * dpr);
    if (this.canvas.width !== bw || this.canvas.height !== bh) {
      this.canvas.width = bw;
      this.canvas.height = bh;
      this.cssWidth = w;
      this.cssHeight = h;
      this.dpr = dpr;
      this.arenaKey = ''; // Force maze cache rebuild
    }
  }

  _computeLayout(snap) {
    const dims = Array.isArray(snap.dimensions) ? snap.dimensions : [10, 7];
    const scale = Number(snap.scale) || 50;
    const worldW = dims[0] * scale;
    const worldH = dims[1] * scale;
    const halfWall = Math.floor(scale / 16);
    const pad = halfWall + 4;

    const availW = Math.max(100, this.cssWidth - 16);
    const availH = Math.max(100, this.cssHeight - 16);
    const viewScale = Math.min(availW / (worldW + pad * 2), availH / (worldH + pad * 2));
    const ox = (this.cssWidth - worldW * viewScale) * 0.5;
    const oy = (this.cssHeight - worldH * viewScale) * 0.5;
    return { worldW, worldH, scale, halfWall, viewScale, ox, oy };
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

    // #4D4D4D square-cap walls matching desktop render.rs draw_arena()
    if (walls.length > 0) {
      const wallThick = Number(snap.wall_thickness) > 0 ? Number(snap.wall_thickness) : Math.max(2, halfWall * 2);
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
    this.resize();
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

    const layout = this._computeLayout(snap);
    this._ensureArenaCache(snap, layout);

    const shake = this.vfx.getShakePixels(layout.viewScale);
    const ox = layout.ox + shake.x;
    const oy = layout.oy + shake.y;
    const viewScale = layout.viewScale;
    const unit = layout.scale / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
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

    // 4. Laser aimer dotted reflection
    this.vfx.drawAimers(ctx, snap, ox, oy, viewScale);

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
        viewScale
      );

      if (hasToro) {
        const phaseStr = String(toroEq.phase || '').toLowerCase();
        if (phaseStr.includes('charg') || Number(toroEq.ticks ?? toroEq.ticks_left) > 0) {
          this.vfx.drawToroHighlight(ctx, ox, oy, pose.x, pose.y, pose.angle, unit, viewScale);
        }
      }

      // Subtle indicator arrow above local player's tank in online/multiplayer matches (when labels are off)
      if (
        !(spectatorCtx && spectatorCtx.showLabels) &&
        snap.your_slot !== null &&
        snap.your_slot !== undefined &&
        t.id === snap.your_slot &&
        tanks.length > 2
      ) {
        const sx = ox + pose.x * viewScale;
        const sy = oy + (pose.y - 16 * unit) * viewScale;
        ctx.save();
        ctx.fillStyle = getTeamColors(t.id, aiMask).badge;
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

    // 7. Remote RC signal waves
    this.vfx.drawRemoteWaves(ctx, snap, ox, oy, viewScale, tankPoses);

    // 8. Death rays
    this.vfx.drawDeathRays(ctx, snap, ox, oy, viewScale);

    // 9. Mines (warning pulse + blinking sprite)
    if (Array.isArray(snap.mines)) {
      for (const mine of snap.mines) {
        this.vfx.drawMineWarning(ctx, mine, ox, oy, unit, aiMask, viewScale);
        this.sprites.drawMine(ctx, ox, oy, mine, unit, aiMask, viewScale);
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
        this._drawTeamBullet(ctx, ox, oy, ix, iy, b.owner, aiMask, unit, viewScale);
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
        this.sprites.drawProjectile(ctx, ox, oy, p, ix, iy, ia, unit, aiMask, viewScale);
      }
    }

    // 14. Blast flashes
    this.vfx.drawBlastFlashes(ctx, ox, oy, viewScale);

    // 15. Fired laser beams
    this.vfx.drawLasers(ctx, snap, ox, oy, viewScale);

    // 15.5. Optional overhead name & weapon tags (L)
    if (spectatorCtx && spectatorCtx.showLabels && spectatorCtx.overlay) {
      spectatorCtx.overlay.drawLabels(ctx, snap, ox, oy, unit, viewScale, tankPoses, this.cssWidth, this.cssHeight);
    }

    // 16. Minimalist corner round badge inside stage
    if (modeLabel) {
      ctx.save();
      ctx.font = '700 11px ui-monospace, Consolas, monospace';
      ctx.fillStyle = 'rgba(0,0,0,0.45)';
      ctx.textAlign = 'left';
      ctx.fillText(`R${snap.round || 1} · T${snap.tick || 0} · ${modeLabel}`, 10, 18);
      ctx.restore();
    }

    // 17. Auto Kill Feed toast (top-right inside canvas, 3.5s fade)
    if (spectatorCtx && spectatorCtx.overlay) {
      spectatorCtx.overlay.drawKillFeed(ctx, this.cssWidth, spectatorCtx.nowMs || performance.now());
    }
  }

  _drawTeamBullet(ctx, ox, oy, x, y, owner, aiMask, unit, viewScale) {
    const sx = ox + x * viewScale;
    const sy = oy + y * viewScale;
    const s = unit * viewScale;
    const laika = isLaikaSlot(owner, aiMask);
    const colors = getTeamColors(owner, aiMask);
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
// Fairness-Preserving Input Controller (Desktop Keyboard + Mobile Joystick/D-Pad)
// ============================================================================
class InputController {
  constructor(dom, audio) {
    this.dom = dom;
    this.audio = audio;
    this.keys = new Set();

    // Touch state
    this.touchEnabled = false;
    this.useDpad = false;
    this.joyPointerId = null;
    this.joyVec = { x: 0, y: 0 };
    this.dpadBits = 0;
    this.firePointers = new Set();

    this._bindKeyboard();
    this._bindTouch();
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
      this.joyPointerId = null;
      this.joyVec = { x: 0, y: 0 };
      this.dpadBits = 0;
      this.firePointers.clear();
      this._updateJoystickVisual();
      this.dom.btnTouchFire.classList.remove('active');
    });
  }

  _isTypingTarget(el) {
    if (!el) return false;
    const tag = el.tagName;
    return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || el.isContentEditable;
  }

  _bindTouch() {
    const coarse = window.matchMedia && window.matchMedia('(pointer: coarse)').matches;
    if (coarse || 'ontouchstart' in window) {
      this.setTouchVisible(true);
    }

    this.dom.btnTouchToggle.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.setTouchVisible(!this.touchEnabled);
    });

    this.dom.btnPadMode.addEventListener('click', () => {
      this.audio.unlock();
      this.useDpad = !this.useDpad;
      this.dom.joystickZone.classList.toggle('hidden', this.useDpad);
      this.dom.dpadZone.classList.toggle('hidden', !this.useDpad);
      this.dom.btnPadMode.textContent = this.useDpad ? '切为模拟摇杆' : '切为十字键';
      this.joyVec = { x: 0, y: 0 };
      this.dpadBits = 0;
      this._updateJoystickVisual();
    });

    // Virtual analog joystick
    const joyZone = this.dom.joystickZone;
    const maxRadius = 38;
    const updateJoy = (clientX, clientY) => {
      const rect = joyZone.getBoundingClientRect();
      const cx = rect.left + rect.width * 0.5;
      const cy = rect.top + rect.height * 0.5;
      let dx = clientX - cx;
      let dy = clientY - cy;
      const dist = Math.hypot(dx, dy);
      if (dist > maxRadius) {
        dx = (dx / dist) * maxRadius;
        dy = (dy / dist) * maxRadius;
      }
      this.joyVec.x = dx / maxRadius;
      this.joyVec.y = dy / maxRadius;
      this._updateJoystickVisual(dx, dy);
    };

    joyZone.addEventListener('pointerdown', (e) => {
      this.audio.unlock();
      if (this.joyPointerId !== null) return;
      this.joyPointerId = e.pointerId;
      joyZone.setPointerCapture(e.pointerId);
      updateJoy(e.clientX, e.clientY);
      e.preventDefault();
    });

    joyZone.addEventListener('pointermove', (e) => {
      if (e.pointerId !== this.joyPointerId) return;
      updateJoy(e.clientX, e.clientY);
      e.preventDefault();
    });

    const releaseJoy = (e) => {
      if (e.pointerId !== this.joyPointerId) return;
      this.joyPointerId = null;
      this.joyVec = { x: 0, y: 0 };
      this._updateJoystickVisual(0, 0);
    };
    joyZone.addEventListener('pointerup', releaseJoy);
    joyZone.addEventListener('pointercancel', releaseJoy);

    // 5-key D-Pad buttons
    const dpadBtns = this.dom.dpadZone.querySelectorAll('.dpad-btn');
    const activeDpadPointers = new Map();
    const recomputeDpad = () => {
      let bits = 0;
      for (const b of activeDpadPointers.values()) bits |= b;
      this.dpadBits = bits;
      for (const btn of dpadBtns) {
        const bit = Number(btn.dataset.bit) || 0;
        btn.classList.toggle('active', (bits & bit) !== 0);
      }
    };

    for (const btn of dpadBtns) {
      const bit = Number(btn.dataset.bit) || 0;
      btn.addEventListener('pointerdown', (e) => {
        this.audio.unlock();
        btn.setPointerCapture(e.pointerId);
        activeDpadPointers.set(e.pointerId, bit);
        recomputeDpad();
        e.preventDefault();
      });
      const up = (e) => {
        activeDpadPointers.delete(e.pointerId);
        recomputeDpad();
      };
      btn.addEventListener('pointerup', up);
      btn.addEventListener('pointercancel', up);
    }

    // Fire button (multi-touch independent)
    const fireBtn = this.dom.btnTouchFire;
    fireBtn.addEventListener('pointerdown', (e) => {
      this.audio.unlock();
      fireBtn.setPointerCapture(e.pointerId);
      this.firePointers.add(e.pointerId);
      fireBtn.classList.add('active');
      if (navigator.vibrate) navigator.vibrate(12);
      e.preventDefault();
    });
    const releaseFire = (e) => {
      this.firePointers.delete(e.pointerId);
      if (this.firePointers.size === 0) fireBtn.classList.remove('active');
    };
    fireBtn.addEventListener('pointerup', releaseFire);
    fireBtn.addEventListener('pointercancel', releaseFire);
  }

  setTouchVisible(visible) {
    this.touchEnabled = Boolean(visible);
    this.dom.touchLayer.classList.toggle('hidden', !this.touchEnabled);
    this.dom.btnTouchToggle.classList.toggle('active', this.touchEnabled);
  }

  _updateJoystickVisual(dx = 0, dy = 0) {
    this.dom.joystickKnob.style.transform = `translate(${dx.toFixed(1)}px, ${dy.toFixed(1)}px)`;
  }

  /**
   * Translates virtual joystick vector strictly into a legal 5-bit 4399 TankInput byte.
   * Respects exact 10 deg/tick turn-rate fairness by comparing desired heading vs controlled tank/RC missile angle.
   */
  _joystickToBitmask(snap, controlledSlot) {
    const mag = Math.hypot(this.joyVec.x, this.joyVec.y);
    if (mag < 0.18) return 0;

    // 4399 angle convention: 0 deg = Up (-Y), 90 deg = Right (+X), 180 deg = Down (+Y), 270 deg = Left (-X)
    const desiredDeg = ((Math.atan2(this.joyVec.x, -this.joyVec.y) * 180) / Math.PI + 360) % 360;

    let curDeg = null;
    if (snap && snap.valid) {
      // If tank is steering an active RC missile, align steering against the RC missile heading
      const tank = Array.isArray(snap.tanks) ? snap.tanks.find((t) => t.id === controlledSlot) : null;
      if (tank && tank.control_locked && Array.isArray(snap.projectiles)) {
        const rc = snap.projectiles.find(
          (p) => p.owner === controlledSlot && normalizeProjectileKey(p.kind) === 'remote'
        );
        if (rc) curDeg = Number(rc.angle) || 0;
      }
      if (curDeg === null && tank && tank.alive) {
        curDeg = Number(tank.angle) || 0;
      }
    }

    // Fallback when tank angle unavailable: direct 4-way
    if (curDeg === null) {
      let bits = 0;
      if (this.joyVec.y < -0.25) bits |= BIT_FWD;
      if (this.joyVec.y > 0.25) bits |= BIT_BACK;
      if (this.joyVec.x < -0.25) bits |= BIT_LEFT;
      if (this.joyVec.x > 0.25) bits |= BIT_RIGHT;
      return bits;
    }

    const delta = ((((desiredDeg - curDeg) % 360) + 540) % 360) - 180;
    let bits = 0;

    if (Math.abs(delta) <= 110) {
      // Forward hemisphere: turn shortest arc and drive forward
      if (delta > 8) bits |= BIT_RIGHT;
      else if (delta < -8) bits |= BIT_LEFT;
      if (Math.abs(delta) < 78 || mag > 0.45) bits |= BIT_FWD;
    } else {
      // Reverse hemisphere: back up smoothly while steering rear toward joystick direction
      bits |= BIT_BACK;
      const revDeg = (desiredDeg + 180) % 360;
      const revDelta = ((((revDeg - curDeg) % 360) + 540) % 360) - 180;
      if (revDelta > 8) bits |= BIT_RIGHT;
      else if (revDelta < -8) bits |= BIT_LEFT;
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

    if (this.touchEnabled) {
      bits |= this.useDpad ? this.dpadBits : this._joystickToBitmask(snap, controlledSlot);
      if (this.firePointers.size > 0) bits |= BIT_FIRE;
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
    this.input = new InputController(this.dom, this.audio);

    // App mode: 'local' (0), 'online' (1), 'replay' (2)
    this.activeTab = 'local';
    this.localPreset = '1p_laika';
    this.localBrawlMode = false;
    this.latestSnap = null;

    // Cyber Cricket Spectator Overlays (L Labels, X Trails)
    this.showLabels = false;
    this.showTrails = false;
    this.labelsManualOverride = false;

    // Pacing & Telemetry
    this.pacingMode = 'auto';
    this.logicAccumMs = 0;
    this.lastFramePerfMs = performance.now();
    this.lastRenderPerfMs = 0;
    this.frameTimestamps = [];
    this.tickTimestamps = [];
    this.lastTelemetryUpdate = 0;

    // HUD cache to avoid redundant DOM rebuilds at 120Hz
    this.lastScoreKey = '';
    this.lastLaikaPose = '';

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

    // Replay & Endgame Takeover state
    this.replayInfo = null;
    this.replayPlaying = false;
    this.replaySpeed = 1.0;
    this.curatedReplays = [];
    this.activeCuratedFile = null;
    this.activeReplayTitle = '';
    this.replayLoadSeq = 0;

    this._initDefaults();
    this._bindUiEvents();
    this._syncOverlayButtons();
    this._syncBrawlButton();
  }

  _collectDom() {
    const byId = (id) => document.getElementById(id);
    return {
      tabBtns: Array.from(document.querySelectorAll('.tab-btn')),
      panelLocal: byId('panelLocal'),
      panelOnline: byId('panelOnline'),
      panelReplay: byId('panelReplay'),
      presetBtns: Array.from(document.querySelectorAll('[data-preset]')),
      btnLocalRestart: byId('btnLocalRestart'),
      btnLocalBrawl: byId('btnLocalBrawl'),
      btnLocalSpawnCrate: byId('btnLocalSpawnCrate'),
      btnWeaponDrawer: byId('btnWeaponDrawer'),
      weaponDrawer: byId('weaponDrawer'),
      pacingSelect: byId('pacingSelect'),
      fpsReadout: byId('fpsReadout'),
      tpsReadout: byId('tpsReadout'),
      rttWrap: byId('rttWrap'),
      rttReadout: byId('rttReadout'),
      btnToggleLabels: byId('btnToggleLabels'),
      btnToggleTrails: byId('btnToggleTrails'),
      btnTouchToggle: byId('btnTouchToggle'),
      btnMute: byId('btnMute'),
      btnFullscreen: byId('btnFullscreen'),
      // Online
      netWsUrl: byId('netWsUrl'),
      netRoomId: byId('netRoomId'),
      netNickname: byId('netNickname'),
      netRole: byId('netRole'),
      btnNetConnect: byId('btnNetConnect'),
      netStatusBadge: byId('netStatusBadge'),
      netSyncBadge: byId('netSyncBadge'),
      btnNetResync: byId('btnNetResync'),
      netLobbyBar: byId('netLobbyBar'),
      netSeatList: byId('netSeatList'),
      btnNetReady: byId('btnNetReady'),
      btnNetAddLaika: byId('btnNetAddLaika'),
      btnNetRemoveLaika: byId('btnNetRemoveLaika'),
      btnNetStart: byId('btnNetStart'),
      btnNetRestart: byId('btnNetRestart'),
      // Replay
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
      // Stage & HUD
      stageWrap: byId('stageWrap'),
      dropHint: byId('dropHint'),
      wasmStatusBanner: byId('wasmStatusBanner'),
      takeoverBanner: byId('takeoverBanner'),
      takeoverSlotLabel: byId('takeoverSlotLabel'),
      canvas: byId('gameCanvas'),
      scoreCards: byId('scoreCards'),
      laikaBox: byId('laikaBox'),
      laikaPortraitCanvas: byId('laikaPortraitCanvas'),
      laikaMood: byId('laikaMood'),
      // Touch
      touchLayer: byId('touchLayer'),
      btnPadMode: byId('btnPadMode'),
      joystickZone: byId('joystickZone'),
      joystickKnob: byId('joystickKnob'),
      dpadZone: byId('dpadZone'),
      btnTouchFire: byId('btnTouchFire'),
    };
  }

  _initDefaults() {
    const proto = location.protocol === 'https:' ? 'wss' : 'ws';
    const host = location.hostname || '127.0.0.1';
    this.dom.netWsUrl.value = `${proto}://${host}:18080`;
  }

  async start() {
    // Unlock audio on first pointer interaction anywhere
    const unlockOnce = () => this.audio.unlock();
    window.addEventListener('pointerdown', unlockOnce, { passive: true });
    window.addEventListener('click', unlockOnce, { passive: true });

    // Load original 4399 sprites + 30 sounds + WASM core + Curated Replay Gallery in parallel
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
    // Mode Tabs
    for (const btn of this.dom.tabBtns) {
      btn.addEventListener('click', () => {
        this.audio.unlock();
        this.audio.playUiClick();
        this.switchTab(btn.dataset.tab);
      });
    }

    // Pacing selector
    this.dom.pacingSelect.addEventListener('change', () => {
      this.pacingMode = this.dom.pacingSelect.value;
      this.lastRenderPerfMs = 0;
      this.dom.pacingSelect.blur();
    });

    // Spectator Overlay Toggles (L Labels, X Trails)
    this.dom.btnToggleLabels.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.toggleLabels();
    });

    this.dom.btnToggleTrails.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.toggleTrails();
    });

    // Mute toggle
    this.dom.btnMute.addEventListener('click', () => {
      this.audio.unlock();
      const muted = this.audio.toggleMute();
      this.dom.btnMute.textContent = muted ? '音效: 关' : '音效: 开';
      this.dom.btnMute.classList.toggle('active', muted);
    });

    // Fullscreen toggle
    this.dom.btnFullscreen.addEventListener('click', () => {
      this.audio.unlock();
      if (!document.fullscreenElement) {
        document.documentElement.requestFullscreen?.().catch(() => {});
      } else {
        document.exitFullscreen?.().catch(() => {});
      }
    });

    // Local presets
    for (const btn of this.dom.presetBtns) {
      btn.addEventListener('click', () => {
        this.audio.unlock();
        this.audio.playUiClick();
        this.startLocalPreset(btn.dataset.preset);
      });
    }

    this.dom.btnLocalRestart.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      if (this.wasm.ready) {
        this.wasm.localRestartRound();
        this.vfx.reset();
        this.spectator.clearAll();
        this.audio.resetSequence();
        this._refreshSnapshot(0);
      }
    });

    this.dom.btnLocalBrawl?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.toggleLocalBrawl();
    });

    this.dom.btnLocalSpawnCrate?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.spawnLocalCrate();
    });

    this.dom.btnWeaponDrawer.addEventListener('click', () => {
      this.audio.unlock();
      const hidden = this.dom.weaponDrawer.classList.toggle('hidden');
      this.dom.btnWeaponDrawer.textContent = hidden ? '武器/装备测试 ▾' : '武器/装备测试 ▴';
    });

    this.dom.weaponDrawer.addEventListener('click', (e) => {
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
    this.dom.netRole.addEventListener('change', () => {
      if (!this.labelsManualOverride) {
        this.showLabels = this._defaultLabelsForContext();
        this._syncOverlayButtons();
      }
      this.dom.netRole.blur();
    });

    this.dom.btnNetConnect.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      if (this.netConnected) this.disconnectOnline();
      else this.connectOnline();
    });

    this.dom.btnNetReady.addEventListener('click', () => {
      this.audio.playUiClick();
      this.netReady = !this.netReady;
      this._sendWsBytes(this.wasm.netEncodeSetReady(this.netReady));
      this._updateOnlineButtons();
    });

    this.dom.btnNetAddLaika.addEventListener('click', () => {
      this.audio.playUiClick();
      this._sendWsBytes(this.wasm.netEncodeHostAddLaika());
    });

    this.dom.btnNetRemoveLaika.addEventListener('click', () => {
      this.audio.playUiClick();
      this._sendWsBytes(this.wasm.netEncodeHostRemoveLaika());
    });

    this.dom.btnNetStart.addEventListener('click', () => {
      this.audio.playUiClick();
      this._sendWsBytes(this.wasm.netEncodeHostStart(false, 0n));
    });

    this.dom.btnNetRestart.addEventListener('click', () => {
      this.audio.playUiClick();
      this._sendWsBytes(this.wasm.netEncodeHostRestart());
    });

    this.dom.btnNetResync.addEventListener('click', () => {
      this.audio.playUiClick();
      this._sendWsBytes(this.wasm.netEncodeRequestSnapshot());
    });

    // Replay controls
    this.dom.btnRefreshReplays.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.fetchCuratedReplays(true);
    });

    this.dom.replayFileInput.addEventListener('change', (e) => {
      const file = e.target.files?.[0];
      if (file) this.loadReplayFile(file);
      e.target.value = '';
    });

    this.dom.btnReplayPlay.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.toggleReplayPlayback();
    });

    this.dom.btnReplayStepBack.addEventListener('click', () => {
      if (!this.replayInfo?.loaded || this.replayInfo.takeover) return;
      this.replayPlaying = false;
      const target = Math.max(0, (this.replayInfo.current_tick || 0) - 1);
      this.wasm.replaySeek(target);
      this.vfx.reset();
      this.spectator.clearAll();
      this._syncReplayState();
    });

    this.dom.btnReplayStepFwd.addEventListener('click', () => {
      if (!this.replayInfo?.loaded || this.replayInfo.takeover) return;
      this.replayPlaying = false;
      this.wasm.replayStep(0);
      this._syncReplayState();
    });

    this.dom.replaySpeed.addEventListener('change', () => {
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
      if (this.input._isTypingTarget(e.target)) return;
      if (e.code === 'F4') {
        e.preventDefault();
        this.cyclePacingMode();
      } else if (e.code === 'KeyU') {
        const muted = this.audio.toggleMute();
        this.dom.btnMute.textContent = muted ? '音效: 关' : '音效: 开';
        this.dom.btnMute.classList.toggle('active', muted);
      } else if (e.code === 'KeyL') {
        e.preventDefault();
        this.toggleLabels();
      } else if (e.code === 'KeyX') {
        e.preventDefault();
        this.toggleTrails();
      } else if (e.code === 'KeyR' && this.activeTab === 'local' && this.wasm.ready) {
        this.wasm.localRestartRound();
        this.vfx.reset();
        this.spectator.clearAll();
        this.audio.resetSequence();
        this._refreshSnapshot(0);
      } else if (e.code === 'KeyB' && this.activeTab === 'local') {
        if (!e.repeat) {
          e.preventDefault();
          this.audio.unlock();
          this.audio.playUiClick();
          this.toggleLocalBrawl();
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

  _defaultLabelsForContext() {
    if (this.activeTab === 'replay') return true;
    if (this._isOnlineSpectator()) return true;
    if (this.activeTab === 'local' && this.localPreset === '3laika') return true;
    return false;
  }

  _syncOverlayButtons() {
    if (this.dom.btnToggleLabels) {
      this.dom.btnToggleLabels.textContent = this.showLabels ? '名牌: 开' : '名牌: 关';
      this.dom.btnToggleLabels.classList.toggle('active', this.showLabels);
    }
    if (this.dom.btnToggleTrails) {
      this.dom.btnToggleTrails.textContent = this.showTrails ? '轨迹: 开' : '轨迹: 关';
      this.dom.btnToggleTrails.classList.toggle('active', this.showTrails);
    }
  }

  toggleLabels() {
    this.labelsManualOverride = true;
    this.showLabels = !this.showLabels;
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
    if (this.activeTab === tab) return;
    this.activeTab = tab;
    for (const btn of this.dom.tabBtns) {
      const active = btn.dataset.tab === tab;
      btn.classList.toggle('active', active);
      btn.setAttribute('aria-selected', String(active));
    }
    this.dom.panelLocal.classList.toggle('active', tab === 'local');
    this.dom.panelOnline.classList.toggle('active', tab === 'online');
    this.dom.panelReplay.classList.toggle('active', tab === 'replay');
    this.dom.rttWrap.classList.toggle('hidden', tab !== 'online' || this.netRttMs === null);
    this.dom.takeoverBanner.classList.toggle('hidden', !(tab === 'replay' && this.replayInfo?.takeover));

    this.logicAccumMs = 0;
    this.vfx.reset();
    this.spectator.clearAll();
    this.audio.resetSequence();
    this.lastScoreKey = '';

    this.labelsManualOverride = false;
    this.showLabels = this._defaultLabelsForContext();
    this._syncOverlayButtons();

    if (this.wasm.ready) {
      const modeId = tab === 'local' ? 0 : tab === 'online' ? 1 : 2;
      this._refreshSnapshot(modeId);
    }
  }

  // ---- Tab 1: Local 4399 Play ----
  _syncBrawlButton() {
    if (!this.dom.btnLocalBrawl) return;
    const on = Boolean(this.localBrawlMode);
    this.dom.btnLocalBrawl.classList.toggle('brawl-active', on);
    this.dom.btnLocalBrawl.classList.toggle('active', on);
    this.dom.btnLocalBrawl.setAttribute('aria-pressed', String(on));
    this.dom.btnLocalBrawl.textContent = on ? '护盾道具乱斗: 开 (B)' : '护盾道具乱斗 (B)';
    this.dom.btnLocalBrawl.title = on
      ? '护盾乱斗已开启：全员护盾可抵挡2次任意致命伤害 + 随机特殊武器 + 每2秒刷箱 (B 关闭)'
      : '开局全员护盾（护盾可抵挡2次任意致命伤害） + 随机原版4399道具 + 每2秒额外刷箱 (B)';
  }

  toggleLocalBrawl() {
    this.localBrawlMode = !this.localBrawlMode;
    this._syncBrawlButton();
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

  startLocalPreset(preset) {
    this.localPreset = preset;
    for (const btn of this.dom.presetBtns) {
      btn.classList.toggle('selected-preset', btn.dataset.preset === preset);
    }
    this._syncBrawlButton();
    if (!this.labelsManualOverride) {
      this.showLabels = this._defaultLabelsForContext();
      this._syncOverlayButtons();
    }
    if (!this.wasm.ready) return;

    let tankCount = 2;
    let aiMask = 0b10;
    if (preset === '2p_local') {
      tankCount = 2;
      aiMask = 0;
    } else if (preset === '1p_2laika') {
      tankCount = 3;
      aiMask = 0b110;
    } else if (preset === '3laika') {
      tankCount = 3;
      aiMask = 0b111;
    }

    this.wasm.localNew(randomSeedBigInt(), tankCount, aiMask);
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
        this._setNetStatus('连接出错 (检查端口 18080)', 'warn');
      };

      ws.onclose = () => {
        if (this.ws !== ws) return;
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
        this.showLabels = this._defaultLabelsForContext();
        this._syncOverlayButtons();
      }
    } else if (type === 'pong' && evt.client_time_ms) {
      const rtt = Math.max(0, Date.now() - Number(evt.client_time_ms));
      this.netRttMs = rtt;
      this.dom.rttReadout.textContent = `${rtt} ms`;
      if (this.activeTab === 'online') this.dom.rttWrap.classList.remove('hidden');
    } else if (type === 'error') {
      this._setNetStatus(`错误: ${evt.message || evt.code || 'unknown'}`, 'warn');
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
      dot.style.background = getTeamColors(slot, aiMask).badge;

      const label = document.createElement('span');
      const tags = [];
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
    this._updateOnlineButtons();
  }

  _updateOnlineButtons() {
    this.dom.btnNetReady.textContent = this.netReady ? '取消准备' : '准备';
    this.dom.btnNetReady.classList.toggle('primary', !this.netReady);
    const hostEls = [
      this.dom.btnNetAddLaika,
      this.dom.btnNetRemoveLaika,
      this.dom.btnNetStart,
      this.dom.btnNetRestart,
    ];
    for (const el of hostEls) {
      el.classList.toggle('hidden', !this.netIsHost);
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
      this._loadReplayBytes(new Uint8Array(buf), label, {
        autoPlay: true,
        curatedFile: item.file,
        subtitle: item.subtitle || '',
      });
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
    this.dom.btnReplayPlay.textContent = this.replayPlaying ? '暂停 (Space)' : '播放 (Space)';
    this.dom.btnReplayStepBack.disabled = !loaded || takeover;
    this.dom.btnReplayStepFwd.disabled = !loaded || takeover;
    this.dom.replayScrubber.disabled = !loaded || takeover;
    this.dom.takeoverSlot.disabled = !loaded || takeover;
    this.dom.btnTakeover.disabled = !loaded || takeover;
    this.dom.btnTakeover.classList.toggle('hidden', takeover);
    this.dom.btnCancelTakeover.classList.toggle('hidden', !takeover);
    this.dom.takeoverBanner.classList.toggle('hidden', !(this.activeTab === 'replay' && takeover));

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

  // ---- Snapshot, Score Strip & Laika Portrait ----
  _refreshSnapshot(modeId) {
    const snap = this.wasm.renderSnapshotJson(modeId);
    if (snap) {
      this.latestSnap = snap;
      this.audio.playSnapshotSounds(snap);
    }
    return snap;
  }

  _updateHudStrip(snap) {
    if (!snap || !snap.valid) {
      if (this.lastScoreKey !== '__empty__') {
        this.lastScoreKey = '__empty__';
        this.dom.scoreCards.replaceChildren();
        this.dom.laikaBox.classList.add('hidden');
      }
      return;
    }
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
    const names = Array.isArray(snap.names) ? snap.names : [];
    const aiMask = Number(snap.ai_mask) || 0;
    const equipByOwner = new Map();
    if (Array.isArray(snap.equipment)) {
      for (const eq of snap.equipment) {
        if (eq && eq.owner !== undefined && eq.owner !== null) {
          equipByOwner.set(Number(eq.owner), eq);
        }
      }
    }

    const key =
      tanks
        .map((t) => {
          const eq = equipByOwner.get(t.id);
          const eqTag = eq ? `${eq.kind}:${eq.impacts_left ?? 0}` : '';
          return `${t.id}:${t.score}:${t.alive ? 1 : 0}:${t.weapon}:${t.live_bullets ?? 0}:${t.max_bullets ?? 5}:${t.mines_left ?? 0}:${eqTag}:${names[t.id] || ''}`;
        })
        .join('|') + `|ai=${aiMask}|me=${snap.your_slot}`;

    if (key !== this.lastScoreKey) {
      this.lastScoreKey = key;
      const frag = document.createDocumentFragment();
      for (const t of tanks) {
        const colors = getTeamColors(t.id, aiMask);
        const card = document.createElement('div');
        card.className = 'score-card' + (!t.alive ? ' dead' : '') + (t.id === snap.your_slot ? ' mine' : '');

        const sw = document.createElement('div');
        sw.className = 'score-swatch';
        sw.style.background = colors.badge;

        const info = document.createElement('div');
        info.className = 'score-info';

        const nm = document.createElement('span');
        nm.className = 'score-name';
        const defaultName = isLaikaSlot(t.id, aiMask) ? 'Laika AI' : `P${t.id + 1}`;
        nm.textContent = names[t.id] || defaultName;

        const wp = document.createElement('span');
        wp.className = 'score-weapon';
        const wKey = normalizeWeaponKey(t.weapon);
        let wText = WEAPON_LABELS_ZH[wKey] || '普通炮弹';
        if (!t.alive) {
          wText = '已击毁';
        } else {
          const eq = equipByOwner.get(t.id);
          if (eq && eq.kind === 'shield') {
            wText += ` · 盾×${eq.impacts_left ?? 2}`;
          } else if (eq && eq.kind === 'el_toro') {
            wText += ` · 蛮牛×${eq.impacts_left ?? 1}`;
          }
        }
        wp.textContent = wText;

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
        val.textContent = String(t.score ?? 0);

        card.appendChild(sw);
        card.appendChild(info);
        card.appendChild(val);
        frag.appendChild(card);
      }
      this.dom.scoreCards.replaceChildren(frag);
    }

    // Authentic 4399 Laika animated expression portrait when Laika is present
    const hasLaika = (aiMask & (1 << 1)) !== 0 && tanks.length >= 2;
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
          ? this.netConnected
            ? '已进入联机大厅 — 等待房主开始对战'
            : '输入服务器地址 (如 ws://127.0.0.1:18080) 并点击连接房间'
          : this.activeTab === 'replay'
            ? '点击上方“精选斗蛐蛐录像”、打开 .ttrep 或直接拖入文件到此处'
            : '正在初始化 Pure 4399 战场...';

      this.renderer.render(this.latestSnap, alpha, modeLabel, emptyMsg, {
        overlay: this.spectator,
        showLabels: this.showLabels,
        showTrails: this.showTrails,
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
