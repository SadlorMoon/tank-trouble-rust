//! One fixed card per player in the left and right columns (see [`super::layout`]).
//! A card keeps its place for the whole match, also after its player is out, so the
//! audience can always match a card to a tank by colour, name and portrait.
//!
//! Each card is cached in its own layer and only redrawn when what it shows changes.

use tank_core::{RenderSnapshot, RoundPhase, TankInput};

use crate::assets::{LaikaPose, Skin, Team, PIXELS_PER_UNIT};
use crate::painter::{
    Affine2d, LayerKey, Painter, Rgba, SpriteRegion, StrokeStyle, TextAlign, TextBaseline, TextStyle, Viewport,
};

use super::hud::{
    draw_ammo_row, draw_score_tank, draw_text_left_fit, equipment_label, equipment_tag,
    format_phase, laika_action, team_name,
};
use super::layout::{CssRect, SeatCard, SideLayout};
use crate::portraits::PortraitPicture;
use super::{fnv_mix, fnv_mix_bytes, laika_expression, RenderOptions, FNV_OFFSET, MUTED, TRACK};

/// Layer slots `base + 32 ..= base + 39` hold the eight cards.
const CARD_LAYER_SLOT: u8 = 32;

const CARD_BG: u32 = 0xF5F6F8;
const CARD_BG_OUT: u32 = 0xECEDF0;
const CARD_EDGE: u32 = 0xDDE1E7;
const OUT_RED: u32 = 0xB83227;
const KEY_IDLE: u32 = 0xFFFFFF;
const KEY_EDGE: u32 = 0xC5CAD3;

