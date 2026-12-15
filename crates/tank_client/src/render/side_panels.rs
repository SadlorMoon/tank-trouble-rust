//! One fixed card per player in the eight equal cells of the left and right columns
//! (see [`super::layout`]). The portrait fills the whole cell and the player's details
//! sit on a light band along its bottom. A card keeps its place for the whole match,
//! also after its player is out, so the audience can always match a card to a tank by
//! colour, name and portrait. Cells nobody sits in are plain light grey. Team messages
//! are not on the cards: they run in the maze corners (see [`crate::chat_feed`]).
//!
//! Each card is cached in its own layer and only redrawn when what it shows changes.

use tank_core::{RenderSnapshot, RoundPhase, TankInput};

use crate::assets::{Skin, Team, PIXELS_PER_UNIT};
use crate::painter::{
    Affine2d, LayerKey, Painter, Rgba, SpriteRegion, StrokeStyle, TextAlign, TextBaseline, TextStyle, Viewport,
};

use super::hud::{
    draw_ammo_row, draw_score_tank, draw_text_left_fit, equipment_label, equipment_tag,
    format_phase, laika_action, team_name,
};
use super::layout::{CssRect, SeatCard, SideLayout};
use crate::portraits::PortraitPicture;
use super::{fnv_mix, fnv_mix_bytes, RenderOptions, FNV_OFFSET, MUTED, TRACK};

/// Layer slots `base + 32 ..= base + 39` hold the eight cards.
const CARD_LAYER_SLOT: u8 = 32;

const CARD_BG: u32 = 0xF5F6F8;
const CARD_BG_OUT: u32 = 0xECEDF0;
const CARD_EDGE: u32 = 0xDDE1E7;
const EMPTY_BG: u32 = 0xF2F3F5;
const EMPTY_EDGE: u32 = 0xE4E7EB;
/// The light band with the name, score and ammo along the bottom of a card.
const BAND_BG: u32 = 0xFFFFFF;
const OUT_RED: u32 = 0xB83227;
const KEY_IDLE: u32 = 0xFFFFFF;
const KEY_EDGE: u32 = 0xC5CAD3;

/// What a card shows besides the battle state. The screen that owns the data
/// (an online room or a replay) fills it in; every field is optional.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeatExtra {
    /// Bot profile line under the name, such as "作者 小明 · v2".
    pub byline: Option<String>,
    /// Keys held on the latest tick. Only spectators and replays fill this in.
    pub keys: Option<TankInput>,
}

fn extra<'a>(options: &'a RenderOptions<'_>, slot: usize) -> Option<&'a SeatExtra> {
    options.seat_extras.and_then(|all| all.get(slot))
}

fn picture<'a>(options: &'a RenderOptions<'_>, slot: usize) -> Option<&'a PortraitPicture> {
    options.portraits.and_then(|all| all.get(slot)).and_then(Option::as_ref)
}

