use std::{collections::HashMap, env, fs, io, path::PathBuf, sync::Arc};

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
use crate::spectator::{ReplayBarState, REPLAY_BAR_H};
use crate::theme::VisualTheme;

const PLAYER_NAMES: [&str; 3] = ["玩家 1", "玩家 2", "玩家 3"];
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
    arena_sidebars: ArenaSidebarCache,
    
#[cfg(test)]
    pub(super) redraws: usize,
}

#[derive(Default)]
struct ArenaSidebarCache {
    left_pixmap: Option<Pixmap>,
    left_key: Option<ArenaLeftKey>,
    right_static_pixmap: Option<Pixmap>,
    right_static_key: Option<ArenaRightStaticKey>,
    right_pixmap: Option<Pixmap>,
    right_key: Option<ArenaRightKey>,
}

#[derive(PartialEq, Eq)]
struct TransformKey {
    sx: u32,
    sy: u32,
    tx: u32,
    ty: u32,
    scene_size: (u32, u32),
}

impl TransformKey {
    fn new(stage: Transform, scene: &Pixmap) -> Self {
        Self {
            sx: stage.sx.to_bits(),
            sy: stage.sy.to_bits(),
            tx: stage.tx.to_bits(),
            ty: stage.ty.to_bits(),
            scene_size: (scene.width(), scene.height()),
        }
    }
}

#[derive(PartialEq, Eq)]
struct ArenaTankRowKey {
    id: usize,
    alive: bool,
    score: u64,
    weapon: WeaponKind,
    team: Option<u8>,
    lives: u8,
    respawning: bool,
}

#[derive(PartialEq, Eq)]
struct ArenaLeftKey {
    transform: TransformKey,
    theme_hash: u64,
    round: u64,
    phase_tag: u8,
    replay_progress: Option<(usize, usize)>,
    pacing_label: &'static str,
    follow_tank: Option<usize>,
    bot_names: Arc<[String]>,
    net_status: Option<String>,
    storm_active: Option<bool>,
    tanks: Vec<ArenaTankRowKey>,
}

