//! One fixed card per player in the left and right columns (see [`super::layout`]).
//! A card keeps its place for the whole match, also after its player is out, so the
//! audience can always match a card to a tank by colour, name and portrait.
//!
//! Each card is cached in its own layer and only redrawn when what it shows changes.

use tank_core::{RenderSnapshot, RoundPhase};

use crate::assets::{LaikaPose, Skin, Team, PIXELS_PER_UNIT};
use crate::painter::{
    Affine2d, LayerKey, Painter, Rgba, StrokeStyle, TextAlign, TextBaseline, TextStyle, Viewport,
};

use super::hud::{
    draw_ammo_row, draw_score_tank, draw_text_left_fit, equipment_label, equipment_tag,
    format_phase, laika_action, team_name,
};
use super::layout::{CssRect, SeatCard, SideLayout};
use super::{fnv_mix, fnv_mix_bytes, laika_expression, RenderOptions, FNV_OFFSET, MUTED, TRACK};

/// Layer slots `base + 32 ..= base + 39` hold the eight cards.
const CARD_LAYER_SLOT: u8 = 32;

const CARD_BG: u32 = 0xF5F6F8;
const CARD_BG_OUT: u32 = 0xECEDF0;
const CARD_EDGE: u32 = 0xDDE1E7;
const OUT_RED: u32 = 0xB83227;

#[allow(clippy::too_many_arguments)]
pub fn draw_side_panels(
    painter: &mut dyn Painter,
    viewport: Viewport,
    layout: &SideLayout,
    offset_px: (f32, f32),
    layer_slot_base: u8,
    snapshot: &RenderSnapshot,
    options: &RenderOptions<'_>,
    skin: Option<&Skin>,
) {
    let dpr = viewport.dpr;
    for (index, card) in layout.cards.iter().enumerate() {
        let Some(tank) = snapshot.tanks().get(card.slot) else {
            continue;
        };
        let x0 = (card.rect.x * dpr).floor();
        let y0 = (card.rect.y * dpr).floor();
        let w_px = ((card.rect.right() * dpr).ceil() - x0).max(1.0) as u32;
        let h_px = ((card.rect.bottom() * dpr).ceil() - y0).max(1.0) as u32;
        let content_hash = card_hash(snapshot, options, skin, card, layout.compact, dpr, tank.id);
        let key = LayerKey {
            slot: layer_slot_base.wrapping_add(CARD_LAYER_SLOT + index as u8),
            content_hash,
            width: w_px,
            height: h_px,
        };
        let local = CssRect::new(0.0, 0.0, w_px as f32 / dpr, h_px as f32 / dpr);
        painter.draw_cached_layer(key, offset_px.0 + x0, offset_px.1 + y0, &mut |layer| {
            layer.clear(Rgba::TRANSPARENT);
            layer.set_transform(Affine2d::scale(dpr, dpr));
            draw_card(layer, local, card, layout.compact, snapshot, options, skin, Affine2d::scale(dpr, dpr));
            layer.set_transform(Affine2d::IDENTITY);
        });
    }
    painter.set_transform(Affine2d::scale(dpr, dpr).post_translate(offset_px.0, offset_px.1));
    draw_round_header(painter, layout, snapshot, options);
    painter.set_transform(Affine2d::IDENTITY);
}

/// Round number and state, plus team totals, in the left column header. The right
/// header is left free for the menu button.
fn draw_round_header(
    painter: &mut dyn Painter,
    layout: &SideLayout,
    snapshot: &RenderSnapshot,
    options: &RenderOptions<'_>,
) {
    let r = layout.left_header;
    let line1 = format!("第 {} 局 · {}", snapshot.round_number(), format_phase(snapshot, options));
    let tanks = snapshot.tanks();
    let line2 = if snapshot.team_of(0).is_some() {
        let mut ids: Vec<u8> = tanks.iter().filter_map(|t| snapshot.team_of(t.id)).collect();
        ids.sort_unstable();
        ids.dedup();
        ids.iter()
            .map(|&tid| {
                let score = tanks
                    .iter()
                    .filter(|t| snapshot.team_of(t.id) == Some(tid))
                    .map(|t| t.score)
                    .max()
                    .unwrap_or(0);
                format!("{} {score}", team_name(tid))
            })
            .collect::<Vec<_>>()
            .join(" · ")
    } else {
        let alive = tanks.iter().filter(|t| t.alive).count();
        if tanks.len() == 2 { format!("1 对 1 · 剩 {alive} 人") } else { format!("{}人混战 · 剩 {alive} 人", tanks.len()) }
    };
    if layout.compact {
        draw_text_left_fit(painter, r.x + 4.0, r.w - 8.0, r.y + 12.0, 11.0, true, &line1, Rgba::rgb(TRACK));
        draw_text_left_fit(painter, r.x + 4.0, r.w - 8.0, r.y + 25.0, 9.5, false, &line2, Rgba::rgb(MUTED));
    } else {
        let big = (r.h * 0.38).clamp(16.0, 24.0);
        let small = (r.h * 0.28).clamp(12.0, 17.0);
        draw_text_left_fit(painter, r.x + 2.0, r.w - 4.0, r.y + big + 2.0, big, true, &line1, Rgba::rgb(TRACK));
        draw_text_left_fit(painter, r.x + 2.0, r.w - 4.0, r.y + big + small + 9.0, small, false, &line2, Rgba::rgb(MUTED));
    }
}