fn key_bits(keys: TankInput) -> u64 {
    u64::from(keys.forward)
        | u64::from(keys.backward) << 1
        | u64::from(keys.left) << 2
        | u64::from(keys.right) << 3
        | u64::from(keys.fire) << 4
}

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
    let video = viewport.video_px(1.0, 0.0);
    let radius = card_radius(layout.compact);
    painter.set_transform(Affine2d::scale(dpr, dpr).post_translate(offset_px.0, offset_px.1));
    for r in &layout.empty {
        painter.fill_rounded_rect(r.x, r.y, r.w, r.h, radius, Rgba::rgb(EMPTY_BG));
        painter.stroke_rounded_rect(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, radius, Rgba::rgb(EMPTY_EDGE), StrokeStyle::solid(1.0));
    }
    painter.set_transform(Affine2d::IDENTITY);
    for (index, card) in layout.cards.iter().enumerate() {
        let Some(tank) = snapshot.tanks().get(card.slot) else {
            continue;
        };
        let x0 = (card.rect.x * dpr).floor();
        let y0 = (card.rect.y * dpr).floor();
        let w_px = ((card.rect.right() * dpr).ceil() - x0).max(1.0) as u32;
        let h_px = ((card.rect.bottom() * dpr).ceil() - y0).max(1.0) as u32;
        let content_hash = card_hash(snapshot, options, skin, card, layout.compact, dpr, video, tank.id);
        let key = LayerKey {
            slot: layer_slot_base.wrapping_add(CARD_LAYER_SLOT + index as u8),
            content_hash,
            width: w_px,
            height: h_px,
        };
        let local = CssRect::new(0.0, 0.0, w_px as f32 / dpr, h_px as f32 / dpr);
        if let Some(pic) = picture(options, card.slot) {
            // A picked picture can be animated, so it and the card face under it are drawn
            // every frame; the cached layer on top keeps only text, ammo and tags. That
            // way a new frame of the picture never rebuilds the layer.
            let base = Affine2d::scale(dpr, dpr).post_translate(offset_px.0 + x0, offset_px.1 + y0);
            painter.set_transform(base);
            draw_card_face(painter, local, layout.compact, tank.alive);
            let geom = card_geom(local, card, layout.compact, video, snapshot, options);
            draw_picture(painter, geom.portrait, pic, tank.alive, base);
            painter.set_transform(Affine2d::IDENTITY);
        }
        painter.draw_cached_layer(key, offset_px.0 + x0, offset_px.1 + y0, &mut |layer| {
            layer.clear(Rgba::TRANSPARENT);
            layer.set_transform(Affine2d::scale(dpr, dpr));
            draw_card(layer, local, card, layout.compact, video, snapshot, options, skin, Affine2d::scale(dpr, dpr));
            layer.set_transform(Affine2d::IDENTITY);
        });
    }
    painter.set_transform(Affine2d::scale(dpr, dpr).post_translate(offset_px.0, offset_px.1));
    draw_round_header(painter, layout, snapshot, options);
    painter.set_transform(Affine2d::IDENTITY);
}

