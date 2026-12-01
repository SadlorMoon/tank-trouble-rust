use std::{collections::HashMap, env, fs, io, path::PathBuf};

use tank_ai::LaikaStatus;
use tank_core::config::{HEIGHTTOBOTTOM, TICK_HZ};
use tank_core::{EquipmentSnapshot, Point, RenderSnapshot, RoundPhase, TankPose, WeaponKind};
use tiny_skia::{FillRule, Path, PathBuilder, Pixmap, Transform};
use ttf_parser::{Face, OutlineBuilder};

use super::{color, paint, pixmap, Canvas, TankColors, ARENA, MUTED, PAGE, TRACK, WIDTH};
use crate::assets::{Skin, Team};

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
const OTHER_CONTROLS: &str = "   F2 模式   R 重开   F1 / Tab 探针";
const EXIT: &str = "   Esc 退出";
const SPRITES: &str = "   F3 原版贴图";
const VECTORS: &str = "   F3 矢量";
const SANDBOX: &str =
    "1 普通弹  2 激光  3 破片  4 加特林  5 追踪  6 遥控  7 死光  8 地雷    9 蛮牛  0 护盾  C 刷箱";

#[derive(Default)]
pub(super) struct HudCache {
    pixmap: Option<Pixmap>,
    state: Option<HudState>,
    transform: Option<Transform>,
    glyphs: HashMap<char, Glyph>,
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
        skin: Option<&Skin>,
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
        let needs_redraw = self.transform != Some(transform)
            || self.state.as_ref() != Some(&state)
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
            .draw_hud(&self.glyphs, &state, skin);
            self.state = Some(state);
            self.transform = Some(transform);
            #[cfg(test)]
            {
                self.redraws += 1;
            }
        }
        let offset = y as usize * width as usize * 4;
        scene.data_mut()[offset..offset + hud.data().len()].copy_from_slice(hud.data());
        Ok(())
    }

    #[cfg(all(test, target_os = "windows"))]
    pub(super) fn glyph_outline(&self, ch: char) -> Option<&Path> {
        self.glyphs.get(&ch)?.outline.as_ref()
    }
}

#[derive(PartialEq, Eq)]
pub(super) struct HudState {
    players: [Option<Player>; 3],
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
            };
            if let Some(player) = &mut players[id] {
                player.equipment = label;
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
                .map_or(Phase::Draw, |tank| Phase::Winner(tank.id)),
            RoundPhase::Reset { .. } => Phase::Reset,
        };
        Self {
            players,
            laika,
            round: snapshot.round_number(),
            phase,
            show_probes,
            skin,
        }
    }

    fn player_name(&self, id: usize) -> &'static str {
        if id == 1 && self.laika.is_some() {
            AI_NAME
        } else {
            PLAYER_NAMES[id]
        }
    }
}

impl Canvas<'_> {
    fn draw_hud(&mut self, glyphs: &HashMap<char, Glyph>, state: &HudState, skin: Option<&Skin>) {
        self.rectangle(0.0, 0.0, WIDTH as f32, 1.0, 0xC0C0C0);
        let three_players = state.players[2].is_some();
        let player_x = if three_players {
            [15.0, 185.0, 355.0]
        } else {
            [15.0, 480.0, 0.0]
        };
        for (id, player) in state.players.iter().enumerate() {
            let Some(player) = player else { continue };
            let x = player_x[id];
            let center = Point::new(f64::from(x + 14.0), 31.0);
            let ai = state.laika.is_some();
            if let Some(sprites) =
                skin.and_then(|skin| skin.tank(WeaponKind::Bullet, false, Team::player(id, ai)))
            {
                for sprite in sprites {
                    self.sprite(sprite, TankPose::new(center, 0.0), 0.42, 1.0);
                }
            } else {
                self.tank(
                    center,
                    0.0,
                    0.42,
                    WeaponKind::Bullet,
                    TankColors::player(id, ai),
                );
            }
            let name = state.player_name(id);
            self.text(glyphs, (x + 36.0, 24.0), 16.0, name, TRACK);
            let score = player.score.to_string();
            let score_width: f32 = score
                .chars()
                .filter_map(|ch| glyphs.get(&ch))
                .map(|g| g.advance)
                .sum();
            let score_size = (74.0 / score_width).min(31.0);
            self.text(glyphs, (x + 94.0, 34.0), score_size, &score, TRACK);
            let alive = if player.alive { "" } else { "  出局" };
            let details = format!(
                "{}  活弹 {}{}{alive}",
                player.weapon.name(),
                player.live_bullets,
                player.equipment,
            );
            self.text(glyphs, (x + 36.0, 49.0), 12.0, &details, MUTED);
        }

        let mode_x = if three_players { 528.0 } else { 278.0 };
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
        self.text(glyphs, (mode_x, 22.0), 14.0, &mode, TRACK);
        let phase = match state.phase {
            Phase::Playing => "对战中".to_string(),
            Phase::Aftermath(tenths) => format!("余震 {}.{} 秒", tenths / 10, tenths % 10),
            Phase::Winner(id) => format!("{} 获胜", state.player_name(id)),
            Phase::Draw => "平局".to_string(),
            Phase::Reset => "准备下一局".to_string(),
        };
        let round = format!("第 {} 局 · {phase}", state.round);
        self.text(glyphs, (mode_x, 44.0), 12.0, &round, MUTED);

        self.rectangle(15.0, 56.0, (WIDTH - 30) as f32, 1.0, 0xE1E1E1);
        let p2 = if state.laika.is_none() {
            P2_CONTROLS
        } else {
            ""
        };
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
        let controls = format!("{P1_CONTROLS}{p2}{OTHER_CONTROLS}{probes}{skin}{EXIT}");
        self.text(glyphs, (15.0, 67.0), 10.0, &controls, MUTED);
        self.text(glyphs, (15.0, 78.0), 10.0, SANDBOX, MUTED);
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
            OTHER_CONTROLS,
            SPRITES,
            VECTORS,
            SANDBOX,
            EXIT,
            "0123456789. ·活弹出局显示隐藏第对战中余震秒获胜平准备下一",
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
