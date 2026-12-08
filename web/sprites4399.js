// Pure 4399 v4.0 Original Sprite Pack Loader, Mipmap Pyramid, Offscreen Team-Tint Cache,
// Skin Mod Pack Loader & 100% Desktop-Parity Vector Fallback Renderer.
// Default built-in pack loads from /assets/skins (mapped to local_assets/skins/4399_original/).

const PIXELS_PER_UNIT = 4.0;
const MIP_MIN_EDGE = 24;
const MIP_SUPERSAMPLE_THRESHOLD = 1.5;

// Authentic 4399 + extended 16P FFA team color definitions matching Desktop
// crates/tank_debug_app/src/assets.rs COLORS & render/tank.rs TankColors.
export const TEAM_PALETTE = [
  { name: '红方', hull: '#FF0000', turret: '#FF0000', body: '#AB1616', vecTurret: '#E61919', light: '#FF5353', shade: '#B01515', energy: '#EF4141', badge: '#E61919' },
  { name: '绿方', hull: '#00FF00', turret: '#00FF00', body: '#137A13', vecTurret: '#19D919', light: '#76EB58', shade: '#149714', energy: '#31BA5B', badge: '#19B819' },
  { name: '蓝方', hull: '#0000FF', turret: '#0000FF', body: '#173CB6', vecTurret: '#1A53FF', light: '#729BFF', shade: '#183CC5', energy: '#4E80EC', badge: '#1A53FF' },
  { name: '橙方', hull: '#E67E22', turret: '#E67E22', body: '#B35912', vecTurret: '#E67E22', light: '#FFA95C', shade: '#9E4B0D', energy: '#F39C3D', badge: '#E67E22' },
  { name: '紫方', hull: '#9B30FF', turret: '#9B30FF', body: '#6D1AB8', vecTurret: '#9B30FF', light: '#C688FF', shade: '#5E14A3', energy: '#B05CFF', badge: '#9B30FF' },
  { name: '青方', hull: '#00B8CC', turret: '#00B8CC', body: '#008291', vecTurret: '#00B8CC', light: '#5EE6F5', shade: '#006E7A', energy: '#26D0E3', badge: '#009FB0' },
  { name: '洋红', hull: '#E62E8A', turret: '#E62E8A', body: '#A81D62', vecTurret: '#E62E8A', light: '#FF78BC', shade: '#941655', energy: '#F052A1', badge: '#D9267F' },
  { name: '金方', hull: '#C89B00', turret: '#C89B00', body: '#947200', vecTurret: '#C89B00', light: '#F5CF4C', shade: '#806200', energy: '#E0B319', badge: '#C89B00' },
  // Extended 8..15: high-contrast 9-16P FFA palette (matching Desktop assets.rs 10..17 & render/tank.rs 8..15)
  { name: '碧绿', hull: '#14B896', turret: '#14B896', body: '#0E745E', vecTurret: '#14B896', light: '#6EE7CE', shade: '#0A5C4A', energy: '#2DD4B0', badge: '#14B896' },
  { name: '珊瑚', hull: '#FF5E52', turret: '#FF5E52', body: '#B83D32', vecTurret: '#FF5E52', light: '#FFA099', shade: '#992D24', energy: '#FF786E', badge: '#FF5E52' },
  { name: '靛蓝', hull: '#4F46E5', turret: '#4F46E5', body: '#3730A3', vecTurret: '#4F46E5', light: '#9591FA', shade: '#2B2585', energy: '#6D66F2', badge: '#4F46E5' },
  { name: '青柠', hull: '#84CC16', turret: '#84CC16', body: '#5A8C0A', vecTurret: '#84CC16', light: '#BEF264', shade: '#4A7308', energy: '#9FE034', badge: '#84CC16' },
  { name: '天蓝', hull: '#0EA5E9', turret: '#0EA5E9', body: '#026AA7', vecTurret: '#0EA5E9', light: '#7DD3FC', shade: '#035388', energy: '#38BDF8', badge: '#0EA5E9' },
  { name: '玫红', hull: '#E11D48', turret: '#E11D48', body: '#9F1239', vecTurret: '#E11D48', light: '#FDA4AF', shade: '#881337', energy: '#F43F5E', badge: '#E11D48' },
  { name: '琥珀', hull: '#D97706', turret: '#D97706', body: '#92400E', vecTurret: '#D97706', light: '#FCD34D', shade: '#78350F', energy: '#F59E0B', badge: '#D97706' },
  { name: '兰紫', hull: '#C026D3', turret: '#C026D3', body: '#7E22CE', vecTurret: '#C026D3', light: '#F0ABFC', shade: '#6B21A8', energy: '#D946EF', badge: '#C026D3' },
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

// Matches desktop crates/tank_debug_app/src/assets.rs COLORS[0, 9, 2, 6] & render/tank.rs player_for_mode()
export const TEAM_2V2_PALETTE = [
  { name: '红队1', hull: '#FF0000', turret: '#FF0000', body: '#AB1616', vecTurret: '#E61919', light: '#FF5353', shade: '#B01515', energy: '#EF4141', badge: '#E61919' },
  { name: '红队2', hull: '#FF5A2E', turret: '#FF5A2E', body: '#C43B14', vecTurret: '#FF5A2E', light: '#FF9366', shade: '#A82E0C', energy: '#FF6B35', badge: '#FF5A2E' },
  { name: '蓝队1', hull: '#0000FF', turret: '#0000FF', body: '#173CB6', vecTurret: '#1A53FF', light: '#729BFF', shade: '#183CC5', energy: '#4E80EC', badge: '#1A53FF' },
  { name: '蓝队2', hull: '#00B8CC', turret: '#00B8CC', body: '#007594', vecTurret: '#00A6CC', light: '#5EE6F5', shade: '#005E78', energy: '#1BC5E0', badge: '#0099CC' },
];

// Matches desktop crates/tank_debug_app/src/assets.rs Team::for_team() & render/tank.rs TankColors::for_team()
export const CUSTOM_TEAM_PALETTE = [
  { name: '红队', hull: '#FF0000', turret: '#FF0000', body: '#AB1616', vecTurret: '#E61919', light: '#FF5353', shade: '#B01515', energy: '#EF4141', badge: '#E61919' },
  { name: '蓝队', hull: '#0000FF', turret: '#0000FF', body: '#173CB6', vecTurret: '#1A53FF', light: '#729BFF', shade: '#183CC5', energy: '#4E80EC', badge: '#1A53FF' },
  { name: '绿队', hull: '#00FF00', turret: '#00FF00', body: '#137A13', vecTurret: '#19B819', light: '#76EB58', shade: '#149714', energy: '#31BA5B', badge: '#19B819' },
  { name: '金队', hull: '#E68A00', turret: '#E68A00', body: '#B36800', vecTurret: '#E68A00', light: '#FFC04D', shade: '#945200', energy: '#F59E0B', badge: '#E68A00' },
  { name: '紫队', hull: '#9B30FF', turret: '#9B30FF', body: '#6D1AB8', vecTurret: '#9B30FF', light: '#C688FF', shade: '#5E14A3', energy: '#B05CFF', badge: '#9B30FF' },
  { name: '青队', hull: '#00B8CC', turret: '#00B8CC', body: '#008291', vecTurret: '#00B8CC', light: '#5EE6F5', shade: '#006E7A', energy: '#26D0E3', badge: '#009FB0' },
  { name: '粉队', hull: '#E62E8A', turret: '#E62E8A', body: '#A81D62', vecTurret: '#E62E8A', light: '#FF78BC', shade: '#941655', energy: '#F052A1', badge: '#D9267F' },
  { name: '碧队', hull: '#14B896', turret: '#14B896', body: '#0E745E', vecTurret: '#14B896', light: '#6EE7CE', shade: '#0A5C4A', energy: '#2DD4B0', badge: '#14B896' },
];

// Exact 19-entry Desktop assets.rs COLORS table (chassis, turret) for reference/tooling parity.
export const DESKTOP_COLORS = [
  ['#FF0000', '#FF0000'], // 0: Red (P1 / Team 0)
  ['#00FF00', '#00FF00'], // 1: Green (P2 / Team 2)
  ['#0000FF', '#0000FF'], // 2: Blue (P3 / Team 1)
  ['#262626', '#666666'], // 3: Laika
  ['#E67E22', '#E67E22'], // 4: Orange (FFA slot 3)
  ['#9B30FF', '#9B30FF'], // 5: Purple (FFA slot 4)
  ['#00B8CC', '#00B8CC'], // 6: Cyan (FFA slot 5 / 2v2 Blue #2)
  ['#E62E8A', '#E62E8A'], // 7: Magenta (FFA slot 6)
  ['#C89B00', '#C89B00'], // 8: Gold (FFA slot 7)
  ['#FF5A2E', '#FF5A2E'], // 9: Coral-Red (2v2 Red #2)
  ['#14B896', '#14B896'], // 10: Teal (FFA slot 8)
  ['#FF5E52', '#FF5E52'], // 11: Coral (FFA slot 9)
  ['#4F46E5', '#4F46E5'], // 12: Indigo (FFA slot 10)
  ['#84CC16', '#84CC16'], // 13: Lime (FFA slot 11)
  ['#0EA5E9', '#0EA5E9'], // 14: Sky (FFA slot 12)
  ['#E11D48', '#E11D48'], // 15: Rose (FFA slot 13)
  ['#D97706', '#D97706'], // 16: Amber (FFA slot 14)
  ['#C026D3', '#C026D3'], // 17: Orchid (FFA slot 15)
  ['#E68A00', '#E68A00'], // 18: Team Gold/Orange (Team 3)
];

/**
 * Only paint Laika dark gray when slotName starts with "laika" (case-insensitive),
 * or when slotName is omitted and classic 1P-vs-Laika slot 1 AI bit is set outside team mode.
 * Prevents Master4399 / Sniper / Rusher / Trapper bots in slot 1 from leaking Laika gray!
 */
export function isLaikaSlot(slot, aiMask = 0, isTeam2v2 = false, slotName = undefined) {
  if (isTeam2v2) return false;
  if (slotName !== undefined && slotName !== null) {
    const trimmed = String(slotName).trim().toLowerCase();
    if (trimmed.length > 0) {
      return trimmed.startsWith('laika');
    }
  }
  return slot === 1 && ((aiMask & (1 << 1)) !== 0);
}

export function getTeamColors(slot, aiMask = 0, isTeam2v2 = false, teamId = null, slotName = undefined) {
  const sIdx = Math.max(0, Number(slot) || 0);
  const hasTeam = teamId !== null && teamId !== undefined && teamId !== '' && Number.isFinite(Number(teamId));
  if (isTeam2v2) {
    const expected2v2Team = sIdx < 2 ? 0 : 1;
    if (!hasTeam || (sIdx < 4 && Number(teamId) === expected2v2Team)) {
      return TEAM_2V2_PALETTE[sIdx % TEAM_2V2_PALETTE.length];
    }
  }
  if (hasTeam) {
    const tIdx = Math.max(0, Math.floor(Number(teamId))) % CUSTOM_TEAM_PALETTE.length;
    return CUSTOM_TEAM_PALETTE[tIdx];
  }
  if (isLaikaSlot(sIdx, aiMask, false, slotName)) {
    return LAIKA_COLORS;
  }
  return TEAM_PALETTE[sIdx % TEAM_PALETTE.length];
}

export function getTeamCacheKey(slot, aiMask = 0, isTeam2v2 = false, teamId = null, slotName = undefined) {
  const sIdx = Math.max(0, Number(slot) || 0);
  const hasTeam = teamId !== null && teamId !== undefined && teamId !== '' && Number.isFinite(Number(teamId));
  if (isTeam2v2) {
    const expected2v2Team = sIdx < 2 ? 0 : 1;
    if (!hasTeam || (sIdx < 4 && Number(teamId) === expected2v2Team)) {
      return `t2v2_${sIdx % TEAM_2V2_PALETTE.length}`;
    }
  }
  if (hasTeam) {
    const tIdx = Math.max(0, Math.floor(Number(teamId))) % CUSTOM_TEAM_PALETTE.length;
    return `team_${tIdx}`;
  }
  if (isLaikaSlot(sIdx, aiMask, false, slotName)) return 'laika';
  return `p${sIdx % TEAM_PALETTE.length}`;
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
  'tank/turrets/death_ray_fire_01_base.png',
  'tank/turrets/death_ray_fire_01_overlay.png',
  'tank/turrets/death_ray_fire_02_base.png',
  'tank/turrets/death_ray_fire_02_overlay.png',
  'tank/turrets/death_ray_fire_03_base.png',
  'tank/turrets/death_ray_fire_03_overlay.png',
  'tank/turrets/death_ray_fire_04_base.png',
  'tank/turrets/death_ray_fire_04_overlay.png',
  'tank/turrets/death_ray_fire_05_base.png',
  'tank/turrets/death_ray_fire_05_overlay.png',
  'tank/turrets/death_ray_fire_06_base.png',
  'tank/turrets/death_ray_fire_06_overlay.png',
  'tank/turrets/death_ray_fire_07_base.png',
  'tank/turrets/death_ray_fire_07_overlay.png',
  'tank/turrets/death_ray_fire_08_base.png',
  'tank/turrets/death_ray_fire_08_overlay.png',
  'tank/turrets/death_ray_fire_09_base.png',
  'tank/turrets/death_ray_fire_09_overlay.png',
  'tank/turrets/death_ray_fire_10_base.png',
  'tank/turrets/death_ray_fire_10_overlay.png',
  'tank/turrets/death_ray_fire_11_base.png',
  'tank/turrets/death_ray_fire_11_overlay.png',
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

function computeSpriteMeta(meta, packPpu) {
  const rawDensity = Number(meta?.pixels_per_unit);
  const density = Number.isFinite(rawDensity) && rawDensity > 0 ? rawDensity : (packPpu || PIXELS_PER_UNIT);
  let offset;
  if (Array.isArray(meta?.anchor) && meta.anchor.length >= 2) {
    offset = [-Number(meta.anchor[0]) / density, -Number(meta.anchor[1]) / density];
  } else if (Array.isArray(meta?.offset) && meta.offset.length >= 2) {
    offset = [Number(meta.offset[0]), Number(meta.offset[1])];
  } else {
    offset = [0, 0];
  }
  return {
    density,
    offset: [
      Number.isFinite(offset[0]) ? offset[0] : 0,
      Number.isFinite(offset[1]) ? offset[1] : 0,
    ],
    size: Array.isArray(meta?.size) ? meta.size : null,
  };
}

/**
 * Lazily builds a premultiplied-safe stepped halving mipmap pyramid (1x -> 0.5x -> 0.25x -> 0.125x down to >= 24px).
 * Eliminates 10x minification shimmer/blur on rotated sprites (matching Desktop's 2x supersample box filter crispness).
 */
function ensureMipPyramid(sprite) {
  if (sprite._mips) return sprite._mips;
  const src = sprite.image;
  const w0 = src.naturalWidth || src.width || 0;
  const h0 = src.naturalHeight || src.height || 0;
  if (w0 <= 0 || h0 <= 0) {
    sprite._mips = [];
    return sprite._mips;
  }

  const levels = [{ image: src, w: w0, h: h0 }];
  if (typeof document !== 'undefined') {
    let prev = src;
    let cw = w0;
    let ch = h0;
    // Generate up to 4 halving levels (0.5x, 0.25x, 0.125x, 0.0625x) while keeping max edge >= 24px.
    for (let lvl = 0; lvl < 4; lvl++) {
      const nw = Math.max(1, Math.round(cw * 0.5));
      const nh = Math.max(1, Math.round(ch * 0.5));
      if (Math.max(nw, nh) < MIP_MIN_EDGE || (nw === cw && nh === ch)) {
        break;
      }
      const mipCanvas = document.createElement('canvas');
      mipCanvas.width = nw;
      mipCanvas.height = nh;
      const mctx = mipCanvas.getContext('2d');
      if (!mctx) break;
      mctx.imageSmoothingEnabled = true;
      if ('imageSmoothingQuality' in mctx) mctx.imageSmoothingQuality = 'high';
      mctx.drawImage(prev, 0, 0, nw, nh);
      levels.push({ image: mipCanvas, w: nw, h: nh });
      prev = mipCanvas;
      cw = nw;
      ch = nh;
    }
  }
  sprite._mips = levels;
  return levels;
}

function getContextPhysicalScale(ctx) {
  if (ctx && typeof ctx.getTransform === 'function') {
    const m = ctx.getTransform();
    const s = Math.hypot(m.a, m.b);
    if (Number.isFinite(s) && s > 0) return s;
  }
  return (typeof window !== 'undefined' && Number(window.devicePixelRatio)) || 1;
}

export class Sprites4399 {
  constructor(baseUrl = '/assets/skins') {
    this.defaultBaseUrl = String(baseUrl || '/assets/skins').replace(/\/+$/, '');
    this.baseUrl = this.defaultBaseUrl;
    this.activePackId = '4399_original';
    this.defaultManifest = null;
    this.defaultPpu = PIXELS_PER_UNIT;
    this.manifest = null;
    this.ppu = PIXELS_PER_UNIT;
    this.rawImages = new Map(); // path -> { img, offset, ppu, size, loaded, failed, sprite }
    this._imageCache = new Map(); // fullUrl -> Promise<HTMLImageElement | null>
    this.tintedCache = new Map(); // key -> { image, offset, ppu, _mips }
    this.shieldCrateCanvas = null;
    this.ready = false;
    this.loadedCount = 0;
    this.totalCount = 0;
    this.enabled = true;
    this._loadGen = 0;
  }

  async init() {
    const ok = await this._ensureDefaultManifest();
    if (!ok) return false;
    return this._applyMergedManifest(this.defaultBaseUrl, '4399_original', null);
  }

  async _ensureDefaultManifest() {
    if (this.defaultManifest) return true;
    try {
      const resp = await fetch(`${this.defaultBaseUrl}/manifest.json`, { cache: 'no-cache' });
      if (!resp.ok) {
        console.warn('[Sprites4399] manifest.json HTTP', resp.status);
        return false;
      }
      this.defaultManifest = await resp.json();
      const rawPpu = Number(this.defaultManifest?.pixels_per_unit);
      this.defaultPpu = Number.isFinite(rawPpu) && rawPpu > 0 ? rawPpu : PIXELS_PER_UNIT;
      return true;
    } catch (err) {
      console.warn('[Sprites4399] Failed to load manifest, using vector fallback:', err);
      return false;
    }
  }

  /**
   * Load a community skin pack from `baseUrl` (e.g. `/mods/skins/neon_cyber` or `/assets/skins/4399_original`),
   * merging any sprites present in `<baseUrl>/manifest.json` on top of the built-in `4399_original` manifest
   * so partial skin packs seamlessly fall back to default sprites for missing keys.
   */
  async loadSkinPack(baseUrl, packId = null) {
    const cleanBase = String(baseUrl || '').replace(/\/+$/, '');
    const defaultLoaded = await this._ensureDefaultManifest();

    if (!cleanBase || cleanBase === this.defaultBaseUrl) {
      if (!defaultLoaded) return false;
      return this._applyMergedManifest(this.defaultBaseUrl, packId || '4399_original', null);
    }

    try {
      const resp = await fetch(`${cleanBase}/manifest.json`, { cache: 'no-cache' });
      if (!resp.ok) {
        console.warn('[Sprites4399] Skin pack manifest HTTP', resp.status, cleanBase);
        if (defaultLoaded && this.rawImages.size === 0) {
          await this._applyMergedManifest(this.defaultBaseUrl, '4399_original', null);
        }
        return false;
      }
      const customManifest = await resp.json();
      if (!customManifest || typeof customManifest !== 'object' || !customManifest.sprites) {
        console.warn('[Sprites4399] Invalid skin pack manifest:', cleanBase);
        return false;
      }
      const derivedId = packId || cleanBase.split('/').filter(Boolean).pop() || 'custom';
      return this._applyMergedManifest(cleanBase, derivedId, customManifest);
    } catch (err) {
      console.warn('[Sprites4399] Failed to load skin pack:', cleanBase, err);
      if (defaultLoaded && this.rawImages.size === 0) {
        await this._applyMergedManifest(this.defaultBaseUrl, '4399_original', null);
      }
      return false;
    }
  }

  /**
   * Convenience wrapper: switches active skin pack by ID and optional baseUrl.
   * Passing null / '4399_original' / 'default' restores the built-in 4399 pack.
   */
  async setSkinPack(packId, baseUrl = null) {
    const cleanId = packId ? String(packId).trim() : '';
    if (!cleanId || cleanId === '4399_original' || cleanId === 'default') {
      return this.loadSkinPack(this.defaultBaseUrl, '4399_original');
    }
    const resolvedBase = baseUrl ? String(baseUrl) : `/mods/skins/${encodeURIComponent(cleanId)}`;
    return this.loadSkinPack(resolvedBase, cleanId);
  }

  _clearCaches() {
    this.rawImages.clear();
    this._imageCache.clear();
    this.tintedCache.clear();
    this.shieldCrateCanvas = null;
    this.loadedCount = 0;
    this.totalCount = 0;
  }

  async _applyMergedManifest(targetBaseUrl, packId, customManifest) {
    const gen = ++this._loadGen;
    this._clearCaches();

    const defaultSprites = this.defaultManifest?.sprites || {};
    const customSprites = customManifest?.sprites || {};
    const customPpuRaw = Number(customManifest?.pixels_per_unit);
    const customPpu = Number.isFinite(customPpuRaw) && customPpuRaw > 0 ? customPpuRaw : this.defaultPpu;

    // Build merged sprite table: default 4399_original entries overridden by custom pack entries.
    const mergedMap = new Map();
    for (const [path, meta] of Object.entries(defaultSprites)) {
      mergedMap.set(path, {
        baseUrl: this.defaultBaseUrl,
        packPpu: this.defaultPpu,
        meta,
        fallback: null,
      });
    }
    for (const [path, meta] of Object.entries(customSprites)) {
      const prev = mergedMap.get(path) || null;
      mergedMap.set(path, {
        baseUrl: targetBaseUrl,
        packPpu: customPpu,
        meta,
        fallback: prev,
      });
    }

    const mergedSpritesJson = {};
    for (const [path, spec] of mergedMap.entries()) {
      mergedSpritesJson[path] = spec.meta;
    }

    this.baseUrl = targetBaseUrl;
    this.activePackId = packId;
    this.ppu = customManifest ? customPpu : this.defaultPpu;
    this.manifest = {
      ...(this.defaultManifest || {}),
      ...(customManifest || {}),
      pixels_per_unit: this.ppu,
      sprites: mergedSpritesJson,
    };

    const allPaths = Array.from(mergedMap.keys());
    this.totalCount = allPaths.length;

    // Preload core gameplay sprites (including death_ray_fire_01..11, optional _underlay.png,
    // and any custom pack overrides) before marking ready.
    const coreSet = new Set(CORE_PRELOAD_LIST);
    const primary = [];
    const secondary = [];
    for (const p of allPaths) {
      const isCore =
        coreSet.has(p) ||
        (p.endsWith('_underlay.png') && coreSet.has(p.replace(/_underlay\.png$/, '_base.png'))) ||
        Object.prototype.hasOwnProperty.call(customSprites, p);
      if (isCore) primary.push(p);
      else secondary.push(p);
    }

    await Promise.all(primary.map((p) => this._loadOne(p, mergedMap.get(p), gen)));
    if (gen !== this._loadGen) return false;
    this.ready = true;

    // Load remaining supplementary frames asynchronously.
    Promise.all(secondary.map((p) => this._loadOne(p, mergedMap.get(p), gen))).catch(() => {});
    return true;
  }

  _loadImage(fullUrl) {
    let promise = this._imageCache.get(fullUrl);
    if (!promise) {
      promise = new Promise((resolve) => {
        const img = new Image();
        img.decoding = 'async';
        img.onload = () => resolve(img);
        img.onerror = () => resolve(null);
        img.src = fullUrl;
      });
      this._imageCache.set(fullUrl, promise);
    }
    return promise;
  }

  _loadOne(path, spec, gen) {
    if (!spec || this.rawImages.has(path)) return Promise.resolve();
    const { baseUrl, packPpu, meta, fallback } = spec;
    const srcPath = typeof meta?.file === 'string' && meta.file ? meta.file : path;
    const computed = computeSpriteMeta(meta, packPpu);
    const entry = {
      img: null,
      offset: computed.offset,
      ppu: computed.density,
      size: computed.size,
      loaded: false,
      failed: false,
      sprite: null,
    };
    this.rawImages.set(path, entry);

    return this._loadImage(`${baseUrl}/${srcPath}`).then((img) => {
      if (gen !== this._loadGen) return;
      if (img) {
        entry.img = img;
        entry.loaded = true;
        entry.sprite = { image: img, offset: entry.offset, ppu: entry.ppu, _mips: null };
        this.loadedCount += 1;
        return;
      }
      // If a custom skin pack sprite failed to load, automatically fall back to default 4399_original.
      if (fallback) {
        const fbSrc = typeof fallback.meta?.file === 'string' && fallback.meta.file ? fallback.meta.file : path;
        const fbComputed = computeSpriteMeta(fallback.meta, fallback.packPpu);
        return this._loadImage(`${fallback.baseUrl}/${fbSrc}`).then((fbImg) => {
          if (gen !== this._loadGen) return;
          if (fbImg) {
            entry.img = fbImg;
            entry.offset = fbComputed.offset;
            entry.ppu = fbComputed.density;
            entry.size = fbComputed.size;
            entry.loaded = true;
            entry.sprite = { image: fbImg, offset: entry.offset, ppu: entry.ppu, _mips: null };
            this.loadedCount += 1;
          } else {
            entry.failed = true;
          }
        });
      }
      entry.failed = true;
    });
  }

  getStatic(path) {
    if (!this.enabled) return null;
    const entry = this.rawImages.get(path);
    if (!entry || !entry.loaded || !entry.img) return null;
    if (!entry.sprite) {
      entry.sprite = { image: entry.img, offset: entry.offset, ppu: entry.ppu, _mips: null };
    }
    return entry.sprite;
  }

  /**
   * Returns a cached offscreen Canvas with optional _underlay.png + team-tinted _base.png + _overlay.png.
   * Supports per-layer pixels_per_unit (matching Desktop assets.rs Pack::tinted).
   * Zero per-frame pixel manipulation at 120Hz.
   */
  getTinted(prefix, slot, aiMask = 0, isChassis = false, isTeam2v2 = false, teamId = null, slotName = undefined) {
    if (!this.enabled) return null;
    const baseEntry = this.rawImages.get(`${prefix}_base.png`);
    const overEntry = this.rawImages.get(`${prefix}_overlay.png`);
    if (!baseEntry?.loaded || !overEntry?.loaded || !baseEntry.img || !overEntry.img) {
      return null;
    }
    const underEntry = this.rawImages.get(`${prefix}_underlay.png`);
    const hasUnderlay = Boolean(underEntry && underEntry.loaded && underEntry.img);
    if (underEntry && !underEntry.loaded && !underEntry.failed) {
      // Wait for declared underlay before baking the cached sprite.
      return null;
    }

    const teamKey = getTeamCacheKey(slot, aiMask, isTeam2v2, teamId, slotName);
    const cacheKey = `${prefix}|${isChassis ? 'H' : 'T'}|${teamKey}`;
    const cached = this.tintedCache.get(cacheKey);
    if (cached) return cached;

    const colors = getTeamColors(slot, aiMask, isTeam2v2, teamId, slotName);
    const tintHex = isChassis ? colors.hull : colors.turret;

    const basePpu = baseEntry.ppu || this.ppu || PIXELS_PER_UNIT;
    const overPpu = overEntry.ppu || this.ppu || PIXELS_PER_UNIT;
    const underPpu = hasUnderlay ? (underEntry.ppu || this.ppu || PIXELS_PER_UNIT) : 0;
    const outPpu = Math.max(PIXELS_PER_UNIT, basePpu, overPpu, underPpu);

    const bScale = outPpu / basePpu;
    const oScale = outPpu / overPpu;
    const uScale = hasUnderlay ? outPpu / underPpu : 1;

    const bx = baseEntry.offset[0] * outPpu;
    const by = baseEntry.offset[1] * outPpu;
    const bw = baseEntry.img.width * bScale;
    const bh = baseEntry.img.height * bScale;

    const ox = overEntry.offset[0] * outPpu;
    const oy = overEntry.offset[1] * outPpu;
    const ow = overEntry.img.width * oScale;
    const oh = overEntry.img.height * oScale;

    let minX = Math.min(bx, ox);
    let minY = Math.min(by, oy);
    let maxX = Math.max(bx + bw, ox + ow);
    let maxY = Math.max(by + bh, oy + oh);

    let ux = 0;
    let uy = 0;
    let uw = 0;
    let uh = 0;
    if (hasUnderlay) {
      ux = underEntry.offset[0] * outPpu;
      uy = underEntry.offset[1] * outPpu;
      uw = underEntry.img.width * uScale;
      uh = underEntry.img.height * uScale;
      minX = Math.min(minX, ux);
      minY = Math.min(minY, uy);
      maxX = Math.max(maxX, ux + uw);
      maxY = Math.max(maxY, uy + uh);
    }

    const w = Math.max(1, Math.ceil(maxX - minX));
    const h = Math.max(1, Math.ceil(maxY - minY));
    if (w * h > 16777216) return null;

    const canvas = document.createElement('canvas');
    canvas.width = w;
    canvas.height = h;
    const cctx = canvas.getContext('2d');
    cctx.imageSmoothingEnabled = true;
    if ('imageSmoothingQuality' in cctx) cctx.imageSmoothingQuality = 'high';

    // 1. Draw base silhouette and tint RGB with exact 4399 team color while preserving alpha.
    cctx.drawImage(baseEntry.img, bx - minX, by - minY, bw, bh);
    cctx.globalCompositeOperation = 'source-in';
    cctx.fillStyle = tintHex;
    cctx.fillRect(0, 0, w, h);

    // 2. Composite optional _underlay.png strictly BEHIND tinted base (destination-over).
    if (hasUnderlay) {
      cctx.globalCompositeOperation = 'destination-over';
      cctx.drawImage(underEntry.img, ux - minX, uy - minY, uw, uh);
    }

    // 3. Draw crisp shading/outline _overlay.png strictly ON TOP.
    cctx.globalCompositeOperation = 'source-over';
    cctx.drawImage(overEntry.img, ox - minX, oy - minY, ow, oh);

    const sprite = {
      image: canvas,
      offset: [minX / outPpu, minY / outPpu],
      ppu: outPpu,
      _mips: null,
    };
    this.tintedCache.set(cacheKey, sprite);
    return sprite;
  }

  getLaikaPortrait(pose = 'idle') {
    return this.getStatic(`laika/${pose}.png`) || this.getStatic('laika/idle.png');
  }

  /**
   * Exact 4399 sprite draw transform matching desktop assets.rs, enhanced with a stepped
   * mipmap pyramid that picks the smallest mip >= 1.5x physical drawn size for razor-sharp rotation.
   */
  drawSprite(ctx, sprite, ox, oy, x, y, angleDeg, entityScale, viewScale, alpha = 1.0) {
    if (!sprite || !sprite.image || alpha <= 0) return false;
    const spritePpu = sprite.ppu || this.ppu || PIXELS_PER_UNIT;
    const s = (entityScale * viewScale) / spritePpu;
    if (s <= 0) return false;

    const w0 = sprite.image.naturalWidth || sprite.image.width || 0;
    const h0 = sprite.image.naturalHeight || sprite.image.height || 0;
    if (w0 <= 0 || h0 <= 0) return false;

    // Pick smallest mip level >= 1.5x actual physical drawn dimensions.
    let drawImg = sprite.image;
    const ctxScale = getContextPhysicalScale(ctx);
    const physScale = s * ctxScale;
    if (physScale < 1.0 / MIP_SUPERSAMPLE_THRESHOLD) {
      const mips = ensureMipPyramid(sprite);
      if (mips.length > 1) {
        const targetW = w0 * physScale * MIP_SUPERSAMPLE_THRESHOLD;
        const targetH = h0 * physScale * MIP_SUPERSAMPLE_THRESHOLD;
        let chosen = mips[0];
        for (let i = 1; i < mips.length; i++) {
          if (mips[i].w >= targetW && mips[i].h >= targetH) {
            chosen = mips[i];
          } else {
            break;
          }
        }
        drawImg = chosen.image;
      }
    }

    ctx.save();
    ctx.imageSmoothingEnabled = true;
    if ('imageSmoothingQuality' in ctx) ctx.imageSmoothingQuality = 'high';
    if (alpha < 0.999) ctx.globalAlpha *= alpha;
    ctx.translate(ox + x * viewScale, oy + y * viewScale);
    if (angleDeg !== 0) ctx.rotate((angleDeg * Math.PI) / 180);
    ctx.scale(s, s);
    // Draw into exact full-resolution logical rect so odd-dimension mip levels never shift anchors.
    ctx.drawImage(drawImg, sprite.offset[0] * spritePpu, sprite.offset[1] * spritePpu, w0, h0);
    ctx.restore();
    return true;
  }

  drawTank(
    ctx,
    ox,
    oy,
    x,
    y,
    angleDeg,
    tankScale,
    weapon,
    turretVariant,
    hasElToro,
    slot,
    aiMask,
    viewScale,
    isTeam2v2 = false,
    teamId = null,
    slotName = undefined
  ) {
    const weaponKey = normalizeWeaponKey(weapon);
    const hull = this.getTinted('tank/hull', slot, aiMask, true, isTeam2v2, teamId, slotName);

    let turret = null;
    if (hasElToro) {
      turret = this.getTinted('tank/turrets/el_toro', slot, aiMask, false, isTeam2v2, teamId, slotName);
    } else {
      if (turretVariant) {
        const cleanVariant = String(turretVariant).replace(/\.png$/, '');
        turret =
          this.getTinted(`tank/turrets/${cleanVariant}`, slot, aiMask, false, isTeam2v2, teamId, slotName) ||
          this.getStatic(`tank/turrets/${cleanVariant}.png`);
      }
      if (!turret) {
        turret = this.getTinted(`tank/turrets/${weaponKey}`, slot, aiMask, false, isTeam2v2, teamId, slotName);
      }
      if (!turret) {
        turret = this.getTinted('tank/turrets/bullet', slot, aiMask, false, isTeam2v2, teamId, slotName);
      }
    }

    if (hull && turret) {
      this.drawSprite(ctx, hull, ox, oy, x, y, angleDeg, tankScale, viewScale, 1.0);
      this.drawSprite(ctx, turret, ox, oy, x, y, angleDeg, tankScale, viewScale, 1.0);
      return true;
    }

    // Crisp 4399 vector fallback (matches crates/tank_debug_app/src/render/tank.rs).
    this._drawVectorTank(
      ctx,
      ox,
      oy,
      x,
      y,
      angleDeg,
      tankScale,
      weaponKey,
      hasElToro,
      slot,
      aiMask,
      viewScale,
      isTeam2v2,
      teamId,
      slotName
    );
    return false;
  }

  _drawVectorTank(
    ctx,
    ox,
    oy,
    x,
    y,
    angleDeg,
    tankScale,
    weaponKey,
    hasElToro,
    slot,
    aiMask,
    viewScale,
    isTeam2v2 = false,
    teamId = null,
    slotName = undefined
  ) {
    const c = getTeamColors(slot, aiMask, isTeam2v2, teamId, slotName);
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
      ctx.lineJoin = 'round';
      ctx.stroke();
      if (weaponKey === 'remote') {
        outlinedRect(11, 10, 5, 24, c.shade);
        // Desktop tank.rs:390-391: RC Missile antenna tip bulb at (13.5, 34.0)
        ctx.beginPath();
        ctx.arc(13.5, 34.0, 4.5, 0, Math.PI * 2);
        ctx.fillStyle = '#111111';
        ctx.fill();
        ctx.beginPath();
        ctx.arc(13.5, 34.0, 2.5, 0, Math.PI * 2);
        ctx.fillStyle = c.light;
        ctx.fill();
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

    // Hatch + highlight rect (Desktop tank.rs:344-346)
    ctx.beginPath();
    ctx.arc(3, 4, 6, 0, Math.PI * 2);
    ctx.fillStyle = c.shade;
    ctx.fill();
    ctx.strokeStyle = '#111111';
    ctx.lineWidth = 1.5;
    ctx.stroke();
    ctx.fillStyle = c.light;
    ctx.fillRect(1.0, 1.0, 4.0, 2.0);

    ctx.restore();

    if (hasElToro) {
      // Desktop render.rs:885 draws vector horns at 1.0 * unit (tankScale = unit * 0.25 => unit = 4 * tankScale)
      this._drawVectorHorns(ctx, ox, oy, x, y, angleDeg, tankScale * 4.0, viewScale);
    }
  }

  _drawVectorHorns(ctx, ox, oy, x, y, angleDeg, unit, viewScale) {
    const s = unit * viewScale;
    for (const side of [-1, 1]) {
      ctx.save();
      ctx.translate(ox + x * viewScale, oy + y * viewScale);
      ctx.rotate((angleDeg * Math.PI) / 180);
      ctx.scale(side * s, s);
      ctx.beginPath();
      ctx.moveTo(10.1, -7.7);
      ctx.quadraticCurveTo(17.3, -12.5, 17.7, -20.0);
      ctx.lineTo(16.8, -25.6);
      ctx.quadraticCurveTo(22.9, -22.4, 24.3, -16.0);
      ctx.quadraticCurveTo(24.4, -9.4, 18.4, -4.0);
      ctx.lineTo(15.4, -3.5);
      ctx.closePath();
      // Exact Desktop tank.rs:233-245 5-stop metallic bevel gradient
      const grad = ctx.createLinearGradient(14.7, -16.2, 22.2, -12.3);
      grad.addColorStop(0.0, '#DBE4E9');
      grad.addColorStop(0.42, '#FFFFFF');
      grad.addColorStop(0.53, '#F7FAFC');
      grad.addColorStop(0.68, '#C3CEDB');
      grad.addColorStop(1.0, '#93A4B5');
      ctx.fillStyle = grad;
      ctx.fill();
      ctx.strokeStyle = '#171B23';
      ctx.lineWidth = 1.36;
      ctx.lineJoin = 'round';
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
      sprite = this.getStatic('crates/shield.png') || this._getShieldCrateSprite();
    } else if (weaponKey && weaponKey !== 'bullet') {
      sprite = this.getStatic(`crates/${weaponKey}.png`);
    }
    if (!sprite) {
      sprite =
        this.getStatic('crates/generic_dots.png') ||
        this.getStatic('crates/generic_triangle.png') ||
        this.getStatic('crates/unlabeled_triangles.png') ||
        this.getStatic('crates/crate.png');
    }

    if (sprite) {
      this.drawSprite(ctx, sprite, ox, oy, crate.x, crate.y, angle, crateScale, viewScale, 1.0);
      return;
    }

    // Vector wooden crate fallback (matches Desktop render.rs:814-841 including diagonal wood brace)
    ctx.save();
    ctx.translate(ox + crate.x * viewScale, oy + crate.y * viewScale);
    ctx.rotate((angle * Math.PI) / 180);
    const s = crateScale * viewScale;
    ctx.scale(s, s);
    ctx.fillStyle = '#C9974E';
    ctx.strokeStyle = '#111111';
    ctx.lineWidth = 1.2 / Math.max(0.001, crateScale);
    ctx.lineJoin = 'round';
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
    // Diagonal wooden brace (#E2B775)
    ctx.beginPath();
    ctx.moveTo(-9, 6);
    ctx.lineTo(6, -9);
    ctx.lineTo(9, -6);
    ctx.lineTo(-6, 9);
    ctx.closePath();
    ctx.fillStyle = '#E2B775';
    ctx.fill();
    ctx.strokeStyle = '#111111';
    ctx.lineWidth = 0.85;
    ctx.lineJoin = 'round';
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

    this.shieldCrateCanvas = {
      image: canvas,
      offset: base.offset,
      ppu: base.ppu || this.ppu || PIXELS_PER_UNIT,
      _mips: null,
    };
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

  drawProjectile(
    ctx,
    ox,
    oy,
    proj,
    x,
    y,
    angleDeg,
    unit,
    aiMask,
    viewScale,
    isTeam2v2 = false,
    teamId = null,
    slotName = undefined
  ) {
    const kind = normalizeProjectileKey(proj.kind);
    const owner = Number(proj.owner) || 0;
    const opacity = proj.opacity !== undefined ? Number(proj.opacity) : 1.0;
    const effTeam = teamId !== null && teamId !== undefined ? teamId : (proj.team ?? null);
    const laika = effTeam === null && isLaikaSlot(owner, aiMask, isTeam2v2, slotName);
    const c = getTeamColors(owner, aiMask, isTeam2v2, effTeam, slotName);
    const gatlingCore = laika ? '#4E5766' : c.vecTurret;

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
      sprite = this.getTinted('projectiles/homing', owner, aiMask, false, isTeam2v2, effTeam, slotName);
    } else if (kind === 'remote') {
      sprite = this.getTinted('projectiles/remote', owner, aiMask, false, isTeam2v2, effTeam, slotName);
    }

    if (sprite) {
      this.drawSprite(ctx, sprite, ox, oy, x, y, angleDeg, scale, viewScale, opacity);
      if (kind === 'gatling') {
        // Desktop render.rs L966-968: vivid team-colored core dot on Gatling rounds
        ctx.save();
        ctx.globalAlpha = 235 / 255;
        ctx.fillStyle = gatlingCore;
        ctx.beginPath();
        ctx.arc(ox + x * viewScale, oy + y * viewScale, 1.05 * unit * viewScale, 0, Math.PI * 2);
        ctx.fill();
        ctx.restore();
      }
      return;
    }

    // Crisp vector fallback (100% parity with Desktop render.rs:971-1041)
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
      // White specular highlight dot (Desktop render.rs:975)
      ctx.beginPath();
      ctx.arc(0, -1.3, 0.75, 0, Math.PI * 2);
      ctx.fillStyle = '#FFFFFF';
      ctx.fill();
    } else if (kind === 'fragment') {
      // Base shard + team-colored facet (Desktop render.rs:977-990)
      ctx.globalAlpha *= 240 / 255;
      ctx.beginPath();
      ctx.moveTo(-0.7, -3.3);
      ctx.lineTo(1.6, -0.85);
      ctx.lineTo(0.5, 2.65);
      ctx.lineTo(-1.45, 0.95);
      ctx.closePath();
      ctx.fillStyle = '#222026';
      ctx.fill();
      ctx.beginPath();
      ctx.moveTo(-0.7, -3.3);
      ctx.lineTo(1.6, -0.85);
      ctx.lineTo(-0.4, 0.75);
      ctx.closePath();
      ctx.fillStyle = c.vecTurret;
      ctx.fill();
    } else if (kind === 'gatling') {
      // Outer shell + inner team-colored core (Desktop render.rs:992-1005)
      ctx.fillStyle = '#111111';
      ctx.fillRect(-1.2, -2.0, 2.4, 3.7);
      ctx.fillStyle = gatlingCore;
      ctx.fillRect(-0.75, -1.35, 1.5, 2.4);
    } else if (kind === 'remote') {
      // Distinct 8-point RC Missile silhouette + white nose dot (Desktop render.rs:1006-1024)
      ctx.beginPath();
      ctx.moveTo(0, -5.25);
      ctx.lineTo(2.45, -1.8);
      ctx.lineTo(2.45, 1.1);
      ctx.lineTo(3.85, 4.5);
      ctx.lineTo(0, 3.5);
      ctx.lineTo(-3.85, 4.5);
      ctx.lineTo(-2.45, 1.1);
      ctx.lineTo(-2.45, -1.8);
      ctx.closePath();
      ctx.fillStyle = c.vecTurret;
      ctx.fill();
      ctx.strokeStyle = '#111111';
      ctx.lineWidth = 1.0;
      ctx.lineJoin = 'round';
      ctx.stroke();
      ctx.beginPath();
      ctx.arc(0, -0.8, 1.2, 0, Math.PI * 2);
      ctx.fillStyle = '#FFFFFF';
      ctx.fill();
    } else {
      // 6-point Homing Missile silhouette (Desktop render.rs:1025-1040)
      ctx.beginPath();
      ctx.moveTo(0, -5.25);
      ctx.lineTo(2.2, -1.8);
      ctx.lineTo(3.85, 4.0);
      ctx.lineTo(0, 2.6);
      ctx.lineTo(-3.85, 4.0);
      ctx.lineTo(-2.2, -1.8);
      ctx.closePath();
      ctx.fillStyle = c.vecTurret;
      ctx.fill();
      ctx.strokeStyle = '#111111';
      ctx.lineWidth = 1.0 / Math.max(0.001, unit);
      ctx.lineJoin = 'round';
      ctx.stroke();
    }
    ctx.restore();
  }

  drawMine(
    ctx,
    ox,
    oy,
    mine,
    unit,
    aiMask,
    viewScale,
    isTeam2v2 = false,
    teamId = null,
    slotName = undefined
  ) {
    const opacity = mine.opacity !== undefined ? Number(mine.opacity) : 1.0;
    if (opacity <= 0.001) return;
    const owner = Number(mine.owner) || 0;
    const angle = Number(mine.angle ?? mine.angle_deg ?? 0);
    const effTeam = teamId !== null && teamId !== undefined ? teamId : (mine.team ?? null);
    const armed = Boolean(mine.armed);
    const lit = Boolean(mine.blink_lit);
    // Desktop render.rs:646-656: render mine_armed as soon as blink_lit activates (deadly_delay == 1),
    // even 1 tick before mine.armed flips true!
    const active = armed || lit;

    let sprite = null;
    if (active) {
      if (lit) {
        sprite =
          this.getTinted('projectiles/mine_blink', owner, aiMask, false, isTeam2v2, effTeam, slotName) ||
          this.getTinted('projectiles/mine_armed', owner, aiMask, false, isTeam2v2, effTeam, slotName);
      } else {
        sprite =
          this.getTinted('projectiles/mine_armed_off', owner, aiMask, false, isTeam2v2, effTeam, slotName) ||
          this.getTinted('projectiles/mine_armed', owner, aiMask, false, isTeam2v2, effTeam, slotName);
      }
    } else {
      sprite = this.getTinted('projectiles/mine_idle', owner, aiMask, false, isTeam2v2, effTeam, slotName);
    }

    if (sprite) {
      // Desktop render.rs L660: mine PNGs are scaled at unit * 0.25!
      this.drawSprite(ctx, sprite, ox, oy, mine.x, mine.y, angle, unit * 0.25, viewScale, opacity);
      return;
    }

    // Vector fallback
    const c = getTeamColors(owner, aiMask, isTeam2v2, effTeam, slotName);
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
    ctx.lineJoin = 'round';
    ctx.stroke();
    ctx.beginPath();
    ctx.arc(0, 0, 1.6, 0, Math.PI * 2);
    ctx.fillStyle = lit ? c.energy : '#898991';
    ctx.fill();
    ctx.restore();
  }
}

if (typeof window !== 'undefined') {
  window.Sprites4399 = Sprites4399;
}
