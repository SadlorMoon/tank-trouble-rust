// Pure 4399 v4.0 Original Sprite Pack Loader, Offscreen Team-Tint Cache & Vector Fallback Renderer
// Loads directly from /assets/skins/ (mapped by web/serve.py to local_assets/skins/4399_original/).

const PIXELS_PER_UNIT = 4.0;

// Authentic 4399 team color definitions matching Desktop assets.rs COLORS & render/tank.rs TankColors.
export const TEAM_PALETTE = [
  { name: '红方', hull: '#FF0000', turret: '#FF0000', body: '#AB1616', vecTurret: '#E61919', light: '#FF5353', shade: '#B01515', energy: '#EF4141', badge: '#E61919' },
  { name: '绿方', hull: '#00FF00', turret: '#00FF00', body: '#137A13', vecTurret: '#19D919', light: '#76EB58', shade: '#149714', energy: '#31BA5B', badge: '#19B819' },
  { name: '蓝方', hull: '#0000FF', turret: '#0000FF', body: '#173CB6', vecTurret: '#1A53FF', light: '#729BFF', shade: '#183CC5', energy: '#4E80EC', badge: '#1A53FF' },
  { name: '橙方', hull: '#E67E22', turret: '#E67E22', body: '#B35912', vecTurret: '#E67E22', light: '#FFA95C', shade: '#9E4B0D', energy: '#F39C3D', badge: '#E67E22' },
  { name: '紫方', hull: '#9B30FF', turret: '#9B30FF', body: '#6D1AB8', vecTurret: '#9B30FF', light: '#C688FF', shade: '#5E14A3', energy: '#B05CFF', badge: '#9B30FF' },
  { name: '青方', hull: '#00B8CC', turret: '#00B8CC', body: '#008291', vecTurret: '#00B8CC', light: '#5EE6F5', shade: '#006E7A', energy: '#26D0E3', badge: '#009FB0' },
  { name: '洋红', hull: '#E62E8A', turret: '#E62E8A', body: '#A81D62', vecTurret: '#E62E8A', light: '#FF78BC', shade: '#941655', energy: '#F052A1', badge: '#D9267F' },
  { name: '金方', hull: '#C89B00', turret: '#C89B00', body: '#947200', vecTurret: '#C89B00', light: '#F5CF4C', shade: '#806200', energy: '#E0B319', badge: '#C89B00' },
];

export const LAIKA_COLORS = {
  name: 'Laika',
  hull: '#262626',
  turret: '#666666',
  body: '#262626',
  vecTurret: '#666666',
  light: '#959595',
  shade: '#484848',
  energy: '#8D95A7',
  badge: '#333333',
};

// Matches desktop crates/tank_debug_app/src/render/tank.rs player_for_mode() & spectator_hud.rs
export const TEAM_2V2_PALETTE = [
  { name: '红队1', hull: '#FF0000', turret: '#FF0000', body: '#AB1616', vecTurret: '#E61919', light: '#FF5353', shade: '#B01515', energy: '#EF4141', badge: '#E61919' },
  { name: '红队2', hull: '#FF5A1F', turret: '#FF5A1F', body: '#C43B14', vecTurret: '#FF5A1F', light: '#FF9366', shade: '#A82E0C', energy: '#FF6B35', badge: '#FF6B35' },
  { name: '蓝队1', hull: '#0000FF', turret: '#0000FF', body: '#173CB6', vecTurret: '#1A53FF', light: '#729BFF', shade: '#183CC5', energy: '#4E80EC', badge: '#1A53FF' },
  { name: '蓝队2', hull: '#00A6CC', turret: '#00A6CC', body: '#007594', vecTurret: '#00A6CC', light: '#5EE6F5', shade: '#005E78', energy: '#1BC5E0', badge: '#0099CC' },
];

export function isLaikaSlot(slot, aiMask = 0, isTeam2v2 = false) {
  if (isTeam2v2) return false;
  return slot === 1 && ((aiMask & (1 << 1)) !== 0);
}

export function getTeamColors(slot, aiMask = 0, isTeam2v2 = false) {
  if (isTeam2v2) {
    const idx = Math.max(0, Number(slot) || 0) % TEAM_2V2_PALETTE.length;
    return TEAM_2V2_PALETTE[idx];
  }
  if (isLaikaSlot(slot, aiMask, false)) {
    return LAIKA_COLORS;
  }
  const idx = Math.max(0, Number(slot) || 0) % TEAM_PALETTE.length;
  return TEAM_PALETTE[idx];
}

