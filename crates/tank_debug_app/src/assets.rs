use std::{
    borrow::Cow,
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};

use tank_core::tank::{HULL_HALF_HEIGHT, HULL_HALF_WIDTH};
use tank_core::{ProjectileKind, RenderSnapshot, WeaponKind};
use tiny_skia::{
    Color, ColorU8, FillRule, FilterQuality, IntRect, Paint, PathBuilder, Pixmap, PixmapPaint,
    Rect, Stroke, Transform,
};

const PIXELS_PER_UNIT: f32 = 4.0;
const WEAPONS: [&str; 9] = [
    "bullet",
    "laser",
    "frag",
    "gatling",
    "homing",
    "death_ray",
    "el_toro",
    "mine",
    "remote",
];

fn weapon_index(weapon: WeaponKind) -> usize {
    match weapon {
        WeaponKind::Bullet => 0,
        WeaponKind::Laser => 1,
        WeaponKind::Frag => 2,
        WeaponKind::Gatling => 3,
        WeaponKind::Homing => 4,
        WeaponKind::DeathRay => 5,
        WeaponKind::Mine => 7,
        WeaponKind::RcMissile => 8,
    }
}

pub struct Sprite {
    pub image: Pixmap,
    pub offset: (f32, f32),
}

impl Sprite {
    pub fn transform(&self, scale: f32, angle: f32, x: f32, y: f32) -> Transform {
        let (dx, dy) = self.offset;
        Transform::from_scale(scale / PIXELS_PER_UNIT, scale / PIXELS_PER_UNIT)
            .post_translate(dx * scale, dy * scale)
            .post_rotate(angle)
            .post_translate(x, y)
    }

    fn centered(image: Pixmap) -> Self {
        let offset = (
            image.width() as f32 / (-2.0 * PIXELS_PER_UNIT),
            image.height() as f32 / (-2.0 * PIXELS_PER_UNIT),
        );
        Self { image, offset }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Team(usize);

// 0..9 preserve exact classic + 8P + 2v2 indices; 10..17 extend to 16P FFA; 18 = Team Gold/Orange.
// Each pair is the chassis and turret Color.setRGB value.
const COLORS: [(u32, u32); 19] = [
    (0xFF0000, 0xFF0000), // 0: Red (P1 / Team 0)
    (0x00FF00, 0x00FF00), // 1: Green (P2 / Team 2)
    (0x0000FF, 0x0000FF), // 2: Blue (P3 / Team 1)
    (0x262626, 0x666666), // 3: Laika
    (0xE67E22, 0xE67E22), // 4: Orange (FFA slot 3)
    (0x9B30FF, 0x9B30FF), // 5: Purple (FFA slot 4)
    (0x00B8CC, 0x00B8CC), // 6: Cyan (FFA slot 5 / 2v2 Blue #2)
    (0xE62E8A, 0xE62E8A), // 7: Magenta (FFA slot 6)
    (0xC89B00, 0xC89B00), // 8: Gold (FFA slot 7)
    (0xFF5A2E, 0xFF5A2E), // 9: Coral-Red (2v2 Red #2)
    (0x14B896, 0x14B896), // 10: Teal (FFA slot 8)
    (0xFF5E52, 0xFF5E52), // 11: Coral (FFA slot 9)
    (0x4F46E5, 0x4F46E5), // 12: Indigo (FFA slot 10)
    (0x84CC16, 0x84CC16), // 13: Lime (FFA slot 11)
    (0x0EA5E9, 0x0EA5E9), // 14: Sky (FFA slot 12)
    (0xE11D48, 0xE11D48), // 15: Rose (FFA slot 13)
    (0xD97706, 0xD97706), // 16: Amber (FFA slot 14)
    (0xC026D3, 0xC026D3), // 17: Orchid (FFA slot 15)
    (0xE68A00, 0xE68A00), // 18: Team Gold/Orange (Team 3)
];

impl Team {
    pub fn player(id: usize, laika: bool) -> Self {
        Self(match (id % 16, laika) {
            (1, true) => 3,
            (0, _) => 0,
            (1, false) => 1,
            (2, _) => 2,
            (3, _) => 4,
            (4, _) => 5,
            (5, _) => 6,
            (6, _) => 7,
            (7, _) => 8,
            (8, _) => 10,
            (9, _) => 11,
            (10, _) => 12,
            (11, _) => 13,
            (12, _) => 14,
            (13, _) => 15,
            (14, _) => 16,
            _ => 17,
        })
    }

    pub fn for_team(team_id: u8) -> Self {
        match team_id % 4 {
            0 => Self(0),  // Red
            1 => Self(2),  // Blue
            2 => Self(1),  // Green
            _ => Self(18), // Gold/Orange
        }
    }

    pub fn player_for(id: usize, tank_count: usize, laika: bool) -> Self {
        if tank_count == 6 {
            Self(if id < 3 { 0 } else { 2 })
        } else {
            Self::player(id, laika)
        }
    }

    pub fn player_for_snapshot(id: usize, snapshot: &RenderSnapshot, laika: bool) -> Self {
        let count = snapshot.tanks().len();
        if snapshot.is_team_2v2()
            && snapshot.team_of(0) == Some(0)
            && snapshot.team_of(1) == Some(0)
            && snapshot.team_of(2) == Some(1)
            && snapshot.team_of(3) == Some(1)
        {
            return match id {
                0 => Self(0),
                1 => Self(9),
                2 => Self(2),
                _ => Self(6),
            };
        }
        if count == 6
            && (0..3).all(|i| snapshot.team_of(i) == Some(0))
            && (3..6).all(|i| snapshot.team_of(i) == Some(1))
        {
            return Self::player_for(id, count, laika);
        }
        if let Some(team_id) = snapshot.team_of(id) {
            return Self::for_team(team_id);
        }
        Self::player(id, laika)
    }
}

type TeamSprites = [Sprite; COLORS.len()];

#[allow(
    dead_code,
    reason = "Available to renderers with weapon animation state"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurretPose {
    Ready,
    Recoil(usize),
    Spin(usize),
    Spent,
    Charge(usize),
    Fire(usize),
}

impl TurretPose {
    fn variant(self, weapon: WeaponKind) -> Option<Cow<'static, str>> {
        let name = match (weapon, self) {
            (WeaponKind::Bullet, Self::Recoil(frame)) => {
                *["bullet_recoil", "bullet_recover"].get(frame)?
            }
            (WeaponKind::Frag, Self::Recoil(frame)) => *[
                "frag_recoil",
                "frag_recover_1",
                "frag_recover_2",
                "frag_recover_3",
            ]
            .get(frame)?,
            (WeaponKind::Gatling, Self::Spin(frame)) => {
                [None, Some("gatling_spin_2"), Some("gatling_spin_3")][frame % 3]?
            }
            (WeaponKind::Homing, Self::Spent) => "homing_spent",
            (WeaponKind::RcMissile, Self::Spent) => "remote_spent",
            (WeaponKind::DeathRay, Self::Charge(frame)) => {
                return numbered("death_ray_charge_", frame).map(Cow::Owned);
            }
            (WeaponKind::DeathRay, Self::Fire(frame)) => {
                return numbered("death_ray_fire_", frame).map(Cow::Owned);
            }
            _ => return None,
        };
        Some(Cow::Borrowed(name))
    }
}

fn numbered(prefix: &str, frame: usize) -> Option<String> {
    Some(format!("{prefix}{:02}", frame.checked_add(1)?))
}

#[allow(dead_code, reason = "Available to renderers with mine blink state")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MineFrame {
    Idle,
    ArmedLit,
    ArmedDark,
}

#[allow(dead_code, reason = "Available to renderers with pickup item state")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrateItem {
    Weapon(WeaponKind),
    ElToro,
    Shield,
}

#[allow(dead_code, reason = "Available to renderers with side-view HUD art")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudTank {
    Red,
    Black,
}

#[allow(dead_code, reason = "Available to renderers with Laika pose state")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaikaPose {
    Idle,
    Scoff,
    Growl,
    Blink,
}

impl LaikaPose {
    fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Scoff => "scoff",
            Self::Growl => "growl",
            Self::Blink => "blink",
        }
    }
}

