// Pure 4399 v4.0 30-Sound Web Audio API Mixer
// Loads /assets/sounds/manifest.json & decodes all non-silent original WAV clips.

const CLIP_COOLDOWN_MS = {
  bullet: 35,
  fragment_hit_0: 55,
  fragment_hit_1: 55,
  poof: 45,
  gatling_motor: 120,
  gatling_start: 140,
  gatling_stop: 140,
  homing_ping: 140,
  remote_signal: 180,
  explosion: 70,
  explosion_layer: 70,
  burst: 70,
  crate_land: 60,
  ui_click: 35,
};

const DEFAULT_COOLDOWN_MS = 30;
const MAX_ACTIVE_VOICES = 14;

export class Audio4399 {
  constructor(baseUrl = '/assets/sounds') {
    this.baseUrl = baseUrl.replace(/\/+$/, '');
    this.ctx = null;
    this.masterGain = null;
    this.compressor = null;
    this.rawBuffers = new Map(); // stem -> ArrayBuffer
    this.decodedBuffers = new Map(); // stem -> AudioBuffer
    this.decoding = false;
    this.manifest = null;
    this.muted = false;
    this.volume = 0.72;
    this.activeVoices = 0;
    this.lastPlayedAt = new Map(); // stem -> performance.now()
    this.lastEventSeq = -1;
    this.fragHitToggle = 0;
    this.loadedFiles = 0;
    this.totalAudible = 0;
  }

  async init() {
    try {
      const resp = await fetch(`${this.baseUrl}/manifest.json`, { cache: 'no-cache' });
      if (!resp.ok) {
        console.warn('[Audio4399] manifest.json HTTP', resp.status);
        return false;
      }
      this.manifest = await resp.json();
      const entries = Array.isArray(this.manifest.entries) ? this.manifest.entries : [];
      const audible = entries.filter((e) => e && e.file && !e.silent && !e.placeholder);
      this.totalAudible = audible.length;

      await Promise.all(
        audible.map(async (entry) => {
          const stem = String(entry.file).replace(/\.wav$/i, '').toLowerCase();
          try {
            const r = await fetch(`${this.baseUrl}/${entry.file}`);
            if (!r.ok) return;
            const buf = await r.arrayBuffer();
            this.rawBuffers.set(stem, buf);
            this.loadedFiles += 1;
          } catch (_) {
            // Non-fatal: individual clip failed to fetch
          }
        })
      );

      // If user already unlocked AudioContext before fetches completed, decode now.
      if (this.ctx) {
        this._decodeAll().catch(() => {});
      }
      return true;
    } catch (err) {
      console.warn('[Audio4399] Failed to load sound manifest:', err);
      return false;
    }
  }

  /**
   * Must be called from a user gesture (pointerdown / keydown / click).
   */
  unlock() {
    const AudioCtx = window.AudioContext || window.webkitAudioContext;
    if (!AudioCtx) return;

    if (!this.ctx) {
      this.ctx = new AudioCtx();
      this.masterGain = this.ctx.createGain();
      this.masterGain.gain.value = this.muted ? 0 : this.volume;

      if (typeof this.ctx.createDynamicsCompressor === 'function') {
        this.compressor = this.ctx.createDynamicsCompressor();
        this.compressor.threshold.value = -10;
        this.compressor.knee.value = 12;
        this.compressor.ratio.value = 6;
        this.compressor.attack.value = 0.003;
        this.compressor.release.value = 0.12;
        this.masterGain.connect(this.compressor);
        this.compressor.connect(this.ctx.destination);
      } else {
        this.masterGain.connect(this.ctx.destination);
      }
    }

    if (this.ctx.state === 'suspended') {
      this.ctx.resume().catch(() => {});
    }

    if (this.rawBuffers.size > this.decodedBuffers.size && !this.decoding) {
      this._decodeAll().catch(() => {});
    }
  }

  async _decodeAll() {
    if (!this.ctx || this.decoding) return;
    this.decoding = true;
    try {
      const tasks = [];
      for (const [stem, arrBuf] of this.rawBuffers.entries()) {
        if (this.decodedBuffers.has(stem)) continue;
        // Slice a copy so decodeAudioData can detach without clearing rawBuffers.
        const copy = arrBuf.slice(0);
        tasks.push(
          this.ctx
            .decodeAudioData(copy)
            .then((audioBuf) => {
              this.decodedBuffers.set(stem, audioBuf);
            })
            .catch(() => {})
        );
      }
      await Promise.all(tasks);
    } finally {
      this.decoding = false;
    }
  }

