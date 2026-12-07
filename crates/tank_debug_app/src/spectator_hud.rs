//! Sleek 4399-aesthetic Spectator & Replay HUD overlay (Kill Feed, overhead labels, trails, replay bar).

use std::collections::{HashMap, VecDeque};
use std::env;
use std::fs;
use std::path::PathBuf;

use tank_core::config::{HEIGHTTOBOTTOM, MOVIEHEIGHT, MOVIEWIDTH};
use tank_core::{
    EquipmentSnapshot, Hit, Point, ProjectileKind, RenderSnapshot, RoundPhase, TankId, WeaponKind,
};
use tiny_skia::{
    Color, FillRule, LineCap, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform,
};
use ttf_parser::{Face, OutlineBuilder};

use crate::interpolate::RenderFrame;

const STAGE_W: f32 = MOVIEWIDTH as f32;
const STAGE_H: f32 = MOVIEHEIGHT as f32;
const ARENA_H: f32 = (MOVIEHEIGHT - HEIGHTTOBOTTOM) as f32;

pub const MAX_KILL_FEED: usize = 4;
pub const KILL_FEED_LIFETIME_SECS: f32 = 3.5;
pub const MAX_TRAIL_TICKS: usize = 30;
const MAX_THOUGHT_DISPLAY_CHARS: usize = 26;

// Replay bar layout inside the unused bottom 28px strip (y = 452..480)
const BAR_Y: f32 = STAGE_H - 28.0;
const BAR_H: f32 = 28.0;
const TRACK_X: f32 = 212.0;
const TRACK_W: f32 = STAGE_W - TRACK_X - 16.0;
const TRACK_Y: f32 = BAR_Y + 11.0;
const TRACK_H: f32 = 6.0;

#[derive(Clone, Debug, PartialEq)]
pub struct KillFeedEntry {
    pub killer_id: TankId,
    pub killer_name: String,
    pub victim_id: TankId,
    pub victim_name: String,
    pub weapon_label: String,
    pub is_self: bool,
    pub age_secs: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReplayBarState {
    pub current_tick: u32,
    pub total_ticks: u32,
    pub speed_label: &'static str,
    pub paused: bool,
    pub kill_ticks: Vec<u32>,
    pub takeover_slot: Option<usize>,
    pub takeover_name: Option<String>,
    pub takeover_origin_tick: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LabelMode {
    /// Default: above-tank ultra-translucent floating label with Name + Ammo Pips + live Chinese thought.
    /// Melts background almost invisible in close combat / near hazards while keeping haloed thoughts readable.
    #[default]
    FloatingTranslucent,
    /// Compact translucent 1-line `[● Name ●●●●●]` above tank (no thought line).
    CompactNameOnly,
    /// Hides all overhead labels.
    Hidden,
}

impl LabelMode {
    pub fn cycle(&mut self) {
        *self = match self {
            Self::FloatingTranslucent => Self::CompactNameOnly,
            Self::CompactNameOnly => Self::Hidden,
            Self::Hidden => Self::FloatingTranslucent,
        };
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::FloatingTranslucent => "透标",
            Self::CompactNameOnly => "精简",
            Self::Hidden => "关",
        }
    }
}

/// Overlay state passed into `Frame::render_with_spectator`.
#[derive(Clone, Debug, Default)]
pub struct SpectatorOverlay {
    pub label_mode: LabelMode,
    pub show_trails: bool,
    pub show_kill_feed: bool,
    pub names: Vec<String>,
    pub thoughts: Vec<Option<String>>,
    pub kill_feed: VecDeque<KillFeedEntry>,
    pub trails: Vec<VecDeque<Point>>,
    pub replay_bar: Option<ReplayBarState>,
}

impl SpectatorOverlay {
    pub fn new(names: Vec<String>, show_labels: bool) -> Self {
        let count = names.len();
        Self {
            label_mode: if show_labels {
                LabelMode::FloatingTranslucent
            } else {
                LabelMode::Hidden
            },
            show_trails: false,
            show_kill_feed: true,
            names,
            thoughts: vec![None; count],
            kill_feed: VecDeque::with_capacity(MAX_KILL_FEED + 1),
            trails: vec![VecDeque::with_capacity(MAX_TRAIL_TICKS); count],
            replay_bar: None,
        }
    }

    pub fn set_names(&mut self, names: Vec<String>) {
        let count = names.len();
        self.names = names;
        if self.thoughts.len() < count {
            self.thoughts.resize(count, None);
        }
        if self.trails.len() < count {
            self.trails
                .resize_with(count, || VecDeque::with_capacity(MAX_TRAIL_TICKS));
        }
    }

    pub fn set_thought(&mut self, slot: usize, thought: Option<String>) {
        if slot >= self.thoughts.len() {
            self.thoughts.resize(slot + 1, None);
        }
        self.thoughts[slot] = thought.and_then(|s| {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(truncate_chars(trimmed, MAX_THOUGHT_DISPLAY_CHARS))
            }
        });
    }

    pub fn clear_thoughts(&mut self) {
        for slot in &mut self.thoughts {
            *slot = None;
        }
    }

    pub fn clear_trails(&mut self) {
        for trail in &mut self.trails {
            trail.clear();
        }
    }

    pub fn clear_kill_feed(&mut self) {
        self.kill_feed.clear();
    }

    pub fn advance_time(&mut self, dt_secs: f32) {
        if dt_secs <= 0.0 {
            return;
        }
        for entry in &mut self.kill_feed {
            entry.age_secs += dt_secs;
        }
        while self
            .kill_feed
            .front()
            .is_some_and(|e| e.age_secs >= KILL_FEED_LIFETIME_SECS)
        {
            self.kill_feed.pop_front();
        }
    }

    /// Samples each alive tank's current position into its 30-tick breadcrumb ring buffer.
    pub fn record_trails(&mut self, snapshot: &RenderSnapshot) {
        let count = snapshot.tanks().len();
        if self.trails.len() != count {
            self.trails
                .resize_with(count, || VecDeque::with_capacity(MAX_TRAIL_TICKS));
        }
        for tank in snapshot.tanks() {
            let Some(trail) = self.trails.get_mut(tank.id) else {
                continue;
            };
            if !tank.alive {
                trail.clear();
                continue;
            }
            let pos = tank.pose.position;
            let moved_enough = trail.back().map_or(true, |prev| {
                let dx = pos.x - prev.x;
                let dy = pos.y - prev.y;
                dx * dx + dy * dy >= 0.04
            });
            if moved_enough {
                if trail.len() >= MAX_TRAIL_TICKS {
                    trail.pop_front();
                }
                trail.push_back(pos);
            }
        }
    }

    /// Records kill feed cards from deterministic `Hit` events on a tick transition.
    pub fn record_hits(&mut self, before: &RenderSnapshot, after: &RenderSnapshot, hits: &[Hit]) {
        for &hit in hits {
            let is_self = hit.owner == hit.victim;
            let killer_name = self.tank_name(hit.owner);
            let victim_name = self.tank_name(hit.victim);
            let weapon_label = if is_self {
                "Self".to_string()
            } else {
                infer_weapon_tag(hit, before, after).to_string()
            };
            if self.kill_feed.len() >= MAX_KILL_FEED {
                self.kill_feed.pop_front();
            }
            self.kill_feed.push_back(KillFeedEntry {
                killer_id: hit.owner,
                killer_name,
                victim_id: hit.victim,
                victim_name,
                weapon_label,
                is_self,
                age_secs: 0.0,
            });
        }
    }

    pub fn tank_name(&self, id: TankId) -> String {
        self.names
            .get(id)
            .filter(|s| !s.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| format!("P{}", id + 1))
    }

    /// Hit-tests a stage-coordinate click against the replay progress track.
    pub fn replay_bar_hit_test(stage_x: f32, stage_y: f32, total_ticks: u32) -> Option<u32> {
        if total_ticks == 0 {
            return None;
        }
        if stage_y >= BAR_Y && stage_y <= STAGE_H && stage_x >= TRACK_X - 4.0 && stage_x <= TRACK_X + TRACK_W + 4.0 {
            let ratio = ((stage_x - TRACK_X) / TRACK_W).clamp(0.0, 1.0);
            Some((ratio * total_ticks as f32).round() as u32)
        } else {
            None
        }
    }
}

struct CachedGlyph {
    outline: Option<Path>,
    advance: f32,
}

/// On-demand vector glyph cache supporting arbitrary ASCII & CJK bot names and thought strings.
pub struct SpectatorFont {
    font_data: Option<Vec<u8>>,
    glyphs: HashMap<char, CachedGlyph>,
}

impl Default for SpectatorFont {
    fn default() -> Self {
        Self::load()
    }
}

impl SpectatorFont {
    pub fn load() -> Self {
        let mut paths = Vec::new();
        if let Some(windows) = env::var_os("WINDIR") {
            let fonts = PathBuf::from(windows).join("Fonts");
            paths.extend(
                ["msyhbd.ttc", "msyh.ttc", "simhei.ttf", "simsun.ttc"]
                    .map(|file| fonts.join(file)),
            );
        }
        paths.extend([
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc"),
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
            PathBuf::from("/System/Library/Fonts/PingFang.ttc"),
        ]);
        let font_data = paths.into_iter().find_map(|path| {
            let data = fs::read(path).ok()?;
            Face::parse(&data, 0).ok()?;
            Some(data)
        });
        Self {
            font_data,
            glyphs: HashMap::new(),
        }
    }

    fn ensure_chars(&mut self, text: &str) {
        let Some(data) = self.font_data.as_deref() else {
            return;
        };
        if text.chars().all(|ch| self.glyphs.contains_key(&ch)) {
            return;
        }
        let Ok(face) = Face::parse(data, 0) else {
            return;
        };
        let factor = 1.0 / f32::from(face.units_per_em());
        for ch in text.chars() {
            if self.glyphs.contains_key(&ch) {
                continue;
            }
            let glyph = if let Some(gid) = face.glyph_index(ch) {
                let mut builder = GlyphBuilder {
                    path: PathBuilder::new(),
                    factor,
                };
                face.outline_glyph(gid, &mut builder);
                CachedGlyph {
                    outline: builder.path.finish(),
                    advance: f32::from(face.glyph_hor_advance(gid).unwrap_or(0)) * factor,
                }
            } else {
                CachedGlyph {
                    outline: None,
                    advance: 0.45,
                }
            };
            self.glyphs.insert(ch, glyph);
        }
    }

    fn measure(&mut self, text: &str, size: f32) -> f32 {
        self.ensure_chars(text);
        text.chars()
            .filter_map(|ch| self.glyphs.get(&ch))
            .map(|g| g.advance * size)
            .sum()
    }

    fn draw_text(
        &mut self,
        scene: &mut Pixmap,
        transform: Transform,
        (mut x, baseline_y): (f32, f32),
        size: f32,
        text: &str,
        rgb: u32,
        opacity: u8,
    ) {
        if opacity == 0 || text.is_empty() {
            return;
        }
        self.ensure_chars(text);
        let p = paint(rgb, opacity);
        for ch in text.chars() {
            let Some(glyph) = self.glyphs.get(&ch) else {
                continue;
            };
            if let Some(outline) = &glyph.outline {
                let t = transform.pre_concat(Transform::from_row(
                    size,
                    0.0,
                    0.0,
                    -size,
                    x,
                    baseline_y,
                ));
                scene.fill_path(outline, &p, FillRule::Winding, t, None);
            }
            x += glyph.advance * size;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_halo(
        &mut self,
        scene: &mut Pixmap,
        transform: Transform,
        (x, baseline_y): (f32, f32),
        size: f32,
        text: &str,
        rgb: u32,
        opacity: u8,
        halo_rgb: u32,
        halo_opacity: u8,
        halo_offset: f32,
    ) {
        if opacity == 0 || text.is_empty() {
            return;
        }
        self.ensure_chars(text);
        if halo_opacity > 0 && halo_offset > 0.0 {
            for (dx, dy) in [
                (-halo_offset, 0.0),
                (halo_offset, 0.0),
                (0.0, -halo_offset),
                (0.0, halo_offset),
            ] {
                self.draw_text(
                    scene,
                    transform,
                    (x + dx, baseline_y + dy),
                    size,
                    text,
                    halo_rgb,
                    halo_opacity,
                );
            }
        }
        self.draw_text(scene, transform, (x, baseline_y), size, text, rgb, opacity);
    }
}

struct GlyphBuilder {
    path: PathBuilder,
    factor: f32,
}

impl OutlineBuilder for GlyphBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(x * self.factor, y * self.factor);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(x * self.factor, y * self.factor);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        let f = self.factor;
        self.path.quad_to(a * f, b * f, x * f, y * f);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        let f = self.factor;
        self.path
            .cubic_to(a * f, b * f, c * f, d * f, x * f, y * f);
    }
    fn close(&mut self) {
        self.path.close();
    }
}