/// What a card shows besides the battle state. The screen that owns the data
/// (an online room or a replay) fills it in; every field is optional.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeatExtra {
    /// Bot profile line under the name, such as "作者 小明 · v2".
    pub byline: Option<String>,
    /// The seat's latest team message while it is still fresh.
    pub say: Option<String>,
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
        if let Some(pic) = picture(options, card.slot) {
            // A picked picture can be animated, so it and the card face under it are drawn
            // every frame; the cached layer on top keeps only text, ammo and tags. That
            // way a new frame of the picture never rebuilds the layer.
            let base = Affine2d::scale(dpr, dpr).post_translate(offset_px.0 + x0, offset_px.1 + y0);
            painter.set_transform(base);
            draw_card_face(painter, local, layout.compact, tank.alive);
            let rect = portrait_rect(local, card, layout.compact, snapshot, options);
            draw_picture(painter, rect, pic, tank.alive, base);
            painter.set_transform(Affine2d::IDENTITY);
        }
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
    let parts: Vec<String> = if snapshot.team_of(0).is_some() {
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
            .collect()
    } else {
        let alive = tanks.iter().filter(|t| t.alive).count();
        let kind = if tanks.len() == 2 { "1 对 1".to_owned() } else { format!("{}人混战", tanks.len()) };
        vec![kind, format!("剩 {alive} 人")]
    };
    let line2 = parts.join(" · ");
    if layout.compact {
        draw_text_left_fit(painter, r.x + 4.0, r.w - 8.0, r.y + 12.0, 11.0, true, &line1, Rgba::rgb(TRACK));
        draw_text_left_fit(painter, r.x + 4.0, r.w - 8.0, r.y + 25.0, 9.5, false, &line2, Rgba::rgb(MUTED));
    } else {
        let big = (r.h * 0.38).clamp(16.0, 24.0);
        let small = (r.h * 0.28).clamp(12.0, 17.0);
        draw_text_left_fit(painter, r.x + 2.0, r.w - 4.0, r.y + big + 2.0, big, true, &line1, Rgba::rgb(TRACK));
        // A narrow column splits the totals over two lines rather than shrinking them.
        let fits = painter.measure_text(&line2, small, false) <= r.w - 4.0;
        if fits || parts.len() < 2 {
            draw_text_left_fit(painter, r.x + 2.0, r.w - 4.0, r.y + big + small + 9.0, small, false, &line2, Rgba::rgb(MUTED));
        } else {
            let half = parts.len().div_ceil(2);
            let small = small * 0.9;
            for (i, chunk) in parts.chunks(half).enumerate() {
                let y = r.y + big + small + 8.0 + i as f32 * (small + 3.0);
                draw_text_left_fit(painter, r.x + 2.0, r.w - 4.0, y, small, false, &chunk.join(" · "), Rgba::rgb(MUTED));
            }
        }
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
    // Only whether a picture is there: the picture itself is drawn outside the layer.
    fnv_mix(&mut h, u64::from(picture(options, card.slot).is_some()));
    if laika {
        fnv_mix(&mut h, laika_expression(snapshot) as u64);
        fnv_mix(&mut h, options.laika_status.map_or(0, |s| 1 + s as u64));
    }
    fnv_mix(&mut h, u64::from(matches!(snapshot.phase(), RoundPhase::Frozen { .. })));
    let name = options.resolve_name_cow(id, snapshot.tanks().len());
    fnv_mix_bytes(&mut h, name.as_bytes());
    if let Some(x) = extra(options, card.slot) {
        fnv_mix(&mut h, 0x5EA7);
        fnv_mix_bytes(&mut h, x.byline.as_deref().unwrap_or("").as_bytes());
        fnv_mix(&mut h, 0xFF);
        fnv_mix_bytes(&mut h, x.say.as_deref().unwrap_or("").as_bytes());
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
    let pic = picture(options, card.slot);
    if pic.is_none() {
        draw_card_face(painter, r, compact, alive);
    }
    // Colour strip on the outer edge, so each column reads as a list of players.
    let strip = if compact { 4.0 } else { 6.0 };
    let strip_x = if card.right_side { r.right() - strip } else { r.x };
    painter.fill_rect(strip_x, r.y + radius * 0.5, strip, r.h - radius, Rgba::rgb(accent).with_alpha(if alive { 255 } else { 110 }));

    let pad = if compact { 5.0 } else { (r.w * 0.06).clamp(6.0, 9.0) };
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
        let portrait = portrait_rect(r, card, compact, snapshot, options);
        let (px, top, ph) = (portrait.x, portrait.y, portrait.h);
        let (sx, salign) = if card.right_side {
            (inner_x, TextAlign::Left)
        } else {
            (inner_x + inner_w, TextAlign::Right)
        };
        draw_portrait(painter, portrait, tank.id, accent, alive, laika, snapshot, skin, base, card.right_side, pic);
        let score_size = (ph * 0.5).clamp(14.0, 24.0);
        painter.draw_text(&score, sx, top + ph * 0.5 + score_size * 0.36, text(score_size, true, if alive { accent } else { MUTED }, salign));
        draw_ammo_row(painter, alive, tank.weapon, tank.live_bullets, tank.mines_left, equipment,
            max_bullets, accent, inner_x + inner_w * 0.5, inner_w, r.bottom() - pad - 1.0, 1.9, 5.0, 8.0, true);
        // The picture is narrow here, so a message runs across the card, over the ammo row.
        let bubble = CssRect::new(inner_x, top, inner_w, r.bottom() - pad + 2.0 - top);
        draw_extras(painter, portrait, bubble, extra(options, card.slot), alive, accent, card.right_side, 8.5);
        if !alive {
            draw_out_tag(painter, px + 1.0, top + 1.0, 8.5);
        }
        return;
    }

    // Tall card: upright portrait across the top, then name and score, then ammo and status.
    let tall = r.h > r.w * 0.78;
    let name_size = (r.w * 0.11).clamp(13.0, 19.0);
    let score_size = (r.w * 0.15).clamp(20.0, 30.0);
    let ammo_font = (r.w * 0.08).clamp(10.5, 14.0);
    let status_h = ammo_font + 10.0;
    let status_line = status_line(options, card.slot, laika);
    let portrait = portrait_rect(r, card, compact, snapshot, options);
    if tall {
        draw_portrait(painter, portrait, tank.id, accent, alive, laika, snapshot, skin, base, card.right_side, pic);
        let row_y = portrait.bottom() + score_size + 4.0;
        let score_w = painter.measure_text(&score, score_size, true);
        draw_text_left_fit(painter, inner_x, inner_w - score_w - 8.0, row_y - 3.0, name_size, true, &name, Rgba::rgb(name_color));
        painter.draw_text(&score, inner_x + inner_w, row_y, text(score_size, true, if alive { accent } else { MUTED }, TextAlign::Right));
        let ammo_y = row_y + status_h;
        draw_ammo_row(painter, alive, tank.weapon, tank.live_bullets, tank.mines_left, equipment,
            max_bullets, accent, inner_x + inner_w * 0.5, inner_w, ammo_y, 3.2, 8.6, ammo_font, inner_w < 130.0);
        if let Some(line) = status_line {
            draw_text_left_fit(painter, inner_x, inner_w, ammo_y + ammo_font + 6.0, ammo_font, false, &line, Rgba::rgb(MUTED));
        }
        draw_extras(painter, portrait, portrait, extra(options, card.slot), alive, accent, card.right_side, (r.w * 0.085).clamp(11.0, 15.0));
        if !alive {
            draw_out_tag(painter, portrait.x + 4.0, portrait.y + 4.0, (r.w * 0.08).clamp(11.0, 15.0));
        }
    } else {
        // Wide card: portrait on the inner side, details beside it.
        let p = portrait.w;
        let dx = if card.right_side { inner_x } else { inner_x + p + pad };
        let dw = inner_w - p - pad;
        draw_portrait(painter, portrait, tank.id, accent, alive, laika, snapshot, skin, base, card.right_side, pic);
        let top = r.y + pad;
        draw_text_left_fit(painter, dx, dw, top + name_size, name_size, true, &name, Rgba::rgb(name_color));
        painter.draw_text(&score, dx, top + name_size + score_size + 2.0, text(score_size, true, if alive { accent } else { MUTED }, TextAlign::Left));
        draw_ammo_row(painter, alive, tank.weapon, tank.live_bullets, tank.mines_left, equipment,
            max_bullets, accent, dx + dw * 0.5, dw, r.bottom() - pad - 2.0, 2.3, 6.2, ammo_font, dw < 130.0);
        draw_extras(painter, portrait, portrait, extra(options, card.slot), alive, accent, card.right_side, (p * 0.12).clamp(9.5, 14.0));
        if !alive {
            draw_out_tag(painter, portrait.x + 3.0, portrait.y + 3.0, 11.0);
        }
    }
}

