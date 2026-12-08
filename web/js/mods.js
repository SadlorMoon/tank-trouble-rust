// Pure 4399 v4.0 Mod Manager (Skins, Sounds, VFX, Custom Maps, Community Bots)
// Discovers installed mods via GET /api/mods, persists user selection in localStorage,
// gracefully falls back to built-in packs when offline/static-only, and hot-swaps assets live.

const STORAGE_KEY = 'tt4399_mods_v1';

const FALLBACK_CATALOG = {
  skins: [
    {
      id: '4399_original',
      name: '4399 原版经典',
      author: 'Pure 4399',
      version: '4.0',
      description: '原版 4399 TankTrouble v4.0 经典提取贴图包',
      builtin: true,
      base_url: '/assets/skins',
    },
  ],
  sounds: [
    {
      id: '4399_original',
      name: '4399 原版音效',
      author: 'Pure 4399',
      version: '4.0',
      description: '原版 4399 TankTrouble v4.0 30 条经典音效包',
      builtin: true,
      base_url: '/assets/sounds',
    },
  ],
  vfx: [
    {
      id: 'classic',
      name: '4399 原版特效',
      author: 'Pure 4399',
      version: '4.0',
      description: '原版 4399 像素粒子、激光、护盾与爆炸特效',
      builtin: true,
      base_url: '',
      url: '',
    },
  ],
  maps: [],
  bots: [],
};

function cloneFallbackCatalog() {
  return {
    skins: FALLBACK_CATALOG.skins.map((x) => ({ ...x })),
    sounds: FALLBACK_CATALOG.sounds.map((x) => ({ ...x })),
    vfx: FALLBACK_CATALOG.vfx.map((x) => ({ ...x })),
    maps: [],
    bots: [],
  };
}

export class ModManager {
  constructor(opts = {}) {
    this.sprites = opts.sprites || null;
    this.audio = opts.audio || null;
    this.vfx = opts.vfx || null;
    this.onApplyCustomMap = opts.onApplyCustomMap || null; // (jsonStringOrEmpty, mapMeta) => Promise|boolean
    this.onBotsUpdated = opts.onBotsUpdated || null; // (communityBots, allModBots) => void
    this.onCatalogUpdated = opts.onCatalogUpdated || null; // (catalog, active) => void
    this.onToast = opts.onToast || null;

    this.catalog = cloneFallbackCatalog();
    this.serverAvailable = false;
    this.activeCustomMapJson = null;
    this.active = this._loadSavedState();
  }

  _loadSavedState() {
    const def = {
      skinId: '4399_original',
      soundId: '4399_original',
      vfxId: 'classic',
      mapId: '',
    };
    try {
      const raw = localStorage.getItem(STORAGE_KEY);
      if (!raw) return def;
      const parsed = JSON.parse(raw);
      return {
        skinId: typeof parsed?.skinId === 'string' && parsed.skinId ? parsed.skinId : def.skinId,
        soundId: typeof parsed?.soundId === 'string' && parsed.soundId ? parsed.soundId : def.soundId,
        vfxId: typeof parsed?.vfxId === 'string' && parsed.vfxId ? parsed.vfxId : def.vfxId,
        mapId: typeof parsed?.mapId === 'string' ? parsed.mapId : def.mapId,
      };
    } catch (_) {
      return def;
    }
  }

