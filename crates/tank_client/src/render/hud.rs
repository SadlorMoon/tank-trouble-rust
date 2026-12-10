//! Bottom 2～8 player scoreboard HUD (`692x80` strip at `y = 400..480`) over [`Painter`],
//! cached into `LayerKey { slot: 1, .. }` whenever scores, weapons, ammo pips, and phase
//! remain unchanged.

use tank_ai::LaikaStatus;
use tank_core::config::{HEIGHTTOBOTTOM, TICK_HZ};
use tank_core::{EquipmentSnapshot, RenderSnapshot, RoundPhase, WeaponKind};

use crate::painter::{
    Affine2d, LayerKey, Painter, Rgba, StrokeStyle, TextAlign, TextBaseline, TextStyle, Viewport,
    ARENA_HEIGHT, STAGE_HEIGHT, STAGE_WIDTH,
};

use super::tank::TankColors;
use super::{fnv_mix, fnv_mix_bytes, FNV_OFFSET, MUTED, PAGE, RenderOptions, TRACK};

const MAX_MINE_PIPS: usize = 3;
const SCORE_SMOKE_TICKS: u64 = 12;

const AI_ACTIONS: [&str; 8] = [
    "待命", "追击", "拾取", "撤退", "规避", "脱困", "瞄准", "开火",
];

#[derive(Clone, Debug, Default)]
pub struct HudTracker {
    prev_tick: Option<u64>,
    prev_round: u64,
    prev_laika: bool,
    prev_scores: [Option<u64>; 3],
    smoke_start: [Option<u64>; 3],
}

impl HudTracker {
    pub fn new() -> Self {
        Self::default()
    }

    fn advance_score_smoke(&mut self, snapshot: &RenderSnapshot, laika: bool) -> [Option<u64>; 3] {
        let tick = snapshot.tick();
        let round = snapshot.round_number();
        let cur_scores: [Option<u64>; 3] = std::array::from_fn(|id| {
            snapshot.tanks().get(id).map(|t| t.score)
        });
        let Some(prev_tick) = self.prev_tick else {
            self.prev_tick = Some(tick);
            self.prev_round = round;
            self.prev_laika = laika;
            self.prev_scores = cur_scores;
            return [None; 3];
        };
        if tick < prev_tick || laika != self.prev_laika {
            self.smoke_start = [None; 3];
            self.prev_tick = Some(tick);
            self.prev_round = round;
            self.prev_laika = laika;
            self.prev_scores = cur_scores;
            return [None; 3];
        }
        let prev_round = self.prev_round;
        let prev_scores = self.prev_scores;
        let out = std::array::from_fn(|id| {
            let start = &mut self.smoke_start[id];
            match (prev_scores[id], cur_scores[id]) {
                (Some(old), Some(new)) if new > old => *start = Some(tick),
                (Some(old), Some(new)) if new == old => {
                    if prev_round != round {
                        *start = None;
                    }
                }
                _ => *start = None,
            }
            let s = (*start)?;
            let age = tick.saturating_sub(s);
            if age < SCORE_SMOKE_TICKS {
                Some(age)
            } else {
                *start = None;
                None
            }
        });
        self.prev_tick = Some(tick);
        self.prev_round = round;
        self.prev_laika = laika;
        self.prev_scores = cur_scores;
        out
    }

