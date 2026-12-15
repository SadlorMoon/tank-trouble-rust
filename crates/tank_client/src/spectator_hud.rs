//! Pure-Rust 4399 light-aesthetic Spectator & Battle HUD overlay (`Painter`-based).
//!
//! Provides:
//! - [`LabelMode`] 3-state overhead label toggle (`FloatingTranslucent` / `CompactNameOnly` / `Hidden`)
//! - Authoritative [`SimEvent::Kill`]-driven sliding & fading Kill Feed at the top middle of the maze
//!   (max 4 cards, `5000 ms`), leaving the maze corners to the team chat ([`crate::chat_feed`])
//! - Anti-obstruction overhead nameplates with explicit team prefix (`RenderSnapshot::team_of` only),
//!   local human `★` marker, weapon/shield/El Toro badges, mini ammo pips, 2nd-line Chinese AI thoughts,
//!   top-edge auto flip-down, deterministic overlap push-apart, and close-combat / projectile proximity auto-fade.

use std::collections::VecDeque;

use tank_core::{
    EquipmentSnapshot, KillWeapon, Point, RenderSnapshot, RoundPhase, SimEvent, TankId, WeaponKind,
};

use crate::interpolate::RenderFrame;
use crate::painter::{
    Affine2d, Painter, Rgba, StrokeStyle, TextAlign, TextBaseline, TextStyle, Viewport,
    ARENA_HEIGHT, STAGE_WIDTH,
};
use crate::render::layout::CssRect;
use crate::render::side_panels::carry_to_next_line;
use crate::render::{arena_stage_view, TankColors};

pub const MAX_KILL_FEED_ENTRIES: usize = 4;
/// A kill card stays 5 s, long enough to read in a recorded video.
pub const KILL_FEED_DURATION_MS: f64 = 5000.0;

const KILL_FEED_SLIDE_IN_MS: f64 = 180.0;
const KILL_FEED_FADE_OUT_MS: f64 = 650.0;
/// How strongly a kill card shows while the fighting is under it (same as the team chat).
pub(crate) const KILL_FEED_COVERED_ALPHA: f32 = 0.35;
const MAX_THOUGHT_CHARS: usize = 26;
/// How long a new thought keeps its tag opaque: its whole life, which the
/// protocol sets to `THOUGHT_TTL` ticks (50 ticks, 2 s). A bot that repeats the
/// same text does not extend it, so a thought never outlives this.
pub const THOUGHT_NEW_MS: f64 = tank_core::display::THOUGHT_TTL as f64 * 40.0;
/// Centre to barrel tip of a tank, plus a small gap, in arena units (hull half
/// length 40.5 × 0.55 = 22.3; the barrel reaches about 31).
const TANK_REACH_UNITS: f32 = 34.0;
/// Background alpha of a head tag: just after a new thought, and afterwards.
const TAG_BG_NEW: f32 = 242.0;
const TAG_BG_SETTLED: f32 = 150.0;

const LABEL_MARGIN: f32 = 4.0;
const LABEL_GAP_X: f32 = 2.5;
const LABEL_GAP_Y: f32 = 3.0;
const LABEL_EPS: f32 = 0.01;

/// Three-state overhead tank nameplate display mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LabelMode {
    /// Translucent floating pill with name, weapon/equipment tags, mini ammo pips, and live AI thought.
    #[default]
    FloatingTranslucent,
    /// Compact single-line pill showing only team dot, human star, explicit team tag, and player name.
    CompactNameOnly,
    /// Hides all overhead tank nameplates.
    Hidden,
}

impl LabelMode {
    pub const fn cycle(self) -> Self {
        match self {
            Self::FloatingTranslucent => Self::CompactNameOnly,
            Self::CompactNameOnly => Self::Hidden,
            Self::Hidden => Self::FloatingTranslucent,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::FloatingTranslucent => "透标(武器+AI想法)",
            Self::CompactNameOnly => "精简(仅名字)",
            Self::Hidden => "隐藏",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::FloatingTranslucent => "名牌:透标",
            Self::CompactNameOnly => "名牌:精简",
            Self::Hidden => "名牌:隐藏",
        }
    }
}

/// Stage-space bounding box of an overhead tank nameplate used for overlap push-apart and proximity fade.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelRect {
    pub id: TankId,
    pub x0: f32,
    pub y0: f32,
    pub w: f32,
    pub h: f32,
}

impl LabelRect {
    #[inline]
    pub fn x1(self) -> f32 {
        self.x0 + self.w
    }

    #[inline]
    pub fn y1(self) -> f32 {
        self.y0 + self.h
    }
}

/// Authoritative kill-feed entry populated from [`SimEvent::Kill`].
#[derive(Clone, Debug, PartialEq)]
pub struct KillFeedEntry {
    pub killer_id: TankId,
    pub killer_name: String,
    pub killer_rgb: u32,
    pub victim_id: TankId,
    pub victim_name: String,
    pub victim_rgb: u32,
    pub weapon: KillWeapon,
    pub weapon_label: &'static str,
    pub is_self: bool,
    pub elapsed_ms: f64,
}

/// Light-4399 spectator & combat HUD state machine.
#[derive(Clone, Debug)]
pub struct SpectatorHud {
    pub label_mode: LabelMode,
    thoughts: Vec<Option<String>>,
    /// How long each seat's thought has read as it does now, in ms.
    thought_age_ms: Vec<f64>,
    kill_feed: VecDeque<KillFeedEntry>,
}

impl Default for SpectatorHud {
    fn default() -> Self {
        Self::new()
    }
}

impl SpectatorHud {
    pub fn new() -> Self {
        Self {
            label_mode: LabelMode::FloatingTranslucent,
            thoughts: Vec::new(),
            thought_age_ms: Vec::new(),
            kill_feed: VecDeque::with_capacity(MAX_KILL_FEED_ENTRIES + 1),
        }
    }

    pub fn clear(&mut self) {
        self.clear_kill_feed();
        self.clear_thoughts();
    }

    pub fn clear_kill_feed(&mut self) {
        self.kill_feed.clear();
    }

    pub fn clear_thoughts(&mut self) {
        for slot in &mut self.thoughts {
            *slot = None;
        }
    }

    pub fn cycle_label_mode(&mut self) -> LabelMode {
        self.label_mode = self.label_mode.cycle();
        self.label_mode
    }