/// Round number and state in the left column's header; team totals (or the player
/// count and who is left) in the right column's header, beside the menu button. Each
/// header holds two short lines, so a narrow column keeps the text big (about 26 px and
/// 21 px at 1080p).
fn draw_round_header(
    painter: &mut dyn Painter,
    layout: &SideLayout,
    snapshot: &RenderSnapshot,
    options: &RenderOptions<'_>,
) {
    let r = layout.left_header;
    let big = (r.h * 0.44).clamp(10.0, 32.0);
    let small = (r.h * 0.36).clamp(8.5, 26.0);
    let y1 = r.y + (r.h - big - small - 3.0) * 0.5 + big * 0.9;
    let y2 = y1 + small + 3.0;
    let line1 = format!("第 {} 局", snapshot.round_number());
    draw_text_left_fit(painter, r.x + 2.0, r.w - 4.0, y1, big, true, &line1, Rgba::rgb(TRACK));
    draw_text_left_fit(painter, r.x + 2.0, r.w - 4.0, y2, small, false, &format_phase(snapshot, options), Rgba::rgb(MUTED));

    let tanks = snapshot.tanks();
    let lines: [String; 2] = if snapshot.team_of(0).is_some() {
        let mut ids: Vec<u8> = tanks.iter().filter_map(|t| snapshot.team_of(t.id)).collect();
        ids.sort_unstable();
        ids.dedup();
        let parts: Vec<String> = ids
            .iter()
            .map(|&tid| {
                let score = tanks.iter().filter(|t| snapshot.team_of(t.id) == Some(tid)).map(|t| t.score).max().unwrap_or(0);
                format!("{} {score}", team_name(tid))
            })
            .collect();
        let half = parts.len().div_ceil(2);
        [parts[..half].join(" · "), parts[half..].join(" · ")]
    } else {
        let alive = tanks.iter().filter(|t| t.alive).count();
        let kind = if tanks.len() == 2 { "1 对 1".to_owned() } else { format!("{} 人混战", tanks.len()) };
        [kind, format!("剩 {alive} 人")]
    };
    // The menu button sits at the right end of this header (see `MenuButtonGeometry`).
    let h = layout.right_header;
    let button = h.h.clamp(22.0, 40.0);
    let w = (h.w - button - 8.0).max(h.w * 0.4);
    draw_text_left_fit(painter, h.x + 2.0, w, y1 - big * 0.9 + small * 0.9, small, true, &lines[0], Rgba::rgb(TRACK));
    draw_text_left_fit(painter, h.x + 2.0, w, y2, small, false, &lines[1], Rgba::rgb(TRACK));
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
    video: f32,
    id: usize,
) -> u64 {
    let mut h = FNV_OFFSET;
    let tank = &snapshot.tanks()[card.slot];
    for v in [card.rect.w, card.rect.h, dpr, video] {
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
    // Only whether a picture is there: the picture itself is drawn outside the layer.
    fnv_mix(&mut h, u64::from(picture(options, card.slot).is_some()));
    if laika {
        fnv_mix(&mut h, options.laika_status.map_or(0, |s| 1 + s as u64));
    }
    fnv_mix(&mut h, u64::from(matches!(snapshot.phase(), RoundPhase::Frozen { .. })));
    let name = options.resolve_name_cow(id, snapshot.tanks().len());
    fnv_mix_bytes(&mut h, name.as_bytes());
    if let Some(x) = extra(options, card.slot) {
        fnv_mix(&mut h, 0x5EA7);
        fnv_mix_bytes(&mut h, x.byline.as_deref().unwrap_or("").as_bytes());
        fnv_mix(&mut h, x.keys.map_or(1 << 8, key_bits));
    }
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

fn card_radius(compact: bool) -> f32 {
    if compact { 3.0 } else { 4.0 }
}

/// Where things sit on a card, in card-local CSS pixels (the card starts at 0,0).
struct CardGeom {
    /// The picture area: the whole card except its colour strip and edge.
    portrait: CssRect,
    /// The part of the portrait above the info band (default art, keys, messages).
    art: CssRect,
    band: CssRect,
    strip: f32,
    pad: f32,
    name_size: f32,
    score_size: f32,
    ammo_font: f32,
    /// Side of one key in the live keys row; the row is left out when it is `None`.
    keys_row: Option<f32>,
    /// Whether the band has room for the AI status or bot byline row.
    status_row: bool,
}

/// Text sizes on a card. `video` is the screen height over 1080 (see
/// [`Viewport::video_px`]): a 1080p recording gets a 30 px name and a 24 px ammo row, so
/// they stay readable in a video even in the narrowest column (146 px wide, eight
/// players on the 18×12 maze). Only a narrower card caps them by width; phone cards
/// keep their own smaller sizes.
#[derive(Clone, Copy)]
struct CardFonts {
    name: f32,
    ammo: f32,
    /// Message bubble, "出局" tag.
    small: f32,
}

fn card_fonts(r: CssRect, compact: bool, video: f32) -> CardFonts {
    if compact {
        let name = (r.w * 0.14).clamp(10.5, 14.0);
        return CardFonts { name, ammo: (name * 0.82).max(9.0), small: 9.0 };
    }
    CardFonts {
        name: (30.0 * video).max(14.0).min(r.w * 0.21),
        ammo: (24.0 * video).max(12.0).min(r.w * 0.17),
        small: (22.0 * video).max(11.0).min(r.w * 0.15),
    }
}

/// Width of the live keys row for keys of side `k`: four arrows, a gap, a wide fire key.
fn keys_row_width(k: f32) -> f32 {
    4.0 * k + 3.0 * k * 0.18 + k * 0.4 + k * 1.5
}

fn card_geom(
    r: CssRect,
    card: &SeatCard,
    compact: bool,
    video: f32,
    snapshot: &RenderSnapshot,
    options: &RenderOptions<'_>,
) -> CardGeom {
    let strip = if compact { 4.0 } else { 5.0 };
    let x = if card.right_side { r.x + 1.0 } else { r.x + strip };
    let portrait = CssRect::new(x, r.y + 1.0, r.w - strip - 1.0, r.h - 2.0);
    let pad = if compact { 4.0 } else { (r.w * 0.05).clamp(5.0, 10.0) };
    let fonts = card_fonts(r, compact, video);
    let name_size = fonts.name;
    let score_size = name_size * 1.15;
    let ammo_font = fonts.ammo;
    let laika = is_laika_seat(snapshot, options, card.slot);
    let base_h = pad * 0.6 + score_size + ammo_font + 8.0 + pad * 0.4;
    // Live keys get their own row under the ammo, laid out the same way, so they never
    // cover the picture. Left out on a card too short for it.
    let inner_w = portrait.w - 2.0 * pad;
    let key = (ammo_font * 1.05).min(inner_w / keys_row_width(1.0));
    let keys_h = key + if compact { 3.0 } else { 6.0 };
    let has_keys = extra(options, card.slot).is_some_and(|x| x.keys.is_some());
    let keys_row = (has_keys && base_h + keys_h <= portrait.h * 0.64).then_some(key);
    let rows_h = base_h + if keys_row.is_some() { keys_h } else { 0.0 };
    let status_h = ammo_font + 5.0;
    let status_row = !compact
        && status_line(options, card.slot, laika).is_some()
        && rows_h + status_h <= portrait.h * 0.6;
    let band_h = (rows_h + if status_row { status_h } else { 0.0 }).min(portrait.h * 0.72);
    let band = CssRect::new(portrait.x, portrait.bottom() - band_h, portrait.w, band_h);
    let art = CssRect::new(portrait.x, portrait.y, portrait.w, (portrait.h - band_h).max(1.0));
    CardGeom { portrait, art, band, strip, pad, name_size, score_size, ammo_font, keys_row, status_row }
}

/// Draws one card in card-local CSS pixels (`r` starts at 0,0); `base` maps CSS to layer pixels.
#[allow(clippy::too_many_arguments)]
fn draw_card(
    painter: &mut dyn Painter,
    r: CssRect,
    card: &SeatCard,
    compact: bool,
    video: f32,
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
    let pic = picture(options, card.slot);
    let g = card_geom(r, card, compact, video, snapshot, options);
    let small = card_fonts(r, compact, video).small;
    if pic.is_none() {
        draw_card_face(painter, r, compact, alive);
        painter.fill_rect(g.portrait.x, g.portrait.y, g.portrait.w, g.portrait.h, Rgba::rgb(accent).with_alpha(if alive { 34 } else { 16 }));
        draw_portrait(painter, g.art, tank.id, alive, laika, snapshot, skin, base, card.right_side);
    }
    // Colour strip on the outer edge, so each column reads as a list of players.
    let radius = card_radius(compact);
    let strip_x = if card.right_side { r.right() - g.strip } else { r.x };
    painter.fill_rect(strip_x, r.y + radius * 0.5, g.strip, r.h - radius, Rgba::rgb(accent).with_alpha(if alive { 255 } else { 110 }));

    // Info band over the bottom of the portrait: name and score, ammo, then status.
    let band = g.band;
    painter.fill_rect(band.x, band.y, band.w, band.h, Rgba::rgb(BAND_BG).with_alpha(if pic.is_some() { 226 } else { 200 }));
    let inner_x = band.x + g.pad;
    let inner_w = band.w - 2.0 * g.pad;
    let name = options.resolve_name_cow(tank.id, tanks.len());
    let name_color = if alive { TRACK } else { MUTED };
    let score = tank.score.to_string();
    let row1 = band.y + g.pad * 0.6 + g.score_size * 0.92;
    let score_w = painter.measure_text(&score, g.score_size, true);
    draw_name_fit(painter, inner_x, inner_w - score_w - 6.0, row1, g.name_size, &name, Rgba::rgb(name_color));
    painter.draw_text(&score, inner_x + inner_w, row1, text(g.score_size, true, if alive { accent } else { MUTED }, TextAlign::Right));
    let ammo_y = row1 + g.ammo_font + 7.0;
    let (pip_r, pip_step) = if compact {
        ((g.ammo_font * 0.2).max(1.9), (g.ammo_font * 0.52).max(5.0))
    } else {
        (g.ammo_font * 0.2, g.ammo_font * 0.5)
    };
    // Narrow cards say "子弹 3" instead of "子弹 3/5" so the text keeps its size.
    draw_ammo_row(painter, alive, tank.weapon, tank.live_bullets, tank.mines_left, equipment_label(snapshot, tank.id),
        options.max_bullets.clamp(1, 10), accent, inner_x + inner_w * 0.5, inner_w, ammo_y, pip_r, pip_step, g.ammo_font,
        compact || inner_w < g.ammo_font * 7.5);
    let mut next_y = ammo_y;
    if let Some(k) = g.keys_row {
        let top = ammo_y + g.ammo_font * 0.3 + if compact { 2.0 } else { 4.0 };
        if let (Some(keys), true) = (extra(options, card.slot).and_then(|x| x.keys), alive) {
            draw_keys_row(painter, inner_x + inner_w * 0.5, top, k, keys, accent);
        }
        next_y = top + k - g.ammo_font * 0.3;
    }
    if g.status_row {
        if let Some(line) = status_line(options, card.slot, laika) {
            draw_text_left_fit(painter, inner_x, inner_w, next_y + g.ammo_font + 4.0, g.ammo_font, false, &line, Rgba::rgb(MUTED));
        }
    }
    if !alive {
        draw_out_tag(painter, g.portrait.x + 3.0, g.portrait.y + 3.0, small);
    }
}

/// Card background and edge, under everything else on the card.
fn draw_card_face(painter: &mut dyn Painter, r: CssRect, compact: bool, alive: bool) {
    let radius = card_radius(compact);
    painter.fill_rounded_rect(r.x, r.y, r.w, r.h, radius, Rgba::rgb(if alive { CARD_BG } else { CARD_BG_OUT }));
    painter.stroke_rounded_rect(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, radius, Rgba::rgb(CARD_EDGE), StrokeStyle::solid(1.0));
}

/// AI status or the bot's byline, shown under the ammo row when the card has room.
fn status_line(options: &RenderOptions<'_>, slot: usize, laika: bool) -> Option<String> {
    if laika {
        if let Some(st) = options.laika_status {
            return Some(format!("AI · {}", laika_action(st)));
        }
    }
    extra(options, slot).and_then(|x| x.byline.clone())
}

/// A picked picture fills the whole portrait frame (cropped to fit) and is never mirrored.
fn draw_picture(painter: &mut dyn Painter, b: CssRect, pic: &PortraitPicture, alive: bool, base: Affine2d) {
    if !pic.texture.ensure_uploaded(painter) {
        return;
    }
    let (iw, ih) = pic.size();
    let s = (b.w / iw).max(b.h / ih);
    let dx = b.x + (b.w - iw * s) * 0.5;
    let dy = b.y + (b.h - ih * s) * 0.5;
    painter.save();
    painter.clip_rect(b.x, b.y, b.w, b.h);
    painter.set_transform(Affine2d::scale(s, s).post_translate(dx, dy).post_concat(base));
    let sheet = (pic.texture.width as f32, pic.texture.height as f32);
    let dst = SpriteRegion { x: 0.0, y: 0.0, w: iw, h: ih };
    painter.draw_sprite_region(pic.texture.id, sheet, pic.region(), dst, if alive { 1.0 } else { 0.38 });
    painter.restore();
    painter.set_transform(base);
}

/// A player's name in the space left of the score: shrinks to 80 % at most, then
/// ends in "…", so a long name never turns into tiny text.
fn draw_name_fit(painter: &mut dyn Painter, x: f32, max_w: f32, baseline: f32, size: f32, name: &str, color: Rgba) {
    let max_w = max_w.max(size);
    let w = painter.measure_text(name, size, true).max(1.0);
    let fit = (size * max_w / w).min(size).max(size * 0.8);
    let shown = if painter.measure_text(name, fit, true) > max_w { ellipsize_text(painter, name, max_w, fit, true) } else { name.to_owned() };
    painter.draw_text(&shown, x, baseline, TextStyle { color, ..text(fit, true, TRACK, TextAlign::Left) });
}

/// Live keys in one row under the ammo, centred on `cx`: ◀ ▲ ▼ ▶ and a wider 火.
/// A pressed key fills with the player's colour.
fn draw_keys_row(painter: &mut dyn Painter, cx: f32, y: f32, k: f32, keys: TankInput, accent: u32) {
    let g = k * 0.18;
    let r = (k * 0.22).max(1.5);
    let key = |painter: &mut dyn Painter, kx: f32, w: f32, on: bool| {
        painter.fill_rounded_rect(kx, y, w, k, r, if on { Rgba::rgb(accent) } else { Rgba::rgb(KEY_IDLE) });
        painter.stroke_rounded_rect(kx + 0.5, y + 0.5, w - 1.0, k - 1.0, r, Rgba::rgb(if on { accent } else { KEY_EDGE }), StrokeStyle::solid(1.0));
    };
    let arrow = |painter: &mut dyn Painter, ax: f32, dir: (f32, f32), on: bool| {
        let a = k * 0.26;
        let (cx, cy) = (ax + k * 0.5, y + k * 0.5);
        let (dx, dy) = dir;
        let (px, py) = (-dy, dx);
        let tip = (cx + dx * a, cy + dy * a);
        let l = (cx - dx * a * 0.7 + px * a, cy - dy * a * 0.7 + py * a);
        let rr = (cx - dx * a * 0.7 - px * a, cy - dy * a * 0.7 - py * a);
        painter.fill_polygon(&[tip, l, rr], Rgba::rgb(if on { 0xFFFFFF } else { MUTED }));
    };
    let x0 = cx - keys_row_width(k) * 0.5;
    for (i, on, dir) in [(0.0, keys.left, (-1.0, 0.0)), (1.0, keys.forward, (0.0, -1.0)), (2.0, keys.backward, (0.0, 1.0)), (3.0, keys.right, (1.0, 0.0))] {
        let kx = x0 + i * (k + g);
        key(painter, kx, k, on);
        arrow(painter, kx, dir, on);
    }
    let fx = x0 + 4.0 * k + 3.0 * g + k * 0.4;
    let fw = k * 1.5;
    key(painter, fx, fw, keys.fire);
    let fs = k * 0.66;
    painter.draw_text("火", fx + fw * 0.5, y + k * 0.5 + fs * 0.36, text(fs, true, if keys.fire { 0xFFFFFF } else { MUTED }, TextAlign::Center));
}

/// Breaks a message into lines: the first `first_w` wide (it follows the name), the
/// rest `rest_w` wide. Prefers to break Latin text at a space; Chinese breaks anywhere.
pub(crate) fn wrap_after(painter: &mut dyn Painter, text: &str, first_w: f32, rest_w: f32, size: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut width = 0.0;
    let mut max_w = if first_w < size * 3.0 {
        // No room after a long name: the text starts on the next line.
        lines.push(String::new());
        rest_w
    } else {
        first_w
    };
    for ch in text.chars() {
        let mut buf = [0u8; 4];
        let cw = painter.measure_text(ch.encode_utf8(&mut buf), size, false);
        if width + cw > max_w && !line.is_empty() {
            let carry = carry_to_next_line(&mut line, ch);
            lines.push(line.trim_end().to_owned());
            width = carry.chars().map(|c| painter.measure_text(c.encode_utf8(&mut buf), size, false)).sum();
            line = carry;
            max_w = rest_w;
            if ch == ' ' {
                continue;
            }
        }
        line.push(ch);
        width += cw;
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line);
    }
    lines
}

/// Punctuation that never starts a line.
const NO_LINE_START: &str = "，。、；：！？）」』”’》…,.!?;:)";

/// When a line is full, says what to take off its end to start the next line with:
/// a Latin word that `next` would cut in two, or the last character when `next` is
/// punctuation that must not start a line. Chinese text otherwise breaks anywhere and
/// carries nothing.
pub(crate) fn carry_to_next_line(line: &mut String, next: char) -> String {
    let no_line_start = NO_LINE_START.contains(next);
    if line.ends_with(|c: char| c.is_ascii_alphanumeric()) && (next.is_ascii_alphanumeric() || no_line_start) {
        let word_start = line.rfind(|c: char| !c.is_ascii_alphanumeric()).map(|at| {
            at + line[at..].chars().next().map_or(1, char::len_utf8)
        });
        return match word_start {
            Some(at) if at > line.len() / 3 => line.split_off(at),
            _ => String::new(),
        };
    }
    if no_line_start && line.chars().count() >= 2 {
        return line.pop().map(String::from).unwrap_or_default();
    }
    String::new()
}

/// Cuts `s` to fit `max_w` at `size`, ending in "…" when it had to cut.
pub(crate) fn ellipsize_text(painter: &mut dyn Painter, s: &str, max_w: f32, size: f32, bold: bool) -> String {
    if painter.measure_text(s, size, bold) <= max_w {
        return s.to_owned();
    }
    let mut out = String::new();
    for ch in s.chars() {
        out.push(ch);
        out.push('…');
        let fits = painter.measure_text(&out, size, bold) <= max_w;
        out.pop();
        if !fits {
            out.pop();
            break;
        }
    }
    out.push('…');
    out
}

fn draw_out_tag(painter: &mut dyn Painter, x: f32, y: f32, size: f32) {
    let label = "出局";
    let w = painter.measure_text(label, size, true) + size * 0.9;
    let h = size * 1.5;
    painter.fill_rounded_rect(x, y, w, h, h * 0.3, Rgba::rgb(OUT_RED).with_alpha(235));
    painter.draw_text(label, x + w * 0.5, y + h * 0.5 + size * 0.36, text(size, true, 0xFFFFFF, TextAlign::Center));
}

/// Default portrait until players supply their own: the 4399 side-view tank in the
/// seat colour, centred in `b`, the same for every seat, Laika's included (user
/// 12-15: one look for all cards). A picked picture is drawn separately, outside the
/// cached card layer.
#[allow(clippy::too_many_arguments)]
fn draw_portrait(
    painter: &mut dyn Painter,
    b: CssRect,
    id: usize,
    alive: bool,
    laika: bool,
    snapshot: &RenderSnapshot,
    skin: Option<&Skin>,
    base: Affine2d,
    mirror: bool,
) {
    let alpha = if alive { 1.0 } else { 0.38 };
    let team = Team::player_for_snapshot(id, snapshot, laika);
    let sprite = skin.and_then(|s| s.side_tank(team));
    if let Some(sprite) = sprite {
        sprite.ensure_registered(painter);
        let w_u = sprite.image.width as f32 / PIXELS_PER_UNIT;
        let h_u = sprite.image.height as f32 / PIXELS_PER_UNIT;
        let s = (b.w * 0.82 / w_u).min(b.h * 0.82 / h_u);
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
        let accent = team.rgb_pair().1;
        draw_score_tank(painter, 0.0, 0.0, if mirror { -1.0 } else { 1.0 }, if alive { accent } else { 0xB9BEC7 });
        painter.restore();
        painter.set_transform(base);
    }
}
