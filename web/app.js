(() => {
  "use strict";

  const TICK_MS = 40; // Exact 25 Hz TankTrouble logic step
  const BIT_FORWARD = 1;
  const BIT_BACKWARD = 2;
  const BIT_LEFT = 4;
  const BIT_RIGHT = 8;
  const BIT_FIRE = 16;

  const TANK_PALETTE = [
    "#38bdf8", "#f97316", "#22c55e", "#e879f9",
    "#facc15", "#fb7185", "#2dd4bf", "#a78bfa",
    "#f43f5e", "#34d399", "#60a5fa", "#fbbf24",
    "#c084fc", "#4ade80", "#f472b6", "#94a3b8",
  ];

  const TEAM_COLORS = {
    1: { stroke: "#ef4444", bg: "rgba(239,68,68,0.22)", label: "T1" },
    2: { stroke: "#3b82f6", bg: "rgba(59,130,246,0.22)", label: "T2" },
    3: { stroke: "#22c55e", bg: "rgba(34,197,94,0.22)", label: "T3" },
    4: { stroke: "#eab308", bg: "rgba(234,179,8,0.22)", label: "T4" },
  };

  const WEAPON_STYLE = {
    bullet:     { letter: "•", color: "#cbd5e1" },
    laser:      { letter: "L", color: "#ef4444" },
    frag:       { letter: "F", color: "#f97316" },
    gatling:    { letter: "G", color: "#eab308" },
    homing:     { letter: "H", color: "#a855f7" },
    rc_missile: { letter: "R", color: "#06b6d4" },
    death_ray:  { letter: "D", color: "#ec4899" },
    mine:       { letter: "M", color: "#22c55e" },
  };

  const PING_STYLE = {
    focus:        { color: "#ef4444", icon: "◎", label: "集火" },
    hold_line:    { color: "#38bdf8", icon: "━", label: "守线" },
    take_crate:   { color: "#facc15", icon: "◆", label: "抢箱" },
    mine_warning: { color: "#f97316", icon: "▲", label: "雷区" },
    retreat:      { color: "#c084fc", icon: "↩", label: "撤退" },
  };

  const PING_DISPLAY_LIFETIME_TICKS = 45;
  const PING_FADE_OUT_TICKS = 18;
  const PING_DEDUP_RADIUS_CELLS = 2.2;
  const PING_MAX_PER_TEAM = 2;
  const PING_MAX_TOTAL = 4;

  const AIRDROP_REWARD_META = {
    laser:          { icon: "L", label: "激光", color: "#ef4444" },
    death_ray:      { icon: "D", label: "死光", color: "#ec4899" },
    homing:         { icon: "H", label: "追踪", color: "#a855f7" },
    rc_missile:     { icon: "R", label: "遥控", color: "#06b6d4" },
    gatling:        { icon: "G", label: "加特林", color: "#eab308" },
    frag:           { icon: "F", label: "破片", color: "#f97316" },
    mine:           { icon: "M", label: "地雷", color: "#22c55e" },
    shield:         { icon: "🛡", label: "护盾", color: "#38bdf8" },
    electro_shield: { icon: "⚡", label: "电击盾", color: "#22d3ee" },
    el_toro:        { icon: "🐂", label: "蛮牛", color: "#facc15" },
  };

  const TRACK_META = {
    "classic-human":  { label: "人类经典榜", cls: "track-classic-human" },
    "code-bot-ffa":   { label: "纯算法斗蛐蛐榜", cls: "track-code-bot-ffa" },
    "human-ai-mixed": { label: "拟人人机混战榜", cls: "track-human-ai-mixed" },
    "team-arena":     { label: "团队协作榜", cls: "track-team-arena" },
  };

  // Declarative Canvas2D Visual Themes (strictly palette-only, zero gameplay changes)
  const VISUAL_THEMES = {
    classic: {
      stageBg: "radial-gradient(circle at center, #d3dce6 0%, #9aa8b8 100%)",
      floor: "#eef2f6",
      grid: "rgba(15, 23, 42, 0.08)",
      wall: "#4b5563",
      wallRidge: "#6b7280",
      crateBg: "#ffffff",
      tread: "#1e293b",
      hullStroke: "#0f172a",
      bulletFill: "#1e293b",
      barrelDefault: "#334155",
      nameBg: "rgba(15, 23, 42, 0.78)",
      nameFg: "#ffffff",
      viewerRing: "rgba(15, 23, 42, 0.55)",
      stormVeil: "185, 28, 72",
      stormRing: "#e11d48",
    },
    neon: {
      stageBg: "radial-gradient(circle at center, #131c31 0%, #090d16 100%)",
      floor: "#121a2e",
      grid: "rgba(56, 189, 248, 0.1)",
      wall: "#2c466f",
      wallRidge: "#38bdf8",
      crateBg: "#1e293b",
      tread: "#0b1120",
      hullStroke: "#050914",
      bulletFill: "#f8fafc",
      barrelDefault: "#e2e8f0",
      nameBg: "rgba(9, 13, 22, 0.76)",
      nameFg: "#f8fafc",
      viewerRing: "rgba(255, 255, 255, 0.48)",
      stormVeil: "157, 23, 125",
      stormRing: "#f43f5e",
    },
    blueprint: {
      stageBg: "radial-gradient(circle at center, #0d2f54 0%, #06172a 100%)",
      floor: "#0a2540",
      grid: "rgba(125, 211, 252, 0.17)",
      wall: "#1d4e89",
      wallRidge: "#bae6fd",
      crateBg: "#103760",
      tread: "#06182c",
      hullStroke: "#e0f2fe",
      bulletFill: "#e0f2fe",
      barrelDefault: "#bae6fd",
      nameBg: "rgba(6, 24, 44, 0.84)",
      nameFg: "#e0f2fe",
      viewerRing: "rgba(186, 230, 253, 0.72)",
      stormVeil: "147, 51, 234",
      stormRing: "#f472b6",
    },
    esports: {
      stageBg: "radial-gradient(circle at center, #181a20 0%, #07080a 100%)",
      floor: "#111216",
      grid: "rgba(255, 255, 255, 0.06)",
      wall: "#cbd5e1",
      wallRidge: "#ffffff",
      crateBg: "#1f2430",
      tread: "#050507",
      hullStroke: "#ffffff",
      bulletFill: "#fef08a",
      barrelDefault: "#f8fafc",
      nameBg: "rgba(0, 0, 0, 0.86)",
      nameFg: "#ffffff",
      viewerRing: "rgba(250, 204, 21, 0.82)",
      stormVeil: "220, 38, 38",
      stormRing: "#fb7185",
    },
  };

  // ==========================================================================
  // Zero-CLI-Dependency WASM Linear-Memory Bridge
  // ==========================================================================
  class WasmBridge {
    constructor(instance) {
      this.exports = instance.exports;
      this.memory = instance.exports.memory;
      this.encoder = new TextEncoder();
      this.decoder = new TextDecoder("utf-8");
    }

    withBytes(bytes, fn) {
      const len = bytes.length;
      const ptr = this.exports.wasm_alloc(len);
      try {
        if (len > 0) {
          new Uint8Array(this.memory.buffer, ptr, len).set(bytes);
        }
        return fn(ptr, len);
      } finally {
        this.exports.wasm_free(ptr, len);
      }
    }

    withString(str, fn) {
      return this.withBytes(this.encoder.encode(str), fn);
    }

    readOutBytes() {
      const ptr = this.exports.wasm_out_ptr();
      const len = this.exports.wasm_out_len();
      if (!len) return new Uint8Array(0);
      return new Uint8Array(this.memory.buffer, ptr, len).slice();
    }

    readOutText() {
      const ptr = this.exports.wasm_out_ptr();
      const len = this.exports.wasm_out_len();
      if (!len) return "";
      return this.decoder.decode(new Uint8Array(this.memory.buffer, ptr, len));
    }

    readOutJson() {
      const text = this.readOutText();
      if (!text || text === "null") return null;
      return JSON.parse(text);
    }

    lastError() {
      const len = this.exports.last_error();
      return len ? this.readOutText() : "";
    }

    // Mode 0: Local
    localNew(seed, tankCount, arenaBalanced, teamMode) {
      return this.exports.local_new(
        BigInt(seed),
        tankCount >>> 0,
        arenaBalanced ? 1 : 0,
        teamMode ? 1 : 0
      ) !== 0;
    }

    localNewEx(seed, tankCount, arenaBalanced, teamMode, lives, symmetry, airdrop, stormStart) {
      if (typeof this.exports.local_new_ex === "function") {
        return this.exports.local_new_ex(
          BigInt(seed),
          tankCount >>> 0,
          arenaBalanced ? 1 : 0,
          teamMode ? 1 : 0,
          (lives >>> 0) || 1,
          symmetry >>> 0,
          airdrop ? 1 : 0,
          stormStart >>> 0
        ) !== 0;
      }
      return this.localNew(seed, tankCount, arenaBalanced, teamMode);
    }

    localStep(inputByte) {
      return this.exports.local_step(inputByte & 0x1f);
    }

    localRestartRound() {
      return this.exports.local_restart_round();
    }

    localSetWeapon(slot, weaponId) {
      return this.exports.local_set_weapon(slot >>> 0, weaponId >>> 0) !== 0;
    }

    localSetEquipment(slot, equipId) {
      if (typeof this.exports.local_set_equipment !== "function") return false;
      return this.exports.local_set_equipment(slot >>> 0, equipId >>> 0) !== 0;
    }

    // Mode 1: Replay
    replayLoad(text) {
      return this.withString(text, (ptr, len) => this.exports.replay_load(ptr, len));
    }

    replaySeek(tick) {
      return this.exports.replay_seek(tick >>> 0);
    }

    replayStep() {
      return this.exports.replay_step();
    }

    replayInfo() {
      this.exports.replay_info_json();
      return this.readOutJson();
    }

    replayTakeover(humanSlot) {
      if (typeof this.exports.replay_takeover !== "function") return false;
      return this.exports.replay_takeover(humanSlot >>> 0) !== 0;
    }

    // Mode 2: Online WS
    netReset() {
      this.exports.net_reset();
    }

    netEncodeJoin(room, name, role, team) {
      const rBytes = this.encoder.encode(room);
      const nBytes = this.encoder.encode(name);
      return this.withBytes(rBytes, (rPtr, rLen) =>
        this.withBytes(nBytes, (nPtr, nLen) => {
          this.exports.net_encode_join(rPtr, rLen, nPtr, nLen, role >>> 0, team >>> 0);
          return this.readOutBytes();
        })
      );
    }

    netEncodeHostAddLaika(team) {
      this.exports.net_encode_host_add_laika(team >>> 0);
      return this.readOutBytes();
    }

    netEncodeHostRemoveLaika() {
      this.exports.net_encode_host_remove_laika();
      return this.readOutBytes();
    }

    netEncodeHostStart(seed, hasSeed) {
      this.exports.net_encode_host_start(BigInt(seed || 0), hasSeed ? 1 : 0);
      return this.readOutBytes();
    }

    netEncodeHostRestart() {
      this.exports.net_encode_host_restart();
      return this.readOutBytes();
    }

    netEncodeInput(tick, inputByte, includeChecksum) {
      this.exports.net_encode_input(
        BigInt(tick),
        inputByte & 0x1f,
        includeChecksum ? 1 : 0
      );
      return this.readOutBytes();
    }

    netEncodeRequestSnapshot(fromTick) {
      this.exports.net_encode_request_snapshot(BigInt(fromTick));
      return this.readOutBytes();
    }

    netEncodePing(clientTimeMs) {
      this.exports.net_encode_ping(BigInt(Math.floor(clientTimeMs)));
      return this.readOutBytes();
    }

    netOnServerMsg(arrayBuffer) {
      const bytes = new Uint8Array(arrayBuffer);
      return this.withBytes(bytes, (ptr, len) => {
        this.exports.net_on_server_msg(ptr, len);
        return this.readOutJson();
      });
    }

    renderSnapshot(modeIndex) {
      const len = this.exports.render_snapshot_json(modeIndex >>> 0);
      if (!len) return null;
      return this.readOutJson();
    }
  }

  // ==========================================================================
  // DOM References & App State
  // ==========================================================================
  const $ = (id) => document.getElementById(id);

  const canvas = $("stage");
  const ctx = canvas.getContext("2d");
  const stageWrap = $("stage-wrap");
  const stageOverlay = $("stage-overlay");
  const overlayTitle = $("overlay-title");
  const overlayDesc = $("overlay-desc");
  const overlayCode = $("overlay-code");

  const hudRound = $("hud-round");
  const hudTick = $("hud-tick");
  const hudPhase = $("hud-phase");
  const hudScores = $("hud-scores");
  const hudRtt = $("hud-rtt");

  const touchLayer = $("touch-layer");
  const touchJoystick = $("touch-joystick");
  const joystickKnob = $("joystick-knob");
  const touchDpad = $("touch-dpad");
  const touchFireBtn = $("touch-fire");
  const touchModeLabel = $("touch-mode-label");
  const themeSelect = $("theme-select");
  const btnOverlayToggle = $("btn-overlay-toggle");
  const overlayToggleLabel = $("overlay-toggle-label");
  const btnHaptics = $("btn-haptics");
  const hapticsLabel = $("haptics-label");
  const takeoverBar = $("takeover-bar");
  const takeoverDesc = $("takeover-desc");
  const btnReturnReplay = $("btn-return-replay");
  const replayTakeoverSlot = $("replay-takeover-slot");
  const btnReplayTakeover = $("btn-replay-takeover");
  const replayVerifyTrack = $("replay-verify-track");
  const btnReplayVerify = $("btn-replay-verify");
  const ladderStage = $("ladder-stage");
  const ladderApiUrlInput = $("ladder-api-url");
  const btnLadderRefresh = $("btn-ladder-refresh");
  const ladderStatusEl = $("ladder-status");
  const ladderTrackPills = $("ladder-track-pills");
  const ladderTrackCaption = $("ladder-track-caption");
  const ladderUpdatedAt = $("ladder-updated-at");
  const ladderTbody = $("ladder-tbody");
  const replaysCountCaption = $("replays-count-caption");
  const replaysSourceBadge = $("replays-source-badge");
  const replayPlazaList = $("replay-plaza-list");
  const appToast = $("app-toast");

  function storageGet(key, fallback) {
    try {
      const val = window.localStorage.getItem(key);
      return val !== null ? val : fallback;
    } catch (_) {
      return fallback;
    }
  }

  function storageSet(key, val) {
    try {
      window.localStorage.setItem(key, val);
    } catch (_) {}
  }

  const state = {
    wasm: null,
    mode: "local", // "local" | "net" | "replay"
    snapshot: null,
    lastFrameMs: 0,
    simAccumMs: 0,

    // Visual theme, spectator overlay & haptics
    theme: storageGet("tt_visual_theme", "neon"),
    superOverlay: false,
    showTeamPings: storageGet("tt_show_team_pings", "1") !== "0",
    hapticsEnabled: storageGet("tt_haptics", "1") !== "0",
    localMaxLives: 1,

    // Endgame Takeover state
    takeover: {
      active: false,
      sourceTick: 0,
      slot: 0,
      tankName: "",
    },

    // Input state
    keys: new Set(),
    dpadBits: 0,
    touchFire: false,
    touchMode: "auto", // "auto" | "joystick" | "dpad" | "off"
    joy: {
      active: false,
      pointerId: null,
      dx: 0,
      dy: 0,
      maxR: 44,
    },

    // Replay state
    replay: {
      loaded: false,
      playing: false,
      speed: 1.0,
      info: null,
      takeoverSig: "",
      rawText: "",
      filename: "",
    },

    // Ladder & Replay Plaza state
    ladder: {
      track: "all",
      customUrl: false,
      loadedOnce: false,
      loading: false,
      offline: false,
      snapshot: null,
      replays: [],
      replaysOffline: false,
      toastTimer: null,
    },

    // Online WebSocket state
    net: {
      ws: null,
      connected: false,
      inMatch: false,
      isHost: false,
      yourSlot: null,
      clientTick: 0,
      pingTimer: null,
      rttMs: null,
      lastSnapReqMs: 0,
    },
  };

  function modeToWasmIndex(mode) {
    if (mode === "local") return 0;
    if (mode === "replay") return 1;
    return 2;
  }

  // ==========================================================================
  // Overlay Helper
  // ==========================================================================
  function showOverlay(title, desc, codeText) {
    overlayTitle.textContent = title;
    overlayDesc.textContent = desc;
    if (codeText) {
      overlayCode.textContent = codeText;
      overlayCode.classList.remove("hidden");
    } else {
      overlayCode.classList.add("hidden");
    }
    stageOverlay.classList.remove("hidden");
  }

  function hideOverlay() {
    stageOverlay.classList.add("hidden");
  }

  // ==========================================================================
  // Input Aggregation (Keyboard + Fairness-Preserving 5-Key Touch Controls)
  // ==========================================================================
  function normalizeAngleDelta(targetDeg, currentDeg) {
    let diff = ((targetDeg - currentDeg) % 360 + 540) % 360 - 180;
    return diff;
  }

  function getPlayerHeadingDeg() {
    const snap = state.snapshot;
    if (!snap || !Array.isArray(snap.tanks)) return null;
    const viewer = snap.viewer !== null && snap.viewer !== undefined ? snap.viewer : 0;
    const tank = snap.tanks.find((t) => t.id === viewer && t.alive);
    if (!tank) return null;

    // If steering an active RC missile, align joystick with the missile heading!
    if (tank.locked && tank.weapon === "rc_missile" && Array.isArray(snap.projectiles)) {
      const rc = snap.projectiles.find((p) => p.kind === "rc_missile" && p.owner === viewer);
      if (rc) {
        return { angle: rc.angle, isRc: true };
      }
    }
    return { angle: tank.angle, isRc: false };
  }

  function computeJoystickBits() {
    if (!state.joy.active) return 0;
    const nx = state.joy.dx / state.joy.maxR;
    const ny = state.joy.dy / state.joy.maxR;
    const mag = Math.hypot(nx, ny);
    if (mag < 0.18) return 0;

    const heading = getPlayerHeadingDeg();
    if (!heading) {
      // Fallback before snapshot arrives: basic cardinal mapping
      let bits = 0;
      if (ny < -0.3) bits |= BIT_FORWARD;
      else if (ny > 0.3) bits |= BIT_BACKWARD;
      if (nx < -0.3) bits |= BIT_LEFT;
      else if (nx > 0.3) bits |= BIT_RIGHT;
      return bits;
    }

    // TankTrouble angle convention: 0° = Up (0, -1), 90° = Right (+1, 0), 180° = Down, 270° = Left
    const targetDeg = (Math.atan2(ny, nx) * 180) / Math.PI + 90;
    const diff = normalizeAngleDelta(targetDeg, heading.angle);
    let bits = 0;

    if (heading.isRc) {
      if (diff > 6) bits |= BIT_RIGHT;
      else if (diff < -6) bits |= BIT_LEFT;
      return bits;
    }

    // Strictly outputs canonical 5-key TankInput bits (zero steering advantage over keyboard!)
    if (Math.abs(diff) <= 125) {
      if (diff > 6) bits |= BIT_RIGHT;
      else if (diff < -6) bits |= BIT_LEFT;
      if (Math.abs(diff) < 70 && mag > 0.28) {
        bits |= BIT_FORWARD;
      }
    } else {
      // Rear hemisphere: reverse while aligning tail toward target vector
      const revDiff = normalizeAngleDelta(targetDeg + 180, heading.angle);
      if (revDiff > 6) bits |= BIT_RIGHT;
      else if (revDiff < -6) bits |= BIT_LEFT;
      if (mag > 0.35) {
        bits |= BIT_BACKWARD;
      }
    }
    return bits;
  }

  function collectInputByte() {
    let mask = 0;
    const k = state.keys;
    if (k.has("KeyW") || k.has("ArrowUp")) mask |= BIT_FORWARD;
    if (k.has("KeyS") || k.has("ArrowDown")) mask |= BIT_BACKWARD;
    if (k.has("KeyA") || k.has("ArrowLeft")) mask |= BIT_LEFT;
    if (k.has("KeyD") || k.has("ArrowRight")) mask |= BIT_RIGHT;
    if (k.has("Space") || k.has("KeyJ") || k.has("KeyM") || k.has("Enter")) {
      mask |= BIT_FIRE;
    }

    mask |= state.dpadBits;
    mask |= computeJoystickBits();
    if (state.touchFire) mask |= BIT_FIRE;
    return mask & 0x1f;
  }

  function isEditableTarget(el) {
    if (!el) return false;
    const tag = el.tagName;
    return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || el.isContentEditable;
  }

  window.addEventListener("keydown", (e) => {
    if (isEditableTarget(e.target)) return;
    if (
      e.code === "ArrowUp" ||
      e.code === "ArrowDown" ||
      e.code === "ArrowLeft" ||
      e.code === "ArrowRight" ||
      e.code === "Space"
    ) {
      e.preventDefault();
    }
    if (e.code === "KeyP" && !e.repeat && !e.ctrlKey && !e.metaKey && !e.altKey) {
      state.showTeamPings = !state.showTeamPings;
      storageSet("tt_show_team_pings", state.showTeamPings ? "1" : "0");
      showToast(
        `队内信号显示: ${state.showTeamPings ? "开启" : "关闭"}`,
        "info",
        2200
      );
      return;
    }
    state.keys.add(e.code);
  });

  window.addEventListener("keyup", (e) => {
    state.keys.delete(e.code);
  });

  window.addEventListener("blur", () => {
    state.keys.clear();
    state.dpadBits = 0;
    state.touchFire = false;
    resetJoystick();
  });

  // ==========================================================================
  // Mobile Touch Controls Setup (Pointer Events for Reliable Multi-Touch)
  // ==========================================================================
  const isCoarsePointer = () =>
    window.matchMedia("(pointer: coarse)").matches || "ontouchstart" in window;

  function applyTouchMode() {
    const mode = state.touchMode;
    const labels = { auto: "Auto", joystick: "摇杆", dpad: "5键", off: "关闭" };
    touchModeLabel.textContent = labels[mode] || "Auto";

    const canPlay = state.mode === "local" || (state.mode === "net" && state.net.yourSlot !== null);
    const show =
      canPlay &&
      (mode === "joystick" || mode === "dpad" || (mode === "auto" && isCoarsePointer()));

    if (!show) {
      touchLayer.classList.add("hidden");
      resetJoystick();
      state.dpadBits = 0;
      state.touchFire = false;
      return;
    }

    touchLayer.classList.remove("hidden");
    const useDpad = mode === "dpad";
    touchJoystick.classList.toggle("hidden", useDpad);
    touchDpad.classList.toggle("hidden", !useDpad);
  }

  function resetJoystick() {
    state.joy.active = false;
    state.joy.pointerId = null;
    state.joy.dx = 0;
    state.joy.dy = 0;
    joystickKnob.style.transform = "translate(0px, 0px)";
  }

  function updateJoystickFromPointer(e) {
    const base = touchJoystick.querySelector(".joystick-base");
    const rect = base.getBoundingClientRect();
    const cx = rect.left + rect.width / 2;
    const cy = rect.top + rect.height / 2;
    const maxR = Math.max(24, rect.width * 0.34);
    state.joy.maxR = maxR;
    let dx = e.clientX - cx;
    let dy = e.clientY - cy;
    const dist = Math.hypot(dx, dy);
    if (dist > maxR) {
      dx = (dx / dist) * maxR;
      dy = (dy / dist) * maxR;
    }
    state.joy.dx = dx;
    state.joy.dy = dy;
    joystickKnob.style.transform = `translate(${dx.toFixed(1)}px, ${dy.toFixed(1)}px)`;
  }

  touchJoystick.addEventListener("pointerdown", (e) => {
    e.preventDefault();
    touchJoystick.setPointerCapture(e.pointerId);
    state.joy.active = true;
    state.joy.pointerId = e.pointerId;
    updateJoystickFromPointer(e);
  });

  touchJoystick.addEventListener("pointermove", (e) => {
    if (!state.joy.active || e.pointerId !== state.joy.pointerId) return;
    e.preventDefault();
    updateJoystickFromPointer(e);
  });

  const endJoystick = (e) => {
    if (e.pointerId !== state.joy.pointerId) return;
    e.preventDefault();
    resetJoystick();
  };
  touchJoystick.addEventListener("pointerup", endJoystick);
  touchJoystick.addEventListener("pointercancel", endJoystick);

  // D-Pad buttons
  touchDpad.querySelectorAll(".dpad-btn").forEach((btn) => {
    const bit = Number(btn.dataset.bit) || 0;
    btn.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      btn.setPointerCapture(e.pointerId);
      state.dpadBits |= bit;
      btn.classList.add("active");
    });
    const release = (e) => {
      e.preventDefault();
      state.dpadBits &= ~bit;
      btn.classList.remove("active");
    };
    btn.addEventListener("pointerup", release);
    btn.addEventListener("pointercancel", release);
  });

  // ==========================================================================
  // Visual Theme, Haptic Feedback & Spectator Super Overlay Helpers
  // ==========================================================================
  function getTheme() {
    return VISUAL_THEMES[state.theme] || VISUAL_THEMES.neon;
  }

  function applyTheme(themeId) {
    const resolved = VISUAL_THEMES[themeId] ? themeId : "neon";
    state.theme = resolved;
    storageSet("tt_visual_theme", resolved);
    if (themeSelect && themeSelect.value !== resolved) {
      themeSelect.value = resolved;
    }
    if (stageWrap) {
      stageWrap.style.background = getTheme().stageBg;
    }
  }

  function triggerHaptic(pattern) {
    if (!state.hapticsEnabled) return;
    if (typeof navigator !== "undefined" && typeof navigator.vibrate === "function") {
      try {
        navigator.vibrate(pattern);
      } catch (_) {}
    }
  }

  function applyHapticsUi() {
    if (hapticsLabel) {
      hapticsLabel.textContent = state.hapticsEnabled ? "开" : "关";
    }
    if (btnHaptics) {
      btnHaptics.classList.toggle("active", state.hapticsEnabled);
    }
  }

  function detectPlayerHitAndVibrate(prevSnap, nextSnap) {
    if (!prevSnap || !nextSnap) return;
    if (prevSnap.round !== nextSnap.round || nextSnap.tick <= prevSnap.tick) return;
    const isPlaying =
      state.mode === "local" || (state.mode === "net" && state.net.yourSlot !== null);
    if (!isPlaying) return;
    const viewer = nextSnap.viewer;
    if (viewer === null || viewer === undefined) return;
    const prevTank = (prevSnap.tanks || []).find((t) => t.id === viewer);
    const nextTank = (nextSnap.tanks || []).find((t) => t.id === viewer);
    if (!prevTank || !nextTank) return;
    const lostLife = (nextTank.lives ?? 1) < (prevTank.lives ?? 1);
    const died = prevTank.alive && !nextTank.alive;
    if (lostLife || died) {
      triggerHaptic([30, 20, 40]);
    }
  }

  function setSnapshotWithHaptics(nextSnap) {
    const prevSnap = state.snapshot;
    state.snapshot = nextSnap;
    detectPlayerHitAndVibrate(prevSnap, nextSnap);
  }

  function canUseSuperOverlay() {
    return state.mode === "replay" || (state.mode === "net" && state.net.yourSlot === null);
  }

  function updateSuperOverlayUi() {
    const allowed = canUseSuperOverlay();
    if (btnOverlayToggle) {
      btnOverlayToggle.classList.toggle("hidden", !allowed);
      btnOverlayToggle.classList.toggle("active", allowed && state.superOverlay);
    }
    if (overlayToggleLabel) {
      overlayToggleLabel.textContent = state.superOverlay ? "开" : "关";
    }
  }

  // Fire button
  touchFireBtn.addEventListener("pointerdown", (e) => {
    e.preventDefault();
    touchFireBtn.setPointerCapture(e.pointerId);
    state.touchFire = true;
    touchFireBtn.classList.add("active");
    triggerHaptic(18);
  });
  const endFire = (e) => {
    e.preventDefault();
    state.touchFire = false;
    touchFireBtn.classList.remove("active");
  };
  touchFireBtn.addEventListener("pointerup", endFire);
  touchFireBtn.addEventListener("pointercancel", endFire);

  // ==========================================================================
  // Mode Switching & UI Event Wiring
  // ==========================================================================
  function setMode(nextMode) {
    state.mode = nextMode;
    document.querySelectorAll(".tab-btn").forEach((btn) => {
      const active = btn.dataset.mode === nextMode;
      btn.classList.toggle("active", active);
      btn.setAttribute("aria-selected", active ? "true" : "false");
    });
    document.querySelectorAll(".mode-panel").forEach((panel) => {
      panel.classList.toggle("active", panel.id === `panel-${nextMode}`);
    });
    hudRtt.classList.toggle("hidden", nextMode !== "net" || !state.net.connected);
    state.simAccumMs = 0;

    const isLadder = nextMode === "ladder";
    if (stageWrap) stageWrap.classList.toggle("hidden", isLadder);
    if (ladderStage) ladderStage.classList.toggle("hidden", !isLadder);

    if (isLadder) {
      if (!state.ladder.loadedOnce) {
        refreshLadderAndReplays();
      }
    } else {
      resizeCanvas();
      if (state.wasm) {
        if (nextMode === "local") {
          hideOverlay();
          state.snapshot = state.wasm.renderSnapshot(0);
        } else if (nextMode === "replay") {
          if (state.replay.loaded) {
            hideOverlay();
            state.snapshot = state.wasm.renderSnapshot(1);
          } else {
            state.snapshot = null;
            showOverlay(
              "回放工坊 (.ttrep)",
              "选择或拖放由 tank_arena 导出的 .ttrep 回放文件，即可在浏览器中进行 100% 确定性逐帧复盘与时间轴秒跳。"
            );
          }
        } else if (nextMode === "net") {
          if (state.net.inMatch) {
            hideOverlay();
            state.snapshot = state.wasm.renderSnapshot(2);
          } else {
            state.snapshot = null;
            showOverlay(
              "在线联机 (WebSocket + tank_net)",
              "填写服务器 WebSocket 地址（如 ws://127.0.0.1:18080），点击“连接房间”加入大厅或开始比赛。"
            );
          }
        }
      }
    }
    applyTouchMode();
    updateSuperOverlayUi();
    updateHud();
  }

  document.querySelectorAll(".tab-btn").forEach((btn) => {
    btn.addEventListener("click", () => setMode(btn.dataset.mode));
  });

  if (themeSelect) {
    themeSelect.addEventListener("change", (e) => {
      applyTheme(e.target.value);
    });
  }

  if (btnOverlayToggle) {
    btnOverlayToggle.addEventListener("click", () => {
      state.superOverlay = !state.superOverlay;
      updateSuperOverlayUi();
    });
  }

  if (btnHaptics) {
    btnHaptics.addEventListener("click", () => {
      state.hapticsEnabled = !state.hapticsEnabled;
      storageSet("tt_haptics", state.hapticsEnabled ? "1" : "0");
      applyHapticsUi();
      if (state.hapticsEnabled) {
        triggerHaptic(15);
      }
    });
  }

  $("btn-touch-mode").addEventListener("click", () => {
    const order = ["auto", "joystick", "dpad", "off"];
    const idx = order.indexOf(state.touchMode);
    state.touchMode = order[(idx + 1) % order.length];
    applyTouchMode();
  });

  $("btn-fullscreen").addEventListener("click", () => {
    if (!document.fullscreenElement) {
      document.documentElement.requestFullscreen?.().catch(() => {});
    } else {
      document.exitFullscreen?.().catch(() => {});
    }
  });

  // ==========================================================================
  // Mode 1: Local Play vs Laika (with Wave A0 Options & Endgame Takeover)
  // ==========================================================================
  function clearTakeoverState() {
    state.takeover.active = false;
    if (takeoverBar) {
      takeoverBar.classList.add("hidden");
    }
  }

  function startLocalMatch() {
    if (!state.wasm) return;
    clearTakeoverState();
    const count = Number($("local-tanks").value) || 2;
    const arenaBalanced = $("local-rule").value === "1";
    const teamMode = $("local-teams").value === "1";
    const lives = Math.max(1, Math.min(5, Number($("local-lives")?.value) || 1));
    const symmetry = Number($("local-symmetry")?.value) || 0;
    const airdrop = $("local-airdrop")?.value === "1";
    const stormStart = Number($("local-storm")?.value) || 0;
    const seedInput = $("local-seed").value.trim();
    const seed = seedInput !== ""
      ? Math.max(0, Math.floor(Number(seedInput)))
      : Math.floor(Math.random() * 0x7fffffff);

    const ok = state.wasm.localNewEx(
      seed,
      count,
      arenaBalanced,
      teamMode,
      lives,
      symmetry,
      airdrop,
      stormStart
    );
    if (!ok) {
      showOverlay("本地对局初始化失败", state.wasm.lastError());
      return;
    }
    state.localMaxLives = lives;
    hideOverlay();
    state.simAccumMs = 0;
    state.snapshot = state.wasm.renderSnapshot(0);
    updateHud();
  }

  $("btn-local-start").addEventListener("click", startLocalMatch);
  $("btn-local-restart").addEventListener("click", () => {
    if (!state.wasm) return;
    state.wasm.localRestartRound();
    state.snapshot = state.wasm.renderSnapshot(0);
    updateHud();
  });
  $("local-weapon").addEventListener("change", (e) => {
    if (!state.wasm || e.target.value === "") return;
    const slot = state.snapshot && state.snapshot.viewer !== null && state.snapshot.viewer !== undefined
      ? state.snapshot.viewer
      : 0;
    state.wasm.localSetWeapon(slot, Number(e.target.value));
    e.target.value = "";
    state.snapshot = state.wasm.renderSnapshot(0);
  });
  if ($("local-equipment")) {
    $("local-equipment").addEventListener("change", (e) => {
      if (!state.wasm || e.target.value === "") return;
      const slot = state.snapshot && state.snapshot.viewer !== null && state.snapshot.viewer !== undefined
        ? state.snapshot.viewer
        : 0;
      state.wasm.localSetEquipment(slot, Number(e.target.value));
      e.target.value = "";
      state.snapshot = state.wasm.renderSnapshot(0);
    });
  }

  if (btnReturnReplay) {
    btnReturnReplay.addEventListener("click", () => {
      if (!state.replay.loaded) {
        clearTakeoverState();
        return;
      }
      const targetTick = state.takeover.sourceTick || 0;
      clearTakeoverState();
      state.replay.playing = false;
      setMode("replay");
      if (state.wasm) {
        const actual = state.wasm.replaySeek(targetTick);
        state.snapshot = state.wasm.renderSnapshot(1);
        updateReplayUi(actual, state.replay.info?.total_ticks || 0);
        syncReplayTakeoverSelect(state.snapshot);
        updateHud();
      }
    });
  }

  // ==========================================================================
  // Mode 2: Browser `.ttrep` Replay Workshop
  // ==========================================================================
  const replayFileInput = $("replay-file");
  const replayDropzone = $("replay-dropzone");
  const replayScrubber = $("replay-scrubber");
  const replayKillMarkers = $("replay-kill-markers");
  const replayCounter = $("replay-counter");
  const btnReplayPlay = $("btn-replay-play");
  const btnReplayPrev = $("btn-replay-prev");
  const btnReplayNext = $("btn-replay-next");

  function loadReplayText(name, text, options = {}) {
    if (!state.wasm) return false;
    const autoPlay = options.autoPlay !== false;
    const total = state.wasm.replayLoad(text);
    if (!total) {
      showOverlay("回放解析失败", state.wasm.lastError() || "无效的 .ttrep 文件格式");
      return false;
    }
    const info = state.wasm.replayInfo();
    state.replay.loaded = true;
    state.replay.playing = autoPlay;
    state.replay.info = info;
    state.replay.rawText = text;
    state.replay.filename = name;
    state.simAccumMs = 0;

    $("replay-file-label").textContent = `${name} (${info.tank_count}车 · ${total}帧)`;
    replayScrubber.max = String(total);
    replayScrubber.value = "0";
    replayScrubber.disabled = false;
    btnReplayPlay.disabled = false;
    btnReplayPrev.disabled = false;
    btnReplayNext.disabled = false;
    btnReplayPlay.textContent = autoPlay ? "暂停" : "播放";
    if (btnReplayVerify) btnReplayVerify.disabled = false;

    // Render red kill markers along timeline scrubber
    replayKillMarkers.innerHTML = "";
    if (Array.isArray(info.kill_ticks) && total > 0) {
      for (const kt of info.kill_ticks) {
        const mark = document.createElement("span");
        mark.className = "kill-mark";
        mark.style.left = `${(kt / total) * 100}%`;
        mark.title = `Kill @ Tick ${kt}`;
        replayKillMarkers.appendChild(mark);
      }
    }

    hideOverlay();
    state.snapshot = state.wasm.renderSnapshot(1);
    updateReplayUi(0, total);
    syncReplayTakeoverSelect(state.snapshot);
    updateHud();
    return true;
  }

  function syncReplayTakeoverSelect(snap) {
    if (!replayTakeoverSlot || !btnReplayTakeover) return;
    if (!state.replay.loaded || !snap || !Array.isArray(snap.tanks) || snap.tanks.length === 0) {
      state.replay.takeoverSig = "";
      replayTakeoverSlot.disabled = true;
      btnReplayTakeover.disabled = true;
      return;
    }
    const names = snap.names || state.replay.info?.names || [];
    const sig = snap.tanks
      .map((t) => `${t.id}:${t.alive ? 1 : 0}:${names[t.id] || ""}`)
      .join("|");
    if (sig === state.replay.takeoverSig) {
      return;
    }
    state.replay.takeoverSig = sig;

    const prevVal = replayTakeoverSlot.value;
    let firstAlive = null;
    let prevStillAlive = false;

    replayTakeoverSlot.innerHTML = "";
    for (const t of snap.tanks) {
      const opt = document.createElement("option");
      opt.value = String(t.id);
      const label = names[t.id] || `P${t.id + 1}`;
      opt.textContent = t.alive ? `#${t.id + 1} ${label}` : `#${t.id + 1} ${label} (阵亡)`;
      opt.disabled = !t.alive;
      replayTakeoverSlot.appendChild(opt);
      if (t.alive) {
        if (firstAlive === null) firstAlive = String(t.id);
        if (String(t.id) === prevVal) prevStillAlive = true;
      }
    }

    if (prevStillAlive) {
      replayTakeoverSlot.value = prevVal;
    } else if (firstAlive !== null) {
      replayTakeoverSlot.value = firstAlive;
    }
    const hasAlive = firstAlive !== null;
    replayTakeoverSlot.disabled = !hasAlive;
    btnReplayTakeover.disabled = !hasAlive;
  }

  function startReplayTakeover(explicitSlot) {
    if (!state.wasm || !state.replay.loaded) return false;
    const slot =
      typeof explicitSlot === "number" && Number.isFinite(explicitSlot)
        ? explicitSlot
        : Number(replayTakeoverSlot?.value) || 0;
    const curTick = Number(replayScrubber.value) || 0;
    const names = state.snapshot?.names || state.replay.info?.names || [];
    const tankName = names[slot] || `P${slot + 1}`;

    const ok = state.wasm.replayTakeover(slot);
    if (!ok) {
      showOverlay("残局接管失败", state.wasm.lastError() || "当前帧所选坦克无法接管");
      return false;
    }

    state.replay.playing = false;
    state.takeover = {
      active: true,
      sourceTick: curTick,
      slot,
      tankName,
    };
    if (takeoverDesc) {
      takeoverDesc.textContent = `操控 #${slot + 1} ${tankName} (源自回放 Tick ${curTick}，其余坦克由 Laika AI 接管)`;
    }
    if (takeoverBar) {
      takeoverBar.classList.remove("hidden");
    }
    setMode("local");
    return true;
  }

  if (btnReplayTakeover) {
    btnReplayTakeover.addEventListener("click", () => startReplayTakeover());
  }

  function updateReplayUi(cur, total) {
    replayScrubber.value = String(cur);
    replayCounter.textContent = `${cur} / ${total}`;
    btnReplayPlay.textContent = state.replay.playing ? "暂停" : "播放";
  }

  function handleReplayFile(file) {
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => loadReplayText(file.name, String(reader.result || ""));
    reader.readAsText(file, "utf-8");
  }

  replayFileInput.addEventListener("change", (e) => {
    handleReplayFile(e.target.files?.[0]);
    e.target.value = "";
  });

  replayDropzone.addEventListener("dragover", (e) => {
    e.preventDefault();
    replayDropzone.classList.add("dragover");
  });
  replayDropzone.addEventListener("dragleave", () => {
    replayDropzone.classList.remove("dragover");
  });
  replayDropzone.addEventListener("drop", (e) => {
    e.preventDefault();
    replayDropzone.classList.remove("dragover");
    handleReplayFile(e.dataTransfer?.files?.[0]);
  });

  btnReplayPlay.addEventListener("click", () => {
    if (!state.replay.loaded) return;
    if (!state.replay.playing && Number(replayScrubber.value) >= state.replay.info.total_ticks) {
      state.wasm.replaySeek(0);
    }
    state.replay.playing = !state.replay.playing;
    btnReplayPlay.textContent = state.replay.playing ? "暂停" : "播放";
  });

  btnReplayPrev.addEventListener("click", () => {
    if (!state.replay.loaded) return;
    state.replay.playing = false;
    const cur = Math.max(0, Number(replayScrubber.value) - 1);
    const actual = state.wasm.replaySeek(cur);
    state.snapshot = state.wasm.renderSnapshot(1);
    updateReplayUi(actual, state.replay.info.total_ticks);
    syncReplayTakeoverSelect(state.snapshot);
    updateHud();
  });

  btnReplayNext.addEventListener("click", () => {
    if (!state.replay.loaded) return;
    state.replay.playing = false;
    const actual = state.wasm.replayStep();
    state.snapshot = state.wasm.renderSnapshot(1);
    updateReplayUi(actual, state.replay.info.total_ticks);
    syncReplayTakeoverSelect(state.snapshot);
    updateHud();
  });

  $("replay-speed").addEventListener("change", (e) => {
    state.replay.speed = Number(e.target.value) || 1.0;
  });

  replayScrubber.addEventListener("input", (e) => {
    if (!state.replay.loaded) return;
    const target = Number(e.target.value) || 0;
    const actual = state.wasm.replaySeek(target);
    state.snapshot = state.wasm.renderSnapshot(1);
    updateReplayUi(actual, state.replay.info.total_ticks);
    syncReplayTakeoverSelect(state.snapshot);
    updateHud();
  });

  // ==========================================================================
  // Mode 3: WebSocket Online Multiplayer (`tank_net` Binary Bridge)
  // ==========================================================================
  const btnNetConnect = $("btn-net-connect");
  const netStatusEl = $("net-status");
  const netLobbyBar = $("net-lobby-bar");
  const netHostTag = $("net-host-tag");
  const netSeatsEl = $("net-seats");

  function setNetStatus(cls, text) {
    netStatusEl.className = `status-badge ${cls}`;
    netStatusEl.textContent = text;
  }

  function wsSendBytes(u8) {
    if (state.net.ws && state.net.ws.readyState === WebSocket.OPEN && u8 && u8.length > 0) {
      state.net.ws.send(u8);
    }
  }

  function disconnectNet() {
    if (state.net.pingTimer) {
      clearInterval(state.net.pingTimer);
      state.net.pingTimer = null;
    }
    if (state.net.ws) {
      try {
        state.net.ws.close();
      } catch (_) {}
      state.net.ws = null;
    }
    state.net.connected = false;
    state.net.inMatch = false;
    state.net.isHost = false;
    state.net.yourSlot = null;
    state.net.rttMs = null;
    if (state.wasm) state.wasm.netReset();

    btnNetConnect.textContent = "连接房间";
    setNetStatus("offline", "未连接");
    netLobbyBar.classList.add("hidden");
    hudRtt.classList.add("hidden");
    applyTouchMode();
    updateSuperOverlayUi();
    if (state.mode === "net") {
      state.snapshot = null;
      showOverlay("已断开连接", "重新点击“连接房间”加入服务器大厅。");
    }
  }

  function renderLobbySeats(seats) {
    netSeatsEl.innerHTML = "";
    if (!Array.isArray(seats)) return;
    for (const s of seats) {
      const chip = document.createElement("span");
      chip.className = "seat-chip";
      const teamInfo = s.team ? TEAM_COLORS[s.team] : null;
      const roleIcon = s.role === "server_laika" ? "🤖" : s.role === "bot_bridge" ? "⚡" : "🎮";
      chip.innerHTML = `<span>#${s.slot}</span><span>${roleIcon}</span><strong>${escapeHtml(s.name)}</strong>${
        teamInfo ? `<span class="team-badge" style="background:${teamInfo.bg};color:${teamInfo.stroke}">${teamInfo.label}</span>` : ""
      }`;
      netSeatsEl.appendChild(chip);
    }
  }

  function connectNet() {
    if (!state.wasm) return;
    if (state.net.ws) {
      disconnectNet();
      return;
    }

    const url = $("net-url").value.trim() || "ws://127.0.0.1:18080";
    const room = $("net-room").value.trim() || "lobby";
    const name = $("net-name").value.trim() || "WebTank";
    const role = Number($("net-role").value) || 0;
    const team = Number($("net-team").value) || 0;

    state.wasm.netReset();
    setNetStatus("connecting", "连接中...");
    btnNetConnect.textContent = "断开";

    let ws;
    try {
      ws = new WebSocket(url);
    } catch (err) {
      setNetStatus("error", "地址无效");
      btnNetConnect.textContent = "连接房间";
      return;
    }

    ws.binaryType = "arraybuffer";
    state.net.ws = ws;

    ws.onopen = () => {
      state.net.connected = true;
      setNetStatus("online", "已连接");
      netLobbyBar.classList.remove("hidden");
      hudRtt.classList.toggle("hidden", state.mode !== "net");

      wsSendBytes(state.wasm.netEncodeJoin(room, name, role, team));

      // Periodic RTT ping every 2 seconds
      state.net.pingTimer = setInterval(() => {
        wsSendBytes(state.wasm.netEncodePing(Date.now()));
      }, 2000);
      wsSendBytes(state.wasm.netEncodePing(Date.now()));
    };

    ws.onmessage = (ev) => {
      if (!(ev.data instanceof ArrayBuffer)) return;
      const evt = state.wasm.netOnServerMsg(ev.data);
      if (!evt) return;

      switch (evt.type) {
        case "welcome":
          state.net.isHost = Boolean(evt.is_host);
          state.net.yourSlot = evt.your_slot;
          netHostTag.classList.toggle("hidden", !state.net.isHost);
          setNetStatus(
            "online",
            evt.your_slot !== null ? `已就座 #${evt.your_slot}` : "观战中"
          );
          applyTouchMode();
          updateSuperOverlayUi();
          if (state.mode === "net" && !state.net.inMatch) {
            showOverlay(
              `已进入房间: ${evt.room_id}`,
              evt.is_host
                ? "你是房主：可点击上方“+ Laika AI”补充电脑对手，然后点击“开始比赛”。"
                : "等待房主开始比赛..."
            );
          }
          break;

        case "lobby":
          renderLobbySeats(evt.seats);
          if (evt.in_match && !state.net.inMatch) {
            wsSendBytes(state.wasm.netEncodeRequestSnapshot(0));
          }
          break;

        case "match_started":
          state.net.inMatch = true;
          state.net.yourSlot = evt.your_slot;
          state.net.clientTick = 0;
          if (state.mode === "net") {
            hideOverlay();
            state.snapshot = state.wasm.renderSnapshot(2);
            updateHud();
          }
          applyTouchMode();
          updateSuperOverlayUi();
          break;

        case "tick":
          state.net.inMatch = true;
          state.net.clientTick = evt.battle_tick || evt.tick || 0;
          if (evt.need_snapshot) {
            const now = performance.now();
            if (now - state.net.lastSnapReqMs > 400) {
              state.net.lastSnapReqMs = now;
              wsSendBytes(state.wasm.netEncodeRequestSnapshot(state.net.clientTick));
            }
          }
          if (state.mode === "net") {
            hideOverlay();
            setSnapshotWithHaptics(state.wasm.renderSnapshot(2));
            updateHud();
          }
          break;

        case "snapshot":
          state.net.inMatch = true;
          state.net.clientTick = evt.tick || 0;
          if (state.mode === "net") {
            hideOverlay();
            state.snapshot = state.wasm.renderSnapshot(2);
            updateHud();
          }
          break;

        case "pong": {
          const rtt = Math.max(0, Date.now() - Number(evt.client_time_ms));
          state.net.rttMs = rtt;
          hudRtt.textContent = `RTT ${rtt}ms`;
          break;
        }

        case "error":
          setNetStatus("error", evt.message || "协议错误");
          break;
      }
    };

    ws.onerror = () => {
      setNetStatus("error", "连接失败");
    };

    ws.onclose = () => {
      if (state.net.ws === ws) {
        disconnectNet();
      }
    };
  }

  btnNetConnect.addEventListener("click", connectNet);
  $("btn-net-add-laika").addEventListener("click", () => {
    if (!state.wasm) return;
    const team = Number($("net-team").value) || 0;
    wsSendBytes(state.wasm.netEncodeHostAddLaika(team));
  });
  $("btn-net-remove-laika").addEventListener("click", () => {
    if (!state.wasm) return;
    wsSendBytes(state.wasm.netEncodeHostRemoveLaika());
  });
  $("btn-net-start").addEventListener("click", () => {
    if (!state.wasm) return;
    wsSendBytes(state.wasm.netEncodeHostStart(0, false));
  });
  $("btn-net-restart").addEventListener("click", () => {
    if (!state.wasm) return;
    wsSendBytes(state.wasm.netEncodeHostRestart());
  });

  // ==========================================================================
  // Mode 4: Ladder Leaderboard, Featured Replay Plaza & Replay Verification
  // ==========================================================================
  function showToast(message, tone = "info", durationMs = 5200) {
    if (!appToast) return;
    if (state.ladder.toastTimer) {
      clearTimeout(state.ladder.toastTimer);
      state.ladder.toastTimer = null;
    }
    appToast.textContent = message;
    appToast.className = `app-toast${tone === "success" ? " toast-success" : tone === "error" ? " toast-error" : tone === "warn" ? " toast-warn" : ""}`;
    state.ladder.toastTimer = setTimeout(() => {
      appToast.classList.add("hidden");
      state.ladder.toastTimer = null;
    }, durationMs);
  }

  function deriveHttpBaseFromWs(wsUrl) {
    const raw = String(wsUrl || "").trim();
    if (!raw) return "http://127.0.0.1:18080";
    let http = raw
      .replace(/^wss:\/\//i, "https://")
      .replace(/^ws:\/\//i, "http://");
    if (!/^https?:\/\//i.test(http)) {
      http = `http://${http}`;
    }
    return http.replace(/\/+$/, "");
  }

  function getLadderApiBase() {
    const val = ladderApiUrlInput ? ladderApiUrlInput.value.trim() : "";
    if (val) return deriveHttpBaseFromWs(val);
    return deriveHttpBaseFromWs($("net-url")?.value || "ws://127.0.0.1:18080");
  }

  function syncLadderUrlFromNet() {
    if (!ladderApiUrlInput || state.ladder.customUrl) return;
    ladderApiUrlInput.value = deriveHttpBaseFromWs($("net-url")?.value || "ws://127.0.0.1:18080");
  }

  function setLadderStatus(cls, text) {
    if (!ladderStatusEl) return;
    ladderStatusEl.className = `status-badge ${cls}`;
    ladderStatusEl.textContent = text;
  }

  function setReplaysBadge(cls, text) {
    if (!replaysSourceBadge) return;
    replaysSourceBadge.className = `status-badge ${cls}`;
    replaysSourceBadge.textContent = text;
  }

  function trackBadgeHtml(trackSlug) {
    const meta = TRACK_META[trackSlug] || { label: trackSlug || "未知赛道", cls: "track-code-bot-ffa" };
    return `<span class="track-badge ${meta.cls}" title="${escapeHtml(trackSlug || "")}">${escapeHtml(meta.label)}</span>`;
  }

  function formatUnixTime(unixSec) {
    if (!unixSec) return "本地演示";
    try {
      const d = new Date(Number(unixSec) * 1000);
      if (Number.isNaN(d.getTime())) return "--";
      return d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" });
    } catch (_) {
      return "--";
    }
  }

  function buildOfflineLadderFallback() {
    return {
      version: 1,
      updated_unix: 0,
      players: [
        {
          name: "Laika (Official 1500)",
          track: "classic-human",
          rating: 1500.0,
          rd: 30.0,
          matches: 0,
          wins: 0,
          losses: 0,
          draws: 0,
          gatekeeper_passed: true,
          is_anchor: true,
        },
        {
          name: "Laika (Official 1500)",
          track: "code-bot-ffa",
          rating: 1500.0,
          rd: 30.0,
          matches: 0,
          wins: 0,
          losses: 0,
          draws: 0,
          gatekeeper_passed: true,
          is_anchor: true,
        },
        {
          name: "Laika (Official 1500)",
          track: "human-ai-mixed",
          rating: 1500.0,
          rd: 30.0,
          matches: 0,
          wins: 0,
          losses: 0,
          draws: 0,
          gatekeeper_passed: true,
          is_anchor: true,
        },
        {
          name: "Laika (Official 1500)",
          track: "team-arena",
          rating: 1500.0,
          rd: 30.0,
          matches: 0,
          wins: 0,
          losses: 0,
          draws: 0,
          gatekeeper_passed: true,
          is_anchor: true,
        },
      ],
      recent_matches: [],
    };
  }

  function renderLadderTable() {
    if (!ladderTbody) return;
    const track = state.ladder.track;
    if (ladderTrackCaption) {
      ladderTrackCaption.textContent =
        track === "all"
          ? "全部 4 条官方赛道"
          : `${TRACK_META[track]?.label || track} (${track})`;
    }

    const snap = state.ladder.snapshot || buildOfflineLadderFallback();
    const players = Array.isArray(snap.players) ? snap.players : [];
    const filtered = players
      .filter((p) => track === "all" || p.track === track)
      .slice()
      .sort((a, b) => {
        const diff = (Number(b.rating) || 0) - (Number(a.rating) || 0);
        if (Math.abs(diff) > 1e-6) return diff;
        if (Boolean(b.is_anchor) !== Boolean(a.is_anchor)) return b.is_anchor ? 1 : -1;
        return (Number(b.matches) || 0) - (Number(a.matches) || 0);
      });

    if (ladderUpdatedAt) {
      ladderUpdatedAt.textContent = state.ladder.offline
        ? "离线演示 · 未连接服务端"
        : `更新于 ${formatUnixTime(snap.updated_unix)} · ${filtered.length} 名选手`;
    }

    if (filtered.length === 0) {
      ladderTbody.innerHTML =
        `<tr><td colspan="5" class="ladder-empty">当前赛道暂无选手记录，可在「回放工坊」上传 .ttrep 提交验真入榜！</td></tr>`;
      return;
    }

    const rows = filtered.map((p, idx) => {
      const rank = idx + 1;
      const rankCls = rank <= 3 ? ` rank-${rank}` : "";
      const anchorBadge = p.is_anchor
        ? `<span class="badge-pill badge-anchor" title="官方基准守门员 (锚定 1500 分)">官方守门员</span>`
        : "";
      const gkBadge = p.gatekeeper_passed
        ? `<span class="badge-pill badge-gatekeeper" title="已击败官方守门员通过试炼">已过试炼</span>`
        : "";
      const ratingNum = Math.round(Number(p.rating) || 1500);
      const rdNum = Math.round(Number(p.rd) || 0);
      const w = Number(p.wins) || 0;
      const l = Number(p.losses) || 0;
      const d = Number(p.draws) || 0;
      return (
        `<tr class="${p.is_anchor ? "row-anchor" : ""}">` +
          `<td class="col-rank"><span class="rank-badge${rankCls}">${rank}</span></td>` +
          `<td><div class="player-cell"><span class="player-name">${escapeHtml(p.name || "Unknown")}</span>${anchorBadge}${gkBadge}</div></td>` +
          `<td>${trackBadgeHtml(p.track)}</td>` +
          `<td><span class="rating-val">${ratingNum}</span><span class="rd-val">±${rdNum}</span></td>` +
          `<td class="record-val"><span class="record-w">${w}</span>-<span class="record-l">${l}</span>-<span class="record-d">${d}</span></td>` +
        `</tr>`
      );
    });

    if (state.ladder.offline) {
      rows.push(
        `<tr><td colspan="5" class="ladder-empty">⚠️ 无法连接天梯服务 (<code>${escapeHtml(getLadderApiBase())}</code>)，当前显示官方守门员基准预览。启动 <code>tank_server</code> 后点击「刷新榜单」即可实时同步。</td></tr>`
      );
    }

    ladderTbody.innerHTML = rows.join("");
  }

  function renderReplayPlaza() {
    if (!replayPlazaList) return;
    const track = state.ladder.track;

    if (state.ladder.replaysOffline) {
      if (replaysCountCaption) {
        replaysCountCaption.textContent = "离线回退 · 支持本地拖放 .ttrep 或试玩内置实时对战";
      }
      replayPlazaList.innerHTML =
        `<div class="replay-item offline-fallback">` +
          `<div class="replay-item-head">` +
            `<span class="replay-item-title">📦 离线示例入口 · 本地 .ttrep 回放与内置残局试玩</span>` +
            `<span class="status-badge connecting">离线模式</span>` +
          `</div>` +
          `<div class="replay-item-meta">` +
            `${trackBadgeHtml("code-bot-ffa")}` +
            `<span>未检测到在线回放服务 (${escapeHtml(getLadderApiBase())})，可直接导入本地 <code>.ttrep</code> 录像观看与接管，或立刻进入本地 WASM 实时对局。</span>` +
          `</div>` +
          `<div class="replay-item-actions">` +
            `<button class="btn btn-primary btn-sm" data-offline-action="import">📂 导入本地 .ttrep 回放</button>` +
            `<button class="btn btn-takeover btn-sm" data-offline-action="demo">⚡ 启动内置实时对战</button>` +
          `</div>` +
        `</div>`;
      return;
    }

    const allReplays = Array.isArray(state.ladder.replays) ? state.ladder.replays : [];
    const filtered = allReplays.filter((r) => track === "all" || r.track === track);

    if (replaysCountCaption) {
      replaysCountCaption.textContent = `共 ${filtered.length} 场验真回放 · 100% 确定性还原`;
    }

    if (filtered.length === 0) {
      replayPlazaList.innerHTML =
        `<div class="ladder-empty">当前赛道暂无已归档回放。<br>前往「回放工坊」加载 <code>.ttrep</code> 并点击「📤 提交验真入榜」，即可分享到回放广场！</div>`;
      return;
    }

    replayPlazaList.innerHTML = filtered
      .map((item) => {
        const title = item.filename || item.id;
        const ticks = Number(item.total_ticks) || 0;
        const secs = (ticks / 25).toFixed(1);
        const kb = ((Number(item.bytes) || 0) / 1024).toFixed(1);
        const shortHash = String(item.verified_checksum || "").slice(0, 10) || "verified";
        const participants = Array.isArray(item.participants) ? item.participants : [];
        const scores = Array.isArray(item.scores) ? item.scores : [];
        const pHtml = participants
          .map((name, idx) => {
            const sc = scores[idx] !== undefined ? scores[idx] : 0;
            return `<span class="replay-p-chip">${escapeHtml(name)}<strong>${sc}</strong></span>`;
          })
          .join("");

        return (
          `<div class="replay-item" data-replay-id="${escapeHtml(item.id)}">` +
            `<div class="replay-item-head">` +
              `<span class="replay-item-title">${escapeHtml(title)}</span>` +
              `<span class="checksum-chip" title="确定性验真校验和: ${escapeHtml(item.verified_checksum || "")}">✓ ${escapeHtml(shortHash)}</span>` +
            `</div>` +
            `<div class="replay-item-meta">` +
              `${trackBadgeHtml(item.track)}` +
              `<span>${ticks} 帧 (${secs}s)</span>` +
              `<span>· ${kb} KB</span>` +
            `</div>` +
            `<div class="replay-participants">${pHtml || `<span class="replay-p-chip">未知参战方</span>`}</div>` +
            `<div class="replay-item-actions">` +
              `<button class="btn btn-primary btn-sm" data-plaza-action="watch" data-replay-id="${escapeHtml(item.id)}" data-replay-name="${escapeHtml(title)}">▶ 浏览器回放</button>` +
              `<button class="btn btn-takeover btn-sm" data-plaza-action="takeover" data-replay-id="${escapeHtml(item.id)}" data-replay-name="${escapeHtml(title)}">🎮 一键残局接管</button>` +
            `</div>` +
          `</div>`
        );
      })
      .join("");
  }

  async function fetchJsonWithTimeout(url, options = {}, timeoutMs = 4500) {
    const controller = typeof AbortController === "function" ? new AbortController() : null;
    const timer = controller ? setTimeout(() => controller.abort(), timeoutMs) : null;
    try {
      const resp = await fetch(url, {
        ...options,
        signal: controller ? controller.signal : undefined,
      });
      if (!resp.ok) {
        const errBody = await resp.text().catch(() => "");
        throw new Error(`HTTP ${resp.status}${errBody ? `: ${errBody.slice(0, 120)}` : ""}`);
      }
      return await resp.json();
    } finally {
      if (timer) clearTimeout(timer);
    }
  }

  async function fetchTextWithTimeout(url, timeoutMs = 6000) {
    const controller = typeof AbortController === "function" ? new AbortController() : null;
    const timer = controller ? setTimeout(() => controller.abort(), timeoutMs) : null;
    try {
      const resp = await fetch(url, { signal: controller ? controller.signal : undefined });
      if (!resp.ok) {
        throw new Error(`HTTP ${resp.status} ${resp.statusText}`);
      }
      return await resp.text();
    } finally {
      if (timer) clearTimeout(timer);
    }
  }

  async function refreshLadderAndReplays() {
    if (state.ladder.loading) return;
    state.ladder.loading = true;
    state.ladder.loadedOnce = true;
    const base = getLadderApiBase();

    setLadderStatus("connecting", "同步中...");
    setReplaysBadge("connecting", "加载中...");
    if (btnLadderRefresh) btnLadderRefresh.disabled = true;

    const [ladderRes, replaysRes] = await Promise.allSettled([
      fetchJsonWithTimeout(`${base}/api/ladder`),
      fetchJsonWithTimeout(`${base}/api/replays`),
    ]);

    if (ladderRes.status === "fulfilled" && ladderRes.value && Array.isArray(ladderRes.value.players)) {
      state.ladder.snapshot = ladderRes.value;
      state.ladder.offline = false;
      setLadderStatus("online", "在线 · 已同步");
    } else {
      state.ladder.snapshot = buildOfflineLadderFallback();
      state.ladder.offline = true;
      setLadderStatus("error", "离线演示模式");
    }

    if (replaysRes.status === "fulfilled" && Array.isArray(replaysRes.value)) {
      state.ladder.replays = replaysRes.value;
      state.ladder.replaysOffline = false;
      setReplaysBadge("online", `在线 (${replaysRes.value.length})`);
    } else {
      state.ladder.replays = [];
      state.ladder.replaysOffline = true;
      setReplaysBadge("error", "离线模式");
    }

    renderLadderTable();
    renderReplayPlaza();

    state.ladder.loading = false;
    if (btnLadderRefresh) btnLadderRefresh.disabled = false;
  }

  async function openPlazaReplay(replayId, replayName, doTakeover) {
    if (!state.wasm) {
      showToast("WASM 引擎尚未就绪，请稍候重试。", "warn");
      return;
    }
    const base = getLadderApiBase();
    const url = `${base}/api/replays/${encodeURIComponent(replayId)}`;
    showToast(doTakeover ? `正在拉取残局录像: ${replayName}...` : `正在加载回放: ${replayName}...`, "info", 3000);

    let ttrepText;
    try {
      ttrepText = await fetchTextWithTimeout(url);
    } catch (err) {
      showToast(`无法获取回放 ${replayName}: ${err.message}`, "error");
      return;
    }

    setMode("replay");
    const ok = loadReplayText(replayName, ttrepText, { autoPlay: !doTakeover });
    if (!ok) {
      showToast(`回放 ${replayName} 解析失败`, "error");
      return;
    }

    if (!doTakeover) {
      showToast(`▶ 开始播放回放: ${replayName}`, "success", 3200);
      return;
    }

    // Choose an exciting mid-match moment (just before first kill, or 35% of total_ticks)
    const info = state.replay.info || {};
    const total = Number(info.total_ticks) || 0;
    const killTicks = Array.isArray(info.kill_ticks) ? info.kill_ticks : [];
    let targetTick = Math.floor(total * 0.35);
    if (killTicks.length > 0) {
      const firstKill = Number(killTicks[0]) || 0;
      targetTick = firstKill > 40 ? firstKill - 30 : Math.floor(firstKill * 0.65);
    }
    targetTick = Math.max(0, Math.min(Math.max(0, total - 1), targetTick));

    let actualTick = state.wasm.replaySeek(targetTick);
    let snap = state.wasm.renderSnapshot(1);
    let aliveTank = pickTakeoverTank(snap);

    // Fallback earlier if everyone happens to be dead at targetTick
    if (!aliveTank && actualTick > 0) {
      const retryTick = Math.max(0, actualTick - 50);
      actualTick = state.wasm.replaySeek(retryTick);
      snap = state.wasm.renderSnapshot(1);
      aliveTank = pickTakeoverTank(snap);
    }
    if (!aliveTank) {
      actualTick = state.wasm.replaySeek(0);
      snap = state.wasm.renderSnapshot(1);
      aliveTank = pickTakeoverTank(snap);
    }

    state.snapshot = snap;
    updateReplayUi(actualTick, total);
    syncReplayTakeoverSelect(snap);

    if (!aliveTank) {
      showToast("未找到可接管的存活坦克，已为您停留在回放工坊。", "warn");
      return;
    }

    if (replayTakeoverSlot) {
      replayTakeoverSlot.value = String(aliveTank.id);
    }
    if (startReplayTakeover(aliveTank.id)) {
      const names = snap?.names || info.names || [];
      const label = names[aliveTank.id] || `P${aliveTank.id + 1}`;
      showToast(`🎮 已接管 #${aliveTank.id + 1} ${label} (Tick ${actualTick})，立即开战！`, "success", 4200);
    }
  }

  function pickTakeoverTank(snap) {
    if (!snap || !Array.isArray(snap.tanks)) return null;
    const slot0 = snap.tanks.find((t) => t.id === 0 && t.alive);
    if (slot0) return slot0;
    return snap.tanks.find((t) => t.alive) || null;
  }

  async function verifyCurrentReplayToLadder() {
    if (!state.replay.loaded || !state.replay.rawText) {
      showToast("请先在回放工坊加载一个 .ttrep 回放文件。", "warn");
      return;
    }
    const base = getLadderApiBase();
    const track = replayVerifyTrack ? replayVerifyTrack.value : "code-bot-ffa";
    const payload = {
      track,
      ttrep_text: state.replay.rawText,
      claimed_checksum: null,
      record_to_ladder: true,
      replay_name: state.replay.filename || "web-upload.ttrep",
    };

    if (btnReplayVerify) {
      btnReplayVerify.disabled = true;
      btnReplayVerify.textContent = "⏳ 验真中...";
    }

    try {
      const res = await fetchJsonWithTimeout(
        `${base}/api/verify-replay`,
        {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(payload),
        },
        12000
      );

      const v = res && res.verification ? res.verification : null;
      if (!v) {
        showToast("服务端返回了非预期的验真响应格式。", "error");
        return;
      }

      const shortChecksum = String(v.final_checksum || "").slice(0, 12) || "-";
      const deltas = Array.isArray(res.recorded_match?.rating_deltas)
        ? res.recorded_match.rating_deltas
        : [];
      const deltaStr = deltas.length
        ? "\n评分变动: " +
          deltas
            .map(([name, delta]) => {
              const num = Number(delta) || 0;
              return `${name} ${num >= 0 ? "+" : ""}${num.toFixed(1)}`;
            })
            .join(" · ")
        : "";

      if (v.valid) {
        const recTag = res.recorded_match ? "并已计入天梯榜单" : "（未计榜）";
        showToast(
          `✅ 验真通过${recTag}！\n校验和: ${shortChecksum} · ${v.rounds} 回合 / ${v.total_ticks} 帧${deltaStr}`,
          "success",
          7000
        );
        if (state.ladder.loadedOnce) {
          refreshLadderAndReplays();
        }
      } else {
        showToast(
          `❌ 回放验真未通过: ${v.reason || "校验失败"}\n校验和: ${shortChecksum}`,
          "error",
          6500
        );
      }
    } catch (err) {
      showToast(
        `❌ 提交验真失败 (${base}/api/verify-replay)\n${err.message}`,
        "error",
        6500
      );
    } finally {
      if (btnReplayVerify) {
        btnReplayVerify.disabled = !state.replay.loaded;
        btnReplayVerify.textContent = "📤 提交验真入榜";
      }
    }
  }

  if (btnReplayVerify) {
    btnReplayVerify.addEventListener("click", verifyCurrentReplayToLadder);
  }

  if ($("net-url")) {
    $("net-url").addEventListener("input", syncLadderUrlFromNet);
  }

  if (ladderApiUrlInput) {
    ladderApiUrlInput.addEventListener("input", () => {
      state.ladder.customUrl = ladderApiUrlInput.value.trim().length > 0;
    });
    ladderApiUrlInput.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        refreshLadderAndReplays();
      }
    });
  }

  if (btnLadderRefresh) {
    btnLadderRefresh.addEventListener("click", refreshLadderAndReplays);
  }

  if (ladderTrackPills) {
    ladderTrackPills.addEventListener("click", (e) => {
      const pill = e.target.closest(".track-pill");
      if (!pill) return;
      const track = pill.dataset.track || "all";
      state.ladder.track = track;
      ladderTrackPills.querySelectorAll(".track-pill").forEach((el) => {
        el.classList.toggle("active", el === pill);
      });
      renderLadderTable();
      renderReplayPlaza();
    });
  }

  if (replayPlazaList) {
    replayPlazaList.addEventListener("click", (e) => {
      const btn = e.target.closest("button");
      if (!btn) return;
      const offlineAct = btn.dataset.offlineAction;
      if (offlineAct === "import") {
        setMode("replay");
        if (replayFileInput) replayFileInput.click();
        return;
      }
      if (offlineAct === "demo") {
        setMode("local");
        startLocalMatch();
        return;
      }
      const plazaAct = btn.dataset.plazaAction;
      const replayId = btn.dataset.replayId;
      const replayName = btn.dataset.replayName || replayId;
      if (plazaAct === "watch" && replayId) {
        openPlazaReplay(replayId, replayName, false);
      } else if (plazaAct === "takeover" && replayId) {
        openPlazaReplay(replayId, replayName, true);
      }
    });
  }

  syncLadderUrlFromNet();

  // ==========================================================================
  // HUD Scoreboard Rendering
  // ==========================================================================
  function escapeHtml(str) {
    return String(str)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function tankColor(id, team) {
    if (team && TEAM_COLORS[team]) {
      return TEAM_COLORS[team].stroke;
    }
    return TANK_PALETTE[id % TANK_PALETTE.length];
  }

  function updateHud() {
    const snap = state.snapshot;
    if (!snap) {
      hudRound.textContent = "-";
      hudTick.textContent = "0";
      hudPhase.textContent = "IDLE";
      hudPhase.className = "hud-chip";
      hudScores.innerHTML = "";
      return;
    }

    hudRound.textContent = String(snap.round);
    hudTick.textContent = String(snap.tick);
    hudPhase.textContent = String(snap.phase || "playing").toUpperCase();
    hudPhase.className = `hud-chip phase-${snap.phase || "playing"}`;

    const names = snap.names || [];
    const teams = snap.teams || [];
    const scores = snap.scores || [];
    const tankMap = new Map();
    let multiLivesActive = state.mode === "local" && state.localMaxLives > 1;
    for (const t of snap.tanks || []) {
      tankMap.set(t.id, t);
      if ((t.lives ?? 1) > 1 || (t.respawn_delay ?? 0) > 0) {
        multiLivesActive = true;
      }
    }

    const parts = [];
    for (let i = 0; i < scores.length; i++) {
      const team = teams[i] || null;
      const color = tankColor(i, team);
      const tInfo = tankMap.get(i);
      const alive = tInfo ? tInfo.alive : true;
      const lives = tInfo && typeof tInfo.lives === "number" ? tInfo.lives : 1;
      const label = names[i] || `P${i + 1}`;
      const teamBadge = team && TEAM_COLORS[team]
        ? `<span class="team-badge" style="background:${TEAM_COLORS[team].bg};color:${TEAM_COLORS[team].stroke}">${TEAM_COLORS[team].label}</span>`
        : "";
      const livesHtml = multiLivesActive && lives > 0
        ? `<span class="lives-pips" title="剩余生命: ${lives}">${"●".repeat(Math.min(5, lives))}</span>`
        : "";
      parts.push(
        `<span class="score-pill${alive ? "" : " dead"}">` +
          `<span class="score-dot" style="background:${color}"></span>` +
          `${teamBadge}<span>${escapeHtml(label)}</span>` +
          `${livesHtml}` +
          `<span class="score-val">${scores[i]}</span>` +
        `</span>`
      );
    }
    hudScores.innerHTML = parts.join("");
  }

  // ==========================================================================
  // Spectator / Replay 2-Bounce Aim Trajectory Preview (Fairness-Safe)
  // ==========================================================================
  function intersectRaySegment(ox, oy, dx, dy, x1, y1, x2, y2) {
    const sx = x2 - x1;
    const sy = y2 - y1;
    const denom = dx * sy - dy * sx;
    if (Math.abs(denom) < 1e-8) return null;
    const qpx = x1 - ox;
    const qpy = y1 - oy;
    const t = (qpx * sy - qpy * sx) / denom;
    if (t <= 1e-4) return null;
    const u = (qpx * dy - qpy * dx) / denom;
    if (u < -1e-4 || u > 1 + 1e-4) return null;
    return { t, hx: ox + dx * t, hy: oy + dy * t, sx, sy };
  }

  function traceTwoBounceTrajectory(startX, startY, angleDeg, walls, maxTotalDist) {
    const rad = (angleDeg * Math.PI) / 180;
    let dx = Math.sin(rad);
    let dy = -Math.cos(rad);
    let ox = startX;
    let oy = startY;
    let remaining = maxTotalDist;
    const points = [[ox, oy]];
    const bounces = [];

    for (let bounce = 0; bounce < 3 && remaining > 1; bounce++) {
      let best = null;
      for (let i = 0; i < walls.length; i++) {
        const seg = walls[i];
        const hit = intersectRaySegment(ox, oy, dx, dy, seg[0], seg[1], seg[2], seg[3]);
        if (hit && hit.t < remaining && (!best || hit.t < best.t)) {
          best = hit;
        }
      }
      if (!best) {
        points.push([ox + dx * remaining, oy + dy * remaining]);
        break;
      }
      points.push([best.hx, best.hy]);
      remaining -= best.t;
      if (bounce < 2) {
        bounces.push([best.hx, best.hy]);
        const segLen = Math.hypot(best.sx, best.sy) || 1;
        let nx = -best.sy / segLen;
        let ny = best.sx / segLen;
        const dot = dx * nx + dy * ny;
        dx = dx - 2 * dot * nx;
        dy = dy - 2 * dot * ny;
        ox = best.hx + dx * 0.6;
        oy = best.hy + dy * 0.6;
      }
    }
    return { points, bounces };
  }

  function drawSuperOverlay(snap) {
    if (!state.superOverlay || !canUseSuperOverlay()) return;
    const walls = snap.walls || [];
    if (!walls.length) return;
    const maxDist = snap.scale * 4.5;
    const alphas = [0.42, 0.26, 0.14];

    for (const t of snap.tanks || []) {
      if (!t.alive) continue;
      const s = t.tank_scale || snap.scale * 0.0055;
      const rad = (t.angle * Math.PI) / 180;
      const muzzleX = t.x + Math.sin(rad) * 44 * s;
      const muzzleY = t.y - Math.cos(rad) * 44 * s;
      const color = tankColor(t.id, t.team);
      const { points, bounces } = traceTwoBounceTrajectory(
        muzzleX,
        muzzleY,
        t.angle,
        walls,
        maxDist
      );

      ctx.save();
      ctx.strokeStyle = color;
      ctx.lineWidth = Math.max(1.1, snap.scale * 0.022);
      ctx.setLineDash([4, 4]);
      for (let i = 0; i < points.length - 1; i++) {
        ctx.globalAlpha = alphas[Math.min(i, alphas.length - 1)];
        ctx.beginPath();
        ctx.moveTo(points[i][0], points[i][1]);
        ctx.lineTo(points[i + 1][0], points[i + 1][1]);
        ctx.stroke();
      }
      ctx.setLineDash([]);
      ctx.fillStyle = color;
      ctx.globalAlpha = 0.6;
      for (const bp of bounces) {
        ctx.beginPath();
        ctx.arc(bp[0], bp[1], Math.max(1.8, snap.scale * 0.036), 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.restore();
    }
  }

  // ==========================================================================
  // TeamPing Display Throttling, Spatial/Kind Dedup & Urgency Capping
  // ==========================================================================
  function pingUrgency(kind) {
    if (kind === "focus" || kind === "mine_warning") return 3;
    if (kind === "take_crate") return 2;
    return 1;
  }

  function filterDisplayPings(pings, currentTick, scale) {
    if (!Array.isArray(pings) || pings.length === 0) return [];
    const nowTick = Number(currentTick) || 0;
    const dedupDist = Math.max(0, Number(scale) || 0) * PING_DEDUP_RADIUS_CELLS;

    const fresh = [];
    for (let i = 0; i < pings.length; i++) {
      const p = pings[i];
      if (!p) continue;
      const pTick = Number(p.tick) || 0;
      if (pTick > nowTick) continue;
      if (nowTick - pTick > PING_DISPLAY_LIFETIME_TICKS) continue;
      fresh.push({ ping: p, tick: pTick, urgency: pingUrgency(p.kind), idx: i });
    }
    if (fresh.length === 0) return [];

    // Step 1: newest-first spatial + kind deduplication within the same team
    fresh.sort((a, b) => {
      if (b.tick !== a.tick) return b.tick - a.tick;
      if (b.urgency !== a.urgency) return b.urgency - a.urgency;
      return b.idx - a.idx;
    });

    const deduped = [];
    for (const item of fresh) {
      const p = item.ping;
      let duplicate = false;
      for (const kept of deduped) {
        const kp = kept.ping;
        if (kp.team !== p.team) continue;
        if (kp.kind === p.kind) {
          duplicate = true;
          break;
        }
        const dist = Math.hypot((kp.x || 0) - (p.x || 0), (kp.y || 0) - (p.y || 0));
        if (dist <= dedupDist) {
          duplicate = true;
          break;
        }
      }
      if (!duplicate) {
        deduped.push(item);
      }
    }

    // Step 2: prioritize highest urgency then newest; cap <= 2 per team and <= 4 total
    deduped.sort((a, b) => {
      if (b.urgency !== a.urgency) return b.urgency - a.urgency;
      if (b.tick !== a.tick) return b.tick - a.tick;
      return b.idx - a.idx;
    });

    const teamCounts = new Map();
    const out = [];
    for (const item of deduped) {
      if (out.length >= PING_MAX_TOTAL) break;
      const teamKey = item.ping.team ?? 0;
      const count = teamCounts.get(teamKey) || 0;
      if (count >= PING_MAX_PER_TEAM) continue;
      teamCounts.set(teamKey, count + 1);
      out.push(item.ping);
    }
    return out;
  }

  // ==========================================================================
  // DPR-Scaled Responsive Canvas2D Renderer
  // ==========================================================================
  function resizeCanvas() {
    const rect = stageWrap.getBoundingClientRect();
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const w = Math.max(1, Math.floor(rect.width * dpr));
    const h = Math.max(1, Math.floor(rect.height * dpr));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
  }
  window.addEventListener("resize", resizeCanvas);

  function renderFrame(nowMs) {
    resizeCanvas();
    const cw = canvas.width;
    const ch = canvas.height;
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, cw, ch);

    const snap = state.snapshot;
    if (!snap || !snap.width || !snap.height || !snap.scale) {
      return;
    }

    const worldW = snap.width * snap.scale;
    const worldH = snap.height * snap.scale;
    const pad = Math.max(snap.wall_thickness * 1.4, snap.scale * 0.28);
    const fitScale = Math.min(cw / (worldW + pad * 2), ch / (worldH + pad * 2));
    const ox = (cw - worldW * fitScale) / 2;
    const oy = (ch - worldH * fitScale) / 2;

    ctx.save();
    ctx.translate(ox, oy);
    ctx.scale(fitScale, fitScale);

    const theme = getTheme();

    // 1. Arena Floor + Subtle Cell Grid
    ctx.fillStyle = theme.floor;
    ctx.fillRect(0, 0, worldW, worldH);

    ctx.strokeStyle = theme.grid;
    ctx.lineWidth = Math.max(0.8, snap.scale * 0.015);
    ctx.beginPath();
    for (let x = 1; x < snap.width; x++) {
      ctx.moveTo(x * snap.scale, 0);
      ctx.lineTo(x * snap.scale, worldH);
    }
    for (let y = 1; y < snap.height; y++) {
      ctx.moveTo(0, y * snap.scale);
      ctx.lineTo(worldW, y * snap.scale);
    }
    ctx.stroke();

    // 2. El Toro Trails
    for (const tr of snap.toro_trails || []) {
      const c = tr.corners;
      if (!c || c.length < 4) continue;
      const alpha = Math.max(0.08, 0.45 - tr.age * 0.1);
      ctx.fillStyle = `rgba(249, 115, 22, ${alpha})`;
      ctx.beginPath();
      ctx.moveTo(c[0][0], c[0][1]);
      ctx.lineTo(c[1][0], c[1][1]);
      ctx.lineTo(c[2][0], c[2][1]);
      ctx.lineTo(c[3][0], c[3][1]);
      ctx.closePath();
      ctx.fill();
    }

    // 3. Crates
    for (const cr of snap.crates || []) {
      const half = 10 * cr.scale;
      const ws = WEAPON_STYLE[cr.weapon] || WEAPON_STYLE.bullet;
      ctx.save();
      ctx.translate(cr.x, cr.y);
      ctx.rotate((cr.angle * Math.PI) / 180);
      ctx.globalAlpha = cr.landed ? 1 : 0.72;
      ctx.fillStyle = theme.crateBg;
      ctx.strokeStyle = ws.color;
      ctx.lineWidth = Math.max(1.2, half * 0.16);
      ctx.fillRect(-half, -half, half * 2, half * 2);
      ctx.strokeRect(-half, -half, half * 2, half * 2);

      ctx.fillStyle = ws.color;
      ctx.font = `800 ${Math.max(8, half * 1.25)}px sans-serif`;
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText(ws.letter, 0, half * 0.06);
      ctx.restore();
    }

    // 3b. Airdrops (3s Pulsing Warning Rings & Landed Glowing Golden Crates)
    const adPulse = 0.5 + 0.5 * Math.sin(nowMs * 0.009);
    for (const ad of snap.airdrops || []) {
      const meta = AIRDROP_REWARD_META[ad.reward_name] || {
        icon: "★",
        label: ad.reward_name || "空投",
        color: "#facc15",
      };
      ctx.save();
      if (ad.ticks_left > 0) {
        const total = Math.max(1, ad.total_ticks || 75);
        const progress = Math.max(0, Math.min(1, 1 - ad.ticks_left / total));
        const outerR = snap.scale * (0.36 + 0.08 * adPulse);
        const innerR = snap.scale * Math.max(0.08, 0.36 * (1 - progress * 0.78));

        // Soft pulsing danger/beacon fill
        ctx.beginPath();
        ctx.arc(ad.x, ad.y, outerR, 0, Math.PI * 2);
        ctx.fillStyle = `rgba(250, 204, 21, ${0.12 + 0.12 * adPulse})`;
        ctx.fill();
        ctx.strokeStyle = `rgba(250, 204, 21, ${0.55 + 0.35 * adPulse})`;
        ctx.lineWidth = Math.max(1.6, snap.scale * 0.036);
        ctx.setLineDash([4, 3]);
        ctx.stroke();
        ctx.setLineDash([]);

        // Countdown radial progress arc
        ctx.beginPath();
        ctx.arc(
          ad.x,
          ad.y,
          outerR * 0.86,
          -Math.PI / 2,
          -Math.PI / 2 + Math.PI * 2 * progress
        );
        ctx.strokeStyle = "#f59e0b";
        ctx.lineWidth = Math.max(2.2, snap.scale * 0.05);
        ctx.stroke();

        // Shrinking drop target ring
        ctx.beginPath();
        ctx.arc(ad.x, ad.y, innerR, 0, Math.PI * 2);
        ctx.strokeStyle = "#fef08a";
        ctx.lineWidth = Math.max(1.3, snap.scale * 0.028);
        ctx.stroke();

        // Countdown label
        const secs = (ad.ticks_left / 25).toFixed(1);
        ctx.font = `800 ${Math.max(8, snap.scale * 0.17)}px sans-serif`;
        ctx.textAlign = "center";
        ctx.textBaseline = "bottom";
        ctx.fillStyle = "#fef08a";
        ctx.fillText(`📦 ${meta.label} ${secs}s`, ad.x, ad.y - outerR - 2);
      } else {
        // Landed high-value glowing golden crate
        const half = snap.scale * 0.21;
        const glowR = snap.scale * (0.34 + 0.07 * adPulse);
        const grad = ctx.createRadialGradient(ad.x, ad.y, half * 0.3, ad.x, ad.y, glowR);
        grad.addColorStop(0, "rgba(250, 204, 21, 0.55)");
        grad.addColorStop(1, "rgba(250, 204, 21, 0)");
        ctx.fillStyle = grad;
        ctx.beginPath();
        ctx.arc(ad.x, ad.y, glowR, 0, Math.PI * 2);
        ctx.fill();

        ctx.translate(ad.x, ad.y);
        ctx.fillStyle = "#422006";
        ctx.strokeStyle = "#facc15";
        ctx.lineWidth = Math.max(2, snap.scale * 0.045);
        ctx.fillRect(-half, -half, half * 2, half * 2);
        ctx.strokeRect(-half, -half, half * 2, half * 2);

        // Inner golden highlight frame
        const inset = half * 0.72;
        ctx.strokeStyle = "rgba(254, 240, 138, 0.75)";
        ctx.lineWidth = Math.max(1, snap.scale * 0.018);
        ctx.strokeRect(-inset, -inset, inset * 2, inset * 2);

        ctx.fillStyle = meta.color || "#fef08a";
        ctx.font = `800 ${Math.max(9, half * 1.15)}px sans-serif`;
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.fillText(meta.icon, 0, half * 0.06);
      }
      ctx.restore();
    }

    // 4. Visible Mines
    for (const m of snap.mines || []) {
      ctx.save();
      ctx.globalAlpha = Math.max(0.15, Math.min(1, m.opacity));
      const detonating = m.detonation_left !== null && m.detonation_left !== undefined;
      ctx.beginPath();
      ctx.arc(m.x, m.y, m.trigger_radius, 0, Math.PI * 2);
      ctx.strokeStyle = detonating ? "rgba(239, 68, 68, 0.85)" : "rgba(249, 115, 22, 0.35)";
      ctx.lineWidth = 1.2;
      ctx.setLineDash([3, 3]);
      ctx.stroke();
      ctx.setLineDash([]);

      const r = Math.max(4, snap.scale * 0.12);
      ctx.beginPath();
      ctx.arc(m.x, m.y, r, 0, Math.PI * 2);
      ctx.fillStyle = detonating ? "#ef4444" : m.armed ? "#f97316" : "#94a3b8";
      ctx.fill();
      ctx.strokeStyle = "#0f172a";
      ctx.lineWidth = 1.4;
      ctx.stroke();
      ctx.restore();
    }

    // 5. Laser Aimers (Dotted Targeting Beams)
    for (const a of snap.aimers || []) {
      if (!a.points || a.points.length < 2) continue;
      ctx.save();
      ctx.strokeStyle = "rgba(239, 68, 68, 0.65)";
      ctx.lineWidth = Math.max(1.1, snap.scale * 0.025);
      ctx.setLineDash([4, 4]);
      ctx.beginPath();
      ctx.moveTo(a.points[0][0], a.points[0][1]);
      for (let i = 1; i < a.points.length; i++) {
        ctx.lineTo(a.points[i][0], a.points[i][1]);
      }
      ctx.stroke();
      ctx.setLineDash([]);
      if (a.reflection !== null && a.reflection !== undefined && a.points[a.reflection]) {
        const rp = a.points[a.reflection];
        ctx.fillStyle = "#fca5a5";
        ctx.beginPath();
        ctx.arc(rp[0], rp[1], Math.max(2, snap.scale * 0.045), 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.restore();
    }

    // 5b. Spectator / Replay 2-Bounce Super Overlay (strictly disabled for active human players)
    drawSuperOverlay(snap);

    // 6. Maze Walls (Square Cap matching TankTrouble physics!)
    ctx.strokeStyle = theme.wall;
    ctx.lineWidth = snap.wall_thickness;
    ctx.lineCap = "square";
    ctx.beginPath();
    for (const seg of snap.walls || []) {
      ctx.moveTo(seg[0], seg[1]);
      ctx.lineTo(seg[2], seg[3]);
    }
    ctx.stroke();

    // Inner bright ridge for arcade crispness
    ctx.strokeStyle = theme.wallRidge;
    ctx.lineWidth = Math.max(1, snap.wall_thickness * 0.28);
    ctx.lineCap = "square";
    ctx.stroke();

    // 7. Remote Control Signal Rings
    for (const sig of snap.remote_signals || []) {
      const r = Math.max(4, (sig.diameter * 0.5) * (0.2 + sig.phase * 0.8));
      ctx.save();
      ctx.strokeStyle = `rgba(6, 182, 212, ${Math.max(0.1, 0.8 - sig.phase * 0.7)})`;
      ctx.lineWidth = 1.6;
      ctx.beginPath();
      ctx.arc(sig.source[0], sig.source[1], r, 0, Math.PI * 2);
      ctx.stroke();
      ctx.restore();
    }

    // 8. Tanks
    const eqByOwner = new Map();
    for (const eq of snap.equipment || []) {
      eqByOwner.set(eq.owner, eq);
    }
    const names = snap.names || [];
    const hasMultiLives =
      (state.mode === "local" && state.localMaxLives > 1) ||
      (snap.tanks || []).some((tk) => (tk.lives ?? 1) > 1 || (tk.respawn_delay ?? 0) > 0);

    for (const t of snap.tanks || []) {
      const bodyColor = tankColor(t.id, t.team);
      const s = t.tank_scale || snap.scale * 0.0055;

      // Respawning ghost indicator when tank has remaining lives and is awaiting respawn
      if (!t.alive) {
        if ((t.respawn_delay ?? 0) > 0 && (t.lives ?? 0) > 0) {
          ctx.save();
          ctx.strokeStyle = bodyColor;
          ctx.globalAlpha = 0.45 + 0.3 * Math.sin(nowMs * 0.015);
          ctx.lineWidth = Math.max(1.5, snap.scale * 0.032);
          ctx.setLineDash([4, 4]);
          ctx.beginPath();
          ctx.arc(t.x, t.y, 42 * s, 0, Math.PI * 2);
          ctx.stroke();
          ctx.setLineDash([]);
          ctx.fillStyle = bodyColor;
          ctx.font = `700 ${Math.max(8, snap.scale * 0.16)}px sans-serif`;
          ctx.textAlign = "center";
          ctx.textBaseline = "middle";
          ctx.fillText(`复活 ${(t.respawn_delay / 25).toFixed(1)}s`, t.x, t.y);
          ctx.restore();
        }
        continue;
      }

      const eq = eqByOwner.get(t.id);
      const invulnTicks = t.invuln_ticks || 0;

      // Team ring / player highlight
      if (t.team && TEAM_COLORS[t.team]) {
        ctx.save();
        ctx.strokeStyle = TEAM_COLORS[t.team].stroke;
        ctx.lineWidth = Math.max(1.5, snap.scale * 0.035);
        ctx.globalAlpha = 0.55;
        ctx.beginPath();
        ctx.arc(t.x, t.y, 46 * s, 0, Math.PI * 2);
        ctx.stroke();
        ctx.restore();
      } else if (snap.viewer === t.id) {
        ctx.save();
        ctx.strokeStyle = theme.viewerRing;
        ctx.lineWidth = Math.max(1.2, snap.scale * 0.03);
        ctx.setLineDash([4, 3]);
        ctx.beginPath();
        ctx.arc(t.x, t.y, 48 * s, 0, Math.PI * 2);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.restore();
      }

      // Hull & Turret (local coordinates: front is -Y, matching TankTrouble angle_deg!)
      ctx.save();
      if (invulnTicks > 0) {
        ctx.globalAlpha = 0.62 + 0.38 * Math.sin(nowMs * 0.038);
      }
      ctx.translate(t.x, t.y);
      ctx.rotate((t.angle * Math.PI) / 180);

      // Treads
      ctx.fillStyle = theme.tread;
      ctx.fillRect(-31 * s, -41 * s, 11 * s, 82 * s);
      ctx.fillRect(20 * s, -41 * s, 11 * s, 82 * s);

      // Main hull
      ctx.fillStyle = bodyColor;
      ctx.strokeStyle = theme.hullStroke;
      ctx.lineWidth = Math.max(1.1, 4.5 * s);
      ctx.fillRect(-24 * s, -39 * s, 48 * s, 78 * s);
      ctx.strokeRect(-24 * s, -39 * s, 48 * s, 78 * s);

      // Weapon barrel / turret styling
      const ws = WEAPON_STYLE[t.weapon] || WEAPON_STYLE.bullet;
      ctx.fillStyle = t.weapon === "bullet" ? theme.barrelDefault : ws.color;
      if (t.weapon === "laser") {
        ctx.fillRect(-5 * s, -65 * s, 10 * s, 46 * s);
      } else if (t.weapon === "gatling") {
        ctx.fillRect(-11 * s, -57 * s, 6 * s, 38 * s);
        ctx.fillRect(-3 * s, -60 * s, 6 * s, 41 * s);
        ctx.fillRect(5 * s, -57 * s, 6 * s, 38 * s);
      } else if (t.weapon === "frag") {
        ctx.fillRect(-12 * s, -56 * s, 24 * s, 36 * s);
      } else if (t.weapon === "homing" || t.weapon === "rc_missile") {
        ctx.beginPath();
        ctx.moveTo(0, -66 * s);
        ctx.lineTo(12 * s, -44 * s);
        ctx.lineTo(12 * s, -18 * s);
        ctx.lineTo(-12 * s, -18 * s);
        ctx.lineTo(-12 * s, -44 * s);
        ctx.closePath();
        ctx.fill();
      } else if (t.weapon === "mine") {
        ctx.fillRect(-18 * s, -26 * s, 36 * s, 18 * s);
      } else {
        ctx.fillRect(-8 * s, -56 * s, 16 * s, 38 * s);
      }
      ctx.strokeRect(-8 * s, -55 * s, 16 * s, 34 * s);

      // Turret dome
      ctx.beginPath();
      ctx.arc(0, 0, 19 * s, 0, Math.PI * 2);
      ctx.fillStyle = bodyColor;
      ctx.fill();
      ctx.stroke();

      ctx.restore();

      // Blinking / Glowing Invulnerability Shield Ring (respawn protection)
      if (invulnTicks > 0) {
        const blink = 0.45 + 0.55 * (0.5 + 0.5 * Math.sin(nowMs * 0.032));
        const invR = 54 * s;
        ctx.save();
        ctx.beginPath();
        ctx.arc(t.x, t.y, invR, 0, Math.PI * 2);
        ctx.fillStyle = `rgba(186, 230, 253, ${0.14 * blink})`;
        ctx.fill();
        ctx.strokeStyle = `rgba(224, 242, 254, ${0.5 + 0.5 * blink})`;
        ctx.lineWidth = Math.max(2, snap.scale * 0.045);
        ctx.stroke();

        ctx.beginPath();
        ctx.arc(t.x, t.y, invR * 1.14, 0, Math.PI * 2);
        ctx.strokeStyle = `rgba(56, 189, 248, ${0.55 * blink})`;
        ctx.lineWidth = Math.max(1.2, snap.scale * 0.024);
        ctx.setLineDash([5, 4]);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.restore();
      }

      // Equipment overlays (Shield dome / El Toro horns / ElectroShield crackling arcs)
      if (eq && eq.kind === "shield" && eq.radius > 0) {
        const pulse = 0.32 + 0.14 * Math.sin((eq.wave_phase || 0) * 0.25);
        ctx.save();
        ctx.beginPath();
        ctx.arc(eq.x, eq.y, eq.radius, 0, Math.PI * 2);
        ctx.fillStyle = `rgba(56, 189, 248, ${pulse * 0.45})`;
        ctx.fill();
        ctx.strokeStyle = `rgba(125, 211, 252, ${pulse + 0.4})`;
        ctx.lineWidth = Math.max(2, snap.scale * 0.04);
        ctx.stroke();
        ctx.restore();
      } else if (eq && eq.kind === "el_toro" && eq.horns) {
        ctx.save();
        ctx.strokeStyle = eq.phase === "running" ? "#ef4444" : "#facc15";
        ctx.lineWidth = Math.max(2.6, snap.scale * 0.07);
        ctx.lineCap = "round";
        ctx.beginPath();
        ctx.moveTo(eq.horns[0][0], eq.horns[0][1]);
        ctx.lineTo(eq.horns[1][0], eq.horns[1][1]);
        ctx.stroke();
        ctx.restore();
      } else if (eq && eq.kind === "electro_shield" && eq.radius > 0) {
        const r = eq.radius;
        const phase = (eq.pulse_phase || 0) * 0.35 + nowMs * 0.012;
        const charges = Math.max(0, eq.charges_left || 0);
        const durFrac = Math.max(0, Math.min(1, (eq.ticks_left || 0) / 250));

        ctx.save();
        // Translucent electric energy field
        const grad = ctx.createRadialGradient(eq.x, eq.y, r * 0.2, eq.x, eq.y, r);
        grad.addColorStop(0, "rgba(34, 211, 238, 0.06)");
        grad.addColorStop(0.7, "rgba(56, 189, 248, 0.16)");
        grad.addColorStop(1, "rgba(168, 85, 247, 0.34)");
        ctx.beginPath();
        ctx.arc(eq.x, eq.y, r, 0, Math.PI * 2);
        ctx.fillStyle = grad;
        ctx.fill();

        // Remaining duration ring
        ctx.beginPath();
        ctx.arc(eq.x, eq.y, r * 0.94, -Math.PI / 2, -Math.PI / 2 + Math.PI * 2 * durFrac);
        ctx.strokeStyle = "rgba(34, 211, 238, 0.65)";
        ctx.lineWidth = Math.max(1.4, snap.scale * 0.028);
        ctx.stroke();

        // 6 crackling animated lightning arcs along the perimeter
        const arcCount = 6;
        const segments = 5;
        for (let a = 0; a < arcCount; a++) {
          const baseAng = phase * 0.55 + (a * Math.PI * 2) / arcCount;
          const span = 0.68;
          ctx.beginPath();
          for (let j = 0; j <= segments; j++) {
            const frac = j / segments;
            const ang = baseAng + frac * span;
            const jitter =
              j === 0 || j === segments
                ? 0
                : Math.sin(phase * 3.7 + a * 11.3 + j * 5.9) * (r * 0.14);
            const px = eq.x + Math.cos(ang) * (r + jitter);
            const py = eq.y + Math.sin(ang) * (r + jitter);
            if (j === 0) ctx.moveTo(px, py);
            else ctx.lineTo(px, py);
          }
          ctx.strokeStyle = "rgba(34, 211, 238, 0.85)";
          ctx.lineWidth = Math.max(2.2, snap.scale * 0.044);
          ctx.stroke();

          ctx.strokeStyle = "#ecfeff";
          ctx.lineWidth = Math.max(0.9, snap.scale * 0.016);
          ctx.stroke();
        }

        // Charge indicator orbs arranged along upper arc
        const pipR = Math.max(2.1, snap.scale * 0.046);
        for (let c = 0; c < charges; c++) {
          const offset = (c - (charges - 1) / 2) * 0.34;
          const ang = -Math.PI / 2 + offset;
          const cx = eq.x + Math.cos(ang) * (r + pipR * 1.6);
          const cy = eq.y + Math.sin(ang) * (r + pipR * 1.6);
          ctx.beginPath();
          ctx.arc(cx, cy, pipR, 0, Math.PI * 2);
          ctx.fillStyle = "#fde047";
          ctx.fill();
          ctx.strokeStyle = "#0891b2";
          ctx.lineWidth = Math.max(1, pipR * 0.45);
          ctx.stroke();
        }
        ctx.restore();
      }

      // Overhead name + multi-lives pips (●●●)
      const label = names[t.id] || `P${t.id + 1}`;
      ctx.save();
      ctx.font = `700 ${Math.max(8, snap.scale * 0.19)}px sans-serif`;
      ctx.textAlign = "center";
      ctx.textBaseline = "bottom";
      ctx.fillStyle = theme.nameBg;
      const textW = ctx.measureText(label).width;
      const ly = t.y - 46 * s;
      const boxH = snap.scale * 0.24;
      ctx.fillRect(t.x - textW / 2 - 3, ly - snap.scale * 0.22, textW + 6, boxH);
      ctx.fillStyle = theme.nameFg;
      ctx.fillText(label, t.x, ly);

      if (hasMultiLives && (t.lives ?? 1) > 0) {
        const livesCount = Math.min(5, t.lives);
        const pipR = Math.max(2.0, snap.scale * 0.042);
        const pipGap = pipR * 2.8;
        const startX = t.x - ((livesCount - 1) * pipGap) / 2;
        const pipY = ly - boxH - pipR * 1.3;
        for (let lv = 0; lv < livesCount; lv++) {
          ctx.beginPath();
          ctx.arc(startX + lv * pipGap, pipY, pipR, 0, Math.PI * 2);
          ctx.fillStyle = livesCount === 1 ? "#fb7185" : "#34d399";
          ctx.fill();
          ctx.strokeStyle = "rgba(9, 13, 22, 0.85)";
          ctx.lineWidth = Math.max(0.8, pipR * 0.35);
          ctx.stroke();
        }
      }
      ctx.restore();
    }

    // 9. Standard Bullets
    const bulletR = Math.max(2.2, snap.scale * 0.055);
    for (const b of snap.bullets || []) {
      ctx.save();
      ctx.fillStyle = theme.bulletFill;
      ctx.beginPath();
      ctx.arc(b.x, b.y, bulletR, 0, Math.PI * 2);
      ctx.fill();
      ctx.strokeStyle = tankColor(b.owner, null);
      ctx.lineWidth = Math.max(1, bulletR * 0.42);
      ctx.stroke();
      ctx.restore();
    }

    // 10. Special Projectiles
    for (const p of snap.projectiles || []) {
      ctx.save();
      ctx.globalAlpha = Math.max(0.1, Math.min(1, p.opacity));
      ctx.translate(p.x, p.y);
      ctx.rotate((p.angle * Math.PI) / 180);

      if (p.kind === "frag_bomb") {
        const r = Math.max(3.6, snap.scale * 0.095);
        ctx.fillStyle = "#f97316";
        ctx.beginPath();
        ctx.arc(0, 0, r, 0, Math.PI * 2);
        ctx.fill();
        ctx.strokeStyle = "#fff";
        ctx.lineWidth = 1.2;
        ctx.stroke();
      } else if (p.kind === "fragment") {
        const r = Math.max(1.8, snap.scale * 0.042);
        ctx.fillStyle = "#fdba74";
        ctx.fillRect(-r, -r, r * 2, r * 2);
      } else if (p.kind === "gatling") {
        const r = Math.max(1.8, snap.scale * 0.042);
        ctx.fillStyle = "#fde047";
        ctx.beginPath();
        ctx.arc(0, 0, r, 0, Math.PI * 2);
        ctx.fill();
      } else if (p.kind === "homing" || p.kind === "rc_missile") {
        const len = Math.max(7, snap.scale * 0.18);
        const wid = Math.max(3.2, snap.scale * 0.075);
        ctx.fillStyle = p.kind === "homing" ? (p.homing_active ? "#e879f9" : "#a855f7") : "#22d3ee";
        ctx.beginPath();
        ctx.moveTo(0, -len * 0.65);
        ctx.lineTo(wid, len * 0.45);
        ctx.lineTo(0, len * 0.25);
        ctx.lineTo(-wid, len * 0.45);
        ctx.closePath();
        ctx.fill();
      }
      ctx.restore();
    }

    // 11. Lasers
    for (const l of snap.lasers || []) {
      if (!l.points || l.points.length < 2) continue;
      ctx.save();
      ctx.lineCap = "round";
      ctx.lineJoin = "round";
      ctx.strokeStyle = "rgba(239, 68, 68, 0.55)";
      ctx.lineWidth = Math.max(4.5, snap.scale * 0.11);
      ctx.beginPath();
      ctx.moveTo(l.points[0][0], l.points[0][1]);
      for (let i = 1; i < l.points.length; i++) ctx.lineTo(l.points[i][0], l.points[i][1]);
      ctx.stroke();

      ctx.strokeStyle = "#fff";
      ctx.lineWidth = Math.max(1.6, snap.scale * 0.036);
      ctx.stroke();
      ctx.restore();
    }

    // 12. Death Rays
    for (const d of snap.death_rays || []) {
      ctx.save();
      if (d.warmup_left > 0) {
        ctx.beginPath();
        ctx.arc(d.origin[0], d.origin[1], Math.max(4, d.charge_radius), 0, Math.PI * 2);
        ctx.fillStyle = "rgba(236, 72, 153, 0.35)";
        ctx.fill();
        ctx.strokeStyle = "#f472b6";
        ctx.lineWidth = 2;
        ctx.stroke();
      } else if (d.points && d.points.length >= 2) {
        ctx.lineCap = "round";
        ctx.lineJoin = "round";
        ctx.strokeStyle = "rgba(236, 72, 153, 0.5)";
        ctx.lineWidth = Math.max(8, d.thickness * 1.4);
        ctx.beginPath();
        ctx.moveTo(d.points[0][0], d.points[0][1]);
        for (let i = 1; i < d.points.length; i++) ctx.lineTo(d.points[i][0], d.points[i][1]);
        ctx.stroke();

        ctx.strokeStyle = "#fdf2f8";
        ctx.lineWidth = Math.max(3, d.thickness * 0.45);
        ctx.stroke();
      }
      ctx.restore();
    }

    // 12b. StormZone (Outer Red/Purple Danger Veil + Pulsing Safe Circle Boundary)
    if (snap.storm) {
      const st = snap.storm;
      const stPulse = 0.5 + 0.5 * Math.sin(nowMs * 0.007);
      ctx.save();
      if (st.active) {
        const safeR = Math.max(1, st.radius);
        // Outer danger veil strictly outside the safe circle using evenodd rule
        ctx.beginPath();
        ctx.rect(-pad, -pad, worldW + pad * 2, worldH + pad * 2);
        ctx.arc(st.x, st.y, safeR, 0, Math.PI * 2, true);
        ctx.fillStyle = `rgba(${theme.stormVeil}, ${0.26 + 0.1 * stPulse})`;
        ctx.fill("evenodd");

        // Outer soft crimson-purple glow ring
        ctx.beginPath();
        ctx.arc(st.x, st.y, safeR, 0, Math.PI * 2);
        ctx.strokeStyle = `rgba(${theme.stormVeil}, ${0.55 + 0.35 * stPulse})`;
        ctx.lineWidth = Math.max(4, snap.scale * 0.1);
        ctx.stroke();

        // Crisp pulsing safe circle boundary
        ctx.beginPath();
        ctx.arc(st.x, st.y, safeR, 0, Math.PI * 2);
        ctx.strokeStyle = theme.stormRing;
        ctx.lineWidth = Math.max(1.8, snap.scale * 0.042);
        ctx.setLineDash([8, 5]);
        ctx.lineDashOffset = -(nowMs * 0.025);
        ctx.stroke();
        ctx.setLineDash([]);
      } else if (st.ticks_until_start > 0) {
        // Pre-storm countdown indicator
        ctx.beginPath();
        ctx.arc(st.x, st.y, Math.max(1, st.radius), 0, Math.PI * 2);
        ctx.strokeStyle = `rgba(${theme.stormVeil}, 0.35)`;
        ctx.lineWidth = Math.max(1.4, snap.scale * 0.03);
        ctx.setLineDash([6, 6]);
        ctx.stroke();
        ctx.setLineDash([]);

        const secs = (st.ticks_until_start / 25).toFixed(1);
        const banner = `☠ 毒雾缩圈倒计时 ${secs}s`;
        ctx.font = `700 ${Math.max(9, snap.scale * 0.2)}px sans-serif`;
        ctx.textAlign = "center";
        ctx.textBaseline = "top";
        const tw = ctx.measureText(banner).width;
        const bx = worldW / 2;
        const by = snap.scale * 0.1;
        ctx.fillStyle = "rgba(9, 13, 22, 0.72)";
        ctx.fillRect(bx - tw / 2 - 6, by, tw + 12, snap.scale * 0.28);
        ctx.fillStyle = "#fda4af";
        ctx.fillText(banner, bx, by + snap.scale * 0.04);
      }
      ctx.restore();
    }

    // 13. Compact Translucent TeamPing Tactical Markers (Press P to toggle)
    if (state.showTeamPings && Array.isArray(snap.pings) && snap.pings.length > 0) {
      const visiblePings = filterDisplayPings(snap.pings, snap.tick, snap.scale);
      const fadeStart = PING_DISPLAY_LIFETIME_TICKS - PING_FADE_OUT_TICKS;
      const pulsePhase = (nowMs % 900) / 900;
      const tankById = new Map();
      for (const tk of snap.tanks || []) {
        tankById.set(tk.id, tk);
      }

      for (let i = visiblePings.length - 1; i >= 0; i--) {
        const p = visiblePings[i];
        const age = Math.max(0, (snap.tick || 0) - (p.tick || 0));
        const fade =
          age <= fadeStart
            ? 1
            : Math.max(0, Math.min(1, (PING_DISPLAY_LIFETIME_TICKS - age) / PING_FADE_OUT_TICKS));
        if (fade <= 0.01) continue;

        const style = PING_STYLE[p.kind] || PING_STYLE.focus;
        const accent =
          p.team && TEAM_COLORS[p.team] ? TEAM_COLORS[p.team].stroke : style.color;
        const innerR = snap.scale * 0.14;
        const rippleR = snap.scale * (0.14 + pulsePhase * 0.22);

        ctx.save();
        // Expanding translucent ripple ring
        ctx.strokeStyle = accent;
        ctx.globalAlpha = (1 - pulsePhase) * 0.55 * fade;
        ctx.lineWidth = Math.max(1.0, snap.scale * 0.024);
        ctx.beginPath();
        ctx.arc(p.x, p.y, rippleR, 0, Math.PI * 2);
        ctx.stroke();

        // Crisp inner anchor ring + tiny center dot
        ctx.globalAlpha = 0.62 * fade;
        ctx.lineWidth = Math.max(0.9, snap.scale * 0.02);
        ctx.beginPath();
        ctx.arc(p.x, p.y, innerR, 0, Math.PI * 2);
        ctx.stroke();

        ctx.globalAlpha = 0.75 * fade;
        ctx.fillStyle = accent;
        ctx.beginPath();
        ctx.arc(p.x, p.y, Math.max(1.5, snap.scale * 0.042), 0, Math.PI * 2);
        ctx.fill();

        // Subtle focus target line when target tank is alive
        if (p.kind === "focus" && p.target !== null && p.target !== undefined) {
          const targetTank = tankById.get(p.target);
          if (targetTank && targetTank.alive) {
            const d = Math.hypot(targetTank.x - p.x, targetTank.y - p.y);
            if (d > snap.scale * 0.35) {
              ctx.globalAlpha = 0.3 * fade;
              ctx.strokeStyle = accent;
              ctx.lineWidth = Math.max(0.8, snap.scale * 0.018);
              ctx.beginPath();
              ctx.moveTo(p.x, p.y);
              ctx.lineTo(targetTank.x, targetTank.y);
              ctx.stroke();
            }
          }
        }

        // Sleek compact translucent icon + label pill badge
        const fontSize = Math.max(7, snap.scale * 0.145);
        ctx.font = `700 ${fontSize}px sans-serif`;
        const badgeText = `${style.icon || "•"} ${style.label}`;
        const textW = ctx.measureText(badgeText).width;
        const barW = Math.max(2, snap.scale * 0.045);
        const padX = Math.max(3, snap.scale * 0.065);
        const pillW = barW + textW + padX * 2;
        const pillH = fontSize * 1.42;
        const bx = Math.max(2, Math.min(worldW - pillW - 2, p.x - pillW * 0.5));
        const by = Math.max(2, p.y - innerR - pillH - snap.scale * 0.07);

        ctx.globalAlpha = 0.52 * fade;
        ctx.fillStyle = "#0f172a";
        ctx.fillRect(bx, by, pillW, pillH);

        ctx.globalAlpha = 0.8 * fade;
        ctx.fillStyle = accent;
        ctx.fillRect(bx, by, barW, pillH);

        ctx.globalAlpha = 0.88 * fade;
        ctx.fillStyle = "#f8fafc";
        ctx.textAlign = "left";
        ctx.textBaseline = "middle";
        ctx.fillText(badgeText, bx + barW + padX * 0.8, by + pillH * 0.52);
        ctx.restore();
      }
    }

    ctx.restore();
  }

  // ==========================================================================
  // Main 25Hz Fixed-Timestep Accumulator + rAF Loop
  // ==========================================================================
  function tickLoop(nowMs) {
    if (!state.lastFrameMs) state.lastFrameMs = nowMs;
    const dt = Math.min(200, Math.max(0, nowMs - state.lastFrameMs));
    state.lastFrameMs = nowMs;

    if (state.wasm) {
      if (state.mode === "local") {
        state.simAccumMs += dt;
        let stepped = false;
        while (state.simAccumMs >= TICK_MS) {
          state.simAccumMs -= TICK_MS;
          const inputByte = collectInputByte();
          state.wasm.localStep(inputByte);
          stepped = true;
        }
        if (stepped) {
          setSnapshotWithHaptics(state.wasm.renderSnapshot(0));
          updateHud();
        }
      } else if (state.mode === "replay" && state.replay.loaded && state.replay.playing) {
        const stepMs = TICK_MS / (state.replay.speed || 1.0);
        state.simAccumMs += dt;
        let stepped = false;
        let cur = Number(replayScrubber.value) || 0;
        const total = state.replay.info.total_ticks;
        while (state.simAccumMs >= stepMs) {
          state.simAccumMs -= stepMs;
          if (cur >= total) {
            state.replay.playing = false;
            break;
          }
          cur = state.wasm.replayStep();
          stepped = true;
        }
        if (stepped || !state.replay.playing) {
          state.snapshot = state.wasm.renderSnapshot(1);
          updateReplayUi(cur, total);
          syncReplayTakeoverSelect(state.snapshot);
          updateHud();
        }
      } else if (state.mode === "net" && state.net.connected && state.net.inMatch && state.net.yourSlot !== null) {
        // Send canonical 5-bit input frame at 25Hz
        state.simAccumMs += dt;
        while (state.simAccumMs >= TICK_MS) {
          state.simAccumMs -= TICK_MS;
          const inputByte = collectInputByte();
          const attachChecksum = state.net.clientTick > 0 && state.net.clientTick % 25 === 0;
          wsSendBytes(state.wasm.netEncodeInput(state.net.clientTick, inputByte, attachChecksum));
        }
      }
    }

    if (state.mode !== "ladder") {
      renderFrame(nowMs);
    }
    requestAnimationFrame(tickLoop);
  }

  // ==========================================================================
  // Bootstrap WASM Module
  // ==========================================================================
  async function loadWasm() {
    const wasmUrl = "./tank_wasm.wasm";
    try {
      let result;
      if (typeof WebAssembly.instantiateStreaming === "function") {
        try {
          const resp = await fetch(wasmUrl);
          if (!resp.ok) throw new Error(`HTTP ${resp.status} ${resp.statusText}`);
          result = await WebAssembly.instantiateStreaming(resp, {});
        } catch (streamErr) {
          const resp = await fetch(wasmUrl);
          if (!resp.ok) throw new Error(`HTTP ${resp.status} ${resp.statusText}`);
          const buf = await resp.arrayBuffer();
          result = await WebAssembly.instantiate(buf, {});
        }
      } else {
        const resp = await fetch(wasmUrl);
        if (!resp.ok) throw new Error(`HTTP ${resp.status} ${resp.statusText}`);
        const buf = await resp.arrayBuffer();
        result = await WebAssembly.instantiate(buf, {});
      }

      state.wasm = new WasmBridge(result.instance);
      applyTouchMode();
      startLocalMatch();
    } catch (err) {
      showOverlay(
        "未找到 ./tank_wasm.wasm",
        `无法加载 WASM 引擎 (${err.message})。请先编译并将 tank_wasm.wasm 复制到 web/ 目录后刷新页面：`,
        "cargo build -p tank_wasm --target wasm32-unknown-unknown --release\n" +
          "copy target\\wasm32-unknown-unknown\\release\\tank_wasm.wasm web\\tank_wasm.wasm\n" +
          "python web/serve.py --port 8080"
      );
    }
  }

  // ==========================================================================
  // PWA Service Worker Registration (Graceful on HTTP / file:// origins)
  // ==========================================================================
  function registerServiceWorker() {
    if (typeof navigator === "undefined" || !("serviceWorker" in navigator)) return;
    const proto = window.location.protocol;
    const host = window.location.hostname;
    const allowed = proto === "https:" || host === "localhost" || host === "127.0.0.1";
    if (!allowed) return;
    window.addEventListener("load", () => {
      navigator.serviceWorker.register("./sw.js").catch(() => {});
    });
  }

  applyTheme(state.theme);
  applyHapticsUi();
  updateSuperOverlayUi();
  resizeCanvas();
  applyTouchMode();
  registerServiceWorker();
  requestAnimationFrame(tickLoop);
  loadWasm();
})();