    pub fn set_thought(&mut self, slot: usize, thought: Option<String>) {
        if slot >= 64 {
            return;
        }
        if self.thoughts.len() <= slot {
            self.thoughts.resize(slot + 1, None);
            self.thought_age_ms.resize(slot + 1, f64::INFINITY);
        }
        let next = thought.and_then(|raw| {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(truncate_chars(trimmed, MAX_THOUGHT_CHARS))
            }
        });
        if next != self.thoughts[slot] {
            self.thought_age_ms[slot] = 0.0;
            self.thoughts[slot] = next;
        }
    }

    /// Whether this seat's thought changed in the last [`THOUGHT_NEW_MS`].
    pub fn thought_is_new(&self, slot: usize) -> bool {
        self.thought(slot).is_some() && self.thought_age_ms.get(slot).is_some_and(|&a| a < THOUGHT_NEW_MS)
    }

    pub fn thought(&self, slot: usize) -> Option<&str> {
        self.thoughts.get(slot).and_then(Option::as_deref)
    }

    pub fn kill_feed(&self) -> &VecDeque<KillFeedEntry> {
        &self.kill_feed
    }

    /// Advances millisecond timers for kill-feed slide-in and fade-out, expiring entries at `5000 ms`.
    pub fn advance_time_ms(&mut self, dt_ms: f64) {
        if !dt_ms.is_finite() || dt_ms <= 0.0 {
            return;
        }
        for entry in &mut self.kill_feed {
            entry.elapsed_ms += dt_ms;
        }
        for age in &mut self.thought_age_ms {
            *age += dt_ms;
        }
        while self
            .kill_feed
            .front()
            .is_some_and(|e| e.elapsed_ms >= KILL_FEED_DURATION_MS)
        {
            self.kill_feed.pop_front();
        }
    }

    /// Consumes authoritative [`SimEvent::Kill`] items into the top-right kill feed.
    pub fn observe_tick(
        &mut self,
        _prev: Option<&RenderSnapshot>,
        curr: &RenderSnapshot,
        events: &[SimEvent],
        player_names: &[String],
        is_laika_1v1: bool,
    ) {
        let count = curr.tanks().len();

        for &ev in events {
            if let SimEvent::Kill {
                owner,
                victim,
                weapon,
            } = ev
            {
                let is_self = owner == victim;
                let killer_name = resolve_tank_name(owner, count, player_names, is_laika_1v1);
                let victim_name = resolve_tank_name(victim, count, player_names, is_laika_1v1);
                let killer_rgb =
                    TankColors::player_for_snapshot(owner, curr, is_laika_1v1).turret;
                let victim_rgb =
                    TankColors::player_for_snapshot(victim, curr, is_laika_1v1).turret;
                let (weapon_label, _, _, _) = kill_weapon_badge_palette(weapon, is_self);

                while self.kill_feed.len() >= MAX_KILL_FEED_ENTRIES {
                    self.kill_feed.pop_front();
                }
                self.kill_feed.push_back(KillFeedEntry {
                    killer_id: owner,
                    killer_name,
                    killer_rgb,
                    victim_id: victim,
                    victim_name,
                    victim_rgb,
                    weapon,
                    weapon_label,
                    is_self,
                    elapsed_ms: 0.0,
                });
            }
        }
    }

    /// Draws overhead tank nameplates with explicit team tags, human `★`, weapon/shield/El Toro badges,
    /// mini ammo pips, 2nd-line AI thoughts, top-edge auto flip, overlap push-apart, and combat auto-fade.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_overhead_labels(
        &self,
        painter: &mut dyn Painter,
        viewport: Viewport,
        shake_backing: (f32, f32),
        frame: RenderFrame<'_>,
        origin: Point,
        player_names: &[String],
        human_slot_mask: u16,
        max_bullets: usize,
        is_laika_1v1: bool,
    ) {
        let mode = self.label_mode;
        let snapshot = frame.snapshot;
        if mode == LabelMode::Hidden
            || matches!(snapshot.phase(), RoundPhase::Reset { .. })
            || snapshot.tanks().is_empty()
        {
            return;
        }

        struct PreparedLabel {
            rect: LabelRect,
            tank_pos: Point,
            header: String,
            thought: Vec<String>,
            thought_new: bool,
            weapon: WeaponKind,
            live_bullets: usize,
            mines_left: u32,
            pips_w: f32,
            is_human: bool,
            accent: u32,
        }

        let count = snapshot.tanks().len();
        let stage_xf = viewport.stage_to_backing();
        let arena_xf = arena_stage_view(snapshot, origin, viewport);
        let shaken_stage_xf = stage_xf.post_translate(shake_backing.0, shake_backing.1);
        let cell_stage = (snapshot.scale() as f32 * arena_xf.a).max(16.0);
        // The tag sits just past the barrel tip of a tank pointing straight at it, so it
        // stays next to its own tank on a big screen without covering it.
        let tag_clearance = (TANK_REACH_UNITS * arena_xf.a).min(cell_stage * 0.56);
        // Tags stay above the maze's own bottom edge. Beside the player columns the maze
        // reaches further down the screen than the classic stage did.
        let (_, maze_h, border) = crate::render::layout::maze_footprint(snapshot);
        let maze_bottom = arena_xf.apply(0.0, origin.y as f32 - border + maze_h).1;
        let tag_bottom = ARENA_HEIGHT.max(maze_bottom);
        let bullet_cap = max_bullets.clamp(1, 10);

        let compact_crowd = count >= 7;
        // Text sizes are chosen in screen pixels for a 1080p recording (name 24 px,
        // thought 22 px there; 22 / 20 with seven or more tanks), never below 11 / 10.5 px
        // on a phone, and turned into stage units here. Everything else on the tag
        // scales with the name.
        let css_per_unit = (viewport.stage_scale / viewport.dpr.max(0.01)).max(0.01);
        let (name_px, thought_px) = if compact_crowd {
            (viewport.video_px(22.0, 11.0), viewport.video_px(20.0, 10.5))
        } else {
            (viewport.video_px(24.0, 11.0), viewport.video_px(22.0, 10.5))
        };
        let header_size = name_px / css_per_unit;
        let thought_size = thought_px / css_per_unit;
        let g = header_size / 8.4;
        let pad_x = 3.8 * g;
        let dot_r = 2.1 * g;
        let dot_gap = 3.0 * g;
        let pip_gap = 4.0 * g;
        let pip_r = 1.55 * g;
        let pip_step = 4.1 * g;
        let top_row_h = 12.4 * g;
        let thought_line_h = thought_size * 1.08;
        let show_rich = mode == LabelMode::FloatingTranslucent;

        let mut prepared: Vec<PreparedLabel> = Vec::with_capacity(count);
        for tank in snapshot.tanks().iter().filter(|t| t.alive) {
            let pose = frame.tank_pose(tank.id, tank.pose);
            let (sx, sy) = arena_xf.apply(
                (pose.position.x + origin.x) as f32,
                (pose.position.y + origin.y) as f32,
            );
            let is_human = tank.id < 16 && (human_slot_mask & (1u16 << tank.id)) != 0;
            let base_name = resolve_tank_name(tank.id, count, player_names, is_laika_1v1);

            let mut header = String::with_capacity(base_name.len() + 20);
            if is_human {
                header.push('★');
            }
            header.push_str(&base_name);

            if show_rich {
                let wtag = weapon_cn_short(tank.weapon);
                let eq_tag = equipment_short_badge(snapshot, tank.id);
                if !wtag.is_empty() || eq_tag.is_some() {
                    header.push(' ');
                    header.push('[');
                    header.push_str(wtag);
                    if let Some(eq) = eq_tag {
                        if !wtag.is_empty() {
                            header.push('·');
                        }
                        header.push_str(&eq);
                    }
                    header.push(']');
                }
            }

            let thought = if show_rich {
                self.thought(tank.id).filter(|s| !s.is_empty())
            } else {
                None
            };

            let header_w = painter.measure_text(&header, header_size, true).max(12.0 * g);
            let pips_w = if show_rich {
                overhead_pips_width(tank.weapon, bullet_cap, pip_r, pip_step)
            } else {
                0.0
            };
            let top_row_w = dot_r * 2.0
                + dot_gap
                + header_w
                + if pips_w > 0.0 { pip_gap + pips_w } else { 0.0 };
            // A thought wraps onto at most two lines about three cells wide, so a long
            // one makes the tag taller rather than wide across the maze.
            let wrap_w = top_row_w.max(cell_stage * 2.8).max(thought_size * 10.0);
            let thought_lines = thought.map_or_else(Vec::new, |th| wrap_thought(painter, th, wrap_w, thought_size));
            let thought_w = thought_lines
                .iter()
                .map(|l| painter.measure_text(l, thought_size, false))
                .fold(0.0, f32::max);
            let pill_w = top_row_w.max(thought_w) + pad_x * 2.0;
            let pill_h = top_row_h + thought_lines.len() as f32 * thought_line_h + if thought_lines.is_empty() { 0.0 } else { 1.6 * g };

            let x0 = (sx - pill_w * 0.5)
                .clamp(LABEL_MARGIN, (STAGE_WIDTH - pill_w - LABEL_MARGIN).max(LABEL_MARGIN));
            let y0 = overhead_label_anchor_y(sy, tag_clearance, pill_h, tag_bottom);
            let accent = TankColors::player_for_snapshot(tank.id, snapshot, is_laika_1v1).turret;

            prepared.push(PreparedLabel {
                rect: LabelRect {
                    id: tank.id,
                    x0,
                    y0,
                    w: pill_w,
                    h: pill_h,
                },
                tank_pos: pose.position,
                header,
                thought_new: !thought_lines.is_empty() && self.thought_is_new(tank.id),
                thought: thought_lines,
                weapon: tank.weapon,
                live_bullets: tank.live_bullets,
                mines_left: tank.mines_left,
                pips_w,
                is_human,
                accent,
            });
        }

        let mut rects: Vec<LabelRect> = prepared.iter().map(|p| p.rect).collect();
        resolve_overhead_label_overlaps(
            &mut rects,
            LABEL_MARGIN,
            STAGE_WIDTH - LABEL_MARGIN,
            LABEL_MARGIN,
            tag_bottom - LABEL_MARGIN,
        );
        for resolved in rects {
            if let Some(item) = prepared.iter_mut().find(|p| p.rect.id == resolved.id) {
                item.rect = resolved;
            }
        }

        painter.set_transform(shaken_stage_xf);
        for item in prepared {
            let fade_factor = compute_label_fade(
                frame,
                origin,
                item.rect.id,
                item.tank_pos,
                item.rect,
                cell_stage,
                arena_xf,
            );
            // A new thought: opaque white tag for 3 s so it is read; then see-through.
            // Close combat / bullet near the tag: `fade_factor` drops to `0.16`, so the
            // tag nearly disappears and the fight stays visible.
            let bg_base = if item.thought_new { TAG_BG_NEW } else { TAG_BG_SETTLED };
            let bg_alpha = (bg_base * fade_factor).round().clamp(18.0, 245.0) as u8;
            let border_alpha = (214.0 * fade_factor).round().clamp(30.0, 235.0) as u8;
            let text_factor = 0.62 + 0.38 * fade_factor;
            let text_alpha = (232.0 * text_factor).round().clamp(142.0, 240.0) as u8;
            let halo_alpha = (195.0 * text_factor).round().clamp(115.0, 210.0) as u8;
            let pips_alpha = (228.0 * text_factor).round().clamp(140.0, 235.0) as u8;
            let dot_alpha = (236.0 * text_factor).round().clamp(150.0, 242.0) as u8;

            let bg_rgb = if item.is_human { 0xFFF9E6 } else { 0xFFFFFF };
            let border_rgb = if item.is_human { 0xE67E22 } else { item.accent };
            let stroke_w = if item.is_human { 1.05 } else { 0.85 };

            painter.fill_rounded_rect(
                item.rect.x0,
                item.rect.y0,
                item.rect.w,
                item.rect.h,
                3.0 * g,
                Rgba::rgba(bg_rgb, bg_alpha),
            );
            painter.stroke_rounded_rect(
                item.rect.x0,
                item.rect.y0,
                item.rect.w,
                item.rect.h,
                3.0 * g,
                Rgba::rgba(border_rgb, border_alpha),
                StrokeStyle::solid(stroke_w * g.sqrt()),
            );

            let top_cy = item.rect.y0 + top_row_h * 0.5;
            let dot_cx = item.rect.x0 + pad_x + dot_r;
            painter.fill_circle(dot_cx, top_cy, dot_r, Rgba::rgba(item.accent, dot_alpha));

            let header_x = item.rect.x0 + pad_x + dot_r * 2.0 + dot_gap;
            draw_haloed_text(
                painter,
                &item.header,
                header_x,
                top_cy,
                header_size,
                true,
                Rgba::rgba(0x181E27, text_alpha),
                Rgba::rgba(0xFFFFFF, halo_alpha),
                0.55 * g,
            );

            if show_rich && item.pips_w > 0.0 {
                let pips_left_x = item.rect.x1() - pad_x - item.pips_w;
                draw_mini_ammo_pips(
                    painter,
                    pips_left_x,
                    top_cy,
                    item.weapon,
                    item.live_bullets,
                    item.mines_left,
                    bullet_cap,
                    snapshot.tick(),
                    item.accent,
                    pip_r,
                    pip_step,
                    pips_alpha,
                );
            }

            for (i, line) in item.thought.iter().enumerate() {
                let thought_cy = item.rect.y0 + top_row_h + thought_line_h * (i as f32 + 0.38);
                draw_haloed_text(
                    painter,
                    line,
                    item.rect.x0 + pad_x,
                    thought_cy,
                    thought_size,
                    false,
                    Rgba::rgba(0x243247, text_alpha),
                    Rgba::rgba(0xFFFFFF, halo_alpha),
                    0.50 * g,
                );
            }
        }
        painter.set_transform(Affine2d::IDENTITY);
    }

    /// Draws up to `max_entries` (at most 4) sliding and fading kill cards centred at the
    /// top of `maze` (CSS pixels), newest on top. A card turns faint while a point in
    /// `avoid` (tanks, bullets, shots; CSS pixels) is under or near it, and a small
    /// screen passes a lower `max_entries` so more of the maze stays clear.
    pub fn draw_kill_feed_over(
        &self,
        painter: &mut dyn Painter,
        viewport: Viewport,
        maze: CssRect,
        avoid: &[(f32, f32)],
        max_entries: usize,
    ) {
        if self.kill_feed.is_empty() {
            return;
        }

        // Sized for a 1080p recording: names about 29 px there, scaling with the screen
        // height, never smaller than about 10.5 px on a phone.
        let ui_scale = viewport.video_px(2.6, 0.95);
        let font_size = 11.0 * ui_scale;
        let badge_font_size = 10.0 * ui_scale;
        let card_h = 22.0 * ui_scale;
        let gap_y = 5.0 * ui_scale;
        let pad_x = 8.0 * ui_scale;
        let inner_gap = 5.5 * ui_scale;
        let mut cursor_y = maze.y + (6.0 * ui_scale).max(5.0);
        let centre_x = maze.x + maze.w * 0.5;

        painter.save();
        painter.set_transform(Affine2d::scale(viewport.dpr, viewport.dpr));
        // Cards slide in from above; nothing is drawn outside the maze meanwhile.
        painter.clip_rect(maze.x, maze.y, maze.w, maze.h);

        for entry in self.kill_feed.iter().rev().take(max_entries.min(MAX_KILL_FEED_ENTRIES)) {
            let remaining_ms = KILL_FEED_DURATION_MS - entry.elapsed_ms;
            if remaining_ms <= 0.0 {
                continue;
            }
            let in_t = (entry.elapsed_ms / KILL_FEED_SLIDE_IN_MS).clamp(0.0, 1.0) as f32;
            let ease_in = 1.0 - (1.0 - in_t) * (1.0 - in_t);
            let out_t = (remaining_ms / KILL_FEED_FADE_OUT_MS).clamp(0.0, 1.0) as f32;
            let alpha_factor = ease_in.min(out_t);

            if (252.0 * alpha_factor).round() <= 0.0 {
                continue;
            }

            let (_, pill_bg, pill_border, pill_fg) =
                kill_weapon_badge_palette(entry.weapon, entry.is_self);
            let badge_w = painter
                .measure_text(entry.weapon_label, badge_font_size, true)
                .max(18.0)
                + 10.0 * ui_scale;
            let badge_h = 15.0 * ui_scale;

            let (card_w, w_first, w_second) = if entry.is_self {
                let w_v = painter
                    .measure_text(&entry.victim_name, font_size, true)
                    .max(14.0);
                (pad_x * 2.0 + 3.0 * ui_scale + w_v + inner_gap + badge_w, w_v, 0.0)
            } else {
                let w_k = painter
                    .measure_text(&entry.killer_name, font_size, true)
                    .max(14.0);
                let w_v = painter
                    .measure_text(&entry.victim_name, font_size, true)
                    .max(14.0);
                (
                    pad_x * 2.0
                        + 3.0 * ui_scale
                        + w_k
                        + inner_gap
                        + badge_w
                        + inner_gap
                        + w_v,
                    w_k,
                    w_v,
                )
            };

            let card_x = (centre_x - card_w * 0.5).max(maze.x);
            let card_y = cursor_y - (1.0 - ease_in) * 12.0 * ui_scale;
            let margin = 20.0 * ui_scale;
            let covered = avoid.iter().any(|&(x, y)| {
                x > card_x - margin && x < card_x + card_w + margin
                    && y > card_y - margin && y < card_y + card_h + margin
            });
            let alpha_factor = if covered { alpha_factor * KILL_FEED_COVERED_ALPHA } else { alpha_factor };
            let bg_alpha = (238.0 * alpha_factor).round().clamp(0.0, 245.0) as u8;
            let border_alpha = (220.0 * alpha_factor).round().clamp(0.0, 235.0) as u8;
            let ink_alpha = (252.0 * alpha_factor).round().clamp(0.0, 255.0) as u8;

            painter.fill_rounded_rect(
                card_x,
                card_y,
                card_w,
                card_h,
                4.5 * ui_scale,
                Rgba::rgba(0xF9FAFC, bg_alpha),
            );
            painter.stroke_rounded_rect(
                card_x,
                card_y,
                card_w,
                card_h,
                4.5 * ui_scale,
                Rgba::rgba(0xA9B2C0, border_alpha),
                StrokeStyle::solid(1.5),
            );
            // Left team accent stripe
            let stripe_rgb = if entry.is_self {
                entry.victim_rgb
            } else {
                entry.killer_rgb
            };
            painter.fill_rounded_rect(
                card_x + 1.5 * ui_scale,
                card_y + 2.5 * ui_scale,
                4.0 * ui_scale,
                card_h - 5.0 * ui_scale,
                2.0 * ui_scale,
                Rgba::rgba(stripe_rgb, ink_alpha),
            );

            let mid_y = card_y + card_h * 0.5;
            let mut x = card_x + pad_x + 3.0 * ui_scale;

            if entry.is_self {
                painter.draw_text(
                    &entry.victim_name,
                    x,
                    mid_y,
                    TextStyle {
                        size_px: font_size,
                        weight_bold: true,
                        color: Rgba::rgba(darken_for_light_bg(entry.victim_rgb), ink_alpha),
                        align: TextAlign::Left,
                        baseline: TextBaseline::Middle,
                    },
                );
                x += w_first + inner_gap;
                draw_weapon_capsule(
                    painter,
                    x,
                    mid_y - badge_h * 0.5,
                    badge_w,
                    badge_h,
                    entry.weapon_label,
                    badge_font_size,
                    pill_bg,
                    pill_border,
                    pill_fg,
                    alpha_factor,
                );
            } else {
                painter.draw_text(
                    &entry.killer_name,
                    x,
                    mid_y,
                    TextStyle {
                        size_px: font_size,
                        weight_bold: true,
                        color: Rgba::rgba(darken_for_light_bg(entry.killer_rgb), ink_alpha),
                        align: TextAlign::Left,
                        baseline: TextBaseline::Middle,
                    },
                );
                x += w_first + inner_gap;
                draw_weapon_capsule(
                    painter,
                    x,
                    mid_y - badge_h * 0.5,
                    badge_w,
                    badge_h,
                    entry.weapon_label,
                    badge_font_size,
                    pill_bg,
                    pill_border,
                    pill_fg,
                    alpha_factor,
                );
                x += badge_w + inner_gap;
                let _ = w_second;
                painter.draw_text(
                    &entry.victim_name,
                    x,
                    mid_y,
                    TextStyle {
                        size_px: font_size,
                        weight_bold: true,
                        color: Rgba::rgba(darken_for_light_bg(entry.victim_rgb), ink_alpha),
                        align: TextAlign::Left,
                        baseline: TextBaseline::Middle,
                    },
                );
            }

            cursor_y += card_h + gap_y;
        }

        painter.restore();
        painter.set_transform(Affine2d::IDENTITY);
    }
}