/// Draws faint team-colored breadcrumb movement trails in world space (called under tanks).
pub fn draw_trails(
    scene: &mut Pixmap,
    world_transform: Transform,
    overlay: &SpectatorOverlay,
    snapshot: &RenderSnapshot,
    origin: Point,
    laika: bool,
) {
    if !overlay.show_trails {
        return;
    }
    let unit = (snapshot.scale() / 50.0) as f32;
    for (id, trail) in overlay.trails.iter().enumerate() {
        if trail.is_empty() {
            continue;
        }
        let rgb = team_accent_color_for_snapshot(id, snapshot, laika);
        let len = trail.len() as f32;
        for (idx, pos) in trail.iter().enumerate() {
            let t = (idx as f32 + 1.0) / len;
            let alpha = (18.0 + 96.0 * t * t).clamp(12.0, 125.0) as u8;
            let radius = (1.1 + 1.65 * t) * unit;
            let cx = (pos.x + origin.x) as f32;
            let cy = (pos.y + origin.y) as f32;
            if let Some(circle) = PathBuilder::from_circle(cx, cy, radius) {
                scene.fill_path(
                    &circle,
                    &paint(rgb, alpha),
                    FillRule::Winding,
                    world_transform,
                    None,
                );
            }
        }
    }
}

/// Draws overhead labels, Kill Feed cards, Replay Progress Bar, and Endgame Takeover banner.
pub fn draw_overlay(
    scene: &mut Pixmap,
    font: &mut SpectatorFont,
    stage_transform: Transform,
    world_transform: Transform,
    frame: RenderFrame<'_>,
    origin: Point,
    overlay: &SpectatorOverlay,
    laika: bool,
) {
    let snapshot = frame.snapshot;
    let count = snapshot.tanks().len();
    let is_classic_3v3 = is_classic_3v3_snapshot(snapshot);

    if count >= 2 && !is_classic_3v3 {
        draw_multi_tank_score_strip(
            scene,
            font,
            stage_transform,
            snapshot,
            overlay,
            laika,
        );
    }

    if overlay.label_mode != LabelMode::Hidden {
        draw_overhead_labels(
            scene,
            font,
            world_transform,
            frame,
            origin,
            overlay,
            laika,
        );
    }

    if overlay.show_kill_feed && !overlay.kill_feed.is_empty() {
        draw_kill_feed(scene, font, stage_transform, overlay, snapshot, laika);
    }

    if let Some(bar) = overlay.replay_bar.as_ref() {
        draw_replay_bar(scene, font, stage_transform, bar);
    }
}

const LABEL_MARGIN: f32 = 4.0;
const LABEL_GAP_X: f32 = 2.0;
const LABEL_GAP_Y: f32 = 3.0;
const LABEL_EPS: f32 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq)]
struct LabelRect {
    id: TankId,
    x0: f32,
    y0: f32,
    w: f32,
    h: f32,
}

impl LabelRect {
    fn x1(self) -> f32 {
        self.x0 + self.w
    }

    fn y1(self) -> f32 {
        self.y0 + self.h
    }
}

fn label_rects_overlap(x0: f32, y0: f32, w: f32, h: f32, other: LabelRect) -> bool {
    x0 + LABEL_EPS < other.x1() + LABEL_GAP_X
        && x0 + w + LABEL_GAP_X > other.x0 + LABEL_EPS
        && y0 + LABEL_EPS < other.y1() + LABEL_GAP_Y
        && y0 + h + LABEL_GAP_Y > other.y0 + LABEL_EPS
}

/// Deterministically nudges overlapping overhead label pills apart vertically or horizontally inside bounds.
fn resolve_overhead_label_overlaps(
    rects: &mut [LabelRect],
    min_x: f32,
    max_right: f32,
    min_y: f32,
    max_bottom: f32,
) {
    rects.sort_by(|a, b| {
        a.y0.total_cmp(&b.y0)
            .then_with(|| a.x0.total_cmp(&b.x0))
            .then_with(|| a.id.cmp(&b.id))
    });

    for i in 0..rects.len() {
        let mut rect = rects[i];
        let max_x = (max_right - rect.w).max(min_x);
        let max_y = (max_bottom - rect.h).max(min_y);
        rect.x0 = rect.x0.clamp(min_x, max_x);
        rect.y0 = rect.y0.clamp(min_y, max_y);
        let placed = &rects[..i];

        if placed
            .iter()
            .any(|&other| label_rects_overlap(rect.x0, rect.y0, rect.w, rect.h, other))
        {
            let desired_x = rect.x0;
            let desired_y = rect.y0;
            let step_y = rect.h + LABEL_GAP_Y;
            let mut candidates: Vec<(f32, f32)> = Vec::with_capacity(placed.len() * 6 + 12);

            for &other in placed {
                // Vertical nudges (above / below colliding label)
                candidates.push((desired_x, other.y0 - step_y));
                candidates.push((desired_x, other.y1() + LABEL_GAP_Y));
                // Horizontal nudges (left / right of colliding label)
                let left_x = other.x0 - rect.w - LABEL_GAP_X;
                let right_x = other.x1() + LABEL_GAP_X;
                candidates.push((left_x, desired_y));
                candidates.push((right_x, desired_y));
                candidates.push((left_x, other.y0));
                candidates.push((right_x, other.y0));
            }
            for k in 1..=(placed.len() + 2) {
                let delta = k as f32 * step_y;
                candidates.push((desired_x, desired_y - delta));
                candidates.push((desired_x, desired_y + delta));
            }
            candidates.push((desired_x, min_y));
            candidates.push((desired_x, max_y));

            let mut best: Option<(f32, f32, f32)> = None;
            for (cand_x, cand_y) in candidates {
                if cand_x < min_x - LABEL_EPS
                    || cand_x > max_x + LABEL_EPS
                    || cand_y < min_y - LABEL_EPS
                    || cand_y > max_y + LABEL_EPS
                {
                    continue;
                }
                let x = cand_x.clamp(min_x, max_x);
                let y = cand_y.clamp(min_y, max_y);
                if placed
                    .iter()
                    .any(|&other| label_rects_overlap(x, y, rect.w, rect.h, other))
                {
                    continue;
                }
                let dx = (x - desired_x).abs();
                let dy = (y - desired_y).abs();
                // Prefer compact vertical shifts first, falling back smoothly to horizontal nudges when closer.
                let score = (dx * 0.9).hypot(dy) + if y > desired_y { 0.25 } else { 0.0 };
                if best.map_or(true, |(_, _, best_score)| score < best_score) {
                    best = Some((x, y, score));
                }
            }

            if let Some((best_x, best_y, _)) = best {
                rect.x0 = best_x;
                rect.y0 = best_y;
            }
        }

        rects[i] = rect;
    }
}

fn point_dist_sq_to_rect(px: f32, py: f32, rect: LabelRect) -> f32 {
    let cx = px.clamp(rect.x0, rect.x1());
    let cy = py.clamp(rect.y0, rect.y1());
    let dx = px - cx;
    let dy = py - cy;
    dx * dx + dy * dy
}

fn compute_label_fade(
    frame: RenderFrame<'_>,
    origin: Point,
    tank_id: TankId,
    tank_pos: Point,
    label_rect: LabelRect,
    scale: f32,
) -> bool {
    let snapshot = frame.snapshot;
    let my_team = snapshot.team_of(tank_id);
    let mut min_enemy_dist = f32::INFINITY;
    let mut min_ally_dist = f32::INFINITY;
    for other in snapshot.tanks().iter().filter(|o| o.alive && o.id != tank_id) {
        let op = frame.tank_pose(other.id, other.pose).position;
        let dist = ((op.x - tank_pos.x) as f32).hypot((op.y - tank_pos.y) as f32);
        let is_teammate = my_team.is_some() && my_team == snapshot.team_of(other.id);
        if is_teammate {
            min_ally_dist = min_ally_dist.min(dist);
        } else {
            min_enemy_dist = min_enemy_dist.min(dist);
        }
    }
    let combat_close = min_enemy_dist < 2.4 * scale || min_ally_dist < 1.1 * scale;
    if combat_close {
        return true;
    }

    let hazard_thresh_sq = (1.35 * scale) * (1.35 * scale);
    let bullet_near = snapshot.bullets().iter().enumerate().any(|(i, b)| {
        let bp = frame.bullet_position(i, b.position);
        point_dist_sq_to_rect((bp.x + origin.x) as f32, (bp.y + origin.y) as f32, label_rect)
            < hazard_thresh_sq
    });
    if bullet_near {
        return true;
    }
    let projectile_near = snapshot.projectiles().iter().enumerate().any(|(i, &p)| {
        let pp = frame.projectile(i, p).position;
        point_dist_sq_to_rect((pp.x + origin.x) as f32, (pp.y + origin.y) as f32, label_rect)
            < hazard_thresh_sq
    });
    if projectile_near {
        return true;
    }
    snapshot.mines().iter().any(|m| {
        m.opacity > 0.0
            && point_dist_sq_to_rect(
                (m.position.x + origin.x) as f32,
                (m.position.y + origin.y) as f32,
                label_rect,
            ) < hazard_thresh_sq
    })
}

fn overhead_label_anchor_y(tank_screen_y: f32, scale: f32, pill_h: f32) -> f32 {
    let above_y = tank_screen_y - scale * 0.60 - pill_h;
    if above_y < LABEL_MARGIN {
        // Near top arena wall: auto-flip cleanly below the tank hull so we never obscure the tank.
        (tank_screen_y + scale * 0.60)
            .clamp(LABEL_MARGIN, (ARENA_H - pill_h - LABEL_MARGIN).max(LABEL_MARGIN))
    } else {
        above_y.clamp(LABEL_MARGIN, (ARENA_H - pill_h - LABEL_MARGIN).max(LABEL_MARGIN))
    }
}

