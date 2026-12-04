//! 像素密度自适应的矢量光栅化，所有绘制从只读快照取得状态。

mod hud;
mod overlay;
mod tank;
mod vfx;

use crate::assets::{CrateItem, LaikaPose, Skin, Sprite, Team};
use crate::interpolate::RenderFrame;
use crate::arena_menu::{TriggerButtonCache, UnifiedMenuState};
use crate::menus::{MenuFont, MenuOverlayState, MenuPainter};
#[allow(unused_imports)]
pub use hud::{
    left_sidebar_tank_click, replay_bar_click, replay_bar_timeline_ratio,
    right_sidebar_sandbox_click, ArenaHudInfo, KillFeedEntry, ReplayBarAction, ARENA_SIDEBAR_W,
    ARENA_STAGE_H, ARENA_STAGE_W,
};
#[allow(unused_imports)]
pub use overlay::{infer_tactical_thought, THOUGHT_DECAY_TICKS};
use crate::spectator::{SpectatorCamera, REPLAY_BAR_H};
use crate::theme::VisualTheme;
use hud::{HudCache, HudState};
use std::io;
use tank::TankColors;
use tank_ai::LaikaStatus;
use tank_core::config::{HEIGHTTOBOTTOM, MOVIEHEIGHT, MOVIEWIDTH};
use tank_core::{
    EquipmentSnapshot, Point, ProjectileKind, RenderSnapshot, TankPose, TeamPing, TeamPingKind,
};
use tiny_skia::{
    Color, FillRule, FilterQuality, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap,
    PixmapMut, PixmapPaint, Rect, Stroke, Transform,
};

use vfx::Vfx;

pub const WIDTH: usize = MOVIEWIDTH as usize;
pub const HEIGHT: usize = MOVIEHEIGHT as usize;
const ARENA: f32 = (MOVIEHEIGHT - HEIGHTTOBOTTOM) as f32;
const ARENA_MARGIN: f32 = 10.0;
const PAGE: u32 = 0xFFFFFF;
#[cfg(test)]
const FLOOR: u32 = 0xE6E6E6;
#[cfg(test)]
const WALL: u32 = 0x4D4D4D;
const TRACK: u32 = 0x111111;
const WHITE: u32 = 0xFFFFFF;
const MUTED: u32 = 0x555555;
const PROBE: u32 = 0xAE4717;

fn color(rgb: u32, opacity: u8) -> Color {
    Color::from_rgba8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, opacity)
}

fn paint(rgb: u32, opacity: u8) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(color(rgb, opacity));
    paint.anti_alias = true;
    paint
}

#[derive(PartialEq, Eq)]
struct ArenaKey {
    round: u64,
    dimensions: (u32, u32),
    wall_count: usize,
    walls_hash: u64,
    arena_mode: bool,
    theme_hash: u64,
    scene_size: (u32, u32),
    view_sx: u32,
    view_tx: u32,
    view_ty: u32,
}