#[derive(Clone, Copy)]
struct LegacyTurretFrame {
    frame: u8,
    background: u32,
    background_at: (i32, i32),
}

impl LegacyTurretFrame {
    const fn new(frame: u8, background: u32, x: i32, y: i32) -> Self {
        Self {
            frame,
            background,
            background_at: (x, y),
        }
    }
}

// Each exported frame has the same canvas. The one-frame background symbols
// are cropped individually, so their offsets are relative to that shared canvas.
const LEGACY_TURRETS: [LegacyTurretFrame; WEAPONS.len()] = [
    LegacyTurretFrame::new(1, 6, 60, 84),
    LegacyTurretFrame::new(5, 15, 55, 44),
    LegacyTurretFrame::new(7, 18, 60, 74),
    LegacyTurretFrame::new(13, 32, 60, 75),
    LegacyTurretFrame::new(17, 37, 60, 42),
    LegacyTurretFrame::new(20, 43, 60, 84),
    LegacyTurretFrame::new(33, 50, 60, 214),
    LegacyTurretFrame::new(35, 53, 35, 193),
    LegacyTurretFrame::new(37, 56, 60, 42),
];

#[derive(Default)]
pub struct Skin {
    hull: Option<TeamSprites>,
    turrets: [Option<TeamSprites>; WEAPONS.len()],
    pub crate_pickup: Option<Sprite>,
    crates: [Option<Sprite>; WEAPONS.len()],
    pub bullet: Option<Sprite>,
    frag: Option<Sprite>,
    fragment: Option<Sprite>,
    gatling: Option<Sprite>,
    homing: Option<TeamSprites>,
    remote: Option<TeamSprites>,
    mines: [Option<TeamSprites>; 2],
    mine_armed_off: Option<TeamSprites>,
    mine_blink_lit: Option<TeamSprites>,
    extra_sprites: BTreeMap<String, Sprite>,
    turret_variants: BTreeMap<String, TeamSprites>,
}

impl Skin {
    pub fn discover() -> Option<Self> {
        let custom = env::var_os("TANK_SKIN_DIR").filter(|path| !path.is_empty());
        let cwd = env::current_dir().ok();
        let exe = env::current_exe().ok();
        Self::search(
            custom.as_deref().map(Path::new),
            cwd.as_deref(),
            exe.as_deref().and_then(Path::parent),
        )
    }

    fn search(custom: Option<&Path>, cwd: Option<&Path>, exe_dir: Option<&Path>) -> Option<Self> {
        let roots = || cwd.into_iter().chain(exe_dir).flat_map(Path::ancestors);
        custom
            .and_then(Self::load)
            .or_else(|| {
                cwd.into_iter()
                    .chain(exe_dir)
                    .find_map(|dir| Self::load(&dir.join("assets/skins/custom")))
            })
            .or_else(|| {
                roots().find_map(|dir| Self::load(&dir.join("local_assets/skins/4399_original")))
            })
            .or_else(|| roots().find_map(|dir| Self::load_legacy(&dir.join("local_assets"))))
            .or_else(|| {
                // A linked worktree can keep its ignored assets in the main checkout.
                roots().find_map(linked_worktree_skin)
            })
    }

    pub fn load(root: &Path) -> Option<Self> {
        Pack::load(root)
            .and_then(|pack| Self::from_pack(&pack))
            .or_else(|| Self::load_legacy(root))
    }

    fn from_pack(pack: &Pack<'_>) -> Option<Self> {
        let mut skin = Self {
            hull: pack.tinted("tank/hull", true),
            turrets: WEAPONS.map(|name| pack.tinted(&format!("tank/turrets/{name}"), false)),
            crate_pickup: pack.sprite("crates/crate.png"),
            crates: WEAPONS.map(|name| pack.sprite(&format!("crates/{name}.png"))),
            bullet: pack.sprite("projectiles/bullet.png"),
            frag: pack.sprite("projectiles/frag.png"),
            fragment: pack.sprite("projectiles/fragment.png"),
            gatling: pack.sprite("projectiles/gatling.png"),
            homing: pack.tinted("projectiles/homing", false),
            remote: pack.tinted("projectiles/remote", false),
            mines: ["mine_idle", "mine_armed"]
                .map(|name| pack.tinted(&format!("projectiles/{name}"), false)),
            mine_armed_off: pack.tinted("projectiles/mine_armed_off", false),
            mine_blink_lit: pack.tinted("projectiles/mine_blink", false),
            ..Self::default()
        };
        for path in pack.sprites.keys() {
            let Some((folder, name)) = path.rsplit_once('/') else {
                continue;
            };
            match folder {
                "tank/turrets" => {
                    if let Some(variant) = name.strip_suffix("_base.png") {
                        if !WEAPONS.contains(&variant) {
                            if let Some(sprites) =
                                pack.tinted(&format!("{folder}/{variant}"), false)
                            {
                                skin.turret_variants.insert(variant.to_owned(), sprites);
                            }
                        }
                    } else if name.ends_with(".png") && !layer_file(name) {
                        if let Some(sprite) = pack.sprite(path) {
                            skin.extra_sprites.insert(path.to_owned(), sprite);
                        }
                    }
                }
                "laika" | "effects" | "crates" | "crates/icons" | "projectiles" | "hud" => {
                    let core = match folder {
                        "crates" => {
                            name == "crate.png"
                                || name
                                    .strip_suffix(".png")
                                    .is_some_and(|n| WEAPONS.contains(&n))
                        }
                        "projectiles" => matches!(
                            name,
                            "bullet.png" | "frag.png" | "fragment.png" | "gatling.png"
                        ),
                        _ => false,
                    };
                    if core || layer_file(name) {
                        continue;
                    }
                    if let Some(sprite) = pack.sprite(path) {
                        skin.extra_sprites.insert(path.to_owned(), sprite);
                    }
                }
                _ => {}
            }
        }
        if !skin.extra_sprites.contains_key("crates/shield.png") {
            if let Some(base) = skin.crate_pickup.as_ref() {
                if let Some(synth) = synthesize_shield_crate(base) {
                    skin.extra_sprites
                        .insert("crates/shield.png".to_owned(), synth);
                }
            }
        }
        skin.into_usable()
    }

    fn load_legacy(root: &Path) -> Option<Self> {
        let tank = root.join("gametank_sprites");
        let main = root.join("main_sprites");
        let crates = root.join("crate_sprites");
        let hull = (|| {
            let complete = png(&tank, "DefineSprite_4", 1)?;
            let background = png(&tank, "DefineSprite_2", 1)?;
            let offset = (-HULL_HALF_WIDTH as f32, -HULL_HALF_HEIGHT as f32);
            Some(team_sprites(&complete, &background, (2, 2), offset, true))
        })();
        let projectile = |symbol| png(&main, symbol, 1).map(Sprite::centered);
        let mut skin = Self {
            hull,
            turrets: LEGACY_TURRETS.map(|frame| load_turret(&tank, frame)),
            crate_pickup: png(&crates, "DefineSprite_13_crate", 1).map(Sprite::centered),
            crates: [0, 1, 2, 3, 4, 6, 5, 7, 8]
                .map(|frame| png(&crates, "DefineSprite_13_crate", frame).map(Sprite::centered)),
            bullet: projectile("DefineSprite_212_bullet"),
            frag: projectile("DefineSprite_217_fragbomb"),
            fragment: projectile("DefineSprite_219_fragbombfragment"),
            gatling: projectile("DefineSprite_221_gatlingBullet"),
            homing: load_missile(&main, "DefineSprite_225_homingbullet", "DefineSprite_223"),
            remote: load_missile(&main, "DefineSprite_237_rCMissile", "DefineSprite_235"),
            mines: [1, 2].map(|frame| load_mine(&main, frame)),
            ..Self::default()
        };
        if !skin.extra_sprites.contains_key("crates/shield.png") {
            if let Some(base) = skin.crate_pickup.as_ref() {
                if let Some(synth) = synthesize_shield_crate(base) {
                    skin.extra_sprites
                        .insert("crates/shield.png".to_owned(), synth);
                }
            }
        }
        skin.into_usable()
    }