fn draw_overhead_labels(
    scene: &mut Pixmap,
    font: &mut SpectatorFont,
    world_transform: Transform,
    frame: RenderFrame<'_>,
    origin: Point,
    overlay: &SpectatorOverlay,
    laika: bool,
) {
    struct PreparedLabel<'a> {
        rect: LabelRect,
        tank_pos: Point,
        header: String,
        thought: Option<&'a str>,
        weapon: WeaponKind,
        live_bullets: usize,
        mines_left: u32,
        pips_w: f32,
        pip_radius: f32,
        pip_step: f32,
        is_you: bool,
        accent: u32,
        pad_x: f32,
        dot_pad: f32,
        dot_r: f32,
        header_size: f32,
        thought_size: f32,
    }

    let snapshot = frame.snapshot;
    let count = snapshot.tanks().len();
    let scale = snapshot.scale() as f32;
    let takeover_slot = overlay.replay_bar.as_ref().and_then(|b| b.takeover_slot);
    let mode = overlay.label_mode;
    if mode == LabelMode::Hidden {
        return;
    }

    let ultra_compact = count >= 9;
    let header_size = if ultra_compact { 6.5_f32 } else { 7.4_f32 };
    let thought_size = if ultra_compact { 5.8_f32 } else { 6.6_f32 };
    let pad_x = if ultra_compact { 2.6_f32 } else { 3.2_f32 };
    let dot_r = if ultra_compact { 1.65_f32 } else { 1.9_f32 };
    let dot_pad = if ultra_compact { 5.6_f32 } else { 6.6_f32 };
    let pip_gap = if ultra_compact { 2.8_f32 } else { 3.6_f32 };
    let pip_radius = if ultra_compact { 1.3_f32 } else { 1.55_f32 };
    let pip_step = if ultra_compact { 3.4_f32 } else { 4.1_f32 };

    let mut labels: Vec<PreparedLabel<'_>> = Vec::with_capacity(count);
    for tank in snapshot.tanks().iter().filter(|t| t.alive) {
        let pose = frame.tank_pose(tank.id, tank.pose);
        let cx = (pose.position.x + origin.x) as f32;
        let tank_screen_y = (pose.position.y + origin.y) as f32;

        let raw_name = overlay.tank_name(tank.id);
        let name = if let Some(team) = snapshot.team_of(tank.id) {
            let (_, prefix, _, _) = team_badge_meta(team);
            format!("{prefix}{raw_name}")
        } else {
            raw_name
        };
        let weapon_tag = short_weapon_tag(tank.weapon);
        let is_you = takeover_slot == Some(tank.id);

        let header = if is_you {
            if weapon_tag.is_empty() {
                format!("★{name}")
            } else {
                format!("★{name} [{weapon_tag}]")
            }
        } else if weapon_tag.is_empty() {
            name
        } else {
            format!("{name} [{weapon_tag}]")
        };

        let raw_thought = overlay
            .thoughts
            .get(tank.id)
            .and_then(Option::as_deref)
            .filter(|s| !s.is_empty());

        let thought = match mode {
            LabelMode::FloatingTranslucent => raw_thought,
            LabelMode::CompactNameOnly => None,
            LabelMode::Hidden => unreachable!(),
        };

        let pill_h = if thought.is_some() {
            if ultra_compact { 16.2 } else { 18.4 }
        } else if ultra_compact {
            9.6
        } else {
            10.6
        };
        let header_w = font.measure(&header, header_size);
        let thought_w = thought.map_or(0.0, |t| font.measure(t, thought_size));
        let pips_w = overhead_pips_width(tank.weapon, pip_radius, pip_step);
        let pill_w = (header_w + dot_pad + pip_gap + pips_w).max(thought_w) + pad_x * 2.0;

        let x = (cx - pill_w / 2.0)
            .clamp(LABEL_MARGIN, (STAGE_W - pill_w - LABEL_MARGIN).max(LABEL_MARGIN));
        let y = overhead_label_anchor_y(tank_screen_y, scale, pill_h);
        let accent = team_accent_color_for_snapshot(tank.id, snapshot, laika);

        labels.push(PreparedLabel {
            rect: LabelRect {
                id: tank.id,
                x0: x,
                y0: y,
                w: pill_w,
                h: pill_h,
            },
            tank_pos: pose.position,
            header,
            thought,
            weapon: tank.weapon,
            live_bullets: tank.live_bullets,
            mines_left: tank.mines_left,
            pips_w,
            pip_radius,
            pip_step,
            is_you,
            accent,
            pad_x,
            dot_pad,
            dot_r,
            header_size,
            thought_size,
        });
    }

    let mut rects: Vec<LabelRect> = labels.iter().map(|l| l.rect).collect();
    resolve_overhead_label_overlaps(
        &mut rects,
        LABEL_MARGIN,
        STAGE_W - LABEL_MARGIN,
        LABEL_MARGIN,
        ARENA_H - LABEL_MARGIN,
    );
    for resolved in rects {
        if let Some(label) = labels.iter_mut().find(|l| l.rect.id == resolved.id) {
            label.rect = resolved;
        }
    }

    for label in labels {
        let fade = compute_label_fade(
            frame,
            origin,
            label.rect.id,
            label.tank_pos,
            label.rect,
            scale,
        );
        // Ultra-translucent anti-obstruction palette:
        // - Normal distance: light frosted tint (bg ~54, border ~76) + crisp haloed text (~215)
        // - Close duel / hazard near label box: pill melts almost invisible (bg ~16, border ~26),
        //   while haloed text stays readable (~155 / halo ~125) and thoughts are NEVER hidden!
        let (bg_alpha, border_alpha, text_alpha, thought_alpha, halo_alpha, pips_alpha, dot_alpha) =
            if fade {
                (16_u8, 26_u8, 155_u8, 155_u8, 125_u8, 150_u8, 160_u8)
            } else {
                (54_u8, 76_u8, 215_u8, 212_u8, 175_u8, 220_u8, 225_u8)
            };

        let x = label.rect.x0;
        let y = label.rect.y0;
        let pill_w = label.rect.w;
        let pill_h = label.rect.h;
        let bg_rgb = if label.is_you { 0xFFF9E6 } else { 0xFFFFFF };
        let border_rgb = if label.is_you { 0xE67E22 } else { 0xA8B3C2 };

        fill_rounded_rect(
            scene,
            world_transform,
            x,
            y,
            pill_w,
            pill_h,
            2.4,
            bg_rgb,
            bg_alpha,
        );
        stroke_rounded_rect(
            scene,
            world_transform,
            x,
            y,
            pill_w,
            pill_h,
            2.4,
            border_rgb,
            border_alpha,
            if label.is_you { 1.0 } else { 0.65 },
        );

        let header_mid_y = y + if label.thought.is_some() { 5.4 } else { pill_h * 0.5 };
        // Crisp team dot next to name
        if let Some(dot) = PathBuilder::from_circle(
            x + label.pad_x + label.dot_r,
            header_mid_y,
            label.dot_r,
        ) {
            scene.fill_path(
                &dot,
                &paint(label.accent, dot_alpha),
                FillRule::Winding,
                world_transform,
                None,
            );
        }

        font.draw_text_halo(
            scene,
            world_transform,
            (
                x + label.pad_x + label.dot_pad - 0.8,
                header_mid_y + label.header_size * 0.34,
            ),
            label.header_size,
            &label.header,
            0x181E27,
            text_alpha,
            0xFFFFFF,
            halo_alpha,
            0.60,
        );

        // Right-aligned mini ammo pips on the header row
        let pips_left_x = x + pill_w - label.pad_x - label.pips_w;
        draw_mini_ammo_pips(
            scene,
            world_transform,
            pips_left_x,
            header_mid_y,
            label.weapon,
            label.live_bullets,
            label.mines_left,
            true,
            label.accent,
            label.pip_radius,
            label.pip_step,
            pips_alpha,
        );

        if let Some(th) = label.thought {
            font.draw_text_halo(
                scene,
                world_transform,
                (x + label.pad_x, y + 15.6),
                label.thought_size,
                th,
                0x223044,
                thought_alpha,
                0xFFFFFF,
                halo_alpha,
                0.55,
            );
        }
    }
}

fn overhead_pips_width(weapon: WeaponKind, radius: f32, step: f32) -> f32 {
    match weapon {
        WeaponKind::Bullet => 4.0 * step + radius * 2.0,
        WeaponKind::Mine => 2.0 * step + radius * 2.0,
        _ => radius * 2.0 + 2.2,
    }
}

fn scale_alpha(base: u8, opacity: u8) -> u8 {
    ((u16::from(base) * u16::from(opacity) + 127) / 255) as u8
}

#[allow(clippy::too_many_arguments)]
fn draw_mini_ammo_pips(
    scene: &mut Pixmap,
    transform: Transform,
    left_x: f32,
    center_y: f32,
    weapon: WeaponKind,
    live_bullets: usize,
    mines_left: u32,
    alive: bool,
    accent: u32,
    radius: f32,
    step: f32,
    opacity: u8,
) {
    let ring_stroke = Stroke {
        width: 1.05,
        ..Stroke::default()
    };
    let subtle_border = Stroke {
        width: 0.55,
        ..Stroke::default()
    };
    let a = |base: u8| scale_alpha(base, opacity);
    match weapon {
        WeaponKind::Bullet => {
            const MAX_BULLETS: usize = 5;
            let live = live_bullets.min(MAX_BULLETS);
            let ready = MAX_BULLETS - live;
            let empty = alive && live >= MAX_BULLETS;
            for i in 0..MAX_BULLETS {
                let cx = left_x + radius + i as f32 * step;
                if !alive {
                    if let Some(c) = PathBuilder::from_circle(cx, center_y, radius) {
                        scene.fill_path(&c, &paint(0xE8EBF0, a(220)), FillRule::Winding, transform, None);
                    }
                    if let Some(c) = PathBuilder::from_circle(cx, center_y, (radius - 0.15).max(0.5)) {
                        scene.stroke_path(&c, &paint(0xA8B0BC, a(210)), &ring_stroke, transform, None);
                    }
                } else if i < ready {
                    if let Some(c) = PathBuilder::from_circle(cx, center_y, radius) {
                        scene.fill_path(&c, &paint(accent, a(255)), FillRule::Winding, transform, None);
                        scene.stroke_path(&c, &paint(0x1E232B, a(60)), &subtle_border, transform, None);
                    }
                } else {
                    let ring_rgb = if empty { 0xE04F16 } else { accent };
                    let fill_alpha = if empty { 48 } else { 32 };
                    if let Some(c) = PathBuilder::from_circle(cx, center_y, radius) {
                        scene.fill_path(&c, &paint(ring_rgb, a(fill_alpha)), FillRule::Winding, transform, None);
                    }
                    if let Some(c) = PathBuilder::from_circle(cx, center_y, (radius - 0.12).max(0.5)) {
                        scene.stroke_path(&c, &paint(ring_rgb, a(245)), &ring_stroke, transform, None);
                    }
                }
            }
        }
        WeaponKind::Mine => {
            const MAX_MINES: usize = 3;
            let left = (mines_left as usize).min(MAX_MINES);
            for i in 0..MAX_MINES {
                let cx = left_x + radius + i as f32 * step;
                if !alive {
                    if let Some(c) = PathBuilder::from_circle(cx, center_y, radius) {
                        scene.fill_path(&c, &paint(0xE8EBF0, a(220)), FillRule::Winding, transform, None);
                    }
                    if let Some(c) = PathBuilder::from_circle(cx, center_y, (radius - 0.15).max(0.5)) {
                        scene.stroke_path(&c, &paint(0xA8B0BC, a(210)), &ring_stroke, transform, None);
                    }
                } else if i < left {
                    if let Some(c) = PathBuilder::from_circle(cx, center_y, radius) {
                        scene.fill_path(&c, &paint(accent, a(255)), FillRule::Winding, transform, None);
                        scene.stroke_path(&c, &paint(0x1E232B, a(60)), &subtle_border, transform, None);
                    }
                } else {
                    if let Some(c) = PathBuilder::from_circle(cx, center_y, radius) {
                        scene.fill_path(&c, &paint(accent, a(30)), FillRule::Winding, transform, None);
                    }
                    if let Some(c) = PathBuilder::from_circle(cx, center_y, (radius - 0.12).max(0.5)) {
                        scene.stroke_path(&c, &paint(accent, a(240)), &ring_stroke, transform, None);
                    }
                }
            }
        }
        _ => {
            let cx = left_x + radius + 1.1;
            if !alive {
                if let Some(c) = PathBuilder::from_circle(cx, center_y, radius) {
                    scene.fill_path(&c, &paint(0xE8EBF0, a(220)), FillRule::Winding, transform, None);
                }
                if let Some(c) = PathBuilder::from_circle(cx, center_y, (radius - 0.15).max(0.5)) {
                    scene.stroke_path(&c, &paint(0xA8B0BC, a(210)), &ring_stroke, transform, None);
                }
            } else if live_bullets == 0 {
                if let Some(glow) = PathBuilder::from_circle(cx, center_y, radius + 1.2) {
                    scene.fill_path(&glow, &paint(accent, a(75)), FillRule::Winding, transform, None);
                }
                if let Some(core) = PathBuilder::from_circle(cx, center_y, radius + 0.1) {
                    scene.fill_path(&core, &paint(accent, a(255)), FillRule::Winding, transform, None);
                }
                if let Some(glint) = PathBuilder::from_circle(cx - 0.5, center_y - 0.5, 0.65) {
                    scene.fill_path(&glint, &paint(0xFFFFFF, a(185)), FillRule::Winding, transform, None);
                }
            } else {
                if let Some(c) = PathBuilder::from_circle(cx, center_y, radius) {
                    scene.fill_path(&c, &paint(accent, a(36)), FillRule::Winding, transform, None);
                }
                if let Some(c) = PathBuilder::from_circle(cx, center_y, (radius - 0.1).max(0.5)) {
                    scene.stroke_path(&c, &paint(accent, a(245)), &ring_stroke, transform, None);
                }
            }
        }
    }
}

