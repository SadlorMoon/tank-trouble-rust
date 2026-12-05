use std::{collections::HashMap, env, fs, io, path::PathBuf};

use tank_ai::LaikaStatus;
use tank_core::config::{HEIGHTTOBOTTOM, TICK_HZ};
use tank_core::{EquipmentSnapshot, Point, RenderSnapshot, RoundPhase, WeaponKind};
use tiny_skia::{
    FillRule, GradientStop, Paint, Path, PathBuilder, Pixmap, Point as SkPoint, RadialGradient,
    SpreadMode, Transform,
};
use ttf_parser::{Face, OutlineBuilder};

use super::{color, paint, pixmap, Canvas, TankColors, ARENA, MUTED, PAGE, TRACK, WIDTH};
use crate::assets::Skin;

const PLAYER_NAMES: [&str; 3] = ["玩家 1", "玩家 2", "玩家 3"];
const DEFAULT_MAX_BULLETS: usize = 5;
const MAX_MINE_PIPS: usize = 3;
const AI_NAME: &str = "Laika AI";
const LOCAL_MODE: &str = "2P 本地对战";
const THREE_PLAYER_MODE: &str = "3P 本地对战";
const AI_MODE: &str = "1P 对战 AI";
const AI_ACTIONS: [&str; 8] = [
    "待命", "追击", "拾取", "撤退", "规避", "脱困", "瞄准", "开火",
];
const P1_CONTROLS: &str = "WASD + 空格 / Q";
const P2_CONTROLS: &str = "   方向键 + M";
const P3_CONTROLS: &str = "   IJKL + O";
const PROBE_CONTROL: &str = "P / Tab 探针";
const MODE_CONTROL: &str = "N 模式";
const OTHER_CONTROLS: &str = "   R 重开";
const SCORE_SMOKE_TICKS: u64 = 12;
const EXIT: &str = "   Esc 退出";
const SPRITES: &str = "   V 原版贴图";
const VECTORS: &str = "   V 矢量";
const SANDBOX: &str =
    "1 普通弹  2 激光  3 破片  4 加特林  5 追踪  6 遥控  7 死光  8 地雷    9 蛮牛  0 护盾  C 刷箱";

#[derive(Default)]
pub(super) struct HudCache {
    pixmap: Option<Pixmap>,
    state: Option<HudState>,
    transform: Option<Transform>,
    glyphs: HashMap<char, Glyph>,
    smoke_start: [Option<u64>; 3],
    smoke_age: [Option<u64>; 3],
    #[cfg(test)]
    pub(super) redraws: usize,
}

impl HudCache {
    pub(super) fn new() -> io::Result<Self> {
        let mut paths = Vec::new();
        if let Some(windows) = env::var_os("WINDIR") {
            let fonts = PathBuf::from(windows).join("Fonts");
            paths.extend(
                ["msyh.ttc", "msyh.ttf", "simhei.ttf", "simsun.ttc"].map(|file| fonts.join(file)),
            );
        }
        paths.extend([
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
            PathBuf::from("/System/Library/Fonts/PingFang.ttc"),
        ]);
        let glyphs = paths
            .into_iter()
            .find_map(|path| {
                let data = fs::read(path).ok()?;
                let face = Face::parse(&data, 0).ok()?;
                load_glyphs(&face)
            })
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "找不到包含 HUD 字形的系统字体")
            })?;
        Ok(Self {
            glyphs,
            ..Self::default()
        })
    }

    pub(super) fn composite(
        &mut self,
        scene: &mut Pixmap,
        stage: Transform,
        state: HudState,
        _skin: Option<&Skin>,
    ) -> io::Result<()> {
        let y = (stage.ty + ARENA * stage.sy).round() as u32;
        let bottom = ((stage.ty + (ARENA + HEIGHTTOBOTTOM as f32) * stage.sy).round() as u32)
            .min(scene.height());
        if y >= bottom {
            return Ok(());
        }
        let width = scene.width();
        let height = bottom - y;
        let transform = Transform::from_row(stage.sx, 0.0, 0.0, stage.sy, stage.tx, 0.0);
        let smoke_age = self.advance_score_smoke(&state);
        let needs_redraw = self.transform != Some(transform)
            || self.state.as_ref().map(|previous| &previous.content) != Some(&state.content)
            || self.smoke_age != smoke_age
            || self
                .pixmap
                .as_ref()
                .is_none_or(|p| p.width() != width || p.height() != height);
        let hud = pixmap(&mut self.pixmap, width, height)?;
        if needs_redraw {
            hud.fill(color(PAGE, 255));
            Canvas {
                scene: hud,
                transform,
            }
            .draw_hud(&self.glyphs, &state.content, smoke_age);
            self.smoke_age = smoke_age;
            self.transform = Some(transform);
            #[cfg(test)]
            {
                self.redraws += 1;
            }
        }
        self.state = Some(state);
        let offset = y as usize * width as usize * 4;
        scene.data_mut()[offset..offset + hud.data().len()].copy_from_slice(hud.data());
        Ok(())
    }

    fn advance_score_smoke(&mut self, state: &HudState) -> [Option<u64>; 3] {
        let Some(previous) = &self.state else {
            return [None; 3];
        };
        if state.tick < previous.tick
            || state.content.laika.is_some() != previous.content.laika.is_some()
        {
            self.smoke_start = [None; 3];
            return [None; 3];
        }
        std::array::from_fn(|id| {
            let start = &mut self.smoke_start[id];
            match (&previous.content.players[id], &state.content.players[id]) {
                (Some(old), Some(new)) if new.score > old.score => *start = Some(state.tick),
                (Some(old), Some(new)) if new.score == old.score => {
                    if previous.content.round != state.content.round {
                        *start = None;
                    }
                }
                _ => *start = None,
            }
            let age = state.tick - (*start)?;
            if age < SCORE_SMOKE_TICKS {
                Some(age)
            } else {
                *start = None;
                None
            }
        })
    }

    #[cfg(all(test, target_os = "windows"))]
    pub(super) fn glyph_outline(&self, ch: char) -> Option<&Path> {
        self.glyphs.get(&ch)?.outline.as_ref()
    }
}