export function getTeamCacheKey(slot, aiMask = 0, isTeam2v2 = false) {
  if (isTeam2v2) {
    return `t2v2_${Math.max(0, Number(slot) || 0) % TEAM_2V2_PALETTE.length}`;
  }
  if (isLaikaSlot(slot, aiMask, false)) return 'laika';
  return `p${Math.max(0, Number(slot) || 0) % TEAM_PALETTE.length}`;
}

export function normalizeWeaponKey(weapon) {
  if (weapon === null || weapon === undefined) return 'bullet';
  if (typeof weapon === 'number') {
    const byId = ['bullet', 'laser', 'frag', 'gatling', 'homing', 'remote', 'death_ray', 'mine'];
    return byId[weapon] || 'bullet';
  }
  const s = String(weapon).toLowerCase().replace(/[\s-]+/g, '_');
  if (s === 'bullet' || s === 'normal' || s === 'default') return 'bullet';
  if (s === 'laser') return 'laser';
  if (s === 'frag' || s === 'frag_bomb' || s === 'fragbomb') return 'frag';
  if (s === 'gatling') return 'gatling';
  if (s === 'homing' || s === 'homing_missile') return 'homing';
  if (s === 'rcmissile' || s === 'rc_missile' || s === 'remote' || s === 'rc') return 'remote';
  if (s === 'deathray' || s === 'death_ray') return 'death_ray';
  if (s === 'mine') return 'mine';
  if (s === 'eltoro' || s === 'el_toro') return 'el_toro';
  return 'bullet';
}

export function normalizeEquipKey(equip) {
  if (!equip) return null;
  if (typeof equip === 'number') {
    return equip === 1 ? 'shield' : equip === 2 ? 'el_toro' : null;
  }
  const s = String(equip).toLowerCase().replace(/[\s-]+/g, '_');
  if (s === 'shield') return 'shield';
  if (s === 'el_toro' || s === 'eltoro' || s === 'toro') return 'el_toro';
  return null;
}

export function normalizeProjectileKey(kind) {
  if (kind === null || kind === undefined) return 'frag';
  if (typeof kind === 'number') {
    const byId = ['frag', 'fragment', 'gatling', 'homing', 'remote'];
    return byId[kind] || 'frag';
  }
  const s = String(kind).toLowerCase().replace(/[\s-]+/g, '_');
  if (s === 'fragbomb' || s === 'frag_bomb' || s === 'frag') return 'frag';
  if (s === 'fragment' || s === 'shrapnel') return 'fragment';
  if (s === 'gatling') return 'gatling';
  if (s === 'homing' || s === 'homing_missile') return 'homing';
  if (s === 'rcmissile' || s === 'rc_missile' || s === 'remote') return 'remote';
  return s;
}

export const WEAPON_LABELS_ZH = {
  bullet: '普通炮弹',
  laser: '反射激光',
  frag: '破片炸弹',
  gatling: '加特林',
  homing: '追踪导弹',
  remote: '遥控导弹',
  death_ray: '死光炮',
  mine: '隐形地雷',
};

const CORE_PRELOAD_LIST = [
  'tank/hull_base.png',
  'tank/hull_overlay.png',
  'tank/turrets/bullet_base.png',
  'tank/turrets/bullet_overlay.png',
  'tank/turrets/bullet_recoil_base.png',
  'tank/turrets/bullet_recoil_overlay.png',
  'tank/turrets/bullet_recover_base.png',
  'tank/turrets/bullet_recover_overlay.png',
  'tank/turrets/laser_base.png',
  'tank/turrets/laser_overlay.png',
  'tank/turrets/frag_base.png',
  'tank/turrets/frag_overlay.png',
  'tank/turrets/frag_recoil_base.png',
  'tank/turrets/frag_recoil_overlay.png',
  'tank/turrets/frag_recover_1_base.png',
  'tank/turrets/frag_recover_1_overlay.png',
  'tank/turrets/frag_recover_2_base.png',
  'tank/turrets/frag_recover_2_overlay.png',
  'tank/turrets/frag_recover_3_base.png',
  'tank/turrets/frag_recover_3_overlay.png',
  'tank/turrets/gatling_base.png',
  'tank/turrets/gatling_overlay.png',
  'tank/turrets/gatling_spin_2_base.png',
  'tank/turrets/gatling_spin_2_overlay.png',
  'tank/turrets/gatling_spin_3_base.png',
  'tank/turrets/gatling_spin_3_overlay.png',
  'tank/turrets/homing_base.png',
  'tank/turrets/homing_overlay.png',
  'tank/turrets/homing_spent_base.png',
  'tank/turrets/homing_spent_overlay.png',
  'tank/turrets/remote_base.png',
  'tank/turrets/remote_overlay.png',
  'tank/turrets/remote_spent_base.png',
  'tank/turrets/remote_spent_overlay.png',
  'tank/turrets/death_ray_base.png',
  'tank/turrets/death_ray_overlay.png',
  'tank/turrets/el_toro_base.png',
  'tank/turrets/el_toro_overlay.png',
  'tank/turrets/mine_base.png',
  'tank/turrets/mine_overlay.png',
  'crates/crate.png',
  'crates/laser.png',
  'crates/frag.png',
  'crates/gatling.png',
  'crates/homing.png',
  'crates/el_toro.png',
  'crates/death_ray.png',
  'crates/mine.png',
  'crates/remote.png',
  'crates/unlabeled_target.png',
  'crates/unlabeled_triangles.png',
  'projectiles/bullet.png',
  'projectiles/frag.png',
  'projectiles/fragment.png',
  'projectiles/gatling.png',
  'projectiles/homing_base.png',
  'projectiles/homing_overlay.png',
  'projectiles/remote_base.png',
  'projectiles/remote_overlay.png',
  'projectiles/mine_idle_base.png',
  'projectiles/mine_idle_overlay.png',
  'projectiles/mine_armed_base.png',
  'projectiles/mine_armed_overlay.png',
  'projectiles/mine_armed_off_base.png',
  'projectiles/mine_armed_off_overlay.png',
  'laika/idle.png',
  'laika/scoff.png',
  'laika/growl.png',
  'laika/blink.png',
];