/// Draws sleek compact bottom cards for 2P–16P matches (per-team summary cards for >4P teams,
/// 2-row compact grid for 9–16P FFA, and rich single-row cards for 2–8P FFA / <=4P teams).
fn draw_multi_tank_score_strip(
    scene: &mut Pixmap,
    font: &mut SpectatorFont,
    stage_transform: Transform,
    snapshot: &RenderSnapshot,
    overlay: &SpectatorOverlay,
    laika: bool,
) {
    let tanks = snapshot.tanks();
    let count = tanks.len();
    if count < 2 || is_classic_3v3_snapshot(snapshot) {
        return;
    }
    let has_teams = snapshot.team_of(0).is_some();

    let has_replay_bar = overlay.replay_bar.is_some();
    let strip_h = if has_replay_bar {
        BAR_Y - ARENA_H
    } else {
        STAGE_H - ARENA_H
    };

    // Clean opaque backing over the bottom HUD area (never clashes with classic HUD or replay bar)
    if let Some(bg) = Rect::from_xywh(0.0, ARENA_H, STAGE_W, strip_h) {
        scene.fill_rect(bg, &paint(0xFFFFFF, 255), stage_transform, None);
    }
    if let Some(sep) = Rect::from_xywh(0.0, ARENA_H, STAGE_W, 1.0) {
        scene.fill_rect(sep, &paint(0xC0C0C0, 255), stage_transform, None);
    }

    let phase_label = match snapshot.phase() {
        RoundPhase::Playing => "对战中",
        RoundPhase::Aftermath { .. } => "余震",
        RoundPhase::Frozen { .. } => "本局结算",
        RoundPhase::Reset { .. } => "准备下一局",
    };
    let label_hint = format!("L悬标:{}", overlay.label_mode.short_label());

    if has_teams && count > 4 {
        // Per-team scoreboard cards (supports 4v4, 8v8, 2v2v2, 4v4v4v4, 2v3, etc.)
        let mut team_ids: Vec<u8> = tanks
            .iter()
            .filter_map(|t| snapshot.team_of(t.id))
            .collect();
        team_ids.sort_unstable();
        team_ids.dedup();
        let team_count = team_ids.len().max(1);
        let margin_x = 10.0_f32;
        let gap = 8.0_f32;
        let card_w = (STAGE_W - margin_x * 2.0 - gap * (team_count - 1) as f32) / team_count as f32;
        let card_y = ARENA_H + if has_replay_bar { 3.0 } else { 4.0 };
        let card_h = if has_replay_bar { 46.0 } else { 52.0 };

        let mut team_counts_str: Vec<String> = Vec::with_capacity(team_count);
        let mut footer_segments: Vec<(String, u32)> = Vec::with_capacity(team_count);

        for (idx, &tid) in team_ids.iter().enumerate() {
            let cx = margin_x + idx as f32 * (card_w + gap);
            let (team_name, _, accent, dark_accent) = team_badge_meta(tid);
            let members: Vec<_> = tanks
                .iter()
                .filter(|t| snapshot.team_of(t.id) == Some(tid))
                .collect();
            let total = members.len();
            let alive = members.iter().filter(|t| t.alive).count();
            let team_score = members.iter().map(|t| t.score).max().unwrap_or(0);
            let live_bullets: usize = snapshot
                .bullets()
                .iter()
                .filter(|b| snapshot.team_of(b.owner) == Some(tid))
                .count()
                + snapshot
                    .projectiles()
                    .iter()
                    .filter(|p| snapshot.team_of(p.owner) == Some(tid))
                    .count();
            let live_mines: usize = snapshot
                .mines()
                .iter()
                .filter(|m| snapshot.team_of(m.owner) == Some(tid))
                .count();
            let shields = members
                .iter()
                .filter(|t| {
                    snapshot.equipment().iter().any(|eq| {
                        matches!(eq, EquipmentSnapshot::Shield { owner, .. } if *owner == t.id)
                    })
                })
                .count();
            team_counts_str.push(total.to_string());
            footer_segments.push((format!("{team_name} {team_score}"), dark_accent));

            let bg_rgb = if alive > 0 { 0xF4F6F9 } else { 0xEAECEF };
            let border_rgb = if alive > 0 { 0xD2D8E2 } else { 0xDCDEE3 };
            fill_rounded_rect(scene, stage_transform, cx, card_y, card_w, card_h, 4.0, bg_rgb, 255);
            stroke_rounded_rect(
                scene,
                stage_transform,
                cx,
                card_y,
                card_w,
                card_h,
                4.0,
                border_rgb,
                240,
                0.85,
            );
            if let Some(stripe) = Rect::from_xywh(cx, card_y + 1.5, 4.0, card_h - 3.0) {
                scene.fill_rect(
                    stripe,
                    &paint(accent, if alive > 0 { 255 } else { 130 }),
                    stage_transform,
                    None,
                );
            }

            // Top row: Team Name + alive pill (left) + crisp team score (right)
            let name_size = if team_count >= 4 { 10.5 } else { 12.0 };
            font.draw_text(
                scene,
                stage_transform,
                (cx + 9.0, card_y + 16.5),
                name_size,
                team_name,
                if alive > 0 { dark_accent } else { 0x7A8290 },
                255,
            );

            let alive_text = if alive == 0 {
                "全灭".to_string()
            } else {
                format!("{alive}/{total}活")
            };
            let alive_size = if team_count >= 4 { 8.2 } else { 9.0 };
            let alive_x = cx + 9.0 + font.measure(team_name, name_size) + 6.0;
            let alive_w = font.measure(&alive_text, alive_size) + 8.0;
            fill_rounded_rect(
                scene,
                stage_transform,
                alive_x,
                card_y + 6.5,
                alive_w,
                13.0,
                3.0,
                if alive > 0 { 0xE8EEF6 } else { 0xFCE8E6 },
                255,
            );
            font.draw_text(
                scene,
                stage_transform,
                (alive_x + 4.0, card_y + 16.0),
                alive_size,
                &alive_text,
                if alive > 0 { 0x2F3B4D } else { 0xB83227 },
                255,
            );

            let score_str = team_score.to_string();
            let score_size = if team_count >= 4 { 16.5 } else { 19.5 };
            let score_w = font.measure(&score_str, score_size);
            font.draw_text(
                scene,
                stage_transform,
                (cx + card_w - 8.0 - score_w, card_y + 21.5),
                score_size,
                &score_str,
                if alive > 0 { dark_accent } else { 0x6B7280 },
                255,
            );

            // Bottom row: per-member alive/dead status dots + live bullet/shield summary
            let dot_r = if total > 8 { 2.0_f32 } else { 2.5_f32 };
            let dot_step = if total > 8 { 5.4_f32 } else { 7.0_f32 };
            let dot_y = card_y + card_h - 11.5;
            for (m_idx, member) in members.iter().enumerate() {
                let dx = cx + 11.0 + m_idx as f32 * dot_step;
                if dx + dot_r > cx + card_w - 46.0 {
                    break;
                }
                if member.alive {
                    if let Some(c) = PathBuilder::from_circle(dx, dot_y, dot_r) {
                        scene.fill_path(&c, &paint(accent, 255), FillRule::Winding, stage_transform, None);
                    }
                } else {
                    if let Some(c) = PathBuilder::from_circle(dx, dot_y, dot_r) {
                        scene.fill_path(&c, &paint(0xE2E6EC, 230), FillRule::Winding, stage_transform, None);
                        scene.stroke_path(
                            &c,
                            &paint(0x9AA3B0, 210),
                            &Stroke { width: 0.9, ..Stroke::default() },
                            stage_transform,
                            None,
                        );
                    }
                }
            }
            let stat_str = match (shields > 0, live_mines > 0) {
                (true, true) => format!("弹{live_bullets} · 雷{live_mines} · 盾{shields}"),
                (true, false) => format!("弹{live_bullets} · 盾{shields}"),
                (false, true) => format!("弹{live_bullets} · 雷{live_mines}"),
                (false, false) => format!("活弹 {live_bullets}"),
            };
            let stat_size = 8.0_f32;
            let stat_w = font.measure(&stat_str, stat_size);
            font.draw_text(
                scene,
                stage_transform,
                (cx + card_w - 8.0 - stat_w, dot_y + 3.0),
                stat_size,
                &stat_str,
                0x5A6474,
                240,
            );
        }

        if !has_replay_bar {
            if let Some(line) = Rect::from_xywh(10.0, ARENA_H + 59.0, STAGE_W - 20.0, 1.0) {
                scene.fill_rect(line, &paint(0xE1E4EA, 255), stage_transform, None);
            }
            let footer_size = 9.0_f32;
            let baseline = STAGE_H - 6.3;
            let mode_tag = team_counts_str.join("v");
            let sep_str = " : ";
            let sep_w = font.measure(sep_str, footer_size);
            let mut badge_inner_w = 0.0_f32;
            for (i, (seg, _)) in footer_segments.iter().enumerate() {
                if i > 0 {
                    badge_inner_w += sep_w;
                }
                badge_inner_w += font.measure(seg, footer_size);
            }
            let badge_w = badge_inner_w + 10.0;
            let meta_seg = format!(
                " · {mode_tag} 团队战 · 第{}局 {phase_label}   |   {label_hint}   X轨迹   B乱斗",
                snapshot.round_number()
            );
            let w_meta = font.measure(&meta_seg, footer_size);
            let start_x = ((STAGE_W - (badge_w + w_meta)) / 2.0).max(10.0);

            fill_rounded_rect(
                scene,
                stage_transform,
                start_x,
                ARENA_H + 62.0,
                badge_w,
                14.5,
                3.0,
                0xEEF1F6,
                255,
            );
            stroke_rounded_rect(
                scene,
                stage_transform,
                start_x,
                ARENA_H + 62.0,
                badge_w,
                14.5,
                3.0,
                0xCFD6E2,
                255,
                0.75,
            );
            let mut x = start_x + 5.0;
            for (i, (seg, rgb)) in footer_segments.iter().enumerate() {
                if i > 0 {
                    font.draw_text(scene, stage_transform, (x, baseline), footer_size, sep_str, 0x344054, 255);
                    x += sep_w;
                }
                font.draw_text(scene, stage_transform, (x, baseline), footer_size, seg, *rgb, 255);
                x += font.measure(seg, footer_size);
            }
            font.draw_text(
                scene,
                stage_transform,
                (start_x + badge_w, baseline),
                footer_size,
                &meta_seg,
                0x5A6474,
                245,
            );
        }
        return;
    }

    if !has_teams && count > 8 {
        // 9..=16 FFA: neat 2-row compact scoreboard strip (up to 8 per row)
        let cols = 8usize;
        let margin_x = 8.0_f32;
        let gap_x = 4.0_f32;
        let gap_y = 3.0_f32;
        let card_w = (STAGE_W - margin_x * 2.0 - gap_x * (cols - 1) as f32) / cols as f32;
        let card_h = if has_replay_bar { 21.5_f32 } else { 25.0_f32 };
        let start_y = ARENA_H + 3.0;

        for (idx, tank) in tanks.iter().enumerate() {
            let row = idx / cols;
            let col = idx % cols;
            let cx = margin_x + col as f32 * (card_w + gap_x);
            let cy = start_y + row as f32 * (card_h + gap_y);
            let accent = team_accent_color_for_snapshot(tank.id, snapshot, laika);
            let bg_rgb = if tank.alive { 0xF4F6F9 } else { 0xEAECEF };
            let border_rgb = if tank.alive { 0xD2D8E2 } else { 0xDCDEE3 };

            fill_rounded_rect(scene, stage_transform, cx, cy, card_w, card_h, 2.5, bg_rgb, 255);
            stroke_rounded_rect(scene, stage_transform, cx, cy, card_w, card_h, 2.5, border_rgb, 235, 0.7);
            if let Some(stripe) = Rect::from_xywh(cx, cy + 1.0, 2.8, card_h - 2.0) {
                scene.fill_rect(
                    stripe,
                    &paint(accent, if tank.alive { 255 } else { 120 }),
                    stage_transform,
                    None,
                );
            }

            let score_text = tank.score.to_string();
            let score_size = if has_replay_bar { 9.5 } else { 10.5 };
            let score_w = font.measure(&score_text, score_size);
            let score_x = cx + card_w - 4.0 - score_w;
            let baseline = cy + card_h * 0.65;
            font.draw_text(
                scene,
                stage_transform,
                (score_x, baseline),
                score_size,
                &score_text,
                if tank.alive { darken_for_light_bg(accent) } else { 0x7A8290 },
                255,
            );

            let name_size = if has_replay_bar { 7.4 } else { 8.0 };
            let max_name_w = (score_x - (cx + 6.0) - 3.0).max(14.0);
            let display_name = fit_text_width(font, &overlay.tank_name(tank.id), name_size, max_name_w);
            font.draw_text(
                scene,
                stage_transform,
                (cx + 6.0, baseline),
                name_size,
                &display_name,
                if tank.alive { 0x1E232B } else { 0x8A93A2 },
                255,
            );
        }

        if !has_replay_bar {
            if let Some(line) = Rect::from_xywh(10.0, ARENA_H + 59.0, STAGE_W - 20.0, 1.0) {
                scene.fill_rect(line, &paint(0xE1E4EA, 255), stage_transform, None);
            }
            let alive_total = tanks.iter().filter(|t| t.alive).count();
            let footer = format!(
                "第 {} 局 · {count}P 自由混战 ({alive_total}/{count}活) · {phase_label}   |   {label_hint}   X轨迹   B乱斗",
                snapshot.round_number()
            );
            let footer_size = 9.0_f32;
            let fw = font.measure(&footer, footer_size);
            font.draw_text(
                scene,
                stage_transform,
                (((STAGE_W - fw) / 2.0).max(10.0), STAGE_H - 6.3),
                footer_size,
                &footer,
                0x5A6474,
                240,
            );
        }
        return;
    }

    let is_2v2 = snapshot.is_team_2v2();
    let red_team_score = tanks.first().map_or(0, |t| t.score);
    let blue_team_score = tanks.get(2).map_or(0, |t| t.score);

    let margin_x = if count <= 3 { 10.0_f32 } else { 8.0_f32 };
    let gap = if count <= 3 {
        8.0_f32
    } else if count <= 5 {
        6.0_f32
    } else {
        4.0_f32
    };
    let card_w = (STAGE_W - margin_x * 2.0 - gap * (count - 1) as f32) / count as f32;
    let card_y = ARENA_H + if has_replay_bar { 3.0 } else { 4.0 };
    let card_h = if has_replay_bar { 46.0 } else { 52.0 };
    let compact = count > 5;

    for (idx, tank) in tanks.iter().enumerate() {
        let cx = margin_x + idx as f32 * (card_w + gap);
        let accent = team_accent_color_for_snapshot(tank.id, snapshot, laika);
        let bg_rgb = if tank.alive { 0xF4F6F9 } else { 0xEAECEF };
        let border_rgb = if tank.alive { 0xD2D8E2 } else { 0xDCDEE3 };

        fill_rounded_rect(scene, stage_transform, cx, card_y, card_w, card_h, 3.0, bg_rgb, 255);
        stroke_rounded_rect(
            scene,
            stage_transform,
            cx,
            card_y,
            card_w,
            card_h,
            3.0,
            border_rgb,
            240,
            0.8,
        );
        if let Some(stripe) = Rect::from_xywh(cx, card_y + 1.5, 3.2, card_h - 3.0) {
            scene.fill_rect(
                stripe,
                &paint(accent, if tank.alive { 255 } else { 135 }),
                stage_transform,
                None,
            );
        }

        // Row 1: optional team [红]/[蓝]/[绿]/[黄] badge + real bot name (left) + score (right)
        let shown_score = if is_2v2 {
            if tank.id < 2 {
                red_team_score
            } else {
                blue_team_score
            }
        } else {
            tank.score
        };
        let score_text = shown_score.to_string();
        let score_size = if compact { 11.5 } else { 14.5 };
        let score_w = font.measure(&score_text, score_size);
        let score_x = cx + card_w - 5.5 - score_w;
        font.draw_text(
            scene,
            stage_transform,
            (score_x, card_y + if compact { 13.5 } else { 15.5 }),
            score_size,
            &score_text,
            if tank.alive {
                darken_for_light_bg(accent)
            } else {
                0x6B7280
            },
            255,
        );

        let name_size = if compact { 8.3 } else { 9.6 };
        let name_baseline = card_y + if compact { 12.8 } else { 14.5 };
        let mut name_x = cx + 7.0;
        if let Some(tid) = snapshot.team_of(tank.id) {
            let (_, badge, _, badge_rgb) = team_badge_meta(tid);
            font.draw_text(
                scene,
                stage_transform,
                (name_x, name_baseline),
                name_size - 0.6,
                badge,
                if tank.alive { badge_rgb } else { 0x7A8290 },
                255,
            );
            name_x += font.measure(badge, name_size - 0.6) + 2.5;
        }
        let max_name_w = (score_x - name_x - 4.0).max(18.0);
        let display_name = fit_text_width(font, &overlay.tank_name(tank.id), name_size, max_name_w);
        font.draw_text(
            scene,
            stage_transform,
            (name_x, name_baseline),
            name_size,
            &display_name,
            if tank.alive { 0x1E232B } else { 0x7A8290 },
            255,
        );

        // Row 2: visual ammo/mine/special pips + crisp count status
        let pip_r = if compact { 1.85 } else { 2.2 };
        let pip_step = if compact { 4.8 } else { 5.6 };
        let pip_y = card_y + card_h * 0.54;
        let pip_x = cx + 7.0;
        draw_mini_ammo_pips(
            scene,
            stage_transform,
            pip_x,
            pip_y,
            tank.weapon,
            tank.live_bullets,
            tank.mines_left,
            tank.alive,
            accent,
            pip_r,
            pip_step,
            255,
        );

        let pips_w = overhead_pips_width(tank.weapon, pip_r, pip_step);
        let (ammo_text, ammo_rgb) = if !tank.alive {
            ("出局".to_owned(), 0xB83227)
        } else {
            match tank.weapon {
                WeaponKind::Bullet => {
                    let live = tank.live_bullets.min(5);
                    if live >= 5 {
                        ("空仓".to_owned(), 0xD9480F)
                    } else if compact {
                        (format!("余{}", 5 - live), 0x4B5563)
                    } else {
                        (format!("余{}/5", 5 - live), 0x4B5563)
                    }
                }
                WeaponKind::Mine => {
                    let left = (tank.mines_left as usize).min(3);
                    (format!("雷{left}/3"), 0x4B5563)
                }
                _ => {
                    let status = if tank.live_bullets > 0 { "飞行" } else { "就绪" };
                    (status.to_owned(), 0x4B5563)
                }
            }
        };
        let ammo_size = if compact { 7.6 } else { 8.2 };
        font.draw_text(
            scene,
            stage_transform,
            (pip_x + pips_w + 4.0, pip_y + ammo_size * 0.34),
            ammo_size,
            &ammo_text,
            ammo_rgb,
            245,
        );

        // Row 3: crisp weapon + shield/equipment status (live thoughts live above tanks)
        let equip_badge = snapshot.equipment().iter().find_map(|eq| match *eq {
            EquipmentSnapshot::Shield {
                owner,
                impacts_left,
                ..
            } if owner == tank.id => Some((format!("[盾×{impacts_left}]"), 0x1D6FD8)),
            EquipmentSnapshot::ElToro {
                owner,
                impacts_left,
                ..
            } if owner == tank.id => Some((format!("[牛×{impacts_left}]"), 0xC25E00)),
            _ => None,
        });
        let weapon_label = match tank.weapon {
            WeaponKind::Bullet => "普通弹",
            WeaponKind::Laser => "激光",
            WeaponKind::Frag => "破片",
            WeaponKind::Gatling => "加特林",
            WeaponKind::Homing => "追踪",
            WeaponKind::RcMissile => "遥控",
            WeaponKind::DeathRay => "死光",
            WeaponKind::Mine => "地雷",
        };

        let row3_size = if compact { 7.3 } else { 8.0 };
        let row3_y = card_y + card_h - 4.2;
        let max_row3_w = (card_w - 12.0).max(20.0);

        if let Some((badge, badge_rgb)) = equip_badge {
            let badge_w = font.measure(&badge, row3_size);
            let gap_w = 4.0_f32;
            let weapon_max_w = (max_row3_w - badge_w - gap_w).max(14.0);
            let fitted_weapon = fit_text_width(font, weapon_label, row3_size, weapon_max_w);
            let fitted_w = font.measure(&fitted_weapon, row3_size);
            font.draw_text(
                scene,
                stage_transform,
                (cx + 7.0, row3_y),
                row3_size,
                &fitted_weapon,
                if tank.alive { 0x526071 } else { 0x8A93A2 },
                240,
            );
            font.draw_text(
                scene,
                stage_transform,
                (cx + 7.0 + fitted_w + gap_w, row3_y),
                row3_size,
                &badge,
                if tank.alive { badge_rgb } else { 0x8A93A2 },
                250,
            );
        } else {
            let fitted = fit_text_width(font, weapon_label, row3_size, max_row3_w);
            font.draw_text(
                scene,
                stage_transform,
                (cx + 7.0, row3_y),
                row3_size,
                &fitted,
                if tank.alive { 0x667085 } else { 0x8A93A2 },
                235,
            );
        }
    }

    // Live Cricket footer when replay bar is absent
    if !has_replay_bar {
        if let Some(line) = Rect::from_xywh(10.0, ARENA_H + 59.0, STAGE_W - 20.0, 1.0) {
            scene.fill_rect(line, &paint(0xE1E4EA, 255), stage_transform, None);
        }
        let footer_size = 9.0_f32;
        let baseline = STAGE_H - 6.3;

        if has_teams {
            let mut team_ids: Vec<u8> = tanks
                .iter()
                .filter_map(|t| snapshot.team_of(t.id))
                .collect();
            team_ids.sort_unstable();
            team_ids.dedup();
            let mut counts_s = Vec::with_capacity(team_ids.len());
            let mut segs = Vec::with_capacity(team_ids.len());
            for &tid in &team_ids {
                let (tname, _, _, dark_rgb) = team_badge_meta(tid);
                let members: Vec<_> = tanks
                    .iter()
                    .filter(|t| snapshot.team_of(t.id) == Some(tid))
                    .collect();
                let sc = members.iter().map(|t| t.score).max().unwrap_or(0);
                counts_s.push(members.len().to_string());
                segs.push((format!("{tname} {sc}"), dark_rgb));
            }
            let sep_str = " : ";
            let sep_w = font.measure(sep_str, footer_size);
            let mut badge_inner = 0.0_f32;
            for (i, (seg, _)) in segs.iter().enumerate() {
                if i > 0 {
                    badge_inner += sep_w;
                }
                badge_inner += font.measure(seg, footer_size);
            }
            let badge_w = badge_inner + 10.0;
            let mode_tag = if is_2v2 {
                "2v2".to_string()
            } else {
                counts_s.join("v")
            };
            let meta_seg = format!(
                " · {mode_tag} 团队战 · 第{}局 {phase_label}   |   {label_hint}   X轨迹   B乱斗",
                snapshot.round_number()
            );
            let w_meta = font.measure(&meta_seg, footer_size);
            let total_w = badge_w + w_meta;
            let start_x = ((STAGE_W - total_w) / 2.0).max(10.0);

            fill_rounded_rect(
                scene,
                stage_transform,
                start_x,
                ARENA_H + 62.0,
                badge_w,
                14.5,
                3.0,
                0xEEF1F6,
                255,
            );
            stroke_rounded_rect(
                scene,
                stage_transform,
                start_x,
                ARENA_H + 62.0,
                badge_w,
                14.5,
                3.0,
                0xCFD6E2,
                255,
                0.75,
            );
            let mut x = start_x + 5.0;
            for (i, (seg, rgb)) in segs.iter().enumerate() {
                if i > 0 {
                    font.draw_text(scene, stage_transform, (x, baseline), footer_size, sep_str, 0x344054, 255);
                    x += sep_w;
                }
                font.draw_text(scene, stage_transform, (x, baseline), footer_size, seg, *rgb, 255);
                x += font.measure(seg, footer_size);
            }
            font.draw_text(
                scene,
                stage_transform,
                (start_x + badge_w, baseline),
                footer_size,
                &meta_seg,
                0x5A6474,
                245,
            );
        } else {
            let footer = format!(
                "第 {} 局 · {count}P 混战 · {phase_label}   |   {label_hint}   X轨迹   B乱斗",
                snapshot.round_number()
            );
            let fw = font.measure(&footer, footer_size);
            font.draw_text(
                scene,
                stage_transform,
                (((STAGE_W - fw) / 2.0).max(10.0), baseline),
                footer_size,
                &footer,
                0x5A6474,
                240,
            );
        }
    }
}