fn is_laika_seat(snapshot: &RenderSnapshot, options: &RenderOptions<'_>, slot: usize) -> bool {
    slot == 1
        && snapshot.tanks().len() == 2
        && (options.laika_1v1_appearance || options.laika_status.is_some())
}

#[allow(clippy::too_many_arguments)]
fn card_hash(
    snapshot: &RenderSnapshot,
    options: &RenderOptions<'_>,
    skin: Option<&Skin>,
    card: &SeatCard,
    compact: bool,
    dpr: f32,
    id: usize,
) -> u64 {
    let mut h = FNV_OFFSET;
    let tank = &snapshot.tanks()[card.slot];
    for v in [card.rect.w, card.rect.h, dpr] {
        fnv_mix(&mut h, u64::from(v.to_bits()));
    }
    fnv_mix(&mut h, u64::from(compact));
    fnv_mix(&mut h, u64::from(card.right_side));
    fnv_mix(&mut h, id as u64);
    fnv_mix(&mut h, u64::from(tank.alive));
    fnv_mix(&mut h, tank.score);
    fnv_mix(&mut h, tank.weapon as u64);
    fnv_mix(&mut h, tank.live_bullets as u64);
    fnv_mix(&mut h, u64::from(tank.mines_left));
    fnv_mix(&mut h, equipment_tag(snapshot, id));
    fnv_mix(&mut h, snapshot.team_of(id).map_or(255, u64::from));
    fnv_mix(&mut h, u64::from(snapshot.is_team_2v2()));
    fnv_mix(&mut h, options.max_bullets as u64);
    fnv_mix(&mut h, u64::from(options.use_skin && skin.is_some()));
    let laika = is_laika_seat(snapshot, options, card.slot);
    fnv_mix(&mut h, u64::from(laika));
    if laika {
        fnv_mix(&mut h, laika_expression(snapshot) as u64);
        fnv_mix(&mut h, options.laika_status.map_or(0, |s| 1 + s as u64));
    }
    fnv_mix(&mut h, u64::from(matches!(snapshot.phase(), RoundPhase::Frozen { .. })));
    let name = options.resolve_name_cow(id, snapshot.tanks().len());
    fnv_mix_bytes(&mut h, name.as_bytes());
    h
}

fn text(size: f32, bold: bool, color: u32, align: TextAlign) -> TextStyle {
    TextStyle {
        size_px: size,
        weight_bold: bold,
        color: Rgba::rgb(color),
        align,
        baseline: TextBaseline::Alphabetic,
    }
}