export class Sprites4399 {
  constructor(baseUrl = '/assets/skins') {
    this.baseUrl = baseUrl.replace(/\/+$/, '');
    this.manifest = null;
    this.ppu = PIXELS_PER_UNIT;
    this.rawImages = new Map(); // path -> { img, offset, size, loaded, failed }
    this._imageCache = new Map(); // srcPath -> Promise<HTMLImageElement | null>
    this.tintedCache = new Map(); // key -> { canvas, offset }
    this.shieldCrateCanvas = null;
    this.ready = false;
    this.loadedCount = 0;
    this.totalCount = 0;
    this.enabled = true;
  }

  async init() {
    try {
      const resp = await fetch(`${this.baseUrl}/manifest.json`, { cache: 'no-cache' });
      if (!resp.ok) {
        console.warn('[Sprites4399] manifest.json HTTP', resp.status);
        return false;
      }
      this.manifest = await resp.json();
      this.ppu = Number(this.manifest.pixels_per_unit) || PIXELS_PER_UNIT;
      const spriteEntries = this.manifest.sprites || {};
      const allPaths = Object.keys(spriteEntries);

      // Prioritize core gameplay sprites first, then load remaining death_ray fire frames in background.
      const coreSet = new Set(CORE_PRELOAD_LIST);
      const primary = allPaths.filter((p) => coreSet.has(p));
      const secondary = allPaths.filter((p) => !coreSet.has(p));
      this.totalCount = allPaths.length;

      await Promise.all(primary.map((p) => this._loadOne(p, spriteEntries[p])));
      this.ready = true;

      // Load remaining animation frames (death_ray_fire_01..11, effects, etc.) asynchronously.
      Promise.all(secondary.map((p) => this._loadOne(p, spriteEntries[p]))).catch(() => {});
      return true;
    } catch (err) {
      console.warn('[Sprites4399] Failed to load manifest, using vector fallback:', err);
      return false;
    }
  }

  _loadImage(srcPath) {
    let promise = this._imageCache.get(srcPath);
    if (!promise) {
      promise = new Promise((resolve) => {
        const img = new Image();
        img.decoding = 'async';
        img.onload = () => resolve(img);
        img.onerror = () => resolve(null);
        img.src = `${this.baseUrl}/${srcPath}`;
      });
      this._imageCache.set(srcPath, promise);
    }
    return promise;
  }

  _loadOne(path, meta) {
    if (this.rawImages.has(path)) return Promise.resolve();
    const srcPath = typeof meta?.file === 'string' && meta.file ? meta.file : path;
    const entry = {
      img: null,
      offset: Array.isArray(meta?.offset)
        ? [Number(meta.offset[0]), Number(meta.offset[1])]
        : Array.isArray(meta?.anchor)
          ? [-Number(meta.anchor[0]) / this.ppu, -Number(meta.anchor[1]) / this.ppu]
          : [0, 0],
      size: Array.isArray(meta?.size) ? meta.size : null,
      loaded: false,
      failed: false,
    };
    this.rawImages.set(path, entry);

    return this._loadImage(srcPath).then((img) => {
      if (img) {
        entry.img = img;
        entry.loaded = true;
        this.loadedCount += 1;
      } else {
        entry.failed = true;
      }
    });
  }