fn draw_kill_feed(
    scene: &mut Pixmap,
    font: &mut SpectatorFont,
    stage_transform: Transform,
    overlay: &SpectatorOverlay,
    snapshot: &RenderSnapshot,
    laika: bool,
) {
    let mut y = 10.0_f32;
    let font_size = 9.5_f32;
    let card_h = 18.5_f32;
    let gap = 4.0_f32;

    for entry in overlay.kill_feed.iter().rev().take(MAX_KILL_FEED) {
        let remaining = (KILL_FEED_LIFETIME_SECS - entry.age_secs).max(0.0);
        if remaining <= 0.0 {
            continue;
        }
        let fade = (remaining / 0.8).clamp(0.0, 1.0);
        let bg_alpha = (224.0 * fade) as u8;
        let border_alpha = (210.0 * fade) as u8;
        let text_alpha = (248.0 * fade) as u8;

        let killer_accent = team_accent_color_for_snapshot(entry.killer_id, snapshot, laika);
        let victim_accent = team_accent_color_for_snapshot(entry.victim_id, snapshot, laika);

        let badge = format!("[{}]", entry.weapon_label);
        let (card_w, layout) = if entry.is_self {
            let w_name = font.measure(&entry.victim_name, font_size);
            let w_badge = font.measure(&badge, font_size - 0.8);
            let total = 10.0 + w_name + 5.0 + w_badge + 8.0;
            (total, (w_name, w_badge, 0.0))
        } else {
            let w_killer = font.measure(&entry.killer_name, font_size);
            let w_badge = font.measure(&badge, font_size - 0.8);
            let w_victim = font.measure(&entry.victim_name, font_size);
            let total = 10.0 + w_killer + 5.0 + w_badge + 5.0 + w_victim + 8.0;
            (total, (w_killer, w_badge, w_victim))
        };

        let x = (STAGE_W - 10.0 - card_w).max(12.0);
        fill_rounded_rect(scene, stage_transform, x, y, card_w, card_h, 3.0, 0xF7F8FA, bg_alpha);
        stroke_rounded_rect(
            scene,
            stage_transform,
            x,
            y,
            card_w,
            card_h,
            3.0,
            0xC4CAD4,
            border_alpha,
            0.9,
        );
        // Left team stripe
        if let Some(stripe) = Rect::from_xywh(x, y + 2.0, 3.0, card_h - 4.0) {
            scene.fill_rect(stripe, &paint(killer_accent, text_alpha), stage_transform, None);
        }

        let baseline = y + 12.6;
        let mut cursor_x = x + 8.0;
        if entry.is_self {
            font.draw_text(
                scene,
                stage_transform,
                (cursor_x, baseline),
                font_size,
                &entry.victim_name,
                darken_for_light_bg(victim_accent),
                text_alpha,
            );
            cursor_x += layout.0 + 5.0;
            font.draw_text(
                scene,
                stage_transform,
                (cursor_x, baseline),
                font_size - 0.8,
                &badge,
                0xA33B2A,
                text_alpha,
            );
        } else {
            font.draw_text(
                scene,
                stage_transform,
                (cursor_x, baseline),
                font_size,
                &entry.killer_name,
                darken_for_light_bg(killer_accent),
                text_alpha,
            );
            cursor_x += layout.0 + 5.0;
            font.draw_text(
                scene,
                stage_transform,
                (cursor_x, baseline),
                font_size - 0.8,
                &badge,
                0x525B6B,
                text_alpha,
            );
            cursor_x += layout.1 + 5.0;
            font.draw_text(
                scene,
                stage_transform,
                (cursor_x, baseline),
                font_size,
                &entry.victim_name,
                darken_for_light_bg(victim_accent),
                text_alpha,
            );
        }

        y += card_h + gap;
    }
}