  setMuted(muted) {
    this.muted = Boolean(muted);
    if (this.masterGain && this.ctx) {
      this.masterGain.gain.setTargetAtTime(this.muted ? 0 : this.volume, this.ctx.currentTime, 0.01);
    }
  }

  toggleMute() {
    this.setMuted(!this.muted);
    return this.muted;
  }

  setVolume(vol) {
    this.volume = Math.max(0, Math.min(1, Number(vol) || 0));
    if (this.masterGain && this.ctx && !this.muted) {
      this.masterGain.gain.setTargetAtTime(this.volume, this.ctx.currentTime, 0.01);
    }
  }

  resetSequence() {
    this.lastEventSeq = -1;
  }

  /**
   * Plays sounds listed in a snapshot ONLY when snap.event_seq changes.
   */
  playSnapshotSounds(snap) {
    if (!snap) return;
    const seq = snap.event_seq;
    if (seq !== undefined && seq !== null) {
      if (seq === this.lastEventSeq) return;
      this.lastEventSeq = seq;
    }
    const list = snap.sounds;
    if (!Array.isArray(list) || list.length === 0) return;
    for (const item of list) {
      this.playCue(item);
    }
  }

  playUiClick() {
    this.playClip('ui_click', 0.45);
  }

  /**
   * Resolves canonical 4399 SoundEvent or SoundClip names (camelCase, PascalCase, snake_case, or .wav).
   */
  playCue(cue) {
    if (!cue || this.muted) return;
    const raw = typeof cue === 'string' ? cue : cue.clip || cue.name || cue.kind || cue.type || '';
    const key = String(raw)
      .replace(/\.wav$/i, '')
      .replace(/([a-z0-9])([A-Z])/g, '$1_$2')
      .toLowerCase()
      .replace(/[\s-]+/g, '_');

    switch (key) {
      case 'explosion':
      case 'tank_explosion':
      case 'tank_destroyed':
        this.playClip('explosion', 0.85);
        this.playClip('explosion_layer', 0.55);
        return;
      case 'frag_detonate':
      case 'mine_detonate':
      case 'burst':
        this.playClip('burst', 0.85);
        return;
      case 'fragment_hit':
        this.fragHitToggle = (this.fragHitToggle + 1) & 1;
        this.playClip(this.fragHitToggle ? 'fragment_hit_1' : 'fragment_hit_0', 0.55);
        return;
      case 'remote_fire':
      case 'rc_fire':
        this.playClip('homing_fire', 0.72);
        return;
      case 'crate_pickup':
      case 'pickup':
        this.playClip('ui_click', 0.65);
        return;
      case 'toro_impact':
      case 'el_toro_impact':
        this.playClip('explosion_alt', 0.78);
        return;
      case 'mine_deploy':
        this.playClip('mine_land', 0.75);
        return;
      case 'gatling_shot':
        // Original gatling_shot.wav is silent in SWF; motor sound carries the fire feedback.
        this.playClip('gatling_motor', 0.5);
        return;
      case 'bounce':
      case 'bounce_0':
      case 'bounce_1':
      case 'crate_spawn':
      case 'click':
      case 'empty_stream':
        // Silent placeholders in the original 4399 SWF pack.
        return;
      default:
        this.playClip(key, 0.78);
    }
  }

  playClip(stem, gainScale = 0.8) {
    if (this.muted || !this.ctx || this.ctx.state !== 'running') return false;
    const audioBuf = this.decodedBuffers.get(stem);
    if (!audioBuf) return false;

    const now = performance.now();
    const cooldown = CLIP_COOLDOWN_MS[stem] ?? DEFAULT_COOLDOWN_MS;
    const prev = this.lastPlayedAt.get(stem) ?? -1e9;
    if (now - prev < cooldown) return false;
    if (this.activeVoices >= MAX_ACTIVE_VOICES) return false;

    this.lastPlayedAt.set(stem, now);
    this.activeVoices += 1;

    try {
      const src = this.ctx.createBufferSource();
      src.buffer = audioBuf;

      const gain = this.ctx.createGain();
      gain.gain.value = gainScale;

      src.connect(gain);
      gain.connect(this.masterGain);
      src.onended = () => {
        this.activeVoices = Math.max(0, this.activeVoices - 1);
      };
      src.start(0);
      return true;
    } catch (_) {
      this.activeVoices = Math.max(0, this.activeVoices - 1);
      return false;
    }
  }
}
