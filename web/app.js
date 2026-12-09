// Pure 4399 v4.0 Web & Mobile Client Runtime
// Supports: Local 4399 Play | Online Multiplayer (Desktop-interoperable) | Replay Workshop + Endgame Takeover
// Render Pacing: Auto (Native 60/90/120/144Hz) | 120Hz | 90Hz | 60Hz | 25Hz Native

import {
  Sprites4399,
  getTeamColors,
  normalizeProjectileKey,
} from './sprites4399.js';
import { Audio4399 } from './js/audio.js';
import { Vfx4399 } from './vfx4399.js';
import {
  SpectatorOverlay,
  Renderer4399,
  HudController,
  IS_MOBILE_DEVICE,
  clamp,
  getTankDisplayName,
  truncateLabel,
} from './js/hud_renderer.js';
import { ModManager } from './js/mods.js';
import { MouseControl4399 } from './js/mouse_control.js';

const STEP_MS = 40.0; // Authentic 4399 25Hz fixed simulation tick
const PACING_ORDER = ['auto', '120', '90', '60', '25'];
const LABEL_MODE_ORDER = ['translucent', 'compact', 'hidden'];
const LABEL_MODE_NAMES = {
  translucent: '透标',
  compact: '精简',
  hidden: '关',
};
const TEXT_ENCODER = new TextEncoder();
const TEXT_DECODER = new TextDecoder('utf-8');

// TankInput 5-key bitmask (matches tank_core / tank_wasm contract)
const BIT_FWD = 1;
const BIT_BACK = 2;
const BIT_LEFT = 4;
const BIT_RIGHT = 8;
const BIT_FIRE = 16;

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

