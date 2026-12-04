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
    focus:        { color: "#ef4444", label: "FOCUS" },
    hold_line:    { color: "#38bdf8", label: "HOLD" },
    take_crate:   { color: "#facc15", label: "CRATE" },
    mine_warning: { color: "#f97316", label: "MINE!" },
    retreat:      { color: "#c084fc", label: "BACK" },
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

    localStep(inputByte) {
      return this.exports.local_step(inputByte & 0x1f);
    }

    localRestartRound() {
      return this.exports.local_restart_round();
    }

    localSetWeapon(slot, weaponId) {
      return this.exports.local_set_weapon(slot >>> 0, weaponId >>> 0) !== 0;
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

  const state = {
    wasm: null,
    mode: "local", // "local" | "net" | "replay"
    snapshot: null,
    lastFrameMs: 0,
    simAccumMs: 0,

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

  // Fire button
  touchFireBtn.addEventListener("pointerdown", (e) => {
    e.preventDefault();
    touchFireBtn.setPointerCapture(e.pointerId);
    state.touchFire = true;
    touchFireBtn.classList.add("active");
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
    applyTouchMode();
    updateHud();
  }

  document.querySelectorAll(".tab-btn").forEach((btn) => {
    btn.addEventListener("click", () => setMode(btn.dataset.mode));
  });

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
  // Mode 1: Local Play vs Laika
  // ==========================================================================
  function startLocalMatch() {
    if (!state.wasm) return;
    const count = Number($("local-tanks").value) || 2;
    const arenaBalanced = $("local-rule").value === "1";
    const teamMode = $("local-teams").value === "1";
    const seedInput = $("local-seed").value.trim();
    const seed = seedInput !== ""
      ? Math.max(0, Math.floor(Number(seedInput)))
      : Math.floor(Math.random() * 0x7fffffff);

    const ok = state.wasm.localNew(seed, count, arenaBalanced, teamMode);
    if (!ok) {
      showOverlay("本地对局初始化失败", state.wasm.lastError());
      return;
    }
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
    state.wasm.localSetWeapon(0, Number(e.target.value));
    e.target.value = "";
    state.snapshot = state.wasm.renderSnapshot(0);
  });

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

  function loadReplayText(name, text) {
    if (!state.wasm) return;
    const total = state.wasm.replayLoad(text);
    if (!total) {
      showOverlay("回放解析失败", state.wasm.lastError() || "无效的 .ttrep 文件格式");
      return;
    }
    const info = state.wasm.replayInfo();
    state.replay.loaded = true;
    state.replay.playing = true;
    state.replay.info = info;
    state.simAccumMs = 0;

    $("replay-file-label").textContent = `${name} (${info.tank_count}车 · ${total}帧)`;
    replayScrubber.max = String(total);
    replayScrubber.value = "0";
    replayScrubber.disabled = false;
    btnReplayPlay.disabled = false;
    btnReplayPrev.disabled = false;
    btnReplayNext.disabled = false;
    btnReplayPlay.textContent = "暂停";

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
    updateHud();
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
    updateHud();
  });

  btnReplayNext.addEventListener("click", () => {
    if (!state.replay.loaded) return;
    state.replay.playing = false;
    const actual = state.wasm.replayStep();
    state.snapshot = state.wasm.renderSnapshot(1);
    updateReplayUi(actual, state.replay.info.total_ticks);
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
            state.snapshot = state.wasm.renderSnapshot(2);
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
    const aliveMap = new Map();
    for (const t of snap.tanks || []) {
      aliveMap.set(t.id, t.alive);
    }

    const parts = [];
    for (let i = 0; i < scores.length; i++) {
      const team = teams[i] || null;
      const color = tankColor(i, team);
      const alive = aliveMap.has(i) ? aliveMap.get(i) : true;
      const label = names[i] || `P${i + 1}`;
      const teamBadge = team && TEAM_COLORS[team]
        ? `<span class="team-badge" style="background:${TEAM_COLORS[team].bg};color:${TEAM_COLORS[team].stroke}">${TEAM_COLORS[team].label}</span>`
        : "";
      parts.push(
        `<span class="score-pill${alive ? "" : " dead"}">` +
          `<span class="score-dot" style="background:${color}"></span>` +
          `${teamBadge}<span>${escapeHtml(label)}</span>` +
          `<span class="score-val">${scores[i]}</span>` +
        `</span>`
      );
    }
    hudScores.innerHTML = parts.join("");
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

    // 1. Arena Floor + Subtle Cell Grid
    ctx.fillStyle = "#161f33";
    ctx.fillRect(0, 0, worldW, worldH);

    ctx.strokeStyle = "rgba(148, 163, 184, 0.08)";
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
      ctx.fillStyle = "#26334d";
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

    // 6. Maze Walls (Square Cap matching TankTrouble physics!)
    ctx.strokeStyle = "#64748b";
    ctx.lineWidth = snap.wall_thickness;
    ctx.lineCap = "square";
    ctx.beginPath();
    for (const seg of snap.walls || []) {
      ctx.moveTo(seg[0], seg[1]);
      ctx.lineTo(seg[2], seg[3]);
    }
    ctx.stroke();

    // Inner bright ridge for arcade crispness
    ctx.strokeStyle = "#94a3b8";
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

    for (const t of snap.tanks || []) {
      if (!t.alive) continue;
      const bodyColor = tankColor(t.id, t.team);
      const eq = eqByOwner.get(t.id);
      const s = t.tank_scale || snap.scale * 0.0055;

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
        ctx.strokeStyle = "rgba(255, 255, 255, 0.45)";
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
      ctx.translate(t.x, t.y);
      ctx.rotate((t.angle * Math.PI) / 180);

      // Treads
      ctx.fillStyle = "#0f172a";
      ctx.fillRect(-31 * s, -41 * s, 11 * s, 82 * s);
      ctx.fillRect(20 * s, -41 * s, 11 * s, 82 * s);

      // Main hull
      ctx.fillStyle = bodyColor;
      ctx.strokeStyle = "#0b0f19";
      ctx.lineWidth = Math.max(1.1, 4.5 * s);
      ctx.fillRect(-24 * s, -39 * s, 48 * s, 78 * s);
      ctx.strokeRect(-24 * s, -39 * s, 48 * s, 78 * s);

      // Weapon barrel / turret styling
      const ws = WEAPON_STYLE[t.weapon] || WEAPON_STYLE.bullet;
      ctx.fillStyle = t.weapon === "bullet" ? "#e2e8f0" : ws.color;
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

      // Equipment overlays (Shield dome / El Toro horns)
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
      }

      // Overhead name + weapon badge
      const label = names[t.id] || `P${t.id + 1}`;
      ctx.save();
      ctx.font = `700 ${Math.max(8, snap.scale * 0.19)}px sans-serif`;
      ctx.textAlign = "center";
      ctx.textBaseline = "bottom";
      ctx.fillStyle = "rgba(9, 13, 22, 0.72)";
      const textW = ctx.measureText(label).width;
      const ly = t.y - 46 * s;
      ctx.fillRect(t.x - textW / 2 - 3, ly - snap.scale * 0.22, textW + 6, snap.scale * 0.24);
      ctx.fillStyle = "#f8fafc";
      ctx.fillText(label, t.x, ly);
      ctx.restore();
    }

    // 9. Standard Bullets
    const bulletR = Math.max(2.2, snap.scale * 0.055);
    for (const b of snap.bullets || []) {
      ctx.save();
      ctx.fillStyle = "#f8fafc";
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

    // 13. Pulsing TeamPing Tactical Markers
    const pulsePhase = (nowMs % 1000) / 1000;
    for (const p of snap.pings || []) {
      const style = PING_STYLE[p.kind] || PING_STYLE.focus;
      const baseR = snap.scale * (0.2 + pulsePhase * 0.35);
      ctx.save();
      ctx.strokeStyle = style.color;
      ctx.globalAlpha = 1 - pulsePhase * 0.75;
      ctx.lineWidth = Math.max(1.5, snap.scale * 0.04);
      ctx.beginPath();
      ctx.arc(p.x, p.y, baseR, 0, Math.PI * 2);
      ctx.stroke();

      ctx.globalAlpha = 0.95;
      ctx.fillStyle = style.color;
      ctx.font = `800 ${Math.max(8, snap.scale * 0.18)}px sans-serif`;
      ctx.textAlign = "center";
      ctx.textBaseline = "bottom";
      ctx.fillText(style.label, p.x, p.y - snap.scale * 0.24);
      ctx.restore();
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
          state.snapshot = state.wasm.renderSnapshot(0);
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

    renderFrame(nowMs);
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

  resizeCanvas();
  applyTouchMode();
  requestAnimationFrame(tickLoop);
  loadWasm();
})();