fn draw_replay_bar(
    scene: &mut Pixmap,
    font: &mut SpectatorFont,
    stage_transform: Transform,
    bar: &ReplayBarState,
) {
    // 1. Bottom bar container (replaces unused sandbox hint strip cleanly at y = 452..480)
    if let Some(bg) = Rect::from_xywh(0.0, BAR_Y, STAGE_W, BAR_H) {
        scene.fill_rect(bg, &paint(0xF3F5F8, 250), stage_transform, None);
    }
    if let Some(sep) = Rect::from_xywh(0.0, BAR_Y, STAGE_W, 1.0) {
        scene.fill_rect(sep, &paint(0xC5CBD4, 255), stage_transform, None);
    }

    // Play / Pause icon on the left
    let icon_x = 14.0_f32;
    let icon_cy = BAR_Y + BAR_H / 2.0;
    if bar.takeover_slot.is_some() {
        // Active amber takeover dot
        if let Some(dot) = PathBuilder::from_circle(icon_x + 4.0, icon_cy, 4.2) {
            scene.fill_path(&dot, &paint(0xE67E22, 255), FillRule::Winding, stage_transform, None);
        }
    } else if bar.paused {
        // Play triangle (indicating paused -> click/Space to play)
        let mut tri = PathBuilder::new();
        tri.move_to(icon_x, icon_cy - 5.0);
        tri.line_to(icon_x + 8.5, icon_cy);
        tri.line_to(icon_x, icon_cy + 5.0);
        tri.close();
        if let Some(p) = tri.finish() {
            scene.fill_path(&p, &paint(0x2B303A, 255), FillRule::Winding, stage_transform, None);
        }
    } else {
        // Two pause bars (currently playing)
        for dx in [0.0, 5.0] {
            if let Some(r) = Rect::from_xywh(icon_x + dx, icon_cy - 5.0, 3.0, 10.0) {
                scene.fill_rect(r, &paint(0x2B303A, 255), stage_transform, None);
            }
        }
    }

    // Speed pill badge
    let speed_x = 30.0_f32;
    let speed_w = 38.0_f32;
    let speed_text = if bar.takeover_slot.is_some() {
        "LIVE"
    } else {
        bar.speed_label
    };
    let badge_bg = if bar.takeover_slot.is_some() {
        0xFCE8D5
    } else {
        0xE4E8F0
    };
    let badge_fg = if bar.takeover_slot.is_some() {
        0xB94A00
    } else {
        0x222831
    };
    fill_rounded_rect(
        scene,
        stage_transform,
        speed_x,
        BAR_Y + 6.0,
        speed_w,
        16.0,
        3.0,
        badge_bg,
        255,
    );
    let sw = font.measure(speed_text, 9.0);
    font.draw_text(
        scene,
        stage_transform,
        (speed_x + (speed_w - sw) / 2.0, BAR_Y + 17.2),
        9.0,
        speed_text,
        badge_fg,
        255,
    );

    // Tick counter
    let tick_text = format!("Tick {} / {}", bar.current_tick, bar.total_ticks);
    font.draw_text(
        scene,
        stage_transform,
        (76.0, BAR_Y + 17.4),
        9.5,
        &tick_text,
        0x333A45,
        255,
    );

    // Timeline track
    fill_rounded_rect(
        scene,
        stage_transform,
        TRACK_X,
        TRACK_Y,
        TRACK_W,
        TRACK_H,
        3.0,
        0xD5DAE3,
        255,
    );

    let total = bar.total_ticks.max(1) as f32;
    let progress = (bar.current_tick.min(bar.total_ticks) as f32 / total).clamp(0.0, 1.0);
    let fill_w = (TRACK_W * progress).max(0.0);
    if fill_w > 0.5 {
        let fill_color = if bar.takeover_slot.is_some() {
            0xE67E22
        } else {
            0x2D6CDF
        };
        fill_rounded_rect(
            scene,
            stage_transform,
            TRACK_X,
            TRACK_Y,
            fill_w,
            TRACK_H,
            3.0,
            fill_color,
            255,
        );
    }

    // Red vertical markers at every kill_tick
    for &kt in &bar.kill_ticks {
        let frac = (kt as f32 / total).clamp(0.0, 1.0);
        let mx = TRACK_X + frac * TRACK_W;
        if let Some(mark) = Rect::from_xywh(mx - 1.0, TRACK_Y - 3.5, 2.0, TRACK_H + 7.0) {
            scene.fill_rect(mark, &paint(0xE02424, 235), stage_transform, None);
        }
    }

    // Playhead knob
    let knob_x = TRACK_X + progress * TRACK_W;
    let knob_y = TRACK_Y + TRACK_H / 2.0;
    if let Some(outer) = PathBuilder::from_circle(knob_x, knob_y, 5.5) {
        scene.fill_path(&outer, &paint(0x222831, 255), FillRule::Winding, stage_transform, None);
    }
    if let Some(inner) = PathBuilder::from_circle(knob_x, knob_y, 2.8) {
        scene.fill_path(&inner, &paint(0xFFFFFF, 255), FillRule::Winding, stage_transform, None);
    }

    // 2. Prominent Endgame Takeover banner at top-center
    if let Some(slot) = bar.takeover_slot {
        let slot_label = bar
            .takeover_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|n| format!("P{} ({n})", slot + 1))
            .unwrap_or_else(|| format!("P{}", slot + 1));
        let banner_text = format!("[TAKEOVER: {slot_label} — Backspace 返回录像 | C 切车]");
        let text_size = 11.0_f32;
        let tw = font.measure(&banner_text, text_size);
        let bw = (tw + 24.0).min(STAGE_W - 24.0);
        let bh = 24.0_f32;
        let bx = (STAGE_W - bw) / 2.0;
        let by = 8.0_f32;

        fill_rounded_rect(scene, stage_transform, bx, by, bw, bh, 4.0, 0xFFF7EB, 240);
        stroke_rounded_rect(scene, stage_transform, bx, by, bw, bh, 4.0, 0xE67E22, 255, 1.5);
        font.draw_text(
            scene,
            stage_transform,
            (bx + (bw - tw) / 2.0, by + 16.0),
            text_size,
            &banner_text,
            0x9A3B00,
            255,
        );
    }
}

fn short_weapon_tag(weapon: WeaponKind) -> &'static str {
    match weapon {
        WeaponKind::Bullet => "",
        WeaponKind::Laser => "Laser",
        WeaponKind::Frag => "Frag",
        WeaponKind::Gatling => "Gatling",
        WeaponKind::Homing => "Homing",
        WeaponKind::RcMissile => "RC",
        WeaponKind::DeathRay => "Ray",
        WeaponKind::Mine => "Mine",
    }
}

fn infer_weapon_tag(hit: Hit, before: &RenderSnapshot, after: &RenderSnapshot) -> &'static str {
    let owner = hit.owner;
    if after
        .death_rays()
        .iter()
        .any(|r| r.owner == owner && r.warmup_left == 0 && r.active_left > 0)
    {
        return "DeathRay";
    }
    if after.lasers().iter().any(|l| l.owner == owner) {
        return "Laser";
    }
    let victim_pos = after
        .tanks()
        .get(hit.victim)
        .or_else(|| before.tanks().get(hit.victim))
        .map_or(Point::new(0.0, 0.0), |t| t.pose.position);
    let dist_sq = |a: Point, b: Point| {
        let dx = a.x - b.x;
        let dy = a.y - b.y;
        dx * dx + dy * dy
    };

    let mut best: Option<(&'static str, f64)> = None;
    let mut consider = |tag: &'static str, d2: f64| {
        if best.map_or(true, |(_, cur)| d2 < cur) {
            best = Some((tag, d2));
        }
    };

    let before_b = before.bullets().iter().filter(|b| b.owner == owner).count();
    let after_b = after.bullets().iter().filter(|b| b.owner == owner).count();
    if before_b > after_b {
        for b in before.bullets().iter().filter(|b| b.owner == owner) {
            consider("Bullet", dist_sq(b.position, victim_pos));
        }
    }

    for kind in [
        ProjectileKind::RcMissile,
        ProjectileKind::Homing,
        ProjectileKind::Gatling,
        ProjectileKind::FragBomb,
        ProjectileKind::Fragment,
    ] {
        let bc = before
            .projectiles()
            .iter()
            .filter(|p| p.owner == owner && p.kind == kind)
            .count();
        let ac = after
            .projectiles()
            .iter()
            .filter(|p| p.owner == owner && p.kind == kind)
            .count();
        if bc > ac {
            let tag = match kind {
                ProjectileKind::RcMissile => "Remote",
                ProjectileKind::Homing => "Homing",
                ProjectileKind::Gatling => "Gatling",
                ProjectileKind::FragBomb => "Frag",
                ProjectileKind::Fragment => {
                    let mine_gone = before.mines().iter().filter(|m| m.owner == owner).count()
                        > after.mines().iter().filter(|m| m.owner == owner).count();
                    if mine_gone {
                        "Mine"
                    } else {
                        "Frag"
                    }
                }
            };
            for p in before
                .projectiles()
                .iter()
                .filter(|p| p.owner == owner && p.kind == kind)
            {
                consider(tag, dist_sq(p.position, victim_pos));
            }
        }
    }

    if let Some((tag, _)) = best {
        return tag;
    }

    before
        .tanks()
        .get(owner)
        .map_or("Bullet", |t| match t.weapon {
            WeaponKind::Bullet => "Bullet",
            WeaponKind::Laser => "Laser",
            WeaponKind::Frag => "Frag",
            WeaponKind::Gatling => "Gatling",
            WeaponKind::Homing => "Homing",
            WeaponKind::RcMissile => "Remote",
            WeaponKind::DeathRay => "DeathRay",
            WeaponKind::Mine => "Mine",
        })
}