    fn into_usable(self) -> Option<Self> {
        (self.hull.is_some()
            || self.turrets.iter().any(Option::is_some)
            || self.crate_pickup.is_some()
            || self.crates.iter().any(Option::is_some)
            || self.bullet.is_some()
            || self.frag.is_some()
            || self.fragment.is_some()
            || self.gatling.is_some()
            || self.homing.is_some()
            || self.remote.is_some()
            || self.mines.iter().any(Option::is_some)
            || self.mine_armed_off.is_some()
            || self.mine_blink_lit.is_some()
            || !self.extra_sprites.is_empty()
            || !self.turret_variants.is_empty())
        .then_some(self)
    }

    pub fn tank(&self, weapon: WeaponKind, toro: bool, team: Team) -> Option<[&Sprite; 2]> {
        self.tank_frame(weapon, toro, TurretPose::Ready, team)
    }

    pub fn projectile(&self, kind: ProjectileKind, team: Team) -> Option<&Sprite> {
        match kind {
            ProjectileKind::FragBomb => self.frag.as_ref(),
            ProjectileKind::Fragment => self.fragment.as_ref(),
            ProjectileKind::Gatling => self.gatling.as_ref(),
            ProjectileKind::Homing => self.homing.as_ref().map(|sprites| &sprites[team.0]),
            ProjectileKind::RcMissile => self.remote.as_ref().map(|sprites| &sprites[team.0]),
        }
    }

    pub fn mine(&self, active: bool, team: Team) -> Option<&Sprite> {
        Some(&self.mines[usize::from(active)].as_ref()?[team.0])
    }

    #[allow(dead_code, reason = "The current crate snapshot has no weapon field")]
    pub fn crate_for(&self, weapon: WeaponKind) -> Option<&Sprite> {
        if weapon == WeaponKind::Bullet {
            return self.crate_pickup.as_ref();
        }
        self.crates[weapon_index(weapon)].as_ref()
    }

    #[allow(
        dead_code,
        reason = "The current renderer uses the two mine states directly"
    )]
    pub fn mine_blink(&self, active_ticks: u32, team: Team) -> Option<&Sprite> {
        if (active_ticks % 20) >= 10 {
            if let Some(sprites) = &self.mine_armed_off {
                return Some(&sprites[team.0]);
            }
        }
        self.mine(true, team)
    }

    #[allow(
        dead_code,
        reason = "Supplementary art is available to future renderers"
    )]
    pub fn sprite_named(&self, path: &str) -> Option<&Sprite> {
        match path {
            "crates/crate.png" => self.crate_pickup.as_ref(),
            "projectiles/bullet.png" => self.bullet.as_ref(),
            "projectiles/frag.png" => self.frag.as_ref(),
            "projectiles/fragment.png" => self.fragment.as_ref(),
            "projectiles/gatling.png" => self.gatling.as_ref(),
            _ => {
                let crate_index = path
                    .strip_prefix("crates/")
                    .and_then(|name| name.strip_suffix(".png"))
                    .and_then(|name| WEAPONS.iter().position(|&weapon| weapon == name));
                if let Some(index) = crate_index {
                    return self.crates[index].as_ref();
                }
                self.extra_sprites.get(path)
            }
        }
    }

    #[allow(
        dead_code,
        reason = "The current renderer draws each weapon's ready frame"
    )]
    pub fn turret_variant(&self, name: &str, team: Team) -> Option<&Sprite> {
        Some(&self.turret_variants.get(name)?[team.0])
    }
}

#[allow(
    dead_code,
    reason = "Structured lookups for renderers with optional skin art"
)]
impl Skin {
    /// Selects a weapon pose. Animation phase indices start at zero.
    /// Missing or unsupported poses fall back to the weapon's ready frame.
    pub fn turret_frame(
        &self,
        weapon: WeaponKind,
        toro: bool,
        pose: TurretPose,
        team: Team,
    ) -> Option<&Sprite> {
        let index = if toro { 6 } else { weapon_index(weapon) };
        let ready = || self.turrets[index].as_ref().map(|sprites| &sprites[team.0]);
        if toro || pose == TurretPose::Ready {
            return ready();
        }
        pose.variant(weapon)
            .and_then(|name| {
                self.turret_variant(&name, team)
                    .or_else(|| self.sprite_named(&format!("tank/turrets/{name}.png")))
            })
            .or_else(ready)
    }

    /// Returns the hull and selected turret together, like `tank`.
    pub fn tank_frame(
        &self,
        weapon: WeaponKind,
        toro: bool,
        pose: TurretPose,
        team: Team,
    ) -> Option<[&Sprite; 2]> {
        Some([
            &self.hull.as_ref()?[team.0],
            self.turret_frame(weapon, toro, pose, team)?,
        ])
    }

    /// Uses the lit armed frame if a pack supplies no separate dark frame.
    pub fn mine_frame(&self, frame: MineFrame, team: Team) -> Option<&Sprite> {
        if frame == MineFrame::Idle {
            return self.mine(false, team);
        }
        self.mine_armed_off
            .as_ref()
            .filter(|_| frame == MineFrame::ArmedDark)
            .or(self.mine_blink_lit.as_ref())
            .map(|sprites| &sprites[team.0])
            .or_else(|| self.mine(true, team))
    }

    /// Returns a complete item crate, with the generic crate as fallback.
    pub fn crate_face(&self, item: CrateItem) -> Option<&Sprite> {
        match item {
            CrateItem::Weapon(weapon) => self.crates[weapon_index(weapon)].as_ref(),
            CrateItem::ElToro => self.crates[6].as_ref(),
            CrateItem::Shield => self.sprite_named("crates/shield.png"),
        }
        .or(self.crate_pickup.as_ref())
    }

    /// Returns the independent icon layer to draw over `crate_pickup`.
    pub fn crate_icon(&self, item: CrateItem) -> Option<&Sprite> {
        let name = match item {
            CrateItem::Weapon(weapon) => WEAPONS[weapon_index(weapon)],
            CrateItem::ElToro => "el_toro",
            CrateItem::Shield => "shield",
        };
        self.sprite_named(&format!("crates/icons/{name}.png"))
    }

    pub fn hud_tank(&self, tank: HudTank) -> Option<&Sprite> {
        self.sprite_named(match tank {
            HudTank::Red => "hud/tank_red.png",
            HudTank::Black => "hud/tank_black.png",
        })
    }

    pub fn laika(&self, pose: LaikaPose) -> Option<&Sprite> {
        self.sprite_named(&format!("laika/{}.png", pose.name()))
    }

    pub fn laika_portrait(&self, pose: LaikaPose) -> Option<&Sprite> {
        self.sprite_named(&format!("laika/head_{}.png", pose.name()))
    }

    pub fn laika_body(&self) -> Option<&Sprite> {
        self.sprite_named("laika/body.png")
    }

    pub fn hud_score_smoke(&self, frame: usize) -> Option<&Sprite> {
        let name = numbered("hud/score_smoke_", frame)?;
        self.sprite_named(&format!("{name}.png"))
    }

    pub fn hud_score_digit(&self, digit: u8) -> Option<&Sprite> {
        if digit > 9 {
            return None;
        }
        self.sprite_named(&format!("hud/score_digit_{digit}.png"))
    }
}

fn layer_file(name: &str) -> bool {
    ["_base.png", "_overlay.png", "_underlay.png"]
        .iter()
        .any(|suffix| name.ends_with(suffix))
}

struct Pack<'a> {
    root: &'a Path,
    pixels_per_unit: f32,
    sprites: BTreeMap<String, Json>,
}

impl<'a> Pack<'a> {
    fn load(root: &'a Path) -> Option<Self> {
        let source = fs::read_to_string(root.join("manifest.json")).ok()?;
        let mut rest = source.strip_prefix('\u{feff}').unwrap_or(&source);
        let Json::Object(mut fields) = Json::read(&mut rest, 0)? else {
            return None;
        };
        if !rest.trim().is_empty() || fields.remove("version")?.number()? != 1.0 {
            return None;
        }
        let pixels_per_unit = fields.remove("pixels_per_unit")?.number()?;
        let Json::Object(sprites) = fields.remove("sprites")? else {
            return None;
        };
        (pixels_per_unit > 0.0).then_some(Self {
            root,
            pixels_per_unit,
            sprites,
        })
    }