#[derive(PartialEq, Eq)]
struct ArenaRightStaticKey {
    transform: TransformKey,
    theme_hash: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct KillFeedRowKey {
    killer: Option<usize>,
    victim: usize,
    fg_alpha: u8,
    accent: u32,
}

#[derive(PartialEq, Eq)]
struct ArenaRightKey {
    transform: TransformKey,
    bot_names: Arc<[String]>,
    rows_len: usize,
    rows: [Option<KillFeedRowKey>; 6],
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

#[derive(PartialEq, Eq)]
struct HudContent {
    players: [Option<Player>; 3],
    is_3v3: bool,
    laika: Option<LaikaStatus>,
    round: u64,
    phase: Phase,
    show_probes: bool,
    skin: Option<bool>,
}

#[derive(PartialEq, Eq)]
struct Player {
    score: u64,
    weapon: WeaponKind,
    live_bullets: usize,
    alive: bool,
    equipment: &'static str,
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
        let is_3v3 = snapshot.tanks().len() == 6;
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
                    score: red0.score,
                    weapon: red0.weapon,
                    live_bullets: snapshot
                        .tanks()
                        .iter()
                        .filter(|t| t.id < 3)
                        .map(|t| t.live_bullets)
                        .sum(),
                    alive: red_alive > 0,
                    equipment: match red_alive {
                        3 => "  红3存活",
                        2 => "  红2存活",
                        1 => "  红1存活",
                        _ => "  全灭",
                    },
                });
            }
            if let Some(blue0) = snapshot.tanks().get(3) {
                players[1] = Some(Player {
                    score: blue0.score,
                    weapon: blue0.weapon,
                    live_bullets: snapshot
                        .tanks()
                        .iter()
                        .filter(|t| t.id >= 3)
                        .map(|t| t.live_bullets)
                        .sum(),
                    alive: blue_alive > 0,
                    equipment: match blue_alive {
                        3 => "  蓝3存活",
                        2 => "  蓝2存活",
                        1 => "  蓝1存活",
                        _ => "  全灭",
                    },
                });
            }
        } else {
            for tank in snapshot.tanks() {
                players[tank.id] = Some(Player {
                    score: tank.score,
                    weapon: tank.weapon,
                    live_bullets: tank.live_bullets,
                    alive: tank.alive,
                    equipment: "",
                });
            }
            for equipment in snapshot.equipment() {
                let (id, label) = match equipment {
                    EquipmentSnapshot::ElToro { owner, .. } => (*owner, "  蛮牛"),
                    EquipmentSnapshot::Shield { owner, .. } => (*owner, "  护盾"),
                    EquipmentSnapshot::ElectroShield { owner, .. } => (*owner, "  电盾"),
                };
                if let Some(player) = &mut players[id] {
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
                is_3v3,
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
    fn player_name(&self, id: usize) -> &'static str {
        if self.is_3v3 {
            if id == 0 {
                "红队 Laika x3"
            } else {
                "蓝队 Laika x3"
            }
        } else if id == 1 && self.laika.is_some() {
            AI_NAME
        } else {
            PLAYER_NAMES[id]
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
                let name_x = portrait_x - text_width(glyphs, name) * 5.0;
                self.text(glyphs, (name_x + 0.65, 53.5), 10.0, name, 0xC0C3CA);
                self.text(glyphs, (name_x, 52.5), 10.0, name, TRACK);
            } else {
                let name_x = if right {
                    portrait_x - text_width(glyphs, name) * 6.5
                } else {
                    x + 36.0
                };
                self.text(glyphs, (name_x, 18.0), 13.0, name, TRACK);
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

            let alive = if player.alive { "" } else { "  出局" };
            let details = format!(
                "{}  活弹 {}{}{alive}",
                player.weapon.name(),
                player.live_bullets,
                player.equipment,
            );
            self.centered_text(glyphs, (score_x, 72.0), 51.0, 9.5, &details, MUTED);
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

pub(super) struct Glyph {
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
            "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_:/>[]|().,!+ ·活弹出局显示隐藏第对战中余震秒获胜平准备下一存淘汰自爆轨迹鼠标开关回放帧率贴图重开退出榜车点击左上角菜单设置按席位编排自由混全对部键盘任意改~猎躲鼠玩团队红蓝绿黄道测数字试击杀播报刷箱普通激破片加特林追遥控死光地雷蛮牛护盾具亡射线播放暂停跟随视角集火守线抢区撤退倍速步进缩放信号标签小联机大厅连接已断房主等经典霓虹赛博术图电竞高对比主题切换残接管返回原观透视绕后空投急安全无敌窗口突进电近身压制规避来寻找反弹找蓄力锁释放狙击路口潜伏埋火力命复活缩圈毒雾@",
            WeaponKind::Bullet.name(),
        ])
        .chain(AI_ACTIONS)
        .chain(WeaponKind::IMPLEMENTED_SPECIALS.map(WeaponKind::name));
    let factor = 1.0 / f32::from(face.units_per_em());
    for ch in strings.flat_map(str::chars) {
        if let std::collections::hash_map::Entry::Vacant(entry) = glyphs.entry(ch) {
            let Some(glyph) = face.glyph_index(ch) else { continue; };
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


#[derive(Clone, Debug)]
pub struct KillFeedEntry {
    pub killer: Option<usize>,
    pub victim: usize,
    pub tick: u64,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct ArenaHudInfo {
    pub bot_names: Arc<[String]>,
    pub pacing_label: &'static str,
    pub show_trails: bool,
    pub mouse_mode: bool,
    pub replay_progress: Option<(usize, usize)>,
    pub follow_tank: Option<usize>,
    pub replay_bar: Option<ReplayBarState>,
    pub net_status: Option<String>,
}

impl Default for ArenaHudInfo {
    fn default() -> Self {
        Self {
            bot_names: Arc::from([]),
            pacing_label: "120Hz",
            show_trails: false,
            mouse_mode: false,
            replay_progress: None,
            follow_tank: None,
            replay_bar: None,
            net_status: None,
        }
    }
}

#[allow(dead_code)]
impl HudCache {
    pub(super) fn composite_arena(
        &mut self,
        scene: &mut Pixmap,
        stage: Transform,
        snapshot: &RenderSnapshot,
        info: &ArenaHudInfo,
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
        let hud = pixmap(&mut self.pixmap, width, height)?;
        hud.fill(color(0x141921, 255));
        let mut canvas = Canvas {
            scene: hud,
            transform,
        };
        canvas.draw_arena_hud(&self.glyphs, snapshot, info);
        let offset = y as usize * width as usize * 4;
        scene.data_mut()[offset..offset + hud.data().len()].copy_from_slice(hud.data());
        Ok(())
    }

    pub(super) fn draw_kill_feed(
        &self,
        scene: &mut Pixmap,
        stage: Transform,
        snapshot: &RenderSnapshot,
        entries: &[KillFeedEntry],
        bot_names: &[String],
    ) {
        if entries.is_empty() {
            return;
        }
        let mut canvas = Canvas {
            scene,
            transform: stage,
        };
        let mut row = 0usize;
        for entry in entries.iter().rev() {
            let age = snapshot.tick().saturating_sub(entry.tick);
            if age > 75 || row >= 4 {
                continue;
            }
            let alpha_ratio = if age < 50 {
                1.0
            } else {
                (75 - age) as f32 / 25.0
            };
            let bg_alpha = (195.0 * alpha_ratio) as u8;
            let fg_alpha = (245.0 * alpha_ratio) as u8;
            let name_of = |id: usize| -> String {
                bot_names
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| format!("Bot-{}", id + 1))
            };
            let label = match entry.killer {
                Some(k) if k == entry.victim => format!("{} 自爆", name_of(entry.victim)),
                Some(k) => format!("{} > {}", name_of(k), name_of(entry.victim)),
                None => format!("{} 出局", name_of(entry.victim)),
            };
            let accent = TankColors::for_tank(snapshot, entry.killer.unwrap_or(entry.victim), false, true).turret;
            let w = (text_width(&self.glyphs, &label) * 9.5 + 16.0).clamp(84.0, 220.0);
            let x = WIDTH as f32 - 12.0 - w;
            let y = 12.0 + row as f32 * 20.0;
            if let Some(rect) = tiny_skia::Rect::from_xywh(x, y, w, 17.0) {
                canvas
                    .scene
                    .fill_rect(rect, &paint(0x0F172A, bg_alpha), canvas.transform, None);
            }
            if let Some(bar) = tiny_skia::Rect::from_xywh(x, y, 3.0, 17.0) {
                canvas
                    .scene
                    .fill_rect(bar, &paint(accent, fg_alpha), canvas.transform, None);
            }
            canvas.text_alpha(&self.glyphs, (x + 8.0, y + 12.0), 9.5, &label, 0xF1F5F9, fg_alpha);
            row += 1;
        }
    }
}

impl Canvas<'_> {
    pub(super) fn text_alpha(
        &mut self,
        glyphs: &HashMap<char, Glyph>,
        (mut x, baseline): (f32, f32),
        size: f32,
        text: &str,
        rgb: u32,
        alpha: u8,
    ) {
        let p = paint(rgb, alpha);
        for glyph in text.chars().filter_map(|ch| glyphs.get(&ch)) {
            if let Some(path) = &glyph.outline {
                let transform = self
                    .transform
                    .pre_concat(Transform::from_row(size, 0.0, 0.0, -size, x, baseline));
                self.scene
                    .fill_path(path, &p, FillRule::Winding, transform, None);
            }
            x += glyph.advance * size;
        }
    }

    #[allow(dead_code)]
    fn draw_arena_hud(
        &mut self,
        glyphs: &HashMap<char, Glyph>,
        snapshot: &RenderSnapshot,
        info: &ArenaHudInfo,
    ) {
        self.rectangle(0.0, 0.0, WIDTH as f32, 1.5, 0x2D3748);
        let tanks = snapshot.tanks();
        let total = tanks.len();
        let alive = tanks.iter().filter(|t| t.alive).count();

        // Top status bar
        self.rectangle(10.0, 4.0, 56.0, 13.0, 0x0284C7);
        self.text(glyphs, (14.0, 13.5), 9.0, "AI ARENA", 0xFFFFFF);

        let phase_tag = match snapshot.phase() {
            RoundPhase::Playing => "对战中",
            RoundPhase::Aftermath { .. } => "余震",
            RoundPhase::Frozen { .. } => "结算",
            RoundPhase::Reset { .. } => "下一局",
        };
        let status = if let Some((cur, max)) = info.replay_progress {
            format!(
                "回放 {cur}/{max} · 第 {} 局 · 存活 {alive}/{total} · {phase_tag}",
                snapshot.round_number()
            )
        } else {
            format!(
                "第 {} 局 · 存活 {alive}/{total} · {phase_tag} · {} · 轨迹:{} · 鼠标:{}",
                snapshot.round_number(),
                info.pacing_label,
                if info.show_trails { "开" } else { "关" },
                if info.mouse_mode { "开" } else { "关" },
            )
        };
        self.text(glyphs, (74.0, 14.0), 9.5, &status, 0xE2E8F0);

        // Compact multi-column live leaderboard (up to 16 tanks in 1 or 2 rows)
        let rows = if total > 8 { 2 } else { 1 };
        let cols = total.div_ceil(rows).max(1);
        let margin_x = 10.0;
        let gap = 4.0;
        let avail_w = WIDTH as f32 - 2.0 * margin_x - gap * (cols.saturating_sub(1)) as f32;
        let card_w = (avail_w / cols as f32).min(156.0);
        let card_h = if rows == 1 { 44.0 } else { 21.0 };
        let start_y = 19.5;

        for (idx, tank) in tanks.iter().enumerate() {
            let r = idx / cols;
            let c = idx % cols;
            let cx = margin_x + c as f32 * (card_w + gap);
            let cy = start_y + r as f32 * (card_h + 3.0);
            let accent = TankColors::for_tank(snapshot, tank.id, false, true).turret;
            let bg = if tank.alive { 0x1E293B } else { 0x171C24 };
            let fg = if tank.alive { 0xF8FAFC } else { 0x64748B };
            self.rectangle(cx, cy, card_w, card_h, bg);
            self.rectangle(cx, cy, 3.0, card_h, if tank.alive { accent } else { 0x475569 });

            let raw_name = info
                .bot_names
                .get(tank.id)
                .map(String::as_str)
                .unwrap_or("Bot");
            let short_name: String = raw_name.chars().take(if cols > 6 { 9 } else { 11 }).collect();
            let score_txt = tank.score.to_string();

            if rows == 1 {
                self.text(glyphs, (cx + 6.0, cy + 13.5), if cols > 6 { 8.5 } else { 9.5 }, &short_name, fg);
                let sw = text_width(glyphs, &score_txt) * 14.0;
                self.text(glyphs, (cx + card_w - sw - 6.0, cy + 28.0), 14.0, &score_txt, if tank.alive { 0x38BDF8 } else { 0x64748B });
                let sub = if tank.alive {
                    tank.weapon.name()
                } else {
                    "出局"
                };
                self.text(glyphs, (cx + 6.0, cy + 35.0), 8.2, sub, 0x94A3B8);
            } else {
                let line = format!("{short_name} {}", tank.score);
                self.text(glyphs, (cx + 6.0, cy + 14.5), 8.5, &line, fg);
            }
        }

        // Bottom key hints
        self.text(
            glyphs,
            (10.0, 77.5),
            8.2,
            "点击左上角 [菜单/设置] 或按 Esc：席位编排(2~16车自由混编) / 全部对战设置 / 键盘任意改键",
            0x94A3B8,
        );
    }
}


pub const ARENA_SIDEBAR_W: f32 = 170.0;
pub const ARENA_STAGE_W: f32 = WIDTH as f32 + 2.0 * ARENA_SIDEBAR_W;
pub const ARENA_STAGE_H: f32 = 540.0;

pub const SANDBOX_ITEMS: [(&str, &str); 11] = [
    ("1", "普通弹"),
    ("2", "激光"),
    ("3", "破片弹"),
    ("4", "加特林"),
    ("5", "追踪导弹"),
    ("6", "遥控导弹"),
    ("7", "死亡射线"),
    ("8", "地雷"),
    ("9", "蛮牛"),
    ("0", "护盾"),
    ("C", "刷道具箱"),
];

/// 检测是否点击了右侧边栏的某个道具测试按钮（返回 0..11 索引）。
pub fn right_sidebar_sandbox_click(stage_x: f32, stage_y: f32) -> Option<usize> {
    let rx = ARENA_STAGE_W - ARENA_SIDEBAR_W + 10.0;
    if !(rx..=rx + 150.0).contains(&stage_x) {
        return None;
    }
    let start_y = 34.0;
    let step = 28.0;
    for i in 0..SANDBOX_ITEMS.len() {
        let y0 = start_y + i as f32 * step;
        if stage_y >= y0 && stage_y <= y0 + 24.0 {
            return Some(i);
        }
    }
    None
}

/// 检测是否点击了左侧边栏的某辆坦克卡片（返回坦克 slot，用于切换观战跟随视角）。
pub fn left_sidebar_tank_click(stage_x: f32, stage_y: f32, tank_count: usize) -> Option<usize> {
    if !(10.0..=160.0).contains(&stage_x) || tank_count == 0 {
        return None;
    }
    let list_y = 94.0;
    let avail_h = ARENA_STAGE_H - list_y - 10.0;
    let row_step = (avail_h / tank_count as f32).clamp(24.0, 38.0);
    let card_h = (row_step - 4.0).max(20.0);
    for idx in 0..tank_count {
        let cy = list_y + idx as f32 * row_step;
        if stage_y >= cy && stage_y <= cy + card_h {
            return Some(idx);
        }
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReplayBarAction {
    TogglePause,
    StepBack,
    StepForward,
    CycleSpeed,
    CycleFollow,
    SeekRatio(f32),
}

const RB_Y0: f32 = ARENA_STAGE_H - REPLAY_BAR_H;
const RB_PLAY_X: f32 = ARENA_SIDEBAR_W + 8.0;
const RB_PLAY_W: f32 = 42.0;
const RB_BACK_X: f32 = RB_PLAY_X + RB_PLAY_W + 4.0;
const RB_STEP_W: f32 = 26.0;
const RB_FWD_X: f32 = RB_BACK_X + RB_STEP_W + 3.0;
const RB_SPEED_X: f32 = RB_FWD_X + RB_STEP_W + 5.0;
const RB_SPEED_W: f32 = 44.0;
const RB_FOLLOW_X: f32 = RB_SPEED_X + RB_SPEED_W + 5.0;
const RB_FOLLOW_W: f32 = 76.0;
const RB_SCRUB_X: f32 = RB_FOLLOW_X + RB_FOLLOW_W + 10.0;
const RB_SCRUB_W: f32 = (ARENA_STAGE_W - ARENA_SIDEBAR_W) - RB_SCRUB_X - 96.0;

pub fn replay_bar_timeline_ratio(stage_x: f32, stage_y: f32) -> Option<f32> {
    if stage_y >= RB_Y0 && stage_y <= ARENA_STAGE_H && stage_x >= RB_SCRUB_X - 4.0 && stage_x <= RB_SCRUB_X + RB_SCRUB_W + 4.0 {
        Some(((stage_x - RB_SCRUB_X) / RB_SCRUB_W.max(1.0)).clamp(0.0, 1.0))
    } else {
        None
    }
}

pub fn replay_bar_click(stage_x: f32, stage_y: f32) -> Option<ReplayBarAction> {
    if stage_y < RB_Y0 || stage_y > ARENA_STAGE_H || stage_x < ARENA_SIDEBAR_W || stage_x > ARENA_STAGE_W - ARENA_SIDEBAR_W {
        return None;
    }
    if (RB_PLAY_X..=RB_PLAY_X + RB_PLAY_W).contains(&stage_x) {
        return Some(ReplayBarAction::TogglePause);
    }
    if (RB_BACK_X..=RB_BACK_X + RB_STEP_W).contains(&stage_x) {
        return Some(ReplayBarAction::StepBack);
    }
    if (RB_FWD_X..=RB_FWD_X + RB_STEP_W).contains(&stage_x) {
        return Some(ReplayBarAction::StepForward);
    }
    if (RB_SPEED_X..=RB_SPEED_X + RB_SPEED_W).contains(&stage_x) {
        return Some(ReplayBarAction::CycleSpeed);
    }
    if (RB_FOLLOW_X..=RB_FOLLOW_X + RB_FOLLOW_W).contains(&stage_x) {
        return Some(ReplayBarAction::CycleFollow);
    }
    if let Some(ratio) = replay_bar_timeline_ratio(stage_x, stage_y) {
        return Some(ReplayBarAction::SeekRatio(ratio));
    }
    None
}

fn blit_opaque_subrect(dst: &mut Pixmap, src: &Pixmap, dst_x: u32, dst_y: u32) {
    let dst_w = dst.width() as usize;
    let src_w = src.width() as usize;
    let src_h = src.height() as usize;
    if src_w == 0 || src_h == 0 {
        return;
    }
    let x0 = dst_x as usize;
    let y0 = dst_y as usize;
    let copy_w = src_w.min(dst_w.saturating_sub(x0));
    let copy_h = src_h.min((dst.height() as usize).saturating_sub(y0));
    if copy_w == 0 || copy_h == 0 {
        return;
    }
    let dst_stride = dst_w * 4;
    let src_stride = src_w * 4;
    let row_bytes = copy_w * 4;
    let dst_data = dst.data_mut();
    let src_data = src.data();
    for row in 0..copy_h {
        let d_off = (y0 + row) * dst_stride + x0 * 4;
        let s_off = row * src_stride;
        dst_data[d_off..d_off + row_bytes]
            .copy_from_slice(&src_data[s_off..s_off + row_bytes]);
    }
}

impl HudCache {
    pub(super) fn draw_arena_sidebars(
        &mut self,
        scene: &mut Pixmap,
        stage: Transform,
        snapshot: &RenderSnapshot,
        info: &ArenaHudInfo,
        kill_feed: &[KillFeedEntry],
        theme: &VisualTheme,
    ) -> io::Result<()> {
        let left_w = ARENA_SIDEBAR_W;
        let right_x = ARENA_STAGE_W - ARENA_SIDEBAR_W;
        let scene_w = scene.width();
        let scene_h = scene.height();
        let theme_hash = theme.cache_hash();

        let clamp_x = |v: f32| v.clamp(0.0, scene_w as f32);
        let clamp_y = |v: f32| v.clamp(0.0, scene_h as f32);
        let y_start = clamp_y(stage.ty.floor()) as u32;
        let y_end = clamp_y((stage.ty + ARENA_STAGE_H * stage.sy).ceil()) as u32;
        if y_end <= y_start {
            return Ok(());
        }
        let strip_h = y_end - y_start;

        // === 左侧边栏离屏脏缓存 ===
        let lx_start = clamp_x(stage.tx.floor()) as u32;
        let lx_end = clamp_x((stage.tx + left_w * stage.sx).ceil()) as u32;
        if lx_end > lx_start {
            let left_px_w = lx_end - lx_start;
            let phase_tag_id = match snapshot.phase() {
                RoundPhase::Playing => 0,
                RoundPhase::Aftermath { .. } => 1,
                RoundPhase::Frozen { .. } => 2,
                RoundPhase::Reset { .. } => 3,
            };
            let tanks = snapshot.tanks();
            let multi_life = tanks.iter().any(|t| t.lives > 1 || t.respawn_delay > 0);
            let storm_active = snapshot.storm().map(|s| s.active);
            let left_key = ArenaLeftKey {
                transform: TransformKey::new(stage, scene),
                theme_hash,
                round: snapshot.round_number(),
                phase_tag: phase_tag_id,
                replay_progress: info.replay_progress,
                pacing_label: info.pacing_label,
                follow_tank: info.follow_tank,
                bot_names: Arc::clone(&info.bot_names),
                net_status: info.net_status.clone(),
                storm_active,
                tanks: tanks
                    .iter()
                    .map(|t| ArenaTankRowKey {
                        id: t.id,
                        alive: t.alive,
                        score: t.score,
                        weapon: t.weapon,
                        team: t.team,
                        lives: t.lives,
                        respawning: !t.alive && t.respawn_delay > 0,
                    })
                    .collect(),
            };
            let left_dirty = self.arena_sidebars.left_key.as_ref() != Some(&left_key)
                || self
                    .arena_sidebars
                    .left_pixmap
                    .as_ref()
                    .is_none_or(|p| p.width() != left_px_w || p.height() != strip_h);
            let left_pix = pixmap(&mut self.arena_sidebars.left_pixmap, left_px_w, strip_h)?;
            if left_dirty {
                left_pix.fill(color(theme.sidebar_bg, 255));
                let local_stage = stage.post_translate(-(lx_start as f32), -(y_start as f32));
                let mut canvas = Canvas {
                    scene: left_pix,
                    transform: local_stage,
                };
                canvas.rectangle(0.0, 0.0, left_w, ARENA_STAGE_H, theme.sidebar_bg);
                canvas.rectangle(left_w - 1.5, 0.0, 1.5, ARENA_STAGE_H, theme.sidebar_border);

                let total = tanks.len();
                let alive = tanks.iter().filter(|t| t.alive).count();
                let phase_tag = match phase_tag_id {
                    0 => "对战中",
                    1 => "余震",
                    2 => "结算",
                    _ => "下一局",
                };
                canvas.rectangle(10.0, 42.0, 150.0, 44.0, theme.sidebar_card);
                canvas.rectangle(
                    10.0,
                    42.0,
                    150.0,
                    2.0,
                    if storm_active == Some(true) {
                        theme.storm_border
                    } else {
                        theme.sidebar_accent
                    },
                );
                let title_line = if let Some((cur, max)) = info.replay_progress {
                    format!("回放 {cur}/{max}")
                } else if info
                    .net_status
                    .as_deref()
                    .is_some_and(|s| s.contains("大厅") || s.contains("连接中") || s.contains("已断开"))
                {
                    "联机大厅".to_string()
                } else if storm_active == Some(true) {
                    format!("第 {} 局 · 缩圈中", snapshot.round_number())
                } else {
                    format!("第 {} 局 · {phase_tag}", snapshot.round_number())
                };
                canvas.text(&self.glyphs, (16.0, 59.0), 10.5, &title_line, 0xF8FAFC);
                let (sub_line, sub_size) = if let Some(ref net) = info.net_status {
                    (net.chars().take(22).collect(), 8.8)
                } else {
                    (format!("存活 {alive}/{total} · {}", info.pacing_label), 9.5)
                };
                canvas.text(
                    &self.glyphs,
                    (16.0, 77.0),
                    sub_size,
                    &sub_line,
                    theme.sidebar_highlight,
                );

                // 纵向实时榜单（最多 16 车，自动调整行高）
                let list_y = 94.0;
                let avail_h = ARENA_STAGE_H - list_y - 10.0;
                let row_step = (avail_h / total.max(1) as f32).clamp(24.0, 38.0);
                let card_h = (row_step - 4.0).max(20.0);
                for (idx, tank) in tanks.iter().enumerate() {
                    let cy = list_y + idx as f32 * row_step;
                    let base = TankColors::for_tank(snapshot, tank.id, false, true);
                    let accent = if theme.tank_accent_boost {
                        base.boosted().turret
                    } else {
                        base.turret
                    };
                    let is_followed = info.follow_tank == Some(tank.id);
                    let bg = if is_followed {
                        0x1E3A5F
                    } else if tank.alive {
                        theme.sidebar_card
                    } else {
                        theme.sidebar_card_dead
                    };
                    let fg = if tank.alive { 0xF1F5F9 } else { 0x64748B };
                    canvas.rectangle(10.0, cy, 150.0, card_h, bg);
                    if is_followed {
                        canvas.rectangle(10.0, cy, 150.0, 1.5, theme.sidebar_highlight);
                        canvas.rectangle(
                            10.0,
                            cy + card_h - 1.5,
                            150.0,
                            1.5,
                            theme.sidebar_highlight,
                        );
                    }
                    canvas.rectangle(
                        10.0,
                        cy,
                        4.0,
                        card_h,
                        if tank.alive { accent } else { 0x475569 },
                    );

                    let team_prefix = match tank.team {
                        Some(1) => "[红]",
                        Some(2) => "[蓝]",
                        Some(3) => "[绿]",
                        Some(4) => "[黄]",
                        _ => "",
                    };
                    let raw_name = info
                        .bot_names
                        .get(tank.id)
                        .map(String::as_str)
                        .unwrap_or("Bot");
                    let name_txt = format!("{team_prefix}{raw_name}");
                    let short_name: String = name_txt.chars().take(10).collect();
                    let score_txt = tank.score.to_string();
                    let sw = text_width(&self.glyphs, &score_txt) * 12.0;

                    if card_h >= 30.0 {
                        canvas.text(&self.glyphs, (19.0, cy + 13.5), 9.5, &short_name, fg);
                        canvas.text(
                            &self.glyphs,
                            (154.0 - sw, cy + 20.5),
                            12.0,
                            &score_txt,
                            if tank.alive {
                                theme.sidebar_highlight
                            } else {
                                0x64748B
                            },
                        );
                        let sub = if tank.alive {
                            tank.weapon.name()
                        } else if tank.respawn_delay > 0 {
                            "复活中"
                        } else {
                            "出局"
                        };
                        canvas.text(&self.glyphs, (19.0, cy + 26.5), 8.5, sub, 0x94A3B8);
                        if multi_life && tank.lives > 0 {
                            let pips = usize::from(tank.lives.min(5));
                            let base_x = 132.0 - sw - (pips as f32) * 6.5;
                            let py = cy + 23.5;
                            for p in 0..pips {
                                canvas.circle(
                                    Point::new(f64::from(base_x + p as f32 * 6.5), f64::from(py)),
                                    2.3,
                                    theme.invuln_ring,
                                    245,
                                );
                            }
                        }
                    } else {
                        canvas.text(&self.glyphs, (19.0, cy + 14.5), 9.0, &short_name, fg);
                        canvas.text(
                            &self.glyphs,
                            (154.0 - sw, cy + 15.0),
                            11.0,
                            &score_txt,
                            if tank.alive {
                                theme.sidebar_highlight
                            } else {
                                0x64748B
                            },
                        );
                        if multi_life && tank.lives > 0 {
                            let pips = usize::from(tank.lives.min(5));
                            let base_x = 132.0 - sw - (pips as f32) * 5.2;
                            let py = cy + 11.5;
                            for p in 0..pips {
                                canvas.circle(
                                    Point::new(f64::from(base_x + p as f32 * 5.2), f64::from(py)),
                                    1.9,
                                    theme.invuln_ring,
                                    245,
                                );
                            }
                        }
                    }
                }
                self.arena_sidebars.left_key = Some(left_key);
            }
            if let Some(left_pix) = self.arena_sidebars.left_pixmap.as_ref() {
                blit_opaque_subrect(scene, left_pix, lx_start, y_start);
            }
        }

        // === 右侧边栏离屏脏缓存（静态道具面板 + 击杀播报分层缓存） ===
        let rx_start = clamp_x((stage.tx + right_x * stage.sx).floor()) as u32;
        let rx_end = clamp_x((stage.tx + ARENA_STAGE_W * stage.sx).ceil()) as u32;
        if rx_end > rx_start {
            let right_px_w = rx_end - rx_start;
            let local_stage = stage.post_translate(-(rx_start as f32), -(y_start as f32));
            let static_key = ArenaRightStaticKey {
                transform: TransformKey::new(stage, scene),
                theme_hash,
            };
            let static_dirty = self.arena_sidebars.right_static_key.as_ref() != Some(&static_key)
                || self
                    .arena_sidebars
                    .right_static_pixmap
                    .as_ref()
                    .is_none_or(|p| p.width() != right_px_w || p.height() != strip_h);
            let rx = right_x + 10.0;
            let kf_title_y = 358.0;
            if static_dirty {
                let static_pix =
                    pixmap(&mut self.arena_sidebars.right_static_pixmap, right_px_w, strip_h)?;
                static_pix.fill(color(theme.sidebar_bg, 255));
                let mut canvas = Canvas {
                    scene: static_pix,
                    transform: local_stage,
                };
                canvas.rectangle(right_x, 0.0, left_w, ARENA_STAGE_H, theme.sidebar_bg);
                canvas.rectangle(right_x, 0.0, 1.5, ARENA_STAGE_H, theme.sidebar_border);
                canvas.text(
                    &self.glyphs,
                    (rx, 23.0),
                    10.5,
                    "道具测试 (数字键/点击)",
                    0xE2E8F0,
                );
                for (i, (key_lbl, item_lbl)) in SANDBOX_ITEMS.iter().enumerate() {
                    let y0 = 34.0 + i as f32 * 28.0;
                    canvas.rectangle(rx, y0, 150.0, 24.0, theme.sidebar_card);
                    canvas.rectangle(rx, y0, 26.0, 24.0, theme.sidebar_accent);
                    let kw = text_width(&self.glyphs, key_lbl) * 10.5;
                    canvas.text(
                        &self.glyphs,
                        (rx + (26.0 - kw) / 2.0, y0 + 16.0),
                        10.5,
                        key_lbl,
                        0xFFFFFF,
                    );
                    canvas.text(&self.glyphs, (rx + 34.0, y0 + 16.0), 10.0, item_lbl, 0xF1F5F9);
                }
                canvas.rectangle(rx, kf_title_y - 12.0, 150.0, 1.0, theme.sidebar_border);
                canvas.text(&self.glyphs, (rx, kf_title_y + 4.0), 10.0, "击杀播报", 0x94A3B8);
                self.arena_sidebars.right_static_key = Some(static_key);
                // 静态底板变动时强制重绘完整右侧边栏
                self.arena_sidebars.right_key = None;
            }

            let mut rows = [None; 6];
            let mut rows_len = 0usize;
            for entry in kill_feed.iter().rev() {
                let age = snapshot.tick().saturating_sub(entry.tick);
                if age > 100 || rows_len >= 6 {
                    continue;
                }
                let alpha_ratio = if age < 75 {
                    1.0
                } else {
                    (100 - age) as f32 / 25.0
                };
                let fg_alpha = (245.0 * alpha_ratio) as u8;
                let accent =
                    TankColors::for_tank(snapshot, entry.killer.unwrap_or(entry.victim), false, true)
                        .turret;
                rows[rows_len] = Some(KillFeedRowKey {
                    killer: entry.killer,
                    victim: entry.victim,
                    fg_alpha,
                    accent,
                });
                rows_len += 1;
            }

            let right_key = ArenaRightKey {
                transform: TransformKey::new(stage, scene),
                bot_names: Arc::clone(&info.bot_names),
                rows_len,
                rows,
            };
            let right_dirty = self.arena_sidebars.right_key.as_ref() != Some(&right_key)
                || self
                    .arena_sidebars
                    .right_pixmap
                    .as_ref()
                    .is_none_or(|p| p.width() != right_px_w || p.height() != strip_h);
            if right_dirty {
                let right_pix =
                    pixmap(&mut self.arena_sidebars.right_pixmap, right_px_w, strip_h)?;
                if let Some(static_pix) = self.arena_sidebars.right_static_pixmap.as_ref() {
                    right_pix.data_mut().copy_from_slice(static_pix.data());
                }
                let mut canvas = Canvas {
                    scene: right_pix,
                    transform: local_stage,
                };
                for (row, item) in rows.iter().take(rows_len).flatten().enumerate() {
                    let name_of = |id: usize| -> String {
                        info.bot_names
                            .get(id)
                            .cloned()
                            .unwrap_or_else(|| format!("Bot-{}", id + 1))
                    };
                    let label = match item.killer {
                        Some(k) if k == item.victim => format!("{} 自爆", name_of(item.victim)),
                        Some(k) => format!("{} > {}", name_of(k), name_of(item.victim)),
                        None => format!("{} 出局", name_of(item.victim)),
                    };
                    let ky = kf_title_y + 12.0 + row as f32 * 24.0;
                    canvas.rectangle(rx, ky, 150.0, 20.0, 0x182230);
                    canvas.rectangle(rx, ky, 3.0, 20.0, item.accent);
                    let short_lbl: String = label.chars().take(19).collect();
                    canvas.text_alpha(
                        &self.glyphs,
                        (rx + 8.0, ky + 13.5),
                        8.8,
                        &short_lbl,
                        0xF1F5F9,
                        item.fg_alpha,
                    );
                }
                self.arena_sidebars.right_key = Some(right_key);
            }
            if let Some(right_pix) = self.arena_sidebars.right_pixmap.as_ref() {
                blit_opaque_subrect(scene, right_pix, rx_start, y_start);
            }
        }
        if let Some(bar) = info.replay_bar.as_ref() {
            self.draw_replay_bar(scene, stage, bar);
        }
        // 遮罩 16:9 等窗口在 Arena 舞台上下/左右产生的信箱黑边，避免镜头放大时地图溢出到底栏下方。
        let fill_band = |dst: &mut Pixmap, y0: u32, y1: u32| {
            let y1 = y1.min(dst.height());
            if y1 <= y0 {
                return;
            }
            let px = color(theme.arena_bg, 255).premultiply().to_color_u8();
            let fill = [px.red(), px.green(), px.blue(), px.alpha()];
            let stride = dst.width() as usize * 4;
            let data = dst.data_mut();
            let slice = &mut data[y0 as usize * stride..y1 as usize * stride];
            let (chunks, []) = slice.as_chunks_mut::<4>() else {
                unreachable!("RGBA pixmap row is a multiple of 4 bytes");
            };
            chunks.fill(fill);
        };
        if y_start > 0 {
            fill_band(scene, 0, y_start);
        }
        if y_end < scene_h {
            fill_band(scene, y_end, scene_h);
        }
        Ok(())
    }

    pub(super) fn glyphs(&self) -> &HashMap<char, Glyph> {
        &self.glyphs
    }

    pub(super) fn measure_text(&self, text: &str, size: f32) -> f32 {
        text_width(&self.glyphs, text) * size
    }

    fn draw_replay_bar(&self, scene: &mut Pixmap, stage: Transform, bar: &ReplayBarState) {
        let mut canvas = Canvas {
            scene,
            transform: stage,
        };
        let bar_w = ARENA_STAGE_W - 2.0 * ARENA_SIDEBAR_W;
        canvas.rectangle(ARENA_SIDEBAR_W, RB_Y0, bar_w, REPLAY_BAR_H, 0x0F172A);
        canvas.rectangle(ARENA_SIDEBAR_W, RB_Y0, bar_w, 1.5, 0x334155);

        let btn_y = RB_Y0 + 6.0;
        let btn_h = 24.0;
        let mut draw_btn = |x: f32, w: f32, bg: u32, label: &str, fg: u32| {
            canvas.rectangle(x, btn_y, w, btn_h, bg);
            let tw = text_width(&self.glyphs, label) * 9.5;
            canvas.text(
                &self.glyphs,
                (x + (w - tw) * 0.5, btn_y + 15.5),
                9.5,
                label,
                fg,
            );
        };

        draw_btn(
            RB_PLAY_X,
            RB_PLAY_W,
            if bar.paused { 0x0284C7 } else { 0x1E293B },
            if bar.paused { "播放" } else { "暂停" },
            0xF8FAFC,
        );
        draw_btn(RB_BACK_X, RB_STEP_W, 0x1E293B, "-1", 0xE2E8F0);
        draw_btn(RB_FWD_X, RB_STEP_W, 0x1E293B, "+1", 0xE2E8F0);
        draw_btn(RB_SPEED_X, RB_SPEED_W, 0x1E3A5F, bar.speed_label, 0x38BDF8);
        let follow_short: String = bar.follow_label.chars().take(8).collect();
        draw_btn(RB_FOLLOW_X, RB_FOLLOW_W, 0x1E293B, &follow_short, 0xE2E8F0);

        // 时间轴轨道 + 击杀标记点 + 播放头
        let track_y = RB_Y0 + 15.0;
        let track_h = 6.0;
        canvas.rectangle(RB_SCRUB_X, track_y, RB_SCRUB_W, track_h, 0x1E293B);
        let total = bar.total.max(1);
        let ratio = (bar.cursor as f32 / total as f32).clamp(0.0, 1.0);
        let fill_w = (RB_SCRUB_W * ratio).max(0.0);
        if fill_w > 0.5 {
            canvas.rectangle(RB_SCRUB_X, track_y, fill_w, track_h, 0x38BDF8);
        }
        for &kf in &bar.kill_frames {
            let kr = (kf as f32 / total as f32).clamp(0.0, 1.0);
            let kx = RB_SCRUB_X + RB_SCRUB_W * kr;
            canvas.rectangle(kx - 1.0, track_y - 3.0, 2.0, track_h + 6.0, 0xEF4444);
        }
        let knob_x = RB_SCRUB_X + fill_w;
        canvas.rectangle(knob_x - 3.0, track_y - 4.0, 6.0, track_h + 8.0, 0xF8FAFC);

        // 右侧时间/帧数读数
        let cur_s = bar.cursor as f32 / 25.0;
        let tot_s = bar.total as f32 / 25.0;
        let time_txt = format!("{cur_s:4.1}/{tot_s:4.1}s");
        canvas.text(
            &self.glyphs,
            (RB_SCRUB_X + RB_SCRUB_W + 10.0, RB_Y0 + 15.5),
            9.0,
            &time_txt,
            0xF8FAFC,
        );
        let tick_txt = format!("{}/{}", bar.cursor, bar.total);
        canvas.text(
            &self.glyphs,
            (RB_SCRUB_X + RB_SCRUB_W + 10.0, RB_Y0 + 28.5),
            8.0,
            &tick_txt,
            0x94A3B8,
        );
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
}
