//! Pure-Rust PNG skin decoding, 19-color tint compositing (`base + overlay` into straight
//! RGBA [`BitmapRgba`]), anchor/density registration (`PIXELS_PER_UNIT = 4.0`), and sprite
//! lookup tables ported from `2af1767`.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::atomic::{AtomicU32, Ordering};

use tank_core::{ProjectileKind, RenderSnapshot, WeaponKind};

use crate::painter::{Affine2d, BitmapRgba, Painter, Rgba, SpriteId};
use crate::RawAssetPack;

pub const PIXELS_PER_UNIT: f32 = 4.0;

/// Complete list of PNG relative paths in `local_assets/skins/4399_original` (forward slashes).
pub const DEFAULT_4399_SKIN_PATHS: &[&str] = &[
    "crates/crate.png",
    "crates/death_ray.png",
    "crates/el_toro.png",
    "crates/frag.png",
    "crates/gatling.png",
    "crates/homing.png",
    "crates/laser.png",
    "crates/mine.png",
    "crates/remote.png",
    "crates/unlabeled_target.png",
    "crates/unlabeled_triangles.png",
    "hud/side_outline.png",
    "hud/side_turret_base.png",
    "hud/side_turret_overlay.png",
    "hud/side_tracks_base.png",
    "hud/side_tracks_overlay.png",
    "effects/scope_circle.png",
    "effects/scope_circle_active.png",
    "effects/scope_cross.png",
    "laika/blink.png",
    "laika/growl.png",
    "laika/idle.png",
    "laika/scoff.png",
    "projectiles/bullet.png",
    "projectiles/electric.png",
    "projectiles/frag.png",
    "projectiles/fragment.png",
    "projectiles/gatling.png",
    "projectiles/homing_base.png",
    "projectiles/homing_overlay.png",
    "projectiles/mine_armed_base.png",
    "projectiles/mine_armed_off_overlay.png",
    "projectiles/mine_armed_overlay.png",
    "projectiles/mine_idle_overlay.png",
    "projectiles/remote_base.png",
    "projectiles/remote_overlay.png",
    "tank/hull_base.png",
    "tank/hull_overlay.png",
    "tank/turrets/bullet_base.png",
    "tank/turrets/bullet_overlay.png",
    "tank/turrets/bullet_recoil_base.png",
    "tank/turrets/bullet_recoil_overlay.png",
    "tank/turrets/bullet_recover_base.png",
    "tank/turrets/bullet_recover_overlay.png",
    "tank/turrets/death_ray_base.png",
    "tank/turrets/death_ray_fire_01_overlay.png",
    "tank/turrets/death_ray_fire_06_overlay.png",
    "tank/turrets/death_ray_fire_11_overlay.png",
    "tank/turrets/death_ray_overlay.png",
    "tank/turrets/el_toro_base.png",
    "tank/turrets/el_toro_overlay.png",
    "tank/turrets/frag_base.png",
    "tank/turrets/frag_overlay.png",
    "tank/turrets/frag_recoil_base.png",
    "tank/turrets/frag_recoil_overlay.png",
    "tank/turrets/frag_recover_1_base.png",
    "tank/turrets/frag_recover_1_overlay.png",
    "tank/turrets/frag_recover_2_base.png",
    "tank/turrets/frag_recover_2_overlay.png",
    "tank/turrets/frag_recover_3_base.png",
    "tank/turrets/gatling_base.png",
    "tank/turrets/gatling_overlay.png",
    "tank/turrets/gatling_spin_2_overlay.png",
    "tank/turrets/gatling_spin_3_overlay.png",
    "tank/turrets/homing_base.png",
    "tank/turrets/homing_overlay.png",
    "tank/turrets/homing_spent_base.png",
    "tank/turrets/homing_spent_overlay.png",
    "tank/turrets/laser_base.png",
    "tank/turrets/laser_overlay.png",
    "tank/turrets/mine_base.png",
    "tank/turrets/mine_overlay.png",
    "tank/turrets/remote_base.png",
    "tank/turrets/remote_overlay.png",
    "tank/turrets/remote_spent_base.png",
    "tank/turrets/remote_spent_overlay.png",
    "tank/turrets/unlabeled_frame_40.png",
    "tank/turrets/unlabeled_frame_41_base.png",
    "tank/turrets/unlabeled_frame_41_overlay.png",
    "tank/turrets/untinted_frame_43.png",
];

struct BuiltinSpriteSpec {
    path: &'static str,
    file: &'static str,
    anchor: (f32, f32),
}