  _saveState() {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(this.active));
    } catch (_) {}
  }

  async refreshMods(silent = false) {
    let ok = false;
    try {
      const resp = await fetch('/api/mods', { cache: 'no-cache' });
      if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
      const data = await resp.json();
      const fb = cloneFallbackCatalog();
      this.catalog = {
        skins: Array.isArray(data?.skins) && data.skins.length > 0 ? data.skins : fb.skins,
        sounds: Array.isArray(data?.sounds) && data.sounds.length > 0 ? data.sounds : fb.sounds,
        vfx: Array.isArray(data?.vfx) && data.vfx.length > 0 ? data.vfx : fb.vfx,
        maps: Array.isArray(data?.maps) ? data.maps : [],
        bots: Array.isArray(data?.bots) ? data.bots : [],
      };
      this.serverAvailable = true;
      ok = true;
    } catch (_) {
      // Static-only / offline fallback: retain built-in defaults cleanly without throwing
      this.serverAvailable = false;
      this.catalog = cloneFallbackCatalog();
    }

    // Reconcile saved selections if a mod folder was removed on disk
    if (!this.catalog.skins.some((s) => s.id === this.active.skinId)) {
      this.active.skinId = '4399_original';
    }
    if (!this.catalog.sounds.some((s) => s.id === this.active.soundId)) {
      this.active.soundId = '4399_original';
    }
    if (!this.catalog.vfx.some((v) => v.id === this.active.vfxId)) {
      const defVfx = this.catalog.vfx.find((v) => v.builtin) || this.catalog.vfx[0];
      this.active.vfxId = defVfx ? defVfx.id : 'classic';
    }
    if (this.active.mapId && this.active.mapId !== '__editor__' && !this.catalog.maps.some((m) => m.id === this.active.mapId)) {
      this.active.mapId = '';
    }
    this._saveState();

    if (this.onBotsUpdated) {
      this.onBotsUpdated(this.getCommunityBots(), this.catalog.bots);
    }
    if (this.onCatalogUpdated) {
      this.onCatalogUpdated(this.catalog, this.active);
    }
    if (!silent && this.onToast) {
      if (ok) {
        const commCount =
          this.catalog.skins.filter((x) => !x.builtin).length +
          this.catalog.sounds.filter((x) => !x.builtin).length +
          this.catalog.vfx.filter((x) => !x.builtin).length +
          this.catalog.maps.length +
          this.getCommunityBots().length;
        this.onToast(`模组扫描完成：发现 ${commCount} 个扩展模组`, 'ok', 1800);
      } else {
        this.onToast('离线模式：仅使用 4399 内置资源', '', 1800);
      }
    }
    return { ok, catalog: this.catalog };
  }

  async restoreSavedSelections({ applyMap = true } = {}) {
    if (this.active.skinId && this.active.skinId !== '4399_original') {
      await this.applySkinPack(this.active.skinId, { silent: true });
    }
    if (this.active.soundId && this.active.soundId !== '4399_original') {
      await this.applySoundPack(this.active.soundId, { silent: true });
    }
    if (this.active.vfxId && this.active.vfxId !== 'classic' && this.active.vfxId !== 'classic_4399') {
      await this.applyVfxPack(this.active.vfxId, { silent: true });
    }
    if (applyMap && this.active.mapId && this.active.mapId !== '__editor__') {
      await this.applyMapMod(this.active.mapId, { silent: true });
    }
  }

  getCommunityBots() {
    return (this.catalog.bots || []).filter((b) => b && !b.builtin);
  }

  getActiveState() {
    return { ...this.active };
  }

  async applySkinPack(id, { silent = false } = {}) {
    const cleanId = id ? String(id).trim() : '4399_original';
    const entry = this.catalog.skins.find((s) => s.id === cleanId);
    const targetId = entry ? entry.id : '4399_original';
    const baseUrl = entry ? entry.base_url : '/assets/skins';

    let ok = true;
    if (this.sprites && typeof this.sprites.setSkinPack === 'function') {
      ok = await this.sprites.setSkinPack(targetId, baseUrl);
    }
    if (ok) {
      this.active.skinId = targetId;
      this._saveState();
    }
    if (this.onCatalogUpdated) this.onCatalogUpdated(this.catalog, this.active);
    if (!silent && this.onToast) {
      const label = entry ? entry.name : targetId;
      this.onToast(ok ? `已切换皮肤包：${label}` : `皮肤包加载失败，保留当前皮肤`, ok ? 'ok' : 'warn', 2000);
    }
    return ok;
  }

  async applySoundPack(id, { silent = false } = {}) {
    const cleanId = id ? String(id).trim() : '4399_original';
    const entry = this.catalog.sounds.find((s) => s.id === cleanId);
    const targetId = entry ? entry.id : '4399_original';
    const baseUrl = entry ? entry.base_url : '/assets/sounds';

    let ok = true;
    if (this.audio && typeof this.audio.setSoundPack === 'function') {
      ok = await this.audio.setSoundPack(targetId, baseUrl);
    }
    if (ok) {
      this.active.soundId = targetId;
      this._saveState();
    }
    if (this.onCatalogUpdated) this.onCatalogUpdated(this.catalog, this.active);
    if (!silent && this.onToast) {
      const label = entry ? entry.name : targetId;
      this.onToast(ok ? `已切换音效包：${label}` : `音效包加载失败，已回退原版`, ok ? 'ok' : 'warn', 2000);
    }
    return ok;
  }

  async applyVfxPack(id, { silent = false } = {}) {
    const defVfx = this.catalog.vfx.find((v) => v.builtin) || this.catalog.vfx[0];
    const classicId = defVfx ? defVfx.id : 'classic';
    const cleanId = id ? String(id).trim() : classicId;
    const entry = this.catalog.vfx.find((v) => v.id === cleanId);
    const isClassic = !entry || entry.builtin || cleanId === 'classic' || cleanId === 'classic_4399' || cleanId === 'default';
    const targetId = isClassic ? classicId : entry.id;

    let ok = true;
    if (this.vfx) {
      if (isClassic) {
        if (typeof this.vfx.setVfxMod === 'function') this.vfx.setVfxMod(null);
      } else if (typeof this.vfx.loadVfxMod === 'function') {
        const url = entry.url || `/mods/vfx/${encodeURIComponent(entry.id)}/vfx.json`;
        ok = await this.vfx.loadVfxMod(url);
      }
    }
    if (ok) {
      this.active.vfxId = targetId;
      this._saveState();
    }
    if (this.onCatalogUpdated) this.onCatalogUpdated(this.catalog, this.active);
    if (!silent && this.onToast) {
      const label = entry ? entry.name : '4399 原版特效';
      this.onToast(ok ? `已切换特效包：${label}` : `特效包加载失败`, ok ? 'ok' : 'warn', 2000);
    }
    return ok;
  }

  async applyMapMod(id, { silent = false } = {}) {
    const cleanId = id ? String(id).trim() : '';
    if (!cleanId || cleanId === 'random' || cleanId === 'none') {
      this.active.mapId = '';
      this.activeCustomMapJson = null;
      this._saveState();
      let ok = true;
      if (this.onApplyCustomMap) {
        ok = (await this.onApplyCustomMap('', null)) !== false;
      }
      if (this.onCatalogUpdated) this.onCatalogUpdated(this.catalog, this.active);
      if (!silent && this.onToast) {
        this.onToast('已恢复经典随机迷宫', 'ok', 1800);
      }
      return ok;
    }

    const entry = this.catalog.maps.find((m) => m.id === cleanId);
    const url = entry?.url || `/api/mods/maps/${encodeURIComponent(cleanId)}`;
    try {
      const resp = await fetch(url, { cache: 'no-cache' });
      if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
      const jsonStr = await resp.text();
      // Sanity check JSON parse before passing to WASM/server
      const parsed = JSON.parse(jsonStr);
      if (!parsed || typeof parsed !== 'object') throw new Error('invalid map json');

      let applied = true;
      if (this.onApplyCustomMap) {
        applied = (await this.onApplyCustomMap(jsonStr, entry || parsed)) !== false;
      }
      if (applied) {
        this.active.mapId = cleanId;
        this.activeCustomMapJson = jsonStr;
        this._saveState();
      }
      if (this.onCatalogUpdated) this.onCatalogUpdated(this.catalog, this.active);
      if (!silent && this.onToast) {
        const name = entry?.name || parsed.name || cleanId;
        this.onToast(applied ? `已加载自定义地图：${name}` : `地图加载被拒绝：${name}`, applied ? 'ok' : 'warn', 2200);
      }
      return applied;
    } catch (err) {
      console.warn('[ModManager] Failed to load map mod:', cleanId, err);
      if (!silent && this.onToast) {
        this.onToast(`自定义地图加载失败 (${cleanId})`, 'warn', 2400);
      }
      return false;
    }
  }

  /**
   * Applies an ad-hoc map JSON produced by the interactive Map Editor.
   */
  async applyInlineMapJson(jsonStr, meta = null) {
    this.active.mapId = '__editor__';
    this.activeCustomMapJson = jsonStr;
    // Do not persist ephemeral editor map id across page reloads
    let applied = true;
    if (this.onApplyCustomMap) {
      applied = (await this.onApplyCustomMap(jsonStr, meta)) !== false;
    }
    if (this.onCatalogUpdated) this.onCatalogUpdated(this.catalog, this.active);
    return applied;
  }
}

if (typeof window !== 'undefined') {
  window.ModManager = ModManager;
}