    fn part(&self, path: &str) -> Option<Part> {
        if !path.ends_with(".png")
            || path.split('/').any(|component| {
                component.is_empty()
                    || matches!(component, "." | "..")
                    || !component
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
            })
        {
            return None;
        }
        let Json::Object(fields) = self.sprites.get(path)? else {
            return None;
        };
        let density = match fields.get("pixels_per_unit") {
            Some(value) => value.number()?,
            None => self.pixels_per_unit,
        };
        if density <= 0.0 {
            return None;
        }
        let (x, y) = match fields.get("anchor") {
            Some(anchor) => {
                let (x, y) = anchor.pair()?;
                (-x / density, -y / density)
            }
            None => fields.get("offset")?.pair()?,
        };
        let origin = (x * PIXELS_PER_UNIT, y * PIXELS_PER_UNIT);
        let scale = PIXELS_PER_UNIT / density;
        if !origin.0.is_finite() || !origin.1.is_finite() || !scale.is_finite() {
            return None;
        }
        Some(Part {
            image: Pixmap::load_png(self.root.join(path)).ok()?,
            origin,
            scale,
        })
    }

    fn sprite(&self, path: &str) -> Option<Sprite> {
        let part = self.part(path)?;
        let offset = logical_offset(part.origin);
        if part.scale == 1.0 {
            return has_coverage(&part.image).then_some(Sprite {
                image: part.image,
                offset,
            });
        }
        let mut image = canvas(part.width(), part.height())?;
        part.draw(&mut image, part.origin);
        has_coverage(&image).then_some(Sprite { image, offset })
    }

    fn tinted(&self, name: &str, chassis: bool) -> Option<TeamSprites> {
        let mut base = self.part(&format!("{name}_base.png"))?;
        let overlay = self.part(&format!("{name}_overlay.png"))?;
        let underlay_path = format!("{name}_underlay.png");
        let underlay = if self.sprites.contains_key(&underlay_path) {
            Some(self.part(&underlay_path)?)
        } else {
            None
        };
        let (mut x, mut y) = base.origin;
        let (mut right, mut bottom) = (x + base.width(), y + base.height());
        for part in [&overlay].into_iter().chain(underlay.as_ref()) {
            x = x.min(part.origin.0);
            y = y.min(part.origin.1);
            right = right.max(part.origin.0 + part.width());
            bottom = bottom.max(part.origin.1 + part.height());
        }
        let origin = (x, y);
        let offset = logical_offset(origin);
        let mut background = canvas(right - x, bottom - y)?;
        if let Some(underlay) = underlay {
            underlay.draw(&mut background, origin);
        }
        let sprites = COLORS.map(|(body, turret)| {
            let mut image = background.clone();
            set_rgb(&mut base.image, if chassis { body } else { turret });
            base.draw(&mut image, origin);
            overlay.draw(&mut image, origin);
            Sprite { image, offset }
        });
        has_coverage(&sprites[0].image).then_some(sprites)
    }
}

fn logical_offset(origin: (f32, f32)) -> (f32, f32) {
    (origin.0 / PIXELS_PER_UNIT, origin.1 / PIXELS_PER_UNIT)
}

fn canvas(width: f32, height: f32) -> Option<Pixmap> {
    // Bound allocations from custom densities and widely separated layer origins.
    let (width, height) = (width.ceil(), height.ceil());
    if width <= 0.0 || height <= 0.0 || width * height > 16_777_216.0 {
        return None;
    }
    Pixmap::new(width as u32, height as u32)
}

struct Part {
    image: Pixmap,
    origin: (f32, f32),
    scale: f32,
}

impl Part {
    fn width(&self) -> f32 {
        self.image.width() as f32 * self.scale
    }

    fn height(&self) -> f32 {
        self.image.height() as f32 * self.scale
    }

    fn draw(&self, image: &mut Pixmap, origin: (f32, f32)) {
        let (x, y) = (self.origin.0 - origin.0, self.origin.1 - origin.1);
        let quality = if self.scale == 1.0 && x.fract() == 0.0 && y.fract() == 0.0 {
            FilterQuality::Nearest
        } else {
            FilterQuality::Bilinear
        };
        image.draw_pixmap(
            0,
            0,
            self.image.as_ref(),
            &PixmapPaint {
                quality,
                ..PixmapPaint::default()
            },
            Transform::from_scale(self.scale, self.scale).post_translate(x, y),
            None,
        );
    }
}

fn set_rgb(image: &mut Pixmap, rgb: u32) {
    let [_, r, g, b] = rgb.to_be_bytes();
    for pixel in image.pixels_mut() {
        *pixel = ColorU8::from_rgba(r, g, b, pixel.alpha()).premultiply();
    }
}

// The manifest needs a small JSON reader because this crate's dependency list is fixed.
enum Json {
    Object(BTreeMap<String, Self>),
    Array(Vec<Self>),
    Number(f32),
    Other,
}

impl Json {
    fn read(input: &mut &str, depth: u8) -> Option<Self> {
        if depth == 32 {
            return None;
        }
        *input = input.trim_start();
        match input.as_bytes().first()? {
            b'{' => {
                *input = &input[1..];
                let mut members = BTreeMap::new();
                if !take(input, "}") {
                    loop {
                        let key = json_string(input)?;
                        if !take(input, ":") {
                            return None;
                        }
                        if members.insert(key, Self::read(input, depth + 1)?).is_some() {
                            return None;
                        }
                        if take(input, "}") {
                            break;
                        }
                        if !take(input, ",") {
                            return None;
                        }
                    }
                }
                Some(Self::Object(members))
            }
            b'[' => {
                *input = &input[1..];
                let mut values = Vec::new();
                if !take(input, "]") {
                    loop {
                        values.push(Self::read(input, depth + 1)?);
                        if take(input, "]") {
                            break;
                        }
                        if !take(input, ",") {
                            return None;
                        }
                    }
                }
                Some(Self::Array(values))
            }
            b'"' => json_string(input).map(|_| Self::Other),
            b't' | b'f' | b'n' => {
                (take(input, "true") || take(input, "false") || take(input, "null"))
                    .then_some(Self::Other)
            }
            _ => json_number(input).map(Self::Number),
        }
    }

    fn number(&self) -> Option<f32> {
        match self {
            Self::Number(value) if value.is_finite() => Some(*value),
            _ => None,
        }
    }

    fn pair(&self) -> Option<(f32, f32)> {
        let Self::Array(values) = self else {
            return None;
        };
        let [x, y] = values.as_slice() else {
            return None;
        };
        Some((x.number()?, y.number()?))
    }
}

fn take(input: &mut &str, prefix: &str) -> bool {
    if let Some(rest) = input.trim_start().strip_prefix(prefix) {
        *input = rest;
        true
    } else {
        false
    }
}

fn json_number(input: &mut &str) -> Option<f32> {
    let original = *input;
    let mut rest = input.strip_prefix('-').unwrap_or(input);
    rest = match rest.strip_prefix('0') {
        Some(rest) => rest,
        None => after_digits(rest)?,
    };
    if let Some(fraction) = rest.strip_prefix('.') {
        rest = after_digits(fraction)?;
    }
    if let Some(exponent) = rest.strip_prefix(['e', 'E']) {
        rest = after_digits(exponent.strip_prefix(['+', '-']).unwrap_or(exponent))?;
    }
    *input = rest;
    original[..original.len() - rest.len()].parse().ok()
}

fn after_digits(input: &str) -> Option<&str> {
    let rest = input.trim_start_matches(|ch: char| ch.is_ascii_digit());
    (rest.len() < input.len()).then_some(rest)
}

