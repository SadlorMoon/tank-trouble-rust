//! Pure-Rust 4399 light-stage renderer over [`Painter`] (`0xFFFFFF` page, `0xE6E6E6` floor,
//! `0x4D4D4D` walls, FNV-1a wall-coordinate cached static maze layer, sprite + vector tank/crate
//! fallback, 2～8 player bottom HUD, and overhead Chinese tank nameplates).

pub mod hud;
pub mod layout;
pub mod side_panels;
pub mod tank;

use std::borrow::Cow;

use tank_ai::LaikaStatus;
use tank_core::{
    CrateReward, EquipmentKind, EquipmentSnapshot, Point, ProjectileKind, RenderSnapshot,
    RoundPhase, TankPose, WallSegment,
};

use crate::assets::{CrateItem, LaikaPose, Skin, Sprite, Team, PIXELS_PER_UNIT};
use crate::interpolate::RenderFrame;
use crate::painter::{
    Affine2d, BitmapRgba, LayerKey, Painter, PathCmd, Rgba, SpriteId, StrokeStyle, TextAlign,
    TextBaseline, TextStyle, Viewport, ARENA_HEIGHT, STAGE_WIDTH,
};
use crate::vfx::{next_vfx_sprite_id, CloudLayer, Vfx};
use crate::{BusyFrameCounts, RawAssetPack};

pub use hud::HudTracker;
pub use tank::{
    draw_toro_horns_painter, draw_vector_tank, turret_variant, turret_variant_with_gatling,
    TankColors,
};

pub const PAGE: u32 = 0xFFFFFF;
pub const FLOOR: u32 = 0xE6E6E6;
pub const WALL: u32 = 0x4D4D4D;
pub const TRACK: u32 = 0x111111;
pub const WHITE: u32 = 0xFFFFFF;
pub const MUTED: u32 = 0x555555;
pub const PROBE: u32 = 0xAE4717;

const SHOT_TEX_SIZE: u32 = 40;
const SHOT_TEX_CENTER: f32 = 20.0;
const SHOT_TEX_RADIUS: f32 = 18.5;
/// Sizes of the original round shots (`projectiles/{bullet,gatling,frag}.png` at 4 px a unit).
const BULLET_RADIUS_UNITS: f64 = 2.5;
const GATLING_RADIUS_UNITS: f64 = 1.25;
const FRAG_BOMB_RADIUS_UNITS: f64 = 3.6;

struct CachedBulletSprite {
    id: SpriteId,
    bitmap: BitmapRgba,
}

/// The colour a tank's shots are drawn in: the tank's own body colour as drawn on screen.
/// This is the single place to change when tanks get player-made skins with a main colour.
pub fn shot_rgb(owner: usize, snapshot: &RenderSnapshot, laika: bool) -> u32 {
    TankColors::player_for_snapshot(owner, snapshot, laika).body
}

/// Share of a round shot's radius drawn in the shot colour; the outer ring is the edge.
const SHOT_CORE_FRACTION: f32 = 0.78;
/// The edge is the shot's own colour, darker (user 12-15: not black, it still reads as
/// a bullet and keeps the tank's colour).
const SHOT_EDGE_SHADE: f32 = 0.62;

fn shot_texel(core: [f32; 3], dx: f32, dy: f32) -> [f32; 3] {
    if (dx * dx + dy * dy).sqrt() <= SHOT_TEX_RADIUS * SHOT_CORE_FRACTION {
        core
    } else {
        core.map(|c| c * SHOT_EDGE_SHADE)
    }
}

/// Bakes an anti-aliased round shot: a disc in `core_rgb` with a thin edge in a darker
/// shade of the same colour (4×4 supersampling, straight RGBA, transparent outside).
fn bake_shot_sprite(core_rgb: u32) -> CachedBulletSprite {
    let outer_r2 = SHOT_TEX_RADIUS * SHOT_TEX_RADIUS;
    let core = [
        ((core_rgb >> 16) & 0xFF) as f32,
        ((core_rgb >> 8) & 0xFF) as f32,
        (core_rgb & 0xFF) as f32,
    ];
    let mut data = vec![0u8; (SHOT_TEX_SIZE as usize) * (SHOT_TEX_SIZE as usize) * 4];
    for py in 0..SHOT_TEX_SIZE {
        for px in 0..SHOT_TEX_SIZE {
            let mut covered = 0u32;
            let mut sum = [0.0_f32; 3];
            for sy in 0..4u32 {
                let dy = py as f32 + (sy as f32 + 0.5) * 0.25 - SHOT_TEX_CENTER;
                for sx in 0..4u32 {
                    let dx = px as f32 + (sx as f32 + 0.5) * 0.25 - SHOT_TEX_CENTER;
                    if dx * dx + dy * dy <= outer_r2 {
                        covered += 1;
                        let c = shot_texel(core, dx, dy);
                        for i in 0..3 {
                            sum[i] += c[i];
                        }
                    }
                }
            }
            if covered > 0 {
                let idx = ((py * SHOT_TEX_SIZE + px) as usize) * 4;
                for i in 0..3 {
                    data[idx + i] = (sum[i] / covered as f32).round() as u8;
                }
                data[idx + 3] = (covered as f32 / 16.0 * 255.0).round() as u8;
            }
        }
    }
    CachedBulletSprite {
        id: next_vfx_sprite_id(),
        bitmap: BitmapRgba::new(SHOT_TEX_SIZE, SHOT_TEX_SIZE, data)
            .expect("valid round shot bitmap"),
    }
}

/// Draws one round shot of `radius` (arena-local px) centred on `(x, y)`.
fn draw_round_shot(
    painter: &mut dyn Painter,
    sprites: &mut std::collections::BTreeMap<u32, CachedBulletSprite>,
    rgb: u32,
    x: f32,
    y: f32,
    radius: f32,
    alpha: f32,
) {
    let sprite = sprites.entry(rgb).or_insert_with(|| bake_shot_sprite(rgb));
    if !painter.has_sprite(sprite.id) {
        painter.register_sprite(sprite.id, &sprite.bitmap);
    }
    let half = radius * (SHOT_TEX_CENTER / SHOT_TEX_RADIUS);
    painter.draw_sprite(sprite.id, x - half, y - half, half * 2.0, half * 2.0, alpha);
}

pub(crate) const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
pub(crate) const FNV_PRIME: u64 = 0x0100_0000_01b3;

#[inline]
pub(crate) fn fnv_mix(h: &mut u64, v: u64) {
    *h ^= v;
    *h = h.wrapping_mul(FNV_PRIME);
}

#[inline]
pub(crate) fn fnv_mix_f64(h: &mut u64, v: f64) {
    let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
    fnv_mix(h, bits);
}

#[inline]
pub(crate) fn fnv_mix_bytes(h: &mut u64, bytes: &[u8]) {
    fnv_mix(h, bytes.len() as u64);
    for &b in bytes {
        *h ^= u64::from(b);
        *h = h.wrapping_mul(FNV_PRIME);
    }
}

/// Computes a 64-bit FNV-1a hash over all wall segment `(start, end)` coordinates.
pub fn hash_wall_segments(walls: &[WallSegment]) -> u64 {
    let mut h = FNV_OFFSET;
    fnv_mix(&mut h, walls.len() as u64);
    for wall in walls {
        let s = wall.start();
        let e = wall.end();
        fnv_mix_f64(&mut h, s.x);
        fnv_mix_f64(&mut h, s.y);
        fnv_mix_f64(&mut h, e.x);
        fnv_mix_f64(&mut h, e.y);
    }
    h
}

fn combine_maze_header_and_wall_hash(
    snapshot: &RenderSnapshot,
    viewport: Viewport,
    wall_hash: u64,
) -> u64 {
    let mut h = FNV_OFFSET;
    let is_reset = matches!(snapshot.phase(), RoundPhase::Reset { .. });
    fnv_mix(&mut h, u64::from(is_reset));
    let (w, mh) = snapshot.dimensions();
    fnv_mix(&mut h, u64::from(w));
    fnv_mix(&mut h, u64::from(mh));
    fnv_mix_f64(&mut h, snapshot.scale());
    fnv_mix_f64(&mut h, snapshot.wall_thickness());
    fnv_mix(&mut h, u64::from(viewport.backing_width));
    fnv_mix(&mut h, u64::from(viewport.backing_height));
    fnv_mix(&mut h, u64::from(viewport.stage_scale.to_bits()));
    fnv_mix(&mut h, u64::from(viewport.stage_offset_x.to_bits()));
    fnv_mix(&mut h, u64::from(viewport.stage_offset_y.to_bits()));
    fnv_mix(&mut h, wall_hash);
    h
}