pub(super) struct HudState {
    tick: u64,
    content: HudContent,
}

#[derive(Clone, PartialEq, Eq)]
struct HudTeamSummary {
    team_id: u8,
    score: u64,
    alive: usize,
    total: usize,
    live_bullets: usize,
}

#[derive(PartialEq, Eq)]
struct HudContent {
    players: [Option<Player>; 3],
    multi_players: Vec<Player>,
    team_summaries: Vec<HudTeamSummary>,
    max_bullets: usize,
    is_3v3: bool,
    is_2v2: bool,
    laika: Option<LaikaStatus>,
    round: u64,
    phase: Phase,
    show_probes: bool,
    skin: Option<bool>,
}

#[derive(Clone, PartialEq, Eq)]
struct Player {
    id: usize,
    score: u64,
    weapon: WeaponKind,
    live_bullets: usize,
    mines_left: u32,
    alive: bool,
    equipment: &'static str,
    team: Option<u8>,
}

#[derive(PartialEq, Eq)]
enum Phase {
    Playing,
    Aftermath(u32),
    Winner(usize),
    Draw,
    Reset,
}

impl HudState {
    pub(super) fn new(
        snapshot: &RenderSnapshot,
        show_probes: bool,
        laika: Option<LaikaStatus>,
        skin: Option<bool>,
    ) -> Self {
        let mut players = [None, None, None];
        let mut multi_players = Vec::new();
        let mut team_summaries = Vec::new();
        let count = snapshot.tanks().len();
        let is_classic_3v3 = count == 6
            && (0..3).all(|i| snapshot.team_of(i) == Some(0))
            && (3..6).all(|i| snapshot.team_of(i) == Some(1));
        let is_3v3 = is_classic_3v3;
        let is_2v2 = snapshot.is_team_2v2();
        let has_teams = snapshot.team_of(0).is_some();
        let is_multi_team = has_teams && count > 4 && !is_3v3;
        let is_multi = count > 3 && !is_3v3 && !is_multi_team;
        if is_3v3 {
            let red_alive = snapshot
                .tanks()
                .iter()
                .filter(|t| t.id < 3 && t.alive)
                .count();
            let blue_alive = snapshot
                .tanks()
                .iter()
                .filter(|t| t.id >= 3 && t.alive)
                .count();
            if let Some(red0) = snapshot.tanks().first() {
                players[0] = Some(Player {
                    id: 0,
                    score: red0.score,
                    weapon: red0.weapon,
                    live_bullets: snapshot
                        .tanks()
                        .iter()
                        .filter(|t| t.id < 3)
                        .map(|t| t.live_bullets)
                        .sum(),
                    mines_left: red0.mines_left,
                    alive: red_alive > 0,
                    equipment: match red_alive {
                        3 => "  红3存活",
                        2 => "  红2存活",
                        1 => "  红1存活",
                        _ => "  全灭",
                    },
                    team: Some(0),
                });
            }
            if let Some(blue0) = snapshot.tanks().get(3) {
                players[1] = Some(Player {
                    id: 1,
                    score: blue0.score,
                    weapon: blue0.weapon,
                    live_bullets: snapshot
                        .tanks()
                        .iter()
                        .filter(|t| t.id >= 3)
                        .map(|t| t.live_bullets)
                        .sum(),
                    mines_left: blue0.mines_left,
                    alive: blue_alive > 0,
                    equipment: match blue_alive {
                        3 => "  蓝3存活",
                        2 => "  蓝2存活",
                        1 => "  蓝1存活",
                        _ => "  全灭",
                    },
                    team: Some(1),
                });
            }
        } else if is_multi_team {
            let mut team_ids: Vec<u8> = snapshot
                .tanks()
                .iter()
                .filter_map(|t| snapshot.team_of(t.id))
                .collect();
            team_ids.sort_unstable();
            team_ids.dedup();
            for tid in team_ids {
                let members: Vec<_> = snapshot
                    .tanks()
                    .iter()
                    .filter(|t| snapshot.team_of(t.id) == Some(tid))
                    .collect();
                let score = members.iter().map(|t| t.score).max().unwrap_or(0);
                let alive = members.iter().filter(|t| t.alive).count();
                let live_bullets = members.iter().map(|t| t.live_bullets).sum();
                team_summaries.push(HudTeamSummary {
                    team_id: tid,
                    score,
                    alive,
                    total: members.len(),
                    live_bullets,
                });
            }
        } else if is_multi {
            multi_players = snapshot
                .tanks()
                .iter()
                .map(|tank| Player {
                    id: tank.id,
                    score: tank.score,
                    weapon: tank.weapon,
                    live_bullets: tank.live_bullets,
                    mines_left: tank.mines_left,
                    alive: tank.alive,
                    equipment: "",
                    team: snapshot.team_of(tank.id),
                })
                .collect();
            for equipment in snapshot.equipment() {
                let (id, label) = match equipment {
                    EquipmentSnapshot::ElToro { owner, .. } => (*owner, " 蛮牛"),
                    EquipmentSnapshot::Shield { owner, .. } => (*owner, " 护盾"),
                };
                if let Some(player) = multi_players.iter_mut().find(|p| p.id == id) {
                    player.equipment = label;
                }
            }
        } else {
            for tank in snapshot.tanks() {
                if let Some(slot) = players.get_mut(tank.id) {
                    *slot = Some(Player {
                        id: tank.id,
                        score: tank.score,
                        weapon: tank.weapon,
                        live_bullets: tank.live_bullets,
                        mines_left: tank.mines_left,
                        alive: tank.alive,
                        equipment: "",
                        team: snapshot.team_of(tank.id),
                    });
                }
            }
            for equipment in snapshot.equipment() {
                let (id, label) = match equipment {
                    EquipmentSnapshot::ElToro { owner, .. } => (*owner, " 蛮牛"),
                    EquipmentSnapshot::Shield { owner, .. } => (*owner, " 护盾"),
                };
                if let Some(Some(player)) = players.get_mut(id) {
                    player.equipment = label;
                }
            }
        }
        let phase = match snapshot.phase() {
            RoundPhase::Playing => Phase::Playing,
            RoundPhase::Aftermath { ticks_left } => {
                Phase::Aftermath((u32::from(ticks_left) * 10 + TICK_HZ / 2) / TICK_HZ)
            }
            RoundPhase::Frozen { .. } => snapshot
                .tanks()
                .iter()
                .find(|tank| tank.alive)
                .map_or(Phase::Draw, |tank| {
                    Phase::Winner(if is_3v3 {
                        usize::from(tank.id >= 3)
                    } else if is_multi_team {
                        usize::from(snapshot.team_of(tank.id).unwrap_or(0))
                    } else {
                        tank.id
                    })
                }),
            RoundPhase::Reset { .. } => Phase::Reset,
        };
        Self {
            tick: snapshot.tick(),
            content: HudContent {
                players,
                multi_players,
                team_summaries,
                max_bullets: DEFAULT_MAX_BULLETS,
                is_3v3,
                is_2v2,
                laika,
                round: snapshot.round_number(),
                phase,
                show_probes,
                skin,
            },
        }
    }
}