fn json_string(input: &mut &str) -> Option<String> {
    if !take(input, "\"") {
        return None;
    }
    let mut output = String::new();
    let mut chars = input.chars();
    loop {
        let ch = match chars.next()? {
            '"' => {
                *input = chars.as_str();
                return Some(output);
            }
            '\\' => match chars.next()? {
                ch @ ('"' | '\\' | '/') => ch,
                'b' => '\x08',
                'f' => '\x0C',
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'u' => {
                    let first = hex_quad(&mut chars)?;
                    if (0xD800..=0xDBFF).contains(&first) {
                        if chars.next()? != '\\' || chars.next()? != 'u' {
                            return None;
                        }
                        char::decode_utf16([first, hex_quad(&mut chars)?])
                            .next()?
                            .ok()?
                    } else {
                        char::from_u32(u32::from(first))?
                    }
                }
                _ => return None,
            },
            ch if ch < ' ' => return None,
            ch => ch,
        };
        output.push(ch);
    }
}

fn hex_quad(chars: &mut std::str::Chars<'_>) -> Option<u16> {
    (0..4).try_fold(0, |value, _| {
        Some((value << 4) | chars.next()?.to_digit(16)? as u16)
    })
}

fn linked_worktree_skin(dir: &Path) -> Option<Skin> {
    let pointer = fs::read_to_string(dir.join(".git")).ok()?;
    let git_dir = dir.join(pointer.trim().strip_prefix("gitdir: ")?);
    let common = fs::read_to_string(git_dir.join("commondir")).ok()?;
    let common = git_dir.join(common.trim()).canonicalize().ok()?;
    Skin::load(&common.parent()?.join("local_assets"))
}

fn visible_png(path: PathBuf) -> Option<Pixmap> {
    let image = Pixmap::load_png(path).ok()?;
    has_coverage(&image).then_some(image)
}

fn has_coverage(image: &Pixmap) -> bool {
    image.pixels().iter().any(|p| p.alpha() > 0)
}

fn png(dir: &Path, symbol: &str, frame: u8) -> Option<Pixmap> {
    visible_png(dir.join(symbol).join(format!("{frame}.png")))
}

fn load_turret(dir: &Path, frame: LegacyTurretFrame) -> Option<TeamSprites> {
    let complete = png(dir, "DefineSprite_68", frame.frame)?;
    let background = png(dir, &format!("DefineSprite_{}", frame.background), 1)?;
    // The normal turret's y = -55 muzzle begins at exported row 84 and the
    // 61 x 81 chassis in the assembly export starts at (28, 142).
    let canvas_origin = (150, 304);
    let (mut left, mut top) = (complete.width(), complete.height());
    let (mut right, mut bottom) = (0, 0);
    for (y, row) in complete
        .pixels()
        .chunks_exact(complete.width() as usize)
        .enumerate()
    {
        for (x, _) in row
            .iter()
            .enumerate()
            .filter(|(_, pixel)| pixel.alpha() != 0)
        {
            left = left.min(x as u32);
            right = right.max(x as u32 + 1);
            top = top.min(y as u32);
            bottom = bottom.max(y as u32 + 1);
        }
    }
    let cropped = complete.clone_rect(IntRect::from_ltrb(
        left as i32,
        top as i32,
        right as i32,
        bottom as i32,
    )?)?;
    let offset = (
        (left as i32 - canvas_origin.0) as f32 / PIXELS_PER_UNIT,
        (top as i32 - canvas_origin.1) as f32 / PIXELS_PER_UNIT,
    );
    let (x, y) = frame.background_at;
    Some(team_sprites(
        &cropped,
        &background,
        (x - left as i32, y - top as i32),
        offset,
        false,
    ))
}

fn synthesize_shield_crate(base: &Sprite) -> Option<Sprite> {
    let mut pix = base.image.clone();
    let w = pix.width() as f32;
    let h = pix.height() as f32;
    if w <= 4.0 || h <= 4.0 {
        return None;
    }
    // Clear interior crate face and draw a crisp 4399-styled shield emblem (matching web/sprites4399.js)
    if let Some(rect) = Rect::from_xywh(w * 0.16, h * 0.16, w * 0.68, h * 0.68) {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(0xE6, 0xE6, 0xE6, 0xFF));
        pix.fill_rect(rect, &paint, Transform::identity(), None);
    }
    if let Some(outer) = PathBuilder::from_circle(w * 0.5, h * 0.5, w * 0.25) {
        let mut fill = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        fill.set_color(Color::from_rgba8(0x1A, 0x82, 0xFF, 0x4D));
        pix.fill_path(&outer, &fill, FillRule::Winding, Transform::identity(), None);

        let mut rim = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        rim.set_color(Color::from_rgba8(0x1A, 0x53, 0xFF, 0xFF));
        let stroke = Stroke {
            width: (w * 0.04).max(2.0),
            ..Stroke::default()
        };
        pix.stroke_path(&outer, &rim, &stroke, Transform::identity(), None);
    }
    if let Some(inner) = PathBuilder::from_circle(w * 0.5, h * 0.5, w * 0.14) {
        let mut wave = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        wave.set_color(Color::from_rgba8(0xFF, 0xFF, 0xFF, 0xFF));
        let stroke = Stroke {
            width: (w * 0.03).max(1.5),
            ..Stroke::default()
        };
        pix.stroke_path(&inner, &wave, &stroke, Transform::identity(), None);
    }
    Some(Sprite {
        image: pix,
        offset: base.offset,
    })
}

fn load_missile(dir: &Path, symbol: &str, mask: &str) -> Option<TeamSprites> {
    let complete = png(dir, symbol, 1)?;
    let white = png(dir, mask, 1)?;
    let mut background = Pixmap::new(complete.width(), complete.height())?;
    background.draw_pixmap(
        0,
        0,
        white.as_ref(),
        &PixmapPaint {
            quality: FilterQuality::Bilinear,
            ..PixmapPaint::default()
        },
        Transform::from_scale(
            complete.width() as f32 / white.width() as f32,
            complete.height() as f32 / white.height() as f32,
        ),
        None,
    );
    let offset = (-3.85, -5.25);
    Some(team_sprites(&complete, &background, (0, 0), offset, false))
}

fn load_mine(dir: &Path, frame: u8) -> Option<TeamSprites> {
    let complete = png(dir, "DefineSprite_234_mine", frame)?;
    let background = png(dir, "DefineSprite_228", 1)?;
    let offset = (-30.75, -26.65);
    Some(team_sprites(&complete, &background, (0, 0), offset, false))
}