/// Computes a 64-bit FNV-1a hash of the maze dimensions, scale, wall thickness, viewport
/// backing transform, and **all wall segment `(start, end)` coordinates**, guaranteeing zero
/// stale wall ghosting across arbitrary map/round transitions.
pub fn compute_maze_content_hash(snapshot: &RenderSnapshot, viewport: Viewport) -> u64 {
    let wall_hash = hash_wall_segments(snapshot.wall_segments());
    combine_maze_header_and_wall_hash(snapshot, viewport, wall_hash)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct WallHashCacheSig {
    round_number: u64,
    tick: u64,
    maze_w: u32,
    maze_h: u32,
    wall_len: usize,
    walls_ptr: usize,
    first_wall: Option<WallSegment>,
    last_wall: Option<WallSegment>,
}

impl WallHashCacheSig {
    #[inline]
    fn from_snapshot(snapshot: &RenderSnapshot) -> Self {
        let (maze_w, maze_h) = snapshot.dimensions();
        let walls = snapshot.wall_segments();
        Self {
            round_number: snapshot.round_number(),
            tick: snapshot.tick(),
            maze_w,
            maze_h,
            wall_len: walls.len(),
            walls_ptr: walls.as_ptr() as usize,
            first_wall: walls.first().copied(),
            last_wall: walls.last().copied(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RenderOptions<'a> {
    pub player_names: &'a [&'a str],
    pub show_nameplates: bool,
    pub show_probes: bool,
    pub laika_status: Option<LaikaStatus>,
    pub laika_1v1_appearance: bool,
    pub use_skin: bool,
    pub max_bullets: usize,
    /// What the side cards show besides the battle state: bot profile, latest team
    /// message and live keys. `None` outside the side layout or when nothing is known.
    pub seat_extras: Option<&'a [side_panels::SeatExtra]>,
    /// Team messages for the chat boxes in a team's empty side cells. `None` where the
    /// screen has no team chat (local games, demos).
    pub team_chat: Option<side_panels::TeamChat<'a>>,
    /// Pictures the players picked for their side cards, by seat. A seat without one
    /// shows its tank (or Laika) as before.
    pub portraits: Option<&'a [Option<crate::portraits::PortraitPicture>]>,
    /// Display-only fading line behind ordinary bullets and gatling rounds. Off by default.
    pub bullet_trails: bool,
    /// Drawing a recorded match: the round header says "回放中" instead of "对战中".
    pub replay: bool,
}

impl Default for RenderOptions<'static> {
    fn default() -> Self {
        Self {
            player_names: &[],
            show_nameplates: true,
            show_probes: false,
            laika_status: None,
            laika_1v1_appearance: false,
            use_skin: true,
            max_bullets: 5,
            seat_extras: None,
            team_chat: None,
            portraits: None,
            bullet_trails: false,
            replay: false,
        }
    }
}

impl RenderOptions<'_> {
    /// Zero-allocation name lookup for steady-state rendering (`id < 8`, `Laika AI`, or custom `&str`).
    pub fn resolve_name_cow(&self, id: usize, tank_count: usize) -> Cow<'_, str> {
        if let Some(&custom) = self.player_names.get(id).filter(|&&s| !s.trim().is_empty()) {
            return Cow::Borrowed(custom);
        }
        if id == 1 && (self.laika_1v1_appearance || self.laika_status.is_some()) && tank_count == 2
        {
            return Cow::Borrowed("Laika AI");
        }
        if tank_count <= 3 {
            const CLASSIC: [&str; 3] = ["玩家 1", "玩家 2", "玩家 3"];
            return Cow::Borrowed(CLASSIC.get(id).copied().unwrap_or("玩家 1"));
        }
        const PRESETS: [&str; 8] = [
            "玩家 1",
            "玩家 2",
            "玩家 3",
            "玩家 4",
            "玩家 5",
            "玩家 6",
            "玩家 7",
            "玩家 8",
        ];
        if let Some(&preset) = PRESETS.get(id) {
            return Cow::Borrowed(preset);
        }
        Cow::Owned(format!("玩家 {}", id + 1))
    }

    pub fn resolve_name(&self, id: usize, tank_count: usize) -> String {
        self.resolve_name_cow(id, tank_count).into_owned()
    }
}

/// The exact camera for a presented arena. Local coordinates include `origin`
/// just like Flash's mazemc. The HUD and the joystick are in screen space.
#[derive(Clone, Copy, Debug)]
pub struct ArenaCamera {
    viewport: Viewport,
    pub(crate) origin: Point,
    arena: Affine2d,
    base: Affine2d,
    pub(crate) shake: (f32, f32),
}

impl ArenaCamera {
    pub fn at_rest(viewport: Viewport, snapshot: &RenderSnapshot) -> Self {
        let origin = arena_origin(snapshot);
        let arena = arena_stage_view(snapshot, origin, viewport);
        let base = arena.post_concat(viewport.stage_to_backing());
        Self { viewport, origin, arena, base, shake: (0.0, 0.0) }
    }

    pub(crate) fn local_to_backing(self) -> Affine2d {
        self.base.post_translate(self.shake.0, self.shake.1)
    }

    /// Input has already been unrotated to logical CSS by the host.
    pub(crate) fn css_to_world(self, x: f32, y: f32) -> Option<Point> {
        let inv = self.local_to_backing().invert()?;
        let (ax, ay) = inv.apply(x * self.viewport.dpr, y * self.viewport.dpr);
        let (wx, wy) = (f64::from(ax) - self.origin.x, f64::from(ay) - self.origin.y);
        (wx.is_finite() && wy.is_finite()).then_some(Point::new(wx, wy))
    }
}

pub struct SceneRenderer {
    /// Shared with the other renderers of the same app: built once (T20).
    skin: Option<std::sync::Arc<Skin>>,
    last_camera: Option<(u64, (u32, u32), ArenaCamera)>,
    vfx: Vfx,
    hud: HudTracker,
    shot_sprites: std::collections::BTreeMap<u32, CachedBulletSprite>,
    last_wall_sig: Option<WallHashCacheSig>,
    cached_wall_hash: u64,
    #[cfg(test)]
    wall_hash_recomputes: usize,
}

impl Default for SceneRenderer {
    fn default() -> Self {
        Self::new(None)
    }
}

impl SceneRenderer {
    pub fn new(pack: Option<&RawAssetPack>) -> Self {
        Self {
            skin: pack.and_then(Skin::from_raw_pack).map(std::sync::Arc::new),
            last_camera: None,
            vfx: Vfx::new(),
            hud: HudTracker::new(),
            shot_sprites: std::collections::BTreeMap::new(),
            last_wall_sig: None,
            cached_wall_hash: 0,
            #[cfg(test)]
            wall_hash_recomputes: 0,
        }
    }

    fn cached_maze_content_hash(&mut self, snapshot: &RenderSnapshot, viewport: Viewport) -> u64 {
        let sig = WallHashCacheSig::from_snapshot(snapshot);
        let wall_hash = if self.last_wall_sig == Some(sig) {
            self.cached_wall_hash
        } else {
            let computed = hash_wall_segments(snapshot.wall_segments());
            self.last_wall_sig = Some(sig);
            self.cached_wall_hash = computed;
            #[cfg(test)]
            {
                self.wall_hash_recomputes += 1;
            }
            computed
        };
        combine_maze_header_and_wall_hash(snapshot, viewport, wall_hash)
    }

    pub fn set_skin_pack(&mut self, pack: Option<&RawAssetPack>) {
        self.skin = pack.and_then(Skin::from_raw_pack).map(std::sync::Arc::new);
    }

    /// Uses a skin built elsewhere, for example one shared between renderers.
    pub fn set_skin(&mut self, skin: Option<std::sync::Arc<Skin>>) {
        self.skin = skin;
    }

    pub fn has_skin(&self) -> bool {
        self.skin.is_some()
    }

    pub fn skin(&self) -> Option<&Skin> {
        self.skin.as_deref()
    }

    pub fn vfx(&self) -> &Vfx {
        &self.vfx
    }

    pub fn vfx_mut(&mut self) -> &mut Vfx {
        &mut self.vfx
    }

    /// Steps VFX state from a new 25 Hz logical snapshot even when no frame is rendered yet.
    pub fn update_vfx(&mut self, snapshot: &RenderSnapshot) {
        self.vfx.update(snapshot);
    }

    pub(crate) fn prepare_camera(&mut self, vp: Viewport, snap: &RenderSnapshot) -> ArenaCamera {
        self.vfx.update(snap);
        let mut camera = ArenaCamera::at_rest(vp, snap);
        camera.shake = self.vfx.screen_offset(camera.base.a);
        camera
    }

    /// Input between paints uses the picture the human actually saw, even if WS or a
    /// catch-up tick has already advanced VFX. Never reuse a camera across view changes.
    pub(crate) fn input_camera(&self, vp: Viewport, snap: &RenderSnapshot) -> ArenaCamera {
        self.last_camera
            .filter(|(round, dims, cam)| *round == snap.round_number()
                && *dims == snap.dimensions() && cam.viewport == vp)
            .map_or_else(|| ArenaCamera::at_rest(vp, snap), |(_, _, cam)| cam)
    }

    pub(crate) fn forget_camera(&mut self) { self.last_camera = None; }

