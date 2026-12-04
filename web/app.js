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

  render(snap, alpha, modeLabel, emptyMessage) {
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

      // Subtle indicator arrow above local player's tank in online/multiplayer matches
      if (snap.your_slot !== null && snap.your_slot !== undefined && t.id === snap.your_slot && tanks.length > 2) {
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

    // 12. Standard bullets (smoothly interpolated)
    if (Array.isArray(snap.bullets)) {
      for (const b of snap.bullets) {
        const px = b.px !== undefined ? Number(b.px) : Number(b.x);
        const py = b.py !== undefined ? Number(b.py) : Number(b.y);
        const x = Number(b.x);
        const y = Number(b.y);
        const jumped = Math.hypot(x - px, y - py) > teleportLimit;
        const ix = jumped ? x : lerp(px, x, alpha);
        const iy = jumped ? y : lerp(py, y, alpha);
        this.sprites.drawBullet(ctx, ox, oy, ix, iy, unit, viewScale);
      }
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

    // 16. Minimalist corner round badge inside stage
    if (modeLabel) {
      ctx.save();
      ctx.font = '700 11px ui-monospace, Consolas, monospace';
      ctx.fillStyle = 'rgba(0,0,0,0.45)';
      ctx.textAlign = 'left';
      ctx.fillText(`R${snap.round || 1} · T${snap.tick || 0} · ${modeLabel}`, 10, 18);
      ctx.restore();
    }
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
    this.renderer = new Renderer4399(this.dom.canvas, this.sprites, this.vfx);
    this.input = new InputController(this.dom, this.audio);

    // App mode: 'local' (0), 'online' (1), 'replay' (2)
    this.activeTab = 'local';
    this.localPreset = '1p_laika';
    this.latestSnap = null;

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

    this._initDefaults();
    this._bindUiEvents();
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
      btnWeaponDrawer: byId('btnWeaponDrawer'),
      weaponDrawer: byId('weaponDrawer'),
      pacingSelect: byId('pacingSelect'),
      fpsReadout: byId('fpsReadout'),
      tpsReadout: byId('tpsReadout'),
      rttWrap: byId('rttWrap'),
      rttReadout: byId('rttReadout'),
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
      replayTickText: byId('replayTickText'),
      replayScrubber: byId('replayScrubber'),
      killMarkers: byId('killMarkers'),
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

    // Load original 4399 sprites + 30 sounds + WASM core in parallel
    const [wasmResult] = await Promise.allSettled([
      this.wasm.load('./tank_wasm.wasm'),
      this.sprites.init(),
      this.audio.init(),
    ]);

    if (wasmResult.status === 'fulfilled') {
      this.dom.wasmStatusBanner.classList.add('hidden');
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
        this.audio.resetSequence();
        this._refreshSnapshot(0);
      }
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
    this.dom.replayFileInput.addEventListener('change', (e) => {
      const file = e.target.files?.[0];
      if (file) this.loadReplayFile(file);
      e.target.value = '';
    });

    this.dom.btnReplayPlay.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      if (this.replayInfo?.loaded && !this.replayInfo.takeover) {
        this.replayPlaying = !this.replayPlaying;
        this._updateReplayUi();
      }
    });

    this.dom.btnReplayStepBack.addEventListener('click', () => {
      if (!this.replayInfo?.loaded || this.replayInfo.takeover) return;
      this.replayPlaying = false;
      const target = Math.max(0, (this.replayInfo.current_tick || 0) - 1);
      this.wasm.replaySeek(target);
      this.vfx.reset();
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
    });

    this.dom.replayScrubber.addEventListener('input', () => {
      if (!this.replayInfo?.loaded || this.replayInfo.takeover) return;
      this.replayPlaying = false;
      const target = Number(this.dom.replayScrubber.value) || 0;
      this.wasm.replaySeek(target);
      this.vfx.reset();
      this.audio.resetSequence();
      this._syncReplayState();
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

    // Global hotkeys (R, F4, U, G, Backspace, Space in replay)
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
      } else if (e.code === 'KeyR' && this.activeTab === 'local' && this.wasm.ready) {
        this.wasm.localRestartRound();
        this.vfx.reset();
        this.audio.resetSequence();
        this._refreshSnapshot(0);
      } else if (e.code === 'KeyG' && this.activeTab === 'replay' && this.replayInfo?.loaded && !this.replayInfo.takeover) {
        e.preventDefault();
        this.triggerTakeover();
      } else if (e.code === 'Backspace' && this.activeTab === 'replay' && this.replayInfo?.takeover) {
        e.preventDefault();
        this.cancelTakeover();
      } else if (e.code === 'Space' && this.activeTab === 'replay' && this.replayInfo?.loaded && !this.replayInfo.takeover) {
        e.preventDefault();
        this.replayPlaying = !this.replayPlaying;
        this._updateReplayUi();
      }
    });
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
    this.audio.resetSequence();
    this.lastScoreKey = '';

    if (this.wasm.ready) {
      const modeId = tab === 'local' ? 0 : tab === 'online' ? 1 : 2;
      this._refreshSnapshot(modeId);
    }
  }

  // ---- Tab 1: Local 4399 Play ----
  startLocalPreset(preset) {
    this.localPreset = preset;
    for (const btn of this.dom.presetBtns) {
      btn.classList.toggle('selected-preset', btn.dataset.preset === preset);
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

  // ---- Tab 3: Replay Workshop & Endgame Takeover ----
  async loadReplayFile(file) {
    if (!this.wasm.ready) return;
    try {
      const buf = await file.arrayBuffer();
      const ok = this.wasm.replayLoad(new Uint8Array(buf));
      if (!ok) {
        this.dom.replayMetaText.textContent = `无法解析录像文件: ${file.name}`;
        return;
      }
      this.replayPlaying = false;
      this.logicAccumMs = 0;
      this.vfx.reset();
      this.audio.resetSequence();
      this._syncReplayState();
      this._populateReplaySlotsAndMarkers(file.name);
    } catch (err) {
      this.dom.replayMetaText.textContent = `读取失败: ${err.message}`;
    }
  }

  _populateReplaySlotsAndMarkers(fileName) {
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
      mark.title = `击毁时刻: tick ${tick}`;
      this.dom.killMarkers.appendChild(mark);
    }

    this.dom.replayMetaText.textContent = `${fileName} · ${count}辆坦克 · ${kills.length}次击毁`;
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

    const key =
      tanks
        .map((t) => `${t.id}:${t.score}:${t.alive ? 1 : 0}:${t.weapon}:${names[t.id] || ''}`)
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
        if (wKey === 'mine' && t.mines_left !== undefined) wText += ` (${t.mines_left})`;
        if (!t.alive) wText = '已击毁';
        wp.textContent = wText;

        info.appendChild(nm);
        info.appendChild(wp);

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
            ? '点击“打开 .ttrep 录像”或直接将 .ttrep 文件拖入此处'
            : '正在初始化 Pure 4399 战场...';

      this.renderer.render(this.latestSnap, alpha, modeLabel, emptyMsg);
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