fn is_classic_3v3_snapshot(snapshot: &RenderSnapshot) -> bool {
    snapshot.tanks().len() == 6
        && (0..3).all(|i| snapshot.team_of(i) == Some(0))
        && (3..6).all(|i| snapshot.team_of(i) == Some(1))
}

fn team_badge_meta(team_id: u8) -> (&'static str, &'static str, u32, u32) {
    match team_id % 4 {
        0 => ("红队", "[红]", 0xE61919, 0xC81616),
        1 => ("蓝队", "[蓝]", 0x1A53FF, 0x1445D6),
        2 => ("绿队", "[绿]", 0x19B819, 0x15803D),
        _ => ("黄队", "[黄]", 0xE68A00, 0xB45309),
    }
}

fn team_accent_color_for_snapshot(id: usize, snapshot: &RenderSnapshot, laika: bool) -> u32 {
    let count = snapshot.tanks().len();
    if snapshot.is_team_2v2()
        && snapshot.team_of(0) == Some(0)
        && snapshot.team_of(1) == Some(0)
        && snapshot.team_of(2) == Some(1)
        && snapshot.team_of(3) == Some(1)
    {
        return team_accent_color(id, count, true, laika);
    }
    if is_classic_3v3_snapshot(snapshot) {
        return team_accent_color(id, count, false, laika);
    }
    if let Some(team_id) = snapshot.team_of(id) {
        return team_badge_meta(team_id).2;
    }
    team_accent_color(id, count, false, laika)
}

fn team_accent_color(id: usize, tank_count: usize, is_2v2: bool, laika: bool) -> u32 {
    if is_2v2 {
        return match id {
            0 => 0xE61919,
            1 => 0xFF6B35,
            2 => 0x1A53FF,
            _ => 0x0099CC,
        };
    }
    if tank_count == 6 {
        return if id < 3 { 0xE61919 } else { 0x1A53FF };
    }
    match (id % 16, laika) {
        (0, _) => 0xE61919,
        (1, true) => 0x454C59,
        (1, false) => 0x16B816,
        (2, _) => 0x1A53FF,
        (3, _) => 0xE67E22,
        (4, _) => 0x9B30FF,
        (5, _) => 0x00B8CC,
        (6, _) => 0xE62E8A,
        (7, _) => 0xC89B00,
        (8, _) => 0x14B896,
        (9, _) => 0xFF5E52,
        (10, _) => 0x4F46E5,
        (11, _) => 0x84CC16,
        (12, _) => 0x0EA5E9,
        (13, _) => 0xE11D48,
        (14, _) => 0xD97706,
        _ => 0xC026D3,
    }
}

fn fit_text_width(font: &mut SpectatorFont, text: &str, size: f32, max_w: f32) -> String {
    if max_w <= 4.0 || text.is_empty() {
        return String::new();
    }
    if font.measure(text, size) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        if font.measure(&candidate, size) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 {
        return String::new();
    }
    let mut out: String = chars[..lo].iter().collect();
    out.push('…');
    out
}

fn darken_for_light_bg(rgb: u32) -> u32 {
    let r = (((rgb >> 16) & 0xFF) as f32 * 0.78) as u32;
    let g = (((rgb >> 8) & 0xFF) as f32 * 0.78) as u32;
    let b = ((rgb & 0xFF) as f32 * 0.78) as u32;
    (r << 16) | (g << 8) | b
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn paint(rgb: u32, opacity: u8) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(Color::from_rgba8(
        (rgb >> 16) as u8,
        (rgb >> 8) as u8,
        rgb as u8,
        opacity,
    ));
    p.anti_alias = true;
    p
}

fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish()
}

fn fill_rounded_rect(
    scene: &mut Pixmap,
    transform: Transform,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    rgb: u32,
    opacity: u8,
) {
    if let Some(path) = rounded_rect_path(x, y, w, h, r) {
        scene.fill_path(&path, &paint(rgb, opacity), FillRule::Winding, transform, None);
    }
}

