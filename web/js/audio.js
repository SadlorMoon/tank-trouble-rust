// Pure 4399 v4.0 30-Sound Web Audio API Mixer with Sound Mod Pack Hot-Swap & Per-Clip Fallback
// Loads built-in /assets/sounds/manifest.json and merges community sound packs on top with
// automatic per-clip fallback to built-in 4399_original clips whenever a clip is missing.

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

function normalizeEntriesFromManifest(manifest) {
  const out = [];
  if (!manifest || typeof manifest !== 'object') return out;
  if (Array.isArray(manifest.entries)) {
    for (const e of manifest.entries) {
      if (!e || !e.file || e.silent || e.placeholder) continue;
      const file = String(e.file);
      const stem = (e.stem ? String(e.stem) : file.replace(/\.(wav|ogg|mp3|webm|m4a)$/i, '')).toLowerCase();
      out.push({ stem, file });
    }
  } else if (manifest.clips && typeof manifest.clips === 'object') {
    for (const [k, v] of Object.entries(manifest.clips)) {
      if (!v) continue;
      const file = typeof v === 'string' ? v : v.file;
      if (!file || (typeof v === 'object' && (v.silent || v.placeholder))) continue;
      const stem = String(k).replace(/\.(wav|ogg|mp3|webm|m4a)$/i, '').toLowerCase();
      out.push({ stem, file: String(file) });
    }
  }
  return out;
}

export class Audio4399 {
  constructor(baseUrl = '/assets/sounds') {
    this.defaultBaseUrl = String(baseUrl || '/assets/sounds').replace(/\/+$/, '');
    this.baseUrl = this.defaultBaseUrl;
    this.activePackId = '4399_original';
    this.ctx = null;
    this.masterGain = null;
    this.compressor = null;
    this.defaultRawBuffers = new Map(); // stem -> ArrayBuffer (built-in 4399_original)
    this.rawBuffers = new Map(); // stem -> ArrayBuffer (active merged pack)
    this.decodedBuffers = new Map(); // stem -> AudioBuffer
    this.decoding = false;
    this.defaultManifest = null;
    this.manifest = null;
    this.muted = false;
    this.volume = 0.72;
    this.activeVoices = 0;
    this.lastPlayedAt = new Map(); // stem -> performance.now()
    this.lastEventSeq = -1;
    this.fragHitToggle = 0;
    this.loadedFiles = 0;
    this.totalAudible = 0;
    this._loadGen = 0;
    this._defaultLoaded = false;
  }

  async _ensureDefaultPack() {
    if (this._defaultLoaded && this.defaultRawBuffers.size > 0) return true;
    const candidates = [this.defaultBaseUrl];
    if (this.defaultBaseUrl !== '/assets/sounds') {
      candidates.push('/assets/sounds');
    }
    if (this.defaultBaseUrl !== '/assets/sounds/4399_original') {
      candidates.push('/assets/sounds/4399_original');
    }

    for (const base of candidates) {
      try {
        const resp = await fetch(`${base}/manifest.json`, { cache: 'no-cache' });
        if (!resp.ok) continue;
        const manifest = await resp.json();
        const audible = normalizeEntriesFromManifest(manifest);
        this.defaultBaseUrl = base;
        this.defaultManifest = manifest;
        this.totalAudible = audible.length;

        const fetched = new Map();
        await Promise.all(
          audible.map(async (entry) => {
            try {
              const r = await fetch(`${base}/${entry.file}`);
              if (!r.ok) return;
              const buf = await r.arrayBuffer();
              fetched.set(entry.stem, buf);
            } catch (_) {
              // Non-fatal: individual clip failed to fetch
            }
          })
        );
        this.defaultRawBuffers = fetched;
        this._defaultLoaded = true;
        return true;
      } catch (_) {
        // Try next candidate base URL
      }
    }
    console.warn('[Audio4399] Failed to load built-in sound manifest');
    return false;
  }

  async init() {
    const gen = ++this._loadGen;
    const ok = await this._ensureDefaultPack();
    if (!ok || gen !== this._loadGen) return false;

    this.baseUrl = this.defaultBaseUrl;
    this.activePackId = '4399_original';
    this.manifest = this.defaultManifest;
    this.rawBuffers = new Map(this.defaultRawBuffers);
    this.decodedBuffers.clear();
    this.loadedFiles = this.rawBuffers.size;

    if (this.ctx) {
      this._decodeAll(gen).catch(() => {});
    }
    return true;
  }