/// Draws one card in card-local CSS pixels (`r` starts at 0,0); `base` maps CSS to layer pixels.
#[allow(clippy::too_many_arguments)]
fn draw_card(
    painter: &mut dyn Painter,
    r: CssRect,
    card: &SeatCard,
    compact: bool,
    snapshot: &RenderSnapshot,
    options: &RenderOptions<'_>,
    skin: Option<&Skin>,
    base: Affine2d,
) {
    let tanks = snapshot.tanks();
    let tank = &tanks[card.slot];
    let laika = is_laika_seat(snapshot, options, card.slot);
    let team = Team::player_for_snapshot(tank.id, snapshot, laika);
    let accent = team.rgb_pair().1;
    let alive = tank.alive;
    let radius = if compact { 5.0 } else { 8.0 };

    painter.fill_rounded_rect(r.x, r.y, r.w, r.h, radius, Rgba::rgb(if alive { CARD_BG } else { CARD_BG_OUT }));
    painter.stroke_rounded_rect(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, radius, Rgba::rgb(CARD_EDGE), StrokeStyle::solid(1.0));
    // Colour strip on the outer edge, so each column reads as a list of players.
    let strip = if compact { 4.0 } else { 6.0 };
    let strip_x = if card.right_side { r.right() - strip } else { r.x };
    painter.fill_rect(strip_x, r.y + radius * 0.5, strip, r.h - radius, Rgba::rgb(accent).with_alpha(if alive { 255 } else { 110 }));

    let pad = if compact { 5.0 } else { 9.0 };
    let inner_x = if card.right_side { r.x + pad } else { r.x + strip + pad };
    let inner_w = r.w - strip - 2.0 * pad;
    let name = options.resolve_name_cow(tank.id, tanks.len());
    let name_color = if alive { TRACK } else { MUTED };
    let score = tank.score.to_string();
    let max_bullets = options.max_bullets.clamp(1, 10);
    let equipment = equipment_label(snapshot, tank.id);

    if compact {
        // Name on top, portrait and score in the middle, ammo at the bottom.
        let name_size = 11.0;
        draw_text_left_fit(painter, inner_x, inner_w, r.y + pad + name_size, name_size, true, &name, Rgba::rgb(name_color));
        let ammo_h = 14.0;
        let top = r.y + pad + name_size + 4.0;
        let p = (r.bottom() - pad - ammo_h - top).min(inner_w * 0.55).max(12.0);
        draw_portrait(painter, CssRect::new(inner_x, top, p, p), tank.id, accent, alive, laika, snapshot, skin, base, card.right_side);
        let score_size = (p * 0.62).clamp(14.0, 26.0);
        painter.draw_text(&score, inner_x + inner_w, top + p * 0.5 + score_size * 0.36, text(score_size, true, if alive { accent } else { MUTED }, TextAlign::Right));
        draw_ammo_row(painter, alive, tank.weapon, tank.live_bullets, tank.mines_left, equipment,
            max_bullets, accent, inner_x + inner_w * 0.5, inner_w, r.bottom() - pad - 1.0, 1.9, 5.0, 8.0, true);
        if !alive {
            draw_out_tag(painter, inner_x + 1.0, top + 1.0, 8.5);
        }
        return;
    }

    // Tall card: portrait across the top, then name and score, then ammo and status.
    let tall = r.h > r.w * 0.78;
    let name_size = (r.w * 0.068).clamp(13.0, 21.0);
    let score_size = (r.w * 0.11).clamp(20.0, 34.0);
    let ammo_font = (r.w * 0.05).clamp(10.5, 16.0);
    let status_h = ammo_font + 10.0;
    let mut status_line: Option<String> = None;
    if laika {
        if let Some(st) = options.laika_status {
            status_line = Some(format!("AI · {}", laika_action(st)));
        }
    }
    if tall {
        let rows_h = score_size + 8.0 + status_h + if status_line.is_some() { ammo_font + 6.0 } else { 0.0 };
        let p_h = (r.h - 2.0 * pad - rows_h).max(24.0);
        let portrait = CssRect::new(inner_x, r.y + pad, inner_w, p_h);
        draw_portrait(painter, portrait, tank.id, accent, alive, laika, snapshot, skin, base, card.right_side);
        let row_y = portrait.bottom() + score_size + 4.0;
        let score_w = painter.measure_text(&score, score_size, true);
        draw_text_left_fit(painter, inner_x, inner_w - score_w - 8.0, row_y - 3.0, name_size, true, &name, Rgba::rgb(name_color));
        painter.draw_text(&score, inner_x + inner_w, row_y, text(score_size, true, if alive { accent } else { MUTED }, TextAlign::Right));
        let ammo_y = row_y + status_h;
        draw_ammo_row(painter, alive, tank.weapon, tank.live_bullets, tank.mines_left, equipment,
            max_bullets, accent, inner_x + inner_w * 0.5, inner_w, ammo_y, 3.2, 8.6, ammo_font, false);
        if let Some(line) = status_line {
            draw_text_left_fit(painter, inner_x, inner_w, ammo_y + ammo_font + 6.0, ammo_font, false, &line, Rgba::rgb(MUTED));
        }
        if !alive {
            draw_out_tag(painter, portrait.x + 4.0, portrait.y + 4.0, (r.w * 0.05).clamp(11.0, 16.0));
        }
    } else {
        // Wide card: portrait on the inner side, details beside it.
        let p = (r.h - 2.0 * pad).min(inner_w * 0.45);
        let (px, dx) = if card.right_side {
            (inner_x + inner_w - p, inner_x)
        } else {
            (inner_x, inner_x + p + pad)
        };
        let dw = inner_w - p - pad;
        let portrait = CssRect::new(px, r.y + pad, p, p);
        draw_portrait(painter, portrait, tank.id, accent, alive, laika, snapshot, skin, base, card.right_side);
        let top = r.y + pad;
        draw_text_left_fit(painter, dx, dw, top + name_size, name_size, true, &name, Rgba::rgb(name_color));
        painter.draw_text(&score, dx, top + name_size + score_size + 2.0, text(score_size, true, if alive { accent } else { MUTED }, TextAlign::Left));
        draw_ammo_row(painter, alive, tank.weapon, tank.live_bullets, tank.mines_left, equipment,
            max_bullets, accent, dx + dw * 0.5, dw, r.bottom() - pad - 2.0, 2.3, 6.2, ammo_font, dw < 130.0);
        if !alive {
            draw_out_tag(painter, portrait.x + 3.0, portrait.y + 3.0, 11.0);
        }
    }
}