fn stroke_rounded_rect(
    scene: &mut Pixmap,
    transform: Transform,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    rgb: u32,
    opacity: u8,
    width: f32,
) {
    if let Some(path) = rounded_rect_path(x, y, w, h, r) {
        scene.stroke_path(
            &path,
            &paint(rgb, opacity),
            &Stroke {
                width,
                line_cap: LineCap::Round,
                ..Stroke::default()
            },
            transform,
            None,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Frame, HEIGHT, WIDTH};
    use tank_core::{Battle, BattleSettings, TankInput, WeaponKind};

    #[test]
    fn spectator_overlay_renders_kill_feed_labels_trails_and_replay_bar_without_panic() {
        let mut battle = Battle::new_random_round(4, BattleSettings::default(), None, 4399).unwrap();
        battle.debug_set_weapon(0, WeaponKind::Laser);
        battle.debug_set_weapon(1, WeaponKind::Frag);

        let mut overlay = SpectatorOverlay::new(
            vec![
                "PyBot".to_string(),
                "Laika".to_string(),
                "Cricket3".to_string(),
                "Dummy4".to_string(),
            ],
            true,
        );
        overlay.show_trails = true;
        overlay.set_thought(0, Some("aiming bounce shot!".to_string()));
        overlay.set_thought(1, Some("dodging laser".to_string()));

        let before = battle.snapshot();
        for _ in 0..8 {
            battle
                .step(&[
                    TankInput {
                        forward: true,
                        ..TankInput::default()
                    },
                    TankInput {
                        right: true,
                        forward: true,
                        ..TankInput::default()
                    },
                    TankInput::default(),
                    TankInput::default(),
                ])
                .unwrap();
            overlay.record_trails(&battle.snapshot());
        }
        let after = battle.snapshot();

        overlay.record_hits(
            &before,
            &after,
            &[
                Hit { owner: 0, victim: 1 },
                Hit { owner: 2, victim: 2 },
            ],
        );
        assert_eq!(overlay.kill_feed.len(), 2);
        assert!(!overlay.kill_feed[0].is_self);
        assert!(overlay.kill_feed[1].is_self);
        assert_eq!(overlay.kill_feed[1].weapon_label, "Self");

        overlay.replay_bar = Some(ReplayBarState {
            current_tick: 120,
            total_ticks: 500,
            speed_label: "1.0x",
            paused: false,
            kill_ticks: vec![80, 240, 410],
            takeover_slot: Some(0),
            takeover_name: Some("PyBot".to_string()),
            takeover_origin_tick: Some(120),
        });

        let mut frame = Frame::new().unwrap();
        frame
            .draw(RenderFrame::still(&after), false, None, (WIDTH, HEIGHT))
            .unwrap();
        let baseline = frame.pixels().to_vec();

        frame
            .render_with_spectator(
                RenderFrame::still(&after),
                false,
                None,
                None,
                Some(&overlay),
                (WIDTH, HEIGHT),
            )
            .unwrap();
        let with_spectator = frame.pixels().to_vec();
        assert_ne!(baseline, with_spectator, "spectator overlay must draw visible pixels");

        // Verify Kill Feed fades and expires cleanly after 3.5s
        overlay.advance_time(3.6);
        assert!(overlay.kill_feed.is_empty());

        // Verify replay bar hit test maps start & end ticks cleanly
        assert_eq!(
            SpectatorOverlay::replay_bar_hit_test(TRACK_X, BAR_Y + 12.0, 500),
            Some(0)
        );
        assert_eq!(
            SpectatorOverlay::replay_bar_hit_test(TRACK_X + TRACK_W, BAR_Y + 12.0, 500),
            Some(500)
        );
        assert_eq!(SpectatorOverlay::replay_bar_hit_test(10.0, 10.0, 500), None);
    }

    #[test]
    fn overhead_labels_nudge_apart_when_tanks_are_identical_or_nearby() {
        let min_x = LABEL_MARGIN;
        let max_right = STAGE_W - LABEL_MARGIN;
        let min_y = LABEL_MARGIN;
        let max_bottom = ARENA_H - LABEL_MARGIN;

        let assert_non_overlapping_and_clamped = |rects: &[LabelRect]| {
            for (i, a) in rects.iter().enumerate() {
                assert!(
                    a.x0 >= min_x - LABEL_EPS && a.x1() <= max_right + LABEL_EPS,
                    "label {} out of horizontal bounds: {:?}",
                    a.id,
                    a
                );
                assert!(
                    a.y0 >= min_y - LABEL_EPS && a.y1() <= max_bottom + LABEL_EPS,
                    "label {} out of vertical bounds: {:?}",
                    a.id,
                    a
                );
                for b in &rects[i + 1..] {
                    let x_overlap = a.x0 < b.x1() && a.x1() > b.x0;
                    let y_overlap = a.y0 < b.y1() && a.y1() > b.y0;
                    assert!(
                        !(x_overlap && y_overlap),
                        "labels {} and {} overlap: {:?} vs {:?}",
                        a.id,
                        b.id,
                        a,
                        b
                    );
                }
            }
        };

        // 1. Two tanks at identical mid-arena coordinates (one with thought, one without)
        let mut identical = vec![
            LabelRect {
                id: 0,
                x0: 220.0,
                y0: 180.0,
                w: 84.0,
                h: 18.4,
            },
            LabelRect {
                id: 1,
                x0: 220.0,
                y0: 180.0,
                w: 72.0,
                h: 10.6,
            },
        ];
        resolve_overhead_label_overlaps(&mut identical, min_x, max_right, min_y, max_bottom);
        assert_non_overlapping_and_clamped(&identical);

        // 2. Three nearby tanks clustered against the top arena boundary
        let mut top_cluster = vec![
            LabelRect {
                id: 0,
                x0: 140.0,
                y0: 4.0,
                w: 80.0,
                h: 10.6,
            },
            LabelRect {
                id: 1,
                x0: 148.0,
                y0: 8.0,
                w: 78.0,
                h: 18.4,
            },
            LabelRect {
                id: 2,
                x0: 144.0,
                y0: 6.0,
                w: 76.0,
                h: 10.6,
            },
        ];
        resolve_overhead_label_overlaps(&mut top_cluster, min_x, max_right, min_y, max_bottom);
        assert_non_overlapping_and_clamped(&top_cluster);

        // 3. Two tanks clustered at the bottom arena edge (must nudge upward/sideways inside bounds)
        let mut bottom_cluster = vec![
            LabelRect {
                id: 0,
                x0: 300.0,
                y0: max_bottom - 10.6,
                w: 80.0,
                h: 10.6,
            },
            LabelRect {
                id: 1,
                x0: 305.0,
                y0: max_bottom - 18.4,
                w: 82.0,
                h: 18.4,
            },
        ];
        resolve_overhead_label_overlaps(&mut bottom_cluster, min_x, max_right, min_y, max_bottom);
        assert_non_overlapping_and_clamped(&bottom_cluster);

        // 4. Auto-flip below when tank is near top wall
        let top_y = overhead_label_anchor_y(18.0, 50.0, 18.4);
        assert!(
            top_y > 18.0,
            "label near top wall must auto-flip cleanly below tank hull, got y={top_y}"
        );
        let mid_y = overhead_label_anchor_y(180.0, 50.0, 18.4);
        assert!(
            mid_y < 180.0 - 25.0,
            "label in open arena must float cleanly above tank hull, got y={mid_y}"
        );
    }

    #[test]
    fn overhead_ammo_pips_and_multi_tank_bottom_strip_render_for_4p_and_8p() {
        // 1. Verify all 8 accent colors are distinct
        let accents: Vec<u32> = (0..8)
            .map(|id| team_accent_color(id, 8, false, false))
            .collect();
        for (i, a) in accents.iter().enumerate() {
            for b in &accents[i + 1..] {
                assert_ne!(a, b);
            }
        }

        // 2. Render 4P Live Cricket (no replay bar) with mixed weapons, live bullets & mines
        let mut battle4 = Battle::new_random_round(4, BattleSettings::default(), None, 77).unwrap();
        battle4.debug_set_weapon(1, WeaponKind::Mine);
        battle4.debug_set_weapon(2, WeaponKind::Laser);
        let fire = TankInput {
            fire: true,
            ..TankInput::default()
        };
        // Tank 0 fires 2 ordinary bullets, Tank 1 lays 1 mine (2 left)
        battle4.step(&[fire, fire, TankInput::default(), TankInput::default()]).unwrap();
        for _ in 0..3 {
            battle4.step(&[TankInput::default(); 4]).unwrap();
        }
        battle4.step(&[fire, TankInput::default(), TankInput::default(), TankInput::default()]).unwrap();
        let snap4 = battle4.snapshot();

        let overlay4 = SpectatorOverlay::new(
            vec![
                "Master4399".to_string(),
                "Sniper".to_string(),
                "Rusher".to_string(),
                "Laika".to_string(),
            ],
            true,
        );
        let mut frame = Frame::new().unwrap();
        frame
            .draw(RenderFrame::still(&snap4), false, None, (WIDTH, HEIGHT))
            .unwrap();
        let base_pixels = frame.pixels().to_vec();
        frame
            .render_with_spectator(
                RenderFrame::still(&snap4),
                false,
                None,
                None,
                Some(&overlay4),
                (WIDTH, HEIGHT),
            )
            .unwrap();
        assert_ne!(base_pixels, frame.pixels(), "4P spectator strip & overhead pips must render");

        // 3. Render 8P Replay mode (with replay bar) and verify mini ammo pip helper handles empty magazine
        let battle8 = Battle::new_random_round(8, BattleSettings::default(), None, 88).unwrap();
        let snap8 = battle8.snapshot();
        let mut overlay8 = SpectatorOverlay::new(
            (1..=8).map(|i| format!("Bot{i}")).collect(),
            true,
        );
        overlay8.replay_bar = Some(ReplayBarState {
            current_tick: 40,
            total_ticks: 200,
            speed_label: "1.0x",
            paused: false,
            kill_ticks: vec![20, 90],
            takeover_slot: None,
            takeover_name: None,
            takeover_origin_tick: None,
        });
        frame
            .render_with_spectator(
                RenderFrame::still(&snap8),
                false,
                None,
                None,
                Some(&overlay8),
                (WIDTH, HEIGHT),
            )
            .unwrap();

        // Direct pip rendering check: partial (2 live -> 3 solid + 2 hollow) vs empty (5 live)
        let mut pix_partial = Pixmap::new(64, 24).unwrap();
        let mut pix_empty = Pixmap::new(64, 24).unwrap();
        draw_mini_ammo_pips(
            &mut pix_partial,
            Transform::identity(),
            4.0,
            12.0,
            WeaponKind::Bullet,
            2,
            0,
            true,
            0xE61919,
            2.0,
            5.2,
            255,
        );
        draw_mini_ammo_pips(
            &mut pix_empty,
            Transform::identity(),
            4.0,
            12.0,
            WeaponKind::Bullet,
            5,
            0,
            true,
            0xE61919,
            2.0,
            5.2,
            255,
        );
        assert_ne!(pix_partial.data(), pix_empty.data());
    }

    #[test]
    fn label_mode_cycles_auto_fades_in_close_combat_and_keeps_thoughts_above_tanks() {
        // 1. Verify LabelMode default (FloatingTranslucent), cycling, and short labels
        let mut mode = LabelMode::default();
        assert_eq!(mode, LabelMode::FloatingTranslucent);
        assert_eq!(mode.short_label(), "透标");
        mode.cycle();
        assert_eq!(mode, LabelMode::CompactNameOnly);
        assert_eq!(mode.short_label(), "精简");
        mode.cycle();
        assert_eq!(mode, LabelMode::Hidden);
        assert_eq!(mode.short_label(), "关");
        mode.cycle();
        assert_eq!(mode, LabelMode::FloatingTranslucent);

        // 2. Verify 2v2 accent colors are distinct Red-family (0,1) vs Blue-family (2,3)
        let c0 = team_accent_color(0, 4, true, false);
        let c1 = team_accent_color(1, 4, true, false);
        let c2 = team_accent_color(2, 4, true, false);
        let c3 = team_accent_color(3, 4, true, false);
        assert_eq!(c0, 0xE61919);
        assert_eq!(c1, 0xFF6B35);
        assert_eq!(c2, 0x1A53FF);
        assert_eq!(c3, 0x0099CC);

        // 3. Build a 2v2 configured round on 10x7 maze with shields & live Chinese thoughts and render all 3 LabelModes
        let options = BattleSettings::default().with_crates(tank_core::CrateSettings::new(5, 0.45));
        let maze_opts = tank_core::MazeOptions {
            width: 10,
            height: 7,
            open_dead_ends: true,
        };
        let mut battle_2v2 =
            Battle::new_configured_round(4, options, Some(maze_opts), 0x4399, true, true).unwrap();
        battle_2v2.set_brawl_shield(true);
        for slot in 0..4 {
            battle_2v2.set_equipment(slot, Some(tank_core::EquipmentKind::Shield));
        }
        let snap_2v2 = battle_2v2.snapshot();
        assert!(snap_2v2.is_team_2v2());

        let mut overlay = SpectatorOverlay::new(
            vec![
                "Master4399".to_string(),
                "Sniper".to_string(),
                "Rusher".to_string(),
                "Laika".to_string(),
            ],
            true,
        );
        assert_eq!(overlay.label_mode, LabelMode::FloatingTranslucent);
        overlay.set_thought(0, Some("反弹弹道狙击!".to_string()));
        overlay.set_thought(1, Some("激光架点封路".to_string()));
        overlay.set_thought(2, Some("近身强攻压制".to_string()));
        overlay.set_thought(3, Some("锁定开火!".to_string()));

        let mut frame = Frame::new().unwrap();
        let mut rendered = Vec::new();
        for mode in [
            LabelMode::FloatingTranslucent,
            LabelMode::CompactNameOnly,
            LabelMode::Hidden,
        ] {
            overlay.label_mode = mode;
            frame
                .render_with_spectator(
                    RenderFrame::still(&snap_2v2),
                    false,
                    None,
                    None,
                    Some(&overlay),
                    (WIDTH, HEIGHT),
                )
                .unwrap();
            rendered.push(frame.pixels().to_vec());
        }
        assert_ne!(
            rendered[0], rendered[1],
            "FloatingTranslucent (with thoughts) and CompactNameOnly must render distinct overhead labels"
        );
        assert_ne!(
            rendered[1], rendered[2],
            "CompactNameOnly and Hidden should render differently"
        );

        // 4. Verify close-quarters enemy vs teammate vs bullet/mine proximity fade helper
        let passages: Vec<_> = (1..8)
            .map(|x| (tank_core::Cell::new(x - 1, 0), tank_core::Cell::new(x, 0)))
            .collect();
        let corridor = tank_core::Maze::from_passages(8, 1, &passages).unwrap();
        let scale = corridor.scale();
        // Tanks 0 & 1 are 1.5*scale apart (safe for teammates, close for enemies!)
        let spawns = [
            tank_core::TankPose::new(Point::new(0.5 * scale, 0.5 * scale), 90.0),
            tank_core::TankPose::new(Point::new(2.0 * scale, 0.5 * scale), 90.0),
            tank_core::TankPose::new(Point::new(6.0 * scale, 0.5 * scale), 270.0),
            tank_core::TankPose::new(Point::new(7.5 * scale, 0.5 * scale), 270.0),
        ];
        let mut ffa_close = Battle::new(corridor.clone(), BattleSettings::default(), &spawns).unwrap();
        let snap_ffa = ffa_close.snapshot();
        let origin = Point::new(0.0, 0.0);
        let p0 = snap_ffa.tanks()[0].pose.position;
        let rect0 = LabelRect {
            id: 0,
            x0: (p0.x as f32 - 36.0).max(LABEL_MARGIN),
            y0: overhead_label_anchor_y(p0.y as f32, scale as f32, 18.4),
            w: 72.0,
            h: 18.4,
        };
        assert!(
            compute_label_fade(
                RenderFrame::still(&snap_ffa),
                origin,
                0,
                p0,
                rect0,
                scale as f32,
            ),
            "FFA enemy at 1.5*scale (< 2.4*scale) must trigger translucent fade"
        );

        // Even during close combat (fade == true), FloatingTranslucent must STILL render live thoughts above tanks!
        let mut close_overlay = SpectatorOverlay::new(
            vec!["A".into(), "B".into(), "C".into(), "D".into()],
            true,
        );
        close_overlay.set_thought(0, Some("贴身绕后搏杀!".to_string()));
        close_overlay.label_mode = LabelMode::FloatingTranslucent;
        frame
            .render_with_spectator(
                RenderFrame::still(&snap_ffa),
                false,
                None,
                None,
                Some(&close_overlay),
                (WIDTH, HEIGHT),
            )
            .unwrap();
        let close_with_thought = frame.pixels().to_vec();
        close_overlay.label_mode = LabelMode::CompactNameOnly;
        frame
            .render_with_spectator(
                RenderFrame::still(&snap_ffa),
                false,
                None,
                None,
                Some(&close_overlay),
                (WIDTH, HEIGHT),
            )
            .unwrap();
        assert_ne!(
            close_with_thought,
            frame.pixels(),
            "FloatingTranslucent must keep thoughts visible (softened) during close combat rather than hiding them"
        );

        // Enable 2v2: tank 1 is now tank 0's teammate at 1.5*scale (>= 1.1*scale), enemies are >= 5.5*scale away -> NO fade!
        ffa_close.set_team_2v2(true);
        let snap_team = ffa_close.snapshot();
        assert!(
            !compute_label_fade(
                RenderFrame::still(&snap_team),
                origin,
                0,
                p0,
                rect0,
                scale as f32,
            ),
            "2v2 teammate at 1.5*scale should NOT falsely trigger combat fade"
        );

        // Fire a bullet from tank 0 so a bullet is right near its label -> triggers bullet_near translucent fade!
        ffa_close
            .step(&[
                TankInput {
                    fire: true,
                    ..TankInput::default()
                },
                TankInput::default(),
                TankInput::default(),
                TankInput::default(),
            ])
            .unwrap();
        let snap_bullet = ffa_close.snapshot();
        let p0_b = snap_bullet.tanks()[0].pose.position;
        let rect0_b = LabelRect {
            id: 0,
            x0: (p0_b.x as f32 - 36.0).max(LABEL_MARGIN),
            y0: overhead_label_anchor_y(p0_b.y as f32, scale as f32, 18.4),
            w: 72.0,
            h: 18.4,
        };
        assert!(
            compute_label_fade(
                RenderFrame::still(&snap_bullet),
                origin,
                0,
                p0_b,
                rect0_b,
                scale as f32,
            ),
            "nearby bullet within 1.35*scale of label box must trigger translucent fade"
        );

        // Plant a visible mine from tank 2 right near its label -> triggers mine proximity fade!
        let mut mine_battle = Battle::new(corridor, BattleSettings::default(), &spawns).unwrap();
        mine_battle.set_team_2v2(true);
        mine_battle.debug_set_weapon(2, WeaponKind::Mine);
        mine_battle
            .step(&[
                TankInput::default(),
                TankInput::default(),
                TankInput {
                    fire: true,
                    ..TankInput::default()
                },
                TankInput::default(),
            ])
            .unwrap();
        let snap_mine = mine_battle.snapshot();
        let p2 = snap_mine.tanks()[2].pose.position;
        let rect2 = LabelRect {
            id: 2,
            x0: (p2.x as f32 - 36.0).max(LABEL_MARGIN),
            y0: overhead_label_anchor_y(p2.y as f32, scale as f32, 18.4),
            w: 72.0,
            h: 18.4,
        };
        assert!(
            compute_label_fade(
                RenderFrame::still(&snap_mine),
                origin,
                2,
                p2,
                rect2,
                scale as f32,
            ),
            "visible mine within 1.35*scale of label box must trigger translucent fade"
        );

        // 5. Verify clean bottom score strip does NOT render live thoughts (thoughts belong above tanks)
        let mut battle2 = Battle::new_random_round(2, BattleSettings::default(), None, 99).unwrap();
        battle2.set_equipment(0, Some(tank_core::EquipmentKind::Shield));
        let snap2 = battle2.snapshot();
        let mut overlay2 = SpectatorOverlay::new(
            vec!["Master4399".to_string(), "Laika".to_string()],
            false,
        );
        frame
            .render_with_spectator(
                RenderFrame::still(&snap2),
                false,
                None,
                None,
                Some(&overlay2),
                (WIDTH, HEIGHT),
            )
            .unwrap();
        let hidden_no_thoughts = frame.pixels().to_vec();
        overlay2.set_thought(0, Some("贴墙反弹预判".to_string()));
        overlay2.set_thought(1, Some("追击敌方".to_string()));
        frame
            .render_with_spectator(
                RenderFrame::still(&snap2),
                false,
                None,
                None,
                Some(&overlay2),
                (WIDTH, HEIGHT),
            )
            .unwrap();
        assert_eq!(
            hidden_no_thoughts,
            frame.pixels(),
            "bottom score cards must stay clean without rendering live thoughts"
        );
    }
}