  /**
   * Switches the active sound pack.
   * Loads `<baseUrl>/manifest.json` and overlays valid clips on top of built-in `4399_original`
   * so partial packs seamlessly fall back per-clip to the original 4399 sounds.
   */
  async setSoundPack(packId, baseUrl = null) {
    const gen = ++this._loadGen;
    await this._ensureDefaultPack();
    if (gen !== this._loadGen) return false;

    const cleanId = packId ? String(packId).trim() : '';
    const isDefault =
      !cleanId ||
      cleanId === '4399_original' ||
      cleanId === 'default' ||
      (baseUrl && String(baseUrl).replace(/\/+$/, '') === this.defaultBaseUrl);

    if (isDefault) {
      this.baseUrl = this.defaultBaseUrl;
      this.activePackId = '4399_original';
      this.manifest = this.defaultManifest;
      this.rawBuffers = new Map(this.defaultRawBuffers);
      this.decodedBuffers.clear();
      this.loadedFiles = this.rawBuffers.size;
      if (this.ctx) {
        this._decodeAll(gen).catch(() => {});
      }
      return true;
    }

    const resolvedBase = (baseUrl ? String(baseUrl) : `/mods/sounds/${encodeURIComponent(cleanId)}`).replace(
      /\/+$/,
      ''
    );

    const merged = new Map(this.defaultRawBuffers);
    let customManifest = null;
    let overrideCount = 0;

    try {
      const resp = await fetch(`${resolvedBase}/manifest.json`, { cache: 'no-cache' });
      if (!resp.ok) {
        console.warn('[Audio4399] Sound pack manifest HTTP', resp.status, resolvedBase);
        return false;
      }
      customManifest = await resp.json();
      const entries = normalizeEntriesFromManifest(customManifest);
      await Promise.all(
        entries.map(async (entry) => {
          try {
            const r = await fetch(`${resolvedBase}/${entry.file}`, { cache: 'no-cache' });
            if (!r.ok) return;
            const buf = await r.arrayBuffer();
            if (buf && buf.byteLength > 0) {
              merged.set(entry.stem, buf);
              overrideCount += 1;
            }
          } catch (_) {
            // Fall back to built-in clip automatically
          }
        })
      );
    } catch (err) {
      console.warn('[Audio4399] Failed to load sound pack:', resolvedBase, err);
      return false;
    }

    if (gen !== this._loadGen) return false;

    this.baseUrl = resolvedBase;
    this.activePackId = cleanId;
    this.manifest = customManifest || this.defaultManifest;
    this.rawBuffers = merged;
    this.decodedBuffers.clear();
    this.loadedFiles = merged.size;

    if (this.ctx) {
      this._decodeAll(gen).catch(() => {});
    }
    return overrideCount >= 0;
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
      this._decodeAll(this._loadGen).catch(() => {});
    }
  }

  async _decodeAll(gen = this._loadGen) {
    if (!this.ctx) return;
    this.decoding = true;
    try {
      const entries = Array.from(this.rawBuffers.entries());
      const tasks = [];
      for (const [stem, arrBuf] of entries) {
        if (gen !== this._loadGen) return;
        if (this.decodedBuffers.has(stem)) continue;
        // Slice a copy so decodeAudioData can detach without clearing rawBuffers.
        const copy = arrBuf.slice(0);
        tasks.push(
          this.ctx
            .decodeAudioData(copy)
            .then((audioBuf) => {
              if (gen === this._loadGen) {
                this.decodedBuffers.set(stem, audioBuf);
              }
            })
            .catch(async () => {
              // If a custom clip failed to decode, automatically fall back to built-in clip!
              const fb = this.defaultRawBuffers.get(stem);
              if (fb && fb !== arrBuf && this.ctx && gen === this._loadGen) {
                try {
                  const fbBuf = await this.ctx.decodeAudioData(fb.slice(0));
                  if (gen === this._loadGen) {
                    this.decodedBuffers.set(stem, fbBuf);
                  }
                } catch (_) {}
              }
            })
        );
      }
      await Promise.all(tasks);
    } finally {
      if (gen === this._loadGen) {
        this.decoding = false;
      }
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
        this.playClip('gatling_motor', 0.5);
        return;
      case 'bounce':
      case 'bounce_0':
      case 'bounce_1':
      case 'crate_spawn':
      case 'click':
      case 'empty_stream':
        // Play only if a custom sound pack explicitly provides an audible override!
        if (this.activePackId !== '4399_original' && this.decodedBuffers.has(key)) {
          this.playClip(key, 0.55);
        }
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

if (typeof window !== 'undefined') {
  window.Audio4399 = Audio4399;
}