  getStatic(path) {
    if (!this.enabled) return null;
    const entry = this.rawImages.get(path);
    if (!entry || !entry.loaded || !entry.img) return null;
    return { image: entry.img, offset: entry.offset };
  }

  /**
   * Returns a cached offscreen Canvas with base tinted to exact 4399 team RGB + overlay composited on top.
   * Zero per-frame pixel manipulation at 120Hz.
   */
  getTinted(prefix, slot, aiMask = 0, isChassis = false, isTeam2v2 = false) {
    if (!this.enabled) return null;
    const baseEntry = this.rawImages.get(`${prefix}_base.png`);
    const overEntry = this.rawImages.get(`${prefix}_overlay.png`);
    if (!baseEntry?.loaded || !overEntry?.loaded || !baseEntry.img || !overEntry.img) {
      return null;
    }

    const teamKey = getTeamCacheKey(slot, aiMask, isTeam2v2);
    const cacheKey = `${prefix}|${isChassis ? 'H' : 'T'}|${teamKey}`;
    const cached = this.tintedCache.get(cacheKey);
    if (cached) return cached;

    const colors = getTeamColors(slot, aiMask, isTeam2v2);
    const tintHex = isChassis ? colors.hull : colors.turret;
    const ppu = this.ppu;

    const bx = baseEntry.offset[0] * ppu;
    const by = baseEntry.offset[1] * ppu;
    const ox = overEntry.offset[0] * ppu;
    const oy = overEntry.offset[1] * ppu;

    const minX = Math.min(bx, ox);
    const minY = Math.min(by, oy);
    const maxX = Math.max(bx + baseEntry.img.width, ox + overEntry.img.width);
    const maxY = Math.max(by + baseEntry.img.height, oy + overEntry.img.height);

    const w = Math.max(1, Math.ceil(maxX - minX));
    const h = Math.max(1, Math.ceil(maxY - minY));

    const canvas = document.createElement('canvas');
    canvas.width = w;
    canvas.height = h;
    const cctx = canvas.getContext('2d');

    // Draw base silhouette and replace its RGB with exact 4399 team color while preserving alpha.
    cctx.drawImage(baseEntry.img, bx - minX, by - minY);
    cctx.globalCompositeOperation = 'source-in';
    cctx.fillStyle = tintHex;
    cctx.fillRect(0, 0, w, h);

    // Draw crisp shading/outline overlay on top.
    cctx.globalCompositeOperation = 'source-over';
    cctx.drawImage(overEntry.img, ox - minX, oy - minY);

    const sprite = {
      image: canvas,
      offset: [minX / ppu, minY / ppu],
    };
    this.tintedCache.set(cacheKey, sprite);
    return sprite;
  }

  getLaikaPortrait(pose = 'idle') {
    const p = this.rawImages.get(`laika/${pose}.png`) || this.rawImages.get('laika/idle.png');
    if (p && p.loaded && p.img) {
      return { image: p.img, offset: p.offset };
    }
    return null;
  }

  /**
   * Exact 4399 sprite draw transform matching desktop assets.rs (pixels_per_unit = 4.0).
   */
  drawSprite(ctx, sprite, ox, oy, x, y, angleDeg, entityScale, viewScale, alpha = 1.0) {
    if (!sprite || !sprite.image || alpha <= 0) return false;
    ctx.save();
    ctx.imageSmoothingEnabled = true;
    if ('imageSmoothingQuality' in ctx) ctx.imageSmoothingQuality = 'high';
    if (alpha < 0.999) ctx.globalAlpha *= alpha;
    ctx.translate(ox + x * viewScale, oy + y * viewScale);
    if (angleDeg !== 0) ctx.rotate((angleDeg * Math.PI) / 180);
    const s = (entityScale * viewScale) / this.ppu;
    ctx.scale(s, s);
    ctx.drawImage(sprite.image, sprite.offset[0] * this.ppu, sprite.offset[1] * this.ppu);
    ctx.restore();
    return true;
  }

  _drawTankShadow(ctx, ox, oy, x, y, angleDeg, tankScale, viewScale) {
    const s = tankScale * viewScale;
    ctx.save();
    ctx.translate(ox + x * viewScale + 4.8 * s, oy + y * viewScale + 6.4 * s);
    ctx.rotate((angleDeg * Math.PI) / 180);
    ctx.fillStyle = 'rgba(0, 0, 0, 0.14)';
    ctx.beginPath();
    if (typeof ctx.roundRect === 'function') {
      ctx.roundRect(-29 * s, -39 * s, 58 * s, 78 * s, 9 * s);
    } else {
      ctx.rect(-29 * s, -39 * s, 58 * s, 78 * s);
    }
    ctx.fill();
    ctx.restore();
  }