impl HudContent {
    fn player_name(&self, id: usize) -> String {
        if self.is_3v3 {
            if id == 0 {
                "红队 Laika x3".to_owned()
            } else {
                "蓝队 Laika x3".to_owned()
            }
        } else if !self.multi_players.is_empty() {
            format!("P{}", id + 1)
        } else if id == 1 && self.laika.is_some() {
            AI_NAME.to_owned()
        } else {
            PLAYER_NAMES.get(id).copied().unwrap_or("玩家 1").to_owned()
        }
    }
}

impl Canvas<'_> {
    fn draw_hud(
        &mut self,
        glyphs: &HashMap<char, Glyph>,
        state: &HudContent,
        smoke_age: [Option<u64>; 3],
    ) {
        self.rectangle(0.0, 0.0, WIDTH as f32, 1.0, 0xC0C0C0);
        if !state.team_summaries.is_empty() {
            self.draw_team_summary_hud(glyphs, state);
            return;
        }
        if !state.multi_players.is_empty() {
            self.draw_multi_player_hud(glyphs, state);
            return;
        }
        let three_players = state.players[2].is_some();
        let card_width = 160.0;
        let player_x = if three_players {
            [15.0, 185.0, 355.0]
        } else {
            [15.0, WIDTH as f32 - 15.0 - card_width, 0.0]
        };
        for (id, player) in state.players.iter().enumerate() {
            let Some(player) = player else { continue };
            let x = player_x[id];
            let ai = !state.is_3v3 && id == 1 && state.laika.is_some();
            let right = id == if three_players { 2 } else { 1 };
            let facing = if right { -1.0 } else { 1.0 };
            let portrait_x = if right {
                x + card_width - 34.0
            } else {
                x + 34.0
            };
            let score_x = portrait_x + 67.0 * facing;
            let accent = if state.is_3v3 {
                if id == 0 { 0xE61919 } else { 0x1A53FF }
            } else if ai {
                0x343B48
            } else {
                TankColors::player(id, false).turret
            };
            self.rectangle(x, 4.0, card_width, 51.0, 0xF3F4F6);
            let outer_edge = if right { x + card_width - 3.0 } else { x };
            self.rectangle(outer_edge, 4.0, 3.0, 51.0, accent);

            let name = state.player_name(id);
            self.draw_score_tank(portrait_x, if ai { 33.0 } else { 39.0 }, facing, accent);
            if ai {
                let name_x = portrait_x - text_width(glyphs, &name) * 5.0;
                self.text(glyphs, (name_x + 0.65, 53.5), 10.0, &name, 0xC0C3CA);
                self.text(glyphs, (name_x, 52.5), 10.0, &name, TRACK);
            } else {
                let name_x = if right {
                    portrait_x - text_width(glyphs, &name) * 6.5
                } else {
                    x + 36.0
                };
                self.text(glyphs, (name_x, 18.0), 13.0, &name, TRACK);
            }

            if let Some(age) = smoke_age[id] {
                self.draw_score_smoke(score_x, age);
            }
            self.centered_text(
                glyphs,
                (score_x, 68.0),
                40.0,
                28.0,
                &player.score.to_string(),
                TRACK,
            );

            if state.is_3v3 {
                let details = format!("活弹 {}{}", player.live_bullets, player.equipment);
                self.centered_text(glyphs, (score_x, 74.0), 51.0, 9.5, &details, MUTED);
            } else {
                self.draw_ammo_row(
                    glyphs,
                    player,
                    state.max_bullets,
                    accent,
                    score_x,
                    74.0,
                    51.0,
                    2.35,
                    6.0,
                    8.8,
                    false,
                );
            }
        }

        let status_slot = if three_players {
            (602.5, 149.0)
        } else {
            (WIDTH as f32 / 2.0, 250.0)
        };
        let mode = if let Some(status) = state.laika {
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
            format!("{AI_MODE} · {action}")
        } else if three_players {
            THREE_PLAYER_MODE.to_owned()
        } else {
            LOCAL_MODE.to_owned()
        };
        self.centered_text(glyphs, status_slot, 22.0, 14.0, &mode, TRACK);
        let phase = match state.phase {
            Phase::Playing => "对战中".to_string(),
            Phase::Aftermath(tenths) => format!("余震 {}.{} 秒", tenths / 10, tenths % 10),
            Phase::Winner(id) => format!("{} 获胜", state.player_name(id)),
            Phase::Draw => "平局".to_string(),
            Phase::Reset => "准备下一局".to_string(),
        };
        let round = format!("第 {} 局 · {phase}", state.round);
        self.centered_text(glyphs, status_slot, 44.0, 12.0, &round, MUTED);

        self.rectangle(15.0, 56.0, (WIDTH - 30) as f32, 1.0, 0xE1E1E1);
        let p2 = if state.laika.is_none() {
            P2_CONTROLS
        } else {
            ""
        };
        let p3 = if three_players { P3_CONTROLS } else { "" };
        let probes = if state.show_probes {
            "显示"
        } else {
            "隐藏"
        };
        let skin = match state.skin {
            Some(true) => SPRITES,
            Some(false) => VECTORS,
            None => "",
        };
        let controls = format!("{P1_CONTROLS}{p2}{p3}{OTHER_CONTROLS}{skin}{EXIT}");
        let probe = format!("{PROBE_CONTROL}{probes}");
        self.hud_key_hint(glyphs, 15.0, &probe);
        let mode_width = text_width(glyphs, MODE_CONTROL) * 9.0 + 12.0;
        self.hud_key_hint(glyphs, WIDTH as f32 - 15.0 - mode_width, MODE_CONTROL);
        self.centered_text(
            glyphs,
            (WIDTH as f32 / 2.0, 440.0),
            67.0,
            10.0,
            &controls,
            MUTED,
        );
        self.centered_text(
            glyphs,
            (WIDTH as f32 / 2.0, 640.0),
            78.0,
            10.0,
            SANDBOX,
            MUTED,
        );
    }

    fn draw_team_summary_hud(&mut self, glyphs: &HashMap<char, Glyph>, state: &HudContent) {
        let teams = &state.team_summaries;
        let count = teams.len().max(1);
        let margin = 12.0_f32;
        let gap = 8.0_f32;
        let card_w = (WIDTH as f32 - margin * 2.0 - gap * (count - 1) as f32) / count as f32;
        let team_name = |tid: u8| match tid % 4 {
            0 => "红队",
            1 => "蓝队",
            2 => "绿队",
            _ => "黄队",
        };
        for (idx, team) in teams.iter().enumerate() {
            let x = margin + idx as f32 * (card_w + gap);
            let accent = TankColors::for_team(team.team_id).turret;
            let bg = if team.alive > 0 { 0xF3F4F6 } else { 0xEAECEF };
            self.rectangle(x, 4.0, card_w, 51.0, bg);
            self.rectangle(x, 4.0, 4.0, 51.0, accent);

            let label = format!("{} ({}/{}活)", team_name(team.team_id), team.alive, team.total);
            self.text(
                glyphs,
                (x + 10.0, 21.0),
                12.5,
                &label,
                if team.alive > 0 { TRACK } else { MUTED },
            );
            let score_str = team.score.to_string();
            let score_w = text_width(glyphs, &score_str) * 22.0;
            self.text(
                glyphs,
                (x + card_w - 10.0 - score_w, 34.0),
                22.0,
                &score_str,
                accent,
            );
            let detail = if team.alive == 0 {
                "全灭".to_string()
            } else {
                format!("活弹 {}", team.live_bullets)
            };
            self.text(glyphs, (x + 10.0, 45.0), 10.0, &detail, MUTED);
        }

        self.rectangle(15.0, 58.0, (WIDTH - 30) as f32, 1.0, 0xE1E1E1);
        let phase = match state.phase {
            Phase::Playing => "对战中".to_string(),
            Phase::Aftermath(tenths) => format!("余震 {}.{} 秒", tenths / 10, tenths % 10),
            Phase::Winner(tid) => format!("{} 获胜", team_name(tid as u8)),
            Phase::Draw => "平局".to_string(),
            Phase::Reset => "准备下一局".to_string(),
        };
        let total_tanks: usize = teams.iter().map(|t| t.total).sum();
        let footer = format!("{total_tanks}P 团队战 · 第 {} 局 · {phase}", state.round);
        self.centered_text(glyphs, (WIDTH as f32 / 2.0, 440.0), 72.0, 10.5, &footer, MUTED);
    }

    fn draw_multi_player_hud(&mut self, glyphs: &HashMap<char, Glyph>, state: &HudContent) {
        let count = state.multi_players.len();
        let margin = 10.0_f32;
        if count > 8 {
            // 9..=16 FFA: clean 2-row compact scoreboard (up to 8 cards per row)
            let cols = 8usize;
            let gap_x = 4.0_f32;
            let card_w = (WIDTH as f32 - margin * 2.0 - gap_x * (cols - 1) as f32) / cols as f32;
            let card_h = 25.0_f32;
            for (idx, player) in state.multi_players.iter().enumerate() {
                let row = idx / cols;
                let col = idx % cols;
                let x = margin + col as f32 * (card_w + gap_x);
                let y = 3.0 + row as f32 * (card_h + 3.0);
                let accent = player
                    .team
                    .map_or_else(|| TankColors::player(player.id, false).turret, |t| {
                        TankColors::for_team(t).turret
                    });
                let bg = if player.alive { 0xF3F4F6 } else { 0xEAECEF };
                self.rectangle(x, y, card_w, card_h, bg);
                self.rectangle(x, y, 3.0, card_h, accent);
                let name = state.player_name(player.id);
                self.text(
                    glyphs,
                    (x + 6.0, y + 15.5),
                    9.5,
                    &name,
                    if player.alive { TRACK } else { MUTED },
                );
                let score_str = player.score.to_string();
                let score_w = text_width(glyphs, &score_str) * 11.5;
                self.text(
                    glyphs,
                    (x + card_w - 5.0 - score_w, y + 16.5),
                    11.5,
                    &score_str,
                    if player.alive { TRACK } else { MUTED },
                );
            }
        } else {
            let gap = if count <= 5 { 6.0_f32 } else { 4.0_f32 };
            let card_w = (WIDTH as f32 - margin * 2.0 - gap * (count.saturating_sub(1) as f32))
                / count.max(1) as f32;
            let compact = count > 5;
            for (idx, player) in state.multi_players.iter().enumerate() {
                let x = margin + idx as f32 * (card_w + gap);
                let accent = if state.is_2v2 {
                    TankColors::player_for_mode(player.id, count, true, false).turret
                } else if let Some(t) = player.team {
                    TankColors::for_team(t).turret
                } else {
                    TankColors::player_for_mode(player.id, count, false, false).turret
                };
                let bg = if player.alive { 0xF3F4F6 } else { 0xEAECEF };
                self.rectangle(x, 4.0, card_w, 51.0, bg);
                self.rectangle(x, 4.0, 3.0, 51.0, accent);

                let name = state.player_name(player.id);
                let name_size = if compact { 9.5 } else { 11.0 };
                self.text(
                    glyphs,
                    (x + 7.0, 17.5),
                    name_size,
                    &name,
                    if player.alive { TRACK } else { MUTED },
                );

                let score_str = player.score.to_string();
                let score_size = if compact { 14.0 } else { 18.0 };
                let score_w = text_width(glyphs, &score_str) * score_size;
                self.text(
                    glyphs,
                    (x + card_w - 6.0 - score_w, 21.0),
                    score_size,
                    &score_str,
                    TRACK,
                );

                self.draw_ammo_row(
                    glyphs,
                    player,
                    state.max_bullets,
                    accent,
                    x + 3.0 + (card_w - 3.0) / 2.0,
                    card_w - 8.0,
                    46.5,
                    if compact { 1.9 } else { 2.3 },
                    if compact { 4.9 } else { 5.9 },
                    if compact { 7.8 } else { 8.6 },
                    compact,
                );
            }
        }

        self.rectangle(15.0, 58.0, (WIDTH - 30) as f32, 1.0, 0xE1E1E1);
        let phase = match state.phase {
            Phase::Playing => "对战中".to_string(),
            Phase::Aftermath(tenths) => format!("余震 {}.{} 秒", tenths / 10, tenths % 10),
            Phase::Winner(id) => format!("{} 获胜", state.player_name(id)),
            Phase::Draw => "平局".to_string(),
            Phase::Reset => "准备下一局".to_string(),
        };
        let footer = format!("{count}P 对战 · 第 {} 局 · {phase}", state.round);
        self.centered_text(glyphs, (WIDTH as f32 / 2.0, 440.0), 72.0, 10.5, &footer, MUTED);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_ammo_row(
        &mut self,
        glyphs: &HashMap<char, Glyph>,
        player: &Player,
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
        let gap = if compact { 3.0 } else { 4.0 };
        match player.weapon {
            WeaponKind::Bullet => {
                let total = max_bullets.max(1);
                let live = player.live_bullets.min(total);
                let remaining = total - live;
                let empty = player.alive && live >= total;
                let pips_w = (total - 1) as f32 * pip_step + pip_radius * 2.0;
                let (label, label_rgb) = if !player.alive {
                    ("出局".to_owned(), 0xB83227)
                } else if empty {
                    (format!("空仓{}", player.equipment), 0xD9480F)
                } else if compact {
                    (format!("余{remaining}{}", player.equipment), MUTED)
                } else {
                    (format!("余{remaining}/{total}{}", player.equipment), MUTED)
                };
                let raw_tw = text_width(glyphs, &label).max(0.01);
                let size = font_size.min((max_width - pips_w - gap).max(12.0) / raw_tw);
                let total_w = pips_w + gap + raw_tw * size;
                let start_x = center_x - total_w / 2.0;
                for i in 0..total {
                    let pt = Point::new(
                        f64::from(start_x + pip_radius + i as f32 * pip_step),
                        f64::from(pip_y),
                    );
                    if !player.alive {
                        self.circle(pt, f64::from(pip_radius), 0xE6E9EF, 220);
                        self.ring(pt, f64::from(pip_radius - 0.15), 0xA8B0BC, 210, 1.0);
                    } else if i < remaining {
                        self.circle(pt, f64::from(pip_radius), accent, 255);
                        self.ring(pt, f64::from(pip_radius), 0x1E232B, 65, 0.65);
                    } else {
                        let ring_rgb = if empty { 0xD9480F } else { accent };
                        self.circle(pt, f64::from(pip_radius), ring_rgb, if empty { 42 } else { 30 });
                        self.ring(pt, f64::from(pip_radius - 0.15), ring_rgb, 240, 1.15);
                    }
                }
                self.text(
                    glyphs,
                    (start_x + pips_w + gap, baseline_y),
                    size,
                    &label,
                    label_rgb,
                );
            }
            WeaponKind::Mine => {
                let total = MAX_MINE_PIPS;
                let left = (player.mines_left as usize).min(total);
                let pips_w = (total - 1) as f32 * pip_step + pip_radius * 2.0;
                let (label, label_rgb) = if !player.alive {
                    ("出局".to_owned(), 0xB83227)
                } else {
                    (format!("地雷 {left}/{total}{}", player.equipment), MUTED)
                };
                let raw_tw = text_width(glyphs, &label).max(0.01);
                let size = font_size.min((max_width - pips_w - gap).max(12.0) / raw_tw);
                let total_w = pips_w + gap + raw_tw * size;
                let start_x = center_x - total_w / 2.0;
                for i in 0..total {
                    let pt = Point::new(
                        f64::from(start_x + pip_radius + i as f32 * pip_step),
                        f64::from(pip_y),
                    );
                    if !player.alive {
                        self.circle(pt, f64::from(pip_radius), 0xE6E9EF, 220);
                        self.ring(pt, f64::from(pip_radius - 0.15), 0xA8B0BC, 210, 1.0);
                    } else if i < left {
                        self.circle(pt, f64::from(pip_radius), accent, 255);
                        self.ring(pt, f64::from(pip_radius), 0x1E232B, 65, 0.65);
                    } else {
                        self.circle(pt, f64::from(pip_radius), accent, 30);
                        self.ring(pt, f64::from(pip_radius - 0.15), accent, 235, 1.15);
                    }
                }
                self.text(
                    glyphs,
                    (start_x + pips_w + gap, baseline_y),
                    size,
                    &label,
                    label_rgb,
                );
            }
            _ => {
                let pips_w = pip_radius * 2.0;
                let (label, label_rgb) = if !player.alive {
                    (format!("{} 出局", player.weapon.name()), 0xB83227)
                } else if player.live_bullets > 0 {
                    (
                        format!("{} 飞行中{}", player.weapon.name(), player.equipment),
                        MUTED,
                    )
                } else {
                    (
                        format!("{} 就绪{}", player.weapon.name(), player.equipment),
                        MUTED,
                    )
                };
                let raw_tw = text_width(glyphs, &label).max(0.01);
                let size = font_size.min((max_width - pips_w - gap).max(12.0) / raw_tw);
                let total_w = pips_w + gap + raw_tw * size;
                let start_x = center_x - total_w / 2.0;
                let pt = Point::new(f64::from(start_x + pip_radius), f64::from(pip_y));
                if !player.alive {
                    self.circle(pt, f64::from(pip_radius), 0xE6E9EF, 220);
                    self.ring(pt, f64::from(pip_radius - 0.15), 0xA8B0BC, 210, 1.0);
                } else if player.live_bullets == 0 {
                    self.circle(pt, f64::from(pip_radius + 1.0), accent, 70);
                    self.circle(pt, f64::from(pip_radius), accent, 255);
                } else {
                    self.circle(pt, f64::from(pip_radius), accent, 34);
                    self.ring(pt, f64::from(pip_radius - 0.15), accent, 240, 1.15);
                }
                self.text(
                    glyphs,
                    (start_x + pips_w + gap, baseline_y),
                    size,
                    &label,
                    label_rgb,
                );
            }
        }
    }

    fn hud_key_hint(&mut self, glyphs: &HashMap<char, Glyph>, x: f32, text: &str) {
        let width = text_width(glyphs, text) * 9.0 + 12.0;
        self.rectangle(x, 58.0, width, 13.0, 0xDBDFE5);
        self.rectangle(x + 1.0, 59.0, width - 2.0, 11.0, 0xF7F8FA);
        self.text(glyphs, (x + 6.0, 67.0), 9.0, text, MUTED);
    }

    fn draw_score_tank(&mut self, x: f32, y: f32, facing: f32, accent: u32) {
        let mut icon = Canvas {
            scene: self.scene,
            transform: self.transform.pre_concat(Transform::from_row(
                1.1 * facing,
                0.0,
                0.0,
                1.0,
                x,
                y,
            )),
        };
        let mut track = PathBuilder::new();
        track.move_to(-25.0, -1.0);
        track.line_to(23.0, -1.0);
        track.line_to(27.0, 4.0);
        track.line_to(21.0, 11.0);
        track.line_to(-19.0, 11.0);
        track.line_to(-26.0, 5.0);
        track.close();
        if let Some(path) = track.finish() {
            icon.fill(&path, 0x222831, 255);
        }
        for wheel_x in [-17.0, -8.0, 1.0, 10.0, 19.0] {
            icon.circle(Point::new(wheel_x, 5.0), 2.8, 0xA5ABB6, 255);
        }

        let mut hull = PathBuilder::new();
        hull.move_to(-26.0, -3.0);
        hull.line_to(-19.0, -9.0);
        hull.line_to(-11.0, -9.0);
        hull.line_to(-6.0, -15.0);
        hull.line_to(9.0, -15.0);
        hull.line_to(14.0, -9.0);
        hull.line_to(23.0, -8.0);
        hull.line_to(28.0, -3.0);
        hull.line_to(23.0, 0.0);
        hull.line_to(-23.0, 0.0);
        hull.close();
        if let Some(path) = hull.finish() {
            icon.fill(&path, accent, 255);
        }
        icon.rectangle(10.0, -14.0, 18.0, 4.0, 0x303640);
        icon.rectangle(-15.0, -6.0, 31.0, 1.0, 0xF0F1F3);
    }

    fn draw_score_smoke(&mut self, x: f32, age: u64) {
        let age = age as f32 / SCORE_SMOKE_TICKS as f32;
        let opacity = (1.0 - age).powi(2);
        for (dx, dy, size, gray, alpha) in [
            (-12.0, 4.0, 8.0, 0x777777, 158.0),
            (-8.0, -4.0, 9.5, 0x686868, 168.0),
            (2.0, 6.0, 9.0, 0x838383, 160.0),
            (10.0, -6.0, 8.5, 0x737373, 160.0),
            (14.0, 4.0, 7.0, 0x989898, 145.0),
            (1.5, -11.0, 6.5, 0x888888, 143.0),
        ] {
            let center = SkPoint::from_xy(x + dx * (1.0 + 0.45 * age), 30.0 + dy - 7.0 * age);
            let radius = size * (1.0 + 0.45 * age);
            let alpha = (alpha * opacity) as u8;
            let Some(shader) = RadialGradient::new(
                center,
                center,
                radius,
                vec![
                    GradientStop::new(0.0, color(gray, alpha)),
                    GradientStop::new(0.58, color(gray, alpha - alpha / 4)),
                    GradientStop::new(1.0, color(gray, 0)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) else {
                continue;
            };
            let Some(path) = PathBuilder::from_circle(center.x, center.y, radius) else {
                continue;
            };
            let paint = Paint {
                shader,
                anti_alias: true,
                ..Paint::default()
            };
            self.scene
                .fill_path(&path, &paint, FillRule::Winding, self.transform, None);
        }
    }

    fn centered_text(
        &mut self,
        glyphs: &HashMap<char, Glyph>,
        (x, max_width): (f32, f32),
        baseline: f32,
        size: f32,
        text: &str,
        rgb: u32,
    ) {
        let width = text_width(glyphs, text);
        let size = size.min(max_width / width);
        self.text(glyphs, (x - width * size / 2.0, baseline), size, text, rgb);
    }

    fn text(
        &mut self,
        glyphs: &HashMap<char, Glyph>,
        (mut x, baseline): (f32, f32),
        size: f32,
        text: &str,
        rgb: u32,
    ) {
        let paint = paint(rgb, 255);
        for glyph in text.chars().filter_map(|ch| glyphs.get(&ch)) {
            if let Some(path) = &glyph.outline {
                let transform = self
                    .transform
                    .pre_concat(Transform::from_row(size, 0.0, 0.0, -size, x, baseline));
                self.scene
                    .fill_path(path, &paint, FillRule::Winding, transform, None);
            }
            x += glyph.advance * size;
        }
    }
}

fn text_width(glyphs: &HashMap<char, Glyph>, text: &str) -> f32 {
    text.chars()
        .filter_map(|ch| glyphs.get(&ch))
        .map(|glyph| glyph.advance)
        .sum()
}

struct Glyph {
    outline: Option<Path>,
    advance: f32,
}

fn load_glyphs(face: &Face<'_>) -> Option<HashMap<char, Glyph>> {
    let mut glyphs = HashMap::new();
    let strings = PLAYER_NAMES
        .into_iter()
        .chain([
            AI_NAME,
            LOCAL_MODE,
            THREE_PLAYER_MODE,
            AI_MODE,
            P1_CONTROLS,
            P2_CONTROLS,
            P3_CONTROLS,
            PROBE_CONTROL,
            MODE_CONTROL,
            OTHER_CONTROLS,
            SPRITES,
            VECTORS,
            SANDBOX,
            EXIT,
            "0123456789. ·/():v活弹出局显示隐藏第对战中余震秒获胜平准备下一满空仓就绪飞行红蓝绿黄队存全灭x蛮牛护盾P团混自由",
            WeaponKind::Bullet.name(),
        ])
        .chain(AI_ACTIONS)
        .chain(WeaponKind::IMPLEMENTED_SPECIALS.map(WeaponKind::name));
    let factor = 1.0 / f32::from(face.units_per_em());
    for ch in strings.flat_map(str::chars) {
        if let std::collections::hash_map::Entry::Vacant(entry) = glyphs.entry(ch) {
            let glyph = face.glyph_index(ch)?;
            let mut builder = GlyphOutline {
                path: PathBuilder::new(),
                factor,
            };
            face.outline_glyph(glyph, &mut builder);
            entry.insert(Glyph {
                outline: builder.path.finish(),
                advance: f32::from(face.glyph_hor_advance(glyph).unwrap_or(0)) * factor,
            });
        }
    }
    Some(glyphs)
}

struct GlyphOutline {
    path: PathBuilder,
    factor: f32,
}

impl OutlineBuilder for GlyphOutline {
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
        self.path.cubic_to(a * f, b * f, c * f, d * f, x * f, y * f);
    }
    fn close(&mut self) {
        self.path.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_core::{Battle, BattleSettings};

    #[test]
    fn score_smoke_tracks_each_player_without_restarting_while_redrawing() {
        let battle = Battle::new_random_round(2, BattleSettings::default(), None, 23).unwrap();
        let snapshot = battle.snapshot();
        let mut hud = HudCache::default();
        let mut scene = Pixmap::new(WIDTH as u32, ARENA as u32 + HEIGHTTOBOTTOM).unwrap();
        let mut draw = |hud: &mut HudCache, tick, scores: [u64; 2]| {
            let mut state = HudState::new(&snapshot, false, None, None);
            state.tick = tick;
            for (player, score) in state.content.players.iter_mut().flatten().zip(scores) {
                player.score = score;
            }
            hud.composite(&mut scene, Transform::identity(), state, None)
                .unwrap();
        };

        draw(&mut hud, 0, [7, 0]);
        draw(&mut hud, 1, [7, 0]);
        assert_eq!(hud.smoke_age, [None; 3]);
        assert_eq!(hud.redraws, 1);

        draw(&mut hud, 3, [8, 0]);
        draw(&mut hud, 3, [8, 0]);
        assert_eq!(hud.smoke_age, [Some(0), None, None]);
        assert_eq!(hud.redraws, 2);
        draw(&mut hud, 5, [8, 1]);
        assert_eq!(hud.smoke_age, [Some(2), Some(0), None]);

        draw(&mut hud, 3 + SCORE_SMOKE_TICKS, [8, 1]);
        assert_eq!(hud.smoke_age, [None, Some(10), None]);
        draw(&mut hud, 5 + SCORE_SMOKE_TICKS, [9, 1]);
        assert_eq!(hud.smoke_age, [Some(0), None, None]);
        draw(&mut hud, 18, [0, 1]);
        assert_eq!(hud.smoke_age, [None; 3]);
        draw(&mut hud, 19, [0, 2]);
        assert_eq!(hud.smoke_age, [None, Some(0), None]);
        draw(&mut hud, 0, [0, 2]);
        assert_eq!(hud.smoke_age, [None; 3]);
    }

    #[test]
    fn score_smoke_fades_within_its_score_area_at_native_and_scaled_sizes() {
        let battle = Battle::new_random_round(2, BattleSettings::default(), None, 23).unwrap();
        let mut state = HudState::new(&battle.snapshot(), false, Some(LaikaStatus::Idle), None);
        state.content.players[0].as_mut().unwrap().score = u64::MAX;
        state.content.players[1].as_mut().unwrap().score = u64::MAX;
        let hud = HudCache::new().unwrap();

        for scale in [1, 2] {
            let render = |smoke_age| {
                let mut scene = Pixmap::new(WIDTH as u32 * scale, HEIGHTTOBOTTOM * scale).unwrap();
                scene.fill(color(PAGE, 255));
                Canvas {
                    scene: &mut scene,
                    transform: Transform::from_scale(scale as f32, scale as f32),
                }
                .draw_hud(&hud.glyphs, &state.content, smoke_age);
                scene
            };
            let idle = render([None; 3]);
            for (id, center_x) in [116, WIDTH as u32 - 116].into_iter().enumerate() {
                let darkness = |age| {
                    let mut smoke_age = [None; 3];
                    smoke_age[id] = Some(age);
                    let frame = render(smoke_age);
                    let mut darkness = 0;
                    for (i, (base, animated)) in
                        idle.pixels().iter().zip(frame.pixels()).enumerate()
                    {
                        if base != animated {
                            let x = i as u32 % frame.width() / scale;
                            let y = i as u32 / frame.width() / scale;
                            assert!((center_x - 30..center_x + 30).contains(&x));
                            assert!((4..50).contains(&y));
                            darkness += u32::from(base.red() - animated.red());
                        }
                    }
                    darkness
                };
                let fading = darkness(5);
                assert!(darkness(0) > fading && fading > darkness(SCORE_SMOKE_TICKS - 1));
            }
        }
    }

    #[test]
    fn hud_renders_ammo_pips_for_partial_empty_mine_special_and_4p_cards() {
        let hud = HudCache::new().unwrap();
        let render_state = |state: &HudState| {
            let mut scene = Pixmap::new(WIDTH as u32 * 2, HEIGHTTOBOTTOM * 2).unwrap();
            scene.fill(color(PAGE, 255));
            Canvas {
                scene: &mut scene,
                transform: Transform::from_scale(2.0, 2.0),
            }
            .draw_hud(&hud.glyphs, &state.content, [None; 3]);
            scene
        };

        // 1. Classic 2P: Bullet with 2 live (3 solid + 2 hollow) vs 5 live (empty!) vs Mine (2/3)
        let battle = Battle::new_random_round(2, BattleSettings::default(), None, 23).unwrap();
        let mut state_partial = HudState::new(&battle.snapshot(), false, None, None);
        state_partial.content.players[0].as_mut().unwrap().live_bullets = 2;
        state_partial.content.players[1].as_mut().unwrap().weapon = WeaponKind::Mine;
        state_partial.content.players[1].as_mut().unwrap().mines_left = 2;
        let pix_partial = render_state(&state_partial);

        let mut state_empty = HudState::new(&battle.snapshot(), false, None, None);
        state_empty.content.players[0].as_mut().unwrap().live_bullets = 5;
        state_empty.content.players[1].as_mut().unwrap().weapon = WeaponKind::Laser;
        state_empty.content.players[1].as_mut().unwrap().live_bullets = 1;
        let pix_empty = render_state(&state_empty);
        assert_ne!(
            pix_partial.data(),
            pix_empty.data(),
            "ammo pip states must visibly update the bottom HUD cards"
        );

        // 2. 4P & 8P non-spectator compact cards render cleanly without panic
        for count in [4, 8] {
            let b = Battle::new_random_round(count, BattleSettings::default(), None, 4399).unwrap();
            let state = HudState::new(&b.snapshot(), false, None, None);
            assert_eq!(state.content.multi_players.len(), count);
            let pix = render_state(&state);
            assert!(pix.pixels().iter().any(|p| p.red() != 0xFF || p.green() != 0xFF));
        }
    }
}