    pub fn render(
        &mut self,
        painter: &mut dyn Painter,
        viewport: Viewport,
        frame: RenderFrame<'_>,
        options: &RenderOptions<'_>,
    ) -> BusyFrameCounts {
        self.render_in_panel(painter, viewport, 0.0, 0.0, 0, false, frame, options)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_in_panel(
        &mut self,
        painter: &mut dyn Painter,
        viewport: Viewport,
        offset_x_px: f32,
        offset_y_px: f32,
        layer_slot_base: u8,
        clip_to_panel: bool,
        frame: RenderFrame<'_>,
        options: &RenderOptions<'_>,
    ) -> BusyFrameCounts {
        let camera = self.prepare_camera(viewport, frame.snapshot);
        self.draw_camera(painter, camera, offset_x_px, offset_y_px, layer_slot_base,
                         clip_to_panel, frame, options)
    }

    pub(crate) fn render_prepared(&mut self, painter: &mut dyn Painter, camera: ArenaCamera,
        frame: RenderFrame<'_>, options: &RenderOptions<'_>) -> BusyFrameCounts {
        self.draw_camera(painter, camera, 0.0, 0.0, 0, false, frame, options)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_camera(&mut self, painter: &mut dyn Painter, camera: ArenaCamera,
        offset_x_px: f32, offset_y_px: f32, layer_slot_base: u8, clip_to_panel: bool,
        frame: RenderFrame<'_>, options: &RenderOptions<'_>) -> BusyFrameCounts {
        let snapshot = frame.snapshot;
        let viewport = camera.viewport;
        if !clip_to_panel {
            self.last_camera = Some((snapshot.round_number(), snapshot.dimensions(), camera));
        }

        let backing_w = viewport.backing_width.max(1);
        let backing_h = viewport.backing_height.max(1);
        if clip_to_panel {
            painter.set_transform(Affine2d::IDENTITY);
            painter.save();
            painter.clip_rect(
                offset_x_px,
                offset_y_px,
                backing_w as f32,
                backing_h as f32,
            );
            painter.fill_rect(
                offset_x_px,
                offset_y_px,
                backing_w as f32,
                backing_h as f32,
                Rgba::rgb(PAGE),
            );
        }

        let local_stage_xf = viewport.stage_to_backing();
        let stage_xf = local_stage_xf.post_translate(offset_x_px, offset_y_px);
        let origin = camera.origin;
        let arena_xf = camera.arena;
        let local_arena_backing_xf = camera.base;
        let (shake_dx, shake_dy) = camera.shake;
        if !clip_to_panel && (shake_dx != 0.0 || shake_dy != 0.0) {
            painter.clear(Rgba::rgb(PAGE));
        }

        let maze_hash = self.cached_maze_content_hash(snapshot, viewport);
        let is_reset = matches!(snapshot.phase(), RoundPhase::Reset { .. });

        // Layer 1 (`slot: base + 0`): static `mazebg` floor + black border.
        let floor_key = LayerKey {
            slot: layer_slot_base,
            content_hash: maze_hash,
            width: backing_w,
            height: backing_h,
        };
        painter.draw_cached_layer(
            floor_key,
            offset_x_px + shake_dx,
            offset_y_px + shake_dy,
            &mut |layer| {
                layer.clear(Rgba::rgb(PAGE));
                if !is_reset {
                    layer.set_transform(local_arena_backing_xf);
                    draw_static_arena_floor(layer, snapshot, origin);
                    layer.set_transform(Affine2d::IDENTITY);
                }
            },
        );

        let world_xf = camera.local_to_backing().post_translate(offset_x_px, offset_y_px);
        let active_skin = self.skin.as_deref().filter(|_| options.use_skin);
        let is_laika_1v1 = options.laika_1v1_appearance || options.laika_status.is_some();

        // Layer 2 (`mazebg` dynamic entities — BELOW `mazemc` walls).
        if !is_reset {
            painter.set_transform(world_xf);
            draw_mazebg_arena(
                painter,
                world_xf,
                &mut self.vfx,
                frame,
                origin,
                options,
                is_laika_1v1,
                active_skin,
            );
        }

        // Layer 3 (`slot: base + 2`): static `mazemc` `0x4D4D4D` walls on transparent surface ABOVE `mazebg`.
        let walls_key = LayerKey {
            slot: layer_slot_base.wrapping_add(2),
            content_hash: maze_hash,
            width: backing_w,
            height: backing_h,
        };
        painter.draw_cached_layer(
            walls_key,
            offset_x_px + shake_dx,
            offset_y_px + shake_dy,
            &mut |layer| {
                layer.clear(Rgba::TRANSPARENT);
                if !is_reset {
                    layer.set_transform(local_arena_backing_xf);
                    draw_static_arena_walls(layer, snapshot, origin);
                    layer.set_transform(Affine2d::IDENTITY);
                }
            },
        );

        // Layer 4 (`game` dynamic entities — ABOVE `mazemc` walls).
        if !is_reset {
            painter.set_transform(world_xf);
            draw_game_arena(
                painter,
                world_xf,
                &mut self.vfx,
                &mut self.shot_sprites,
                frame,
                origin,
                options,
                is_laika_1v1,
                active_skin,
            );

            if options.show_nameplates {
                draw_overhead_nameplates(
                    painter,
                    stage_xf,
                    arena_xf,
                    viewport.stage_scale,
                    (shake_dx, shake_dy),
                    frame,
                    origin,
                    options,
                    is_laika_1v1,
                );
            }
        }

        painter.set_transform(Affine2d::IDENTITY);
        let side = layout::side_layout(viewport, snapshot);
        if let Some(ref side) = side {
            side_panels::draw_side_panels(
                painter,
                viewport,
                side,
                (offset_x_px, offset_y_px),
                layer_slot_base.wrapping_add(1),
                snapshot,
                options,
                active_skin,
            );
        } else {
            self.hud.draw_cached_at_offset(
                painter,
                viewport,
                offset_x_px,
                offset_y_px,
                layer_slot_base.wrapping_add(1),
                snapshot,
                options,
                active_skin,
            );
        }

        if side.is_none() && is_laika_1v1 && snapshot.tanks().len() == 2 {
            if let Some(skin) = active_skin {
                draw_laika_portrait(painter, stage_xf, snapshot, skin);
            }
        }
        painter.set_transform(Affine2d::IDENTITY);
        if clip_to_panel {
            painter.restore();
        }

        let alive_tanks = snapshot.tanks().iter().filter(|t| t.alive).count() as u32;
        let visible_mines = snapshot
            .mines()
            .iter()
            .filter(|m| m.opacity > 0.0)
            .count() as u32;
        BusyFrameCounts {
            tanks: alive_tanks,
            projectiles: (snapshot.bullets().len() + snapshot.projectiles().len()) as u32,
            clouds: self.vfx.cloud_count() as u32,
            sparks: self.vfx.spark_count() as u32,
            mines: visible_mines,
            lasers: snapshot.lasers().len() as u32,
            death_rays: snapshot.death_rays().len() as u32,
        }
    }
}

// frame_53.as:1722–1737: viewport supplies the 10px root inset. SCALE and the
// world coordinates stay canonical; only the presentation of an oversize maze is fitted.
use layout::maze_footprint;

pub fn arena_origin(snapshot: &RenderSnapshot) -> Point {
    let (w, _, border) = maze_footprint(snapshot);
    Point::new(f64::from(border + ((STAGE_WIDTH - w.min(STAGE_WIDTH)) * 0.5).floor()),
               f64::from(border))
}

pub fn arena_view(snapshot: &RenderSnapshot, origin: Point) -> Affine2d {
    let (w, h, border) = maze_footprint(snapshot);
    let scale = (STAGE_WIDTH / w.max(1.0)).min(ARENA_HEIGHT / h.max(1.0)).min(1.0);
    let x = ((STAGE_WIDTH - w * scale) * 0.5).floor().max(0.0);
    Affine2d::scale(scale, scale).post_translate(x - (origin.x as f32 - border) * scale,
                                                 -(origin.y as f32 - border) * scale)
}

/// The maze transform actually used on screen, in stage coordinates: the classic stage
/// fit when `viewport.side_panels` is off (or the screen is too narrow), otherwise the
/// maze fitted between the player columns. `result.post_concat(stage_to_backing)` is
/// the local-to-backing transform in both cases.
pub fn arena_stage_view(snapshot: &RenderSnapshot, origin: Point, viewport: Viewport) -> Affine2d {
    match layout::side_layout(viewport, snapshot) {
        Some(l) => {
            let base = layout::fitted_arena_backing(snapshot, origin, viewport, &l);
            match viewport.stage_to_backing().invert() {
                Some(inv) => base.post_concat(inv),
                None => arena_view(snapshot, origin),
            }
        }
        None => arena_view(snapshot, origin),
    }
}

/// Map ink bounds (including the outer black border) in viewport CSS pixels.
pub(crate) fn arena_css_edges(snapshot: &RenderSnapshot, viewport: Viewport) -> (f32, f32) {
    let origin = arena_origin(snapshot);
    let (w, h, border) = maze_footprint(snapshot);
    let xf = arena_stage_view(snapshot, origin, viewport).post_concat(viewport.stage_to_backing());
    let (x, y) = xf.apply(origin.x as f32 - border + w, origin.y as f32 - border + h);
    (x / viewport.dpr, y / viewport.dpr)
}

fn translated(p: Point, origin: Point) -> Point {
    Point::new(p.x + origin.x, p.y + origin.y)
}

fn local(center: Point, angle_deg: f64, scale: f64, x: f64, y: f64) -> Point {
    let (sin, cos) = angle_deg.to_radians().sin_cos();
    Point::new(
        center.x + scale * (cos * x - sin * y),
        center.y + scale * (sin * x + cos * y),
    )
}

fn draw_static_arena_floor(painter: &mut dyn Painter, snapshot: &RenderSnapshot, origin: Point) {
    let (gw, gh) = snapshot.dimensions();
    let scale = snapshot.scale();
    if gw == 0 || gh == 0 || scale <= 0.0 {
        return;
    }
    let width = (f64::from(gw) * scale).floor() as f32;
    let height = (f64::from(gh) * scale).floor() as f32;
    let (x, y) = (origin.x as f32, origin.y as f32);
    let half_wall = (scale / 16.0).floor() as f32;
    let border = half_wall + 1.0;

    painter.fill_rect(
        x - border,
        y - border,
        width + 2.0 * border,
        height + 2.0 * border,
        Rgba::BLACK,
    );
    painter.fill_rect(x, y, width, height, Rgba::rgb(FLOOR));
}

fn draw_static_arena_walls(painter: &mut dyn Painter, snapshot: &RenderSnapshot, origin: Point) {
    let (gw, gh) = snapshot.dimensions();
    let scale = snapshot.scale();
    if gw == 0 || gh == 0 || scale <= 0.0 {
        return;
    }
    let half_wall = (scale / 16.0).floor() as f32;
    let walls = snapshot.wall_segments();
    if !walls.is_empty() {
        let mut cmds = Vec::with_capacity(walls.len() * 2);
        let snap = |point: Point| {
            let p = translated(Point::new(point.x.floor(), point.y.floor()), origin);
            (p.x as f32, p.y as f32)
        };
        for wall in walls {
            let (sx, sy) = snap(wall.start());
            let (ex, ey) = snap(wall.end());
            cmds.push(PathCmd::MoveTo(sx, sy));
            cmds.push(PathCmd::LineTo(ex, ey));
        }
        painter.stroke_path(
            &cmds,
            Rgba::rgb(WALL),
            StrokeStyle::square((2.0 * half_wall).max(1.0)),
        );
    }
}

fn draw_rotated_sprite(
    painter: &mut dyn Painter,
    world_xf: Affine2d,
    sprite: &Sprite,
    pose: TankPose,
    scale: f64,
    alpha: f64,
) {
    if scale <= 0.0 || alpha <= 0.002 {
        return;
    }
    sprite.ensure_registered(painter);
    let s = scale as f32;
    let pose_xf = Affine2d::rotate_deg(pose.angle_deg as f32)
        .post_translate(pose.position.x as f32, pose.position.y as f32);
    painter.set_transform(world_xf.pre_concat(pose_xf));
    painter.draw_sprite(
        sprite.id,
        sprite.offset.0 * s,
        sprite.offset.1 * s,
        (sprite.image.width as f32 / PIXELS_PER_UNIT) * s,
        (sprite.image.height as f32 / PIXELS_PER_UNIT) * s,
        (alpha as f32).clamp(0.0, 1.0),
    );
    painter.set_transform(world_xf);
}

fn draw_silhouette(painter: &mut dyn Painter, points: &[(f32, f32)], rgb: u32, alpha: u8, edge: f32) {
    painter.fill_polygon(points, Rgba::rgba(rgb, alpha));
    if edge > 0.0 {
        painter.stroke_polyline(
            points,
            true,
            Rgba::rgba(TRACK, alpha),
            StrokeStyle::round(edge),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_mazebg_arena(
    painter: &mut dyn Painter,
    world_xf: Affine2d,
    vfx: &mut Vfx,
    frame: RenderFrame<'_>,
    origin: Point,
    options: &RenderOptions<'_>,
    laika: bool,
    skin: Option<&Skin>,
) {
    let snapshot = frame.snapshot;

    // 1. Floor dust clouds & wall-chip rubble dots (`mazebg` below walls)
    vfx.draw_clouds(painter, frame, origin, CloudLayer::MazeBg, laika);
    vfx.draw_dots(painter, frame, origin, true, laika);

    // 2. Mines (`frame_53.as:1366` attached to `mazebg`, zero fake colored warning rings)
    draw_mines(
        painter,
        world_xf,
        vfx,
        snapshot,
        origin,
        options.show_probes,
        laika,
        skin,
    );

    // 4. Crates (`frame_53.as:1535` attached to `mazebg`)
    for (index, item) in snapshot.crates().iter().enumerate() {
        let scale = frame.crate_scale(item);
        if scale <= 0.0 {
            continue;
        }
        let center = translated(item.position, origin);
        if let Some(sprite) = skin.and_then(|skin| {
            snapshot
                .crate_reward(index)
                .and_then(|reward| {
                    let item = match reward {
                        CrateReward::Weapon(weapon) => CrateItem::Weapon(weapon),
                        CrateReward::Equipment(EquipmentKind::Shield) => CrateItem::Shield,
                        CrateReward::Equipment(EquipmentKind::ElToro) => CrateItem::ElToro,
                    };
                    skin.crate_face(item)
                })
                .or_else(|| {
                    [
                        "crates/generic_dots.png",
                        "crates/generic_triangle.png",
                        "crates/unlabeled_triangles.png",
                    ]
                    .into_iter()
                    .find_map(|path| skin.sprite_named(path))
                })
                .or(skin.crate_pickup.as_ref())
        }) {
            draw_rotated_sprite(
                painter,
                world_xf,
                sprite,
                TankPose::new(center, item.angle_deg),
                scale,
                1.0,
            );
            continue;
        }

        let t = |(x, y)| {
            let p = local(center, item.angle_deg, scale, x, y);
            (p.x as f32, p.y as f32)
        };
        draw_silhouette(
            painter,
            &[t((-10.0, -10.0)), t((10.0, -10.0)), t((10.0, 10.0)), t((-10.0, 10.0))],
            0xC9974E,
            255,
            1.2,
        );
        for y in [-4.0, 3.0] {
            let (x0, y0) = t((-9.0, y));
            let (x1, y1) = t((9.0, y));
            painter.stroke_line(
                x0,
                y0,
                x1,
                y1,
                Rgba::rgb(0x825627),
                StrokeStyle::solid(scale as f32),
            );
        }
        draw_silhouette(
            painter,
            &[t((-9.0, 6.0)), t((6.0, -9.0)), t((9.0, -6.0)), t((-6.0, 9.0))],
            0xE2B775,
            255,
            (scale * 0.85) as f32,
        );
        if let Some(reward) = snapshot.crate_reward(index) {
            let badge_rgb = match reward {
                CrateReward::Equipment(EquipmentKind::Shield) => 0x1A53FF,
                CrateReward::Equipment(EquipmentKind::ElToro) => 0xE68A00,
                CrateReward::Weapon(_) => 0x3D2612,
            };
            painter.fill_circle(
                center.x as f32,
                center.y as f32,
                (3.0 * scale) as f32,
                Rgba::rgba(badge_rgb, 200),
            );
        }
    }

    // 5. Destroyed tank rotating polygon debris (`frame_53.as:863` attached to `mazebg`)
    vfx.draw_debris(painter, frame, origin, laika);

    // 6. Default Flash #215 is drawn on mazebg, below walls; the left comparison alone uses the desktop overlay.
    vfx.draw_death_rays_t69(painter, frame, origin, laika);
}

#[allow(clippy::too_many_arguments)]
fn draw_game_arena(
    painter: &mut dyn Painter,
    world_xf: Affine2d,
    vfx: &mut Vfx,
    shot_sprites: &mut std::collections::BTreeMap<u32, CachedBulletSprite>,
    frame: RenderFrame<'_>,
    origin: Point,
    options: &RenderOptions<'_>,
    laika: bool,
    skin: Option<&Skin>,
) {
    let snapshot = frame.snapshot;
    let unit = snapshot.scale() / 50.0;

    // 1. Laser aimer & El Toro charging snort + solid chassis ribbon trails (below tanks via `swapDepths`)
    vfx.draw_aimers(painter, frame, origin, laika);
    vfx.draw_clouds(painter, frame, origin, CloudLayer::BelowTanks, laika);
    vfx.draw_toro_trails(painter, frame, origin, laika);

    // 2. Ordinary Bullets & Special Projectiles (below owner tank barrel via `owner.swapDepths`).
    // Round shots (bullets, gatling rounds, frag bombs and their fragments) take the colour
    // of the tank that fired them, with a thin edge in a darker shade of that colour.
    if options.bullet_trails {
        let colour = |owner: usize| shot_rgb(owner, snapshot, laika);
        let to_local = |p: Point| {
            let t = translated(p, origin);
            (t.x as f32, t.y as f32)
        };
        vfx.bullet_trails().draw(painter, frame, unit, &colour, &to_local);
    }
    if !snapshot.bullets().is_empty() {
        let radius = (BULLET_RADIUS_UNITS * unit) as f32;
        for (index, bullet) in snapshot.bullets().iter().enumerate() {
            let p = translated(frame.bullet_position(index, bullet.position), origin);
            let rgb = shot_rgb(bullet.owner, snapshot, laika);
            draw_round_shot(painter, shot_sprites, rgb, p.x as f32, p.y as f32, radius, 1.0);
        }
    }

    for (index, &raw_proj) in snapshot.projectiles().iter().enumerate() {
        let projectile = frame.projectile(index, raw_proj);
        let center = translated(projectile.position, origin);
        let team_rgb = TankColors::player_for_snapshot(projectile.owner, snapshot, laika).turret;

        let round_shot = matches!(
            projectile.kind,
            ProjectileKind::FragBomb | ProjectileKind::Fragment | ProjectileKind::Gatling
        );
        if let Some(sprite) = skin.filter(|_| !round_shot).and_then(|skin| {
            skin.projectile(
                projectile.kind,
                Team::player_for_snapshot(projectile.owner, snapshot, laika),
            )
        }) {
            let sprite_scale = if projectile.kind == ProjectileKind::Fragment {
                1.7 * unit
            } else {
                unit
            };
            draw_rotated_sprite(
                painter,
                world_xf,
                sprite,
                TankPose::new(center, projectile.angle_deg),
                sprite_scale,
                projectile.opacity,
            );
            continue;
        }

        let t = |(x, y)| {
            let p = local(center, projectile.angle_deg, unit, x, y);
            (p.x as f32, p.y as f32)
        };
        match projectile.kind {
            ProjectileKind::FragBomb => {
                // `TankTroublev40 #217`: shape `#211` at `2.82x` scale, in the firing tank's colour.
                let rgb = shot_rgb(projectile.owner, snapshot, laika);
                let r = (FRAG_BOMB_RADIUS_UNITS * unit) as f32;
                draw_round_shot(painter, shot_sprites, rgb, center.x as f32, center.y as f32, r, 1.0);
            }
            ProjectileKind::Fragment => {
                // `TankTroublev40 #219`: solid `#000000` shape `#218` at `170u%` scale.
                let alpha = (255.0 * projectile.opacity).round().clamp(0.0, 255.0) as u8;
                if alpha > 0 {
                    draw_silhouette(
                        painter,
                        &[
                            t((-0.7, -3.3)),
                            t((1.6, -0.85)),
                            t((0.5, 2.65)),
                            t((-1.45, 0.95)),
                        ],
                        shot_rgb(projectile.owner, snapshot, laika),
                        alpha,
                        (0.45 * unit) as f32,
                    );
                }
            }
            ProjectileKind::Gatling => {
                // `TankTroublev40 #221`: shape `#211` at `1.0x` scale, in the firing tank's colour.
                let rgb = shot_rgb(projectile.owner, snapshot, laika);
                let r = (GATLING_RADIUS_UNITS * unit) as f32;
                draw_round_shot(painter, shot_sprites, rgb, center.x as f32, center.y as f32, r, 1.0);
            }
            ProjectileKind::RcMissile => {
                draw_silhouette(
                    painter,
                    &[
                        t((0.0, -5.25)),
                        t((2.45, -1.8)),
                        t((2.45, 1.1)),
                        t((3.85, 4.5)),
                        t((0.0, 3.5)),
                        t((-3.85, 4.5)),
                        t((-2.45, 1.1)),
                        t((-2.45, -1.8)),
                    ],
                    team_rgb,
                    255,
                    unit as f32,
                );
                let (cx, cy) = t((0.0, -0.8));
                painter.fill_circle(cx, cy, (1.2 * unit) as f32, Rgba::WHITE);
            }
            ProjectileKind::Homing => {
                draw_silhouette(
                    painter,
                    &[
                        t((0.0, -5.25)),
                        t((2.2, -1.8)),
                        t((3.85, 4.0)),
                        t((0.0, 2.6)),
                        t((-3.85, 4.0)),
                        t((-2.2, -1.8)),
                    ],
                    team_rgb,
                    255,
                    1.0,
                );
            }
        }
    }

    // frame_53.as:1209-1211: the solid #226 beam takes its owner's old depth;
    // the owner moves to the top. Other tanks retain their layer relative to the beam.
    let raised = vfx.flash_laser_owner_mask(frame);
    let tanks = snapshot.tanks();
    let mut at_world_xf = true;
    for (tank, old_depth) in tanks.iter().map(|t| (t, true)).chain(
        tanks.iter().filter(|t| raised & (1 << t.id) != 0).map(|t| (t, false)),
    ) {
        if old_depth && raised & (1 << tank.id) != 0 {
            if !at_world_xf { painter.set_transform(world_xf); at_world_xf = true; }
            vfx.draw_lasers(painter, frame, origin, laika, Some(tank.id));
            continue;
        }
        if !tank.alive { continue; }
        let pose = frame.tank_pose(tank.id, tank.pose);
        let center = translated(pose.position, origin);
        let toro = snapshot.equipment().iter().any(|equipment| {
            matches!(equipment, EquipmentSnapshot::ElToro { owner, .. } if *owner == tank.id)
        });
        let team = Team::player_for_snapshot(tank.id, snapshot, laika);

        if let Some([hull, turret]) = skin.and_then(|skin| {
            let [hull, turret] = skin.tank(tank.weapon, toro, team)?;
            let turret = if toro {
                turret
            } else {
                let age = vfx.shot_age(snapshot, tank.id, tank.weapon);
                let gatling_phase = vfx.gatling_spin_phase(tank.id);
                turret_variant_with_gatling(snapshot, tank, age, gatling_phase)
                    .and_then(|name| skin.turret_variant(name, team))
                    .unwrap_or(turret)
            };
            Some([hull, turret])
        }) {
            hull.ensure_registered(painter);
            turret.ensure_registered(painter);
            let s = tank.tank_scale as f32;
            let tank_xf = Affine2d::rotate_deg(pose.angle_deg as f32)
                .post_translate(center.x as f32, center.y as f32);
            painter.set_transform(world_xf.pre_concat(tank_xf));
            at_world_xf = false;
            for sp in [hull, turret] {
                painter.draw_sprite(
                    sp.id,
                    sp.offset.0 * s,
                    sp.offset.1 * s,
                    (sp.image.width as f32 / PIXELS_PER_UNIT) * s,
                    (sp.image.height as f32 / PIXELS_PER_UNIT) * s,
                    1.0,
                );
            }
        } else {
            let gatling_phase = vfx
                .gatling_spin_phase(tank.id)
                .or_else(|| {
                    vfx.shot_age(snapshot, tank.id, tank.weapon)
                        .map(|a| a as u32)
                })
                .map_or(0, |p| (p % 3) as u8);
            draw_vector_tank(
                painter,
                world_xf,
                center,
                pose.angle_deg,
                tank.tank_scale,
                tank.weapon,
                tank::death_ray_charge_bars(snapshot, tank.id),
                gatling_phase,
                TankColors::player_for_snapshot(tank.id, snapshot, laika),
            );
            if toro {
                draw_toro_horns_painter(
                    painter,
                    world_xf,
                    center,
                    pose.angle_deg,
                    2.0 * tank.tank_scale,
                    255,
                );
            }
            at_world_xf = true;
        }
    }
    if !at_world_xf {
        painter.set_transform(world_xf);
    }

    // 4. RC Signal 90° radar cone, top-layer smoke & impact dots, and Shield dome
    vfx.draw_remote_waves(painter, frame, origin, laika);
    vfx.draw_clouds(painter, frame, origin, CloudLayer::AboveTanks, laika);
    vfx.draw_dots(painter, frame, origin, false, laika);
    vfx.draw_shields(painter, frame, origin, laika);

    if options.show_probes {
        for tank in snapshot.tanks().iter().filter(|tank| tank.alive) {
            for &point in tank.collision_points.as_slice() {
                let tp = translated(point, origin);
                painter.fill_circle(tp.x as f32, tp.y as f32, 1.5, Rgba::rgb(PROBE));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_mines(
    painter: &mut dyn Painter,
    world_xf: Affine2d,
    vfx: &Vfx,
    snapshot: &RenderSnapshot,
    origin: Point,
    show_probes: bool,
    laika: bool,
    skin: Option<&Skin>,
) {
    let unit = snapshot.scale() / 50.0;
    for (index, mine) in snapshot.mines().iter().enumerate() {
        let center = translated(mine.position, origin);
        if show_probes {
            painter.stroke_circle(
                center.x as f32,
                center.y as f32,
                mine.trigger_radius as f32,
                Rgba::rgba(PROBE, 175),
                StrokeStyle::solid(unit as f32),
            );
            if mine.opacity <= 0.0 {
                painter.fill_circle(
                    center.x as f32,
                    center.y as f32,
                    (1.3 * unit) as f32,
                    Rgba::rgba(PROBE, 205),
                );
            }
        }
        if mine.opacity <= 0.0 {
            continue;
        }
        let active_ticks = vfx.mine_active_ticks(index, snapshot);
        let lit = active_ticks.is_some_and(|ticks| ticks % 20 < 10);
        let team_color = TankColors::player_for_snapshot(mine.owner, snapshot, laika).turret;

        if let Some(sprite) = skin.and_then(|skin| {
            let team = Team::player_for_snapshot(mine.owner, snapshot, laika);
            match active_ticks {
                Some(ticks) => skin.mine_blink(ticks, team),
                None => skin.mine(false, team),
            }
        }) {
            draw_rotated_sprite(
                painter,
                world_xf,
                sprite,
                TankPose::new(center, mine.angle_deg),
                unit * 0.25,
                mine.opacity,
            );
            continue;
        }

        // `TankTroublev40 #234`: `background` stays `owner.turretColor`; frame 1 center LED is
        // `#0000FF`, frame 2 (`deadly <= 1`) `#233 blinker` alternates `#02FD02` / `#E60000` every 10 ticks.
        let alpha = (255.0 * mine.opacity).round().clamp(0.0, 255.0) as u8;
        let t = |(x, y)| {
            let p = local(center, mine.angle_deg, unit, x, y);
            (p.x as f32, p.y as f32)
        };
        draw_silhouette(
            painter,
            &[
                t((-4.5, -3.5)),
                t((4.5, -3.5)),
                t((6.0, -1.0)),
                t((5.0, 3.5)),
                t((2.0, 4.5)),
                t((-2.0, 4.5)),
                t((-5.0, 3.5)),
                t((-6.0, -1.0)),
            ],
            team_color,
            alpha,
            unit as f32,
        );
        let light = match active_ticks {
            None => 0x0000FF,
            Some(_) if lit => 0x02FD02,
            Some(_) => 0xE60000,
        };
        painter.fill_circle(
            center.x as f32,
            center.y as f32,
            (1.6 * unit) as f32,
            Rgba::rgba(light, alpha),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_overhead_nameplates(
    painter: &mut dyn Painter,
    stage_xf: Affine2d,
    arena_xf: Affine2d,
    stage_scale: f32,
    shake_backing: (f32, f32),
    frame: RenderFrame<'_>,
    origin: Point,
    options: &RenderOptions<'_>,
    laika: bool,
) {
    let snapshot = frame.snapshot;
    let count = snapshot.tanks().len();
    if count == 0 {
        return;
    }
    let safe_scale = stage_scale.max(1e-4);
    let inv_scale = 1.0 / safe_scale;
    let shake_sx = shake_backing.0 * inv_scale;
    let shake_sy = shake_backing.1 * inv_scale;

    let font_size = if count >= 6 { 9.2_f32 } else { 10.0_f32 };
    let pill_h = font_size + 4.4;
    let dot_r = 2.2_f32;
    let pad_x = 4.6_f32;
    let gap = 3.2_f32;
    let pad = 2.0_f32;

    for tank in snapshot.tanks().iter().filter(|t| t.alive) {
        let pose = frame.tank_pose(tank.id, tank.pose);
        let arena_pt = translated(pose.position, origin);
        let (sx, sy) = arena_xf.apply(arena_pt.x as f32, arena_pt.y as f32);
        let tx = sx + shake_sx;
        let ty = sy + shake_sy;

        let name_cow = options.resolve_name_cow(tank.id, count);
        let name = name_cow.as_ref();
        let tw = painter.measure_text(name, font_size, true).max(16.0);
        let pill_w = pad_x * 2.0 + dot_r * 2.0 + gap + tw;
        let offset_up = (tank.tank_scale as f32 * 44.0 * arena_xf.a).max(11.0) + pill_h * 0.5 + 3.0;

        let cx = tx.clamp(3.0 + pill_w * 0.5, STAGE_WIDTH - 3.0 - pill_w * 0.5);
        let cy = (ty - offset_up).clamp(3.0 + pill_h * 0.5, ARENA_HEIGHT - 3.0 - pill_h * 0.5);
        let px = cx - pill_w * 0.5;
        let py = cy - pill_h * 0.5;

        let accent = TankColors::player_for_snapshot(tank.id, snapshot, laika).turret;

        if tank.id < 32 {
            let layer_w = ((pill_w + pad * 2.0) * safe_scale).ceil().max(1.0) as u32;
            let layer_h = ((pill_h + pad * 2.0) * safe_scale).ceil().max(1.0) as u32;
            let mut content_hash = FNV_OFFSET;
            fnv_mix_bytes(&mut content_hash, name.as_bytes());
            fnv_mix(&mut content_hash, u64::from(accent));
            fnv_mix(&mut content_hash, u64::from(font_size.to_bits()));
            fnv_mix(&mut content_hash, u64::from(safe_scale.to_bits()));
            fnv_mix(&mut content_hash, u64::from(layer_w));
            fnv_mix(&mut content_hash, u64::from(layer_h));

            let key = LayerKey {
                slot: 16 + (tank.id as u8),
                content_hash,
                width: layer_w,
                height: layer_h,
            };
            let (dst_bx, dst_by) = stage_xf.apply(px - pad, py - pad);
            let local_cy = pad + pill_h * 0.5;

            painter.draw_cached_layer(key, dst_bx.round(), dst_by.round(), &mut |layer| {
                layer.set_transform(Affine2d::scale(safe_scale, safe_scale));
                layer.fill_rounded_rect(pad, pad, pill_w, pill_h, 4.2, Rgba::rgba(0xFFFFFF, 214));
                layer.stroke_rounded_rect(
                    pad,
                    pad,
                    pill_w,
                    pill_h,
                    4.2,
                    Rgba::rgba(accent, 172),
                    StrokeStyle::solid(0.95),
                );
                layer.fill_circle(pad + pad_x + dot_r, local_cy, dot_r, Rgba::rgb(accent));
                layer.draw_text(
                    name,
                    pad + pad_x + dot_r * 2.0 + gap,
                    local_cy,
                    TextStyle {
                        size_px: font_size,
                        weight_bold: true,
                        color: Rgba::rgb(0x181C24),
                        align: TextAlign::Left,
                        baseline: TextBaseline::Middle,
                    },
                );
                layer.set_transform(Affine2d::IDENTITY);
            });
        } else {
            painter.set_transform(stage_xf);
            painter.fill_rounded_rect(px, py, pill_w, pill_h, 4.2, Rgba::rgba(0xFFFFFF, 214));
            painter.stroke_rounded_rect(
                px,
                py,
                pill_w,
                pill_h,
                4.2,
                Rgba::rgba(accent, 172),
                StrokeStyle::solid(0.95),
            );
            painter.fill_circle(px + pad_x + dot_r, cy, dot_r, Rgba::rgb(accent));
            painter.draw_text(
                name,
                px + pad_x + dot_r * 2.0 + gap,
                cy,
                TextStyle {
                    size_px: font_size,
                    weight_bold: true,
                    color: Rgba::rgb(0x181C24),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Middle,
                },
            );
        }
    }
    painter.set_transform(stage_xf);
}

fn draw_laika_portrait(
    painter: &mut dyn Painter,
    stage_xf: Affine2d,
    snapshot: &RenderSnapshot,
    skin: &Skin,
) {
    let pose = laika_expression(snapshot);
    let Some(sprite) = skin.laika(pose).or_else(|| skin.laika(LaikaPose::Idle)) else {
        return;
    };
    sprite.ensure_registered(painter);
    let scale = 0.30_f32;
    let x = STAGE_WIDTH - 15.0 - 34.0;
    let y = ARENA_HEIGHT + 6.0;
    let flip_xf = Affine2d::scale(-scale, scale).post_translate(x, y);
    painter.set_transform(stage_xf.pre_concat(flip_xf));
    painter.draw_sprite(
        sprite.id,
        sprite.offset.0,
        sprite.offset.1,
        sprite.image.width as f32 / PIXELS_PER_UNIT,
        sprite.image.height as f32 / PIXELS_PER_UNIT,
        1.0,
    );
    painter.set_transform(Affine2d::IDENTITY);
}

pub fn laika_expression(snapshot: &RenderSnapshot) -> LaikaPose {
    let laika_alive = snapshot.tanks().get(1).is_some_and(|tank| tank.alive);
    let opponent_dead = snapshot
        .tanks()
        .iter()
        .any(|tank| tank.id != 1 && !tank.alive);
    if !laika_alive && snapshot.tanks().len() > 1 {
        LaikaPose::Growl
    } else if opponent_dead {
        LaikaPose::Scoff
    } else if snapshot.tick() % 90 < 3 {
        LaikaPose::Blink
    } else {
        LaikaPose::Idle
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::painter::GradientStop;
    use tank_core::{Battle, BattleSettings, Cell, Maze, MazeOptions, TankInput, TankPose};

    #[derive(Default)]
    struct MockPainter {
        size: (u32, u32),
        transform: Affine2d,
        last_dot: Option<(f32, f32)>,
        sprites: HashMap<SpriteId, (u32, u32)>,
        layer_offsets: HashMap<u8, (f32, f32)>,
        layer_keys: HashMap<u8, LayerKey>,
        layer_rebuilds: HashMap<u8, usize>,
        sprite_draw_ids: Vec<SpriteId>,
        text_draws: Vec<String>,
    }

    impl MockPainter {
        fn new(w: u32, h: u32) -> Self {
            Self {
                size: (w, h),
                ..Self::default()
            }
        }
    }

    impl Painter for MockPainter {
        fn size_px(&self) -> (u32, u32) {
            self.size
        }
        fn clear(&mut self, _color: Rgba) {}
        fn save(&mut self) {}
        fn restore(&mut self) {}
        fn set_transform(&mut self, xf: Affine2d) { self.transform = xf; }
        fn clip_rect(&mut self, _x: f32, _y: f32, _w: f32, _h: f32) {}
        fn fill_rect(&mut self, _x: f32, _y: f32, _w: f32, _h: f32, _color: Rgba) {}
        fn stroke_rect(
            &mut self,
            _x: f32,
            _y: f32,
            _w: f32,
            _h: f32,
            _color: Rgba,
            _stroke: StrokeStyle,
        ) {
        }
        fn fill_rounded_rect(
            &mut self,
            _x: f32,
            _y: f32,
            _w: f32,
            _h: f32,
            _radius: f32,
            _color: Rgba,
        ) {
        }
        fn stroke_rounded_rect(
            &mut self,
            _x: f32,
            _y: f32,
            _w: f32,
            _h: f32,
            _radius: f32,
            _color: Rgba,
            _stroke: StrokeStyle,
        ) {
        }
        fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, _color: Rgba) {
            if r == 1.5 { self.last_dot = Some(self.transform.apply(cx, cy)); }
        }
        fn fill_circle_linear_gradient(
            &mut self,
            _cx: f32,
            _cy: f32,
            _r: f32,
            _x0: f32,
            _y0: f32,
            _x1: f32,
            _y1: f32,
            _stops: &[GradientStop],
        ) {
        }
        fn stroke_circle(
            &mut self,
            _cx: f32,
            _cy: f32,
            _r: f32,
            _color: Rgba,
            _stroke: StrokeStyle,
        ) {
        }
        fn stroke_line(
            &mut self,
            _x0: f32,
            _y0: f32,
            _x1: f32,
            _y1: f32,
            _color: Rgba,
            _stroke: StrokeStyle,
        ) {
        }
        fn stroke_polyline(
            &mut self,
            _points: &[(f32, f32)],
            _closed: bool,
            _color: Rgba,
            _stroke: StrokeStyle,
        ) {
        }
        fn fill_polygon(&mut self, _points: &[(f32, f32)], _color: Rgba) {}
        fn fill_path(&mut self, _cmds: &[PathCmd], _color: Rgba) {}
        fn stroke_path(&mut self, _cmds: &[PathCmd], _color: Rgba, _stroke: StrokeStyle) {}
        fn register_sprite(&mut self, id: SpriteId, bitmap: &BitmapRgba) {
            self.sprites.insert(id, (bitmap.width, bitmap.height));
        }
        fn has_sprite(&self, id: SpriteId) -> bool {
            self.sprites.contains_key(&id)
        }
        fn draw_sprite(
            &mut self,
            id: SpriteId,
            _dst_x: f32,
            _dst_y: f32,
            _dst_w: f32,
            _dst_h: f32,
            _alpha: f32,
        ) {
            self.sprite_draw_ids.push(id);
        }
        fn draw_cached_layer(
            &mut self,
            key: LayerKey,
            dst_x: f32,
            dst_y: f32,
            build: &mut dyn FnMut(&mut dyn Painter),
        ) {
            self.layer_offsets.insert(key.slot, (dst_x, dst_y));
            if self.layer_keys.get(&key.slot) != Some(&key) {
                self.layer_keys.insert(key.slot, key);
                *self.layer_rebuilds.entry(key.slot).or_insert(0) += 1;
                let mut sub = MockPainter::new(key.width, key.height);
                build(&mut sub);
                self.text_draws.extend(sub.text_draws);
            }
        }
        fn measure_text(&mut self, text: &str, size_px: f32, _weight_bold: bool) -> f32 {
            text.chars().count() as f32 * size_px * 0.85
        }
        fn draw_text(&mut self, text: &str, _x: f32, _y: f32, _style: TextStyle) {
            self.text_draws.push(text.to_owned());
        }
    }

    #[test]
    fn team_chat_boxes_follow_who_may_read_them() {
        use crate::render::side_panels::TeamChat;
        use crate::seat_feed::{seat_extras, Said};
        let vp = Viewport::compute(1920.0, 1080.0, 1.0, 1.0);
        let mut b = Battle::new_random_round(4, BattleSettings::default(), None, 2026).unwrap();
        b.set_custom_teams(&[0, 0, 1, 1]).unwrap();
        let snap = b.snapshot();
        let layout = layout::side_layout(vp, &snap).unwrap();
        let said = [Said { tick: 5, slot: 0, text: "红一说" }, Said { tick: 6, slot: 2, text: "蓝一说" }];
        let board = tank_core::DisplayBoard::default();
        let draw = |snap: &RenderSnapshot, chat: Option<(Option<u8>, bool, &[Said<'_>])>| -> Vec<String> {
            let layout = layout::side_layout(vp, snap).unwrap();
            let shown = chat.map_or(&said[..], |c| c.2);
            let extras = seat_extras(snap.tanks().len(), &board, shown.iter().copied(), 10, &[]);
            let opts = RenderOptions {
                seat_extras: Some(&extras),
                team_chat: chat.map(|(only_team, hide_silent, said)| TeamChat { said, now_tick: 10, only_team, hide_silent }),
                ..RenderOptions::default()
            };
            let mut p = MockPainter::new(1920, 1080);
            side_panels::draw_side_panels(&mut p, vp, &layout, (0.0, 0.0), 0, snap, &opts, None);
            p.text_draws
        };
        let count = |texts: &[String], s: &str| texts.iter().filter(|t| t.contains(s)).count();
        assert_eq!(layout.team_chat_boxes(&snap).len(), 2);

        // A spectator: both boxes, each line once (no card bubble on top).
        let all = draw(&snap, Some((None, false, &said)));
        assert_eq!((count(&all, "红队队聊"), count(&all, "蓝队队聊")), (1, 1), "{all:?}");
        assert_eq!((count(&all, "红一说"), count(&all, "蓝一说")), (1, 1), "{all:?}");
        // A red player only ever gets red lines, and only the red box is drawn.
        let red = draw(&snap, Some((Some(0), false, &said[..1])));
        assert_eq!((count(&red, "红队队聊"), count(&red, "蓝队队聊"), count(&red, "红一说")), (1, 0, 1), "{red:?}");
        // A replay recorded by a red player: blue never speaks, so blue gets no box.
        let replay = draw(&snap, Some((None, true, &said[..1])));
        assert_eq!(count(&replay, "蓝队队聊"), 0);
        // A box with nothing said yet says so.
        let quiet = draw(&snap, Some((None, false, &[])));
        assert_eq!(count(&quiet, "还没有人说话"), 2);
        // Without a box (free-for-all) the line stays on the card.
        let ffa = Battle::new_random_round(4, BattleSettings::default(), None, 2026).unwrap().snapshot();
        let bubbles = draw(&ffa, Some((None, false, &said)));
        assert_eq!((count(&bubbles, "队聊"), count(&bubbles, "红一说")), (0, 1), "{bubbles:?}");
        // Local games pass no team chat: plain grey cells, nothing else.
        assert_eq!(count(&draw(&snap, None), "队聊"), 0);
    }

    #[test]
    fn a_name_with_no_room_after_it_gets_its_own_line_in_the_chat_box() {
        // A 146 px column at 1080p: "Laika1：" leaves no room for text on its line,
        // so the name stands alone, whole, and the message goes below it.
        let mut p = MockPainter::new(400, 400);
        let msgs = [("Laika1".to_owned(), "冲！")];
        let rect = layout::CssRect::new(0.0, 0.0, 146.0, 240.0);
        side_panels::draw_chat_box_face(&mut p, rect, false, 1.0, false, 0xFF0000, "红", &msgs, false);
        assert!(p.text_draws.iter().any(|t| t == "Laika1"), "{:?}", p.text_draws);
        assert!(p.text_draws.iter().any(|t| t == "冲！"), "{:?}", p.text_draws);
        assert!(!p.text_draws.iter().any(|t| t.contains('…')), "{:?}", p.text_draws);
    }

    #[test]
    fn flash_layout_scoreboard_layer_stays_put_during_real_destruction_shake() {
        let links: Vec<_> = (1..8).map(|x| (Cell::new(x-1, 0),Cell::new(x, 0))).collect();
        let maze = Maze::from_passages(8, 1, &links).unwrap();
        let spawn = [2, 3].map(|x| TankPose::new(maze.cell_center(Cell::new(x, 0)).unwrap(), 90.0));
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawn).unwrap();
        let vp = Viewport::compute(712.0,490.0,2.0,2.0).classic();
        let mut painter = MockPainter::new(vp.backing_width, vp.backing_height);
        let mut renderer = SceneRenderer::new(None);
        let options = RenderOptions::default();
        let idle = TankInput::default();
        renderer.render(&mut painter, vp, RenderFrame::still(&battle.snapshot()), &options);
        let hud_rest = painter.layer_offsets[&1];
        let world_rest = painter.layer_offsets[&0];
        battle.step(&[TankInput { fire:true, ..idle }, idle]).unwrap();
        for _ in 0..25 {
            let snap = battle.snapshot();
            renderer.render(&mut painter, vp, RenderFrame::still(&snap), &options);
            assert_eq!(painter.layer_offsets[&1], hud_rest, "HUD inherited game shake");
            if !snap.tanks()[1].alive { break; }
            battle.step(&[idle,idle]).unwrap();
        }
        assert!(!battle.snapshot().tanks()[1].alive);
        assert_ne!(painter.layer_offsets[&0], world_rest, "positive control: world must shake");
    }

    #[test]
    fn shaken_rendered_target_roundtrips_for_live_cannon_rc_reticle_and_between_paints() {
        use crate::mouse::{MouseController, MouseMode};
        use crate::touch::map_client_to_app_css;
        let links: Vec<_> = (1..8).map(|x| (Cell::new(x-1,0), Cell::new(x,0))).collect();
        let maze = Maze::from_passages(8, 1, &links).unwrap();
        let spawn = [2,3,7].map(|x| TankPose::new(maze.cell_center(Cell::new(x,0)).unwrap(), 90.0));
        let initial = Battle::new(maze, BattleSettings::default(), &spawn).unwrap();
        let idle = TankInput::default();
        for dpr in [1.0, 1.25, 2.5] {
            let mut battle = initial.clone();
            let vp = Viewport::compute(712.0, 490.0, dpr, dpr).classic();
            let mut painter = MockPainter::new(vp.backing_width, vp.backing_height);
            let mut renderer = SceneRenderer::new(None);
            let opts = RenderOptions::default();
            renderer.render(&mut painter, vp, RenderFrame::still(&battle.snapshot()), &opts);
            let hud = painter.layer_offsets[&1];
            for t in 0..25 {
                let shot = TankInput { fire: t == 0, ..idle };
                battle.step(&[shot,idle,idle]).unwrap();
                let snap = battle.snapshot();
                renderer.render(&mut painter, vp, RenderFrame::still(&snap), &opts);
                if !snap.tanks()[1].alive { break; }
            }
            let snap = battle.snapshot();
            assert!(!snap.tanks()[1].alive && !snap.frozen());
            // Observe the offset the Painter actually received for the maze, not an injected shake.
            let (dx,dy) = painter.layer_offsets[&0];
            assert_ne!((dx,dy), (0.0,0.0));
            assert_eq!(painter.layer_offsets[&1], hud);
            let tank = snap.tanks()[0].pose.position;
            let pt = Point::new(tank.x + 27.0, tank.y - 39.0);
            let origin = arena_origin(&snap);
            let base = arena_view(&snap, origin).post_concat(vp.stage_to_backing());
            let (x,y) = base.apply((pt.x+origin.x) as f32,(pt.y+origin.y) as f32);
            let px = (x+dx, y+dy);
            let css = (px.0 / dpr, px.1 / dpr);
            let mut mouse = MouseController::new();
            mouse.set_mode(MouseMode::Classic);
            let camera = renderer.input_camera(vp, &snap);
            for rotated in [false, true] {
                let (raw_x,raw_y,w,h) = if rotated {
                    (490.0 - css.1, css.0, 490.0, 712.0)
                } else { (css.0, css.1, 712.0, 490.0) };
                let (cx,cy,_,_) = map_client_to_app_css(raw_x,raw_y,w,h,rotated);
                mouse.on_mouse_down(cx,cy);
                let sample = mouse.sample_human_tick(0, camera, &snap);
                for w in [sample.engine_mouse_aim, sample.engine_remote_aim] {
                    let w = w.unwrap();
                    assert!((w.x-pt.x).hypot(w.y-pt.y) < 0.001);
                }
                let miss = mouse.world_cursor(ArenaCamera::at_rest(vp,&snap)).unwrap();
                assert!((miss.x-pt.x).hypot(miss.y-pt.y) > 0.01, "unshaken inverse must miss");
                let frame = RenderFrame::still(&snap);
                let heading = mouse.live_classic_aim_deg(0, camera, frame, false, true).unwrap();
                assert!((heading-((-39_f64).atan2(27.0).to_degrees()+90.0)).abs() < 0.001);
                mouse.draw_reticle(&mut painter,camera,frame,0,false,None);
                let dot = painter.last_dot.expect("drawn scopeCross center");
                assert!((dot.0-px.0).hypot(dot.1-px.1) < 0.001, "reticle moved under shake");
                mouse.on_mouse_up();
            }
            // Receive a newer tick without a render. The last presented arena must still win.
            let mut changed = false;
            for _ in 0..16 {
                battle.step(&[idle; 3]).unwrap();
                let next = battle.snapshot();
                renderer.update_vfx(&next);
                if renderer.vfx().screen_offset(camera.base.a) != (dx,dy) {
                    let sample = mouse.sample_human_tick(0,renderer.input_camera(vp,&next),&next);
                    let w = sample.engine_mouse_aim.unwrap();
                    assert!((w.x-pt.x).hypot(w.y-pt.y) < 0.001);
                    changed = true;
                    break;
                }
            }
            assert!(changed, "a later physics tick must produce a different shake");
        }
    }

    #[test]
    fn flash_layout_top_wall_hud_clearance_and_exact_mouse_inverse() {
        use crate::mouse::{MouseController, MouseMode};
        for (cols, rows) in [(11, 4), (8, 8), (4, 11)] {
            let m = Maze::from_passages(cols, rows, &[]).unwrap();
            let spawn = [Cell::new(0, 0), Cell::new(cols - 1, rows - 1)]
                .map(|c| TankPose::new(m.cell_center(c).unwrap(), 0.0));
            let snap = Battle::new(m, BattleSettings::default(), &spawn).unwrap().snapshot();
            let origin = arena_origin(&snap);
            for dpr in [1.0, 1.25, 2.5] {
                let vp = Viewport::compute(712.0, 490.0, dpr, dpr).classic();
                let xf = arena_view(&snap, origin).post_concat(vp.stage_to_backing());
                let half_wall = (snap.scale() / 16.0).floor() as f32;
                let (x, top_wall) = xf.apply(origin.x as f32 - half_wall, origin.y as f32 - half_wall);
                assert!((top_wall / dpr - 11.0).abs() < 0.3, "{cols}×{rows} at DPR {dpr}");
                let (right, bottom) = arena_css_edges(&snap, vp);
                assert!((right + x / dpr - 712.0).abs() < 2.1);
                // A fractional DPR rounds the backing height to an integer. Compare the
                // *actual* transformed HUD edge rather than an unrounded CSS constant.
                let hud_top = vp.stage_to_backing().apply(0.0, ARENA_HEIGHT).1 / dpr;
                assert!(bottom <= hud_top + 1e-3, "bottom={bottom} HUD={hud_top}");
                let target = spawn[1].position;
                let (sx, sy) = xf.apply((target.x + origin.x) as f32, (target.y + origin.y) as f32);
                let mut mouse = MouseController::new();
                mouse.set_mode(MouseMode::Classic);
                mouse.on_pointer_move(sx / dpr, sy / dpr, true);
                let w = mouse.world_cursor(ArenaCamera::at_rest(vp, &snap)).unwrap();
                assert!((w.x - target.x).abs() < 0.001 && (w.y - target.y).abs() < 0.001);
            }
        }
    }

    #[test]
    fn maze_fnv1a_hash_distinguishes_same_size_same_wall_count_mazes() {
        let vp = Viewport::from_backing_pixels(1384, 960);
        // Both mazes are 3x2 with exactly 1 internal passage opened (so identical dimensions,
        // identical round_number, and identical wall segment count), differing only in coordinates!
        let maze_a = Maze::from_passages(3, 2, &[(Cell::new(0, 0), Cell::new(1, 0))]).unwrap();
        let maze_b = Maze::from_passages(3, 2, &[(Cell::new(1, 1), Cell::new(2, 1))]).unwrap();
        let spawns_a = [Cell::new(0, 0), Cell::new(2, 1)]
            .map(|c| TankPose::new(maze_a.cell_center(c).unwrap(), 0.0));
        let spawns_b = [Cell::new(0, 0), Cell::new(2, 1)]
            .map(|c| TankPose::new(maze_b.cell_center(c).unwrap(), 0.0));
        let battle_a = Battle::new(maze_a, BattleSettings::default(), &spawns_a).unwrap();
        let battle_b = Battle::new(maze_b, BattleSettings::default(), &spawns_b).unwrap();
        let snap_a = battle_a.snapshot();
        let snap_b = battle_b.snapshot();

        assert_eq!(snap_a.dimensions(), snap_b.dimensions());
        assert_eq!(snap_a.round_number(), snap_b.round_number());
        assert_eq!(snap_a.wall_segments().len(), snap_b.wall_segments().len());
        assert_ne!(
            compute_maze_content_hash(&snap_a, vp),
            compute_maze_content_hash(&snap_b, vp),
            "FNV-1a maze hash must change whenever any wall coordinate changes"
        );

        let mut painter = MockPainter::new(1384, 960);
        let mut renderer = SceneRenderer::new(None);
        let names = ["红队先锋", "莱卡猎犬"];
        let opts = RenderOptions {
            player_names: &names,
            ..RenderOptions::default()
        };
        renderer.render(&mut painter, vp, RenderFrame::still(&snap_a), &opts);
        renderer.render(&mut painter, vp, RenderFrame::still(&snap_a), &opts);
        assert_eq!(painter.layer_rebuilds.get(&0).copied(), Some(1));
        assert!(painter.text_draws.iter().any(|t| t == "红队先锋"));

        // Switching to maze_b immediately invalidates slot 0 even though round & wall count match.
        renderer.render(&mut painter, vp, RenderFrame::still(&snap_b), &opts);
        assert_eq!(painter.layer_rebuilds.get(&0).copied(), Some(2));
        // Meanwhile the 2 overhead nameplate layers (slots 16 and 17) built once and stayed cached!
        assert_eq!(painter.layer_rebuilds.get(&16).copied(), Some(1));
        assert_eq!(painter.layer_rebuilds.get(&17).copied(), Some(1));
    }

    #[test]
    fn eight_player_nameplates_cache_once_and_ordinary_bullets_render_via_owner_coloured_sprites() {
        let vp = Viewport::from_backing_pixels(1384, 960);
        let options = BattleSettings::default().with_crates(Default::default());
        let maze_opts = MazeOptions {
            width: 8,
            height: 5,
            open_dead_ends: true,
        };
        let mut battle =
            Battle::new_configured_round(8, options, Some(maze_opts), 0x4399_8888, true, false)
                .unwrap();

        // Fire ordinary bullets from all 8 tanks on tick 1.
        let fire_all = [TankInput {
            forward: true,
            fire: true,
            ..TankInput::default()
        }; 8];
        battle.step(&fire_all).unwrap();
        let snap1 = battle.snapshot();
        let bullet_count_1 = snap1.bullets().len();
        assert!(bullet_count_1 >= 4, "expected ordinary bullets in flight");

        let mut painter = MockPainter::new(1384, 960);
        let mut renderer = SceneRenderer::new(None);
        let names = [
            "红队先锋",
            "莱卡猎犬",
            "雷霆加特林",
            "死光狙击",
            "护盾重装",
            "追踪导弹",
            "破片风暴",
            "蛮牛冲锋",
        ];
        let render_opts = RenderOptions {
            player_names: &names,
            ..RenderOptions::default()
        };
        // Verify zero-alloc borrowed path for both custom names and 8P default names.
        assert!(matches!(
            render_opts.resolve_name_cow(0, 8),
            Cow::Borrowed("红队先锋")
        ));
        assert!(matches!(
            RenderOptions::default().resolve_name_cow(7, 8),
            Cow::Borrowed("玩家 8")
        ));

        renderer.render(&mut painter, vp, RenderFrame::still(&snap1), &render_opts);
        for id in 0..8u8 {
            assert_eq!(
                painter.layer_rebuilds.get(&(16 + id)).copied(),
                Some(1),
                "slot {} should build once on frame 1",
                16 + id
            );
        }

        // Verify pre-baked owner-coloured bullet sprites were registered and drawn via `draw_sprite`.
        let bullet_sprite_ids: Vec<SpriteId> = painter
            .sprites
            .iter()
            .filter_map(|(&id, &dims)| (dims == (SHOT_TEX_SIZE, SHOT_TEX_SIZE)).then_some(id))
            .collect();
        assert!(
            !bullet_sprite_ids.is_empty(),
            "ordinary bullets must register pre-baked owner-coloured sprites"
        );
        let bullet_sprite_draws_f1 = painter
            .sprite_draw_ids
            .iter()
            .filter(|id| bullet_sprite_ids.contains(id))
            .count();
        assert_eq!(bullet_sprite_draws_f1, bullet_count_1);

        // Render a second interpolated frame on the same snapshot AND a stepped snapshot where tanks moved:
        // overhead nameplate slots 16..=23 must NOT rebuild!
        renderer.render(&mut painter, vp, RenderFrame::still(&snap1), &render_opts);
        let move_only = [TankInput {
            forward: true,
            ..TankInput::default()
        }; 8];
        battle.step(&move_only).unwrap();
        let snap2 = battle.snapshot();
        renderer.render(&mut painter, vp, RenderFrame::still(&snap2), &render_opts);
        for id in 0..8u8 {
            if snap2.tanks()[usize::from(id)].alive {
                assert_eq!(
                    painter.layer_rebuilds.get(&(16 + id)).copied(),
                    Some(1),
                    "slot {} must stay cached at 1 rebuild across tank movement",
                    16 + id
                );
            }
        }

        // A round shot is transparent outside, its own colour inside, and has a thin
        // edge in a darker shade of the same colour, not black (user 12-15).
        let sample = bake_shot_sprite(0xE61919);
        assert_eq!((sample.bitmap.width, sample.bitmap.height), (40, 40));
        assert_eq!(&sample.bitmap.data[0..4], &[0, 0, 0, 0]);
        let center_px = ((20 * 40 + 20) * 4) as usize;
        assert_eq!(&sample.bitmap.data[center_px..center_px + 4], &[0xE6, 0x19, 0x19, 255]);
        let edge_px = ((20 * 40 + 37) * 4) as usize;
        let edge = &sample.bitmap.data[edge_px..edge_px + 4];
        assert!((0x80..0xA0).contains(&edge[0]) && edge[1] < 0x20 && edge[2] < 0x20 && edge[3] > 200, "{edge:?}");
    }

    #[test]
    fn wall_hash_caches_across_120hz_interpolated_frames_and_online_laika_1v1_styles_dark_gray() {
        let vp = Viewport::from_backing_pixels(1384, 960);
        let mut battle = Battle::new_configured_round(
            2,
            BattleSettings::default().with_crates(Default::default()),
            None,
            0x4399_1234,
            false,
            false,
        )
        .unwrap();
        let fire_both = [
            TankInput {
                fire: true,
                ..TankInput::default()
            },
            TankInput {
                fire: true,
                ..TankInput::default()
            },
        ];
        battle.step(&fire_both).unwrap();

        let interp = crate::interpolate::Interpolator::new(&battle);
        let mut painter = MockPainter::new(1384, 960);
        let mut renderer = SceneRenderer::new(None);
        let online_laika_opts = RenderOptions {
            laika_status: None,
            laika_1v1_appearance: true,
            ..RenderOptions::default()
        };

        // 5 interpolated 120Hz sub-frames within tick 1 must compute `hash_wall_segments` ONLY ONCE!
        for alpha in [0.2_f32, 0.4, 0.6, 0.8, 1.0] {
            renderer.render(&mut painter, vp, interp.frame_f32(alpha), &online_laika_opts);
        }
        assert_eq!(renderer.wall_hash_recomputes, 1);
        assert_eq!(painter.layer_rebuilds.get(&0).copied(), Some(1));
        assert_eq!(painter.layer_rebuilds.get(&2).copied(), Some(1));
        assert_eq!(
            TankColors::player_for_snapshot(1, interp.current(), true).body,
            0x262626,
            "online 1v1 ServerLaika (laika_status=None, laika_1v1_appearance=true) must use dark-gray chassis palette"
        );
        assert!(!renderer.shot_sprites.is_empty());

        // Advancing to tick 2 updates `last_wall_sig` (tick 1 -> 2) and recomputes wall hash once while keeping floor & wall layers cached.
        battle.step(&[TankInput::default(); 2]).unwrap();
        let mut interp2 = interp;
        interp2.advance(&battle);
        for alpha in [0.25_f32, 0.5, 0.75, 1.0] {
            renderer.render(&mut painter, vp, interp2.frame_f32(alpha), &online_laika_opts);
        }
        assert_eq!(renderer.wall_hash_recomputes, 2);
        assert_eq!(painter.layer_rebuilds.get(&0).copied(), Some(1));
        assert_eq!(painter.layer_rebuilds.get(&2).copied(), Some(1));
    }
}