  _drawCrateShadow(ctx, ox, oy, x, y, angleDeg, crateScale, viewScale) {
    const s = crateScale * viewScale;
    ctx.save();
    ctx.translate(ox + x * viewScale + 1.4 * s, oy + y * viewScale + 1.9 * s);
    ctx.rotate((angleDeg * Math.PI) / 180);
    ctx.fillStyle = 'rgba(0, 0, 0, 0.15)';
    ctx.fillRect(-10 * s, -10 * s, 20 * s, 20 * s);
    ctx.restore();
  }

  drawTank(ctx, ox, oy, x, y, angleDeg, tankScale, weapon, turretVariant, hasElToro, slot, aiMask, viewScale, isTeam2v2 = false) {
    const weaponKey = normalizeWeaponKey(weapon);
    const hull = this.getTinted('tank/hull', slot, aiMask, true, isTeam2v2);

    let turret = null;
    if (hasElToro) {
      turret = this.getTinted('tank/turrets/el_toro', slot, aiMask, false, isTeam2v2);
    } else {
      if (turretVariant) {
        const cleanVariant = String(turretVariant).replace(/\.png$/, '');
        turret = this.getTinted(`tank/turrets/${cleanVariant}`, slot, aiMask, false, isTeam2v2);
      }
      if (!turret) {
        turret = this.getTinted(`tank/turrets/${weaponKey}`, slot, aiMask, false, isTeam2v2);
      }
      if (!turret) {
        turret = this.getTinted('tank/turrets/bullet', slot, aiMask, false, isTeam2v2);
      }
    }

    if (hull && turret) {
      this.drawSprite(ctx, hull, ox, oy, x, y, angleDeg, tankScale, viewScale, 1.0);
      this.drawSprite(ctx, turret, ox, oy, x, y, angleDeg, tankScale, viewScale, 1.0);
      return true;
    }

    // Crisp 4399 vector fallback (matches crates/tank_debug_app/src/render/tank.rs).
    this._drawVectorTank(ctx, ox, oy, x, y, angleDeg, tankScale, weaponKey, hasElToro, slot, aiMask, viewScale, isTeam2v2);
    return false;
  }

