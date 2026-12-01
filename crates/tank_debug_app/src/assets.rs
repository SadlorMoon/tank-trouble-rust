use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};

use tank_core::tank::{HULL_HALF_HEIGHT, HULL_HALF_WIDTH};
use tank_core::{ProjectileKind, WeaponKind};
use tiny_skia::{ColorU8, FilterQuality, IntRect, Pixmap, PixmapPaint, Transform};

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

#[derive(Clone, Copy)]
pub struct Team(usize);

// Red, green, blue and Laika. Each pair is the chassis and turret Color.setRGB value.
const COLORS: [(u32, u32); 4] = [
    (0xFF0000, 0xFF0000),
    (0x00FF00, 0x00FF00),
    (0x0000FF, 0x0000FF),
    (0x262626, 0x666666),
];

impl Team {
    pub fn player(id: usize, laika: bool) -> Self {
        Self(if id == 1 && laika { 3 } else { id.min(2) })
    }
}

type TeamSprites = [Sprite; COLORS.len()];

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
                "laika" | "effects" | "crates" | "projectiles" => {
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
        let skin = Self {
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
            || !self.extra_sprites.is_empty()
            || !self.turret_variants.is_empty())
        .then_some(self)
    }

    pub fn tank(&self, weapon: WeaponKind, toro: bool, team: Team) -> Option<[&Sprite; 2]> {
        let index = if toro { 6 } else { weapon_index(weapon) };
        Some([
            &self.hull.as_ref()?[team.0],
            &self.turrets[index].as_ref()?[team.0],
        ])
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
        assert_eq!(pack.sprites.len(), 99);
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
            assert_eq!(skin.turret_variants.len(), 22);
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
}