fn hash_wall_segments(snapshot: &RenderSnapshot) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for seg in snapshot.wall_segments() {
        let a = seg.start();
        let b = seg.end();
        for v in [a.x.to_bits(), a.y.to_bits(), b.x.to_bits(), b.y.to_bits()] {
            h ^= v;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

pub struct Frame {
    size: (usize, usize),
    scene: Option<Pixmap>,
    static_arena_cache: Option<Pixmap>,
    arena_key: Option<ArenaKey>,
    hud_cache: HudCache,
    menu_font: Option<MenuFont>,
    menu_trigger_cache: TriggerButtonCache,
    sprite_scratch: Vec<u8>,
    skin: Option<Skin>,
    skin_enabled: bool,
    pixels: Vec<u32>,
    vfx: Vfx,
    arena_mode: bool,
    show_trails: bool,
    arena_hud: ArenaHudInfo,
    kill_feed: Vec<KillFeedEntry>,
    camera: SpectatorCamera,
    active_pings: Vec<TeamPing>,
    show_team_pings: bool,
    theme: VisualTheme,
    theme_toast: Option<(String, u16)>,
    super_overlay: bool,
    tank_thoughts: Vec<Option<(String, u16)>>,
    takeover_banner: Option<String>,
    #[cfg(test)]
    arena_redraws: usize,
    pub bench_stats: Option<RenderBenchStats>,
}

#[derive(Default, Clone, Copy)]
pub struct RenderBenchStats {
    pub frames: u64,
    pub bg_copy_ns: u64,
    pub vfx_update_ns: u64,
    pub clouds_ns: u64,
    pub sprites_ns: u64,
    pub shields_ns: u64,
    pub particles_other_ns: u64,
    pub projectiles_ns: u64,
    pub sidebars_ns: u64,
    pub menu_ns: u64,
    pub pack_ns: u64,
    pub cloud_count: u64,
    pub spark_count: u64,
    pub proj_count: u64,
}

impl Frame {
    pub fn new() -> io::Result<Self> {
        let mut frame = Self::with_hud(HudCache::new()?, Skin::discover());
        frame.menu_font = load_menu_font();
        Ok(frame)
    }

    fn with_hud(hud_cache: HudCache, skin: Option<Skin>) -> Self {
        Self {
            size: (0, 0),
            scene: None,
            static_arena_cache: None,
            arena_key: None,
            hud_cache,
            menu_font: None,
            menu_trigger_cache: TriggerButtonCache::default(),
            sprite_scratch: Vec::new(),
            skin_enabled: skin.is_some(),
            skin,
            pixels: Vec::new(),
            vfx: Vfx::default(),
            arena_mode: false,
            show_trails: false,
            arena_hud: ArenaHudInfo::default(),
            kill_feed: Vec::new(),
            camera: SpectatorCamera::default(),
            active_pings: Vec::new(),
            show_team_pings: true,
            theme: VisualTheme::classic_4399(),
            theme_toast: None,
            super_overlay: false,
            tank_thoughts: Vec::new(),
            takeover_banner: None,
            #[cfg(test)]
            arena_redraws: 0,
            bench_stats: None,
        }
    }

    pub fn stage_dims(arena_mode: bool) -> (f32, f32) {
        if arena_mode {
            (ARENA_STAGE_W, ARENA_STAGE_H)
        } else {
            (WIDTH as f32, HEIGHT as f32)
        }
    }

    #[allow(dead_code)]
    pub fn stage_point(window_pos: (f32, f32), size: (usize, usize)) -> Point {
        Self::stage_point_for(window_pos, size, false)
    }

    pub fn stage_point_for(window_pos: (f32, f32), size: (usize, usize), arena_mode: bool) -> Point {
        let (sw, sh) = Self::stage_dims(arena_mode);
        let width = size.0.max(1) as f32;
        let height = size.1.max(1) as f32;
        let scale = (width / sw).min(height / sh);
        let x = (width - sw * scale) / 2.0;
        let y = (height - sh * scale) / 2.0;
        Point::new(
            f64::from((window_pos.0 - x) / scale),
            f64::from((window_pos.1 - y) / scale),
        )
    }

    pub fn size(&self) -> (usize, usize) {
        self.size
    }

    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }

    pub fn toggle_skin(&mut self) {
        if self.skin.is_some() {
            self.skin_enabled = !self.skin_enabled;
        }
    }

    pub fn set_skin_enabled(&mut self, enabled: bool) {
        if self.skin.is_some() {
            self.skin_enabled = enabled;
        }
    }

    pub fn skin_enabled(&self) -> bool {
        self.skin_enabled
    }

    pub fn set_arena_mode(&mut self, enabled: bool) {
        self.arena_mode = enabled;
    }

    pub fn set_show_trails(&mut self, show: bool) {
        self.show_trails = show;
        self.arena_hud.show_trails = show;
    }

    pub fn toggle_trails(&mut self) -> bool {
        self.show_trails = !self.show_trails;
        self.arena_hud.show_trails = self.show_trails;
        self.show_trails
    }

    pub fn set_arena_hud(&mut self, info: ArenaHudInfo) {
        self.arena_hud = info;
        self.arena_hud.show_trails = self.show_trails;
    }

    pub fn push_kill_event(&mut self, killer: Option<usize>, victim: usize, tick: u64) {
        self.kill_feed.push(KillFeedEntry {
            killer,
            victim,
            tick,
        });
        if self.kill_feed.len() > 16 {
            let drain = self.kill_feed.len() - 16;
            self.kill_feed.drain(..drain);
        }
    }

    pub fn clear_kill_feed(&mut self) {
        self.kill_feed.clear();
    }

    pub fn set_kill_feed(&mut self, entries: Vec<KillFeedEntry>) {
        self.kill_feed = entries;
    }

    pub fn set_camera(&mut self, camera: SpectatorCamera) {
        self.camera = camera;
    }

    pub fn set_active_pings(&mut self, pings: &[TeamPing]) {
        self.active_pings.clear();
        self.active_pings.extend_from_slice(pings);
    }

    #[allow(dead_code)]
    pub fn set_show_team_pings(&mut self, show: bool) {
        self.show_team_pings = show;
    }

    #[allow(dead_code)]
    pub fn show_team_pings(&self) -> bool {
        self.show_team_pings
    }

    pub fn set_theme(&mut self, theme: VisualTheme) {
        self.theme = theme;
    }

    pub fn set_theme_with_toast(&mut self, theme: VisualTheme) {
        let label = format!("主题: {} (F6 切换)", theme.name);
        self.theme = theme;
        self.theme_toast = Some((label, 120));
    }

    #[allow(dead_code)]
    pub fn theme(&self) -> &VisualTheme {
        &self.theme
    }

    pub fn set_super_overlay(&mut self, enabled: bool) {
        self.super_overlay = enabled;
    }

    pub fn super_overlay(&self) -> bool {
        self.super_overlay
    }

    pub fn set_takeover_banner(&mut self, banner: Option<String>) {
        self.takeover_banner = banner;
    }

    #[allow(dead_code)]
    pub fn set_tank_thoughts(&mut self, thoughts: Vec<Option<(String, u16)>>) {
        self.tank_thoughts = thoughts;
    }

    pub fn push_tank_thought(&mut self, slot: usize, text: impl Into<String>) {
        if self.tank_thoughts.len() <= slot {
            self.tank_thoughts.resize(slot + 1, None);
        }
        let next = text.into();
        if let Some(Some((cur, ttl))) = self.tank_thoughts.get_mut(slot) {
            if *cur == next {
                *ttl = (*ttl).max(THOUGHT_DECAY_TICKS / 2);
                return;
            }
        }
        self.tank_thoughts[slot] = Some((next, THOUGHT_DECAY_TICKS));
    }

    pub fn decay_tank_thoughts(&mut self) {
        for slot in &mut self.tank_thoughts {
            if let Some((_, ttl)) = slot {
                if *ttl <= 1 {
                    *slot = None;
                } else {
                    *ttl -= 1;
                }
            }
        }
    }

    pub fn tick_toasts(&mut self) {
        if let Some((_, ttl)) = self.theme_toast.as_mut() {
            if *ttl <= 1 {
                self.theme_toast = None;
            } else {
                *ttl -= 1;
            }
        }
    }

    pub fn save_png(&self, path: &std::path::Path) -> io::Result<()> {
        let Some(scene) = &self.scene else {
            return Err(io::Error::other("尚无已渲染帧可导出 PNG"));
        };
        scene
            .save_png(path)
            .map_err(|e| io::Error::other(format!("保存 PNG 失败: {e}")))
    }

    /// 将窗口像素坐标反投影为竞技场世界坐标（供人类专属鼠标操控模式使用）。
    pub fn world_point(
        snapshot: &RenderSnapshot,
        window_pos: (f32, f32),
        size: (usize, usize),
        arena_mode: bool,
    ) -> Point {
        let stage = Self::stage_point_for(window_pos, size, arena_mode);
        let origin = arena_origin_for(snapshot, arena_mode);
        let view = arena_view_for(snapshot, origin, arena_mode);
        let inv = view.invert().unwrap_or_default();
        let mut pt = tiny_skia::Point::from_xy(stage.x as f32, stage.y as f32);
        inv.map_point(&mut pt);
        Point::new(f64::from(pt.x) - origin.x, f64::from(pt.y) - origin.y)
    }

    #[allow(dead_code)]
    pub fn draw(
        &mut self,
        frame: RenderFrame<'_>,
        show_probes: bool,
        laika: Option<LaikaStatus>,
        size: (usize, usize),
    ) -> io::Result<()> {
        self.draw_with_menu(frame, show_probes, laika, None, size)
    }

    pub fn draw_with_menu(
        &mut self,
        frame: RenderFrame<'_>,
        show_probes: bool,
        laika: Option<LaikaStatus>,
        menu: Option<&MenuOverlayState>,
        size: (usize, usize),
    ) -> io::Result<()> {
        self.render_scene_only(frame, show_probes, laika, menu, size)?;
        self.pack_pixels(size);
        Ok(())
    }

    fn render_scene_only(
        &mut self,
        frame: RenderFrame<'_>,
        show_probes: bool,
        laika: Option<LaikaStatus>,
        menu: Option<&MenuOverlayState>,
        size: (usize, usize),
    ) -> io::Result<()> {
        let snapshot = frame.snapshot;
        let (sw, sh) = Self::stage_dims(self.arena_mode);
        let (width, height) = (size.0 as u32, size.1 as u32);
        let scale = (width as f32 / sw).min(height as f32 / sh);
        let x = (width as f32 - sw * scale) / 2.0;
        let y = (height as f32 - sh * scale) / 2.0;
        let transform = Transform::from_row(scale, 0.0, 0.0, scale, x, y);
        let scene = pixmap(&mut self.scene, width, height)?;
        let origin = arena_origin_for(snapshot, self.arena_mode);
        let base_view = arena_view_for(snapshot, origin, self.arena_mode);
        let reserve_bottom_bar = self.arena_mode && self.arena_hud.replay_bar.is_some();
        let (effective_view, minimap_norm) = if self.arena_mode {
            self.camera
                .apply_view(snapshot, origin, base_view, reserve_bottom_bar)
        } else {
            (base_view, [0.0, 0.0, 1.0, 1.0])
        };
        let arena_transform = effective_view.post_concat(transform);
        let arena_key = ArenaKey {
            round: snapshot.round_number(),
            dimensions: snapshot.dimensions(),
            wall_count: snapshot.wall_segments().len(),
            walls_hash: hash_wall_segments(snapshot),
            arena_mode: self.arena_mode,
            theme_hash: self.theme.cache_hash(),
            scene_size: (width, height),
            view_sx: arena_transform.sx.to_bits(),
            view_tx: arena_transform.tx.to_bits(),
            view_ty: arena_transform.ty.to_bits(),
        };
        let bg_rgb = if self.arena_mode {
            self.theme.arena_bg
        } else {
            self.theme.page_bg
        };
        let background = pixmap(&mut self.static_arena_cache, width, height)?;
        if self.arena_key.as_ref() != Some(&arena_key) {
            background.fill(color(bg_rgb, 255));
            Canvas {
                scene: background,
                transform: arena_transform,
            }
            .draw_arena(snapshot, origin, &self.theme);
            self.arena_key = Some(arena_key);
            #[cfg(test)]
            {
                self.arena_redraws += 1;
            }
        }
        let t_vfx0 = self.bench_stats.as_ref().map(|_| std::time::Instant::now());
        self.vfx.update(snapshot);
        if let (Some(t0), Some(st)) = (t_vfx0, self.bench_stats.as_mut()) {
            st.vfx_update_ns += t0.elapsed().as_nanos() as u64;
        }
        let t_bg0 = self.bench_stats.as_ref().map(|_| std::time::Instant::now());
        let (dx, dy) = self.vfx.screen_offset(arena_transform.sx);
        if (dx, dy) == (0, 0) {
            scene.data_mut().copy_from_slice(background.data());
        } else {
            blit_shifted_opaque(scene, background, dx, dy, color(bg_rgb, 255));
        }
        if let (Some(t0), Some(st)) = (t_bg0, self.bench_stats.as_mut()) {
            st.bg_copy_ns += t0.elapsed().as_nanos() as u64;
        }
        let world_transform = arena_transform.post_translate(dx as f32, dy as f32);
        let active_skin = self.skin.as_ref().filter(|_| self.skin_enabled);
        Canvas {
            scene,
            transform: world_transform,
        }
        .draw_scene(
            &mut self.vfx,
            &mut self.sprite_scratch,
            self.bench_stats.as_mut(),
            frame,
            origin,
            show_probes,
            laika.is_some(),
            active_skin,
            self.arena_mode,
            self.show_trails,
            &self.theme,
            self.super_overlay,
        );
        let t_hud0 = self.bench_stats.as_ref().map(|_| std::time::Instant::now());
        if self.arena_mode {
            if self.show_team_pings && self.camera.show_pings && !self.active_pings.is_empty() {
                draw_team_pings(
                    scene,
                    world_transform,
                    transform,
                    &self.hud_cache,
                    snapshot,
                    origin,
                    &self.active_pings,
                );
            }
            if self.camera.show_labels {
                draw_tank_labels(
                    scene,
                    world_transform,
                    transform,
                    &self.hud_cache,
                    frame,
                    origin,
                    &self.arena_hud.bot_names,
                    self.camera.zoom,
                );
            }
            if self.camera.is_zoomed() {
                draw_minimap(
                    scene,
                    transform,
                    snapshot,
                    minimap_norm,
                    self.camera.follow_tank,
                    reserve_bottom_bar,
                );
            }
            self.hud_cache.draw_arena_sidebars(
                scene,
                transform,
                snapshot,
                &self.arena_hud,
                &self.kill_feed,
                &self.theme,
            )?;
        } else {
            self.hud_cache.composite(
                scene,
                transform,
                HudState::new(
                    snapshot,
                    show_probes,
                    laika,
                    self.skin.as_ref().map(|_| self.skin_enabled),
                ),
                active_skin,
            )?;
        }
        if self.super_overlay || self.takeover_banner.is_some() || self.theme_toast.is_some() {
            overlay::draw_super_overlay_stage_ui(
                scene,
                world_transform,
                transform,
                &self.hud_cache,
                frame,
                origin,
                self.super_overlay,
                &self.tank_thoughts,
                self.takeover_banner.as_deref(),
                self.theme_toast.as_ref().map(|(s, _)| s.as_str()),
                self.arena_mode,
            );
        }
        if let (Some(t0), Some(st)) = (t_hud0, self.bench_stats.as_mut()) {
            st.sidebars_ns += t0.elapsed().as_nanos() as u64;
        }
        if laika.is_some() && snapshot.tanks().len() == 2 {
            if let Some(skin) = active_skin {
                Canvas { scene, transform }.draw_laika_portrait(snapshot, skin);
            }
        }
        if let (Some(menu), Some(font)) = (menu, self.menu_font.as_ref()) {
            MenuPainter::new(scene, font, world_transform).draw_name_tags(
                menu,
                snapshot,
                origin,
                |id| {
                    snapshot
                        .tanks()
                        .iter()
                        .find(|tank| tank.id == id)
                        .map(|tank| frame.tank_pose(id, tank.pose).position)
                },
            );
            let mut painter = MenuPainter::new(scene, font, transform);
            painter.draw_round_summary(menu, snapshot);
            if menu.pauses_battle() {
                painter.draw_settings_gear(menu);
            }
            painter.draw_mode_menu(menu);
            painter.draw_settings_panel(menu);
        }

        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_with_unified_menu(
        &mut self,
        frame: RenderFrame<'_>,
        show_probes: bool,
        laika: Option<LaikaStatus>,
        menu: Option<&MenuOverlayState>,
        unified: &UnifiedMenuState,
        player_keys: &[[minifb::Key; 5]; 3],
        size: (usize, usize),
    ) -> io::Result<()> {
        self.render_scene_only(frame, show_probes, laika, menu, size)?;
        let (sw, sh) = Self::stage_dims(self.arena_mode);
        let (width, height) = (size.0 as u32, size.1 as u32);
        let scale = (width as f32 / sw).min(height as f32 / sh);
        let x = (width as f32 - sw * scale) / 2.0;
        let y = (height as f32 - sh * scale) / 2.0;
        let transform = Transform::from_row(scale, 0.0, 0.0, scale, x, y);
        let t_menu0 = self.bench_stats.as_ref().map(|_| std::time::Instant::now());
        if let (Some(scene), Some(font)) = (self.scene.as_mut(), self.menu_font.as_ref()) {
            unified.draw_cached(
                scene,
                font,
                transform,
                sw,
                sh,
                player_keys,
                &mut self.menu_trigger_cache,
            );
        }
        if let (Some(t0), Some(st)) = (t_menu0, self.bench_stats.as_mut()) {
            st.menu_ns += t0.elapsed().as_nanos() as u64;
        }
        let t_pack0 = self.bench_stats.as_ref().map(|_| std::time::Instant::now());
        self.pack_pixels(size);
        if let (Some(t0), Some(st)) = (t_pack0, self.bench_stats.as_mut()) {
            st.pack_ns += t0.elapsed().as_nanos() as u64;
            st.frames += 1;
        }
        Ok(())
    }

    fn pack_pixels(&mut self, size: (usize, usize)) {
        let Some(scene) = self.scene.as_ref() else {
            return;
        };
        let len = scene.pixels().len();
        if self.pixels.len() != len {
            self.pixels.resize(len, 0);
        }
        let (colors, []) = scene.data().as_chunks::<4>() else {
            unreachable!("an RGBA pixmap has four bytes per pixel");
        };
        for (pixel, rgba) in self.pixels.iter_mut().zip(colors) {
            // tiny-skia stores RGBA bytes ([R, G, B, A]); minifb expects 0x00RRGGBB.
            // Branchless u32 shuffle allows LLVM to auto-vectorize 8 pixels/iter on AVX2.
            let v = u32::from_le_bytes(*rgba);
            *pixel = ((v & 0x0000_00FF) << 16) | (v & 0x0000_FF00) | ((v & 0x00FF_0000) >> 16);
        }
        self.size = size;
    }
}

fn load_menu_font() -> Option<MenuFont> {
    let mut candidates = Vec::new();
    if let Some(windows) = std::env::var_os("WINDIR") {
        let fonts = std::path::PathBuf::from(windows).join("Fonts");
        candidates.extend(["msyhbd.ttc", "msyh.ttc", "simhei.ttf"].map(|name| fonts.join(name)));
    }
    candidates.extend([
        std::path::PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc"),
        std::path::PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
        std::path::PathBuf::from("/System/Library/Fonts/PingFang.ttc"),
    ]);
    candidates.into_iter().find_map(|path| {
        let data = std::fs::read(path).ok()?;
        let face = ttf_parser::Face::parse(&data, 0).ok()?;
        MenuFont::from_face(&face)
    })
}

fn blit_shifted_opaque(dst: &mut Pixmap, src: &Pixmap, dx: i32, dy: i32, fill: Color) {
    let w = dst.width() as i32;
    let h = dst.height() as i32;
    if dx.abs() >= w || dy.abs() >= h {
        dst.fill(fill);
        return;
    }
    let px = fill.premultiply().to_color_u8();
    let fill_bytes = [px.red(), px.green(), px.blue(), px.alpha()];
    let w_usize = w as usize;
    let stride = w_usize * 4;
    let dst_data = dst.data_mut();
    let src_data = src.data();

    let (src_x0, dst_x0, copy_w) = if dx >= 0 {
        (0usize, dx as usize, (w - dx) as usize)
    } else {
        ((-dx) as usize, 0usize, (w + dx) as usize)
    };
    let copy_bytes = copy_w * 4;
    let (src_y0, dst_y0, copy_h) = if dy >= 0 {
        (0usize, dy as usize, (h - dy) as usize)
    } else {
        ((-dy) as usize, 0usize, (h + dy) as usize)
    };

    let fill_row = |row_slice: &mut [u8]| {
        let (chunks, []) = row_slice.as_chunks_mut::<4>() else {
            unreachable!("row slice is a multiple of 4 bytes");
        };
        chunks.fill(fill_bytes);
    };

    for row in 0..dst_y0 {
        fill_row(&mut dst_data[row * stride..(row + 1) * stride]);
    }
    for row in (dst_y0 + copy_h)..(h as usize) {
        fill_row(&mut dst_data[row * stride..(row + 1) * stride]);
    }
    for i in 0..copy_h {
        let d_row = (dst_y0 + i) * stride;
        let s_row = (src_y0 + i) * stride;
        if dst_x0 > 0 {
            fill_row(&mut dst_data[d_row..d_row + dst_x0 * 4]);
        }
        let d_off = d_row + dst_x0 * 4;
        let s_off = s_row + src_x0 * 4;
        dst_data[d_off..d_off + copy_bytes]
            .copy_from_slice(&src_data[s_off..s_off + copy_bytes]);
        let right_start = d_off + copy_bytes;
        let row_end = d_row + stride;
        if right_start < row_end {
            fill_row(&mut dst_data[right_start..row_end]);
        }
    }
}

fn pixmap(slot: &mut Option<Pixmap>, width: u32, height: u32) -> io::Result<&mut Pixmap> {
    if slot
        .as_ref()
        .is_none_or(|image| image.width() != width || image.height() != height)
    {
        let image =
            Pixmap::new(width, height).ok_or_else(|| io::Error::other("无法分配矢量渲染缓冲区"))?;
        *slot = Some(image);
    }
    slot.as_mut()
        .ok_or_else(|| io::Error::other("无法分配矢量渲染缓冲区"))
}



#[cfg(test)]
fn arena_origin(snapshot: &RenderSnapshot) -> Point {
    arena_origin_for(snapshot, false)
}

#[cfg(test)]
fn arena_view(snapshot: &RenderSnapshot, origin: Point) -> Transform {
    arena_view_for(snapshot, origin, false)
}

fn arena_origin_for(snapshot: &RenderSnapshot, arena_mode: bool) -> Point {
    let (width, height) = snapshot.dimensions();
    let maze_w = (f64::from(width) * snapshot.scale()).floor();
    let maze_h = (f64::from(height) * snapshot.scale()).floor();
    if arena_mode {
        // 居中在左右侧边栏之间的全高区域 [ARENA_SIDEBAR_W .. ARENA_SIDEBAR_W + WIDTH] x [0 .. ARENA_STAGE_H]
        Point::new(
            f64::from(ARENA_SIDEBAR_W) + (WIDTH as f64 - maze_w) / 2.0,
            (f64::from(ARENA_STAGE_H) - maze_h) / 2.0,
        )
    } else {
        Point::new(
            (WIDTH as f64 - maze_w) / 2.0,
            (f64::from(ARENA) - maze_h) / 2.0,
        )
    }
}

fn arena_view_for(snapshot: &RenderSnapshot, origin: Point, arena_mode: bool) -> Transform {
    let border = ((snapshot.scale() / 16.0).floor() + 1.0) as f32;
    if arena_mode {
        let (gw, gh) = snapshot.dimensions();
        let maze_w = (f64::from(gw) * snapshot.scale()).floor() as f32 + 2.0 * border;
        let maze_h = (f64::from(gh) * snapshot.scale()).floor() as f32 + 2.0 * border;
        let avail_w = WIDTH as f32 - 16.0;
        let avail_h = ARENA_STAGE_H - 16.0;
        // 允许放大填满全高竞技场视野，彻底解决大地图坦克显小的问题！
        let scale = (avail_w / maze_w).min(avail_h / maze_h);
        let cx = ARENA_SIDEBAR_W + WIDTH as f32 / 2.0;
        let cy = ARENA_STAGE_H / 2.0;
        Transform::from_scale(scale, scale)
            .post_translate(cx * (1.0 - scale), cy * (1.0 - scale))
    } else {
        let width = WIDTH as f32 - 2.0 * (origin.x as f32 - border);
        let height = ARENA - 2.0 * (origin.y as f32 - border);
        let scale = ((WIDTH as f32 - 2.0 * ARENA_MARGIN) / width)
            .min((ARENA - 2.0 * ARENA_MARGIN) / height)
            .min(1.0);
        Transform::from_scale(scale, scale).post_translate(
            WIDTH as f32 * (1.0 - scale) / 2.0,
            ARENA * (1.0 - scale) / 2.0,
        )
    }
}

fn translated(p: Point, origin: Point) -> Point {
    Point::new(p.x + origin.x, p.y + origin.y)
}

fn local(center: Point, angle: f64, scale: f64, x: f64, y: f64) -> Point {
    let (sin, cos) = angle.to_radians().sin_cos();
    Point::new(
        center.x + scale * (cos * x - sin * y),
        center.y + scale * (sin * x + cos * y),
    )
}

fn add_line(path: &mut PathBuilder, from: Point, to: Point) {
    path.move_to(from.x as f32, from.y as f32);
    path.line_to(to.x as f32, to.y as f32);
}

fn polyline(points: &[Point], closed: bool) -> Option<Path> {
    let (start, rest) = points.split_first()?;
    let mut path = PathBuilder::new();
    path.move_to(start.x as f32, start.y as f32);
    for point in rest {
        path.line_to(point.x as f32, point.y as f32);
    }
    if closed {
        path.close();
    }
    path.finish()
}

struct Canvas<'a> {
    scene: &'a mut Pixmap,
    transform: Transform,
}

impl Canvas<'_> {
    fn sprite(
        &mut self,
        sprite: &Sprite,
        pose: TankPose,
        scale: f64,
        opacity: f64,
        scratch: &mut Vec<u8>,
    ) {
        let sprite_transform = sprite.transform(
            scale as f32,
            pose.angle_deg as f32,
            pose.position.x as f32,
            pose.position.y as f32,
        );
        let transform = self.transform.pre_concat(sprite_transform);
        let paint = PixmapPaint {
            quality: FilterQuality::Bilinear,
            opacity: opacity as f32,
            ..PixmapPaint::default()
        };
        if transform.sx.hypot(transform.ky) < 1.0 {
            let Some(bounds) = Rect::from_xywh(
                0.0,
                0.0,
                sprite.image.width() as f32,
                sprite.image.height() as f32,
            )
            .and_then(|bounds| bounds.transform(transform)) else {
                return;
            };
            let clip = |edge: f32, limit: u32| edge.clamp(0.0, limit as f32) as u32;
            let left = clip(bounds.left().floor(), self.scene.width());
            let top = clip(bounds.top().floor(), self.scene.height());
            let right = clip(bounds.right().ceil(), self.scene.width());
            let bottom = clip(bounds.bottom().ceil(), self.scene.height());
            if left == right || top == bottom {
                return;
            }
            let lw = 2 * (right - left);
            let lh = 2 * (bottom - top);
            let bytes = (lw as usize).saturating_mul(lh as usize).saturating_mul(4);
            if scratch.len() < bytes {
                scratch.resize(bytes, 0);
            }
            scratch[..bytes].fill(0);
            if let Some(mut layer) = PixmapMut::from_bytes(&mut scratch[..bytes], lw, lh) {
                layer.draw_pixmap(
                    0,
                    0,
                    sprite.image.as_ref(),
                    &PixmapPaint {
                        opacity: 1.0,
                        quality: FilterQuality::Nearest,
                        ..paint
                    },
                    transform
                        .post_translate(-(left as f32), -(top as f32))
                        .post_scale(2.0, 2.0),
                    None,
                );
                // At half scale, bilinear taps average each 2×2 block in premultiplied RGBA.
                self.scene.draw_pixmap(
                    0,
                    0,
                    layer.as_ref(),
                    &paint,
                    Transform::from_scale(0.5, 0.5).post_translate(left as f32, top as f32),
                    None,
                );
                return;
            }
        }
        self.scene
            .draw_pixmap(0, 0, sprite.image.as_ref(), &paint, transform, None);
    }

    fn draw_laika_portrait(&mut self, snapshot: &RenderSnapshot, skin: &Skin) {
        // 4399 原版在 1P 对战 Laika 时把立绘锚定在底栏右侧并向左朝向（_xscale = -40%），
        // 表情遵循 02_main_loop_and_maze.as L2103-L2110：Laika 被击毁时 growl，对手被击毁时 scoff。
        let pose = laika_expression(snapshot);
        let Some(sprite) = skin.laika(pose).or_else(|| skin.laika(LaikaPose::Idle)) else {
            return;
        };
        let scale = 0.30_f32;
        let x = WIDTH as f32 - 15.0 - 34.0;
        let y = ARENA + 6.0;
        // 水平镜像（左朝向）：围绕立绘原点做 (-scale, scale) 缩放。
        let sprite_transform = Transform::from_scale(-scale, scale)
            .post_translate(x, y)
            .pre_concat(sprite.transform(1.0, 0.0, 0.0, 0.0));
        let transform = self.transform.pre_concat(sprite_transform);
        let paint = PixmapPaint {
            quality: FilterQuality::Bilinear,
            opacity: 1.0,
            ..PixmapPaint::default()
        };
        self.scene
            .draw_pixmap(0, 0, sprite.image.as_ref(), &paint, transform, None);
    }

    fn fill(&mut self, path: &Path, rgb: u32, opacity: u8) {
        self.scene.fill_path(
            path,
            &paint(rgb, opacity),
            FillRule::Winding,
            self.transform,
            None,
        );
    }

    fn stroke(&mut self, path: &Path, rgb: u32, opacity: u8, style: &Stroke) {
        self.scene
            .stroke_path(path, &paint(rgb, opacity), style, self.transform, None);
    }

    fn rectangle(&mut self, x: f32, y: f32, w: f32, h: f32, rgb: u32) {
        if let Some(rect) = Rect::from_xywh(x, y, w, h) {
            self.scene
                .fill_rect(rect, &paint(rgb, 255), self.transform, None);
        }
    }

    fn circle(&mut self, point: Point, radius: f64, rgb: u32, opacity: u8) {
        if let Some(path) = PathBuilder::from_circle(point.x as f32, point.y as f32, radius as f32)
        {
            self.fill(&path, rgb, opacity);
        }
    }

    fn ring(&mut self, point: Point, radius: f64, rgb: u32, opacity: u8, width: f64) {
        if let Some(path) = PathBuilder::from_circle(point.x as f32, point.y as f32, radius as f32)
        {
            self.stroke(
                &path,
                rgb,
                opacity,
                &Stroke {
                    width: width as f32,
                    ..Stroke::default()
                },
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn mines(
        &mut self,
        vfx: &Vfx,
        scratch: &mut Vec<u8>,
        snapshot: &RenderSnapshot,
        origin: Point,
        show_probes: bool,
        laika: bool,
        skin: Option<&Skin>,
        arena_mode: bool,
    ) {
        let unit = snapshot.scale() / 50.0;
        for (index, mine) in snapshot.mines().iter().enumerate() {
            let center = translated(mine.position, origin);
            if show_probes {
                self.ring(center, mine.trigger_radius, PROBE, 175, unit);
                if mine.opacity == 0.0 {
                    self.circle(center, 1.3 * unit, PROBE, 205);
                }
            }
            if mine.opacity == 0.0 {
                continue;
            }
            let active_ticks = vfx.mine_active_ticks(index, snapshot);
            let lit = active_ticks.is_some_and(|ticks| ticks % 20 < 10);
            let team_color = TankColors::for_tank(snapshot, mine.owner, laika, arena_mode).energy;
            self.mine_warning(mine, center, unit, team_color);
            if let Some(sprite) = skin.and_then(|skin| {
                let team = Team::for_tank(snapshot, mine.owner, laika, arena_mode);
                match active_ticks {
                    Some(ticks) => skin.mine_blink(ticks, team),
                    None => skin.mine(false, team),
                }
            }) {
                self.sprite(
                    sprite,
                    TankPose::new(center, mine.angle_deg),
                    unit * 0.25,
                    mine.opacity,
                    scratch,
                );
                continue;
            }
            let color = if lit { team_color } else { 0x343339 };
            let opacity = (255.0 * mine.opacity) as u8;
            let transform = |(x, y)| local(center, mine.angle_deg, unit, x, y);
            self.silhouette(
                &[
                    (-4.5, -3.5),
                    (4.5, -3.5),
                    (6.0, -1.0),
                    (5.0, 3.5),
                    (2.0, 4.5),
                    (-2.0, 4.5),
                    (-5.0, 3.5),
                    (-6.0, -1.0),
                ]
                .map(transform),
                color,
                opacity,
                unit as f32,
            );
            let light = if lit { team_color } else { 0x898991 };
            self.circle(center, 1.6 * unit, light, opacity);
        }
    }

    fn silhouette(&mut self, points: &[Point], rgb: u32, opacity: u8, edge: f32) {
        if let Some(path) = polyline(points, true) {
            self.fill(&path, rgb, opacity);
            if edge > 0.0 {
                self.stroke(
                    &path,
                    TRACK,
                    opacity,
                    &Stroke {
                        width: edge,
                        line_join: LineJoin::Round,
                        ..Stroke::default()
                    },
                );
            }
        }
    }

    fn draw_arena(&mut self, snapshot: &RenderSnapshot, origin: Point, theme: &VisualTheme) {
        let (width, height) = snapshot.dimensions();
        let scale = snapshot.scale();
        let width = (f64::from(width) * scale).floor() as f32;
        let height = (f64::from(height) * scale).floor() as f32;
        let (x, y) = (origin.x as f32, origin.y as f32);
        let half_wall = (scale / 16.0).floor() as f32;
        let border = half_wall + 1.0;
        // The current maze grid is rectangular and every cell has a floor.
        self.rectangle(
            x - border,
            y - border,
            width + 2.0 * border,
            height + 2.0 * border,
            theme.wall_border,
        );
        self.rectangle(x, y, width, height, theme.floor);
        self.draw_theme_grid(snapshot, origin, theme);
        let mut walls = PathBuilder::new();
        let snap = |point: Point| translated(Point::new(point.x.floor(), point.y.floor()), origin);
        for wall in snapshot.wall_segments() {
            add_line(&mut walls, snap(wall.start()), snap(wall.end()));
        }
        if let Some(path) = walls.finish() {
            if let Some(glow_rgb) = theme.wall_glow {
                if theme.wall_glow_alpha > 0 {
                    self.stroke(
                        &path,
                        glow_rgb,
                        theme.wall_glow_alpha / 3,
                        &Stroke {
                            width: 2.0 * half_wall + 4.5,
                            line_cap: LineCap::Square,
                            ..Stroke::default()
                        },
                    );
                    self.stroke(
                        &path,
                        glow_rgb,
                        theme.wall_glow_alpha,
                        &Stroke {
                            width: 2.0 * half_wall + 2.0,
                            line_cap: LineCap::Square,
                            ..Stroke::default()
                        },
                    );
                }
            }
            self.stroke(
                &path,
                theme.wall,
                255,
                &Stroke {
                    width: 2.0 * half_wall,
                    line_cap: LineCap::Square,
                    ..Stroke::default()
                },
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_scene(
        &mut self,
        vfx: &mut Vfx,
        scratch: &mut Vec<u8>,
        mut bench: Option<&mut RenderBenchStats>,
        frame: RenderFrame<'_>,
        origin: Point,
        show_probes: bool,
        laika: bool,
        skin: Option<&Skin>,
        arena_mode: bool,
        show_trails: bool,
        theme: &VisualTheme,
        super_overlay: bool,
    ) {
        let snapshot = frame.snapshot;
        let unit = snapshot.scale() / 50.0;
        let t0 = bench.as_ref().map(|_| std::time::Instant::now());
        vfx.draw_clouds(self, snapshot, origin, true, laika, arena_mode);
        if super_overlay {
            self.draw_danger_heatmap(snapshot, origin);
        }
        if let (Some(t0), Some(st)) = (t0, bench.as_deref_mut()) {
            st.clouds_ns += t0.elapsed().as_nanos() as u64;
            st.cloud_count += vfx.cloud_count() as u64;
            st.spark_count += vfx.spark_count() as u64;
            st.proj_count += snapshot.projectiles().len() as u64;
        }
        let t_spr = bench.as_ref().map(|_| std::time::Instant::now());
        for (index, item) in snapshot.crates().iter().enumerate() {
            let scale = frame.crate_scale(item);
            if scale <= 0.0 {
                continue;
            }
            let center = translated(item.position, origin);
            if let Some(sprite) = skin.and_then(|skin| {
                snapshot
                    .crate_weapon(index)
                    .and_then(|weapon| skin.crate_face(CrateItem::Weapon(weapon)))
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
                self.sprite(sprite, TankPose::new(center, item.angle_deg), scale, 1.0, scratch);
                continue;
            }
            let t = |(x, y)| local(center, item.angle_deg, scale, x, y);
            self.silhouette(
                &[(-10.0, -10.0), (10.0, -10.0), (10.0, 10.0), (-10.0, 10.0)].map(t),
                0xC9974E,
                255,
                1.2,
            );
            let mut slats = PathBuilder::new();
            for y in [-4.0, 3.0] {
                add_line(&mut slats, t((-9.0, y)), t((9.0, y)));
            }
            if let Some(path) = slats.finish() {
                self.stroke(
                    &path,
                    0x825627,
                    255,
                    &Stroke {
                        width: scale as f32,
                        ..Stroke::default()
                    },
                );
            }
            self.silhouette(
                &[(-9.0, 6.0), (6.0, -9.0), (9.0, -6.0), (-6.0, 9.0)].map(t),
                0xE2B775,
                255,
                (scale * 0.85) as f32,
            );
        }

        self.draw_airdrops(snapshot, origin, theme);

        if show_trails {
            vfx.draw_trails(self, snapshot, origin, unit, laika, arena_mode);
        }
        self.aimers(frame, origin, laika, arena_mode);
        if super_overlay {
            self.draw_bounce_trajectories(frame, origin, laika, arena_mode, theme);
        }
        self.toro_trails(snapshot, origin, laika, arena_mode);
        let multi_life = snapshot
            .tanks()
            .iter()
            .any(|t| t.lives > 1 || t.respawn_delay > 0);
        for tank in snapshot.tanks().iter().filter(|tank| tank.alive) {
            let pose = frame.tank_pose(tank.id, tank.pose);
            let center = translated(pose.position, origin);
            let base_colors = TankColors::for_tank(snapshot, tank.id, laika, arena_mode);
            let colors = if theme.tank_accent_boost {
                base_colors.boosted()
            } else {
                base_colors
            };
            if theme.tank_ring_glow {
                self.ring(center, 15.5 * unit, colors.energy, 145, (1.8 * unit).max(1.2));
            }
            let toro_phase = snapshot
                .equipment()
                .iter()
                .find_map(|equipment| match equipment {
                    &EquipmentSnapshot::ElToro { owner, phase, .. } if owner == tank.id => {
                        Some(phase)
                    }
                    _ => None,
                });
            let toro = toro_phase.is_some();
            let team = Team::for_tank(snapshot, tank.id, laika, arena_mode);
            let invuln_opacity = if tank.invuln_ticks > 0 && (tank.invuln_ticks / 2) % 2 == 0 {
                0.62
            } else {
                1.0
            };
            if let Some(sprites) = skin.and_then(|skin| {
                let [hull, turret] = skin.tank(tank.weapon, toro, team)?;
                let turret = if toro {
                    turret
                } else {
                    let age = vfx.shot_age(snapshot, tank.id, tank.weapon);
                    tank::turret_variant(snapshot, tank, age)
                        .and_then(|name| skin.turret_variant(name, team))
                        .unwrap_or(turret)
                };
                Some([hull, turret])
            }) {
                let pose = TankPose::new(center, pose.angle_deg);
                for sprite in sprites {
                    self.sprite(sprite, pose, tank.tank_scale, invuln_opacity, scratch);
                }
            } else {
                self.tank(
                    center,
                    pose.angle_deg,
                    tank.tank_scale,
                    tank.weapon,
                    colors,
                );
                if toro {
                    self.toro_horns(center, pose.angle_deg, unit, 255);
                }
            }
            if let Some(phase) = toro_phase {
                self.toro_highlight(center, pose.angle_deg, unit, phase);
            }
            if tank.invuln_ticks > 0 {
                self.draw_invuln_ring(center, unit, tank.invuln_ticks, snapshot.tick(), theme);
            }
            if multi_life {
                self.draw_tank_life_pips(center, unit, tank.lives);
            }
        }
        self.remote_waves(frame, origin, laika, arena_mode);
        self.death_rays(vfx.wall_grid(), snapshot, origin, laika, arena_mode);
        self.mines(vfx, scratch, snapshot, origin, show_probes, laika, skin, arena_mode);
        if let (Some(t0), Some(st)) = (t_spr, bench.as_deref_mut()) {
            st.sprites_ns += t0.elapsed().as_nanos() as u64;
        }
        let t_sh = bench.as_ref().map(|_| std::time::Instant::now());
        self.shields(vfx, frame, origin, laika, arena_mode);
        self.draw_electro_shields(frame, origin, theme);
        if let (Some(t0), Some(st)) = (t_sh, bench.as_deref_mut()) {
            st.shields_ns += t0.elapsed().as_nanos() as u64;
        }
        let t_pt = bench.as_ref().map(|_| std::time::Instant::now());
        vfx.draw_particles(self, snapshot, origin, unit, laika, arena_mode);
        if let (Some(t0), Some(st)) = (t_pt, bench.as_deref_mut()) {
            st.particles_other_ns += t0.elapsed().as_nanos() as u64;
        }
        let t_pr = bench.as_ref().map(|_| std::time::Instant::now());
        let team_colored_bullets = arena_mode || snapshot.tanks().len() > 3 || theme.high_contrast_bullets;
        for (index, bullet) in snapshot.bullets().iter().enumerate() {
            let p = translated(frame.bullet_position(index, bullet.position), origin);
            if team_colored_bullets {
                let base = TankColors::for_tank(snapshot, bullet.owner, laika, arena_mode);
                let colors = if theme.tank_accent_boost {
                    base.boosted()
                } else {
                    base
                };
                self.circle(p, 2.85 * unit, theme.bullet_outline, 255);
                self.circle(p, 2.0 * unit, colors.turret, 255);
                self.circle(
                    Point::new(p.x - 0.5 * unit, p.y - 0.5 * unit),
                    0.6 * unit,
                    WHITE,
                    220,
                );
            } else if let Some(sprite) = skin.and_then(|skin| skin.bullet.as_ref()) {
                self.sprite(sprite, TankPose::new(p, 0.0), unit, 1.0, scratch);
            } else {
                self.circle(p, 2.75 * unit, TRACK, 255);
            }
        }
        for (index, &projectile) in snapshot.projectiles().iter().enumerate() {
            let projectile = frame.projectile(index, projectile);
            let center = translated(projectile.position, origin);
            let t = |(x, y)| local(center, projectile.angle_deg, unit, x, y);
            let team = TankColors::for_tank(snapshot, projectile.owner, laika, arena_mode).turret;
            // Arena 模式保留原版破片弹/破片/导弹精灵轮廓质感，再叠加阵营色标识；加特林使用精致队色圆弹
            let use_projectile_sprite = !arena_mode
                || matches!(
                    projectile.kind,
                    ProjectileKind::Homing
                        | ProjectileKind::RcMissile
                        | ProjectileKind::FragBomb
                        | ProjectileKind::Fragment
                );
            if let Some(sprite) = skin
                .filter(|_| use_projectile_sprite)
                .and_then(|skin| {
                    skin.projectile(
                        projectile.kind,
                        Team::for_tank(snapshot, projectile.owner, laika, arena_mode),
                    )
                }) {
                // 对齐 frag_bomb.as:38-39 & mine.as:31-32：破片精灵按 170% * (SCALE / 50) 缩放。
                let sprite_scale = if projectile.kind == ProjectileKind::Fragment {
                    1.7 * unit
                } else {
                    unit
                };
                self.sprite(
                    sprite,
                    TankPose::new(center, projectile.angle_deg),
                    sprite_scale,
                    projectile.opacity,
                    scratch,
                );
                if team_colored_bullets {
                    match projectile.kind {
                        ProjectileKind::FragBomb => {
                            self.circle(center, 1.9 * unit, team, 230);
                            self.circle(t((0.0, -0.7)), 0.55 * unit, WHITE, 220);
                        }
                        ProjectileKind::Fragment => {
                            let tint_alpha = (165.0 * projectile.opacity) as u8;
                            self.circle(center, 0.95 * unit, team, tint_alpha);
                        }
                        _ => {}
                    }
                }
                continue;
            }
            match projectile.kind {
                ProjectileKind::FragBomb => {
                    self.circle(center, 3.6 * unit, TRACK, 255);
                    self.circle(center, 2.6 * unit, team, 255);
                    self.circle(t((0.0, -1.3)), 0.75 * unit, WHITE, 255);
                }
                ProjectileKind::Fragment => {
                    let opacity = (240.0 * projectile.opacity) as u8;
                    self.silhouette(
                        &[(-0.7, -3.3), (1.6, -0.85), (0.5, 2.65), (-1.45, 0.95)].map(t),
                        0x222026,
                        opacity,
                        0.0,
                    );
                    self.silhouette(
                        &[(-0.7, -3.3), (1.6, -0.85), (-0.4, 0.75)].map(t),
                        team,
                        opacity,
                        0.0,
                    );
                }
                ProjectileKind::Gatling => {
                    if team_colored_bullets {
                        self.circle(center, 2.0 * unit, TRACK, 255);
                        self.circle(center, 1.35 * unit, team, 255);
                    } else {
                        self.silhouette(
                            &[(-1.2, -2.0), (1.2, -2.0), (1.2, 1.7), (-1.2, 1.7)].map(t),
                            TRACK,
                            255,
                            0.0,
                        );
                    }
                }
                ProjectileKind::RcMissile => {
                    self.silhouette(
                        &[
                            (0.0, -5.25),
                            (2.45, -1.8),
                            (2.45, 1.1),
                            (3.85, 4.5),
                            (0.0, 3.5),
                            (-3.85, 4.5),
                            (-2.45, 1.1),
                            (-2.45, -1.8),
                        ]
                        .map(t),
                        team,
                        255,
                        unit as f32,
                    );
                    self.circle(t((0.0, -0.8)), 1.2 * unit, WHITE, 255);
                }
                ProjectileKind::Homing => {
                    self.silhouette(
                        &[
                            (0.0, -5.25),
                            (2.2, -1.8),
                            (3.85, 4.0),
                            (0.0, 2.6),
                            (-3.85, 4.0),
                            (-2.2, -1.8),
                        ]
                        .map(t),
                        team,
                        255,
                        1.0,
                    );
                }
            }
        }
        vfx.draw_blast_flashes(self, origin);
        self.lasers(snapshot, origin, laika, arena_mode);
        self.draw_storm_zone(snapshot, origin, theme);
        if let (Some(t0), Some(st)) = (t_pr, bench.as_deref_mut()) {
            st.projectiles_ns += t0.elapsed().as_nanos() as u64;
        }
        if show_probes {
            for tank in snapshot.tanks().iter().filter(|tank| tank.alive) {
                for &point in &tank.collision_points {
                    self.circle(translated(point, origin), 1.5, PROBE, 255);
                }
            }
        }
    }
}

fn laika_expression(snapshot: &RenderSnapshot) -> LaikaPose {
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

pub const PING_DISPLAY_LIFETIME_TICKS: u64 = 45;
pub const PING_FADE_OUT_TICKS: u64 = 18;
const PING_DEDUP_RADIUS_CELLS: f64 = 2.2;
const PING_MAX_PER_TEAM: usize = 2;
const PING_MAX_TOTAL: usize = 4;

fn team_ping_rgb(team: u8) -> u32 {
    match team {
        1 => 0xEF4444,
        2 => 0x3B82F6,
        3 => 0x22C55E,
        4 => 0xEAB308,
        _ => 0x38BDF8,
    }
}

fn team_ping_label(kind: TeamPingKind) -> &'static str {
    match kind {
        TeamPingKind::Focus { .. } => "集火",
        TeamPingKind::HoldLine => "守线",
        TeamPingKind::TakeCrate => "抢箱",
        TeamPingKind::MineWarning => "雷区",
        TeamPingKind::Retreat => "撤退",
    }
}

fn team_ping_urgency(kind: TeamPingKind) -> u8 {
    match kind {
        TeamPingKind::Focus { .. } | TeamPingKind::MineWarning => 3,
        TeamPingKind::TakeCrate => 2,
        TeamPingKind::Retreat | TeamPingKind::HoldLine => 1,
    }
}

/// 过滤、去重并限流需要展示在战场上的队内战术信号：
/// - 仅保留最近 `45` tick（1.8 秒）内的新鲜信号；
/// - 同队同类型信号，或距离同队已保留更新信号 `<= 2.2 * scale` 的重叠信号，仅保留最新一条；
/// - 每队最多同时显示 `2` 条（优先紧急度 `Focus`/`MineWarning` > `TakeCrate` > `Retreat`/`HoldLine` 与最新时间），全屏总计 `<= 4` 条。
pub fn filter_display_pings(
    pings: &[TeamPing],
    current_tick: u64,
    scale: f64,
) -> Vec<TeamPing> {
    let dedup_radius = scale.max(0.0) * PING_DEDUP_RADIUS_CELLS;

    let mut fresh: Vec<(usize, TeamPing)> = pings
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, p)| {
            p.tick <= current_tick && current_tick - p.tick <= PING_DISPLAY_LIFETIME_TICKS
        })
        .collect();
    if fresh.is_empty() {
        return Vec::new();
    }

    // 第一步：按最新时间优先（同 tick 按紧急度与提交顺序降序）执行同队同类型 + 空间去重
    fresh.sort_by(|(idx_a, a), (idx_b, b)| {
        b.tick
            .cmp(&a.tick)
            .then_with(|| team_ping_urgency(b.kind).cmp(&team_ping_urgency(a.kind)))
            .then_with(|| idx_b.cmp(idx_a))
    });

    let mut deduped: Vec<(usize, TeamPing)> = Vec::with_capacity(fresh.len());
    for (idx, cand) in fresh {
        let is_dup = deduped.iter().any(|(_, kept)| {
            if kept.team != cand.team {
                return false;
            }
            if kept.kind.as_str() == cand.kind.as_str() {
                return true;
            }
            let dist =
                (kept.position.x - cand.position.x).hypot(kept.position.y - cand.position.y);
            dist <= dedup_radius
        });
        if !is_dup {
            deduped.push((idx, cand));
        }
    }

    // 第二步：按紧急度优先、最新时间次之，限制每队 <= 2 条且全屏 <= 4 条
    deduped.sort_by(|(idx_a, a), (idx_b, b)| {
        team_ping_urgency(b.kind)
            .cmp(&team_ping_urgency(a.kind))
            .then_with(|| b.tick.cmp(&a.tick))
            .then_with(|| idx_b.cmp(idx_a))
    });

    let mut team_counts: Vec<(u8, usize)> = Vec::new();
    let mut out = Vec::with_capacity(PING_MAX_TOTAL);
    for (_, ping) in deduped {
        if out.len() >= PING_MAX_TOTAL {
            break;
        }
        if let Some((_, count)) = team_counts.iter_mut().find(|(t, _)| *t == ping.team) {
            if *count >= PING_MAX_PER_TEAM {
                continue;
            }
            *count += 1;
        } else {
            team_counts.push((ping.team, 1));
        }
        out.push(ping);
    }
    out
}

fn draw_ping_icon(
    canvas: &mut Canvas<'_>,
    kind: TeamPingKind,
    cx: f32,
    cy: f32,
    accent: u32,
    alpha: u8,
) {
    let r = 2.4_f32;
    let stroke = Stroke {
        width: 1.0,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    match kind {
        TeamPingKind::Focus { .. } => {
            if let Some(ring) = PathBuilder::from_circle(cx, cy, r) {
                canvas.stroke(&ring, accent, alpha, &stroke);
            }
            if let Some(dot) = PathBuilder::from_circle(cx, cy, 0.9) {
                canvas.fill(&dot, accent, alpha);
            }
        }
        TeamPingKind::MineWarning => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx, cy - r);
            pb.line_to(cx + r, cy + r * 0.85);
            pb.line_to(cx - r, cy + r * 0.85);
            pb.close();
            if let Some(tri) = pb.finish() {
                canvas.stroke(&tri, accent, alpha, &stroke);
            }
        }
        TeamPingKind::TakeCrate => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx, cy - r);
            pb.line_to(cx + r, cy);
            pb.line_to(cx, cy + r);
            pb.line_to(cx - r, cy);
            pb.close();
            if let Some(diamond) = pb.finish() {
                canvas.fill(&diamond, accent, alpha);
            }
        }
        TeamPingKind::Retreat => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx + r * 0.7, cy - r * 0.8);
            pb.line_to(cx - r * 0.7, cy);
            pb.line_to(cx + r * 0.7, cy + r * 0.8);
            if let Some(chev) = pb.finish() {
                canvas.stroke(&chev, accent, alpha, &stroke);
            }
        }
        TeamPingKind::HoldLine => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r, cy);
            pb.line_to(cx + r, cy);
            if let Some(bar) = pb.finish() {
                canvas.stroke(&bar, accent, alpha, &stroke);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_team_pings(
    scene: &mut Pixmap,
    world_transform: Transform,
    stage_transform: Transform,
    hud: &HudCache,
    snapshot: &RenderSnapshot,
    origin: Point,
    pings: &[TeamPing],
) {
    let tick = snapshot.tick();
    let visible = filter_display_pings(pings, tick, snapshot.scale());
    if visible.is_empty() {
        return;
    }
    let stage_inv = stage_transform.invert().unwrap_or_default();
    let mut stage_canvas = Canvas {
        scene,
        transform: stage_transform,
    };
    let fade_start = PING_DISPLAY_LIFETIME_TICKS - PING_FADE_OUT_TICKS;
    // 逆序绘制，确保最高优先级 / 最新的信号浮在最上层
    for ping in visible.iter().rev() {
        let age = tick.saturating_sub(ping.tick);
        let fade = if age <= fade_start {
            1.0_f32
        } else {
            ((PING_DISPLAY_LIFETIME_TICKS.saturating_sub(age)) as f32 / PING_FADE_OUT_TICKS as f32)
                .clamp(0.0, 1.0)
        };
        if fade <= 0.01 {
            continue;
        }
        let accent = team_ping_rgb(ping.team);
        let mut p = tiny_skia::Point::from_xy(
            (origin.x + ping.position.x) as f32,
            (origin.y + ping.position.y) as f32,
        );
        world_transform.map_point(&mut p);
        stage_inv.map_point(&mut p);
        if p.x < ARENA_SIDEBAR_W
            || p.x > ARENA_STAGE_W - ARENA_SIDEBAR_W
            || p.y < 0.0
            || p.y > ARENA_STAGE_H
        {
            continue;
        }

        // 1) 紧凑半透明扩散波纹环 + 细锚点环
        let ripple_phase = (age % 22) as f32 / 22.0;
        let ripple_r = 5.0 + ripple_phase * 6.5;
        let ripple_alpha = ((1.0 - ripple_phase) * 145.0 * fade) as u8;
        if let Some(circle) = PathBuilder::from_circle(p.x, p.y, ripple_r) {
            let stroke = Stroke {
                width: 1.2,
                ..Stroke::default()
            };
            stage_canvas.stroke(&circle, accent, ripple_alpha, &stroke);
        }
        if let Some(anchor) = PathBuilder::from_circle(p.x, p.y, 4.2) {
            let stroke = Stroke {
                width: 0.95,
                ..Stroke::default()
            };
            stage_canvas.stroke(&anchor, accent, (150.0 * fade) as u8, &stroke);
        }
        if let Some(dot) = PathBuilder::from_circle(p.x, p.y, 1.7) {
            stage_canvas.fill(&dot, accent, (185.0 * fade) as u8);
        }

        // 2) Focus 信号画一条轻量化低透明引导线指向存活目标
        if let TeamPingKind::Focus { target } = ping.kind {
            if let Some(t) = snapshot.tanks().get(target).filter(|t| t.alive) {
                let mut tp = tiny_skia::Point::from_xy(
                    (origin.x + t.pose.position.x) as f32,
                    (origin.y + t.pose.position.y) as f32,
                );
                world_transform.map_point(&mut tp);
                stage_inv.map_point(&mut tp);
                let dist = (tp.x - p.x).hypot(tp.y - p.y);
                if dist > 12.0 {
                    let mut pb = PathBuilder::new();
                    pb.move_to(p.x, p.y);
                    pb.line_to(tp.x, tp.y);
                    if let Some(line) = pb.finish() {
                        let st = Stroke {
                            width: 0.9,
                            ..Stroke::default()
                        };
                        stage_canvas.stroke(&line, accent, (75.0 * fade) as u8, &st);
                    }
                }
            }
        }

        // 3) 精致紧凑的半透明图标+短文字徽章（固定高度防上下跳动，低遮挡保证下方坦克与子弹清晰可读）
        let label = team_ping_label(ping.kind);
        let font_sz = 7.4_f32;
        let tw = hud.measure_text(label, font_sz);
        let icon_slot = 8.5_f32;
        let pw = 2.0 + icon_slot + tw + 4.5;
        let ph = 11.0_f32;
        let bx = (p.x - pw * 0.5).clamp(
            ARENA_SIDEBAR_W + 4.0,
            ARENA_STAGE_W - ARENA_SIDEBAR_W - pw - 4.0,
        );
        let by = (p.y - 10.5 - ph).max(6.0);
        if let Some(rect) = Rect::from_xywh(bx, by, pw, ph) {
            stage_canvas.scene.fill_rect(
                rect,
                &paint(0x0F172A, (130.0 * fade) as u8),
                stage_canvas.transform,
                None,
            );
        }
        if let Some(bar) = Rect::from_xywh(bx, by, 2.0, ph) {
            stage_canvas.scene.fill_rect(
                bar,
                &paint(accent, (195.0 * fade) as u8),
                stage_canvas.transform,
                None,
            );
        }
        draw_ping_icon(
            &mut stage_canvas,
            ping.kind,
            bx + 2.0 + icon_slot * 0.5,
            by + ph * 0.5,
            accent,
            (215.0 * fade) as u8,
        );
        stage_canvas.text_alpha(
            hud.glyphs(),
            (bx + 2.0 + icon_slot + 1.0, by + 8.3),
            font_sz,
            label,
            0xF8FAFC,
            (225.0 * fade) as u8,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_tank_labels(
    scene: &mut Pixmap,
    world_transform: Transform,
    stage_transform: Transform,
    hud: &HudCache,
    frame: RenderFrame<'_>,
    origin: Point,
    bot_names: &[String],
    camera_zoom: f32,
) {
    let snapshot = frame.snapshot;
    let stage_inv = stage_transform.invert().unwrap_or_default();
    let mut stage_canvas = Canvas {
        scene,
        transform: stage_transform,
    };
    for tank in snapshot.tanks().iter().filter(|t| t.alive) {
        let pose = frame.tank_pose(tank.id, tank.pose);
        let mut p = tiny_skia::Point::from_xy(
            (origin.x + pose.position.x) as f32,
            (origin.y + pose.position.y) as f32,
        );
        world_transform.map_point(&mut p);
        stage_inv.map_point(&mut p);
        if p.x < ARENA_SIDEBAR_W + 4.0
            || p.x > ARENA_STAGE_W - ARENA_SIDEBAR_W - 4.0
            || p.y < 14.0
            || p.y > ARENA_STAGE_H - 4.0
        {
            continue;
        }
        let raw_name = bot_names
            .get(tank.id)
            .map(String::as_str)
            .unwrap_or("Bot");
        let short_name: String = raw_name.chars().take(9).collect();
        let accent = TankColors::for_tank(snapshot, tank.id, false, true).turret;
        let tw = hud.measure_text(&short_name, 8.0);
        let pw = tw + 10.0;
        let ph = 12.5;
        let bx = p.x - pw * 0.5;
        let by = p.y - (13.0 + 13.0 * camera_zoom);
        if let Some(rect) = Rect::from_xywh(bx, by, pw, ph) {
            stage_canvas.scene.fill_rect(
                rect,
                &paint(0x0F172A, 185),
                stage_canvas.transform,
                None,
            );
        }
        if let Some(bar) = Rect::from_xywh(bx, by, 2.5, ph) {
            stage_canvas
                .scene
                .fill_rect(bar, &paint(accent, 235), stage_canvas.transform, None);
        }
        stage_canvas.text_alpha(
            hud.glyphs(),
            (bx + 5.0, by + 9.2),
            8.0,
            &short_name,
            0xF8FAFC,
            235,
        );
    }
}

fn draw_minimap(
    scene: &mut Pixmap,
    stage_transform: Transform,
    snapshot: &RenderSnapshot,
    viewport_norm: [f32; 4],
    follow_tank: Option<usize>,
    reserve_bottom_bar: bool,
) {
    let (gw, gh) = snapshot.dimensions();
    let maze_w = (f64::from(gw) * snapshot.scale()).max(1.0) as f32;
    let maze_h = (f64::from(gh) * snapshot.scale()).max(1.0) as f32;
    let max_w = 136.0_f32;
    let max_h = 98.0_f32;
    let mm_scale = (max_w / maze_w).min(max_h / maze_h);
    let mw = maze_w * mm_scale;
    let mh = maze_h * mm_scale;
    let pad = 6.0_f32;
    let bottom_limit = if reserve_bottom_bar {
        ARENA_STAGE_H - REPLAY_BAR_H - 8.0
    } else {
        ARENA_STAGE_H - 8.0
    };
    let bx = ARENA_STAGE_W - ARENA_SIDEBAR_W - mw - pad * 2.0 - 8.0;
    let by = bottom_limit - mh - pad * 2.0;
    let mx = bx + pad;
    let my = by + pad;

    let mut canvas = Canvas {
        scene,
        transform: stage_transform,
    };
    if let Some(bg) = Rect::from_xywh(bx, by, mw + pad * 2.0, mh + pad * 2.0) {
        canvas
            .scene
            .fill_rect(bg, &paint(0x0F172A, 215), canvas.transform, None);
    }
    if let Some(inner) = Rect::from_xywh(mx, my, mw, mh) {
        canvas
            .scene
            .fill_rect(inner, &paint(0x1E293B, 225), canvas.transform, None);
    }
    // 迷宫墙段缩略线
    let mut wall_pb = PathBuilder::new();
    for seg in snapshot.wall_segments() {
        let a = seg.start();
        let b = seg.end();
        wall_pb.move_to(mx + a.x as f32 * mm_scale, my + a.y as f32 * mm_scale);
        wall_pb.line_to(mx + b.x as f32 * mm_scale, my + b.y as f32 * mm_scale);
    }
    if let Some(walls_path) = wall_pb.finish() {
        let st = Stroke {
            width: 1.0,
            ..Stroke::default()
        };
        canvas.stroke(&walls_path, 0x64748B, 210, &st);
    }
    // 存活坦克队色点
    for tank in snapshot.tanks().iter().filter(|t| t.alive) {
        let tx = mx + tank.pose.position.x as f32 * mm_scale;
        let ty = my + tank.pose.position.y as f32 * mm_scale;
        let rgb = TankColors::for_tank(snapshot, tank.id, false, true).turret;
        let is_follow = follow_tank == Some(tank.id);
        if is_follow {
            if let Some(ring) = PathBuilder::from_circle(tx, ty, 4.2) {
                canvas.fill(&ring, 0x38BDF8, 255);
            }
        }
        if let Some(dot) = PathBuilder::from_circle(tx, ty, if is_follow { 2.6 } else { 2.2 }) {
            canvas.fill(&dot, rgb, 255);
        }
    }
    // 当前相机视口亮青色框
    let vx0 = mx + viewport_norm[0] * mw;
    let vy0 = my + viewport_norm[1] * mh;
    let vw = ((viewport_norm[2] - viewport_norm[0]) * mw).max(4.0);
    let vh = ((viewport_norm[3] - viewport_norm[1]) * mh).max(4.0);
    let mut vp_pb = PathBuilder::new();
    vp_pb.move_to(vx0, vy0);
    vp_pb.line_to(vx0 + vw, vy0);
    vp_pb.line_to(vx0 + vw, vy0 + vh);
    vp_pb.line_to(vx0, vy0 + vh);
    vp_pb.close();
    if let Some(vp_path) = vp_pb.finish() {
        let st = Stroke {
            width: 1.3,
            ..Stroke::default()
        };
        canvas.stroke(&vp_path, 0x38BDF8, 240, &st);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_core::{Battle, BattleSettings, Cell, EquipmentKind, Maze, TankInput, TankPose};

    #[test]
    fn minified_sprites_cover_partial_pixels_on_rotated_edges() {
        let mut sprite = Sprite {
            image: Pixmap::new(48, 48).unwrap(),
            offset: (-6.0, -6.0),
        };
        sprite.image.fill(color(0xFF0000, 255));
        let mut scene = Pixmap::new(26, 26).unwrap();
        let mut canvas = Canvas {
            scene: &mut scene,
            transform: Transform::identity(),
        };
        let mut scratch = Vec::new();
        canvas.sprite(
            &sprite,
            TankPose::new(Point::new(13.0, 13.0), 32.0),
            0.75,
            0.8,
            &mut scratch,
        );
        assert_eq!(scene.pixel(13, 13).unwrap().alpha(), 204);
        assert!(scene
            .pixels()
            .iter()
            .any(|pixel| { (30..175).contains(&pixel.alpha()) && pixel.red() == pixel.alpha() }));
    }

    #[test]
    fn equipped_tanks_add_shield_and_charge_vectors_to_the_headless_frame() {
        let passages: Vec<_> = (1..12)
            .map(|x| (Cell::new(x - 1, 0), Cell::new(x, 0)))
            .collect();
        let maze = Maze::from_passages(12, 1, &passages).unwrap();
        let spawns =
            [3, 9].map(|x| TankPose::new(maze.cell_center(Cell::new(x, 0)).unwrap(), 90.0));
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        let mut frame = Frame::with_hud(HudCache::default(), None);
        let size = (1384, 960);
        frame
            .draw(RenderFrame::still(&battle.snapshot()), false, None, size)
            .unwrap();
        let before = frame.pixels().to_vec();
        assert!(battle.set_equipment(0, Some(EquipmentKind::Shield)));
        assert!(battle.set_equipment(1, Some(EquipmentKind::ElToro)));
        let idle = TankInput::default();
        for _ in 0..35 {
            battle.step(&[idle, idle]).unwrap();
        }
        let fire = TankInput { fire: true, ..idle };
        battle.step(&[idle, fire]).unwrap();
        let snapshot = battle.snapshot();
        frame
            .draw(RenderFrame::still(&snapshot), false, None, size)
            .unwrap();
        let mut differences = [0, 0];
        for (index, (&old, &new)) in before.iter().zip(frame.pixels()).enumerate() {
            if old != new {
                differences[usize::from(index % size.0 > size.0 / 2)] += 1;
            }
        }
        assert!(differences[0] > 250 && differences[1] > 100);
        for _ in 1..10 {
            battle.step(&[idle, idle]).unwrap();
        }
        let snapshot = battle.snapshot();
        assert_eq!(snapshot.toro_trails().len(), 1);
        frame
            .draw(RenderFrame::still(&snapshot), false, None, size)
            .unwrap();
    }

    #[test]
    fn vector_frame_uses_native_size_and_produces_fractional_edge_coverage() {
        let battle = Battle::new_random_round(2, BattleSettings::default(), None, 61).unwrap();
        let mut frame = Frame::with_hud(HudCache::default(), None);
        let size = (1730, 1200);
        frame
            .draw(RenderFrame::still(&battle.snapshot()), true, None, size)
            .unwrap();
        assert_eq!(frame.size(), size);
        assert_eq!(frame.scene.as_ref().unwrap().width(), 1730);
        assert_eq!(frame.pixels().len(), size.0 * size.1);
        let arena = frame.static_arena_cache.as_ref().unwrap();
        assert!(arena.pixels().iter().any(|pixel| {
            pixel.red() == pixel.green()
                && pixel.green() == pixel.blue()
                && (0x4E..0xE6).contains(&pixel.red())
        }));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_font_reuses_chinese_outlines_across_hud_changes() {
        let battle = Battle::new_random_round(2, BattleSettings::default(), None, 23).unwrap();
        let snapshot = battle.snapshot();
        let snapshot = RenderFrame::still(&snapshot);
        let mut frame = Frame::new().unwrap();
        assert!("玩家普通弹激光破片加特林追踪导弹遥控死光地雷活局探针"
            .chars()
            .all(|ch| frame.hud_cache.glyph_outline(ch).is_some()));
        let glyph = std::ptr::from_ref(frame.hud_cache.glyph_outline('玩').unwrap());
        let size = (1384, 960);
        frame.draw(snapshot, false, None, size).unwrap();
        frame.draw(snapshot, false, None, size).unwrap();
        assert_eq!(frame.hud_cache.redraws, 1);
        frame
            .draw(snapshot, false, Some(LaikaStatus::Dodging), size)
            .unwrap();
        assert_eq!(frame.hud_cache.redraws, 2);
        assert_eq!(
            glyph,
            std::ptr::from_ref(frame.hud_cache.glyph_outline('玩').unwrap())
        );
        for y in 817..849 {
            if frame.pixels()[y * size.0 + 102..y * size.0 + 192].contains(&TRACK) {
                return;
            }
        }
        panic!("没有绘出玩家姓名的黑色字形");
    }

    #[test]
    fn small_windows_render_directly_at_output_size_with_white_letterboxing() {
        let battle = Battle::new_random_round(2, BattleSettings::default(), None, 3).unwrap();
        let mut frame = Frame::with_hud(HudCache::default(), None);
        frame
            .draw(
                RenderFrame::still(&battle.snapshot()),
                false,
                None,
                (900, 480),
            )
            .unwrap();
        assert_eq!(frame.size(), (900, 480));
        assert_eq!(frame.scene.as_ref().unwrap().width(), 900);
        assert_eq!(frame.scene.as_ref().unwrap().height(), 480);
        assert_eq!(frame.pixels()[240 * 900 + 40], 0xFFFFFF);
        assert_eq!(frame.pixels()[470 * 900 + 450], 0xFFFFFF);
    }

    #[test]
    fn background_and_hud_cache_are_reused_and_invalidated_independently() {
        let mut battle = Battle::new_random_round(2, BattleSettings::default(), None, 17).unwrap();
        let mut frame = Frame::with_hud(HudCache::default(), None);
        let size = (1384, 960);
        let snapshot = battle.snapshot();
        frame
            .draw(RenderFrame::still(&snapshot), false, None, size)
            .unwrap();
        let background = frame.static_arena_cache.as_ref().unwrap().data().to_vec();
        battle
            .step(&[
                TankInput {
                    left: true,
                    ..TankInput::default()
                },
                TankInput::default(),
            ])
            .unwrap();
        let snapshot = battle.snapshot();
        frame
            .draw(RenderFrame::still(&snapshot), false, None, size)
            .unwrap();
        assert_eq!(frame.arena_redraws, 1);
        assert_eq!(frame.hud_cache.redraws, 1);
        assert_eq!(
            frame.static_arena_cache.as_ref().unwrap().data(),
            background
        );
        frame
            .draw(
                RenderFrame::still(&snapshot),
                true,
                Some(LaikaStatus::Idle),
                size,
            )
            .unwrap();
        assert_eq!(frame.arena_redraws, 1);
        assert_eq!(frame.hud_cache.redraws, 2);
        frame
            .draw(
                RenderFrame::still(&snapshot),
                true,
                Some(LaikaStatus::Idle),
                (900, 480),
            )
            .unwrap();
        assert_eq!(frame.arena_redraws, 2);
        assert_eq!(frame.hud_cache.redraws, 3);
        battle.restart_round().unwrap();
        frame
            .draw(
                RenderFrame::still(&battle.snapshot()),
                true,
                Some(LaikaStatus::Idle),
                (900, 480),
            )
            .unwrap();
        assert_eq!(frame.arena_redraws, 3);
        assert_eq!(frame.hud_cache.redraws, 4);
    }

    #[test]
    fn classic_palette_has_exact_solid_floor_wall_outline_and_tank_colors() {
        let maze = Maze::from_passages(6, 2, &[(Cell::new(0, 0), Cell::new(1, 0))]).unwrap();
        let spawns = [Cell::new(0, 0), Cell::new(4, 0), Cell::new(5, 1)]
            .map(|cell| TankPose::new(maze.cell_center(cell).unwrap(), 0.0));
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        let snapshot = battle.snapshot();
        let mut frame = Frame::with_hud(HudCache::default(), None);
        frame
            .draw(
                RenderFrame::still(&snapshot),
                false,
                None,
                (WIDTH * 2, HEIGHT * 2),
            )
            .unwrap();
        let origin = arena_origin(&snapshot);
        let half_wall = (snapshot.scale() / 16.0).floor();
        let view = arena_view(&snapshot, origin);
        let index = |x: f64, y: f64| {
            let mut point = tiny_skia::Point::from_xy(x as f32, y as f32);
            view.map_point(&mut point);
            (point.y * 2.0) as usize * WIDTH * 2 + (point.x * 2.0) as usize
        };
        let x = origin.x + snapshot.scale() * 1.5;
        assert_eq!(
            frame.pixels()[index(x, origin.y - half_wall - 2.0)],
            0xFFFFFF
        );
        assert_eq!(
            frame.pixels()[index(x, origin.y - half_wall - 0.5)],
            0x000000
        );
        assert_eq!(frame.pixels()[index(x, origin.y)], 0x4D4D4D);
        for column in [1.5, 2.5] {
            assert_eq!(
                frame.pixels()[index(
                    origin.x + snapshot.scale() * column,
                    origin.y + snapshot.scale() * 0.5
                )],
                0xE6E6E6
            );
        }
        let arena = &frame.pixels()[..(ARENA as usize * 2 * WIDTH * 2)];
        for rgb in [0xE61919, 0x19D919, 0x1A53FF] {
            assert!(arena.contains(&rgb));
        }
        frame
            .draw(
                RenderFrame::still(&snapshot),
                false,
                Some(LaikaStatus::Idle),
                (WIDTH * 2, HEIGHT * 2),
            )
            .unwrap();
        let arena = &frame.pixels()[..(ARENA as usize * 2 * WIDTH * 2)];
        assert!(arena.contains(&0x262626) && arena.contains(&0x666666));
        assert!(!arena.contains(&0x19D919));

        let idle = TankInput::default();
        battle
            .step(&[TankInput { fire: true, ..idle }, idle, idle])
            .unwrap();
        let fired = battle.snapshot();
        let bullet = translated(fired.bullets()[0].position, origin);
        frame
            .draw(
                RenderFrame::still(&fired),
                false,
                Some(LaikaStatus::Idle),
                (WIDTH * 2, HEIGHT * 2),
            )
            .unwrap();
        assert_eq!(frame.pixels()[index(bullet.x, bullet.y)], 0x111111);
        assert_eq!(frame.arena_redraws, 1);
        assert_eq!(frame.hud_cache.redraws, 3);
    }

    #[test]
    fn laika_portrait_renders_in_ai_mode_and_switches_expressions() {
        let maze = Maze::from_passages(2, 1, &[(Cell::new(0, 0), Cell::new(1, 0))]).unwrap();
        let scale = maze.scale();
        let spawns = [
            TankPose::new(Point::new(0.5 * scale, 0.5 * scale), 90.0),
            TankPose::new(Point::new(1.5 * scale, 0.5 * scale), 270.0),
        ];
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        let snap = battle.snapshot();
        assert_eq!(laika_expression(&snap), LaikaPose::Blink);

        let mut frame = Frame::new().unwrap();
        if frame.skin.is_none() {
            return;
        }
        frame
            .draw(RenderFrame::still(&snap), false, None, (WIDTH, HEIGHT))
            .unwrap();
        let without_laika = frame.pixels().to_vec();
        frame
            .draw(
                RenderFrame::still(&snap),
                false,
                Some(LaikaStatus::Idle),
                (WIDTH, HEIGHT),
            )
            .unwrap();
        let with_laika = frame.pixels().to_vec();
        assert_ne!(without_laika, with_laika);

        // 推进到 tick 5 变为 Idle，再由玩家 0 开火击毁 Laika 触发 Growl
        for _ in 0..5 {
            battle.step(&[TankInput::default(); 2]).unwrap();
        }
        assert_eq!(laika_expression(&battle.snapshot()), LaikaPose::Idle);
    }

    #[test]
    fn headless_render_wave_a0_mechanics_super_overlay_and_themes_cleanly() {
        use crate::theme::VisualTheme;
        use tank_core::{BattleOptions, MazeOptions, MazeSymmetry};

        let mut opts = BattleOptions::arena(4);
        opts.lives_per_tank = 3;
        opts.airdrop_enabled = true;
        opts.storm_start_tick = Some(10);
        opts.symmetry = MazeSymmetry::MirrorX;
        let maze = MazeOptions::for_arena(4);
        let mut battle = Battle::new_random_round_with_options(4, opts, Some(maze), 777).unwrap();
        assert!(battle.set_equipment(0, Some(EquipmentKind::ElectroShield)));

        // 推进直到预警期、缩圈激活、空投箱预告与落地均被触发
        let mut saw_airdrop_telegraph = false;
        let mut saw_airdrop_landed = false;
        let mut saw_storm_active = false;
        let idle = [TankInput::default(); 4];
        let mut frame = Frame::with_hud(HudCache::default(), None);
        frame.set_arena_mode(true);
        frame.set_theme(VisualTheme::load_builtin("neon_cyber").unwrap());
        frame.set_super_overlay(true);
        frame.push_tank_thought(0, "绕后抢空投...");
        frame.set_takeover_banner(Some(
            "[残局接管] 接管 P1 @ Tick 10 | 按 Backspace 返回原回放".to_string(),
        ));
        let size = (1280, 720);

        for tick in 0..270 {
            let mut inputs = idle;
            if tick == 2 {
                inputs[0].fire = true;
            }
            battle.step(&inputs).unwrap();
            let snap = battle.snapshot();
            if snap.airdrops().iter().any(|d| d.ticks_left > 0) {
                saw_airdrop_telegraph = true;
                frame
                    .draw(RenderFrame::still(&snap), false, None, size)
                    .unwrap();
            }
            if snap.airdrops().iter().any(|d| d.ticks_left == 0) {
                saw_airdrop_landed = true;
                frame
                    .draw(RenderFrame::still(&snap), false, None, size)
                    .unwrap();
            }
            if snap.storm().is_some_and(|s| s.active) {
                saw_storm_active = true;
            }
            if saw_airdrop_telegraph && saw_airdrop_landed && saw_storm_active {
                break;
            }
        }
        assert!(saw_airdrop_telegraph, "expected airdrop telegraph frame");
        assert!(saw_airdrop_landed, "expected landed airdrop frame");
        assert!(saw_storm_active, "expected active storm zone");

        // 触发多命复活无敌帧（用对峙双车直道开火确保 invuln_ticks > 0）
        let corridor = Maze::from_passages(
            3,
            1,
            &[
                (Cell::new(0, 0), Cell::new(1, 0)),
                (Cell::new(1, 0), Cell::new(2, 0)),
            ],
        )
        .unwrap();
        let spawns = [
            TankPose::new(corridor.cell_center(Cell::new(0, 0)).unwrap(), 90.0),
            TankPose::new(corridor.cell_center(Cell::new(2, 0)).unwrap(), 270.0),
        ];
        let mut life_opts = BattleOptions::default();
        life_opts.lives_per_tank = 3;
        life_opts.storm_start_tick = Some(5);
        let mut life_battle = Battle::new_with_options(corridor, life_opts, &spawns).unwrap();
        life_battle.set_equipment(0, Some(EquipmentKind::ElectroShield));
        let fire = TankInput {
            fire: true,
            ..TankInput::default()
        };
        life_battle.step(&[fire, TankInput::default()]).unwrap();
        let mut saw_invuln = false;
        for _ in 0..90 {
            life_battle.step(&[TankInput::default(); 2]).unwrap();
            let snap = life_battle.snapshot();
            if snap.tanks().iter().any(|t| t.alive && t.invuln_ticks > 0) {
                saw_invuln = true;
                // 验证全部 4 套主题都能无 panic 渲染，且非默认主题与经典主题像素不同
                frame.set_arena_mode(false);
                frame.set_theme(VisualTheme::load_builtin("classic_4399").unwrap());
                frame
                    .draw(RenderFrame::still(&snap), false, None, (WIDTH, HEIGHT))
                    .unwrap();
                let classic_pixels = frame.pixels().to_vec();

                for theme_id in ["neon_cyber", "tactical_blueprint", "esports_contrast"] {
                    frame.set_theme(VisualTheme::load_builtin(theme_id).unwrap());
                    frame
                        .draw(RenderFrame::still(&snap), false, None, (WIDTH, HEIGHT))
                        .unwrap();
                    assert_ne!(
                        frame.pixels(),
                        classic_pixels.as_slice(),
                        "theme {theme_id} should differ visually from classic_4399"
                    );
                }
                break;
            }
        }
        assert!(saw_invuln, "expected multi-life respawn with invuln_ticks > 0");
    }

    #[test]
    #[ignore = "Manual 4399 per-weapon visual audit: run with TANK_VISUAL_AUDIT_DIR=<dir> cargo test --release -p tank_debug_app visual_audit_all_4399_weapons_and_effects -- --ignored --nocapture"]
    fn visual_audit_all_4399_weapons_and_effects() {
        use std::path::PathBuf;
        use tank_core::{EquipmentKind, WeaponKind};

        let out_dir = std::env::var("TANK_VISUAL_AUDIT_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("target/visual_audit_4399"));
        std::fs::create_dir_all(&out_dir).unwrap();
        let size = (WIDTH * 2, HEIGHT * 2);

        let open_corridor = || {
            let mut passages = Vec::new();
            for y in 0..4 {
                for x in 0..6 {
                    if x + 1 < 6 && !(x == 2 && (y == 1 || y == 2)) {
                        passages.push((Cell::new(x, y), Cell::new(x + 1, y)));
                    }
                    if y + 1 < 4 {
                        passages.push((Cell::new(x, y), Cell::new(x, y + 1)));
                    }
                }
            }
            Maze::from_passages(6, 4, &passages).unwrap()
        };

        let step_and_draw = |battle: &mut Battle,
                             frame: &mut Frame,
                             inputs: &[TankInput],
                             laika: Option<LaikaStatus>| {
            battle.step(inputs).unwrap();
            let snap = battle.snapshot();
            frame
                .draw(RenderFrame::still(&snap), false, laika, size)
                .unwrap();
        };

        let idle = TankInput::default();
        let fire = TankInput {
            fire: true,
            ..idle
        };

        // 01: Classic 1P vs Laika (classic HUD + Laika portrait + black/red tanks)
        {
            let maze = open_corridor();
            let spawns = [
                TankPose::new(maze.cell_center(Cell::new(1, 1)).unwrap(), 90.0),
                TankPose::new(maze.cell_center(Cell::new(4, 2)).unwrap(), 270.0),
            ];
            let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
            let mut frame = Frame::new().unwrap();
            for _ in 0..6 {
                step_and_draw(&mut battle, &mut frame, &[idle, idle], Some(LaikaStatus::Idle));
            }
            step_and_draw(&mut battle, &mut frame, &[fire, idle], Some(LaikaStatus::Idle));
            for _ in 0..8 {
                step_and_draw(
                    &mut battle,
                    &mut frame,
                    &[TankInput { forward: true, ..idle }, idle],
                    Some(LaikaStatus::Idle),
                );
            }
            frame
                .save_png(&out_dir.join("01_classic_1p_vs_laika.png"))
                .unwrap();
        }

        // 02: Bullet muzzle flash + recoil + expiry poof smoke
        {
            let maze = open_corridor();
            let spawns = [
                TankPose::new(maze.cell_center(Cell::new(0, 0)).unwrap(), 110.0),
                TankPose::new(maze.cell_center(Cell::new(5, 3)).unwrap(), 0.0),
            ];
            let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
            let mut frame = Frame::new().unwrap();
            step_and_draw(&mut battle, &mut frame, &[fire, idle], None);
            for _ in 0..249 {
                step_and_draw(&mut battle, &mut frame, &[idle, idle], None);
            }
            // Bullet #1 expires right around tick 250 -> poof smoke; fire bullet #2 for muzzle flash!
            step_and_draw(&mut battle, &mut frame, &[fire, idle], None);
            step_and_draw(&mut battle, &mut frame, &[idle, idle], None);
            frame
                .save_png(&out_dir.join("02_bullet_muzzle_and_poof.png"))
                .unwrap();
        }

        // 03: Laser aimer (dashed reflection + shadow) + active Laser beam
        {
            let maze = open_corridor();
            let spawns = [
                TankPose::new(maze.cell_center(Cell::new(1, 1)).unwrap(), 45.0),
                TankPose::new(maze.cell_center(Cell::new(1, 3)).unwrap(), 80.0),
            ];
            let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
            battle.debug_set_weapon(0, WeaponKind::Laser);
            battle.debug_set_weapon(1, WeaponKind::Laser);
            let mut frame = Frame::new().unwrap();
            step_and_draw(&mut battle, &mut frame, &[idle, idle], None);
            step_and_draw(&mut battle, &mut frame, &[idle, fire], None);
            step_and_draw(&mut battle, &mut frame, &[idle, idle], None);
            frame
                .save_png(&out_dir.join("03_laser_aimer_and_beam.png"))
                .unwrap();
        }

        // 04: Frag bomb + 40-fragment detonation + flash + smoke + screen shake
        {
            let maze = open_corridor();
            let spawns = [
                TankPose::new(maze.cell_center(Cell::new(0, 0)).unwrap(), 90.0),
                TankPose::new(maze.cell_center(Cell::new(5, 3)).unwrap(), 270.0),
            ];
            let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
            battle.debug_set_weapon(0, WeaponKind::Frag);
            let mut frame = Frame::new().unwrap();
            step_and_draw(&mut battle, &mut frame, &[fire, idle], None);
            for _ in 0..16 {
                step_and_draw(&mut battle, &mut frame, &[idle, idle], None);
            }
            step_and_draw(&mut battle, &mut frame, &[fire, idle], None);
            step_and_draw(&mut battle, &mut frame, &[idle, idle], None);
            frame
                .save_png(&out_dir.join("04_frag_explosion_40_fragments.png"))
                .unwrap();
        }

        // 05: Gatling 3-frame spin + muzzle flash + spread stream
        {
            let maze = open_corridor();
            let spawns = [
                TankPose::new(maze.cell_center(Cell::new(0, 0)).unwrap(), 95.0),
                TankPose::new(maze.cell_center(Cell::new(5, 3)).unwrap(), 270.0),
            ];
            let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
            battle.debug_set_weapon(0, WeaponKind::Gatling);
            let mut frame = Frame::new().unwrap();
            for _ in 0..28 {
                step_and_draw(&mut battle, &mut frame, &[fire, idle], None);
            }
            frame
                .save_png(&out_dir.join("05_gatling_spin_and_spread.png"))
                .unwrap();
        }

        // 06: Homing missile (spent turret + 50t blind smoke + locked-on target-colored smoke)
        {
            let maze = open_corridor();
            let spawns = [
                TankPose::new(maze.cell_center(Cell::new(1, 0)).unwrap(), 90.0),
                TankPose::new(maze.cell_center(Cell::new(4, 3)).unwrap(), 270.0),
            ];
            let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
            battle.debug_set_weapon(0, WeaponKind::Homing);
            let mut frame = Frame::new().unwrap();
            step_and_draw(&mut battle, &mut frame, &[fire, idle], None);
            for _ in 0..64 {
                step_and_draw(&mut battle, &mut frame, &[idle, idle], None);
            }
            frame
                .save_png(&out_dir.join("06_homing_locked_target_smoke.png"))
                .unwrap();
        }

        // 07: RC Missile (spent turret + 90 deg radial gradient 3-band radar waves + feathered smoke)
        {
            let maze = open_corridor();
            let spawns = [
                TankPose::new(maze.cell_center(Cell::new(1, 1)).unwrap(), 90.0),
                TankPose::new(maze.cell_center(Cell::new(5, 3)).unwrap(), 270.0),
            ];
            let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
            battle.debug_set_weapon(0, WeaponKind::RcMissile);
            let mut frame = Frame::new().unwrap();
            step_and_draw(&mut battle, &mut frame, &[fire, idle], None);
            for _ in 0..18 {
                step_and_draw(
                    &mut battle,
                    &mut frame,
                    &[TankInput { right: true, ..idle }, idle],
                    None,
                );
            }
            frame
                .save_png(&out_dir.join("07_rc_missile_90deg_radar_waves.png"))
                .unwrap();
        }

        // 08: Death Ray (charging orb + dual reverse-gradient arc piercing wall + lightning + WallChip)
        {
            let maze = open_corridor();
            let spawns = [
                TankPose::new(maze.cell_center(Cell::new(1, 1)).unwrap(), 90.0),
                TankPose::new(maze.cell_center(Cell::new(4, 1)).unwrap(), 270.0),
            ];
            let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
            battle.debug_set_weapon(0, WeaponKind::DeathRay);
            battle.debug_set_weapon(1, WeaponKind::DeathRay);
            let mut frame = Frame::new().unwrap();
            step_and_draw(&mut battle, &mut frame, &[fire, idle], None);
            for t in 1..=22 {
                let p2 = if t == 12 { fire } else { idle };
                step_and_draw(&mut battle, &mut frame, &[idle, p2], None);
            }
            frame
                .save_png(&out_dir.join("08_death_ray_charge_and_wall_pierce.png"))
                .unwrap();
        }

        // 09: Mine (newly laid + armed blinking warning ring + 40-fragment detonation)
        {
            let maze = open_corridor();
            let spawns = [
                TankPose::new(maze.cell_center(Cell::new(1, 0)).unwrap(), 90.0),
                TankPose::new(maze.cell_center(Cell::new(4, 0)).unwrap(), 270.0),
            ];
            let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
            battle.debug_set_weapon(0, WeaponKind::Mine);
            let mut frame = Frame::new().unwrap();
            step_and_draw(&mut battle, &mut frame, &[fire, idle], None);
            // Drive forward away from mine #1, then drop mine #2 so both armed & fresh are visible
            for _ in 0..14 {
                step_and_draw(
                    &mut battle,
                    &mut frame,
                    &[TankInput { forward: true, ..idle }, idle],
                    None,
                );
            }
            step_and_draw(&mut battle, &mut frame, &[fire, idle], None);
            // Reverse slightly so P1 triggers mine #2 or stays visible with armed ring
            for _ in 0..10 {
                step_and_draw(
                    &mut battle,
                    &mut frame,
                    &[TankInput { forward: true, ..idle }, idle],
                    None,
                );
            }
            // Show probes=true on mine frame? Keep show_probes=false to see authentic mine visuals!
            frame
                .save_png(&out_dir.join("09_mine_laid_and_armed.png"))
                .unwrap();
        }

        // 10: Shield (translucent team disc + inner white wave + 8x8 hex grid + 50-spark impact!)
        {
            let maze = open_corridor();
            let spawns = [
                TankPose::new(maze.cell_center(Cell::new(1, 0)).unwrap(), 90.0),
                TankPose::new(maze.cell_center(Cell::new(3, 0)).unwrap(), 270.0),
            ];
            let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
            battle.set_equipment(1, Some(EquipmentKind::Shield));
            let mut frame = Frame::new().unwrap();
            for _ in 0..14 {
                step_and_draw(&mut battle, &mut frame, &[idle, idle], None);
            }
            step_and_draw(&mut battle, &mut frame, &[fire, idle], None);
            // Step until bullet hits shield and triggers impact burst
            for _ in 0..35 {
                let prev_impacts = battle
                    .snapshot()
                    .equipment()
                    .iter()
                    .find_map(|eq| match eq {
                        EquipmentSnapshot::Shield { impacts, .. } => {
                            Some(impacts.iter().flatten().count())
                        }
                        _ => None,
                    })
                    .unwrap_or(0);
                step_and_draw(&mut battle, &mut frame, &[idle, idle], None);
                let cur_impacts = battle
                    .snapshot()
                    .equipment()
                    .iter()
                    .find_map(|eq| match eq {
                        EquipmentSnapshot::Shield { impacts, .. } => {
                            Some(impacts.iter().flatten().count())
                        }
                        _ => None,
                    })
                    .unwrap_or(0);
                if cur_impacts > prev_impacts {
                    // Advance 1 tick so 50 sparks and eccentric shockwave expand visibly
                    step_and_draw(&mut battle, &mut frame, &[idle, idle], None);
                    break;
                }
            }
            frame
                .save_png(&out_dir.join("10_shield_hex_impact_50_sparks.png"))
                .unwrap();
        }

        // 11: El Toro (charging white snort clouds + high-speed charge with 4-frame afterimages)
        {
            let maze = open_corridor();
            let spawns = [
                TankPose::new(maze.cell_center(Cell::new(0, 0)).unwrap(), 90.0),
                TankPose::new(maze.cell_center(Cell::new(1, 3)).unwrap(), 90.0),
            ];
            let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
            battle.set_equipment(0, Some(EquipmentKind::ElToro));
            battle.set_equipment(1, Some(EquipmentKind::ElToro));
            let mut frame = Frame::new().unwrap();
            step_and_draw(&mut battle, &mut frame, &[fire, idle], None);
            for t in 1..=14 {
                let p2 = if t == 10 { fire } else { idle };
                step_and_draw(&mut battle, &mut frame, &[idle, p2], None);
            }
            frame
                .save_png(&out_dir.join("11_el_toro_snort_and_charge.png"))
                .unwrap();
        }

        // 12: Tank destruction (polygon rotating debris + charcoal tail smoke + crates landing)
        {
            let maze = open_corridor();
            let spawns = [
                TankPose::new(maze.cell_center(Cell::new(1, 0)).unwrap(), 90.0),
                TankPose::new(maze.cell_center(Cell::new(2, 0)).unwrap(), 270.0),
            ];
            let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
            battle.debug_spawn_crate();
            battle.debug_spawn_crate();
            battle.debug_spawn_crate();
            let mut frame = Frame::new().unwrap();
            step_and_draw(&mut battle, &mut frame, &[fire, idle], None);
            for _ in 0..22 {
                step_and_draw(&mut battle, &mut frame, &[idle, idle], None);
                if !battle.snapshot().tanks()[1].alive {
                    for _ in 0..4 {
                        step_and_draw(&mut battle, &mut frame, &[idle, idle], None);
                    }
                    break;
                }
            }
            frame
                .save_png(&out_dir.join("12_tank_destroy_debris_and_crates.png"))
                .unwrap();
        }
    }

    #[test]
    fn sprite_scratch_clears_previous_pixels_when_growing_for_larger_sprite() {
        let mut small = Pixmap::new(32, 32).unwrap();
        small.fill(color(0xFF0000, 255));
        let small_sprite = Sprite {
            image: small,
            offset: (-4.0, -4.0),
        };
        let mut large = Pixmap::new(64, 64).unwrap();
        // Paint only a small center dot so corners of the larger sprite must stay transparent.
        if let Some(rect) = Rect::from_xywh(28.0, 28.0, 8.0, 8.0) {
            let paint = Paint {
                shader: tiny_skia::Shader::SolidColor(color(0x00FF00, 255)),
                ..Paint::default()
            };
            large.fill_rect(rect, &paint, Transform::identity(), None);
        }
        let large_sprite = Sprite {
            image: large,
            offset: (-8.0, -8.0),
        };
        let mut scene = Pixmap::new(80, 80).unwrap();
        scene.fill(color(0xE6E6E6, 255));
        let mut canvas = Canvas {
            scene: &mut scene,
            transform: Transform::identity(),
        };
        let mut scratch = Vec::new();
        canvas.sprite(
            &small_sprite,
            TankPose::new(Point::new(20.0, 20.0), 0.0),
            0.5,
            1.0,
            &mut scratch,
        );
        canvas.sprite(
            &large_sprite,
            TankPose::new(Point::new(56.0, 56.0), 45.0),
            0.5,
            1.0,
            &mut scratch,
        );
        // Corner near the larger rotated sprite must remain clean floor gray (0xE6), never red!
        let corner = scene.pixel(51, 51).unwrap();
        assert_eq!(corner.red(), 0xE6);
        assert_eq!(corner.green(), 0xE6);
        assert_eq!(corner.blue(), 0xE6);
    }

    #[test]
    fn filter_display_pings_deduplicates_stacked_same_team_pings_and_keeps_newest() {
        let scale = 50.0;
        // 2.2 * scale = 110.0
        let pings = vec![
            TeamPing {
                sender: 0,
                team: 1,
                tick: 90,
                kind: TeamPingKind::Focus { target: 4 },
                position: Point::new(100.0, 100.0),
            },
            // Same team, within 2.2 * scale (distance 60 <= 110), fresher -> supersedes older stacked ping
            TeamPing {
                sender: 1,
                team: 1,
                tick: 96,
                kind: TeamPingKind::TakeCrate,
                position: Point::new(160.0, 100.0),
            },
            // Same team, same kind (TakeCrate) far away but older -> deduped by kind
            TeamPing {
                sender: 2,
                team: 1,
                tick: 92,
                kind: TeamPingKind::TakeCrate,
                position: Point::new(500.0, 500.0),
            },
            // Different team at the exact same spot -> must NOT be deduplicated against team 1
            TeamPing {
                sender: 4,
                team: 2,
                tick: 94,
                kind: TeamPingKind::Focus { target: 0 },
                position: Point::new(160.0, 100.0),
            },
        ];

        let kept = filter_display_pings(&pings, 100, scale);
        assert_eq!(kept.len(), 2);
        assert!(kept
            .iter()
            .any(|p| p.team == 1 && p.tick == 96 && matches!(p.kind, TeamPingKind::TakeCrate)));
        assert!(kept
            .iter()
            .any(|p| p.team == 2 && p.tick == 94 && matches!(p.kind, TeamPingKind::Focus { target: 0 })));
    }

    #[test]
    fn filter_display_pings_enforces_per_team_and_total_caps_by_urgency() {
        let scale = 50.0;
        let mut pings = Vec::new();
        // 12 well-separated pings across 3 teams (4 per team)
        for team in 1u8..=3 {
            let y = f64::from(team) * 300.0;
            pings.push(TeamPing {
                sender: usize::from(team) * 4,
                team,
                tick: 99,
                kind: TeamPingKind::HoldLine,
                position: Point::new(50.0, y),
            });
            pings.push(TeamPing {
                sender: usize::from(team) * 4 + 1,
                team,
                tick: 98,
                kind: TeamPingKind::Retreat,
                position: Point::new(250.0, y),
            });
            pings.push(TeamPing {
                sender: usize::from(team) * 4 + 2,
                team,
                tick: 95,
                kind: TeamPingKind::TakeCrate,
                position: Point::new(450.0, y),
            });
            pings.push(TeamPing {
                sender: usize::from(team) * 4 + 3,
                team,
                tick: 92 + u64::from(team),
                kind: if team == 2 {
                    TeamPingKind::MineWarning
                } else {
                    TeamPingKind::Focus { target: 0 }
                },
                position: Point::new(650.0, y),
            });
        }
        assert_eq!(pings.len(), 12);

        let kept = filter_display_pings(&pings, 100, scale);
        assert!(kept.len() <= 4, "expected total cap <= 4, got {}", kept.len());
        assert_eq!(kept.len(), 4);
        for team in 1u8..=3 {
            let team_n = kept.iter().filter(|p| p.team == team).count();
            assert!(team_n <= 2, "expected <= 2 pings for team {team}, got {team_n}");
        }
        // All 3 urgency-3 pings (Focus / MineWarning) must be kept ahead of TakeCrate / HoldLine / Retreat
        let high_urgency_count = kept
            .iter()
            .filter(|p| matches!(p.kind, TeamPingKind::Focus { .. } | TeamPingKind::MineWarning))
            .count();
        assert_eq!(high_urgency_count, 3);
        assert!(kept.iter().any(|p| matches!(p.kind, TeamPingKind::TakeCrate)));
        assert!(!kept
            .iter()
            .any(|p| matches!(p.kind, TeamPingKind::HoldLine | TeamPingKind::Retreat)));
    }

    #[test]
    fn filter_display_pings_drops_pings_older_than_45_ticks() {
        let scale = 50.0;
        let current_tick = 100;
        let pings = vec![
            TeamPing {
                sender: 0,
                team: 1,
                tick: 54, // age 46 -> dropped
                kind: TeamPingKind::Focus { target: 1 },
                position: Point::new(100.0, 100.0),
            },
            TeamPing {
                sender: 1,
                team: 1,
                tick: 55, // age 45 -> kept
                kind: TeamPingKind::MineWarning,
                position: Point::new(300.0, 100.0),
            },
            TeamPing {
                sender: 2,
                team: 2,
                tick: 105, // future tick -> dropped
                kind: TeamPingKind::TakeCrate,
                position: Point::new(500.0, 100.0),
            },
        ];

        let kept = filter_display_pings(&pings, current_tick, scale);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].tick, 55);
        assert!(matches!(kept[0].kind, TeamPingKind::MineWarning));
    }

    #[test]
    fn set_show_team_pings_false_disables_ping_rendering() {
        let battle = Battle::new_random_round(2, BattleSettings::default(), None, 41).unwrap();
        let snapshot = battle.snapshot();
        let size = (1280, 720);
        let ping_pos = snapshot.tanks()[0].pose.position;
        let ping = TeamPing {
            sender: 0,
            team: 1,
            tick: snapshot.tick(),
            kind: TeamPingKind::Focus { target: 1 },
            position: ping_pos,
        };

        let mut frame = Frame::with_hud(HudCache::default(), None);
        frame.set_arena_mode(true);
        assert!(frame.show_team_pings());

        // Baseline: no pings
        frame.set_active_pings(&[]);
        frame
            .draw(RenderFrame::still(&snapshot), false, None, size)
            .unwrap();
        let no_ping_pixels = frame.pixels().to_vec();

        // With pings enabled -> visibly draws ping marker
        frame.set_active_pings(&[ping]);
        frame
            .draw(RenderFrame::still(&snapshot), false, None, size)
            .unwrap();
        let with_ping_pixels = frame.pixels().to_vec();
        assert_ne!(no_ping_pixels, with_ping_pixels);

        // Disabled via set_show_team_pings(false) -> skips ping overlay completely
        frame.set_show_team_pings(false);
        assert!(!frame.show_team_pings());
        frame
            .draw(RenderFrame::still(&snapshot), false, None, size)
            .unwrap();
        assert_eq!(frame.pixels(), no_ping_pixels.as_slice());
    }
}