  _drawVectorTank(ctx, ox, oy, x, y, angleDeg, tankScale, weaponKey, hasElToro, slot, aiMask, viewScale, isTeam2v2 = false) {
    const c = getTeamColors(slot, aiMask, isTeam2v2);
    ctx.save();
    ctx.translate(ox + x * viewScale, oy + y * viewScale);
    ctx.rotate((angleDeg * Math.PI) / 180);
    const s = tankScale * viewScale;
    ctx.scale(s, s);

    const outlinedRect = (rx, ry, rw, rh, fill) => {
      ctx.fillStyle = '#111111';
      ctx.fillRect(rx, ry, rw, rh);
      ctx.fillStyle = fill;
      ctx.fillRect(rx + 2, ry + 2, rw - 4, rh - 4);
    };

    // Hull & treads
    outlinedRect(-21, -33, 42, 70, c.body);
    ctx.fillStyle = c.vecTurret;
    ctx.fillRect(-17, -30, 34, 13);
    ctx.fillStyle = c.shade;
    ctx.fillRect(-14, 25, 28, 6);

    for (const tx of [-30, 18]) {
      outlinedRect(tx, -40, 12, 80, '#494949');
      ctx.strokeStyle = '#838383';
      ctx.lineWidth = 2.4;
      ctx.beginPath();
      for (const ty of [-30, -20, -10, 0, 10, 20, 30]) {
        ctx.moveTo(tx + 2, ty);
        ctx.lineTo(tx + 10, ty);
      }
      ctx.stroke();
    }

    // Barrel
    if (weaponKey === 'laser') {
      outlinedRect(-5, -61, 10, 47, c.light);
      outlinedRect(-15, -40, 8, 24, c.vecTurret);
      outlinedRect(7, -40, 8, 24, c.vecTurret);
    } else if (weaponKey === 'frag') {
      outlinedRect(-13, -50, 26, 38, c.vecTurret);
      outlinedRect(-15, -55, 30, 12, c.shade);
    } else if (weaponKey === 'gatling') {
      outlinedRect(-12, -52, 8, 43, c.vecTurret);
      outlinedRect(-4, -56, 8, 43, c.vecTurret);
      outlinedRect(4, -52, 8, 43, c.vecTurret);
      outlinedRect(-12, -44, 24, 7, c.shade);
    } else if (weaponKey === 'homing' || weaponKey === 'remote') {
      ctx.beginPath();
      ctx.moveTo(0, -61);
      ctx.lineTo(10, -47);
      ctx.lineTo(10, -27);
      ctx.lineTo(15, -14);
      ctx.lineTo(-15, -14);
      ctx.lineTo(-10, -27);
      ctx.lineTo(-10, -47);
      ctx.closePath();
      ctx.fillStyle = c.vecTurret;
      ctx.fill();
      ctx.strokeStyle = '#111111';
      ctx.lineWidth = 3;
      ctx.stroke();
      if (weaponKey === 'remote') {
        outlinedRect(11, 10, 5, 24, c.shade);
      }
    } else if (weaponKey === 'death_ray') {
      outlinedRect(-13, -42, 26, 31, c.shade);
      outlinedRect(-13, -52, 8, 40, c.vecTurret);
      outlinedRect(5, -52, 8, 40, c.vecTurret);
    } else if (weaponKey === 'mine') {
      outlinedRect(-24, -28, 48, 21, c.vecTurret);
      ctx.fillStyle = '#111111';
      ctx.fillRect(-19, -23, 38, 5);
    } else {
      outlinedRect(-7, -52, 14, 42, c.vecTurret);
      outlinedRect(-9, -52, 18, 9, c.shade);
    }

    // Turret dome
    ctx.beginPath();
    ctx.arc(0, 4, 21, 0, Math.PI * 2);
    ctx.fillStyle = c.shade;
    ctx.fill();
    ctx.beginPath();
    ctx.arc(0, 1, 21, 0, Math.PI * 2);
    ctx.fillStyle = '#111111';
    ctx.fill();
    const grad = ctx.createLinearGradient(-13, -13, 15, 16);
    grad.addColorStop(0, c.light);
    grad.addColorStop(0.52, c.vecTurret);
    grad.addColorStop(1, c.shade);
    ctx.beginPath();
    ctx.arc(0, 1, 18.5, 0, Math.PI * 2);
    ctx.fillStyle = grad;
    ctx.fill();

    // Hatch
    ctx.beginPath();
    ctx.arc(3, 4, 6, 0, Math.PI * 2);
    ctx.fillStyle = c.shade;
    ctx.fill();
    ctx.strokeStyle = '#111111';
    ctx.lineWidth = 1.5;
    ctx.stroke();

    if (hasElToro) {
      this._drawVectorHorns(ctx);
    }
    ctx.restore();
  }

  _drawVectorHorns(ctx) {
    for (const side of [-1, 1]) {
      ctx.save();
      ctx.scale(side * 2.2, 2.2);
      ctx.beginPath();
      ctx.moveTo(10.1, -7.7);
      ctx.quadraticCurveTo(17.3, -12.5, 17.7, -20.0);
      ctx.lineTo(16.8, -25.6);
      ctx.quadraticCurveTo(22.9, -22.4, 24.3, -16.0);
      ctx.quadraticCurveTo(24.4, -9.4, 18.4, -4.0);
      ctx.lineTo(15.4, -3.5);
      ctx.closePath();
      ctx.fillStyle = '#EEF4F8';
      ctx.fill();
      ctx.strokeStyle = '#171B23';
      ctx.lineWidth = 1.36;
      ctx.stroke();
      ctx.restore();
    }
  }

  drawCrate(ctx, ox, oy, crate, unit, viewScale, alpha = 1.0) {
    const sNow = Number(crate.scale) || 0;
    const sPrev = crate.pscale !== undefined ? Number(crate.pscale) : sNow;
    const interpScale = sPrev + (sNow - sPrev) * alpha;
    const crateScale = interpScale * unit;
    if (crateScale <= 0.001) return;
    const angle = Number(crate.angle ?? crate.angle_deg ?? 0);
    const equipKey = normalizeEquipKey(crate.equip);
    const weaponKey = crate.weapon ? normalizeWeaponKey(crate.weapon) : null;

    let sprite = null;
    if (equipKey === 'el_toro') {
      sprite = this.getStatic('crates/el_toro.png');
    } else if (equipKey === 'shield') {
      sprite = this._getShieldCrateSprite();
    } else if (weaponKey && weaponKey !== 'bullet') {
      sprite = this.getStatic(`crates/${weaponKey}.png`);
    }
    if (!sprite) {
      sprite =
        this.getStatic('crates/unlabeled_triangles.png') ||
        this.getStatic('crates/crate.png');
    }

    if (sprite) {
      this.drawSprite(ctx, sprite, ox, oy, crate.x, crate.y, angle, crateScale, viewScale, 1.0);
      return;
    }

    // Vector wooden crate fallback
    ctx.save();
    ctx.translate(ox + crate.x * viewScale, oy + crate.y * viewScale);
    ctx.rotate((angle * Math.PI) / 180);
    const s = crateScale * viewScale;
    ctx.scale(s, s);
    ctx.fillStyle = '#C9974E';
    ctx.strokeStyle = '#111111';
    ctx.lineWidth = 1.2;
    ctx.fillRect(-10, -10, 20, 20);
    ctx.strokeRect(-10, -10, 20, 20);
    ctx.strokeStyle = '#825627';
    ctx.lineWidth = 1.0;
    ctx.beginPath();
    ctx.moveTo(-9, -4);
    ctx.lineTo(9, -4);
    ctx.moveTo(-9, 3);
    ctx.lineTo(9, 3);
    ctx.stroke();
    ctx.restore();
  }