fn draw_out_tag(painter: &mut dyn Painter, x: f32, y: f32, size: f32) {
    let label = "出局";
    let w = painter.measure_text(label, size, true) + size * 0.9;
    let h = size * 1.5;
    painter.fill_rounded_rect(x, y, w, h, h * 0.3, Rgba::rgb(OUT_RED).with_alpha(235));
    painter.draw_text(label, x + w * 0.5, y + h * 0.5 + size * 0.36, text(size, true, 0xFFFFFF, TextAlign::Center));
}

/// Default portrait until players supply their own: the 4399 side-view tank in the
/// seat colour, or Laika's own picture in a Laika duel.
#[allow(clippy::too_many_arguments)]
fn draw_portrait(
    painter: &mut dyn Painter,
    b: CssRect,
    id: usize,
    accent: u32,
    alive: bool,
    laika: bool,
    snapshot: &RenderSnapshot,
    skin: Option<&Skin>,
    base: Affine2d,
    mirror: bool,
) {
    let radius = (b.w.min(b.h) * 0.08).clamp(3.0, 8.0);
    painter.fill_rounded_rect(b.x, b.y, b.w, b.h, radius, Rgba::rgb(accent).with_alpha(if alive { 34 } else { 16 }));
    let alpha = if alive { 1.0 } else { 0.38 };
    let sprite = skin.and_then(|s| {
        if laika {
            let pose = if alive { laika_expression(snapshot) } else { LaikaPose::Growl };
            s.laika(pose).or_else(|| s.laika(LaikaPose::Idle))
        } else {
            s.side_tank(Team::player_for_snapshot(id, snapshot, false))
        }
    });
    if let Some(sprite) = sprite {
        sprite.ensure_registered(painter);
        let w_u = sprite.image.width as f32 / PIXELS_PER_UNIT;
        let h_u = sprite.image.height as f32 / PIXELS_PER_UNIT;
        let fill = if laika { 0.92 } else { 0.82 };
        let s = (b.w * fill / w_u).min(b.h * fill / h_u);
        let dx = b.x + (b.w - w_u * s) * 0.5;
        let dy = b.y + (b.h - h_u * s) * 0.5;
        painter.save();
        painter.clip_rect(b.x, b.y, b.w, b.h);
        let local = if mirror {
            Affine2d::scale(-s, s).post_translate(dx + w_u * s, dy)
        } else {
            Affine2d::scale(s, s).post_translate(dx, dy)
        };
        painter.set_transform(local.post_concat(base));
        painter.draw_sprite(sprite.id, 0.0, 0.0, w_u, h_u, alpha);
        painter.restore();
        painter.set_transform(base);
    } else {
        let scale = (b.w / 70.0).min(b.h / 34.0);
        painter.save();
        painter.set_transform(Affine2d::scale(scale, scale)
            .post_translate(b.x + b.w * 0.5, b.y + b.h * 0.5 + 4.0 * scale)
            .post_concat(base));
        draw_score_tank(painter, 0.0, 0.0, if mirror { -1.0 } else { 1.0 }, if alive { accent } else { 0xB9BEC7 });
        painter.restore();
        painter.set_transform(base);
    }
}