/// Card background and edge, under everything else on the card.
fn draw_card_face(painter: &mut dyn Painter, r: CssRect, compact: bool, alive: bool) {
    let radius = if compact { 5.0 } else { 8.0 };
    painter.fill_rounded_rect(r.x, r.y, r.w, r.h, radius, Rgba::rgb(if alive { CARD_BG } else { CARD_BG_OUT }));
    painter.stroke_rounded_rect(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, radius, Rgba::rgb(CARD_EDGE), StrokeStyle::solid(1.0));
}

/// AI status or the bot's byline, shown under the ammo row of a tall card.
fn status_line(options: &RenderOptions<'_>, slot: usize, laika: bool) -> Option<String> {
    if laika {
        if let Some(st) = options.laika_status {
            return Some(format!("AI · {}", laika_action(st)));
        }
    }
    extra(options, slot).and_then(|x| x.byline.clone())
}

/// Where the portrait sits on a card, in the same card-local CSS pixels as `draw_card`.
fn portrait_rect(
    r: CssRect,
    card: &SeatCard,
    compact: bool,
    snapshot: &RenderSnapshot,
    options: &RenderOptions<'_>,
) -> CssRect {
    let strip = if compact { 4.0 } else { 6.0 };
    let pad = if compact { 5.0 } else { (r.w * 0.06).clamp(6.0, 9.0) };
    let inner_x = if card.right_side { r.x + pad } else { r.x + strip + pad };
    let inner_w = r.w - strip - 2.0 * pad;
    if compact {
        let name_size = 11.0;
        let ammo_h = 14.0;
        let top = r.y + pad + name_size + 4.0;
        // Upright picture: three wide, four high.
        let ph = (r.bottom() - pad - ammo_h - top).clamp(12.0, inner_w * 0.75);
        let p = (ph * 0.75).min(inner_w * 0.56);
        let px = if card.right_side { inner_x + inner_w - p } else { inner_x };
        return CssRect::new(px, top, p, ph);
    }
    if r.h > r.w * 0.78 {
        let score_size = (r.w * 0.15).clamp(20.0, 30.0);
        let ammo_font = (r.w * 0.08).clamp(10.5, 14.0);
        let status_h = ammo_font + 10.0;
        let laika = is_laika_seat(snapshot, options, card.slot);
        let has_status = status_line(options, card.slot, laika).is_some();
        let rows_h = score_size + 8.0 + status_h + if has_status { ammo_font + 6.0 } else { 0.0 };
        let p_h = (r.h - 2.0 * pad - rows_h).clamp(24.0, inner_w * 2.2);
        return CssRect::new(inner_x, r.y + pad, inner_w, p_h);
    }
    let p = (r.h - 2.0 * pad).min(inner_w * 0.45);
    let px = if card.right_side { inner_x + inner_w - p } else { inner_x };
    CssRect::new(px, r.y + pad, p, p)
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

/// Live keys in the portrait's inner top corner and the latest team message as a
/// bubble along the portrait's bottom edge. Keys are left off once the player is out.
#[allow(clippy::too_many_arguments)]
fn draw_extras(
    painter: &mut dyn Painter,
    portrait: CssRect,
    bubble_area: CssRect,
    extra: Option<&SeatExtra>,
    alive: bool,
    accent: u32,
    right_side: bool,
    font: f32,
) {
    let Some(x) = extra else { return };
    if let (Some(keys), true) = (x.keys, alive) {
        let k = (portrait.w.min(portrait.h * 1.6) * 0.125).clamp(7.0, 20.0);
        let cluster_w = 3.0 * k + 2.0 * k * 0.18 + k * 0.4 + k * 1.5;
        let gap = (k * 0.35).max(2.0);
        let x0 = if right_side { portrait.x + gap } else { portrait.right() - gap - cluster_w };
        draw_keys(painter, x0, portrait.y + gap, k, keys, accent);
    }
    if let Some(say) = x.say.as_deref().filter(|s| !s.is_empty()) {
        let portrait = bubble_area;
        let inset = (font * 0.35).max(2.0);
        let bx = portrait.x + inset;
        let bw = (portrait.w - 2.0 * inset).max(8.0);
        let pad = font * 0.45;
        // Upright portraits are narrow: let a message take a second line when there is room.
        let max_lines = if portrait.h > portrait.w * 0.9 { 2 } else { 1 };
        let lines = wrap_lines(painter, say, bw - 2.0 * pad, font, max_lines);
        let line_h = font * 1.3;
        let h = font * 0.45 + line_h * lines.len() as f32;
        let by = portrait.bottom() - inset - h;
        painter.fill_rounded_rect(bx, by, bw, h, (font * 0.55).min(h * 0.32), Rgba::rgb(0xFFFFFF).with_alpha(if alive { 238 } else { 200 }));
        painter.stroke_rounded_rect(bx + 0.5, by + 0.5, bw - 1.0, h - 1.0, (font * 0.55).min(h * 0.32), Rgba::rgb(accent).with_alpha(200), StrokeStyle::solid(1.0));
        for (i, line) in lines.iter().enumerate() {
            let base = by + font * 0.225 + line_h * (i as f32 + 0.5) + font * 0.36;
            painter.draw_text(line, bx + pad, base, text(font, false, TRACK, TextAlign::Left));
        }
    }
}

/// Keyboard-shaped cluster: up on top, left/down/right below, fire to the side.
fn draw_keys(painter: &mut dyn Painter, x: f32, y: f32, k: f32, keys: TankInput, accent: u32) {
    let g = k * 0.18;
    let r = (k * 0.22).max(1.5);
    let key = |painter: &mut dyn Painter, kx: f32, ky: f32, w: f32, on: bool| {
        painter.fill_rounded_rect(kx, ky, w, k, r, if on { Rgba::rgb(accent) } else { Rgba::rgb(KEY_IDLE).with_alpha(200) });
        painter.stroke_rounded_rect(kx + 0.5, ky + 0.5, w - 1.0, k - 1.0, r, Rgba::rgb(if on { accent } else { KEY_EDGE }), StrokeStyle::solid(1.0));
    };
    let arrow = |painter: &mut dyn Painter, cx: f32, cy: f32, dir: (f32, f32), on: bool| {
        let a = k * 0.26;
        let (dx, dy) = dir;
        let (px, py) = (-dy, dx);
        let tip = (cx + dx * a, cy + dy * a);
        let l = (cx - dx * a * 0.7 + px * a, cy - dy * a * 0.7 + py * a);
        let rr = (cx - dx * a * 0.7 - px * a, cy - dy * a * 0.7 - py * a);
        painter.fill_polygon(&[tip, l, rr], Rgba::rgb(if on { 0xFFFFFF } else { MUTED }));
    };
    let col = |i: f32| x + i * (k + g);
    let row2 = y + k + g;
    key(painter, col(1.0), y, k, keys.forward);
    arrow(painter, col(1.0) + k * 0.5, y + k * 0.5, (0.0, -1.0), keys.forward);
    for (i, on, dir) in [(0.0, keys.left, (-1.0, 0.0)), (1.0, keys.backward, (0.0, 1.0)), (2.0, keys.right, (1.0, 0.0))] {
        key(painter, col(i), row2, k, on);
        arrow(painter, col(i) + k * 0.5, row2 + k * 0.5, dir, on);
    }
    let fx = col(3.0) + k * 0.4 - g;
    let fw = k * 1.5;
    let fy = y + (k + g) * 0.5;
    key(painter, fx, fy, fw, keys.fire);
    let fs = k * 0.62;
    painter.draw_text("火", fx + fw * 0.5, fy + k * 0.5 + fs * 0.36, text(fs, true, if keys.fire { 0xFFFFFF } else { MUTED }, TextAlign::Center));
}

/// Breaks `s` into at most `max_lines` lines of `max_w`; the last line ends in "…" if cut.
fn wrap_lines(painter: &mut dyn Painter, s: &str, max_w: f32, size: f32, max_lines: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut rest: &str = s;
    while lines.len() + 1 < max_lines && !rest.is_empty() {
        if painter.measure_text(rest, size, false) <= max_w {
            break;
        }
        let mut end = 0;
        for (i, ch) in rest.char_indices() {
            let next = i + ch.len_utf8();
            if painter.measure_text(&rest[..next], size, false) > max_w {
                break;
            }
            end = next;
        }
        if end == 0 {
            break;
        }
        lines.push(rest[..end].to_owned());
        rest = rest[end..].trim_start();
    }
    if !rest.is_empty() || lines.is_empty() {
        lines.push(ellipsize(painter, rest, max_w, size));
    }
    lines
}

/// Cuts `s` to fit `max_w` at `size`, ending in "…" when it had to cut.
fn ellipsize(painter: &mut dyn Painter, s: &str, max_w: f32, size: f32) -> String {
    if painter.measure_text(s, size, false) <= max_w {
        return s.to_owned();
    }
    let mut out = String::new();
    for ch in s.chars() {
        out.push(ch);
        out.push('…');
        let fits = painter.measure_text(&out, size, false) <= max_w;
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
/// seat colour, or Laika's own picture in a Laika duel. A picked picture is drawn
/// separately, outside the cached card layer.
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
    picture: Option<&PortraitPicture>,
) {
    if picture.is_some() {
        // Drawn under the cached card layer by `draw_side_panels`.
        return;
    }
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