  _getShieldCrateSprite() {
    if (this.shieldCrateCanvas) return this.shieldCrateCanvas;
    const base = this.getStatic('crates/crate.png');
    if (!base) return null;
    const w = base.image.width;
    const h = base.image.height;
    const canvas = document.createElement('canvas');
    canvas.width = w;
    canvas.height = h;
    const cctx = canvas.getContext('2d');
    cctx.drawImage(base.image, 0, 0);
    // Clear interior face gently and draw a crisp 4399-styled shield emblem
    cctx.fillStyle = '#E6E6E6';
    cctx.fillRect(w * 0.16, h * 0.16, w * 0.68, h * 0.68);
    cctx.strokeStyle = '#262626';
    cctx.lineWidth = Math.max(2, w * 0.04);
    cctx.beginPath();
    cctx.arc(w / 2, h / 2, w * 0.25, 0, Math.PI * 2);
    cctx.fillStyle = 'rgba(26, 130, 255, 0.30)';
    cctx.fill();
    cctx.strokeStyle = '#1A53FF';
    cctx.stroke();
    cctx.beginPath();
    cctx.arc(w / 2, h / 2, w * 0.14, 0, Math.PI * 2);
    cctx.strokeStyle = '#FFFFFF';
    cctx.lineWidth = Math.max(1.5, w * 0.03);
    cctx.stroke();

    this.shieldCrateCanvas = { image: canvas, offset: base.offset };
    return this.shieldCrateCanvas;
  }

  drawBullet(ctx, ox, oy, x, y, unit, viewScale) {
    const sprite = this.getStatic('projectiles/bullet.png');
    if (sprite) {
      this.drawSprite(ctx, sprite, ox, oy, x, y, 0, unit, viewScale, 1.0);
      return;
    }
    ctx.save();
    ctx.beginPath();
    ctx.arc(ox + x * viewScale, oy + y * viewScale, 2.75 * unit * viewScale, 0, Math.PI * 2);
    ctx.fillStyle = '#111111';
    ctx.fill();
    ctx.restore();
  }