    pub fn draw_cached(
        &mut self,
        painter: &mut dyn Painter,
        viewport: Viewport,
        snapshot: &RenderSnapshot,
        options: &RenderOptions<'_>,
        has_skin: bool,
    ) {
        self.draw_cached_at_offset(painter, viewport, 0.0, 0.0, 1, snapshot, options, has_skin);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_cached_at_offset(
        &mut self,
        painter: &mut dyn Painter,
        viewport: Viewport,
        offset_x_px: f32,
        offset_y_px: f32,
        layer_slot: u8,
        snapshot: &RenderSnapshot,
        options: &RenderOptions<'_>,
        has_skin: bool,
    ) {
        let stage_xf = viewport.stage_to_backing();
        let hud_top_f = (stage_xf.f + ARENA_HEIGHT * stage_xf.d).round();
        let hud_bot_f = (stage_xf.f + STAGE_HEIGHT * stage_xf.d).round();
        let y0 = hud_top_f.clamp(0.0, viewport.backing_height as f32) as u32;
        let y1 = hud_bot_f.clamp(0.0, viewport.backing_height as f32) as u32;
        if y0 >= y1 || viewport.backing_width == 0 {
            return;
        }
        let hud_w = viewport.backing_width;
        let hud_h = y1 - y0;
        let is_laika_1v1 = options.laika_1v1_appearance || options.laika_status.is_some();
        let smoke_age = self.advance_score_smoke(snapshot, is_laika_1v1);
        let content_hash = compute_hud_hash(
            snapshot,
            options,
            has_skin,
            smoke_age,
            hud_w,
            hud_h,
            stage_xf,
            y0,
        );
        let key = LayerKey {
            slot: layer_slot,
            content_hash,
            width: hud_w,
            height: hud_h,
        };
        let local_hud_xf = Affine2d::from_row(
            stage_xf.a,
            0.0,
            0.0,
            stage_xf.d,
            stage_xf.e,
            (stage_xf.f + ARENA_HEIGHT * stage_xf.d) - y0 as f32,
        );
        painter.draw_cached_layer(key, offset_x_px, offset_y_px + y0 as f32, &mut |layer| {
            layer.clear(Rgba::rgb(PAGE));
            layer.set_transform(local_hud_xf);
            draw_hud_contents(layer, snapshot, options, has_skin, smoke_age);
            layer.set_transform(Affine2d::IDENTITY);
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_hud_hash(
    snapshot: &RenderSnapshot,
    options: &RenderOptions<'_>,
    has_skin: bool,
    smoke_age: [Option<u64>; 3],
    hud_w: u32,
    hud_h: u32,
    stage_xf: Affine2d,
    y0: u32,
) -> u64 {
    let mut h = FNV_OFFSET;
    fnv_mix(&mut h, u64::from(hud_w));
    fnv_mix(&mut h, u64::from(hud_h));
    fnv_mix(&mut h, u64::from(y0));
    fnv_mix(&mut h, u64::from(stage_xf.a.to_bits()));
    fnv_mix(&mut h, u64::from(stage_xf.d.to_bits()));
    fnv_mix(&mut h, u64::from(stage_xf.e.to_bits()));
    fnv_mix(&mut h, u64::from(stage_xf.f.to_bits()));
    fnv_mix(&mut h, snapshot.round_number());
    fnv_mix(&mut h, u64::from(snapshot.is_team_2v2()));
    fnv_mix(&mut h, options.max_bullets.max(1) as u64);
    fnv_mix(&mut h, u64::from(options.show_probes));
    fnv_mix(&mut h, u64::from(options.use_skin));
    fnv_mix(&mut h, u64::from(has_skin));
    let laika_tag = match options.laika_status {
        None => 0u64,
        Some(st) => 1 + st as u64,
    };
    fnv_mix(&mut h, laika_tag);
    fnv_mix(&mut h, u64::from(options.laika_1v1_appearance));
    match snapshot.phase() {
        RoundPhase::Playing => fnv_mix(&mut h, 0),
        RoundPhase::Aftermath { ticks_left } => {
            let tenths = (u32::from(ticks_left) * 10 + TICK_HZ / 2) / TICK_HZ;
            fnv_mix(&mut h, 1);
            fnv_mix(&mut h, u64::from(tenths));
        }
        RoundPhase::Frozen { .. } => fnv_mix(&mut h, 2),
        RoundPhase::Reset { .. } => fnv_mix(&mut h, 3),
    }
    for age in smoke_age {
        fnv_mix(&mut h, age.unwrap_or(u64::MAX));
    }
    fnv_mix(&mut h, snapshot.tanks().len() as u64);
    for t in snapshot.tanks() {
        fnv_mix(&mut h, t.id as u64);
        fnv_mix(&mut h, u64::from(t.alive));
        fnv_mix(&mut h, t.score);
        fnv_mix(&mut h, t.weapon as u64);
        fnv_mix(&mut h, t.live_bullets as u64);
        fnv_mix(&mut h, u64::from(t.mines_left));
        fnv_mix(&mut h, snapshot.team_of(t.id).map_or(255u64, u64::from));
        let eq_tag = equipment_tag(snapshot, t.id);
        fnv_mix(&mut h, eq_tag);
        let name = options.resolve_name(t.id, snapshot.tanks().len());
        fnv_mix_bytes(&mut h, name.as_bytes());
    }
    h
}

fn equipment_tag(snapshot: &RenderSnapshot, id: usize) -> u64 {
    snapshot
        .equipment()
        .iter()
        .find_map(|eq| match *eq {
            EquipmentSnapshot::ElToro { owner, .. } if owner == id => Some(1u64),
            EquipmentSnapshot::Shield { owner, .. } if owner == id => Some(2u64),
            _ => None,
        })
        .unwrap_or(0)
}

fn equipment_label(snapshot: &RenderSnapshot, id: usize) -> &'static str {
    snapshot
        .equipment()
        .iter()
        .find_map(|eq| match *eq {
            EquipmentSnapshot::ElToro { owner, .. } if owner == id => Some(" 蛮牛"),
            EquipmentSnapshot::Shield { owner, .. } if owner == id => Some(" 护盾"),
            _ => None,
        })
        .unwrap_or("")
}

fn draw_hud_contents(
    painter: &mut dyn Painter,
    snapshot: &RenderSnapshot,
    options: &RenderOptions<'_>,
    has_skin: bool,
    smoke_age: [Option<u64>; 3],
) {
    painter.fill_rect(0.0, 0.0, STAGE_WIDTH, HEIGHTTOBOTTOM as f32, Rgba::rgb(PAGE));
    painter.fill_rect(0.0, 0.0, STAGE_WIDTH, 1.0, Rgba::rgb(0xC0C0C0));

    let tanks = snapshot.tanks();
    if tanks.is_empty() {
        draw_text_centered_fit(
            painter,
            STAGE_WIDTH * 0.5,
            320.0,
            38.0,
            13.0,
            false,
            "准备下一局...",
            Rgba::rgb(MUTED),
        );
        return;
    }

    if tanks.len() <= 3 {
        draw_classic_hud(painter, snapshot, options, has_skin, smoke_age);
    } else {
        draw_multi_hud(painter, snapshot, options);
    }
}

fn draw_classic_hud(
    painter: &mut dyn Painter,
    snapshot: &RenderSnapshot,
    options: &RenderOptions<'_>,
    has_skin: bool,
    smoke_age: [Option<u64>; 3],
) {
    let tanks = snapshot.tanks();
    let three_players = tanks.len() == 3;
    let card_width = 160.0_f32;
    let player_x = if three_players {
        [15.0, 185.0, 355.0]
    } else {
        [15.0, STAGE_WIDTH - 15.0 - card_width, 0.0]
    };
    let laika = options.laika_1v1_appearance || options.laika_status.is_some();
    let max_bullets = options.max_bullets.max(1).min(10);

    for tank in tanks.iter().take(3) {
        let id = tank.id;
        let x = player_x[id];
        let ai = id == 1 && laika && !three_players;
        let right = id == if three_players { 2 } else { 1 };
        let facing = if right { -1.0 } else { 1.0 };
        let portrait_x = if right { x + card_width - 34.0 } else { x + 34.0 };
        let score_x = portrait_x + 67.0 * facing;
        let accent = if ai {
            0x343B48
        } else {
            TankColors::player_for_snapshot(id, snapshot, laika).turret
        };

        painter.fill_rect(x, 4.0, card_width, 51.0, Rgba::rgb(0xF3F4F6));
        let outer_edge = if right { x + card_width - 3.0 } else { x };
        painter.fill_rect(outer_edge, 4.0, 3.0, 51.0, Rgba::rgb(accent));

        draw_score_tank(
            painter,
            portrait_x,
            if ai { 33.0 } else { 39.0 },
            facing,
            accent,
        );

        let name = options.resolve_name(id, tanks.len());
        if ai {
            painter.draw_text(
                &name,
                portrait_x + 0.65,
                53.5,
                TextStyle {
                    size_px: 10.0,
                    weight_bold: true,
                    color: Rgba::rgb(0xC0C3CA),
                    align: TextAlign::Center,
                    baseline: TextBaseline::Alphabetic,
                },
            );
            painter.draw_text(
                &name,
                portrait_x,
                52.5,
                TextStyle {
                    size_px: 10.0,
                    weight_bold: true,
                    color: Rgba::rgb(TRACK),
                    align: TextAlign::Center,
                    baseline: TextBaseline::Alphabetic,
                },
            );
        } else {
            let (nx, align) = if right {
                (x + card_width - 36.0, TextAlign::Right)
            } else {
                (x + 36.0, TextAlign::Left)
            };
            painter.draw_text(
                &name,
                nx,
                18.0,
                TextStyle {
                    size_px: 12.5,
                    weight_bold: true,
                    color: Rgba::rgb(TRACK),
                    align,
                    baseline: TextBaseline::Alphabetic,
                },
            );
        }

        if let Some(age) = smoke_age.get(id).copied().flatten() {
            draw_score_smoke(painter, score_x, age);
        }
        draw_text_centered_fit(
            painter,
            score_x,
            68.0,
            40.0,
            27.0,
            true,
            &tank.score.to_string(),
            Rgba::rgb(TRACK),
        );

        draw_ammo_row(
            painter,
            tank.alive,
            tank.weapon,
            tank.live_bullets,
            tank.mines_left,
            equipment_label(snapshot, id),
            max_bullets,
            accent,
            score_x,
            76.0,
            51.0,
            2.35,
            6.0,
            8.8,
            false,
        );
    }

    let (status_x, status_w) = if three_players {
        (602.5, 149.0)
    } else {
        (STAGE_WIDTH * 0.5, 250.0)
    };
    let mode = if let Some(status) = options.laika_status {
        let action = match status {
            LaikaStatus::Idle => AI_ACTIONS[0],
            LaikaStatus::Pursuing => AI_ACTIONS[1],
            LaikaStatus::Collecting => AI_ACTIONS[2],
            LaikaStatus::Retreating => AI_ACTIONS[3],
            LaikaStatus::Dodging => AI_ACTIONS[4],
            LaikaStatus::Recovering => AI_ACTIONS[5],
            LaikaStatus::Aiming => AI_ACTIONS[6],
            LaikaStatus::Firing => AI_ACTIONS[7],
        };
        format!("1P 对战 AI · {action}")
    } else if options.laika_1v1_appearance && !three_players {
        "1P 对战 AI".to_owned()
    } else if three_players {
        "3P 本地对战".to_owned()
    } else {
        "2P 本地对战".to_owned()
    };
    draw_text_centered_fit(
        painter,
        status_x,
        status_w,
        22.0,
        13.5,
        true,
        &mode,
        Rgba::rgb(TRACK),
    );

    let phase_str = format_phase(snapshot, options);
    let round_str = format!("第 {} 局 · {phase_str}", snapshot.round_number());
    draw_text_centered_fit(
        painter,
        status_x,
        status_w,
        44.0,
        11.5,
        false,
        &round_str,
        Rgba::rgb(MUTED),
    );

    painter.fill_rect(15.0, 56.0, STAGE_WIDTH - 30.0, 1.0, Rgba::rgb(0xE1E1E1));
    let skin_hint = if !has_skin {
        "矢量模式"
    } else if options.use_skin {
        "原版贴图"
    } else {
        "矢量回退"
    };
    let footer = format!("WASD + 空格/Q   方向键 + M   {skin_hint}");
    draw_text_centered_fit(
        painter,
        STAGE_WIDTH * 0.5,
        520.0,
        71.0,
        9.8,
        false,
        &footer,
        Rgba::rgb(MUTED),
    );
}

fn draw_multi_hud(
    painter: &mut dyn Painter,
    snapshot: &RenderSnapshot,
    options: &RenderOptions<'_>,
) {
    let tanks = snapshot.tanks();
    let count = tanks.len();
    let margin = 10.0_f32;
    let max_bullets = options.max_bullets.max(1).min(10);

    if count > 8 {
        let cols = 8usize;
        let gap_x = 4.0_f32;
        let card_w = (STAGE_WIDTH - margin * 2.0 - gap_x * (cols - 1) as f32) / cols as f32;
        let card_h = 25.0_f32;
        for (idx, tank) in tanks.iter().enumerate() {
            let row = idx / cols;
            let col = idx % cols;
            let x = margin + col as f32 * (card_w + gap_x);
            let y = 3.0 + row as f32 * (card_h + 3.0);
            let accent = TankColors::player_for_snapshot(tank.id, snapshot, false).turret;
            let bg = if tank.alive { 0xF3F4F6 } else { 0xEAECEF };
            painter.fill_rect(x, y, card_w, card_h, Rgba::rgb(bg));
            painter.fill_rect(x, y, 3.0, card_h, Rgba::rgb(accent));
            let name = options.resolve_name(tank.id, count);
            draw_text_left_fit(
                painter,
                x + 6.0,
                card_w - 26.0,
                y + 15.5,
                9.5,
                true,
                &name,
                Rgba::rgb(if tank.alive { TRACK } else { MUTED }),
            );
            painter.draw_text(
                &tank.score.to_string(),
                x + card_w - 5.0,
                y + 16.5,
                TextStyle {
                    size_px: 11.5,
                    weight_bold: true,
                    color: Rgba::rgb(if tank.alive { TRACK } else { MUTED }),
                    align: TextAlign::Right,
                    baseline: TextBaseline::Alphabetic,
                },
            );
        }
    } else {
        let gap = if count <= 5 { 6.0_f32 } else { 4.0_f32 };
        let card_w = (STAGE_WIDTH - margin * 2.0 - gap * (count.saturating_sub(1) as f32))
            / count.max(1) as f32;
        let compact = count > 5;
        for (idx, tank) in tanks.iter().enumerate() {
            let x = margin + idx as f32 * (card_w + gap);
            let accent = TankColors::player_for_snapshot(tank.id, snapshot, false).turret;
            let bg = if tank.alive { 0xF3F4F6 } else { 0xEAECEF };
            painter.fill_rect(x, 4.0, card_w, 51.0, Rgba::rgb(bg));
            painter.stroke_rect(
                x,
                4.0,
                card_w,
                51.0,
                Rgba::rgb(0xE3E6EC),
                StrokeStyle::solid(0.8),
            );
            painter.fill_rect(x, 4.0, 3.5, 51.0, Rgba::rgb(accent));

            let name = options.resolve_name(tank.id, count);
            let score_str = tank.score.to_string();
            let score_size = if compact { 13.5 } else { 16.5 };
            let score_w = painter.measure_text(&score_str, score_size, true);
            let max_name_w = (card_w - 13.0 - score_w).max(26.0);
            draw_text_left_fit(
                painter,
                x + 6.5,
                max_name_w,
                19.0,
                if compact { 9.8 } else { 11.0 },
                true,
                &name,
                Rgba::rgb(if tank.alive { TRACK } else { MUTED }),
            );
            painter.draw_text(
                &score_str,
                x + card_w - 4.5,
                20.5,
                TextStyle {
                    size_px: score_size,
                    weight_bold: true,
                    color: Rgba::rgb(accent),
                    align: TextAlign::Right,
                    baseline: TextBaseline::Alphabetic,
                },
            );

            draw_ammo_row(
                painter,
                tank.alive,
                tank.weapon,
                tank.live_bullets,
                tank.mines_left,
                equipment_label(snapshot, tank.id),
                max_bullets,
                accent,
                x + 3.5 + (card_w - 3.5) * 0.5,
                card_w - 7.0,
                46.5,
                if compact { 1.85 } else { 2.25 },
                if compact { 4.6 } else { 5.7 },
                if compact { 7.8 } else { 8.6 },
                compact,
            );
        }
    }

    painter.fill_rect(10.0, 58.0, STAGE_WIDTH - 20.0, 1.0, Rgba::rgb(0xE1E1E1));
    let phase_str = format_phase(snapshot, options);
    let footer = if snapshot.team_of(0).is_some() {
        let mut team_ids: Vec<u8> = tanks
            .iter()
            .filter_map(|t| snapshot.team_of(t.id))
            .collect();
        team_ids.sort_unstable();
        team_ids.dedup();
        let summary = team_ids
            .iter()
            .map(|&tid| {
                let team_score = tanks
                    .iter()
                    .filter(|t| snapshot.team_of(t.id) == Some(tid))
                    .map(|t| t.score)
                    .max()
                    .unwrap_or(0);
                format!("{} {team_score}", team_name(tid))
            })
            .collect::<Vec<_>>()
            .join(" · ");
        format!(
            "{summary}   |   {count}P 团队战 · 第 {} 局 · {phase_str}",
            snapshot.round_number()
        )
    } else {
        format!(
            "{count}P 对战 · 第 {} 局 · {phase_str}",
            snapshot.round_number()
        )
    };
    draw_text_centered_fit(
        painter,
        STAGE_WIDTH * 0.5,
        STAGE_WIDTH - 28.0,
        72.0,
        10.2,
        false,
        &footer,
        Rgba::rgb(MUTED),
    );
}

fn team_name(tid: u8) -> &'static str {
    match tid % 8 {
        0 => "红队",
        1 => "蓝队",
        2 => "绿队",
        3 => "黄队",
        4 => "紫队",
        5 => "青队",
        6 => "粉队",
        _ => "碧队",
    }
}

fn format_phase(snapshot: &RenderSnapshot, options: &RenderOptions<'_>) -> String {
    match snapshot.phase() {
        RoundPhase::Playing => "对战中".to_owned(),
        RoundPhase::Aftermath { ticks_left } => {
            let tenths = (u32::from(ticks_left) * 10 + TICK_HZ / 2) / TICK_HZ;
            format!("余震 {}.{} 秒", tenths / 10, tenths % 10)
        }
        RoundPhase::Frozen { .. } => {
            if let Some(winner) = snapshot.tanks().iter().find(|t| t.alive) {
                if let Some(tid) = snapshot.team_of(winner.id) {
                    format!("{} 获胜", team_name(tid))
                } else {
                    format!(
                        "{} 获胜",
                        options.resolve_name(winner.id, snapshot.tanks().len())
                    )
                }
            } else {
                "平局".to_owned()
            }
        }
        RoundPhase::Reset { .. } => "准备下一局".to_owned(),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_ammo_row(
    painter: &mut dyn Painter,
    alive: bool,
    weapon: WeaponKind,
    live_bullets: usize,
    mines_left: u32,
    equipment: &str,
    max_bullets: usize,
    accent: u32,
    center_x: f32,
    max_width: f32,
    baseline_y: f32,
    pip_radius: f32,
    pip_step: f32,
    font_size: f32,
    compact: bool,
) {
    let pip_y = baseline_y - font_size * 0.34;
    let gap = if compact { 2.8 } else { 4.0 };
    match weapon {
        WeaponKind::Bullet => {
            // In 8P compact cards with high `max_bullets` (e.g. 8..10), cap drawn pip circles to 5 so they fit cleanly.
            let total = max_bullets.max(1);
            let live = live_bullets.min(total);
            let remaining = total - live;
            let empty = alive && live >= total;
            let shown_pips = if compact { total.min(5) } else { total.min(6) };
            let shown_rem = if total > shown_pips {
                ((remaining * shown_pips + total - 1) / total).min(shown_pips)
            } else {
                remaining
            };
            let pips_w = (shown_pips - 1) as f32 * pip_step + pip_radius * 2.0;
            let (label, label_rgb) = if !alive {
                ("出局".to_owned(), 0xB83227)
            } else if empty {
                (format!("空仓{equipment}"), 0xD9480F)
            } else if compact {
                (format!("余{remaining}{equipment}"), MUTED)
            } else {
                (format!("余{remaining}/{total}{equipment}"), MUTED)
            };
            let avail_text_w = (max_width - pips_w - gap).max(16.0);
            let measured = painter.measure_text(&label, font_size, false).max(1.0);
            let size = if measured > avail_text_w {
                (font_size * avail_text_w / measured).max(6.2)
            } else {
                font_size
            };
            let text_w = painter.measure_text(&label, size, false);
            let total_w = pips_w + gap + text_w;
            let start_x = center_x - total_w * 0.5;
            for i in 0..shown_pips {
                let px = start_x + pip_radius + i as f32 * pip_step;
                if !alive {
                    painter.fill_circle(px, pip_y, pip_radius, Rgba::rgba(0xE6E9EF, 220));
                    painter.stroke_circle(
                        px,
                        pip_y,
                        pip_radius - 0.15,
                        Rgba::rgba(0xA8B0BC, 210),
                        StrokeStyle::solid(1.0),
                    );
                } else if i < shown_rem {
                    painter.fill_circle(px, pip_y, pip_radius, Rgba::rgb(accent));
                    painter.stroke_circle(
                        px,
                        pip_y,
                        pip_radius,
                        Rgba::rgba(0x1E232B, 65),
                        StrokeStyle::solid(0.65),
                    );
                } else {
                    let ring_rgb = if empty { 0xD9480F } else { accent };
                    painter.fill_circle(
                        px,
                        pip_y,
                        pip_radius,
                        Rgba::rgba(ring_rgb, if empty { 42 } else { 30 }),
                    );
                    painter.stroke_circle(
                        px,
                        pip_y,
                        pip_radius - 0.15,
                        Rgba::rgba(ring_rgb, 240),
                        StrokeStyle::solid(1.1),
                    );
                }
            }
            painter.draw_text(
                &label,
                start_x + pips_w + gap,
                baseline_y,
                TextStyle {
                    size_px: size,
                    weight_bold: false,
                    color: Rgba::rgb(label_rgb),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Alphabetic,
                },
            );
        }
        WeaponKind::Mine => {
            let total = MAX_MINE_PIPS;
            let left = (mines_left as usize).min(total);
            let pips_w = (total - 1) as f32 * pip_step + pip_radius * 2.0;
            let (label, label_rgb) = if !alive {
                ("出局".to_owned(), 0xB83227)
            } else if compact {
                (format!("雷{left}/{total}{equipment}"), MUTED)
            } else {
                (format!("地雷 {left}/{total}{equipment}"), MUTED)
            };
            let avail_text_w = (max_width - pips_w - gap).max(16.0);
            let measured = painter.measure_text(&label, font_size, false).max(1.0);
            let size = if measured > avail_text_w {
                (font_size * avail_text_w / measured).max(6.2)
            } else {
                font_size
            };
            let text_w = painter.measure_text(&label, size, false);
            let total_w = pips_w + gap + text_w;
            let start_x = center_x - total_w * 0.5;
            for i in 0..total {
                let px = start_x + pip_radius + i as f32 * pip_step;
                if !alive {
                    painter.fill_circle(px, pip_y, pip_radius, Rgba::rgba(0xE6E9EF, 220));
                    painter.stroke_circle(
                        px,
                        pip_y,
                        pip_radius - 0.15,
                        Rgba::rgba(0xA8B0BC, 210),
                        StrokeStyle::solid(1.0),
                    );
                } else if i < left {
                    painter.fill_circle(px, pip_y, pip_radius, Rgba::rgb(accent));
                    painter.stroke_circle(
                        px,
                        pip_y,
                        pip_radius,
                        Rgba::rgba(0x1E232B, 65),
                        StrokeStyle::solid(0.65),
                    );
                } else {
                    painter.fill_circle(px, pip_y, pip_radius, Rgba::rgba(accent, 30));
                    painter.stroke_circle(
                        px,
                        pip_y,
                        pip_radius - 0.15,
                        Rgba::rgba(accent, 235),
                        StrokeStyle::solid(1.1),
                    );
                }
            }
            painter.draw_text(
                &label,
                start_x + pips_w + gap,
                baseline_y,
                TextStyle {
                    size_px: size,
                    weight_bold: false,
                    color: Rgba::rgb(label_rgb),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Alphabetic,
                },
            );
        }
        _ => {
            let pips_w = pip_radius * 2.0;
            let (label, label_rgb) = if !alive {
                (format!("{} 出局", weapon.name()), 0xB83227)
            } else if compact {
                (format!("{}{equipment}", weapon.name()), MUTED)
            } else if live_bullets > 0 {
                (format!("{} 飞行中{equipment}", weapon.name()), MUTED)
            } else {
                (format!("{} 就绪{equipment}", weapon.name()), MUTED)
            };
            let avail_text_w = (max_width - pips_w - gap).max(18.0);
            let measured = painter.measure_text(&label, font_size, false).max(1.0);
            let size = if measured > avail_text_w {
                (font_size * avail_text_w / measured).max(6.2)
            } else {
                font_size
            };
            let text_w = painter.measure_text(&label, size, false);
            let total_w = pips_w + gap + text_w;
            let start_x = center_x - total_w * 0.5;
            let px = start_x + pip_radius;
            if !alive {
                painter.fill_circle(px, pip_y, pip_radius, Rgba::rgba(0xE6E9EF, 220));
                painter.stroke_circle(
                    px,
                    pip_y,
                    pip_radius - 0.15,
                    Rgba::rgba(0xA8B0BC, 210),
                    StrokeStyle::solid(1.0),
                );
            } else if live_bullets == 0 {
                painter.fill_circle(px, pip_y, pip_radius + 1.0, Rgba::rgba(accent, 70));
                painter.fill_circle(px, pip_y, pip_radius, Rgba::rgb(accent));
            } else {
                painter.fill_circle(px, pip_y, pip_radius, Rgba::rgba(accent, 42));
                painter.stroke_circle(
                    px,
                    pip_y,
                    pip_radius - 0.15,
                    Rgba::rgba(accent, 240),
                    StrokeStyle::solid(1.15),
                );
            }
            painter.draw_text(
                &label,
                start_x + pips_w + gap,
                baseline_y,
                TextStyle {
                    size_px: size,
                    weight_bold: false,
                    color: Rgba::rgb(label_rgb),
                    align: TextAlign::Left,
                    baseline: TextBaseline::Alphabetic,
                },
            );
        }
    }
}

fn draw_score_tank(painter: &mut dyn Painter, x: f32, y: f32, facing: f32, accent: u32) {
    let map_pt = |lx: f32, ly: f32| (x + lx * 1.1 * facing, y + ly);
    let track_pts = [
        map_pt(-25.0, -1.0),
        map_pt(23.0, -1.0),
        map_pt(27.0, 4.0),
        map_pt(21.0, 11.0),
        map_pt(-19.0, 11.0),
        map_pt(-26.0, 5.0),
    ];
    painter.fill_polygon(&track_pts, Rgba::rgb(0x222831));
    for wheel_x in [-17.0, -8.0, 1.0, 10.0, 19.0] {
        let (wx, wy) = map_pt(wheel_x, 5.0);
        painter.fill_circle(wx, wy, 2.8, Rgba::rgb(0xA5ABB6));
    }
    let hull_pts = [
        map_pt(-26.0, -3.0),
        map_pt(-19.0, -9.0),
        map_pt(-11.0, -9.0),
        map_pt(-6.0, -15.0),
        map_pt(9.0, -15.0),
        map_pt(14.0, -9.0),
        map_pt(23.0, -8.0),
        map_pt(28.0, -3.0),
        map_pt(23.0, 0.0),
        map_pt(-23.0, 0.0),
    ];
    painter.fill_polygon(&hull_pts, Rgba::rgb(accent));
    let barrel_pts = [
        map_pt(10.0, -14.0),
        map_pt(28.0, -14.0),
        map_pt(28.0, -10.0),
        map_pt(10.0, -10.0),
    ];
    painter.fill_polygon(&barrel_pts, Rgba::rgb(0x303640));
    let stripe_pts = [
        map_pt(-15.0, -6.0),
        map_pt(16.0, -6.0),
        map_pt(16.0, -5.0),
        map_pt(-15.0, -5.0),
    ];
    painter.fill_polygon(&stripe_pts, Rgba::rgb(0xF0F1F3));
}

fn draw_score_smoke(painter: &mut dyn Painter, x: f32, age: u64) {
    let t = age as f32 / SCORE_SMOKE_TICKS as f32;
    let fade = (1.0 - t).powi(2);
    for (dx, dy, size, gray, alpha) in [
        (-12.0, 4.0, 8.0, 0x777777, 130.0),
        (-8.0, -4.0, 9.5, 0x686868, 140.0),
        (2.0, 6.0, 9.0, 0x838383, 132.0),
        (10.0, -6.0, 8.5, 0x737373, 132.0),
        (14.0, 4.0, 7.0, 0x989898, 118.0),
        (1.5, -11.0, 6.5, 0x888888, 116.0),
    ] {
        let cx = x + dx * (1.0 + 0.45 * t);
        let cy = 30.0 + dy - 7.0 * t;
        let r = size * (1.0 + 0.45 * t);
        let a = (alpha * fade).round() as u8;
        if a <= 2 {
            continue;
        }
        painter.fill_circle(cx, cy, r, Rgba::rgba(gray, a / 2));
        painter.fill_circle(cx, cy, r * 0.62, Rgba::rgba(gray, a));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_text_centered_fit(
    painter: &mut dyn Painter,
    center_x: f32,
    max_width: f32,
    baseline_y: f32,
    size_px: f32,
    bold: bool,
    text: &str,
    color: Rgba,
) {
    let measured = painter.measure_text(text, size_px, bold).max(1.0);
    let size = if measured > max_width {
        (size_px * max_width / measured).max(6.5)
    } else {
        size_px
    };
    painter.draw_text(
        text,
        center_x,
        baseline_y,
        TextStyle {
            size_px: size,
            weight_bold: bold,
            color,
            align: TextAlign::Center,
            baseline: TextBaseline::Alphabetic,
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_text_left_fit(
    painter: &mut dyn Painter,
    x: f32,
    max_width: f32,
    baseline_y: f32,
    size_px: f32,
    bold: bool,
    text: &str,
    color: Rgba,
) {
    let measured = painter.measure_text(text, size_px, bold).max(1.0);
    let size = if measured > max_width {
        (size_px * max_width / measured).max(6.2)
    } else {
        size_px
    };
    painter.draw_text(
        text,
        x,
        baseline_y,
        TextStyle {
            size_px: size,
            weight_bold: bold,
            color,
            align: TextAlign::Left,
            baseline: TextBaseline::Alphabetic,
        },
    );
}