/// Computes top-edge auto-flip Y coordinate in `692x400` stage space.
/// When the tank is near the top wall of the maze, flips the nameplate cleanly below the tank hull.
/// `clearance` is the stage distance from the tank's centre to the near edge of the tag;
/// `bottom` is the lowest stage y a tag may reach.
pub fn overhead_label_anchor_y(tank_stage_y: f32, clearance: f32, pill_h: f32, bottom: f32) -> f32 {
    let above_y = tank_stage_y - clearance - pill_h;
    let max_y = (bottom - pill_h - LABEL_MARGIN).max(LABEL_MARGIN);
    if above_y < LABEL_MARGIN {
        (tank_stage_y + clearance).clamp(LABEL_MARGIN, max_y)
    } else {
        above_y.clamp(LABEL_MARGIN, max_y)
    }
}

/// Deterministically nudges colliding overhead label rectangles apart vertically/horizontally.
pub fn resolve_overhead_label_overlaps(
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
                candidates.push((desired_x, other.y0 - step_y));
                candidates.push((desired_x, other.y1() + LABEL_GAP_Y));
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
                let score = (dx * 0.9).hypot(dy) + if y > desired_y { 0.25 } else { 0.0 };
                if best.is_none_or(|(_, _, best_score)| score < best_score) {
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

/// Computes background/border opacity multiplier (`0.16..=1.0`) for an overhead nameplate.
///
/// Drops opacity smoothly down to `0.16` (yielding `~0.12..0.14` final background/border alpha)
/// whenever:
/// - an enemy tank is within `< 2.4 * scale`,
/// - an explicit ally (`RenderSnapshot::is_ally`) is within `< 1.1 * scale`, or
/// - a visible bullet, special projectile, or visible mine (`opacity > 0.0`) is within
///   `< 1.35 * scale` of the nameplate rectangle.
pub fn compute_label_fade(
    frame: RenderFrame<'_>,
    origin: Point,
    tank_id: TankId,
    tank_pos: Point,
    label_rect: LabelRect,
    cell_stage: f32,
    arena_xf: Affine2d,
) -> f32 {
    const MIN_FADE: f32 = 0.16;

    let snapshot = frame.snapshot;
    let world_scale = snapshot.scale().max(1.0) as f32;
    let mut factor = 1.0_f32;

    for other in snapshot.tanks().iter().filter(|o| o.alive && o.id != tank_id) {
        let op = frame.tank_pose(other.id, other.pose).position;
        let dist = ((op.x - tank_pos.x) as f32).hypot((op.y - tank_pos.y) as f32);
        if snapshot.is_ally(tank_id, other.id) {
            let hard = 1.1 * world_scale;
            let soft = 1.45 * world_scale;
            if dist < hard {
                return MIN_FADE;
            } else if dist < soft {
                let t = (dist - hard) / (soft - hard);
                factor = factor.min(MIN_FADE + (1.0 - MIN_FADE) * t);
            }
        } else {
            let hard = 2.4 * world_scale;
            let soft = 2.95 * world_scale;
            if dist < hard {
                return MIN_FADE;
            } else if dist < soft {
                let t = (dist - hard) / (soft - hard);
                factor = factor.min(MIN_FADE + (1.0 - MIN_FADE) * t);
            }
        }
    }

    let hazard_hard = 1.35 * cell_stage;
    let hazard_soft = 1.75 * cell_stage;
    let mut min_hazard_dist = f32::INFINITY;

    for (i, b) in snapshot.bullets().iter().enumerate() {
        let bp = frame.bullet_position(i, b.position);
        let (bx, by) = arena_xf.apply((bp.x + origin.x) as f32, (bp.y + origin.y) as f32);
        let d = point_dist_sq_to_rect(bx, by, label_rect).sqrt();
        if d < hazard_hard {
            return MIN_FADE;
        }
        min_hazard_dist = min_hazard_dist.min(d);
    }

    for (i, &p) in snapshot.projectiles().iter().enumerate() {
        if p.opacity <= 0.0 {
            continue;
        }
        let pp = frame.projectile(i, p).position;
        let (px, py) = arena_xf.apply((pp.x + origin.x) as f32, (pp.y + origin.y) as f32);
        let d = point_dist_sq_to_rect(px, py, label_rect).sqrt();
        if d < hazard_hard {
            return MIN_FADE;
        }
        min_hazard_dist = min_hazard_dist.min(d);
    }

    for m in snapshot.mines() {
        if m.opacity <= 0.0 {
            continue;
        }
        let (mx, my) = arena_xf.apply(
            (m.position.x + origin.x) as f32,
            (m.position.y + origin.y) as f32,
        );
        let d = point_dist_sq_to_rect(mx, my, label_rect).sqrt();
        if d < hazard_hard {
            return MIN_FADE;
        }
        min_hazard_dist = min_hazard_dist.min(d);
    }

    if min_hazard_dist < hazard_soft {
        let t = (min_hazard_dist - hazard_hard) / (hazard_soft - hazard_hard);
        factor = factor.min(MIN_FADE + (1.0 - MIN_FADE) * t);
    }

    factor
}

/// Returns `(cn_label, pill_bg_rgb, pill_border_rgb, pill_text_rgb)` in pure light-4399 high-contrast colors.
pub const fn kill_weapon_badge_palette(
    weapon: KillWeapon,
    is_self: bool,
) -> (&'static str, u32, u32, u32) {
    if is_self {
        return ("自爆", 0xFEECEB, 0xF3B5B0, 0xB42318);
    }
    match weapon {
        KillWeapon::Bullet => ("普通弹", 0xEEF2F7, 0xCBD5E1, 0x334155),
        KillWeapon::Laser => ("激光", 0xE6F7EB, 0x9AD9AE, 0x137333),
        KillWeapon::Frag => ("破片弹", 0xFFF3E6, 0xF5C28D, 0xB54708),
        KillWeapon::Gatling => ("加特林", 0xFFF7E0, 0xEED07D, 0x9A6700),
        KillWeapon::Homing => ("追踪导弹", 0xF3ECFF, 0xCBB5F7, 0x6938EF),
        KillWeapon::RcMissile => ("遥控导弹", 0xE6F4FE, 0x9CD0F5, 0x0B6BCB),
        KillWeapon::DeathRay => ("死光", 0xFCE8F3, 0xF3A8D1, 0xC11574),
        KillWeapon::Mine => ("地雷", 0xF5F0E6, 0xD6C5A5, 0x6E562E),
        KillWeapon::ElToro => ("蛮牛", 0xFEECE8, 0xF5B3A3, 0xB93815),
    }
}

fn label_rects_overlap(x0: f32, y0: f32, w: f32, h: f32, other: LabelRect) -> bool {
    x0 + LABEL_EPS < other.x1() + LABEL_GAP_X
        && x0 + w + LABEL_GAP_X > other.x0 + LABEL_EPS
        && y0 + LABEL_EPS < other.y1() + LABEL_GAP_Y
        && y0 + h + LABEL_GAP_Y > other.y0 + LABEL_EPS
}

fn point_dist_sq_to_rect(px: f32, py: f32, rect: LabelRect) -> f32 {
    let cx = px.clamp(rect.x0, rect.x1());
    let cy = py.clamp(rect.y0, rect.y1());
    let dx = px - cx;
    let dy = py - cy;
    dx * dx + dy * dy
}

const fn weapon_cn_short(weapon: WeaponKind) -> &'static str {
    match weapon {
        WeaponKind::Bullet => "",
        WeaponKind::Laser => "激光",
        WeaponKind::Frag => "破片",
        WeaponKind::Gatling => "加特林",
        WeaponKind::Homing => "追踪",
        WeaponKind::RcMissile => "遥控",
        WeaponKind::DeathRay => "死光",
        WeaponKind::Mine => "地雷",
    }
}

fn equipment_short_badge(snapshot: &RenderSnapshot, owner_id: TankId) -> Option<String> {
    snapshot.equipment().iter().find_map(|eq| match *eq {
        EquipmentSnapshot::Shield {
            owner,
            impacts_left,
            ..
        } if owner == owner_id => Some(format!("盾×{}", impacts_left.max(1))),
        EquipmentSnapshot::ElToro {
            owner,
            impacts_left,
            ..
        } if owner == owner_id => Some(format!("牛×{}", impacts_left.max(1))),
        _ => None,
    })
}

fn overhead_pips_width(weapon: WeaponKind, max_bullets: usize, radius: f32, step: f32) -> f32 {
    match weapon {
        WeaponKind::Bullet => {
            let n = max_bullets.clamp(1, 10);
            (n.saturating_sub(1) as f32) * step + radius * 2.0
        }
        WeaponKind::Mine => 2.0 * step + radius * 2.0,
        _ => radius * 2.0 + 2.4,
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_mini_ammo_pips(
    painter: &mut dyn Painter,
    left_x: f32,
    center_y: f32,
    weapon: WeaponKind,
    live_bullets: usize,
    mines_left: u32,
    max_bullets: usize,
    tick: u64,
    accent: u32,
    radius: f32,
    step: f32,
    opacity: u8,
) {
    let scale_a = |base: u8| -> u8 {
        ((u16::from(base) * u16::from(opacity) + 127) / 255) as u8
    };
    let ring_stroke = StrokeStyle::solid(1.0);
    let subtle_border = StrokeStyle::solid(0.55);

    match weapon {
        WeaponKind::Bullet => {
            let cap = max_bullets.clamp(1, 10);
            let live = live_bullets.min(cap);
            let ready = cap - live;
            let empty = live >= cap;
            for i in 0..cap {
                let cx = left_x + radius + i as f32 * step;
                if i < ready {
                    painter.fill_circle(cx, center_y, radius, Rgba::rgba(accent, scale_a(255)));
                    painter.stroke_circle(
                        cx,
                        center_y,
                        radius,
                        Rgba::rgba(0x1E232B, scale_a(60)),
                        subtle_border,
                    );
                } else {
                    let ring_rgb = if empty { 0xE04F16 } else { accent };
                    let fill_a = if empty { 52 } else { 32 };
                    painter.fill_circle(cx, center_y, radius, Rgba::rgba(ring_rgb, scale_a(fill_a)));
                    painter.stroke_circle(
                        cx,
                        center_y,
                        (radius - 0.12).max(0.5),
                        Rgba::rgba(ring_rgb, scale_a(240)),
                        ring_stroke,
                    );
                }
            }
        }
        WeaponKind::Mine => {
            const MAX_MINES: usize = 3;
            let left = (mines_left as usize).min(MAX_MINES);
            for i in 0..MAX_MINES {
                let cx = left_x + radius + i as f32 * step;
                if i < left {
                    painter.fill_circle(cx, center_y, radius, Rgba::rgba(accent, scale_a(255)));
                    painter.stroke_circle(
                        cx,
                        center_y,
                        radius,
                        Rgba::rgba(0x1E232B, scale_a(60)),
                        subtle_border,
                    );
                } else {
                    painter.fill_circle(cx, center_y, radius, Rgba::rgba(accent, scale_a(30)));
                    painter.stroke_circle(
                        cx,
                        center_y,
                        (radius - 0.12).max(0.5),
                        Rgba::rgba(accent, scale_a(235)),
                        ring_stroke,
                    );
                }
            }
        }
        _ => {
            let cx = left_x + radius + 1.2;
            if live_bullets == 0 {
                // 3-layer glowing ready dot
                painter.fill_circle(
                    cx,
                    center_y,
                    radius + 1.25,
                    Rgba::rgba(accent, scale_a(78)),
                );
                painter.fill_circle(
                    cx,
                    center_y,
                    radius + 0.12,
                    Rgba::rgba(accent, scale_a(255)),
                );
                painter.fill_circle(
                    cx - 0.45,
                    center_y - 0.45,
                    0.62,
                    Rgba::rgba(0xFFFFFF, scale_a(190)),
                );
            } else {
                // Pulsing active-flight ring
                let phase = ((tick % 20) as f32 / 20.0 * std::f32::consts::TAU).sin() * 0.5 + 0.5;
                let pulse_r = radius + 0.25 + 0.55 * phase;
                let pulse_a = (165.0 + 85.0 * phase).round() as u8;
                painter.fill_circle(cx, center_y, radius, Rgba::rgba(accent, scale_a(40)));
                painter.stroke_circle(
                    cx,
                    center_y,
                    pulse_r.max(0.6),
                    Rgba::rgba(accent, scale_a(pulse_a)),
                    ring_stroke,
                );
            }
        }
    }
}

/// Breaks a thought into at most two lines of `max_w`; the second ends in "…" if cut.
/// Chinese breaks anywhere, Latin text prefers a space.
fn wrap_thought(painter: &mut dyn Painter, text: &str, max_w: f32, size: f32) -> Vec<String> {
    let mut buf = [0u8; 4];
    let mut lines: Vec<String> = Vec::with_capacity(2);
    let mut line = String::new();
    let mut width = 0.0;
    for ch in text.chars() {
        let cw = painter.measure_text(ch.encode_utf8(&mut buf), size, false);
        if width + cw > max_w && !line.is_empty() {
            if lines.len() == 1 {
                // Second line full: cut it with an ellipsis.
                let ell = painter.measure_text("…", size, false);
                while width + ell > max_w {
                    match line.pop() {
                        Some(c) => width -= painter.measure_text(c.encode_utf8(&mut buf), size, false),
                        None => break,
                    }
                }
                line.push('…');
                lines.push(line);
                return lines;
            }
            let carry = carry_to_next_line(&mut line, ch);
            lines.push(line.trim_end().to_owned());
            width = carry.chars().map(|c| painter.measure_text(c.encode_utf8(&mut buf), size, false)).sum();
            line = carry;
            if ch == ' ' {
                continue;
            }
        }
        line.push(ch);
        width += cw;
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

#[allow(clippy::too_many_arguments)]
fn draw_haloed_text(
    painter: &mut dyn Painter,
    text: &str,
    x: f32,
    cy: f32,
    size_px: f32,
    weight_bold: bool,
    fg: Rgba,
    halo: Rgba,
    offset: f32,
) {
    if text.is_empty() || fg.a == 0 {
        return;
    }
    if halo.a > 0 && offset > 0.0 {
        let halo_style = TextStyle {
            size_px,
            weight_bold,
            color: halo,
            align: TextAlign::Left,
            baseline: TextBaseline::Middle,
        };
        for (dx, dy) in [(-offset, 0.0), (offset, 0.0), (0.0, -offset), (0.0, offset)] {
            painter.draw_text(text, x + dx, cy + dy, halo_style);
        }
    }
    painter.draw_text(
        text,
        x,
        cy,
        TextStyle {
            size_px,
            weight_bold,
            color: fg,
            align: TextAlign::Left,
            baseline: TextBaseline::Middle,
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_weapon_capsule(
    painter: &mut dyn Painter,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    font_size: f32,
    bg_rgb: u32,
    border_rgb: u32,
    fg_rgb: u32,
    alpha_factor: f32,
) {
    let bg_a = (242.0 * alpha_factor).round().clamp(0.0, 248.0) as u8;
    let border_a = (228.0 * alpha_factor).round().clamp(0.0, 240.0) as u8;
    let fg_a = (252.0 * alpha_factor).round().clamp(0.0, 255.0) as u8;
    let r = (h * 0.35).max(2.5);

    painter.fill_rounded_rect(x, y, w, h, r, Rgba::rgba(bg_rgb, bg_a));
    painter.stroke_rounded_rect(
        x,
        y,
        w,
        h,
        r,
        Rgba::rgba(border_rgb, border_a),
        StrokeStyle::solid(0.9),
    );
    painter.draw_text(
        label,
        x + w * 0.5,
        y + h * 0.5,
        TextStyle {
            size_px: font_size,
            weight_bold: true,
            color: Rgba::rgba(fg_rgb, fg_a),
            align: TextAlign::Center,
            baseline: TextBaseline::Middle,
        },
    );
}

pub(crate) fn resolve_tank_name(
    id: usize,
    tank_count: usize,
    player_names: &[String],
    is_laika_1v1: bool,
) -> String {
    if let Some(custom) = player_names.get(id).map(|s| s.trim()).filter(|s| !s.is_empty()) {
        return custom.to_string();
    }
    if id == 1 && is_laika_1v1 && tank_count == 2 {
        return "Laika AI".to_string();
    }
    format!("玩家 {}", id + 1)
}

pub(crate) fn darken_for_light_bg(rgb: u32) -> u32 {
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::painter::{BitmapRgba, GradientStop, LayerKey, PathCmd, SpriteId};
    use crate::render::arena_origin;
    use tank_core::{Battle, BattleSettings, Cell, Maze, TankInput, TankPose};

    /// Records rounded boxes and text (with where each text was drawn, CSS pixels as
    /// passed in); text is 0.65 × size wide per character.
    #[derive(Default)]
    pub(crate) struct RecordingPainter {
        pub(crate) rounded_rects: Vec<(f32, f32, f32, f32, Rgba)>,
        pub(crate) texts: Vec<String>,
        pub(crate) text_at: Vec<(String, f32, f32, Rgba)>,
    }

    impl Painter for RecordingPainter {
        fn size_px(&self) -> (u32, u32) {
            (1280, 720)
        }
        fn clear(&mut self, _color: Rgba) {}
        fn save(&mut self) {}
        fn restore(&mut self) {}
        fn set_transform(&mut self, _xf: Affine2d) {}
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
            x: f32,
            y: f32,
            w: f32,
            h: f32,
            _radius: f32,
            color: Rgba,
        ) {
            self.rounded_rects.push((x, y, w, h, color));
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
        fn fill_circle(&mut self, _cx: f32, _cy: f32, _r: f32, _color: Rgba) {}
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
        fn register_sprite(&mut self, _id: SpriteId, _bitmap: &BitmapRgba) {}
        fn has_sprite(&self, _id: SpriteId) -> bool {
            true
        }
        fn draw_sprite(
            &mut self,
            _id: SpriteId,
            _dst_x: f32,
            _dst_y: f32,
            _dst_w: f32,
            _dst_h: f32,
            _alpha: f32,
        ) {
        }
        fn draw_cached_layer(
            &mut self,
            _key: LayerKey,
            _dst_x: f32,
            _dst_y: f32,
            build: &mut dyn FnMut(&mut dyn Painter),
        ) {
            build(self);
        }
        fn measure_text(&mut self, text: &str, size_px: f32, _weight_bold: bool) -> f32 {
            text.chars().count() as f32 * size_px * 0.65
        }
        fn draw_text(&mut self, text: &str, x: f32, y: f32, style: TextStyle) {
            self.texts.push(text.to_string());
            self.text_at.push((text.to_string(), x, y, style.color));
        }
    }

    fn open_corridor_maze(w: u32, h: u32) -> Maze {
        let mut passages = Vec::new();
        for y in 0..h {
            for x in 0..w {
                if x + 1 < w {
                    passages.push((Cell::new(x, y), Cell::new(x + 1, y)));
                }
                if y + 1 < h {
                    passages.push((Cell::new(x, y), Cell::new(x, y + 1)));
                }
            }
        }
        Maze::from_passages(w, h, &passages).expect("valid open maze")
    }

    #[test]
    fn label_mode_cycles_three_states() {
        let m0 = LabelMode::default();
        assert_eq!(m0, LabelMode::FloatingTranslucent);
        assert_eq!(m0.label(), "透标(武器+AI想法)");
        assert_eq!(m0.short_label(), "名牌:透标");

        let m1 = m0.cycle();
        assert_eq!(m1, LabelMode::CompactNameOnly);
        assert_eq!(m1.label(), "精简(仅名字)");
        assert_eq!(m1.short_label(), "名牌:精简");

        let m2 = m1.cycle();
        assert_eq!(m2, LabelMode::Hidden);
        assert_eq!(m2.label(), "隐藏");
        assert_eq!(m2.short_label(), "名牌:隐藏");
        assert_eq!(m2.cycle(), LabelMode::FloatingTranslucent);
    }

    #[test]
    fn kill_feed_over_the_maze_shows_fewer_cards_and_fades_where_a_tank_is() {
        let battle = Battle::new_random_round(4, BattleSettings::default(), None, 42).unwrap();
        let snap = battle.snapshot();
        let names: Vec<String> = ["甲", "乙", "丙", "丁"].iter().map(|s| s.to_string()).collect();
        let mut hud = SpectatorHud::new();
        let kill = |owner, victim| SimEvent::Kill { owner, victim, weapon: KillWeapon::Bullet };
        hud.observe_tick(None, &snap, &[kill(0, 1), kill(2, 3), kill(0, 2)], &names, false);
        hud.advance_time_ms(400.0);
        let vp = Viewport::compute(844.0, 390.0, 1.0, 3.0);
        let cards = |p: &RecordingPainter| -> Vec<(f32, f32, f32, f32, u8)> {
            p.rounded_rects.iter()
                .filter(|r| (r.4.r, r.4.g, r.4.b) == (0xF9, 0xFA, 0xFC))
                .map(|r| (r.0, r.1, r.2, r.3, r.4.a)).collect()
        };

        let maze = CssRect::new(130.0, 6.0, 584.0, 378.0);
        let mut painter = RecordingPainter::default();
        hud.draw_kill_feed_over(&mut painter, vp, maze, &[], 2);
        let clear = cards(&painter);
        assert_eq!(clear.len(), 2, "a phone keeps the two newest cards");
        assert_eq!(clear[0].4, clear[1].4);

        let (x, y, w, h, _) = clear[0]; // a tank just above the top card
        let mut painter = RecordingPainter::default();
        hud.draw_kill_feed_over(&mut painter, vp, maze, &[(x + w / 2.0, y - h / 2.0)], 2);
        let shaded = cards(&painter);
        assert!(shaded[0].4 < clear[0].4 / 2, "the card over a tank turns faint");
        assert_eq!(shaded[1].4, clear[1].4, "the other card stays as it was");
    }

    #[test]
    fn kill_feed_caps_at_four_entries_fades_out_and_stays_left_of_right_rail() {
        let battle = Battle::new_random_round(4, BattleSettings::default(), None, 42).unwrap();
        let snap = battle.snapshot();
        let names = vec![
            "阿狸".to_string(),
            "莱卡".to_string(),
            "雷霆".to_string(),
            "铁壁".to_string(),
        ];
        let mut hud = SpectatorHud::new();

        let events = [
            SimEvent::Kill {
                owner: 0,
                victim: 1,
                weapon: KillWeapon::Laser,
            },
            SimEvent::Kill {
                owner: 2,
                victim: 3,
                weapon: KillWeapon::DeathRay,
            },
            SimEvent::Kill {
                owner: 1,
                victim: 1,
                weapon: KillWeapon::Bullet,
            },
            SimEvent::Kill {
                owner: 3,
                victim: 0,
                weapon: KillWeapon::Homing,
            },
            SimEvent::Kill {
                owner: 0,
                victim: 2,
                weapon: KillWeapon::ElToro,
            },
        ];
        hud.observe_tick(None, &snap, &events, &names, false);
        assert_eq!(hud.kill_feed().len(), MAX_KILL_FEED_ENTRIES);
        // Oldest (`Laser`) was evicted; remaining 4 include self-kill `"自爆"` and newest `"蛮牛"`.
        assert_eq!(hud.kill_feed()[0].weapon_label, "死光");
        assert!(hud.kill_feed()[1].is_self);
        assert_eq!(hud.kill_feed()[1].weapon_label, "自爆");
        assert_eq!(hud.kill_feed()[3].weapon_label, "蛮牛");

        // Past the slide-in, the cards sit centred at the top of the maze, inside it, so
        // the corners stay free for the team chat.
        hud.advance_time_ms(200.0);
        let vp = Viewport::compute(1280.0, 720.0, 1.0, 2.0);
        let maze = CssRect::new(110.0, 6.0, 1060.0, 708.0);
        let mut painter = RecordingPainter::default();
        hud.draw_kill_feed_over(&mut painter, vp, maze, &[], MAX_KILL_FEED_ENTRIES);
        let cards: Vec<_> = painter.rounded_rects.iter().filter(|r| (r.4.r, r.4.g, r.4.b) == (0xF9, 0xFA, 0xFC)).collect();
        assert_eq!(cards.len(), MAX_KILL_FEED_ENTRIES);
        for &&(x, y, w, _h, _) in &cards {
            assert!((x + w * 0.5 - (maze.x + maze.w * 0.5)).abs() < 0.5, "centred: {x} + {w}");
            assert!(y >= maze.y && x >= maze.x && x + w <= maze.right());
            assert!(x > maze.x + maze.w * 0.3 && x + w < maze.right() - maze.w * 0.3, "clear of the corners");
        }

        // Advance past the 5000ms lifetime -> all entries expire cleanly.
        hud.advance_time_ms(KILL_FEED_DURATION_MS - 100.0);
        assert!(hud.kill_feed().is_empty());
    }

    #[test]
    fn top_edge_flips_below_hull_and_overlapping_labels_push_apart() {
        let cell_stage = 50.0_f32;
        let pill_h = 18.0_f32;
        // Tank near top wall (`y = 20.0`) cannot fit label above without clipping `LABEL_MARGIN`, so it flips below!
        let flipped_y = overhead_label_anchor_y(20.0, cell_stage, pill_h, ARENA_HEIGHT);
        assert!(
            flipped_y > 20.0,
            "expected top-wall tank label to flip below hull, got y={flipped_y}"
        );
        // Tank in mid-arena (`y = 200.0`) anchors above the hull.
        let normal_y = overhead_label_anchor_y(200.0, cell_stage, pill_h, ARENA_HEIGHT);
        assert!(normal_y < 200.0 - pill_h);

        // Two co-located tanks produce non-overlapping label rects after deterministic push-apart.
        let mut rects = [
            LabelRect {
                id: 0,
                x0: 300.0,
                y0: 150.0,
                w: 84.0,
                h: 18.0,
            },
            LabelRect {
                id: 1,
                x0: 302.0,
                y0: 151.0,
                w: 84.0,
                h: 18.0,
            },
        ];
        resolve_overhead_label_overlaps(
            &mut rects,
            LABEL_MARGIN,
            STAGE_WIDTH - LABEL_MARGIN,
            LABEL_MARGIN,
            ARENA_HEIGHT - LABEL_MARGIN,
        );
        assert!(
            !label_rects_overlap(rects[0].x0, rects[0].y0, rects[0].w, rects[0].h, rects[1]),
            "expected overlapping labels to separate cleanly: {:?}",
            rects
        );
    }

    #[test]
    fn compute_label_fade_drops_opacity_when_bullet_or_enemy_approaches() {
        let maze = open_corridor_maze(8, 5);
        let s = maze.scale();
        let spawns = [
            TankPose::new(Point::new(1.5 * s, 2.5 * s), 90.0),
            TankPose::new(Point::new(6.5 * s, 2.5 * s), 270.0),
        ];
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();

        // Far apart and zero bullets -> full opacity factor `1.0`.
        let snap_clear = battle.snapshot();
        let origin = arena_origin(&snap_clear);
        let axf = crate::render::arena_view(&snap_clear, origin);
        let cell_stage = s as f32 * axf.a;
        let p0 = snap_clear.tanks()[0].pose.position;
        let (sx0, sy0) = axf.apply((p0.x + origin.x) as f32, (p0.y + origin.y) as f32);
        let rect0 = LabelRect {
            id: 0,
            x0: sx0 - 40.0,
            y0: overhead_label_anchor_y(sy0, cell_stage, 18.0, ARENA_HEIGHT),
            w: 80.0,
            h: 18.0,
        };
        let clear_fade = compute_label_fade(
            RenderFrame::still(&snap_clear),
            origin,
            0,
            p0,
            rect0,
            cell_stage,
            axf,
        );
        assert!(
            (clear_fade - 1.0).abs() < 1e-5,
            "expected full opacity 1.0 when clear, got {clear_fade}"
        );

        // Tank 0 fires a bullet right near its nameplate -> auto-fades down to `<= 0.20`!
        let fire = TankInput {
            fire: true,
            ..TankInput::default()
        };
        battle.step(&[fire, TankInput::default()]).unwrap();
        let snap_bullet = battle.snapshot();
        let bullet_fade = compute_label_fade(
            RenderFrame::still(&snap_bullet),
            origin,
            0,
            snap_bullet.tanks()[0].pose.position,
            rect0,
            cell_stage,
            axf,
        );
        assert!(
            bullet_fade <= 0.20,
            "expected nearby bullet to drop label fade <= 0.20, got {bullet_fade}"
        );

        // Close enemy (`< 2.4 * scale`) also drops fade to `<= 0.20`.
        let close_maze = open_corridor_maze(8, 5);
        let close_spawns = [
            TankPose::new(Point::new(2.0 * s, 2.5 * s), 90.0),
            TankPose::new(Point::new(3.5 * s, 2.5 * s), 270.0),
        ];
        let close_battle =
            Battle::new(close_maze, BattleSettings::default(), &close_spawns).unwrap();
        let snap_close = close_battle.snapshot();
        let close_fade = compute_label_fade(
            RenderFrame::still(&snap_close),
            origin,
            0,
            snap_close.tanks()[0].pose.position,
            rect0,
            cell_stage,
            axf,
        );
        assert!(
            close_fade <= 0.20,
            "expected close enemy (< 2.4*scale) to drop label fade <= 0.20, got {close_fade}"
        );
    }

    #[test]
    fn overhead_labels_respect_explicit_teams_and_three_modes() {
        let mut ffa6 =
            Battle::new_random_round(6, BattleSettings::default(), None, 2026).unwrap();
        assert!(ffa6.debug_set_weapon(0, WeaponKind::Laser));
        assert!(ffa6.set_equipment(0, Some(tank_core::EquipmentKind::Shield)));
        let snap_ffa6 = ffa6.snapshot();
        let origin = arena_origin(&snap_ffa6);
        let vp = Viewport::compute(692.0, 480.0, 1.0, 2.0);
        let names = vec![
            "一号".to_string(),
            "二号".to_string(),
            "三号".to_string(),
            "四号".to_string(),
            "五号".to_string(),
            "六号".to_string(),
        ];

        let mut hud = SpectatorHud::new();
        hud.set_thought(1, Some("贴墙反弹封路".to_string()));
        assert_eq!(hud.thought(1), Some("贴墙反弹封路"));

        // 1. 6P FFA shows `★`, weapon/shield, and thought, with no team prefix.
        let mut p1 = RecordingPainter::default();
        hud.draw_overhead_labels(
            &mut p1,
            vp,
            (0.0, 0.0),
            RenderFrame::still(&snap_ffa6),
            origin,
            &names,
            0b0001,
            5,
            false,
        );
        assert!(p1.texts.iter().any(|t| t.contains("★一号 [激光·盾×2]")));
        assert!(p1.texts.iter().any(|t| t == "贴墙反弹封路"));
        assert!(!p1.texts.iter().any(|t| t.contains("[红]") || t.contains("[蓝]")));

        // 2. Explicit custom teams `[0,0,0,1,1,1]` + `CompactNameOnly`: the plate's dot and the
        //    tank already carry the team colour, so the name stays bare (no `[红]`/`[蓝]`).
        ffa6.set_custom_teams(&[0, 0, 0, 1, 1, 1]).unwrap();
        let snap_team6 = ffa6.snapshot();
        hud.cycle_label_mode();
        assert_eq!(hud.label_mode, LabelMode::CompactNameOnly);
        let mut p2 = RecordingPainter::default();
        hud.draw_overhead_labels(
            &mut p2,
            vp,
            (0.0, 0.0),
            RenderFrame::still(&snap_team6),
            origin,
            &names,
            0b0001,
            5,
            false,
        );
        assert!(p2.texts.iter().any(|t| t == "★一号"));
        assert!(p2.texts.iter().any(|t| t == "四号"));
        assert!(!p2.texts.iter().any(|t| t.contains("[红]") || t.contains("[蓝]")));
        assert!(!p2.texts.iter().any(|t| t == "贴墙反弹封路"));

        // 3. `Hidden` emits zero draw calls.
        hud.cycle_label_mode();
        assert_eq!(hud.label_mode, LabelMode::Hidden);
        let mut p3 = RecordingPainter::default();
        hud.draw_overhead_labels(
            &mut p3,
            vp,
            (0.0, 0.0),
            RenderFrame::still(&snap_team6),
            origin,
            &names,
            0b0001,
            5,
            false,
        );
        assert!(p3.texts.is_empty());
        assert!(p3.rounded_rects.is_empty());
    }

    #[test]
    fn a_new_thought_stays_opaque_for_three_seconds_then_goes_see_through() {
        let mut hud = SpectatorHud::default();
        hud.set_thought(2, Some("去右下角拿道具".into()));
        assert!(hud.thought_is_new(2));
        hud.advance_time_ms(THOUGHT_NEW_MS - 40.0);
        assert!(hud.thought_is_new(2));
        // The same text again does not restart the clock.
        hud.set_thought(2, Some("去右下角拿道具".into()));
        hud.advance_time_ms(80.0);
        assert!(!hud.thought_is_new(2));
        // A different text does.
        hud.set_thought(2, Some("躲开子弹".into()));
        assert!(hud.thought_is_new(2));
        hud.set_thought(2, None);
        assert!(!hud.thought_is_new(2));
        assert!(!hud.thought_is_new(9));
    }

    #[test]
    fn a_long_thought_wraps_to_two_lines_and_ends_in_an_ellipsis() {
        let mut p = RecordingPainter::default();
        // RecordingPainter: each char is 0.65 × size wide, so 10 px → 6.5 px a char.
        assert_eq!(wrap_thought(&mut p, "躲开子弹", 100.0, 10.0), vec!["躲开子弹"]);
        let two = wrap_thought(&mut p, "一二三四五六七八九十甲乙丙丁戊己", 66.0, 10.0);
        assert_eq!(two, vec!["一二三四五六七八九十", "甲乙丙丁戊己"]);
        let cut = wrap_thought(&mut p, &"想".repeat(40), 66.0, 10.0);
        assert_eq!(cut.len(), 2);
        assert!(cut[1].ends_with('…'));
        assert!(p.measure_text(&cut[1], 10.0, false) <= 66.0);
        // Latin text breaks at a space, not inside a word.
        let words = wrap_thought(&mut p, "go to the left side", 66.0, 10.0);
        assert_eq!(words[0], "go to the");
        assert_eq!(words[1], "left side");
        // Chinese after a name breaks where the line is full, not at the earlier space.
        let mixed = wrap_thought(&mut p, "Laika1 在下面小心反弹", 66.0, 10.0);
        assert_eq!(mixed, vec!["Laika1 在下面", "小心反弹"]);
        // A comma never starts a line: the character before it moves down with it.
        let comma = wrap_thought(&mut p, "Laika1 在下面，小心反弹", 66.0, 10.0);
        assert_eq!(comma, vec!["Laika1 在下", "面，小心反弹"]);
    }
}