  drawProjectile(ctx, ox, oy, proj, x, y, angleDeg, unit, aiMask, viewScale, isTeam2v2 = false) {
    const kind = normalizeProjectileKey(proj.kind);
    const owner = Number(proj.owner) || 0;
    const opacity = proj.opacity !== undefined ? Number(proj.opacity) : 1.0;

    let sprite = null;
    let scale = unit;
    if (kind === 'frag') {
      sprite = this.getStatic('projectiles/frag.png');
    } else if (kind === 'fragment') {
      sprite = this.getStatic('projectiles/fragment.png');
      scale = 1.7 * unit; // 4399 frag_bomb.as:38-39 / mine.as:31-32
    } else if (kind === 'gatling') {
      sprite = this.getStatic('projectiles/gatling.png');
    } else if (kind === 'homing') {
      sprite = this.getTinted('projectiles/homing', owner, aiMask, false, isTeam2v2);
    } else if (kind === 'remote') {
      sprite = this.getTinted('projectiles/remote', owner, aiMask, false, isTeam2v2);
    }

    if (sprite) {
      this.drawSprite(ctx, sprite, ox, oy, x, y, angleDeg, scale, viewScale, opacity);
      if (kind === 'gatling') {
        // Desktop render.rs L970-972: vivid team-colored core dot on Gatling rounds
        const laika = isLaikaSlot(owner, aiMask, isTeam2v2);
        const coreColor = laika ? '#4E5766' : getTeamColors(owner, aiMask, isTeam2v2).vecTurret;
        ctx.save();
        ctx.globalAlpha = 235 / 255;
        ctx.fillStyle = coreColor;
        ctx.beginPath();
        ctx.arc(ox + x * viewScale, oy + y * viewScale, 1.05 * unit * viewScale, 0, Math.PI * 2);
        ctx.fill();
        ctx.restore();
      }
      return;
    }

    // Crisp vector fallback
    const c = getTeamColors(owner, aiMask, isTeam2v2);
    ctx.save();
    if (opacity < 0.999) ctx.globalAlpha *= opacity;
    ctx.translate(ox + x * viewScale, oy + y * viewScale);
    ctx.rotate((angleDeg * Math.PI) / 180);
    const s = unit * viewScale;
    ctx.scale(s, s);
    if (kind === 'frag') {
      ctx.beginPath();
      ctx.arc(0, 0, 3.6, 0, Math.PI * 2);
      ctx.fillStyle = '#111111';
      ctx.fill();
      ctx.beginPath();
      ctx.arc(0, 0, 2.6, 0, Math.PI * 2);
      ctx.fillStyle = c.vecTurret;
      ctx.fill();
    } else if (kind === 'fragment') {
      ctx.beginPath();
      ctx.moveTo(-0.7, -3.3);
      ctx.lineTo(1.6, -0.85);
      ctx.lineTo(0.5, 2.65);
      ctx.lineTo(-1.45, 0.95);
      ctx.closePath();
      ctx.fillStyle = '#222026';
      ctx.fill();
    } else if (kind === 'gatling') {
      ctx.fillStyle = '#111111';
      ctx.fillRect(-1.2, -2.0, 2.4, 3.7);
    } else {
      ctx.beginPath();
      ctx.moveTo(0, -5.25);
      ctx.lineTo(2.4, -1.8);
      ctx.lineTo(3.85, 4.2);
      ctx.lineTo(0, 3.0);
      ctx.lineTo(-3.85, 4.2);
      ctx.lineTo(-2.4, -1.8);
      ctx.closePath();
      ctx.fillStyle = c.vecTurret;
      ctx.fill();
      ctx.strokeStyle = '#111111';
      ctx.lineWidth = 1.0;
      ctx.stroke();
    }
    ctx.restore();
  }

  drawMine(ctx, ox, oy, mine, unit, aiMask, viewScale, isTeam2v2 = false) {
    const opacity = mine.opacity !== undefined ? Number(mine.opacity) : 1.0;
    if (opacity <= 0.001) return;
    const owner = Number(mine.owner) || 0;
    const angle = Number(mine.angle ?? mine.angle_deg ?? 0);
    const armed = Boolean(mine.armed);
    const lit = Boolean(mine.blink_lit);

    let prefix = 'projectiles/mine_idle';
    if (armed) {
      prefix = lit ? 'projectiles/mine_armed' : 'projectiles/mine_armed_off';
    }
    let sprite = this.getTinted(prefix, owner, aiMask, false, isTeam2v2);
    if (!sprite && armed) {
      sprite = this.getTinted('projectiles/mine_armed', owner, aiMask, false, isTeam2v2);
    }
    if (sprite) {
      // Desktop render.rs L638: mine PNGs are scaled at unit * 0.25!
      this.drawSprite(ctx, sprite, ox, oy, mine.x, mine.y, angle, unit * 0.25, viewScale, opacity);
      return;
    }

    // Vector fallback
    const c = getTeamColors(owner, aiMask, isTeam2v2);
    ctx.save();
    ctx.globalAlpha *= opacity;
    ctx.translate(ox + mine.x * viewScale, oy + mine.y * viewScale);
    ctx.rotate((angle * Math.PI) / 180);
    const s = unit * viewScale;
    ctx.scale(s, s);
    ctx.beginPath();
    ctx.moveTo(-4.5, -3.5);
    ctx.lineTo(4.5, -3.5);
    ctx.lineTo(6.0, -1.0);
    ctx.lineTo(5.0, 3.5);
    ctx.lineTo(2.0, 4.5);
    ctx.lineTo(-2.0, 4.5);
    ctx.lineTo(-5.0, 3.5);
    ctx.lineTo(-6.0, -1.0);
    ctx.closePath();
    ctx.fillStyle = lit ? c.energy : '#343339';
    ctx.fill();
    ctx.strokeStyle = '#111111';
    ctx.lineWidth = 1.0;
    ctx.stroke();
    ctx.beginPath();
    ctx.arc(0, 0, 1.6, 0, Math.PI * 2);
    ctx.fillStyle = lit ? c.energy : '#898991';
    ctx.fill();
    ctx.restore();
  }
}