function formatDurationTicks(ticks) {
  const totalSec = Math.max(0, Number(ticks) || 0) / 25.0;
  if (totalSec < 60) {
    return `${totalSec.toFixed(1)}s`;
  }
  const mins = Math.floor(totalSec / 60);
  const rem = Math.floor(totalSec % 60);
  return `${mins}:${String(rem).padStart(2, '0')}`;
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

  localStep3p(p0Byte, p1Byte, p2Byte) {
    if (this.has('local_step_3p')) {
      return this.exports.local_step_3p(p0Byte & 0xff, p1Byte & 0xff, p2Byte & 0xff);
    }
    return this.localStep(p0Byte, p1Byte);
  }

  localSetMouseAim(slot, mode, x, y) {
    if (!this.has('local_set_mouse_aim')) return 0;
    return this.exports.local_set_mouse_aim(slot >>> 0, mode >>> 0, Number(x) || 0, Number(y) || 0);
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

  localSetTeams(teamIds) {
    if (!this.has('local_set_teams')) return 0;
    const bytes = new Uint8Array(Array.isArray(teamIds) ? teamIds.map((v) => Number(v) & 0xff) : []);
    return this._withBytes(bytes, (ptr, len) => this.exports.local_set_teams(ptr, len));
  }

  localSpawnCrate() {
    if (!this.has('local_spawn_crate')) return 0;
    return this.exports.local_spawn_crate();
  }

  localTakeFinishedReplay() {
    if (!this.has('local_take_finished_replay')) return null;
    const len = this.exports.local_take_finished_replay();
    return len > 0 ? this._readOutBytes(len) : null;
  }

  localFlushReplay() {
    if (!this.has('local_flush_replay')) return null;
    const len = this.exports.local_flush_replay();
    return len > 0 ? this._readOutBytes(len) : null;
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

  netEncodeHostSetTeams(teamIds) {
    if (!this.has('net_encode_host_set_teams')) return new Uint8Array(0);
    const bytes = new Uint8Array(Array.isArray(teamIds) ? teamIds.slice(0, 8).map((v) => Number(v) & 0xff) : []);
    return this._withBytes(bytes, (ptr, len) => {
      const outLen = this.exports.net_encode_host_set_teams(ptr, len);
      return this._readOutBytes(outLen);
    });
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

  netEncodeInputMouse(inputByte, mode, x, y) {
    if (this.has('net_encode_input_mouse')) {
      return this._readOutBytes(
        this.exports.net_encode_input_mouse(inputByte & 0xff, mode >>> 0, Number(x) || 0, Number(y) || 0)
      );
    }
    return this.netEncodeInput(inputByte);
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

  replaySetMouseAim(mode, x, y) {
    if (!this.has('replay_set_mouse_aim')) return 0;
    return this.exports.replay_set_mouse_aim(mode >>> 0, Number(x) || 0, Number(y) || 0);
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
    this.hud = new HudController(this.dom, this.sprites);
    this.mods = new ModManager({
      sprites: this.sprites,
      audio: this.audio,
      vfx: this.vfx,
      onBotsUpdated: (communityBots) => this._mergeCommunityBots(communityBots),
      onCatalogUpdated: (catalog, active) => this._renderModsUi(catalog, active),
      onToast: (msg, style, ms) => this.showToast(msg, style, ms),
    });
    this.input = new InputController(
      this.dom,
      this.audio,
      (msg, style, ms) => this.showToast(msg, style, ms),
      () => this.closeMenu()
    );
    this.mouse = new MouseControl4399(this.dom.canvas, {
      isModalOpen: () => this.menuOpen,
      getLayout: () => this.renderer.lastLayout || null,
    });

    // Active gameplay engine mode: 'local' (0), 'online' (1), 'replay' (2)
    this.activeTab = 'local';
    // Floating modal state (independent of activeTab so opening/browsing menu never squishes or resets canvas!)
    this.menuOpen = false;
    this.menuTab = 'room';
    this.roomSubMode = 'local'; // 'local' (单机/AI开房) | 'online' (好友联机房)

    this.localPreset = '1p_laika';
    this.localBrawlMode = false;
    this.latestSnap = null;

    // Unified Room Builder (2-8P free teams / FFA / 1v1) state
    this.botCatalog = DEFAULT_BOT_CATALOG.map((b) => ({ ...b }));
    this.multiBotSlots = [0]; // Default 1v1: P1 vs Laika
    this.multiSeatTeams = [-1, -1]; // -1 = independent (FFA), 0..7 = Team 1..8
    this.netSeatTeams = [];
    this.multiBrawlMode = false;
    this.multiLargeMaze = false;
    this.pendingDuel = null;
    this.activeDuelBotName = null;
    this.toastTimer = null;
    this._landscapeEnteredFullscreen = false;
    this._nativeLandscapeLocked = false;

    // Spectator Overlay (L Labels: translucent -> compact -> hidden)
    this.labelMode = 'hidden';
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

    // Community bots discovered from /api/mods
    this.communityBots = [];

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
      btnLocalRestart: byId('btnLocalRestart'),
      btnToggleLabels: byId('btnToggleLabels'),
      btnMute: byId('btnMute'),
      btnRotateLandscape: byId('btnRotateLandscape'),
      btnFullscreen: byId('btnFullscreen'),
      telemetryPill: byId('telemetryPill'),
      fpsReadout: byId('fpsReadout'),
      tpsReadout: byId('tpsReadout'),
      rttWrap: byId('rttWrap'),
      rttReadout: byId('rttReadout'),
      // Floating Menu Modal (3 unified tabs: room / workshop / controls)
      menuModal: byId('menuModal'),
      menuBackdrop: byId('menuBackdrop'),
      btnCloseMenu: byId('btnCloseMenu'),
      tabBtns: Array.from(document.querySelectorAll('.tab-btn')),
      panelRoom: byId('panelRoom'),
      panelWorkshop: byId('panelWorkshop'),
      panelControls: byId('panelControls'),
      // Room sub-mode switcher
      btnRoomSubLocal: byId('btnRoomSubLocal'),
      btnRoomSubOnline: byId('btnRoomSubOnline'),
      roomLocalPane: byId('roomLocalPane'),
      roomOnlinePane: byId('roomOnlinePane'),
      // Workshop -> Mods controls
      btnRefreshMods: byId('btnRefreshMods'),
      modSkinSelect: byId('modSkinSelect'),
      modSkinDesc: byId('modSkinDesc'),
      modSoundSelect: byId('modSoundSelect'),
      modSoundDesc: byId('modSoundDesc'),
      modVfxSelect: byId('modVfxSelect'),
      modVfxDesc: byId('modVfxDesc'),
      modBotList: byId('modBotList'),
      // Controls Tab (Mouse + Mobile Touch)
      btnMouseModeOff: byId('btnMouseModeOff'),
      btnMouseModeClassic: byId('btnMouseModeClassic'),
      btnMouseModeNew: byId('btnMouseModeNew'),
      mouseModeHint: byId('mouseModeHint'),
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
      // Unified Room Builder & Local Sandbox
      multiModeFfa: byId('multiModeFfa'),
      multiModeSplit2: byId('multiModeSplit2'),
      multiTemplateBtns: Array.from(document.querySelectorAll('[data-multi-template]')),
      multiSlotList: byId('multiSlotList'),
      btnMultiAddSlot: byId('btnMultiAddSlot'),
      multiBrawlMode: byId('multiBrawlMode'),
      multiLargeMaze: byId('multiLargeMaze'),
      btnStartMulti: byId('btnStartMulti'),
      multiStatusText: byId('multiStatusText'),
      presetBtns: Array.from(document.querySelectorAll('[data-preset]')),
      btnLocalSpawnCrate: byId('btnLocalSpawnCrate'),
      btnWeaponDrawer: byId('btnWeaponDrawer'),
      weaponDrawer: byId('weaponDrawer'),
      sandboxDrawerNote: byId('sandboxDrawerNote'),
      pacingSelect: byId('pacingSelect'),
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
      if (['room', 'online', 'replay', 'local', 'duel', 'mods', 'workshop', 'controls', 'touch'].includes(tab)) {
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
    this._syncSandboxDrawerUi();
    this._syncMouseToggleButton();
    const body = this.dom.menuModal?.querySelector('.menu-body');
    if (body) body.scrollTop = 0;
  }

  closeMenu() {
    this.menuOpen = false;
    this.dom.menuModal?.classList.add('hidden');
  }

  setRoomSubMode(sub) {
    const mode = sub === 'online' ? 'online' : 'local';
    this.roomSubMode = mode;
    if (this.dom.btnRoomSubLocal) {
      this.dom.btnRoomSubLocal.classList.toggle('selected-preset', mode === 'local');
      this.dom.btnRoomSubLocal.setAttribute('aria-pressed', String(mode === 'local'));
    }
    if (this.dom.btnRoomSubOnline) {
      this.dom.btnRoomSubOnline.classList.toggle('selected-preset', mode === 'online');
      this.dom.btnRoomSubOnline.setAttribute('aria-pressed', String(mode === 'online'));
    }
    this.dom.roomLocalPane?.classList.toggle('hidden', mode !== 'local');
    this.dom.roomOnlinePane?.classList.toggle('hidden', mode !== 'online');
  }

  setMenuTab(tab) {
    let valid = tab;
    if (tab === 'duel' || tab === 'local') {
      valid = 'room';
      this.setRoomSubMode('local');
    } else if (tab === 'online') {
      valid = 'room';
      this.setRoomSubMode('online');
    } else if (tab === 'replay' || tab === 'mods') {
      valid = 'workshop';
    } else if (tab === 'touch') {
      valid = 'controls';
    }
    if (!['room', 'workshop', 'controls'].includes(valid)) {
      valid = 'room';
    }
    this.menuTab = valid;
    for (const btn of this.dom.tabBtns) {
      const active = btn.dataset.tab === valid;
      btn.classList.toggle('active', active);
      btn.setAttribute('aria-selected', String(active));
    }
    this.dom.panelRoom?.classList.toggle('active', valid === 'room');
    this.dom.panelWorkshop?.classList.toggle('active', valid === 'workshop');
    this.dom.panelControls?.classList.toggle('active', valid === 'controls');
    if (valid === 'workshop') {
      this.fetchCuratedReplays(false);
    }
    if (valid === 'room') {
      this.setRoomSubMode(this.roomSubMode);
      this._syncSandboxDrawerUi();
    } else if (valid === 'controls') {
      this._syncMouseToggleButton();
    }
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
      this._mergeCommunityBots(this.communityBots);
    } catch (_) {
      // Keep built-in fallback catalog seamlessly
    }
  }

  _mergeCommunityBots(communityBots = []) {
    this.communityBots = Array.isArray(communityBots) ? communityBots : [];
    const existingKinds = new Set(this.botCatalog.map((b) => Number(b.kind)));
    const existingIds = new Set(this.botCatalog.map((b) => String(b.id || '').toLowerCase()));
    const merged = this.botCatalog.slice();
    for (const cb of this.communityBots) {
      if (!cb || cb.builtin) continue;
      const k = Number(cb.kind);
      const idLow = String(cb.id || '').toLowerCase();
      if (!Number.isFinite(k) || existingKinds.has(k) || existingIds.has(idLow)) continue;
      existingKinds.add(k);
      existingIds.add(idLow);
      merged.push({
        kind: k,
        id: cb.id || `bot_${k}`,
        name: cb.name || cb.id || `Community Bot ${k}`,
        title: cb.author ? `社区 Bot · ${cb.author}` : '社区 Bot',
        desc: cb.description || '来自 mods/bots/ 的社区扩展机器人',
        badge: cb.available === false ? '未就绪' : '社区 Mod',
        available: cb.available !== false,
        community: true,
      });
    }
    this.botCatalog = merged;
    this._renderBotCatalog();
  }

  _renderModsUi(catalog, active) {
    if (!catalog) return;

    const fillSelect = (sel, items, selectedId, descEl) => {
      if (!sel) return;
      const frag = document.createDocumentFragment();
      for (const item of items) {
        const opt = document.createElement('option');
        opt.value = item.id;
        const suffix = item.builtin ? ' (内置)' : '';
        opt.textContent = `${item.name || item.id}${suffix}`;
        frag.appendChild(opt);
      }
      sel.replaceChildren(frag);
      sel.value = selectedId || items[0]?.id || '';

      if (descEl) {
        const found = items.find((x) => x.id === sel.value);
        if (found) {
          const meta = [found.description, found.author ? `作者: ${found.author}` : '', found.version ? `v${found.version}` : '']
            .filter(Boolean)
            .join(' · ');
          descEl.textContent = meta || found.name;
        }
      }
    };

    fillSelect(this.dom.modSkinSelect, catalog.skins || [], active?.skinId, this.dom.modSkinDesc);
    fillSelect(this.dom.modSoundSelect, catalog.sounds || [], active?.soundId, this.dom.modSoundDesc);
    fillSelect(this.dom.modVfxSelect, catalog.vfx || [], active?.vfxId, this.dom.modVfxDesc);

    if (this.dom.modBotList) {
      const bots = Array.isArray(catalog.bots) ? catalog.bots : [];
      if (bots.length === 0) {
        const empty = document.createElement('span');
        empty.className = 'curated-empty';
        empty.textContent = this.mods.serverAvailable
          ? '未发现社区 Bot（可将 bot.json + 脚本放入 mods/bots/<id>/ 后点刷新）'
          : '离线模式：连接 tank_server 后可扫描 mods/bots/ 社区机器人';
        this.dom.modBotList.replaceChildren(empty);
      } else {
        const frag = document.createDocumentFragment();
        for (const bot of bots) {
          const chip = document.createElement('div');
          chip.className =
            'mod-bot-chip' +
            (!bot.builtin ? ' community' : '') +
            (bot.available === false ? ' unavailable' : '');
          chip.setAttribute('role', 'listitem');
          chip.title = bot.description || `${bot.name} (kind=${bot.kind})`;

          const nm = document.createElement('span');
          nm.textContent = bot.name || bot.id;

          const state = document.createElement('span');
          state.className = 'mod-bot-state' + (bot.available === false ? ' off' : '');
          state.textContent = bot.available === false ? '未就绪' : bot.builtin ? '内置' : '社区';

          const meta = document.createElement('span');
          meta.className = 'mod-bot-meta';
          meta.textContent = `#${bot.kind}${bot.author ? ` · ${bot.author}` : ''}`;

          chip.appendChild(nm);
          chip.appendChild(state);
          chip.appendChild(meta);
          frag.appendChild(chip);
        }
        this.dom.modBotList.replaceChildren(frag);
      }
    }
  }

  _renderBotCatalog() {
    // Populate Online Lobby Bot selector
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

    this._renderMultiRoster();
  }

  _botEntryByKind(kind) {
    return this.botCatalog.find((b) => b.kind === kind) || this.botCatalog[0] || DEFAULT_BOT_CATALOG[0];
  }

  _teamChoiceMeta(teamChoice) {
    const names = ['红队', '蓝队', '绿队', '金队', '紫队', '青队', '粉队', '碧队'];
    const t = Number(teamChoice);
    if (!Number.isFinite(t) || t < 0) return { label: '独立', teamId: null };
    const idx = Math.floor(t) % names.length;
    return { label: names[idx], teamId: idx };
  }

  _syncMultiSeatTeamsLength() {
    const total = 1 + this.multiBotSlots.length;
    if (!Array.isArray(this.multiSeatTeams)) this.multiSeatTeams = [];
    while (this.multiSeatTeams.length < total) this.multiSeatTeams.push(-1);
    if (this.multiSeatTeams.length > total) this.multiSeatTeams = this.multiSeatTeams.slice(0, total);
  }

  _resolveTeamAssignment(rawChoices) {
    const total = rawChoices.length;
    // Map explicit teams (0..7) directly; assign each independent (-1) seat a unique team ID >= 8.
    const raw = [];
    let nextSolo = 8;
    for (let i = 0; i < total; i++) {
      const c = Number(rawChoices[i]);
      if (Number.isFinite(c) && c >= 0) {
        raw.push(Math.floor(c) % 8);
      } else {
        raw.push(nextSolo++);
      }
    }
    const counts = new Map();
    for (const id of raw) counts.set(id, (counts.get(id) || 0) + 1);
    const distinctCount = counts.size;
    if (distinctCount < 2) {
      return { valid: false, isTeamMode: false, teamsPayload: [], distinctCount, summary: '至少需要 2 个不同阵营' };
    }
    // Check if every tank is alone (pure FFA) AND no explicit team color was assigned
    const hasGroupedTeam = [...counts.values()].some((c) => c > 1);
    const hasExplicitColor = rawChoices.some((c) => Number.isFinite(Number(c)) && Number(c) >= 0);
    if (!hasGroupedTeam && !hasExplicitColor) {
      return { valid: true, isTeamMode: false, teamsPayload: [], distinctCount, summary: `${total}人自由混战` };
    }
    // Remap solo IDs cleanly into unused 0..7 slots (or sequential) while preserving chosen team color IDs 0..7!
    const used = new Set(raw.filter((id) => id < 8));
    let nextFree = 0;
    const teamsPayload = raw.map((id) => {
      if (id < 8) return id;
      while (used.has(nextFree) && nextFree < 250) nextFree++;
      used.add(nextFree);
      return nextFree++;
    });
    const groupSizes = [...counts.values()].sort((a, b) => b - a);
    const shape = groupSizes.join('v');
    return {
      valid: true,
      isTeamMode: hasGroupedTeam,
      teamsPayload: hasGroupedTeam ? teamsPayload : [],
      distinctCount,
      summary: hasGroupedTeam ? `${shape} 自由编队 (${distinctCount}队)` : `${total}人自由混战`,
    };
  }

  _createTeamSelect(currentChoice, ariaLabel, onChange) {
    const sel = document.createElement('select');
    sel.className = 'arcade-select multi-team-select';
    sel.style.padding = '2px 6px';
    sel.style.fontSize = '12px';
    sel.style.minWidth = '72px';
    sel.setAttribute('aria-label', ariaLabel);
    const opts = [
      { value: -1, text: '独立(混战)' },
      { value: 0, text: '红队' },
      { value: 1, text: '蓝队' },
      { value: 2, text: '绿队' },
      { value: 3, text: '金队' },
      { value: 4, text: '紫队' },
      { value: 5, text: '青队' },
      { value: 6, text: '粉队' },
      { value: 7, text: '碧队' },
    ];
    for (const o of opts) {
      const el = document.createElement('option');
      el.value = String(o.value);
      el.textContent = o.text;
      if (Number(currentChoice) === o.value) el.selected = true;
      sel.appendChild(el);
    }
    sel.addEventListener('change', () => {
      onChange(Number(sel.value));
      sel.blur();
    });
    return sel;
  }

  _renderMultiRoster() {
    const container = this.dom.multiSlotList;
    if (!container) return;

    if (this.multiBotSlots.length < 1) this.multiBotSlots = [0];
    if (this.multiBotSlots.length > 7) this.multiBotSlots = this.multiBotSlots.slice(0, 7);
    this._syncMultiSeatTeamsLength();

    const totalTanks = 1 + this.multiBotSlots.length;
    const aiMask = ((1 << totalTanks) - 1) & ~1;
    const frag = document.createDocumentFragment();

    // Slot 0: P1 (Human)
    const p1Choice = this.multiSeatTeams[0];
    const p1Meta = this._teamChoiceMeta(p1Choice);
    const p1Card = document.createElement('div');
    p1Card.className = 'multi-slot-card is-human';
    const p1Head = document.createElement('div');
    p1Head.className = 'multi-slot-head';
    const p1Title = document.createElement('span');
    p1Title.className = 'multi-slot-title';
    const p1Dot = document.createElement('span');
    p1Dot.className = 'multi-slot-dot';
    p1Dot.style.background = getTeamColors(0, aiMask, false, p1Meta.teamId, 'P1').badge;
    p1Title.appendChild(p1Dot);
    p1Title.appendChild(document.createTextNode('1号位 · P1'));
    const p1TeamSel = this._createTeamSelect(p1Choice, '1号位队伍选择', (val) => {
      this.multiSeatTeams[0] = val;
      this._renderMultiRoster();
    });
    p1Head.appendChild(p1Title);
    p1Head.appendChild(p1TeamSel);
    const p1Tag = document.createElement('div');
    p1Tag.className = 'multi-slot-human-tag';
    p1Tag.textContent = '玩家 (你 · WASD / 鼠标 / 摇杆)';
    p1Card.appendChild(p1Head);
    p1Card.appendChild(p1Tag);
    frag.appendChild(p1Card);

    // Slots 1..N: Configurable AI Bots (2..8 total)
    this.multiBotSlots.forEach((botKind, idx) => {
      const slot = idx + 1;
      const teamChoice = this.multiSeatTeams[slot];
      const tMeta = this._teamChoiceMeta(teamChoice);
      const botEntry = this._botEntryByKind(botKind);

      const card = document.createElement('div');
      card.className = 'multi-slot-card';

      const head = document.createElement('div');
      head.className = 'multi-slot-head';

      const title = document.createElement('span');
      title.className = 'multi-slot-title';
      const dot = document.createElement('span');
      dot.className = 'multi-slot-dot';
      dot.style.background = getTeamColors(slot, aiMask, false, tMeta.teamId, botEntry.name).badge;
      title.appendChild(dot);
      title.appendChild(document.createTextNode(`${slot + 1}号位`));

      const rightBox = document.createElement('span');
      rightBox.style.display = 'inline-flex';
      rightBox.style.alignItems = 'center';
      rightBox.style.gap = '4px';

      const teamSel = this._createTeamSelect(teamChoice, `${slot + 1}号位队伍选择`, (val) => {
        this.multiSeatTeams[slot] = val;
        this._renderMultiRoster();
      });
      rightBox.appendChild(teamSel);

      if (this.multiBotSlots.length > 1) {
        const rmBtn = document.createElement('button');
        rmBtn.type = 'button';
        rmBtn.className = 'multi-slot-remove';
        rmBtn.title = '移除此席位';
        rmBtn.textContent = '×';
        rmBtn.addEventListener('click', () => {
          this.audio.playUiClick();
          this.multiBotSlots.splice(idx, 1);
          this.multiSeatTeams.splice(slot, 1);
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
        this._renderMultiRoster();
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
    this._syncMultiSeatTeamsLength();
    const teamInfo = this._resolveTeamAssignment(this.multiSeatTeams);
    if (this.dom.multiModeFfa) {
      const allSolo = this.multiSeatTeams.every((v) => v < 0);
      this.dom.multiModeFfa.classList.toggle('selected-preset', allSolo);
    }
    if (this.dom.multiModeSplit2) {
      this.dom.multiModeSplit2.classList.toggle('selected-preset', teamInfo.isTeamMode && teamInfo.distinctCount === 2);
    }
    if (this.dom.btnMultiAddSlot) {
      const canAdd = this.multiBotSlots.length < 7;
      this.dom.btnMultiAddSlot.classList.remove('hidden');
      this.dom.btnMultiAddSlot.disabled = !canAdd;
      this.dom.btnMultiAddSlot.textContent = canAdd
        ? `+ 添加席位 (${1 + this.multiBotSlots.length}/8)`
        : '已达最大 8 人';
    }
    if (this.dom.multiBrawlMode) {
      this.dom.multiBrawlMode.checked = Boolean(this.multiBrawlMode);
    }
    if (this.dom.multiLargeMaze) {
      this.dom.multiLargeMaze.checked = Boolean(this.multiLargeMaze);
    }
    if (this.dom.multiStatusText) {
      const total = 1 + this.multiBotSlots.length;
      const allLaikaLocal = this.multiBotSlots.every((k) => k === 0) && total <= 8;
      const extras = [];
      if (this.multiBrawlMode) extras.push('多刷道具');
      if (this.multiLargeMaze) extras.push('10×7大迷宫');
      extras.push(allLaikaLocal ? '本地秒开' : '联机AI房');
      this.dom.multiStatusText.textContent = `${total}人 · ${teamInfo.summary} · ${extras.join(' · ')}`;
    }
  }

  applyMultiTemplate(tpl) {
    if (tpl === 'duel_laika') {
      this.multiBotSlots = [0]; // 1v1 P1 vs Laika
      this.multiSeatTeams = [-1, -1];
      this.multiLargeMaze = false;
    } else if (tpl === 'team1v2_elite') {
      this.multiBotSlots = [1, 2]; // P1(红) vs Master+Sniper(蓝)
      this.multiSeatTeams = [0, 1, 1];
      this.multiLargeMaze = false;
    } else if (tpl === 'team2v2_elite') {
      this.multiBotSlots = [1, 2, 4]; // P1+Master(红) vs Sniper+Trapper(蓝)
      this.multiSeatTeams = [0, 0, 1, 1];
      this.multiLargeMaze = true;
    } else if (tpl === 'team3v3_laika') {
      this.multiBotSlots = [0, 0, 0, 0, 0]; // 3v3 全 Laika 本地秒开
      this.multiSeatTeams = [0, 0, 0, 1, 1, 1];
      this.multiLargeMaze = true;
    } else if (tpl === 'ffa4_allstar') {
      this.multiBotSlots = [1, 2, 3]; // Master4399 + Sniper + Rusher 混战
      this.multiSeatTeams = [-1, -1, -1, -1];
      this.multiLargeMaze = true;
    }
    this._renderMultiRoster();
  }

  startCustomMultiMatch() {
    if (!this.wasm.ready) {
      this.showToast('WASM 核心尚未加载完成', 'warn');
      return;
    }
    const botKinds = this.multiBotSlots.slice(0, 7);
    if (botKinds.length === 0) botKinds.push(0);
    this._syncMultiSeatTeamsLength();

    const teamInfo = this._resolveTeamAssignment(this.multiSeatTeams);
    if (!teamInfo.valid) {
      this.showToast('至少需要 2 个不同阵营才能开局（不能全员同队）', 'warn', 2600);
      return;
    }

    const totalTanks = 1 + botKinds.length;
    const brawl = Boolean(this.multiBrawlMode);
    const largeMaze = totalTanks >= 5 ? true : Boolean(this.multiLargeMaze);
    const allLaikaLocal = botKinds.every((k) => k === 0) && totalTanks <= 8;

    if (allLaikaLocal) {
      // Zero-latency local WASM match (2-8P, arbitrary teams or FFA)!
      this._clearPendingDuel();
      if (this.netConnected) this.disconnectOnline();
      this.activeDuelBotName = null;
      this.localBrawlMode = brawl;
      this._syncBrawlButton();
      this.wasm.localSetBrawl(brawl ? 1 : 0);
      this.switchTab('local');
      this.localPreset = teamInfo.isTeamMode
        ? 'custom_teams'
        : totalTanks >= 4
          ? '4p_large'
          : totalTanks === 3
            ? '1p_2laika'
            : '1p_laika';
      const aiMask = ((1 << totalTanks) - 1) & ~1;
      this.wasm.localNewConfigured(randomSeedBigInt(), totalTanks, aiMask, largeMaze ? 1 : 0, 0);
      this.wasm.localSetTeams(teamInfo.teamsPayload);
      this._drainLocalReplays(`local_${this.localPreset || 'custom'}_prev`);
      this.logicAccumMs = 0;
      this.vfx.reset();
      this.spectator.clearAll();
      this.audio.resetSequence();
      this.hud.reset();
      this.renderer.resetArenaCache();
      if (!this.labelsManualOverride) {
        this.labelMode = totalTanks > 2 || brawl || teamInfo.isTeamMode ? 'translucent' : 'hidden';
        this._syncOverlayButtons();
      }
      this._refreshSnapshot(0);
      this.closeMenu();
      this.showToast(
        `开始本地对局：${totalTanks}人 · ${teamInfo.summary}${brawl ? ' · 多刷道具' : ''}`,
        'ok',
        1800
      );
      return;
    }

    // Server-powered custom multi-bot room (2-8P, arbitrary teams or FFA)
    const botNames = botKinds.map((k) => this._botEntryByKind(k).name);
    const summaryName = `${totalTanks}P ${teamInfo.summary}`;
    const randHex = Math.floor(Math.random() * 0xffff)
      .toString(16)
      .padStart(4, '0');
    const roomId = `${teamInfo.isTeamMode ? 'team' : 'ffa'}${totalTanks}_${randHex}`;
    const proto = location.protocol === 'https:' ? 'wss' : 'ws';
    const wsUrl =
      (this.dom.netWsUrl?.value || '').trim() ||
      (location.host ? `${proto}://${location.host}/ws` : 'ws://127.0.0.1:11111/ws');

    this._clearPendingDuel();
    this.dom.netWsUrl.value = wsUrl;
    this.dom.netRoomId.value = roomId;
    this.dom.netRole.value = '0';
    this.activeDuelBotName = `${summaryName} (${botNames.join('+')})`;
    this.pendingDuel = {
      botKinds,
      maxTanks: totalTanks,
      team2v2: false,
      customTeams: teamInfo.teamsPayload,
      name: summaryName,
      brawl,
      largeMaze,
      stage: 'connecting',
      startTimer: null,
    };

    this.switchTab('online');
    this.closeMenu();
    this.showToast(totalTanks === 2 ? `正在召唤 ${summaryName}...` : `正在组建 ${summaryName}...`, '', 4000);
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
        this.renderer.resetArenaCache();
        this.replayPlaying = true;
        this._syncReplayState();
      }
      return;
    }
    this.wasm.localRestartRound();
    this._drainLocalReplays(`local_${this.localPreset || 'round'}_restart`);
    this._localRoundKills = [];
    this.vfx.reset();
    this.spectator.clearAll();
    this.audio.resetSequence();
    this.renderer.resetArenaCache();
    this._refreshSnapshot(0);
  }

  async start() {
    // Unlock audio on first pointer interaction anywhere
    const unlockOnce = () => this.audio.unlock();
    window.addEventListener('pointerdown', unlockOnce, { passive: true });
    window.addEventListener('click', unlockOnce, { passive: true });
    window.addEventListener('beforeunload', () => {
      this._flushLocalReplaysOnUnload();
    });

    // Load original 4399 sprites + 30 sounds + WASM core + Bot Catalog + Curated Replays + Mods in parallel
    this.fetchBotCatalog();
    this.fetchCuratedReplays();
    this._retryPendingLocalReplays();
    const modsPromise = this.mods.refreshMods(true);
    const [wasmResult] = await Promise.allSettled([
      this.wasm.load('./tank_wasm.wasm'),
      this.sprites.init(),
      this.audio.init(),
      modsPromise,
    ]);

    if (wasmResult.status === 'fulfilled') {
      this.dom.wasmStatusBanner.classList.add('hidden');
      if (this.localBrawlMode) {
        this.wasm.localSetBrawl(1);
      }
      this.startLocalPreset('1p_laika');
      // Restore saved community skins/sounds/vfx from localStorage after core boot
      this.mods.restoreSavedSelections().catch(() => {});
      if (this.initialUrlTab === 'online') {
        this.switchTab('online');
        this.openMenu('online');
      } else if (this.initialUrlTab) {
        this.openMenu(this.initialUrlTab);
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

    // Room sub-mode switcher (Local/AI Room vs Online Lobby)
    this.dom.btnRoomSubLocal?.addEventListener('click', () => {
      this.audio.playUiClick();
      this.setRoomSubMode('local');
    });

    this.dom.btnRoomSubOnline?.addEventListener('click', () => {
      this.audio.playUiClick();
      this.setRoomSubMode('online');
    });

    // Unified Room Builder controls (2-8P free team assignment)
    this.dom.multiModeFfa?.addEventListener('click', () => {
      this.audio.playUiClick();
      this._syncMultiSeatTeamsLength();
      this.multiSeatTeams = this.multiSeatTeams.map(() => -1);
      this._renderMultiRoster();
    });

    this.dom.multiModeSplit2?.addEventListener('click', () => {
      this.audio.playUiClick();
      this._syncMultiSeatTeamsLength();
      const half = Math.ceil(this.multiSeatTeams.length / 2);
      this.multiSeatTeams = this.multiSeatTeams.map((_, i) => (i < half ? 0 : 1));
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
      if (this.multiBotSlots.length < 7) {
        // Cycle through distinct elite bots as default when adding a slot
        const nextKind = ((this.multiBotSlots.length) % 4) + 1;
        this.multiBotSlots.push(nextKind);
        this.multiSeatTeams.push(-1);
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

    // Authentic 4399 Mouse Control selector inside Controls Tab
    this._syncMouseToggleButton();
    this.dom.btnMouseModeOff?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.mouse.setP1Enabled(false);
      this._syncMouseToggleButton();
      this.showToast('已关闭鼠标操控', '', 1600);
    });
    this.dom.btnMouseModeClassic?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.mouse.setControlStyle('classic');
      this.mouse.setP1Enabled(true);
      this._syncMouseToggleButton();
      this.showToast('4399 原版经典鼠标已开启（360°瞬转 · >60px直行 · 左键开火）', 'ok', 2200);
    });
    this.dom.btnMouseModeNew?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.mouse.setControlStyle('new');
      this.mouse.setP1Enabled(true);
      this._syncMouseToggleButton();
      this.showToast('4399 新版鼠标已开启（10°/tick · 120px智能倒车）', 'ok', 2200);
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
      this.renderer.resetArenaCache();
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

    this.dom.btnLocalSpawnCrate?.addEventListener('click', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.spawnLocalCrate();
    });

    this.dom.btnWeaponDrawer?.addEventListener('click', () => {
      this.audio.unlock();
      const hidden = this.dom.weaponDrawer.classList.toggle('hidden');
      this.dom.btnWeaponDrawer.textContent = hidden ? '武器/装备测试 ▾' : '武器/装备测试 ▴';
      if (!hidden) this._syncSandboxDrawerUi();
    });

    this.dom.weaponDrawer?.addEventListener('click', (e) => {
      const btn = e.target.closest('button');
      if (!btn || !this.wasm.ready) return;
      this.audio.unlock();
      this.audio.playUiClick();
      if (this.activeTab !== 'local') {
        this.showToast('武器/装备测试仅支持本地单机局（当前为联机/高阶AI房或回放）', 'warn', 2400);
        return;
      }
      if (btn.dataset.weapon !== undefined) {
        const wid = Number(btn.dataset.weapon);
        const ok = this.wasm.localSetWeapon(0, wid);
        if (ok) {
          this._refreshSnapshot(0);
          this._syncSandboxDrawerUi();
          this.showToast(`1P 已切换武器：${btn.textContent.trim()}`, 'ok', 1400);
        } else {
          this.showToast('当前 1P 未存活或正在换局，待复活后再试', 'warn', 1800);
        }
      } else if (btn.dataset.equip !== undefined) {
        const eid = Number(btn.dataset.equip);
        if (eid === 2) {
          // 蛮牛冲锋需普通弹槽位，切换前先切回普通弹确保点击 100% 生效
          this.wasm.localSetWeapon(0, 0);
        }
        const ok = this.wasm.localSetEquipment(0, eid);
        if (ok) {
          this._refreshSnapshot(0);
          this._syncSandboxDrawerUi();
          this.showToast(`1P 已切换装备：${btn.textContent.trim()}`, 'ok', 1400);
        } else {
          this.showToast('当前 1P 未存活或正在换局，待复活后再试', 'warn', 1800);
        }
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

    // Mods Tab bindings
    this.dom.btnRefreshMods?.addEventListener('click', async () => {
      this.audio.unlock();
      this.audio.playUiClick();
      const btn = this.dom.btnRefreshMods;
      btn.disabled = true;
      btn.textContent = '扫描中...';
      try {
        await this.mods.refreshMods(false);
        await this.fetchBotCatalog();
      } finally {
        btn.disabled = false;
        btn.textContent = '↻ 刷新扫描';
      }
    });

    this.dom.modSkinSelect?.addEventListener('change', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.mods.applySkinPack(this.dom.modSkinSelect.value).then(() => {
        this.hud.lastLaikaPose = '';
      });
      this.dom.modSkinSelect.blur();
    });

    this.dom.modSoundSelect?.addEventListener('change', () => {
      this.audio.unlock();
      this.mods.applySoundPack(this.dom.modSoundSelect.value).then(() => {
        this.audio.playUiClick();
      });
      this.dom.modSoundSelect.blur();
    });

    this.dom.modVfxSelect?.addEventListener('change', () => {
      this.audio.unlock();
      this.audio.playUiClick();
      this.mods.applyVfxPack(this.dom.modVfxSelect.value);
      this.dom.modVfxSelect.blur();
    });

    // Global hotkeys (R, F4, U, L, X, V, P, G, Backspace, Space in replay)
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
      } else if (e.code === 'KeyV') {
        if (!e.repeat) {
          e.preventDefault();
          this.sprites.enabled = !this.sprites.enabled;
          this.hud.lastLaikaPose = '';
          this.showToast(
            this.sprites.enabled ? '渲染模式：4399 原版贴图 (V)' : '渲染模式：纯矢量模式 (V)',
            '',
            1600
          );
        }
      } else if (e.code === 'KeyP') {
        if (!e.repeat) {
          e.preventDefault();
          this.renderer.showProbes = !this.renderer.showProbes;
          this.showToast(
            this.renderer.showProbes ? '碰撞探针 & 地雷触发圈：显示 (P)' : '碰撞探针 & 地雷触发圈：隐藏 (P)',
            '',
            1600
          );
        }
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

  _activeMouseSlot() {
    if (!this.mouse) return null;
    if (this.activeTab === 'local') {
      if (this.localPreset === '3p_local') return 2;
      if (this.localPreset !== '3laika' && this.mouse.p1Enabled) return 0;
      return null;
    }
    if (this.activeTab === 'online') {
      if (this.netConnected && this.netJoined && this.netYourSlot !== null && this.mouse.p1Enabled) {
        return this.netYourSlot;
      }
      return null;
    }
    if (this.activeTab === 'replay') {
      if (this.replayInfo?.loaded && this.replayInfo.takeover && this.mouse.p1Enabled) {
        return Number(this.replayInfo.takeover_slot) || 0;
      }
      return null;
    }
    return null;
  }

  _syncMouseToggleButton() {
    if (!this.mouse) return;
    const is3p = this.activeTab === 'local' && this.localPreset === '3p_local';
    const on = is3p ? true : Boolean(this.mouse.p1Enabled);
    const isNew = this.mouse.controlStyle === 'new';
    const mode = !on ? 'off' : isNew ? 'new' : 'classic';
    if (this.dom.btnMouseModeOff) {
      this.dom.btnMouseModeOff.disabled = is3p;
      this.dom.btnMouseModeOff.classList.toggle('selected-preset', mode === 'off');
      this.dom.btnMouseModeOff.setAttribute('aria-pressed', String(mode === 'off'));
    }
    if (this.dom.btnMouseModeClassic) {
      this.dom.btnMouseModeClassic.classList.toggle('selected-preset', mode === 'classic');
      this.dom.btnMouseModeClassic.setAttribute('aria-pressed', String(mode === 'classic'));
    }
    if (this.dom.btnMouseModeNew) {
      this.dom.btnMouseModeNew.classList.toggle('selected-preset', mode === 'new');
      this.dom.btnMouseModeNew.setAttribute('aria-pressed', String(mode === 'new'));
    }
    if (this.dom.mouseModeHint) {
      this.dom.mouseModeHint.textContent = is3p
        ? '当前为三人同屏，鼠标固定操控 P3（可切换 4399 经典瞬转 / 新版智能倒车）'
        : '经典瞬转：360°瞬间对准光标、距离 >60px 前进、左键开火、遥控导弹瞬转；新版：10°/tick 转向 + 120px 内智能倒车';
    }
  }

  _syncSandboxDrawerUi() {
    const drawer = this.dom.weaponDrawer;
    if (!drawer) return;
    const isLocal = this.activeTab === 'local';
    drawer.classList.toggle('sandbox-disabled', !isLocal);
    this.dom.sandboxDrawerNote?.classList.toggle('hidden', isLocal);
    const p1 = isLocal ? this.latestSnap?.tanks?.[0] : null;
    const p1Eq = isLocal
      ? (Array.isArray(this.latestSnap?.equipment)
          ? this.latestSnap.equipment.find((eq) => Number(eq.owner) === 0)
          : null)
      : null;
    const curWeapon = String(p1?.weapon || 'bullet').toLowerCase();
    const curEquip = String(p1Eq?.kind || '').toLowerCase();
    const weaponMap = {
      0: 'bullet',
      1: 'laser',
      2: 'frag',
      3: 'gatling',
      4: 'homing',
      5: 'remote',
      6: 'death_ray',
      7: 'mine',
    };
    const equipMap = { 0: '', 1: 'shield', 2: 'el_toro' };
    for (const btn of drawer.querySelectorAll('[data-weapon]')) {
      btn.classList.toggle('active', Boolean(isLocal && p1?.alive && weaponMap[btn.dataset.weapon] === curWeapon));
    }
    for (const btn of drawer.querySelectorAll('[data-equip]')) {
      btn.classList.toggle('active', Boolean(isLocal && p1?.alive && equipMap[btn.dataset.equip] === curEquip));
    }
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
    this.renderer.resetArenaCache();
    this.renderer.resize();
    requestAnimationFrame(() => {
      this.renderer.resetArenaCache();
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
      this.renderer.resetArenaCache();
      this.renderer.resize();
      requestAnimationFrame(() => {
        this.renderer.resetArenaCache();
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
        this.renderer.resetArenaCache();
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
    this.hud.reset();
    this.renderer.resetArenaCache();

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
    if (this.dom.multiBrawlMode) {
      this.dom.multiBrawlMode.checked = Boolean(this.multiBrawlMode);
    }
  }

  toggleLocalBrawl() {
    this.localBrawlMode = !this.localBrawlMode;
    this.multiBrawlMode = this.localBrawlMode;
    this._syncBrawlButton();
    this._syncMultiStatusText();
    if (!this.labelsManualOverride) {
      this.labelMode = this._defaultLabelModeForContext();
      this._syncOverlayButtons();
    }
    if (this.wasm.ready) {
      this.wasm.localSetBrawl(this.localBrawlMode ? 1 : 0);
      this.hud.lastScoreKey = '';
      this._refreshSnapshot(0);
    }
    this.showToast(
      this.localBrawlMode ? '已开启多刷道具（乱斗）' : '已切回普通道具刷新',
      this.localBrawlMode ? 'ok' : '',
      1500
    );
  }

  spawnLocalCrate() {
    if (!this.wasm.ready) return;
    if (this.activeTab !== 'local') {
      this.showToast('手动刷道具箱仅支持本地单机局', 'warn', 1800);
      return;
    }
    if (this.wasm.localSpawnCrate()) {
      this._refreshSnapshot(0);
      this.showToast('已刷新一个道具箱', 'ok', 1200);
    } else {
      this.showToast('当前场地道具箱已满或无可用空位', 'warn', 1600);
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
    } else if (preset === '3p_local') {
      tankCount = 3;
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
    this._drainLocalReplays(`local_${preset || 'round'}_prev`);
    this._localRoundKills = [];
    this.logicAccumMs = 0;
    this.vfx.reset();
    this.spectator.clearAll();
    this.audio.resetSequence();
    this.hud.reset();
    this.renderer.resetArenaCache();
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
    this.renderer.resetArenaCache();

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
      if (brawl) parts.push('多刷道具');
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
            0
          )
        );
        if (Array.isArray(duel.customTeams) && duel.customTeams.length > 0) {
          this._sendWsBytes(this.wasm.netEncodeHostSetTeams(duel.customTeams));
        } else {
          this._sendWsBytes(this.wasm.netEncodeHostSetTeams([]));
        }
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
    } else if (type === 'match_start') {
      this.renderer.resetArenaCache();
    } else if (type === 'snapshot') {
      this.renderer.resetArenaCache();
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

    // Only rebuild lobby DOM when lobby/seat/config state changes (never on 25Hz tick/pong/snapshot)
    if (type === 'welcome' || type === 'lobby' || type === 'match_start' || type.includes('join')) {
      const lobby = this.wasm.netLobbyJson();
      if (lobby) this._renderLobby(lobby);
    }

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
        const netRound = Number(snap.round) || 0;
        if (this._onlineLastRound > 0 && netRound > this._onlineLastRound) {
          window.setTimeout(() => this.fetchCuratedReplays(false), 180);
        }
        this._onlineLastRound = netRound;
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
    // 权威座位队伍由服务端 LobbyUpdate / Welcome 下发，所有客户端（含非房主）直接同步展示。
    this.netSeatTeams = seats.map((s) =>
      typeof s.team === 'number' && s.team >= 0 && s.team < 255 ? s.team : -1
    );

    seats.forEach((seat, seatIdx) => {
      const slot = seat.slot ?? seat.id ?? 0;
      const teamChoice = this.netSeatTeams[seatIdx] ?? -1;
      const tMeta = this._teamChoiceMeta(teamChoice);
      const chip = document.createElement('div');
      chip.className = 'seat-chip' + (slot === this.netYourSlot ? ' me' : '');
      const dot = document.createElement('span');
      dot.className = 'seat-dot';
      dot.style.background = getTeamColors(slot, aiMask, false, tMeta.teamId, seat.name).badge;

      const label = document.createElement('span');
      const tags = [];
      if (seat.is_host || (lobby.is_host && slot === this.netYourSlot)) tags.push('房主');
      if (seat.is_ai || String(seat.role || '').toLowerCase().includes('laika')) tags.push('AI');
      if (seat.ready) tags.push('已准备');
      if (seat.connected === false) tags.push('断线');
      if (!this.netIsHost && teamChoice >= 0) tags.push(tMeta.label);
      const name = seat.name || `P${slot + 1}`;
      label.textContent = tags.length ? `${name} (${tags.join('/')})` : name;

      chip.appendChild(dot);
      chip.appendChild(label);
      if (this.netIsHost && !this.pendingDuel) {
        const teamSel = this._createTeamSelect(teamChoice, `${name}队伍`, (val) => {
          this.netSeatTeams[seatIdx] = val;
          // 按座位下发原始队号（255 表示独立/未选队），由服务端权威保存并广播给全房。
          const rawTeams = this.netSeatTeams.map((t) => (t >= 0 && t < 255 ? t : 255));
          const hasAnyExplicit = rawTeams.some((t) => t !== 255);
          this._sendWsBytes(this.wasm.netEncodeHostSetTeams(hasAnyExplicit ? rawTeams : []));
          const res = this._resolveTeamAssignment(this.netSeatTeams);
          if (!res.valid) {
            this.showToast('当前全部座位处于同一阵营，开局前请至少划分 2 个阵营', 'warn', 2400);
          }
          dot.style.background = getTeamColors(slot, aiMask, false, this._teamChoiceMeta(val).teamId, seat.name).badge;
        });
        chip.appendChild(teamSel);
      }
      frag.appendChild(chip);

      if (slot === this.netYourSlot && typeof seat.ready === 'boolean') {
        this.netReady = seat.ready;
      }
    });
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
        this.dom.btnRefreshReplays.textContent = '↻ 刷新列表';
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
    this.renderer.resetArenaCache();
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
    this.renderer.resetArenaCache();
    this._syncReplayState();
  }

  _loadSavedPacingMode() {
    try {
      const saved = localStorage.getItem('tt4399_pacing_mode');
      if (PACING_ORDER.includes(saved)) return saved;
    } catch (_) {}
    return IS_MOBILE_DEVICE ? '60' : 'auto';
  }

  _replayHashKey(bytes) {
    let h = 0x811c9dc5;
    for (let i = 0; i < bytes.length; i++) {
      h = Math.imul(h ^ bytes[i], 0x01000193);
    }
    return `${bytes.length}_${(h >>> 0).toString(36)}`;
  }

  _bytesToBase64(bytes) {
    let bin = '';
    const chunk = 0x8000;
    for (let i = 0; i < bytes.length; i += chunk) {
      bin += String.fromCharCode.apply(null, bytes.subarray(i, i + chunk));
    }
    return btoa(bin);
  }

  _base64ToBytes(b64) {
    const bin = atob(b64);
    const out = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
    return out;
  }

  _readPendingReplayQueue() {
    try {
      const raw = localStorage.getItem('tt4399_pending_replays_v1');
      if (!raw) return [];
      const arr = JSON.parse(raw);
      return Array.isArray(arr) ? arr : [];
    } catch (_) {
      return [];
    }
  }

  _writePendingReplayQueue(queue) {
    try {
      if (!queue || queue.length === 0) {
        localStorage.removeItem('tt4399_pending_replays_v1');
      } else {
        localStorage.setItem('tt4399_pending_replays_v1', JSON.stringify(queue.slice(-4)));
      }
    } catch (_) {}
  }

  _enqueuePendingReplay(key, tagHint, bytes) {
    // 跳过超大单条以防撑爆 localStorage（正常 4399 单局回放通常仅 2KB~30KB）
    if (!bytes || bytes.length === 0 || bytes.length > 512 * 1024) return;
    const queue = this._readPendingReplayQueue().filter((item) => item && item.key !== key);
    queue.push({ key, tag: tagHint || 'local', b64: this._bytesToBase64(bytes), ts: Date.now() });
    this._writePendingReplayQueue(queue);
  }

  _removePendingReplay(key) {
    const queue = this._readPendingReplayQueue();
    const next = queue.filter((item) => item && item.key !== key);
    if (next.length !== queue.length) {
      this._writePendingReplayQueue(next);
    }
  }

  async _retryPendingLocalReplays() {
    if (location.protocol !== 'http:' && location.protocol !== 'https:') return;
    const queue = this._readPendingReplayQueue();
    if (queue.length === 0) return;
    let uploadedAny = false;
    for (const item of queue) {
      if (!item || !item.b64 || !item.key) continue;
      try {
        const bytes = this._base64ToBytes(item.b64);
        const file = await this._uploadLocalReplayBytes(bytes, item.tag || 'local_retry', false, item.key);
        if (file) uploadedAny = true;
      } catch (_) {}
    }
    if (uploadedAny) {
      this.fetchCuratedReplays(false);
    }
  }

  _uploadLocalReplayBytes(bytes, tagHint = 'local', useBeacon = false, existingKey = null) {
    if (!bytes || bytes.length === 0) return Promise.resolve(null);
    if (location.protocol !== 'http:' && location.protocol !== 'https:') return Promise.resolve(null);
    const key = existingKey || this._replayHashKey(bytes);
    const url = `/api/replays/save?tag=${encodeURIComponent(tagHint || 'local')}`;
    // 先落本地待传队列，确保上传失败、关闭页面或超过 sendBeacon 64KB 上限时下次启动可补传。
    this._enqueuePendingReplay(key, tagHint, bytes);
    if (useBeacon && navigator.sendBeacon) {
      let queued = false;
      try {
        queued = navigator.sendBeacon(url, new Blob([bytes], { type: 'application/octet-stream' }));
      } catch (_) {
        queued = false;
      }
      if (queued) {
        this._removePendingReplay(key);
      }
      return Promise.resolve(null);
    }
    if (typeof fetch !== 'function') return Promise.resolve(null);
    return fetch(url, {
      method: 'POST',
      headers: { 'Content-Type': 'application/octet-stream' },
      body: bytes,
      keepalive: true,
    })
      .then((resp) => (resp.ok ? resp.json() : null))
      .then((data) => {
        if (data?.ok && data?.file) {
          this._removePendingReplay(key);
          this.fetchCuratedReplays(false);
          return data.file;
        }
        return null;
      })
      .catch(() => null);
  }

  _drainLocalReplays(tagHint = 'local') {
    if (!this.wasm.ready) return Promise.resolve(null);
    const blobs = [];
    for (let i = 0; i < 8; i++) {
      const b = this.wasm.localTakeFinishedReplay();
      if (!b || b.length === 0) break;
      blobs.push(b);
    }
    if (blobs.length === 0) return Promise.resolve(null);
    let lastPromise = Promise.resolve(null);
    for (let i = 0; i < blobs.length; i++) {
      const suffix = blobs.length > 1 ? `_${i + 1}` : '';
      lastPromise = this._uploadLocalReplayBytes(blobs[i], `${tagHint}${suffix}`, false);
    }
    return lastPromise;
  }

  _flushLocalReplaysOnUnload() {
    if (!this.wasm.ready) return;
    const tagBase = `local_${this.localPreset || 'round'}`;
    for (let i = 0; i < 4; i++) {
      const b = this.wasm.localTakeFinishedReplay();
      if (!b || b.length === 0) break;
      this._uploadLocalReplayBytes(b, `${tagBase}_done`, true);
    }
    if (this.activeTab === 'local') {
      const partial = this.wasm.localFlushReplay();
      if (partial && partial.length > 0) {
        this._uploadLocalReplayBytes(partial, `${tagBase}_partial`, true);
      }
    }
  }

  _trackLocalRoundTelemetry(snap) {
    if (this.activeTab !== 'local' || !snap || !snap.valid) return;
    const round = Number(snap.round) || 0;
    const tick = Number(snap.tick) || 0;
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
    const curScores = tanks.map((t) => Number(t.score) || 0);

    if (!Array.isArray(this._localRoundKills)) {
      this._localRoundKills = [];
    }

    if (this._localTelemetryRound < 0 || round < this._localTelemetryRound || tick < this._localTelemetryStartTick) {
      this._localTelemetryRound = round;
      this._localTelemetryStartTick = tick;
      this._localTelemetryPrevScores = curScores;
      this._localRoundKills = [];
      this._localLastKillSeq = Number(snap.event_seq ?? -1);
      return;
    }

    const evSeq = Number(snap.event_seq ?? -1);
    if (evSeq !== this._localLastKillSeq) {
      this._localLastKillSeq = evSeq;
      const events = Array.isArray(snap.events) ? snap.events : [];
      for (const ev of events) {
        if (ev && ev.kind === 'kill') {
          this._localRoundKills.push({
            tick: Math.max(0, tick - this._localTelemetryStartTick),
            killer: getTankDisplayName(snap, Number(ev.owner)),
            victim: getTankDisplayName(snap, Number(ev.victim)),
            weapon: String(ev.weapon || 'bullet'),
          });
        }
      }
    }

    if (round > this._localTelemetryRound) {
      const finishedRound = this._localTelemetryRound;
      const aiMask = Number(snap.ai_mask) || 0;
      const isTeam2v2 = Boolean(snap.team_2v2);
      const winners = [];
      for (let i = 0; i < tanks.length; i++) {
        const prev = this._localTelemetryPrevScores[i] || 0;
        if (curScores[i] > prev) {
          winners.push(getTankDisplayName(snap, tanks[i].id));
        }
      }
      const modeName = isTeam2v2 ? '2v2' : this.localPreset || 'local';
      const kills = this._localRoundKills.splice(0);
      const payload = {
        mode: modeName,
        brawl_mode: Boolean(snap.brawl_mode),
        team_2v2: isTeam2v2,
        round: finishedRound,
        duration_ticks: Math.max(0, tick - this._localTelemetryStartTick),
        tank_count: tanks.length,
        winner: winners.length > 0 ? winners.join(' & ') : null,
        device: IS_MOBILE_DEVICE ? 'mobile' : 'desktop',
        kills,
        players: tanks.map((t, idx) => ({
          name: getTankDisplayName(snap, t.id),
          score: curScores[idx] || 0,
          is_bot: (aiMask & (1 << t.id)) !== 0,
        })),
      };
      this._localTelemetryRound = round;
      this._localTelemetryStartTick = tick;
      this._localTelemetryPrevScores = curScores;

      const tag = `local_${modeName}_r${finishedRound}`;
      this._drainLocalReplays(tag).then((replayFile) => {
        if (replayFile) {
          payload.replay_file = replayFile;
        }
        this._sendClientTelemetry(payload);
      });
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

  _updateHudStrip(snap, nowMs = performance.now()) {
    this.hud.update(snap, {
      activeTab: this.activeTab,
      replayInfo: this.replayInfo,
      activeDuelBotName: this.activeDuelBotName,
      localPreset: this.localPreset,
      nowMs,
    });
  }

  _flushPendingTickEffects(now) {
    const snap = this.latestSnap;
    if (!snap || !snap.valid) return;
    const seq = snap.event_seq;
    const tick = Number(snap.tick) || 0;
    const vfxPending =
      (seq !== undefined && seq !== null ? seq !== this.vfx.lastEventSeq : tick !== this.vfx.lastTick) ||
      tick !== this.vfx.lastTick;
    if (vfxPending) {
      this.vfx.update(0, snap, false);
    }
    this.spectator.update(snap, now);
  }

  // ---- Main Decoupled 25Hz Logic + 25/60/90/120Hz/Auto Render Loop ----
  _loop(now) {
    const dtMs = clamp(now - this.lastFramePerfMs, 0, 160);
    this.lastFramePerfMs = now;

    // 1. Advance fixed 25Hz simulation logic
    let alpha = 1.0;

    if (this.wasm.ready) {
      if (this.activeTab === 'local') {
        this._syncMouseToggleButton();
        if (this.menuOpen) {
          this.logicAccumMs = 0;
          if (!this.latestSnap) {
            this._refreshSnapshot(0);
          }
          alpha = 1.0;
        } else {
          this.logicAccumMs += dtMs;
          let stepped = false;
          let guard = 0;
          while (this.logicAccumMs >= STEP_MS && guard < 4) {
            // Flush previous unconsumed tick VFX/kills before stepping the next tick
            this._flushPendingTickEffects(now);
            this.logicAccumMs -= STEP_MS;
            const is2p = this.localPreset === '2p_local';
            const is3p = this.localPreset === '3p_local';
            const allowArrowsForP1 = !is2p && !is3p;
            let p0 = this.localPreset === '3laika' ? 0 : this.input.sampleP1(allowArrowsForP1, this.latestSnap, 0);
            const p1 = is2p || is3p ? this.input.sampleP2() : 0;
            let p2 = 0;
            if (is3p) {
              const m = this.mouse.sampleSlotDetailed(this.latestSnap, 2, this.renderer.lastLayout);
              p2 = m.bits;
              this.wasm.localSetMouseAim(0, 0, 0, 0);
              this.wasm.localSetMouseAim(2, m.mouseMode, m.worldX, m.worldY);
            } else if (this.localPreset !== '3laika' && this.mouse.p1Enabled) {
              const m = this.mouse.sampleSlotDetailed(this.latestSnap, 0, this.renderer.lastLayout);
              p0 |= m.bits;
              this.wasm.localSetMouseAim(0, m.mouseMode, m.worldX, m.worldY);
              this.wasm.localSetMouseAim(2, 0, 0, 0);
            } else {
              this.wasm.localSetMouseAim(0, 0, 0, 0);
              this.wasm.localSetMouseAim(2, 0, 0, 0);
            }
            this.wasm.localStep3p(p0, p1, p2);
            this.tickTimestamps.push(now);
            this._refreshSnapshot(0);
            stepped = true;
            guard++;
          }
          if (!stepped && !this.latestSnap) {
            this._refreshSnapshot(0);
          }
          alpha = this.pacingMode === '25' ? 1.0 : clamp(this.logicAccumMs / STEP_MS, 0, 1);
        }
      } else if (this.activeTab === 'online') {
        // Send local player's 5-key input + optional 4399 mouse aim at 25Hz (or immediately on change)
        if (this.netConnected && this.netJoined && this.netYourSlot !== null) {
          let inp = this.input.sampleP1(true, this.latestSnap, this.netYourSlot);
          let mMode = 0;
          let mX = 0;
          let mY = 0;
          if (this.mouse.p1Enabled) {
            const m = this.mouse.sampleSlotDetailed(this.latestSnap, this.netYourSlot, this.renderer.lastLayout, false);
            inp |= m.bits;
            mMode = m.mouseMode;
            mX = m.worldX;
            mY = m.worldY;
          }
          const mouseChanged =
            mMode !== (this.netLastMouseMode || 0) ||
            (mMode !== 0 &&
              (Math.abs(mX - (this.netLastMouseX || 0)) > 1.0 ||
                Math.abs(mY - (this.netLastMouseY || 0)) > 1.0));
          if (inp !== this.netLastInputByte || mouseChanged || now - this.netLastInputSentAt >= STEP_MS) {
            this.netLastInputByte = inp;
            this.netLastMouseMode = mMode;
            this.netLastMouseX = mX;
            this.netLastMouseY = mY;
            this.netLastInputSentAt = now;
            this._sendWsBytes(this.wasm.netEncodeInputMouse(inp, mMode, mX, mY));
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
            let guard = 0;
            while (this.logicAccumMs >= STEP_MS && guard < 6) {
              // Flush previous unconsumed tick VFX/kills before stepping the next tick
              this._flushPendingTickEffects(now);
              this.logicAccumMs -= STEP_MS;
              const takeoverSlot = Number(this.replayInfo.takeover_slot) || 0;
              let inp = isTakeover ? this.input.sampleP1(true, this.latestSnap, takeoverSlot) : 0;
              if (isTakeover && this.mouse.p1Enabled) {
                const m = this.mouse.sampleSlotDetailed(this.latestSnap, takeoverSlot, this.renderer.lastLayout);
                inp |= m.bits;
                this.wasm.replaySetMouseAim(m.mouseMode, m.worldX, m.worldY);
              } else if (isTakeover) {
                this.wasm.replaySetMouseAim(0, 0, 0);
              }
              const res = this.wasm.replayStep(inp);
              this.tickTimestamps.push(now);
              this._syncReplayState();
              guard++;
              if (!isTakeover && res === 0) {
                this._flushPendingTickEffects(now);
                this.replayPlaying = false;
                this.logicAccumMs = 0;
                break;
              }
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

      const paused =
        (this.menuOpen && this.activeTab === 'local') ||
        (this.activeTab === 'replay' && !this.replayPlaying && !this.replayInfo?.takeover);
      this.vfx.update(renderDtSec, this.latestSnap, paused);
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
              : '点击右侧“菜单”进入对局房间开战或连接联机大厅'
          : this.activeTab === 'replay'
            ? '点击右侧“菜单”→「回放与模组」选择录像，或直接拖入 .ttrep 文件'
            : '正在初始化 Pure 4399 战场...';

      const activeMouseSlot = this._activeMouseSlot();
      this.mouse.syncCanvasCursor(activeMouseSlot !== null);
      this._updateHudStrip(this.latestSnap, now);
      this.renderer.render(this.latestSnap, alpha, modeLabel, emptyMsg, {
        overlay: this.spectator,
        hudController: this.hud,
        mouseControl: this.mouse,
        mouseSlot: activeMouseSlot,
        labelMode: this.labelMode,
        replayDockVisible: this.activeTab === 'replay',
        nowMs: now,
      });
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