/// Built-in sprite registration & alias table extracted from `local_assets/skins/4399_original/manifest.json`
/// so browser packs loaded solely from [`DEFAULT_4399_SKIN_PATHS`] resolve all aliases and anchors without `manifest.json`.
const BUILTIN_4399_SPRITES: &[BuiltinSpriteSpec] = &[
    BuiltinSpriteSpec { path: "hud/side_outline.png", file: "hud/side_outline.png", anchor: (144.0, 114.0) },
    BuiltinSpriteSpec { path: "hud/side_turret_base.png", file: "hud/side_turret_base.png", anchor: (144.0, 114.0) },
    BuiltinSpriteSpec { path: "hud/side_turret_overlay.png", file: "hud/side_turret_overlay.png", anchor: (144.0, 114.0) },
    BuiltinSpriteSpec { path: "hud/side_tracks_base.png", file: "hud/side_tracks_base.png", anchor: (144.0, 114.0) },
    BuiltinSpriteSpec { path: "hud/side_tracks_overlay.png", file: "hud/side_tracks_overlay.png", anchor: (144.0, 114.0) },
    BuiltinSpriteSpec { path: "tank/hull_base.png", file: "tank/hull_base.png", anchor: (120.0, 160.0) },
    BuiltinSpriteSpec { path: "tank/hull_overlay.png", file: "tank/hull_overlay.png", anchor: (122.0, 162.0) },
    BuiltinSpriteSpec { path: "tank/turrets/bullet_base.png", file: "tank/turrets/bullet_base.png", anchor: (90.0, 220.0) },
    BuiltinSpriteSpec { path: "tank/turrets/bullet_overlay.png", file: "tank/turrets/bullet_overlay.png", anchor: (91.0, 220.0) },
    BuiltinSpriteSpec { path: "tank/turrets/bullet_recoil_base.png", file: "tank/turrets/bullet_recoil_base.png", anchor: (90.0, 171.0) },
    BuiltinSpriteSpec { path: "tank/turrets/bullet_recoil_overlay.png", file: "tank/turrets/bullet_recoil_overlay.png", anchor: (91.0, 171.0) },
    BuiltinSpriteSpec { path: "tank/turrets/bullet_recover_base.png", file: "tank/turrets/bullet_recover_base.png", anchor: (90.0, 190.0) },
    BuiltinSpriteSpec { path: "tank/turrets/bullet_recover_overlay.png", file: "tank/turrets/bullet_recover_overlay.png", anchor: (91.0, 190.0) },
    BuiltinSpriteSpec { path: "tank/turrets/laser_base.png", file: "tank/turrets/laser_base.png", anchor: (96.0, 260.0) },
    BuiltinSpriteSpec { path: "tank/turrets/laser_overlay.png", file: "tank/turrets/laser_overlay.png", anchor: (96.0, 261.0) },
    BuiltinSpriteSpec { path: "tank/turrets/frag_base.png", file: "tank/turrets/frag_base.png", anchor: (90.0, 230.0) },
    BuiltinSpriteSpec { path: "tank/turrets/frag_overlay.png", file: "tank/turrets/frag_overlay.png", anchor: (91.0, 230.0) },
    BuiltinSpriteSpec { path: "tank/turrets/frag_recoil_base.png", file: "tank/turrets/frag_recoil_base.png", anchor: (90.0, 130.0) },
    BuiltinSpriteSpec { path: "tank/turrets/frag_recoil_overlay.png", file: "tank/turrets/frag_recoil_overlay.png", anchor: (91.0, 130.0) },
    BuiltinSpriteSpec { path: "tank/turrets/frag_recover_1_base.png", file: "tank/turrets/frag_recover_1_base.png", anchor: (90.0, 141.0) },
    BuiltinSpriteSpec { path: "tank/turrets/frag_recover_1_overlay.png", file: "tank/turrets/frag_recover_1_overlay.png", anchor: (91.0, 142.0) },
    BuiltinSpriteSpec { path: "tank/turrets/frag_recover_2_base.png", file: "tank/turrets/frag_recover_2_base.png", anchor: (90.0, 175.0) },
    BuiltinSpriteSpec { path: "tank/turrets/frag_recover_2_overlay.png", file: "tank/turrets/frag_recover_2_overlay.png", anchor: (91.0, 175.0) },
    BuiltinSpriteSpec { path: "tank/turrets/frag_recover_3_base.png", file: "tank/turrets/frag_recover_3_base.png", anchor: (90.0, 230.0) },
    BuiltinSpriteSpec { path: "tank/turrets/frag_recover_3_overlay.png", file: "tank/turrets/frag_overlay.png", anchor: (91.0, 230.0) },
    BuiltinSpriteSpec { path: "tank/turrets/gatling_base.png", file: "tank/turrets/gatling_base.png", anchor: (90.0, 230.0) },
    BuiltinSpriteSpec { path: "tank/turrets/gatling_overlay.png", file: "tank/turrets/gatling_overlay.png", anchor: (91.0, 230.0) },
    BuiltinSpriteSpec { path: "tank/turrets/gatling_spin_2_base.png", file: "tank/turrets/gatling_base.png", anchor: (90.0, 230.0) },
    BuiltinSpriteSpec { path: "tank/turrets/gatling_spin_2_overlay.png", file: "tank/turrets/gatling_spin_2_overlay.png", anchor: (91.0, 230.0) },
    BuiltinSpriteSpec { path: "tank/turrets/gatling_spin_3_base.png", file: "tank/turrets/gatling_base.png", anchor: (90.0, 230.0) },
    BuiltinSpriteSpec { path: "tank/turrets/gatling_spin_3_overlay.png", file: "tank/turrets/gatling_spin_3_overlay.png", anchor: (91.0, 230.0) },
    BuiltinSpriteSpec { path: "tank/turrets/homing_base.png", file: "tank/turrets/homing_base.png", anchor: (90.0, 263.0) },
    BuiltinSpriteSpec { path: "tank/turrets/homing_overlay.png", file: "tank/turrets/homing_overlay.png", anchor: (91.0, 263.0) },
    BuiltinSpriteSpec { path: "tank/turrets/homing_spent_base.png", file: "tank/turrets/homing_spent_base.png", anchor: (90.0, 121.0) },
    BuiltinSpriteSpec { path: "tank/turrets/homing_spent_overlay.png", file: "tank/turrets/homing_spent_overlay.png", anchor: (91.0, 121.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_base.png", file: "tank/turrets/death_ray_base.png", anchor: (90.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_overlay.png", file: "tank/turrets/death_ray_overlay.png", anchor: (91.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_01_base.png", file: "tank/turrets/death_ray_base.png", anchor: (90.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_01_overlay.png", file: "tank/turrets/death_ray_fire_01_overlay.png", anchor: (91.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_02_base.png", file: "tank/turrets/death_ray_base.png", anchor: (90.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_02_overlay.png", file: "tank/turrets/death_ray_fire_01_overlay.png", anchor: (91.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_03_base.png", file: "tank/turrets/death_ray_base.png", anchor: (90.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_03_overlay.png", file: "tank/turrets/death_ray_fire_01_overlay.png", anchor: (91.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_04_base.png", file: "tank/turrets/death_ray_base.png", anchor: (90.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_04_overlay.png", file: "tank/turrets/death_ray_fire_01_overlay.png", anchor: (91.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_05_base.png", file: "tank/turrets/death_ray_base.png", anchor: (90.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_05_overlay.png", file: "tank/turrets/death_ray_fire_01_overlay.png", anchor: (91.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_06_base.png", file: "tank/turrets/death_ray_base.png", anchor: (90.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_06_overlay.png", file: "tank/turrets/death_ray_fire_06_overlay.png", anchor: (91.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_07_base.png", file: "tank/turrets/death_ray_base.png", anchor: (90.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_07_overlay.png", file: "tank/turrets/death_ray_fire_06_overlay.png", anchor: (91.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_08_base.png", file: "tank/turrets/death_ray_base.png", anchor: (90.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_08_overlay.png", file: "tank/turrets/death_ray_fire_06_overlay.png", anchor: (91.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_09_base.png", file: "tank/turrets/death_ray_base.png", anchor: (90.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_09_overlay.png", file: "tank/turrets/death_ray_fire_06_overlay.png", anchor: (91.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_10_base.png", file: "tank/turrets/death_ray_base.png", anchor: (90.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_10_overlay.png", file: "tank/turrets/death_ray_fire_06_overlay.png", anchor: (91.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_11_base.png", file: "tank/turrets/death_ray_base.png", anchor: (90.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/death_ray_fire_11_overlay.png", file: "tank/turrets/death_ray_fire_11_overlay.png", anchor: (91.0, 221.0) },
    BuiltinSpriteSpec { path: "tank/turrets/el_toro_base.png", file: "tank/turrets/el_toro_base.png", anchor: (90.0, 90.0) },
    BuiltinSpriteSpec { path: "tank/turrets/el_toro_overlay.png", file: "tank/turrets/el_toro_overlay.png", anchor: (144.0, 209.0) },
    BuiltinSpriteSpec { path: "tank/turrets/mine_base.png", file: "tank/turrets/mine_base.png", anchor: (115.0, 111.0) },
    BuiltinSpriteSpec { path: "tank/turrets/mine_overlay.png", file: "tank/turrets/mine_overlay.png", anchor: (115.0, 111.0) },
    BuiltinSpriteSpec { path: "tank/turrets/remote_base.png", file: "tank/turrets/remote_base.png", anchor: (90.0, 263.0) },
    BuiltinSpriteSpec { path: "tank/turrets/remote_overlay.png", file: "tank/turrets/remote_overlay.png", anchor: (91.0, 263.0) },
    BuiltinSpriteSpec { path: "tank/turrets/remote_spent_base.png", file: "tank/turrets/remote_spent_base.png", anchor: (90.0, 121.0) },
    BuiltinSpriteSpec { path: "tank/turrets/remote_spent_overlay.png", file: "tank/turrets/remote_spent_overlay.png", anchor: (91.0, 121.0) },
    BuiltinSpriteSpec { path: "tank/turrets/unlabeled_frame_41_base.png", file: "tank/turrets/unlabeled_frame_41_base.png", anchor: (150.0, 257.0) },
    BuiltinSpriteSpec { path: "tank/turrets/unlabeled_frame_41_overlay.png", file: "tank/turrets/unlabeled_frame_41_overlay.png", anchor: (151.0, 257.0) },
    BuiltinSpriteSpec { path: "tank/turrets/untinted_frame_43.png", file: "tank/turrets/untinted_frame_43.png", anchor: (91.0, 220.0) },
    BuiltinSpriteSpec { path: "tank/turrets/unlabeled_frame_40.png", file: "tank/turrets/unlabeled_frame_40.png", anchor: (111.0, 305.0) },
    BuiltinSpriteSpec { path: "crates/laser.png", file: "crates/laser.png", anchor: (40.0, 40.0) },
    BuiltinSpriteSpec { path: "crates/frag.png", file: "crates/frag.png", anchor: (40.0, 40.0) },
    BuiltinSpriteSpec { path: "crates/gatling.png", file: "crates/gatling.png", anchor: (40.0, 40.0) },
    BuiltinSpriteSpec { path: "crates/homing.png", file: "crates/homing.png", anchor: (40.0, 40.0) },
    BuiltinSpriteSpec { path: "crates/el_toro.png", file: "crates/el_toro.png", anchor: (40.0, 40.0) },
    BuiltinSpriteSpec { path: "crates/death_ray.png", file: "crates/death_ray.png", anchor: (40.0, 40.0) },
    BuiltinSpriteSpec { path: "crates/mine.png", file: "crates/mine.png", anchor: (40.0, 40.0) },
    BuiltinSpriteSpec { path: "crates/remote.png", file: "crates/remote.png", anchor: (40.0, 40.0) },
    BuiltinSpriteSpec { path: "crates/crate.png", file: "crates/crate.png", anchor: (40.0, 40.0) },
    BuiltinSpriteSpec { path: "crates/unlabeled_target.png", file: "crates/unlabeled_target.png", anchor: (25.0, 25.0) },
    BuiltinSpriteSpec { path: "crates/unlabeled_triangles.png", file: "crates/unlabeled_triangles.png", anchor: (26.0, 23.0) },
    BuiltinSpriteSpec { path: "projectiles/bullet.png", file: "projectiles/bullet.png", anchor: (10.0, 10.0) },
    BuiltinSpriteSpec { path: "projectiles/electric.png", file: "projectiles/electric.png", anchor: (11.0, 8.0) },
    BuiltinSpriteSpec { path: "projectiles/frag.png", file: "projectiles/frag.png", anchor: (14.0, 15.0) },
    BuiltinSpriteSpec { path: "projectiles/fragment.png", file: "projectiles/fragment.png", anchor: (6.0, 7.0) },
    BuiltinSpriteSpec { path: "projectiles/gatling.png", file: "projectiles/gatling.png", anchor: (5.0, 5.0) },
    BuiltinSpriteSpec { path: "projectiles/homing_base.png", file: "projectiles/homing_base.png", anchor: (16.0, 25.0) },
    BuiltinSpriteSpec { path: "projectiles/homing_overlay.png", file: "projectiles/homing_overlay.png", anchor: (16.0, 26.0) },
    BuiltinSpriteSpec { path: "projectiles/remote_base.png", file: "projectiles/remote_base.png", anchor: (16.0, 25.0) },
    BuiltinSpriteSpec { path: "projectiles/remote_overlay.png", file: "projectiles/remote_overlay.png", anchor: (16.0, 26.0) },
    BuiltinSpriteSpec { path: "projectiles/mine_idle_base.png", file: "projectiles/mine_armed_base.png", anchor: (123.0, 95.0) },
    BuiltinSpriteSpec { path: "projectiles/mine_idle_overlay.png", file: "projectiles/mine_idle_overlay.png", anchor: (124.0, 95.0) },
    BuiltinSpriteSpec { path: "projectiles/mine_armed_base.png", file: "projectiles/mine_armed_base.png", anchor: (123.0, 95.0) },
    BuiltinSpriteSpec { path: "projectiles/mine_armed_overlay.png", file: "projectiles/mine_armed_overlay.png", anchor: (124.0, 95.0) },
    BuiltinSpriteSpec { path: "projectiles/mine_armed_off_base.png", file: "projectiles/mine_armed_base.png", anchor: (123.0, 95.0) },
    BuiltinSpriteSpec { path: "projectiles/mine_armed_off_overlay.png", file: "projectiles/mine_armed_off_overlay.png", anchor: (124.0, 95.0) },
    BuiltinSpriteSpec { path: "effects/scope_circle.png", file: "effects/scope_circle.png", anchor: (22.0, 22.0) },
    BuiltinSpriteSpec { path: "effects/scope_circle_active.png", file: "effects/scope_circle_active.png", anchor: (22.0, 22.0) },
    BuiltinSpriteSpec { path: "effects/scope_cross.png", file: "effects/scope_cross.png", anchor: (40.0, 40.0) },
    BuiltinSpriteSpec { path: "laika/idle.png", file: "laika/idle.png", anchor: (276.0, 473.0) },
    BuiltinSpriteSpec { path: "laika/scoff.png", file: "laika/scoff.png", anchor: (276.0, 473.0) },
    BuiltinSpriteSpec { path: "laika/growl.png", file: "laika/growl.png", anchor: (276.0, 473.0) },
    BuiltinSpriteSpec { path: "laika/blink.png", file: "laika/blink.png", anchor: (276.0, 473.0) },
];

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

/// Allocates monotonically increasing skin `SpriteId`s in `1..0x7FFF_FFFF`
/// (`0x8000_0000..` is reserved for `vfx` procedural radial sprites).
pub(crate) fn next_skin_sprite_id() -> SpriteId {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    loop {
        let cur = NEXT.load(Ordering::Relaxed);
        let next = if cur >= 0x7FFF_FFFE { 1 } else { cur + 1 };
        if NEXT
            .compare_exchange_weak(cur, next, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        {
            return SpriteId(cur);
        }
    }
}

#[derive(Clone, Debug)]
pub struct Sprite {
    pub id: SpriteId,
    pub image: BitmapRgba,
    pub offset: (f32, f32),
}

impl Sprite {
    pub fn new(image: BitmapRgba, offset: (f32, f32)) -> Self {
        Self {
            id: next_skin_sprite_id(),
            image,
            offset,
        }
    }

    pub fn transform(&self, scale: f32, angle_deg: f32, x: f32, y: f32) -> Affine2d {
        let (dx, dy) = self.offset;
        Affine2d::scale(scale / PIXELS_PER_UNIT, scale / PIXELS_PER_UNIT)
            .post_translate(dx * scale, dy * scale)
            .post_rotate_deg(angle_deg)
            .post_translate(x, y)
    }

    pub fn ensure_registered(&self, painter: &mut dyn Painter) {
        if !painter.has_sprite(self.id) {
            painter.register_sprite(self.id, &self.image);
        }
    }
}

/// Visual palette index (`0..19`).
///
/// Team membership is strictly read from `RenderSnapshot::team_of` / `is_team_2v2`;
/// [`Team`] only maps that authoritative slot/team into one of the 19 visual color palettes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Team(pub usize);

/// 19 visual tint palettes `(chassis_rgb, turret_rgb)` matching `2af1767`.
pub const COLORS: [(u32, u32); 19] = [
    (0xFF0000, 0xFF0000), // 0: Red (P1 / Team 0)
    (0x00FF00, 0x00FF00), // 1: Green (P2 / Team 2)
    (0x0000FF, 0x0000FF), // 2: Blue (P3 / Team 1)
    (0x262626, 0x666666), // 3: Laika
    (0xE67E22, 0xE67E22), // 4: Orange (FFA slot 3)
    (0x9B30FF, 0x9B30FF), // 5: Purple (FFA slot 4 / Team 4)
    (0x00B8CC, 0x00B8CC), // 6: Cyan (FFA slot 5 / 2v2 Blue #2 / Team 5)
    (0xE62E8A, 0xE62E8A), // 7: Magenta (FFA slot 6 / Team 6)
    (0xC89B00, 0xC89B00), // 8: Gold (FFA slot 7)
    (0xFF5A2E, 0xFF5A2E), // 9: Coral-Red (2v2 Red #2)
    (0x14B896, 0x14B896), // 10: Teal (FFA slot 8 / Team 7)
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
    pub fn index(self) -> usize {
        self.0 % COLORS.len()
    }

    pub fn rgb_pair(self) -> (u32, u32) {
        COLORS[self.index()]
    }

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
        match team_id % 8 {
            0 => Self(0),  // Red
            1 => Self(2),  // Blue
            2 => Self(1),  // Green
            3 => Self(18), // Gold/Orange
            4 => Self(5),  // Purple
            5 => Self(6),  // Cyan
            6 => Self(7),  // Magenta
            _ => Self(10), // Teal
        }
    }

    /// Strictly reads team membership from `snapshot.team_of(id)` / `snapshot.is_team_2v2()`.
    pub fn player_for_snapshot(id: usize, snapshot: &RenderSnapshot, laika: bool) -> Self {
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
        if let Some(team_id) = snapshot.team_of(id) {
            return Self::for_team(team_id);
        }
        if let Some(index) = snapshot.seat_palette(id) {
            return Self(usize::from(index));
        }
        Self::player(id, laika)
    }

    /// The player slot whose default colors are this palette entry (inverse of [`Team::player`]).
    pub fn default_slot(self) -> Option<usize> {
        (0..16).find(|&id| Self::player(id, false) == self)
    }
}

/// Palette entries an author may ask for. Laika's grey and the shades kept for teams are left out.
pub const AUTHOR_PALETTE: [u8; 16] = [0, 1, 2, 4, 5, 6, 7, 8, 10, 11, 12, 13, 14, 15, 16, 17];

/// Reads a `bot.json` color: `#RGB` or `#RRGGBB`, the `#` optional.
pub fn parse_author_color(text: &str) -> Option<u32> {
    let hex = text.trim();
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        6 => u32::from_str_radix(hex, 16).ok(),
        3 => {
            let v = u32::from_str_radix(hex, 16).ok()?;
            let (r, g, b) = ((v >> 8) & 0xF, (v >> 4) & 0xF, v & 0xF);
            Some(((r * 17) << 16) | ((g * 17) << 8) | (b * 17))
        }
        _ => None,
    }
}

/// "Redmean" color distance: cheap and close enough to how people see hue differences.
fn color_distance(a: u32, b: u32) -> u32 {
    let ch = |c: u32, s: u32| ((c >> s) & 0xFF) as i32;
    let (r1, g1, b1) = (ch(a, 16), ch(a, 8), ch(a, 0));
    let (r2, g2, b2) = (ch(b, 16), ch(b, 8), ch(b, 0));
    let rm = (r1 + r2) / 2;
    let (dr, dg, db) = (r1 - r2, g1 - g2, b1 - b2);
    ((((512 + rm) * dr * dr) >> 8) + 4 * dg * dg + (((767 - rm) * db * db) >> 8)) as u32
}

/// Seat colors chosen by bot authors, for free-for-all games only.
///
/// A name the game itself gives the built-in Laika: `Laika`, `Laika AI`, or `Laika`
/// followed by a seat number (`Laika-2`, `Laika 1`, `Laika2`, `Laika_3`). SDK bots
/// that merely start with "Laika" (`LaikaFan`, `Laika+`) are not Laika. Only used where
/// no seat role is known, such as a replay.
pub fn is_builtin_laika_name(name: &str) -> bool {
    let name = name.trim();
    let Some(rest) = name.get(..5).filter(|p| p.eq_ignore_ascii_case("laika")).and(name.get(5..)) else {
        return false;
    };
    if rest.is_empty() || rest.eq_ignore_ascii_case(" ai") {
        return true;
    }
    let digits = rest.strip_prefix(['-', ' ', '_']).unwrap_or(rest);
    !digits.is_empty() && digits.len() <= 2 && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Team games keep team colors, and a game against Laika keeps the original look. Seats with no
/// usable `bot.json` color keep their usual color and are never moved. Each author seat, in seat
/// order, takes the free palette entry closest to the color it asked for, so no two seats share a
/// color. Returns `None` when nobody asked for a color.
pub fn author_palette(
    board: &tank_core::DisplayBoard,
    snapshot: &RenderSnapshot,
    laika: bool,
) -> Option<[u8; tank_core::MAX_TANKS]> {
    let seats = snapshot.tanks().len().min(tank_core::MAX_TANKS);
    if laika || snapshot.is_team_2v2() || (0..seats).any(|id| snapshot.team_of(id).is_some()) {
        return None;
    }
    let mut wishes = [None; tank_core::MAX_TANKS];
    for (slot, wish) in wishes.iter_mut().enumerate().take(seats) {
        *wish = board.profile(slot).and_then(|p| parse_author_color(&p.color));
    }
    if wishes.iter().all(Option::is_none) {
        return None;
    }
    let mut out = [0u8; tank_core::MAX_TANKS];
    let mut taken = [false; COLORS.len()];
    for (slot, entry) in out.iter_mut().enumerate() {
        let default = Team::player(slot, false).index();
        *entry = default as u8;
        if slot < seats && wishes[slot].is_none() {
            taken[default] = true;
        }
    }
    for slot in 0..seats {
        let Some(wish) = wishes[slot] else { continue };
        let pick = AUTHOR_PALETTE
            .iter()
            .copied()
            .filter(|&i| !taken[usize::from(i)])
            .min_by_key(|&i| (color_distance(wish, COLORS[usize::from(i)].1), i));
        if let Some(i) = pick {
            taken[usize::from(i)] = true;
            out[slot] = i;
        }
    }
    Some(out)
}

pub type TeamSprites = [Sprite; COLORS.len()];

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MineFrame {
    Idle,
    ArmedLit,
    ArmedDark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrateItem {
    Weapon(WeaponKind),
    ElToro,
    Shield,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudTank {
    Red,
    Black,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaikaPose {
    Idle,
    Scoff,
    Growl,
    Blink,
}

impl LaikaPose {
    pub fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Scoff => "scoff",
            Self::Growl => "growl",
            Self::Blink => "blink",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Skin {
    side_tanks: Option<TeamSprites>,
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
    /// Builds the whole skin at once. A browser should use [`SkinBuilder`] instead and
    /// spread the work over frames: recolouring every sprite for all team colours takes
    /// long enough to freeze a page (T20).
    pub fn from_raw_pack(raw: &RawAssetPack) -> Option<Self> {
        SkinBuilder::new(raw.clone())?.finish()
    }

    fn into_usable(self) -> Option<Self> {
        (self.side_tanks.is_some() || self.hull.is_some()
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
            ProjectileKind::Homing => self.homing.as_ref().map(|sprites| &sprites[team.index()]),
            ProjectileKind::RcMissile => self.remote.as_ref().map(|sprites| &sprites[team.index()]),
        }
    }

    pub fn mine(&self, active: bool, team: Team) -> Option<&Sprite> {
        Some(&self.mines[usize::from(active)].as_ref()?[team.index()])
    }

    pub fn crate_for(&self, weapon: WeaponKind) -> Option<&Sprite> {
        if weapon == WeaponKind::Bullet {
            return self.crate_pickup.as_ref();
        }
        self.crates[weapon_index(weapon)].as_ref()
    }

    pub fn mine_blink(&self, active_ticks: u32, team: Team) -> Option<&Sprite> {
        if (active_ticks % 20) >= 10 {
            if let Some(sprites) = &self.mine_armed_off {
                return Some(&sprites[team.index()]);
            }
        }
        self.mine(true, team)
    }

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

    pub fn turret_variant(&self, name: &str, team: Team) -> Option<&Sprite> {
        Some(&self.turret_variants.get(name)?[team.index()])
    }

    pub fn turret_frame(
        &self,
        weapon: WeaponKind,
        toro: bool,
        pose: TurretPose,
        team: Team,
    ) -> Option<&Sprite> {
        let index = if toro { 6 } else { weapon_index(weapon) };
        let ready = || {
            self.turrets[index]
                .as_ref()
                .map(|sprites| &sprites[team.index()])
        };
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

    pub fn tank_frame(
        &self,
        weapon: WeaponKind,
        toro: bool,
        pose: TurretPose,
        team: Team,
    ) -> Option<[&Sprite; 2]> {
        Some([
            &self.hull.as_ref()?[team.index()],
            self.turret_frame(weapon, toro, pose, team)?,
        ])
    }

    pub fn mine_frame(&self, frame: MineFrame, team: Team) -> Option<&Sprite> {
        if frame == MineFrame::Idle {
            return self.mine(false, team);
        }
        self.mine_armed_off
            .as_ref()
            .filter(|_| frame == MineFrame::ArmedDark)
            .or(self.mine_blink_lit.as_ref())
            .map(|sprites| &sprites[team.index()])
            .or_else(|| self.mine(true, team))
    }

    pub fn crate_face(&self, item: CrateItem) -> Option<&Sprite> {
        match item {
            CrateItem::Weapon(weapon) => self.crates[weapon_index(weapon)].as_ref(),
            CrateItem::ElToro => self.crates[6].as_ref(),
            CrateItem::Shield => self.sprite_named("crates/shield.png"),
        }
        .or(self.crate_pickup.as_ref())
    }

    pub fn crate_icon(&self, item: CrateItem) -> Option<&Sprite> {
        let name = match item {
            CrateItem::Weapon(weapon) => WEAPONS[weapon_index(weapon)],
            CrateItem::ElToro => "el_toro",
            CrateItem::Shield => "shield",
        };
        self.sprite_named(&format!("crates/icons/{name}.png"))
    }

    /// Standard accessory-free Tank.swf #304 scoreboard sprite, one cached bitmap per palette.
    pub fn side_tank(&self, team: Team) -> Option<&Sprite> {
        self.side_tanks.as_ref().map(|all| &all[team.index()])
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

#[derive(Clone, Debug)]
struct SpriteMeta {
    file: String,
    density: Option<f32>,
    anchor: Option<(f32, f32)>,
    offset: Option<(f32, f32)>,
}

/// One piece of work in building a [`Skin`].
enum SkinJob {
    SideTanks,
    Hull,
    Turret(usize),
    Singles,
    Entry(String),
}

/// Builds a [`Skin`] one piece at a time, so a page can do a few pieces per frame
/// and stay responsive while the skin is being prepared (T20). The result is the
/// same as [`Skin::from_raw_pack`].
pub struct SkinBuilder {
    pack: Pack,
    skin: Skin,
    /// Work still to do, last first.
    jobs: Vec<SkinJob>,
}

impl SkinBuilder {
    pub fn new(raw: RawAssetPack) -> Option<Self> {
        if raw.is_empty() {
            return None;
        }
        let pack = Pack::from_raw(raw)?;
        let mut jobs = vec![SkinJob::SideTanks, SkinJob::Hull];
        jobs.extend((0..WEAPONS.len()).map(SkinJob::Turret));
        jobs.push(SkinJob::Singles);
        jobs.extend(pack.entries.keys().cloned().map(SkinJob::Entry));
        jobs.reverse();
        Some(Self { pack, skin: Skin::default(), jobs })
    }

    pub fn is_done(&self) -> bool {
        self.jobs.is_empty()
    }

    /// Does one piece of the work. Returns `true` once nothing is left.
    pub fn step(&mut self) -> bool {
        let Some(job) = self.jobs.pop() else {
            return true;
        };
        let (pack, skin) = (&self.pack, &mut self.skin);
        match job {
            SkinJob::SideTanks => skin.side_tanks = pack.side_tanks(),
            SkinJob::Hull => skin.hull = pack.tinted("tank/hull", true),
            SkinJob::Turret(i) => {
                skin.turrets[i] = pack.tinted(&format!("tank/turrets/{}", WEAPONS[i]), false);
            }
            SkinJob::Singles => {
                skin.crate_pickup = pack.sprite("crates/crate.png");
                skin.crates = WEAPONS.map(|name| pack.sprite(&format!("crates/{name}.png")));
                skin.bullet = pack.sprite("projectiles/bullet.png");
                skin.frag = pack.sprite("projectiles/frag.png");
                skin.fragment = pack.sprite("projectiles/fragment.png");
                skin.gatling = pack.sprite("projectiles/gatling.png");
                skin.homing = pack.tinted("projectiles/homing", false);
                skin.remote = pack.tinted("projectiles/remote", false);
                skin.mines = ["mine_idle", "mine_armed"]
                    .map(|name| pack.tinted(&format!("projectiles/{name}"), false));
                skin.mine_armed_off = pack.tinted("projectiles/mine_armed_off", false);
                skin.mine_blink_lit = pack.tinted("projectiles/mine_blink", false);
            }
            SkinJob::Entry(path) => build_entry(pack, skin, &path),
        }
        self.jobs.is_empty()
    }

    /// Does whatever is left and returns the skin, or `None` if the pack held nothing usable.
    pub fn finish(mut self) -> Option<Skin> {
        while !self.step() {}
        let mut skin = self.skin;
        if !skin.extra_sprites.contains_key("crates/shield.png") {
            if let Some(base) = skin.crate_pickup.as_ref() {
                let target_stencil = skin.extra_sprites.get("crates/unlabeled_target.png");
                if let Some(synth) = synthesize_shield_crate(base, target_stencil) {
                    skin.extra_sprites.insert("crates/shield.png".to_owned(), synth);
                }
            }
        }
        skin.into_usable()
    }
}

/// Extra sprites and turret variants found in the pack beyond the fixed set.
fn build_entry(pack: &Pack, skin: &mut Skin, path: &str) {
    let Some((folder, name)) = path.rsplit_once('/') else {
        return;
    };
    match folder {
        "tank/turrets" => {
            if let Some(variant) = name.strip_suffix("_base.png") {
                if !WEAPONS.contains(&variant) {
                    if let Some(sprites) = pack.tinted(&format!("{folder}/{variant}"), false) {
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
                        || name.strip_suffix(".png").is_some_and(|n| WEAPONS.contains(&n))
                }
                "projectiles" => matches!(
                    name,
                    "bullet.png" | "frag.png" | "fragment.png" | "gatling.png"
                ),
                "hud" => name == "side_outline.png",
                _ => false,
            };
            if core || layer_file(name) {
                return;
            }
            if let Some(sprite) = pack.sprite(path) {
                skin.extra_sprites.insert(path.to_owned(), sprite);
            }
        }
        _ => {}
    }
}

struct Pack {
    raw: RawAssetPack,
    pixels_per_unit: f32,
    entries: BTreeMap<String, SpriteMeta>,
}

fn is_safe_png_path(path: &str) -> bool {
    path.ends_with(".png")
        && !path.split('/').any(|component| {
            component.is_empty()
                || matches!(component, "." | "..")
                || !component
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
        })
}

impl Pack {
    fn from_raw(raw: RawAssetPack) -> Option<Self> {
        if let Some(manifest_bytes) = raw.get("manifest.json") {
            let source = std::str::from_utf8(manifest_bytes).ok()?.to_owned();
            let rest = source.strip_prefix('\u{feff}').unwrap_or(&source);
            return Self::parse_manifest(raw, rest);
        }
        // Browser / path-only packs without `manifest.json` use the built-in 4399 manifest.
        let mut entries = BTreeMap::new();
        for spec in BUILTIN_4399_SPRITES {
            entries.insert(
                spec.path.to_owned(),
                SpriteMeta {
                    file: spec.file.to_owned(),
                    density: None,
                    anchor: Some(spec.anchor),
                    offset: None,
                },
            );
        }
        Some(Self {
            raw,
            pixels_per_unit: PIXELS_PER_UNIT,
            entries,
        })
    }

    fn parse_manifest(raw: RawAssetPack, text: &str) -> Option<Self> {
        let JsonVal::Object(fields) = parse_json(text)? else {
            return None;
        };
        let version = fields.get("version").and_then(JsonVal::as_f32)?;
        if version != 1.0 {
            return None;
        }
        let pixels_per_unit = fields.get("pixels_per_unit").and_then(JsonVal::as_f32)?;
        if pixels_per_unit <= 0.0 {
            return None;
        }
        let JsonVal::Object(sprites) = fields.get("sprites")? else {
            return None;
        };
        let mut entries = BTreeMap::new();
        for (path, val) in sprites {
            let JsonVal::Object(obj) = val else {
                continue;
            };
            let file = match obj.get("file") {
                Some(JsonVal::Str(alias)) => alias.clone(),
                Some(_) => continue,
                None => path.clone(),
            };
            let density = match obj.get("pixels_per_unit") {
                Some(v) => Some(v.as_f32()?),
                None => None,
            };
            let anchor = obj.get("anchor").and_then(JsonVal::as_pair);
            let offset = obj.get("offset").and_then(JsonVal::as_pair);
            entries.insert(
                path.clone(),
                SpriteMeta {
                    file,
                    density,
                    anchor,
                    offset,
                },
            );
        }
        Some(Self {
            raw,
            pixels_per_unit,
            entries,
        })
    }

    fn part(&self, path: &str) -> Option<Part> {
        if !is_safe_png_path(path) {
            return None;
        }
        let meta = self.entries.get(path)?;
        if !is_safe_png_path(&meta.file) {
            return None;
        }
        let density = meta.density.unwrap_or(self.pixels_per_unit);
        if density <= 0.0 || !density.is_finite() {
            return None;
        }
        let (x, y) = if let Some((ax, ay)) = meta.anchor {
            (-ax / density, -ay / density)
        } else {
            meta.offset?
        };
        let origin = (x * PIXELS_PER_UNIT, y * PIXELS_PER_UNIT);
        let scale = PIXELS_PER_UNIT / density;
        if !origin.0.is_finite() || !origin.1.is_finite() || !scale.is_finite() {
            return None;
        }
        let png_bytes = self.raw.get(&meta.file)?;
        Some(Part {
            image: decode_png_rgba(png_bytes)?,
            origin,
            scale,
        })
    }

    fn sprite(&self, path: &str) -> Option<Sprite> {
        let part = self.part(path)?;
        let offset = logical_offset(part.origin);
        if (part.scale - 1.0).abs() <= 1e-6 {
            return has_coverage(&part.image).then(|| Sprite::new(part.image, offset));
        }
        let mut image = canvas(part.width(), part.height())?;
        part.draw(&mut image, part.origin);
        has_coverage(&image).then(|| Sprite::new(image, offset))
    }

    fn side_tanks(&self) -> Option<TeamSprites> {
        let outline = self.part("hud/side_outline.png")?;
        let mut turret = self.part("hud/side_turret_base.png")?;
        let turret_ink = self.part("hud/side_turret_overlay.png")?;
        let mut tracks = self.part("hud/side_tracks_base.png")?;
        let tracks_ink = self.part("hud/side_tracks_overlay.png")?;
        let parts = [&outline, &turret, &turret_ink, &tracks, &tracks_ink];
        let (x, y) = parts.iter().fold(outline.origin, |(x, y), p| (x.min(p.origin.0), y.min(p.origin.1)));
        let (r, b) = parts.iter().fold((x, y), |(r, b), p| (r.max(p.origin.0 + p.width()), b.max(p.origin.1 + p.height())));
        let mut backing = canvas(r - x, b - y)?;
        outline.draw(&mut backing, (x, y));
        Some(COLORS.map(|(body, gun)| {
            let mut bitmap = backing.clone();
            set_rgb(&mut turret.image, gun);
            set_rgb(&mut tracks.image, body);
            // #304 depth 3 turret, depth 10 tracks. Each keeps its own untouched shading.
            for part in [&turret, &turret_ink, &tracks, &tracks_ink] {
                part.draw(&mut bitmap, (x,y));
            }
            Sprite::new(bitmap, logical_offset((x, y)))
        }))
    }

    fn tinted(&self, name: &str, chassis: bool) -> Option<TeamSprites> {
        let mut base = self.part(&format!("{name}_base.png"))?;
        let overlay = self.part(&format!("{name}_overlay.png"))?;
        let underlay_path = format!("{name}_underlay.png");
        let underlay = if self.entries.contains_key(&underlay_path) {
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
            Sprite::new(image, offset)
        });
        has_coverage(&sprites[0].image).then_some(sprites)
    }
}

fn logical_offset(origin: (f32, f32)) -> (f32, f32) {
    (origin.0 / PIXELS_PER_UNIT, origin.1 / PIXELS_PER_UNIT)
}

fn canvas(width: f32, height: f32) -> Option<BitmapRgba> {
    let (width, height) = (width.ceil(), height.ceil());
    if width <= 0.0 || height <= 0.0 || width * height > 16_777_216.0 {
        return None;
    }
    let w = width as u32;
    let h = height as u32;
    BitmapRgba::new(w, h, vec![0u8; (w as usize) * (h as usize) * 4])
}

/// Decodes a PNG byte slice into a straight (unpremultiplied) 8-bit RGBA [`BitmapRgba`].
pub fn decode_png_rgba(bytes: &[u8]) -> Option<BitmapRgba> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let buf_size = reader.output_buffer_size();
    if buf_size == 0 || buf_size > 64 * 1024 * 1024 {
        return None;
    }
    let mut raw = vec![0u8; buf_size];
    let info = reader.next_frame(&mut raw).ok()?;
    if info.bit_depth != png::BitDepth::Eight || info.width == 0 || info.height == 0 {
        return None;
    }
    let pixel_count = (info.width as usize).checked_mul(info.height as usize)?;
    if pixel_count > 16_777_216 {
        return None;
    }
    let src = &raw[..info.buffer_size()];
    let data = match info.color_type {
        png::ColorType::Rgba => {
            if src.len() < pixel_count * 4 {
                return None;
            }
            src[..pixel_count * 4].to_vec()
        }
        png::ColorType::Rgb => {
            if src.len() < pixel_count * 3 {
                return None;
            }
            let mut rgba = Vec::with_capacity(pixel_count * 4);
            for chunk in src[..pixel_count * 3].chunks_exact(3) {
                rgba.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            rgba
        }
        png::ColorType::GrayscaleAlpha => {
            if src.len() < pixel_count * 2 {
                return None;
            }
            let mut rgba = Vec::with_capacity(pixel_count * 4);
            for chunk in src[..pixel_count * 2].chunks_exact(2) {
                rgba.extend_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
            }
            rgba
        }
        png::ColorType::Grayscale => {
            if src.len() < pixel_count {
                return None;
            }
            let mut rgba = Vec::with_capacity(pixel_count * 4);
            for &g in &src[..pixel_count] {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
            rgba
        }
        png::ColorType::Indexed => return None,
    };
    BitmapRgba::new(info.width, info.height, data)
}

struct Part {
    image: BitmapRgba,
    origin: (f32, f32),
    scale: f32,
}

impl Part {
    fn width(&self) -> f32 {
        self.image.width as f32 * self.scale
    }

    fn height(&self) -> f32 {
        self.image.height as f32 * self.scale
    }

    fn draw(&self, dst: &mut BitmapRgba, origin: (f32, f32)) {
        let (tx, ty) = (self.origin.0 - origin.0, self.origin.1 - origin.1);
        if (self.scale - 1.0).abs() <= 1e-6 && tx.fract() == 0.0 && ty.fract() == 0.0 {
            blit_straight_nearest(dst, &self.image, tx as i32, ty as i32);
        } else {
            blit_straight_scaled(dst, &self.image, tx, ty, self.scale);
        }
    }
}

/// Replaces RGB channels of every pixel in `image` while preserving straight alpha (`Color.setRGB`).
pub fn set_rgb(image: &mut BitmapRgba, rgb: u32) {
    let [_, r, g, b] = rgb.to_be_bytes();
    for px in image.data.chunks_exact_mut(4) {
        if px[3] != 0 {
            px[0] = r;
            px[1] = g;
            px[2] = b;
        } else {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        }
    }
}

fn has_coverage(image: &BitmapRgba) -> bool {
    image.data.chunks_exact(4).any(|px| px[3] > 0)
}

#[inline]
fn blend_straight_pixel(dst: &mut [u8], sr: u8, sg: u8, sb: u8, sa: u8) {
    if sa == 0 {
        return;
    }
    let da = dst[3];
    if sa == 255 || da == 0 {
        dst[0] = sr;
        dst[1] = sg;
        dst[2] = sb;
        dst[3] = sa;
        return;
    }
    let sa_f = f32::from(sa) / 255.0;
    let da_f = f32::from(da) / 255.0;
    let inv_sa = 1.0 - sa_f;
    let out_a = sa_f + da_f * inv_sa;
    if out_a <= 1e-6 {
        dst[0] = 0;
        dst[1] = 0;
        dst[2] = 0;
        dst[3] = 0;
        return;
    }
    let out_r = (f32::from(sr) * sa_f + f32::from(dst[0]) * da_f * inv_sa) / out_a;
    let out_g = (f32::from(sg) * sa_f + f32::from(dst[1]) * da_f * inv_sa) / out_a;
    let out_b = (f32::from(sb) * sa_f + f32::from(dst[2]) * da_f * inv_sa) / out_a;
    dst[0] = out_r.round().clamp(0.0, 255.0) as u8;
    dst[1] = out_g.round().clamp(0.0, 255.0) as u8;
    dst[2] = out_b.round().clamp(0.0, 255.0) as u8;
    dst[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
}

fn blit_straight_nearest(dst: &mut BitmapRgba, src: &BitmapRgba, ox: i32, oy: i32) {
    let dw = dst.width as i32;
    let dh = dst.height as i32;
    let sw = src.width as i32;
    let sh = src.height as i32;

    let x0 = ox.max(0);
    let y0 = oy.max(0);
    let x1 = (ox + sw).min(dw);
    let y1 = (oy + sh).min(dh);
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let d_stride = dst.width as usize * 4;
    let s_stride = src.width as usize * 4;
    for dy in y0..y1 {
        let sy = (dy - oy) as usize;
        let d_row = dy as usize * d_stride;
        let s_row = sy * s_stride;
        for dx in x0..x1 {
            let sx = (dx - ox) as usize;
            let s_idx = s_row + sx * 4;
            let sa = src.data[s_idx + 3];
            if sa != 0 {
                let d_idx = d_row + dx as usize * 4;
                blend_straight_pixel(
                    &mut dst.data[d_idx..d_idx + 4],
                    src.data[s_idx],
                    src.data[s_idx + 1],
                    src.data[s_idx + 2],
                    sa,
                );
            }
        }
    }
}

fn blit_straight_scaled(dst: &mut BitmapRgba, src: &BitmapRgba, tx: f32, ty: f32, scale: f32) {
    if scale <= 0.0 {
        return;
    }
    let dw = dst.width as i32;
    let dh = dst.height as i32;
    let x0 = tx.floor().max(0.0) as i32;
    let y0 = ty.floor().max(0.0) as i32;
    let x1 = ((tx + src.width as f32 * scale).ceil() as i32).min(dw);
    let y1 = ((ty + src.height as f32 * scale).ceil() as i32).min(dh);
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let sample_premul = |ix: i32, iy: i32| -> [f32; 4] {
        if ix < 0 || iy < 0 || ix >= src.width as i32 || iy >= src.height as i32 {
            return [0.0; 4];
        }
        let idx = (iy as usize * src.width as usize + ix as usize) * 4;
        let a = f32::from(src.data[idx + 3]) / 255.0;
        [
            f32::from(src.data[idx]) * a,
            f32::from(src.data[idx + 1]) * a,
            f32::from(src.data[idx + 2]) * a,
            a,
        ]
    };

    for dy in y0..y1 {
        let sy = (dy as f32 + 0.5 - ty) / scale - 0.5;
        let iy = sy.floor() as i32;
        let fy = sy - iy as f32;
        for dx in x0..x1 {
            let sx = (dx as f32 + 0.5 - tx) / scale - 0.5;
            let ix = sx.floor() as i32;
            let fx = sx - ix as f32;

            let p00 = sample_premul(ix, iy);
            let p10 = sample_premul(ix + 1, iy);
            let p01 = sample_premul(ix, iy + 1);
            let p11 = sample_premul(ix + 1, iy + 1);

            let mut pm = [0.0f32; 4];
            for c in 0..4 {
                let top = p00[c] * (1.0 - fx) + p10[c] * fx;
                let bot = p01[c] * (1.0 - fx) + p11[c] * fx;
                pm[c] = top * (1.0 - fy) + bot * fy;
            }
            if pm[3] <= 1.0 / 512.0 {
                continue;
            }
            let sr = (pm[0] / pm[3]).round().clamp(0.0, 255.0) as u8;
            let sg = (pm[1] / pm[3]).round().clamp(0.0, 255.0) as u8;
            let sb = (pm[2] / pm[3]).round().clamp(0.0, 255.0) as u8;
            let sa = (pm[3] * 255.0).round().clamp(0.0, 255.0) as u8;
            let d_idx = (dy as usize * dst.width as usize + dx as usize) * 4;
            blend_straight_pixel(&mut dst.data[d_idx..d_idx + 4], sr, sg, sb, sa);
        }
    }
}

fn synthesize_shield_crate(base: &Sprite, target_stencil: Option<&Sprite>) -> Option<Sprite> {
    let mut bmp = base.image.clone();
    if bmp.width <= 4 || bmp.height <= 4 {
        return None;
    }
    // Composite `Crate.swf#13` frame 10 (`crates/unlabeled_target.png`, 50x50 charcoal concentric
    // rings) directly centered over `crates/crate.png`'s dark beveled metal crate background so
    // Shield crates match the exact dark-metal aesthetic of all 8 original `Crate.swf` frames.
    if let Some(stencil) = target_stencil {
        let ox = ((bmp.width as i32) - (stencil.image.width as i32)) / 2;
        let oy = ((bmp.height as i32) - (stencil.image.height as i32)) / 2;
        blit_straight_nearest(&mut bmp, &stencil.image, ox, oy);
        return Some(Sprite::new(bmp, base.offset));
    }

    // Fallback when a custom skin pack omits `unlabeled_target.png`: draw `#333333` concentric
    // stencil rings directly onto `crate.png` without overwriting its dark-metal gradient.
    let w = bmp.width as f32;
    let h = bmp.height as f32;
    let cx = w * 0.5;
    let cy = h * 0.5;
    let outer_r = w * 0.24;
    let ring_half_w = (w * 0.038).max(1.4) * 0.5;
    let mid_r = w * 0.145;
    let dot_r = w * 0.058;
    let stencil_col = Rgba {
        r: 0x33,
        g: 0x33,
        b: 0x33,
        a: 0xFF,
    };

    for y in 0..bmp.height {
        for x in 0..bmp.width {
            let dist = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
            let cov = (ring_half_w + 0.5 - (dist - outer_r).abs())
                .max(ring_half_w + 0.5 - (dist - mid_r).abs())
                .max(dot_r + 0.5 - dist)
                .clamp(0.0, 1.0);
            if cov > 0.0 {
                let idx = (y as usize * bmp.width as usize + x as usize) * 4;
                let c = stencil_col.scale_alpha(cov);
                blend_straight_pixel(&mut bmp.data[idx..idx + 4], c.r, c.g, c.b, c.a);
            }
        }
    }

    Some(Sprite::new(bmp, base.offset))
}

// --- Minimal zero-dependency JSON parser for optional `manifest.json` in custom packs ---

#[derive(Clone, Debug)]
enum JsonVal {
    Null,
    Bool,
    Num(f64),
    Str(String),
    Arr(Vec<JsonVal>),
    Object(BTreeMap<String, JsonVal>),
}

impl JsonVal {
    fn as_f32(&self) -> Option<f32> {
        let Self::Num(n) = *self else {
            return None;
        };
        let f = n as f32;
        f.is_finite().then_some(f)
    }

    fn as_pair(&self) -> Option<(f32, f32)> {
        let Self::Arr(items) = self else {
            return None;
        };
        let [a, b] = items.as_slice() else {
            return None;
        };
        Some((a.as_f32()?, b.as_f32()?))
    }
}

fn parse_json(src: &str) -> Option<JsonVal> {
    let mut p = JsonParser {
        bytes: src.as_bytes(),
        pos: 0,
    };
    let val = p.parse_value()?;
    p.skip_ws();
    (p.pos == p.bytes.len()).then_some(val)
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Option<JsonVal> {
        self.skip_ws();
        match self.peek()? {
            b'{' => self.parse_object(),
            b'[' => self.parse_array(),
            b'"' => self.parse_string().map(JsonVal::Str),
            b't' => self.consume_literal(b"true").then_some(JsonVal::Bool),
            b'f' => self.consume_literal(b"false").then_some(JsonVal::Bool),
            b'n' => self.consume_literal(b"null").then_some(JsonVal::Null),
            b'-' | b'0'..=b'9' => self.parse_number().map(JsonVal::Num),
            _ => None,
        }
    }

    fn consume_literal(&mut self, lit: &[u8]) -> bool {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            true
        } else {
            false
        }
    }

    fn parse_number(&mut self) -> Option<f64> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let int_start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.pos == int_start {
            return None;
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            let frac_start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == frac_start {
                return None;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == exp_start {
                return None;
            }
        }
        std::str::from_utf8(&self.bytes[start..self.pos])
            .ok()?
            .parse::<f64>()
            .ok()
    }

    fn parse_hex4(&mut self) -> Option<u16> {
        if self.pos + 4 > self.bytes.len() {
            return None;
        }
        let s = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4]).ok()?;
        let v = u16::from_str_radix(s, 16).ok()?;
        self.pos += 4;
        Some(v)
    }

    fn parse_string(&mut self) -> Option<String> {
        if self.peek() != Some(b'"') {
            return None;
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Some(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self.bytes.get(self.pos)?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let hi = self.parse_hex4()?;
                        let code = if (0xD800..=0xDBFF).contains(&hi) {
                            if !self.consume_literal(b"\\u") {
                                return None;
                            }
                            let lo = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&lo) {
                                return None;
                            }
                            0x1_0000 + ((u32::from(hi - 0xD800)) << 10) + u32::from(lo - 0xDC00)
                        } else {
                            u32::from(hi)
                        };
                        out.push(char::from_u32(code)?);
                    }
                    _ => return None,
                }
            } else {
                let rest = std::str::from_utf8(&self.bytes[self.pos..]).ok()?;
                let ch = rest.chars().next()?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        None
    }

    fn parse_array(&mut self) -> Option<JsonVal> {
        if self.peek() != Some(b'[') {
            return None;
        }
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Some(JsonVal::Arr(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_ws();
            match self.peek()? {
                b',' => self.pos += 1,
                b']' => {
                    self.pos += 1;
                    return Some(JsonVal::Arr(items));
                }
                _ => return None,
            }
        }
    }

    fn parse_object(&mut self) -> Option<JsonVal> {
        if self.peek() != Some(b'{') {
            return None;
        }
        self.pos += 1;
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Some(JsonVal::Object(map));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return None;
            }
            self.pos += 1;
            let val = self.parse_value()?;
            map.insert(key, val);
            self.skip_ws();
            match self.peek()? {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    return Some(JsonVal::Object(map));
                }
                _ => return None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(rgba).unwrap();
        }
        out
    }

    fn solid_png(width: u32, height: u32, rgb: u32) -> Vec<u8> {
        let [_, r, g, b] = rgb.to_be_bytes();
        let mut data = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            data.extend_from_slice(&[r, g, b, 255]);
        }
        encode_rgba_png(width, height, &data)
    }

    fn pixel_at(bmp: &BitmapRgba, x: u32, y: u32) -> [u8; 4] {
        let idx = (y as usize * bmp.width as usize + x as usize) * 4;
        [
            bmp.data[idx],
            bmp.data[idx + 1],
            bmp.data[idx + 2],
            bmp.data[idx + 3],
        ]
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn building_a_skin_step_by_step_gives_the_same_pictures_as_in_one_go() {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local_assets/skins/4399_original");
        if !root.is_dir() {
            return;
        }
        let raw = RawAssetPack::load_from_dir(&root).unwrap();
        let whole = Skin::from_raw_pack(&raw).expect("original pack builds");
        let mut builder = SkinBuilder::new(raw).unwrap();
        let mut steps = 0;
        while !builder.step() {
            steps += 1;
        }
        // Many small pieces, so a page can spread them over frames.
        assert!(steps > 40, "{steps} steps");
        let stepped = builder.finish().unwrap();
        let bits = |s: &Option<TeamSprites>| s.as_ref().map(|t| t.iter().map(|x| x.image.data.clone()).collect::<Vec<_>>());
        assert_eq!(bits(&whole.hull), bits(&stepped.hull));
        assert_eq!(bits(&whole.side_tanks), bits(&stepped.side_tanks));
        for (a, b) in whole.turrets.iter().zip(&stepped.turrets) {
            assert_eq!(bits(a), bits(b));
        }
        assert_eq!(whole.extra_sprites.keys().collect::<Vec<_>>(), stepped.extra_sprites.keys().collect::<Vec<_>>());
        for (k, v) in &whole.extra_sprites {
            assert_eq!(v.image.data, stepped.extra_sprites[k].image.data, "{k}");
        }
        assert_eq!(whole.turret_variants.keys().collect::<Vec<_>>(), stepped.turret_variants.keys().collect::<Vec<_>>());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn loads_original_4399_pack_both_with_and_without_manifest_json() {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local_assets/skins/4399_original");
        if !root.is_dir() {
            return;
        }
        let full_raw = RawAssetPack::load_from_dir(&root).unwrap();
        for &rel in crate::default_4399_skin_paths() {
            assert!(
                full_raw.get(rel).is_some(),
                "default_4399_skin_paths entry missing on disk: {rel}"
            );
        }

        // Browser path: load ONLY the PNGs returned by `default_4399_skin_paths()` (no manifest.json).
        let mut png_only = RawAssetPack::new();
        for &rel in crate::default_4399_skin_paths() {
            png_only.insert(rel, full_raw.get(rel).unwrap().to_vec());
        }
        assert!(png_only.get("manifest.json").is_none());

        for raw in [&full_raw, &png_only] {
            let skin = Skin::from_raw_pack(raw).unwrap();
            // Pick a fully opaque, unshaded texel in each original background and one
            // fully black outline texel: all 19 palette pairs must be applied independently.
            for (index, (body, gun)) in COLORS.into_iter().enumerate() {
                let sprite = skin.side_tank(Team(index)).unwrap();
                assert_eq!(sprite.offset, (-36.0, -28.5));
                assert_eq!((sprite.image.width, sprite.image.height), (296, 166));
                let rgba = |x: usize, y: usize| {
                    let at = (y * 296 + x) * 4;
                    u32::from_be_bytes(sprite.image.data[at..at + 4].try_into().unwrap())
                };
                assert_eq!(rgba(266, 8), (gun << 8) | 255);
                assert_eq!(rgba(130, 64), (body << 8) | 255);
                assert_eq!(rgba(268, 2), 255);
            }
            for team in [
                Team::player(0, false),
                Team(1),
                Team(2),
                Team::player(1, true),
            ] {
                for weapon in [
                    WeaponKind::Bullet,
                    WeaponKind::Laser,
                    WeaponKind::Frag,
                    WeaponKind::Gatling,
                    WeaponKind::Homing,
                    WeaponKind::DeathRay,
                    WeaponKind::Mine,
                    WeaponKind::RcMissile,
                ] {
                    assert!(skin.tank(weapon, false, team).is_some());
                    assert!(skin.crate_for(weapon).is_some());
                }
                assert!(skin.tank(WeaponKind::Bullet, true, team).is_some());
                for kind in [
                    ProjectileKind::FragBomb,
                    ProjectileKind::Fragment,
                    ProjectileKind::Gatling,
                    ProjectileKind::Homing,
                    ProjectileKind::RcMissile,
                ] {
                    assert!(skin.projectile(kind, team).is_some());
                }
                let armed = skin.mine(true, team).unwrap();
                let off = skin.mine_blink(10, team).unwrap();
                assert_ne!(armed.image.data, off.image.data);
                assert!(skin.turret_variants.len() >= 22);
                assert!(skin.turret_variant("homing_spent", team).is_some());
            }
            assert!(skin.crate_face(CrateItem::Shield).is_some());
            let [hull, turret] = skin.tank(WeaponKind::Bullet, false, Team(0)).unwrap();
            assert_eq!(hull.offset, (-30.5, -40.5));
            assert_eq!((hull.image.width, hull.image.height), (244, 324));
            assert_eq!(turret.offset, (-22.75, -55.0));
            assert_eq!((turret.image.width, turret.image.height), (182, 311));
        }
    }

    #[test]
    fn uses_per_sprite_density_and_registrations_before_rotation() {
        let mut pack = RawAssetPack::new();
        pack.insert(
            "manifest.json",
            r#"{
                "designer": "重绘 \uD83C\uDFA8",
                "version": 1, "pixels_per_unit": 8.0e0, "sprites": {
                    "projectiles\/bullet.png": {"anchor": [3, 7]},
                    "projectiles/frag.png": {"offset": [-2.5, 1.25], "pixels_per_unit": 4},
                    "tank/hull_base.png": {"anchor": [2, 2]},
                    "tank/hull_overlay.png": {"offset": [0.25, -0.5], "pixels_per_unit": 4}
                }
            }"#
            .as_bytes()
            .to_vec(),
        );
        pack.insert("projectiles/bullet.png", solid_png(12, 20, 0x123456));
        pack.insert("projectiles/frag.png", solid_png(4, 6, 0x654321));
        pack.insert("tank/hull_base.png", solid_png(4, 4, 0x555555));
        pack.insert("tank/hull_overlay.png", solid_png(2, 2, 0xEEEEEE));

        let skin = Skin::from_raw_pack(&pack).unwrap();
        let bullet = skin.bullet.unwrap();
        assert_eq!((bullet.image.width, bullet.image.height), (6, 10));
        assert_eq!(bullet.offset, (-0.375, -0.875));

        let xf = bullet.transform(3.0, 90.0, 123.0, 77.0);
        let anchor = xf.apply(1.5, 3.5);
        assert!((anchor.0 - 123.0).abs() < 1e-4 && (anchor.1 - 77.0).abs() < 1e-4);
        let right = xf.apply(5.5, 3.5);
        assert!((right.0 - 123.0).abs() < 1e-4 && (right.1 - 80.0).abs() < 1e-4);

        assert_eq!(skin.frag.unwrap().offset, (-2.5, 1.25));
        let [hull, ..] = skin.hull.unwrap();
        assert_eq!(hull.offset, (-0.25, -0.5));
        assert_eq!((hull.image.width, hull.image.height), (4, 3));
        assert_eq!(pixel_at(&hull.image, 2, 0)[0], 0xEE);
        assert_eq!(pixel_at(&hull.image, 0, 2)[0], 0xFF);
    }

    #[test]
    fn set_rgb_preserves_coverage_and_composites_straight_rgba_overlay() {
        let base_pixels: [[u8; 4]; 7] = [
            [211, 151, 51, 255],
            [255, 255, 255, 255],
            [255, 255, 255, 255],
            [255, 255, 255, 255],
            [255, 255, 255, 255],
            [91, 83, 75, 128],
            [0, 0, 0, 0],
        ];
        let overlay_pixels: [[u8; 4]; 7] = [
            [0, 0, 0, 0],
            [255, 255, 255, 255],
            [0, 0, 0, 255],
            [77, 64, 51, 255],
            [0, 0, 0, 128],
            [0, 0, 0, 0],
            [255, 255, 255, 64],
        ];
        let mut pack = RawAssetPack::new();
        pack.insert(
            "manifest.json",
            br#"{"version":1,"pixels_per_unit":4,"sprites":{
                "tank/hull_base.png":{"anchor":[0,0]},
                "tank/hull_overlay.png":{"anchor":[0,0]}
            }}"#
            .to_vec(),
        );
        pack.insert(
            "tank/hull_base.png",
            encode_rgba_png(7, 1, &base_pixels.concat()),
        );
        pack.insert(
            "tank/hull_overlay.png",
            encode_rgba_png(7, 1, &overlay_pixels.concat()),
        );

        let skin = Skin::from_raw_pack(&pack).unwrap();
        let teams = skin.hull.unwrap();
        for (idx, (sprite, (rgb, _))) in teams.iter().zip(COLORS).enumerate() {
            let [_, r, g, b] = rgb.to_be_bytes();
            assert_eq!(pixel_at(&sprite.image, 0, 0), [r, g, b, 255], "team {idx}");
            assert_eq!(pixel_at(&sprite.image, 1, 0), overlay_pixels[1]);
            assert_eq!(pixel_at(&sprite.image, 2, 0), overlay_pixels[2]);
            assert_eq!(pixel_at(&sprite.image, 3, 0), overlay_pixels[3]);
            let p4 = pixel_at(&sprite.image, 4, 0);
            assert_eq!(p4[3], 255);
            assert!((i32::from(p4[0]) - i32::from(r) / 2).abs() <= 1);
            assert_eq!(pixel_at(&sprite.image, 5, 0), [r, g, b, 128]);
            assert_eq!(pixel_at(&sprite.image, 6, 0), [255, 255, 255, 64]);
        }
    }

    #[test]
    fn team_mapping_strictly_follows_snapshot_team_of() {
        // 6-player FFA (`team_of == None`) must NOT collapse to 3v3 Red/Blue!
        let ffa6 =
            tank_core::Battle::new_random_round(6, tank_core::BattleSettings::default(), None, 99)
                .unwrap();
        let ffa_snap = ffa6.snapshot();
        let ffa_teams: Vec<Team> = (0..6)
            .map(|id| Team::player_for_snapshot(id, &ffa_snap, false))
            .collect();
        for (i, a) in ffa_teams.iter().enumerate() {
            for b in &ffa_teams[i + 1..] {
                assert_ne!(a, b);
            }
        }

        // 2v2 uses distinct Red-family (0, 9) vs Blue-family (2, 6).
        let battle_2v2 = tank_core::Battle::new_configured_round(
            4,
            tank_core::BattleSettings::default().with_crates(tank_core::CrateSettings::default()),
            None,
            0x2026,
            true,
            true,
        )
        .unwrap();
        let snap_2v2 = battle_2v2.snapshot();
        assert_eq!(Team::player_for_snapshot(0, &snap_2v2, true), Team(0));
        assert_eq!(Team::player_for_snapshot(1, &snap_2v2, true), Team(9));
        assert_eq!(Team::player_for_snapshot(2, &snap_2v2, true), Team(2));
        assert_eq!(Team::player_for_snapshot(3, &snap_2v2, true), Team(6));

        // Custom 4-team battle maps strictly via `snapshot.team_of`.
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

#[cfg(test)]
mod author_color_tests {
    use super::*;
    use crate::render::tank::TankColors;
    use tank_core::{Battle, BattleSettings, BotProfile, DisplayBoard, DisplayEvent};

    fn snapshot(count: usize, teams: Option<&[u8]>) -> RenderSnapshot {
        let mut b = Battle::new_random_round(count, BattleSettings::default(), None, 7).unwrap();
        if let Some(t) = teams {
            b.set_custom_teams(t).unwrap();
        }
        b.snapshot()
    }

    fn board(colors: &[(u8, &str)]) -> DisplayBoard {
        let mut board = DisplayBoard::default();
        for &(slot, color) in colors {
            let info = BotProfile::new("Bot", "Me", "1", color);
            board.apply(0, &DisplayEvent::Profile { slot, info });
        }
        board
    }

    #[test]
    fn reads_short_and_long_hex_with_or_without_hash() {
        assert_eq!(parse_author_color("#4C769C"), Some(0x4C769C));
        assert_eq!(parse_author_color("4c769c"), Some(0x4C769C));
        assert_eq!(parse_author_color(" #458 "), Some(0x445588));
        assert_eq!(parse_author_color("blue"), None);
        assert_eq!(parse_author_color("#12345"), None);
        assert_eq!(parse_author_color("#+12345"), None);
    }

    #[test]
    fn authors_get_the_nearest_free_color_and_other_seats_keep_theirs() {
        // Seat 2 asks for red, which seat 0 (no bot.json) already has; seat 3 asks for teal.
        let snap = snapshot(4, None);
        let palette = author_palette(&board(&[(2, "#F00"), (3, "#10B090")]), &snap, false).unwrap();
        assert_eq!(palette[0], 0, "seat 0 keeps red");
        assert_eq!(palette[1], 1, "seat 1 keeps green");
        assert_ne!(palette[2], 0, "red is taken, so seat 2 gets the next closest");
        assert!(matches!(palette[2], 9..=15), "a red-ish shade, got {}", palette[2]);
        assert_eq!(palette[3], 10, "teal");
        let mut used: Vec<u8> = palette[..4].to_vec();
        used.sort_unstable();
        used.dedup();
        assert_eq!(used.len(), 4, "no two seats share a color");

        let mut snap = snap;
        snap.set_seat_palette(Some(palette));
        assert_eq!(Team::player_for_snapshot(3, &snap, false), Team(10));
        assert_eq!(TankColors::player_for_snapshot(3, &snap, false).turret, 0x14B896);
        assert_eq!(TankColors::player_for_snapshot(0, &snap, false), TankColors::player(0, false));
    }

    #[test]
    fn two_authors_wanting_one_color_split_it_by_seat_order() {
        let snap = snapshot(3, None);
        let palette = author_palette(&board(&[(1, "#00B8CC"), (2, "#00B8CC")]), &snap, false).unwrap();
        assert_eq!(palette[1], 6);
        assert_ne!(palette[2], 6);
        assert_ne!(palette[2], palette[0]);
    }

    #[test]
    fn teams_laika_and_games_without_colors_keep_the_usual_look() {
        let colors = board(&[(1, "#00B8CC")]);
        assert_eq!(author_palette(&colors, &snapshot(4, Some(&[0, 0, 1, 1])), false), None);
        assert_eq!(author_palette(&colors, &snapshot(2, None), true), None);
        assert_eq!(author_palette(&board(&[(1, "not a color")]), &snapshot(2, None), false), None);
        let snap = snapshot(4, Some(&[0, 0, 1, 1]));
        assert_eq!(TankColors::player_for_snapshot(1, &snap, false), TankColors::for_team(0));
    }
}