fn team_sprites(
    complete: &Pixmap,
    background: &Pixmap,
    background_at: (i32, i32),
    offset: (f32, f32),
    chassis: bool,
) -> TeamSprites {
    // The flattened PNG is white background under the original overlay. Pull
    // out the transmitted white (bounded by the exported mask's alpha) and
    // replace it with the team RGB. Dark strokes and colored details stay in
    // the overlay, and the premultiplied alpha stays byte-for-byte unchanged.
    let tintable: Vec<_> = complete
        .pixels()
        .iter()
        .enumerate()
        .map(|(index, pixel)| {
            let x = (index % complete.width() as usize) as i32 - background_at.0;
            let y = (index / complete.width() as usize) as i32 - background_at.1;
            let base = background
                .pixel(x as u32, y as u32)
                .map_or(0, |p| p.alpha());
            let transmitted = if base == 255 {
                u16::from(base)
            } else {
                u16::from(base) * u16::from(255 - pixel.alpha()) / u16::from(255 - base)
            };
            let transmitted = transmitted.min(u16::from(base)) as u8;
            pixel
                .red()
                .min(pixel.green())
                .min(pixel.blue())
                .min(transmitted)
        })
        .collect();

    COLORS.map(|(body, turret)| {
        let rgb = if chassis { body } else { turret };
        let [_, r, g, b] = rgb.to_be_bytes();
        let mut image = complete.clone();
        for (rgba, &white) in image
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(&tintable)
        {
            for (channel, target) in rgba.iter_mut().zip([r, g, b]) {
                let removed = u16::from(white) * u16::from(255 - target);
                *channel -= ((removed + 127) / 255) as u8;
            }
        }
        Sprite { image, offset }
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tiny_skia::{Color, Point};

    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let temp = env::temp_dir().canonicalize().unwrap();
            loop {
                let path = temp.join(format!(
                    "tank-skin-test-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                match fs::create_dir(&path) {
                    Ok(()) => return Self(path),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(error) => panic!("{error}"),
                }
            }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            if self
                .0
                .canonicalize()
                .as_ref()
                .is_ok_and(|path| path == &self.0)
            {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
    }

    fn manifest(root: &Path, config: &str) {
        fs::create_dir_all(root).unwrap();
        fs::write(root.join("manifest.json"), config).unwrap();
    }

    fn write_png(root: &Path, name: &str, image: &Pixmap) {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        image.save_png(path).unwrap();
    }

    fn solid(root: &Path, name: &str, width: u32, height: u32, rgb: u32) {
        let [_, r, g, b] = rgb.to_be_bytes();
        let mut image = Pixmap::new(width, height).unwrap();
        image.fill(Color::from_rgba8(r, g, b, 255));
        write_png(root, name, &image);
    }

    fn original_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local_assets/skins/4399_original")
    }

    #[test]
    fn loads_original_pack_with_all_gameplay_sprites_and_variants() {
        let root = original_root();
        // The baseline is generated locally and gitignored.
        if !root.join("manifest.json").is_file() {
            assert!(env::var_os("TANK_TEST_REQUIRE_ORIGINAL").is_none());
            return;
        }
        let pack = Pack::load(&root).unwrap();
        assert_eq!(pack.pixels_per_unit, 4.0);
        assert!(pack.sprites.len() >= 99);
        for path in pack.sprites.keys() {
            let part = pack
                .part(path)
                .unwrap_or_else(|| panic!("could not read {path}"));
            let Json::Object(fields) = &pack.sprites[path] else {
                panic!("invalid sprite entry for {path}");
            };
            assert_eq!(
                fields["size"].pair(),
                Some((part.image.width() as f32, part.image.height() as f32)),
                "{path}"
            );
            assert_eq!(
                fields["offset"].pair(),
                Some(logical_offset(part.origin)),
                "{path}"
            );
        }
        let skin = Skin::load(&root).unwrap();
        let weapon_kinds = [
            WeaponKind::Bullet,
            WeaponKind::Laser,
            WeaponKind::Frag,
            WeaponKind::Gatling,
            WeaponKind::Homing,
            WeaponKind::DeathRay,
            WeaponKind::Mine,
            WeaponKind::RcMissile,
        ];
        let pts = [
            ProjectileKind::FragBomb,
            ProjectileKind::Fragment,
            ProjectileKind::Gatling,
            ProjectileKind::Homing,
            ProjectileKind::RcMissile,
        ];
        for team in [
            Team::player(0, false),
            Team(1),
            Team(2),
            Team::player(1, true),
        ] {
            for weapon in weapon_kinds {
                assert!(skin.tank(weapon, false, team).is_some());
                assert!(skin.crate_for(weapon).is_some());
            }
            assert!(skin.tank(WeaponKind::Bullet, true, team).is_some());
            for kind in pts {
                assert!(skin.projectile(kind, team).is_some());
            }
            assert!(skin.mine(false, team).is_some());
            let armed = skin.mine(true, team).unwrap();
            let off = skin.mine_blink(10, team).unwrap();
            assert_ne!(armed.image.data(), off.image.data());
            assert!(std::ptr::eq(skin.mine_blink(9, team).unwrap(), armed));
            assert!(std::ptr::eq(skin.mine_blink(19, team).unwrap(), off));
            assert!(std::ptr::eq(skin.mine_blink(20, team).unwrap(), armed));
            assert!(skin.turret_variants.len() >= 22);
            assert!(skin.turret_variant("homing_spent", team).is_some());
        }
        assert_eq!(skin.bullet.as_ref().unwrap().image.width(), 20);
        assert_ne!(
            skin.crate_pickup.as_ref().unwrap().image.data(),
            skin.crate_for(WeaponKind::Laser).unwrap().image.data()
        );
        for path in [
            "crates/el_toro.png",
            "crates/unlabeled_target.png",
            "crates/unlabeled_triangles.png",
            "tank/turrets/unlabeled_frame_40.png",
            "tank/turrets/untinted_frame_43.png",
            "projectiles/electric.png",
            "effects/scope_cross.png",
            "laika/idle.png",
            "laika/scoff.png",
            "laika/growl.png",
            "laika/blink.png",
        ] {
            assert!(skin.sprite_named(path).is_some(), "could not load {path}");
        }
        let portraits = ["idle", "scoff", "growl", "blink"].map(|pose| {
            &skin
                .sprite_named(&format!("laika/{pose}.png"))
                .unwrap()
                .image
        });
        for (index, portrait) in portraits.iter().enumerate() {
            for previous in &portraits[..index] {
                assert_ne!(portrait.data(), previous.data());
            }
        }
        let [hull, turret] = skin.tank(WeaponKind::Bullet, false, Team(0)).unwrap();
        assert_eq!(hull.offset, (-30.5, -40.5));
        assert_eq!((hull.image.width(), hull.image.height()), (244, 324));
        assert_eq!(turret.offset, (-22.75, -55.0));
        assert_eq!((turret.image.width(), turret.image.height()), (182, 311));
        assert_eq!(
            skin.tank(WeaponKind::Laser, false, Team(0)).unwrap()[1].offset,
            (-24.0, -65.25)
        );
        assert_eq!(
            skin.projectile(ProjectileKind::Fragment, Team(0))
                .unwrap()
                .offset,
            (-1.5, -1.75)
        );
        assert_eq!(
            skin.projectile(ProjectileKind::Homing, Team(0))
                .unwrap()
                .offset,
            (-4.0, -6.5)
        );
        assert_eq!(skin.mine(false, Team(0)).unwrap().offset, (-31.0, -23.75));
    }

    #[test]
    fn selects_animation_frames_and_complete_crates_from_original_pack() {
        let root = original_root();
        if !root.join("manifest.json").is_file() {
            assert!(env::var_os("TANK_TEST_REQUIRE_ORIGINAL").is_none());
            return;
        }
        let skin = Skin::load(&root).unwrap();
        use TurretPose::{Fire, Ready, Recoil, Spent, Spin};
        use WeaponKind::{Bullet, DeathRay, Frag, Gatling, Homing, RcMissile};
        let team = Team::player(1, true);
        for (weapon, pose, name) in [
            (Bullet, Recoil(0), "bullet_recoil"),
            (Bullet, Recoil(1), "bullet_recover"),
            (Frag, Recoil(0), "frag_recoil"),
            (Frag, Recoil(1), "frag_recover_1"),
            (Frag, Recoil(2), "frag_recover_2"),
            (Frag, Recoil(3), "frag_recover_3"),
            (Gatling, Spin(1), "gatling_spin_2"),
            (Gatling, Spin(2), "gatling_spin_3"),
            (Gatling, Spin(4), "gatling_spin_2"),
            (Homing, Spent, "homing_spent"),
            (RcMissile, Spent, "remote_spent"),
        ] {
            let [hull, turret] = skin.tank_frame(weapon, false, pose, team).unwrap();
            assert!(std::ptr::eq(
                hull,
                skin.tank(weapon, false, team).unwrap()[0]
            ));
            assert!(std::ptr::eq(
                turret,
                skin.turret_variant(name, team).unwrap()
            ));
        }
        for frame in 0..11 {
            let fire = skin
                .turret_frame(DeathRay, false, Fire(frame), team)
                .unwrap();
            let name = format!("death_ray_fire_{:02}", frame + 1);
            assert!(std::ptr::eq(
                fire,
                skin.turret_variant(&name, team).unwrap()
            ));
        }
        let gatling = skin.turret_frame(Gatling, false, Ready, team).unwrap();
        assert!(std::ptr::eq(
            gatling,
            skin.turret_frame(Gatling, false, Spin(3), team).unwrap()
        ));
        let toro = skin.tank(Bullet, true, team).unwrap()[1];
        assert!(std::ptr::eq(
            toro,
            skin.turret_frame(Bullet, true, Recoil(0), team).unwrap()
        ));

        let lit = skin.mine_frame(MineFrame::ArmedLit, team).unwrap();
        let dark = skin.mine_frame(MineFrame::ArmedDark, team).unwrap();
        assert_ne!(lit.image, dark.image);
        assert!(std::ptr::eq(dark, skin.mine_blink(10, team).unwrap()));
        assert!(std::ptr::eq(
            skin.mine_frame(MineFrame::Idle, team).unwrap(),
            skin.mine(false, team).unwrap()
        ));
        for weapon in WeaponKind::IMPLEMENTED_SPECIALS {
            assert!(std::ptr::eq(
                skin.crate_face(CrateItem::Weapon(weapon)).unwrap(),
                skin.crate_for(weapon).unwrap()
            ));
        }
        assert!(std::ptr::eq(
            skin.crate_face(CrateItem::ElToro).unwrap(),
            skin.sprite_named("crates/el_toro.png").unwrap()
        ));
        for pose in [
            LaikaPose::Idle,
            LaikaPose::Scoff,
            LaikaPose::Growl,
            LaikaPose::Blink,
        ] {
            assert!(skin.laika(pose).is_some());
        }
    }

    #[test]
    fn loads_registered_optional_sprites_and_skips_missing_or_invalid_entries() {
        let temp = TempDir::new();
        let mut paths = [
            "tank/turrets/death_ray_charge_01.png",
            "crates/crate.png",
            "crates/shield.png",
            "projectiles/mine_blink_base.png",
            "projectiles/mine_blink_overlay.png",
            "hud/tank_red.png",
            "hud/tank_black.png",
            "hud/score_smoke_01.png",
            "hud/score_smoke_02.png",
            "laika/body.png",
        ]
        .map(str::to_owned)
        .to_vec();
        paths.extend((0..=9).map(|digit| format!("hud/score_digit_{digit}.png")));
        paths.extend(
            ["idle", "scoff", "growl", "blink"].map(|pose| format!("laika/head_{pose}.png")),
        );
        paths.extend(
            WEAPONS
                .into_iter()
                .chain(["shield"])
                .map(|name| format!("crates/icons/{name}.png")),
        );
        let entries = paths
            .iter()
            .map(|path| format!(r#""{path}":{{"anchor":[3,7],"pixels_per_unit":8}}"#))
            .collect::<Vec<_>>()
            .join(",");
        manifest(
            &temp.0,
            &format!(r#"{{"version":1,"pixels_per_unit":4,"sprites":{{{entries}}}}}"#),
        );
        let mut sample = Pixmap::new(12, 20).unwrap();
        sample.fill_rect(
            tiny_skia::Rect::from_xywh(2.0, 2.0, 8.0, 16.0).unwrap(),
            &tiny_skia::Paint::default(),
            Transform::identity(),
            None,
        );
        for path in paths {
            write_png(&temp.0, &path, &sample);
        }
        fs::write(temp.0.join("hud/score_smoke_02.png"), b"invalid PNG").unwrap();
        let skin = Skin::load(&temp.0).unwrap();
        let team = Team::player(0, false);
        let registered = |sprite: Option<&Sprite>| {
            let sprite = sprite.unwrap();
            assert_eq!((sprite.image.width(), sprite.image.height()), (6, 10));
            assert_eq!(sprite.offset, (-0.375, -0.875));
            assert_eq!(sprite.image.pixel(0, 0).unwrap().alpha(), 0);
            assert_eq!(sprite.image.pixel(2, 2).unwrap().alpha(), 255);
        };
        registered(skin.turret_frame(WeaponKind::DeathRay, false, TurretPose::Charge(0), team));
        assert!(skin
            .turret_frame(WeaponKind::DeathRay, false, TurretPose::Charge(1), team)
            .is_none());
        registered(skin.mine_frame(MineFrame::ArmedLit, team));
        registered(skin.mine_frame(MineFrame::ArmedDark, team));
        assert!(skin.mine_blink(10, team).is_none());
        registered(skin.crate_face(CrateItem::Shield));
        for item in [WeaponKind::Bullet]
            .into_iter()
            .chain(WeaponKind::IMPLEMENTED_SPECIALS)
            .map(CrateItem::Weapon)
            .chain([CrateItem::ElToro, CrateItem::Shield])
        {
            registered(skin.crate_icon(item));
        }
        for tank in [HudTank::Red, HudTank::Black] {
            registered(skin.hud_tank(tank));
        }
        for pose in [
            LaikaPose::Idle,
            LaikaPose::Scoff,
            LaikaPose::Growl,
            LaikaPose::Blink,
        ] {
            registered(skin.laika_portrait(pose));
            assert!(skin.laika(pose).is_none());
        }
        registered(skin.laika_body());
        registered(skin.hud_score_smoke(0));
        assert!(skin.hud_score_smoke(1).is_none());
        assert!(skin.hud_score_smoke(usize::MAX).is_none());
        for digit in 0..=9 {
            registered(skin.hud_score_digit(digit));
        }
        assert!(skin.hud_score_digit(10).is_none());
    }

    #[test]
    fn uses_ready_art_or_none_with_legacy_and_empty_skins() {
        let temp = TempDir::new();
        solid(
            &temp.0,
            "gametank_sprites/DefineSprite_68/1.png",
            80,
            100,
            0x112233,
        );
        solid(
            &temp.0,
            "gametank_sprites/DefineSprite_6/1.png",
            1,
            1,
            0x101010,
        );
        solid(
            &temp.0,
            "crate_sprites/DefineSprite_13_crate/1.png",
            2,
            2,
            0x223344,
        );
        let legacy = Skin::load(&temp.0).unwrap();
        let team = Team::player(0, false);
        let ready = legacy
            .turret_frame(WeaponKind::Bullet, false, TurretPose::Ready, team)
            .unwrap();
        let recoil = legacy
            .turret_frame(WeaponKind::Bullet, false, TurretPose::Recoil(0), team)
            .unwrap();
        assert!(std::ptr::eq(ready, recoil));
        assert!(std::ptr::eq(
            legacy.crate_face(CrateItem::Shield).unwrap(),
            legacy.crate_pickup.as_ref().unwrap()
        ));
        for skin in [legacy, Skin::default()] {
            assert!(skin
                .tank_frame(WeaponKind::Bullet, false, TurretPose::Recoil(99), team)
                .is_none());
            assert!(skin.mine_frame(MineFrame::ArmedDark, team).is_none());
            assert!(skin.crate_icon(CrateItem::Shield).is_none());
            assert!(skin.hud_tank(HudTank::Red).is_none());
            assert!(skin.laika(LaikaPose::Idle).is_none());
            assert!(skin.laika_portrait(LaikaPose::Idle).is_none());
            assert!(skin.laika_body().is_none());
            assert!(skin.hud_score_smoke(0).is_none());
            assert!(skin.hud_score_digit(0).is_none());
        }
    }

    #[test]
    fn discovery_uses_directory_precedence_and_keeps_missing_sprites_optional() {
        let temp = TempDir::new();
        let cwd = temp.0.join("cwd");
        let exe = temp.0.join("exe");
        let explicit = temp.0.join("explicit");
        let cwd_custom = cwd.join("assets/skins/custom");
        let exe_custom = exe.join("assets/skins/custom");
        let original = cwd.join("local_assets/skins/4399_original");
        let legacy = cwd.join("local_assets");
        let load =
            |explicit: Option<&Path>| Skin::search(explicit, Some(&cwd), Some(&exe)).unwrap();
        solid(
            &legacy,
            "main_sprites/DefineSprite_212_bullet/1.png",
            1,
            1,
            0x010101,
        );
        assert_eq!(load(None).bullet.unwrap().image.width(), 1);
        let config = r#"{"version":1,"pixels_per_unit":4,"sprites":{
            "projectiles/bullet.png":{"anchor":[1,1]},
            "projectiles/frag.png":{"anchor":[1,1]},
            "projectiles/homing_base.png":{"anchor":[1,1]},
            "projectiles/homing_overlay.png":{"anchor":[1,1]}
        }}"#;
        for (index, root) in [&original, &exe_custom, &cwd_custom, &explicit]
            .into_iter()
            .enumerate()
        {
            manifest(root, config);
            solid(
                root,
                "projectiles/bullet.png",
                index as u32 + 2,
                2,
                0x112233,
            );
            solid(root, "projectiles/homing_base.png", 2, 2, 0xFFFFFF);
            fs::write(root.join("projectiles/frag.png"), b"not a PNG").unwrap();
            let picked = load((root == &explicit).then_some(root.as_path()));
            assert_eq!(picked.bullet.unwrap().image.width(), index as u32 + 2);
            assert!(picked.frag.is_none());
            assert!(picked.homing.is_none());
            assert!(picked.crate_pickup.is_none());
        }
        manifest(
            &explicit,
            r#"{"version":2,"pixels_per_unit":4,"sprites":{}}"#,
        );
        assert_eq!(load(Some(&explicit)).bullet.unwrap().image.width(), 4);
    }

    #[test]
    fn uses_per_sprite_density_and_registrations_before_rotation() {
        let temp = TempDir::new();
        manifest(
            &temp.0,
            r#"{
            "designer": "重绘 \uD83C\uDFA8",
            "version": 1, "pixels_per_unit": 8.0e0, "sprites": {
                "projectiles\/bullet.png": {"anchor": [3, 7]},
                "projectiles/frag.png": {"offset": [-2.5, 1.25], "pixels_per_unit": 4},
                "tank/hull_base.png": {"anchor": [2, 2]},
                "tank/hull_overlay.png": {"offset": [0.25, -0.5], "pixels_per_unit": 4}
            }
        }"#,
        );
        solid(&temp.0, "projectiles/bullet.png", 12, 20, 0x123456);
        solid(&temp.0, "projectiles/frag.png", 4, 6, 0x654321);
        solid(&temp.0, "tank/hull_base.png", 4, 4, 0x555555);
        solid(&temp.0, "tank/hull_overlay.png", 2, 2, 0xEEEEEE);
        let skin = Skin::load(&temp.0).unwrap();
        let bullet = skin.bullet.unwrap();
        assert_eq!((bullet.image.width(), bullet.image.height()), (6, 10));
        assert_eq!(bullet.offset, (-0.375, -0.875));
        let transform = bullet.transform(3.0, 90.0, 123.0, 77.0);
        let mut anchor = Point::from_xy(1.5, 3.5);
        transform.map_point(&mut anchor);
        assert!((anchor.x - 123.0).abs() < 1e-5 && (anchor.y - 77.0).abs() < 1e-5);
        let mut right = Point::from_xy(5.5, 3.5);
        transform.map_point(&mut right);
        assert!((right.x - 123.0).abs() < 1e-5 && (right.y - 80.0).abs() < 1e-5);
        assert_eq!(skin.frag.unwrap().offset, (-2.5, 1.25));
        let [hull, ..] = skin.hull.unwrap();
        assert_eq!(hull.offset, (-0.25, -0.5));
        assert_eq!((hull.image.width(), hull.image.height()), (4, 3));
        assert_eq!(hull.image.pixel(2, 0).unwrap().red(), 0xEE);
        assert_eq!(hull.image.pixel(0, 2).unwrap().red(), 0xFF);
    }

    #[test]
    fn set_rgb_preserves_coverage_and_composites_the_original_overlay() {
        let temp = TempDir::new();
        manifest(
            &temp.0,
            r#"{"version":1,"pixels_per_unit":4,"sprites":{
            "tank/hull_base.png":{"anchor":[0,0]}, "tank/hull_overlay.png":{"anchor":[0,0]}
        }}"#,
        );
        let image = |pixels: &[[u8; 4]]| {
            let mut image = Pixmap::new(pixels.len() as u32, 1).unwrap();
            for (pixel, &[r, g, b, a]) in image.pixels_mut().iter_mut().zip(pixels) {
                *pixel = ColorU8::from_rgba(r, g, b, a).premultiply();
            }
            image
        };
        let base = image(&[
            [211, 151, 51, 255],
            [255, 255, 255, 255],
            [255, 255, 255, 255],
            [255, 255, 255, 255],
            [255, 255, 255, 255],
            [91, 83, 75, 128],
            [0, 0, 0, 0],
        ]);
        let overlay = image(&[
            [0, 0, 0, 0],
            [255, 255, 255, 255],
            [0, 0, 0, 255],
            [77, 64, 51, 255],
            [0, 0, 0, 128],
            [0, 0, 0, 0],
            [255, 255, 255, 64],
        ]);
        write_png(&temp.0, "tank/hull_base.png", &base);
        write_png(&temp.0, "tank/hull_overlay.png", &overlay);
        let pack = Pack::load(&temp.0).unwrap();
        let teams = pack.tinted("tank/hull", true).unwrap();
        for (sprite, (rgb, _)) in teams.into_iter().zip(COLORS) {
            let [_, r, g, b] = rgb.to_be_bytes();
            let data = sprite.image.pixels();
            assert_eq!(data[0], ColorU8::from_rgba(r, g, b, 255).premultiply());
            assert_eq!(data[1..4], overlay.pixels()[1..4]);
            assert_eq!(
                data[4],
                ColorU8::from_rgba(r / 2, g / 2, b / 2, 255).premultiply()
            );
            assert_eq!(data[5], ColorU8::from_rgba(r, g, b, 128).premultiply());
            assert_eq!(data[6], overlay.pixels()[6]);
        }
        // A deliberately transparent tint mask permits fixed-color custom art.
        write_png(&temp.0, "tank/hull_base.png", &Pixmap::new(7, 1).unwrap());
        let teams = pack.tinted("tank/hull", true).unwrap();
        assert!(teams.iter().all(|sprite| sprite.image == overlay));
    }

    #[test]
    fn eight_player_team_palette_maps_distinct_slots_and_preserves_classic_modes() {
        assert_eq!(Team::player(0, false), Team(0));
        assert_eq!(Team::player(1, false), Team(1));
        assert_eq!(Team::player(1, true), Team(3));
        assert_eq!(Team::player(2, false), Team(2));
        assert_eq!(Team::player(3, false), Team(4));
        assert_eq!(Team::player(4, false), Team(5));
        assert_eq!(Team::player(5, false), Team(6));
        assert_eq!(Team::player(6, false), Team(7));
        assert_eq!(Team::player(7, false), Team(8));

        let teams_8p: Vec<Team> = (0..8).map(|id| Team::player_for(id, 8, false)).collect();
        for (i, a) in teams_8p.iter().enumerate() {
            for b in &teams_8p[i + 1..] {
                assert_ne!(a, b);
            }
        }
        // 3v3 stays red vs blue
        for id in 0..3 {
            assert_eq!(Team::player_for(id, 6, false), Team(0));
        }
        for id in 3..6 {
            assert_eq!(Team::player_for(id, 6, false), Team(2));
        }

        // 2v2 uses distinct Red-family (Red #1 = 0, Coral-Red #2 = 9) vs Blue-family (Blue #1 = 2, Cyan-Blue #2 = 6)
        let battle_2v2 = tank_core::Battle::new_configured_round(
            4,
            tank_core::BattleSettings::default().with_crates(tank_core::CrateSettings::default()),
            None,
            0x2026,
            true,
            true,
        )
        .unwrap();
        let snap = battle_2v2.snapshot();
        assert_eq!(Team::player_for_snapshot(0, &snap, true), Team(0));
        assert_eq!(Team::player_for_snapshot(1, &snap, true), Team(9));
        assert_eq!(Team::player_for_snapshot(2, &snap, true), Team(2));
        assert_eq!(Team::player_for_snapshot(3, &snap, true), Team(6));

        // 16-player FFA palette gives 16 distinct team sprite indices
        let teams_16p: Vec<Team> = (0..16).map(|id| Team::player(id, false)).collect();
        for (i, a) in teams_16p.iter().enumerate() {
            for b in &teams_16p[i + 1..] {
                assert_ne!(a, b);
            }
        }

        // Custom 4-team battle (0=Red, 1=Blue, 2=Green, 3=Gold) maps via snapshot.team_of
        let mut custom = tank_core::Battle::new_random_round(
            4,
            tank_core::BattleSettings::default(),
            None,
            0x4399,
        )
        .unwrap();
        custom.set_custom_teams(&[0, 1, 2, 3]).unwrap();
        let csnap = custom.snapshot();
        assert_eq!(Team::player_for_snapshot(0, &csnap, true), Team(0));
        assert_eq!(Team::player_for_snapshot(1, &csnap, true), Team(2));
        assert_eq!(Team::player_for_snapshot(2, &csnap, true), Team(1));
        assert_eq!(Team::player_for_snapshot(3, &csnap, true), Team(18));
    }
}
