use std::{env, fs, path::Path};

use tank_core::tank::{HULL_HALF_HEIGHT, HULL_HALF_WIDTH};
use tank_core::{ProjectileKind, WeaponKind};
use tiny_skia::{FilterQuality, IntRect, Pixmap, PixmapPaint, Transform};

const PIXELS_PER_UNIT: f32 = 4.0;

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
struct TurretFrame {
    frame: u8,
    background: u32,
    background_at: (i32, i32),
}

impl TurretFrame {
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
const TURRETS: [TurretFrame; 9] = [
    TurretFrame::new(1, 6, 60, 84),
    TurretFrame::new(5, 15, 55, 44),
    TurretFrame::new(7, 18, 60, 74),
    TurretFrame::new(13, 32, 60, 75),
    TurretFrame::new(17, 37, 60, 42),
    TurretFrame::new(20, 43, 60, 84),
    TurretFrame::new(33, 50, 60, 214),
    TurretFrame::new(35, 53, 35, 193),
    TurretFrame::new(37, 56, 60, 42),
];

pub struct Skin {
    hull: Option<TeamSprites>,
    turrets: [Option<TeamSprites>; TURRETS.len()],
    pub crate_pickup: Option<Sprite>,
    pub bullet: Option<Sprite>,
    frag: Option<Sprite>,
    fragment: Option<Sprite>,
    gatling: Option<Sprite>,
    homing: Option<TeamSprites>,
    remote: Option<TeamSprites>,
    mines: [Option<TeamSprites>; 2],
}

impl Skin {
    pub fn discover() -> Option<Self> {
        let cwd = env::current_dir().ok();
        let exe = env::current_exe().ok();
        Self::search(cwd.as_deref(), exe.as_deref().and_then(Path::parent))
    }

    fn search(cwd: Option<&Path>, exe_dir: Option<&Path>) -> Option<Self> {
        let exe_ancestors = || exe_dir.into_iter().flat_map(Path::ancestors);
        cwd.into_iter()
            .chain(exe_ancestors())
            .find_map(|dir| Self::load(&dir.join("local_assets")))
            .or_else(|| {
                // A linked worktree can keep its ignored assets in the main checkout.
                cwd.into_iter()
                    .flat_map(Path::ancestors)
                    .chain(exe_ancestors())
                    .find_map(linked_worktree_skin)
            })
    }

    pub fn load(root: &Path) -> Option<Self> {
        if !root.is_dir() {
            return None;
        }
        let tank = root.join("gametank_sprites");
        let main = root.join("main_sprites");
        let hull = (|| {
            let complete = png(&tank, "DefineSprite_4", 1)?;
            let background = png(&tank, "DefineSprite_2", 1)?;
            let offset = (-HULL_HALF_WIDTH as f32, -HULL_HALF_HEIGHT as f32);
            Some(team_sprites(&complete, &background, (2, 2), offset, true))
        })();
        let projectile = |symbol| png(&main, symbol, 1).map(Sprite::centered);
        let skin = Self {
            hull,
            turrets: TURRETS.map(|frame| load_turret(&tank, frame)),
            crate_pickup: png(&root.join("crate_sprites"), "DefineSprite_13_crate", 1)
                .map(Sprite::centered),
            bullet: projectile("DefineSprite_212_bullet"),
            frag: projectile("DefineSprite_217_fragbomb"),
            fragment: projectile("DefineSprite_219_fragbombfragment"),
            gatling: projectile("DefineSprite_221_gatlingBullet"),
            homing: load_missile(&main, "DefineSprite_225_homingbullet", "DefineSprite_223"),
            remote: load_missile(&main, "DefineSprite_237_rCMissile", "DefineSprite_235"),
            mines: [1, 2].map(|frame| load_mine(&main, frame)),
        };
        (skin.hull.is_some()
            || skin.turrets.iter().any(Option::is_some)
            || skin.crate_pickup.is_some()
            || skin.bullet.is_some()
            || skin.frag.is_some()
            || skin.fragment.is_some()
            || skin.gatling.is_some()
            || skin.homing.is_some()
            || skin.remote.is_some()
            || skin.mines.iter().any(Option::is_some))
        .then_some(skin)
    }

    pub fn tank(&self, weapon: WeaponKind, toro: bool, team: Team) -> Option<[&Sprite; 2]> {
        let index = if toro {
            6
        } else {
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
        };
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
}

fn linked_worktree_skin(dir: &Path) -> Option<Skin> {
    let pointer = fs::read_to_string(dir.join(".git")).ok()?;
    let git_dir = dir.join(pointer.trim().strip_prefix("gitdir: ")?);
    let common = fs::read_to_string(git_dir.join("commondir")).ok()?;
    let common = git_dir.join(common.trim()).canonicalize().ok()?;
    Skin::load(&common.parent()?.join("local_assets"))
}

fn png(dir: &Path, symbol: &str, frame: u8) -> Option<Pixmap> {
    let image = Pixmap::load_png(dir.join(symbol).join(format!("{frame}.png"))).ok()?;
    image
        .pixels()
        .iter()
        .any(|p| p.alpha() > 0)
        .then_some(image)
}

fn load_turret(dir: &Path, frame: TurretFrame) -> Option<TeamSprites> {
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
