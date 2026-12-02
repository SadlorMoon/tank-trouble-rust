use tank_core::battle::{FROZEN_TICKS, RESET_TICKS};
use tank_core::equipment::ELTOROCHARGETIME;
use tank_core::special::{FRAGFRAGMENTS, MINEDETONATETIME, MINEFRAGMENTS};
use tank_core::{
    EquipmentSnapshot, GameRng, MineSnapshot, Point, ProjectileKind, RenderSnapshot, RoundPhase,
    SplitMix64, TankPose, ToroPhase,
};
use tiny_skia::{
    FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path, PathBuilder,
    Point as SkPoint, RadialGradient, SpreadMode, Stroke, Transform,
};

use super::{color, local, polyline, translated, Canvas, TankColors, WHITE};

const BLACK: u32 = 0;
const DUST: u32 = 0xAAAAAA;
const GRAY_STEP: u32 = 0x111111;
const TANK_SMOKE_CLOUDS: usize = 10;
const TANK_FRAGMENTS: usize = 8;
const FRAG_SMOKE_CLOUDS: usize = 10;
const MISSILE_IMPACT_CLOUDS: usize = 20;
const CRATE_DUST_CLOUDS: usize = 20;
const CRATE_PUFF_CLOUDS: usize = 10;
const MISSILE_SMOKE_CLOUDS: usize = 5;
const TORO_SNORTS: usize = 15;
const AIMER_SEGMENTS: usize = 100;

#[derive(Clone, Copy)]
struct CloudStyle {
    diameter: f64,
    growth: f64,
    damping: f64,
    fade: (f64, f64),
    ground: bool,
}

const EXPLOSION: CloudStyle = CloudStyle {
    diameter: 15.0,
    growth: 0.02,
    damping: 0.93,
    fade: (3.0, 2.0),
    ground: false,
};
const LANDING: CloudStyle = CloudStyle {
    diameter: 10.0,
    damping: 0.85,
    fade: (4.0, 2.0),
    ground: true,
    ..EXPLOSION
};
const PUFF: CloudStyle = CloudStyle {
    diameter: 15.0,
    fade: (8.0, 5.0),
    ..LANDING
};
const DEBRIS_SMOKE: CloudStyle = CloudStyle {
    diameter: 3.0,
    damping: 0.9,
    fade: (3.0, 3.0),
    ..EXPLOSION
};
const EXHAUST: CloudStyle = CloudStyle {
    diameter: 4.0,
    damping: 0.95,
    fade: (4.0, 4.0),
    ..EXPLOSION
};
const SNORT: CloudStyle = CloudStyle {
    growth: 0.05,
    damping: 0.85,
    fade: (10.0, 10.0),
    ground: true,
    ..EXHAUST
};
const MUZZLE_SMOKE: CloudStyle = CloudStyle {
    fade: (9.0, 4.0),
    ..EXHAUST
};

struct Cloud {
    position: Point,
    velocity: Point,
    rgb: u32,
    alpha: f64,
    radius: f64,
    growth: f64,
    style: CloudStyle,
}

impl Cloud {
    fn tick(&mut self, rng: &mut SplitMix64) -> bool {
        self.radius += self.growth;
        self.alpha -= self.style.fade.0 - rng.rand_01() * self.style.fade.1;
        self.velocity = scaled(self.velocity, self.style.damping);
        self.position = translated(self.position, self.velocity);
        self.alpha > 0.0
    }
}

struct Debris {
    owner: usize,
    track: bool,
    corners: [Point; 4],
    position: Point,
    velocity: Point,
    angle: f64,
    spin: f64,
    age: u32,
    alpha: f64,
    active: bool,
}

impl Debris {
    fn new(owner: usize, center: Point, unit: f64, rng: &mut SplitMix64) -> Self {
        let direction = rng.rand_01() * std::f64::consts::TAU;
        let speed = (1.0 + rng.rand_01() * 3.0) * unit / 1.5;
        let velocity = Point::new(direction.cos() * speed, direction.sin() * speed);
        let mut corners =
            [(); 4].map(|()| Point::new(f64::from(rng.rand_int(10)), f64::from(rng.rand_int(10))));
        let centroid = corners
            .iter()
            .copied()
            .fold(Point::new(0.0, 0.0), translated);
        corners = corners.map(|point| delta(point, scaled(centroid, 0.25)));
        corners.sort_by(|a, b| a.y.atan2(a.x).total_cmp(&b.y.atan2(b.x)));
        Self {
            owner,
            track: rng.rand_01() > 0.4,
            corners,
            position: Point::new(
                center.x + velocity.x * f64::from(2 + rng.rand_int(5)),
                center.y + velocity.y * f64::from(2 + rng.rand_int(5)),
            ),
            velocity,
            angle: f64::from(rng.rand_int(360)),
            spin: signed(rng) * 60.0,
            age: 0,
            alpha: 100.0,
            active: true,
        }
    }

    fn tick(&mut self, snapshot: &RenderSnapshot, unit: f64) {
        self.age += 1;
        if self.active {
            let next = translated(self.position, self.velocity);
            let next_angle = self.angle + self.spin * 0.97;
            // Sample the swept corners so small-scale fragments cannot jump through walls.
            let travel = self.velocity.x.hypot(self.velocity.y) / unit;
            let spin_travel = self.spin.to_radians().abs() * 7.0;
            let steps = (2.0 * (travel + spin_travel)).ceil().max(1.0) as u32;
            for step in 1..=steps {
                let fraction = f64::from(step) / f64::from(steps);
                let position = between(self.position, next, fraction);
                let angle = self.angle + (next_angle - self.angle) * fraction;
                if self
                    .corners
                    .iter()
                    .any(|point| hit_wall(snapshot, local(position, angle, unit, point.x, point.y)))
                {
                    self.active = false;
                    break;
                }
            }
            if self.active {
                self.position = next;
                self.angle = next_angle;
            }
            self.velocity = scaled(self.velocity, 0.97);
            self.spin *= 0.97;
        }
        if !self.active
            || self.age >= 100
            || (self.velocity.x.abs() < 0.5 && self.velocity.y.abs() < 0.5)
        {
            self.alpha -= 5.0;
        }
    }
}

// RenderSnapshot exposes the same immutable wall segments and thickness used by Maze::hit_wall.
fn hit_wall(snapshot: &RenderSnapshot, point: Point) -> bool {
    let half = snapshot.wall_thickness() / 2.0;
    snapshot.wall_segments().iter().any(|wall| {
        let (start, end) = (wall.start(), wall.end());
        (start.x - half..=end.x + half).contains(&point.x)
            && (start.y - half..=end.y + half).contains(&point.y)
    })
}

struct Flash {
    position: Point,
    muzzle_angle: Option<f64>,
    radius: f64,
    age: u8,
    lifetime: u8,
}

pub(super) struct Vfx {
    previous: Option<RenderSnapshot>,
    clouds: Vec<Cloud>,
    debris: Vec<Debris>,
    flashes: Vec<Flash>,
    rng: SplitMix64,
    aimer_frame: u64,
    shake: f64,
    offset: Point,
}

impl Default for Vfx {
    fn default() -> Self {
        Self {
            previous: None,
            clouds: Vec::new(),
            debris: Vec::new(),
            flashes: Vec::new(),
            rng: SplitMix64::new(0x4399),
            aimer_frame: 0,
            shake: 0.0,
            offset: Point::new(0.0, 0.0),
        }
    }
}

impl Vfx {
    pub(super) fn update(&mut self, snapshot: &RenderSnapshot) {
        if !snapshot.frozen() {
            self.aimer_frame = self.aimer_frame.wrapping_add(1);
        }
        if self.previous.as_ref() == Some(snapshot) {
            return;
        }
        let previous = self.previous.take();
        let Some(previous) = previous.filter(|old| {
            old.round_number() == snapshot.round_number() && old.tick() <= snapshot.tick()
        }) else {
            self.clouds.clear();
            self.debris.clear();
            self.flashes.clear();
            self.shake = 0.0;
            self.offset = Point::new(0.0, 0.0);
            self.previous = Some(snapshot.clone());
            return;
        };

        let unit = snapshot.scale() / 50.0;
        let elapsed = snapshot.tick() - previous.tick();
        if !previous.frozen() {
            // A set of skipped draws can straddle the start of the freeze.
            let frozen_ticks = match snapshot.phase() {
                RoundPhase::Frozen { ticks_left } => 1 + FROZEN_TICKS - ticks_left,
                RoundPhase::Reset { ticks_left } => 1 + FROZEN_TICKS + RESET_TICKS - ticks_left,
                _ => 0,
            };
            let active_ticks = elapsed.saturating_sub(u64::from(frozen_ticks));
            for _ in 0..active_ticks {
                if self.clouds.is_empty() && self.debris.is_empty() && self.flashes.is_empty() {
                    break;
                }
                self.advance_particles(snapshot, unit);
            }
            let old_shake = self.shake;
            self.shake = (self.shake - 0.5 * active_ticks as f64).max(0.0);
            self.transitions(&previous, snapshot, unit);
            if !snapshot.frozen() && elapsed > 0 {
                self.emit_continuous(&previous, snapshot, unit);
            }
            if active_ticks > 0 || self.shake != old_shake {
                let range = self.shake.ceil() as u32;
                self.offset = Point::new(
                    f64::from(self.rng.rand_int(range)) - self.shake / 2.0,
                    f64::from(self.rng.rand_int(range)) - self.shake / 2.0,
                );
            }
        }
        self.previous = Some(snapshot.clone());
    }

    pub(super) fn screen_offset(&self, scale: f32) -> (i32, i32) {
        let scale = f64::from(scale);
        (
            (self.offset.x * scale).round() as i32,
            (self.offset.y * scale).round() as i32,
        )
    }

    fn advance_particles(&mut self, snapshot: &RenderSnapshot, unit: f64) {
        self.clouds.retain_mut(|cloud| cloud.tick(&mut self.rng));
        self.flashes.retain_mut(|flash| {
            flash.age += 1;
            flash.age < flash.lifetime
        });
        for fragment in &mut self.debris {
            if fragment.active && !(fragment.age + 1).is_multiple_of(3) {
                let velocity = scaled(jitter(&mut self.rng), 0.5 * unit);
                let rgb = self.rng.rand_int(4) * GRAY_STEP;
                self.clouds.push(cloud(
                    fragment.position,
                    velocity,
                    unit,
                    rgb,
                    30.0,
                    DEBRIS_SMOKE,
                ));
            }
            fragment.tick(snapshot, unit);
        }
        self.debris.retain(|fragment| fragment.alpha > 0.0);
    }

    fn transitions(&mut self, previous: &RenderSnapshot, snapshot: &RenderSnapshot, unit: f64) {
        for tank in snapshot.tanks().iter().filter(|tank| !tank.alive) {
            if previous
                .tanks()
                .iter()
                .any(|old| old.id == tank.id && old.alive)
            {
                self.burst(tank.pose.position, unit, TANK_SMOKE_CLOUDS, EXPLOSION);
                for _ in 0..TANK_FRAGMENTS {
                    self.debris.push(Debris::new(
                        tank.id,
                        tank.pose.position,
                        unit,
                        &mut self.rng,
                    ));
                }
                self.kick();
            }
        }
        for item in snapshot.crates() {
            let old = previous
                .crates()
                .iter()
                .find(|old| old.position == item.position && old.angle_deg == item.angle_deg);
            if old.is_none() {
                self.burst(item.position, unit, CRATE_PUFF_CLOUDS, PUFF);
            }
            if item.landed && old.is_none_or(|old| !old.landed) {
                self.burst(item.position, unit, CRATE_DUST_CLOUDS, LANDING);
            }
        }
        self.detonations(previous, snapshot, unit);
        self.muzzle_flashes(previous, snapshot, unit);
    }

    fn kick(&mut self) {
        self.shake = (self.shake + 7.0).min(8.0);
    }

    fn burst(&mut self, center: Point, unit: f64, count: usize, style: CloudStyle) {
        for _ in 0..count {
            let velocity = scaled(jitter(&mut self.rng), unit);
            let (position, rgb) = if style.ground {
                let drift = scaled(jitter(&mut self.rng), unit);
                let spread = Point::new(
                    velocity.x * (1.0 + 3.0 * self.rng.rand_01()),
                    velocity.y * (1.0 + 3.0 * self.rng.rand_01()),
                );
                (translated(translated(center, spread), drift), DUST)
            } else {
                let offset = Point::new(
                    velocity.x * f64::from(1 + self.rng.rand_int(6))
                        + unit * (f64::from(self.rng.rand_int(2)) - 1.0),
                    velocity.y * f64::from(1 + self.rng.rand_int(6))
                        + unit * (f64::from(self.rng.rand_int(2)) - 1.0),
                );
                (translated(center, offset), self.rng.rand_int(4) * GRAY_STEP)
            };
            let alpha = f64::from(40 + self.rng.rand_int(20));
            self.clouds
                .push(cloud(position, velocity, unit, rgb, alpha, style));
        }
    }

    fn detonations(&mut self, previous: &RenderSnapshot, snapshot: &RenderSnapshot, unit: f64) {
        let elapsed = snapshot.tick() - previous.tick();
        if elapsed == 0 {
            return;
        }

        // Bombs and mines append a batch at the exact detonation point. This also
        // observes a bomb that hits on its launch tick and never appears as a flight.
        let mut burst_points = Vec::new();
        for batch in snapshot
            .projectiles()
            .chunk_by(|a, b| a.owner == b.owner && a.kind == b.kind && a.position == b.position)
        {
            let shot = &batch[0];
            if shot.kind == ProjectileKind::Fragment
                && batch.len() >= FRAGFRAGMENTS.min(MINEFRAGMENTS)
                && !previous.projectiles().iter().any(|old| {
                    old.kind == shot.kind
                        && old.owner == shot.owner
                        && old.position == shot.position
                })
            {
                burst_points.push((shot.owner, shot.position));
                self.explosion_flash(shot.position, unit, FRAG_SMOKE_CLOUDS);
            }
        }

        for old in previous.projectiles().iter().filter(|shot| {
            matches!(
                shot.kind,
                ProjectileKind::FragBomb | ProjectileKind::Homing | ProjectileKind::RcMissile
            )
        }) {
            if snapshot
                .projectiles()
                .iter()
                .any(|shot| shot.owner == old.owner && shot.kind == old.kind)
            {
                continue;
            }
            if old.kind != ProjectileKind::FragBomb {
                self.explosion_flash(old.position, unit, MISSILE_IMPACT_CLOUDS);
            } else if elapsed > 1 && !burst_points.iter().any(|&(owner, _)| owner == old.owner) {
                let fragments = |state: &RenderSnapshot| {
                    state
                        .projectiles()
                        .iter()
                        .filter(|shot| {
                            shot.kind == ProjectileKind::Fragment && shot.owner == old.owner
                        })
                        .count()
                };
                if fragments(snapshot) > fragments(previous) {
                    self.explosion_flash(old.position, unit, FRAG_SMOKE_CLOUDS);
                }
            }
        }
        if elapsed > 1 {
            for mine in previous.mines().iter().filter(|mine| {
                mine.detonation_left
                    .is_some_and(|left| u64::from(left) <= elapsed)
                    && !burst_points.contains(&(mine.owner, mine.position))
            }) {
                self.explosion_flash(mine.position, unit, FRAG_SMOKE_CLOUDS);
            }
        }
    }

    fn explosion_flash(&mut self, center: Point, unit: f64, count: usize) {
        self.burst(center, unit, count, EXPLOSION);
        self.flashes.push(Flash {
            position: center,
            muzzle_angle: None,
            radius: 10.0 * unit,
            age: 0,
            lifetime: 4,
        });
        self.kick();
    }

    fn muzzle_flashes(&mut self, previous: &RenderSnapshot, snapshot: &RenderSnapshot, unit: f64) {
        let old: Vec<_> = shots(previous).collect();
        let mut matched = vec![false; old.len()];
        let elapsed = snapshot.tick().saturating_sub(previous.tick()).max(1) as f64;
        for shot in shots(snapshot) {
            let candidate = old
                .iter()
                .enumerate()
                .filter(|&(index, prior)| {
                    if matched[index] || prior.owner != shot.owner || prior.kind != shot.kind {
                        return false;
                    }
                    let reach = magnitude(shot.velocity).max(magnitude(prior.velocity)) * elapsed;
                    distance(shot.position, prior.position) <= reach + 1e-6
                })
                .min_by(|(_, a), (_, b)| {
                    let prediction_error = |prior: &Shot| {
                        distance(
                            shot.position,
                            translated(prior.position, scaled(prior.velocity, elapsed)),
                        )
                    };
                    prediction_error(a).total_cmp(&prediction_error(b))
                });
            if let Some((index, _)) = candidate {
                matched[index] = true;
                continue;
            }
            let Some(owner) = snapshot.tanks().iter().find(|tank| tank.id == shot.owner) else {
                continue;
            };
            let pose = owner.pose;
            let muzzle = local(
                pose.position,
                pose.angle_deg,
                snapshot.scale(),
                0.0,
                -4.5 / 16.0,
            );
            // A missing match far from the muzzle is an old shot with ambiguous identity.
            if distance(shot.position, muzzle) <= (magnitude(shot.velocity) + 2.0 * unit) * elapsed
            {
                self.muzzle(muzzle, pose.angle_deg, unit);
            }
        }
        for laser in snapshot.lasers() {
            if previous.lasers().iter().all(|old| old.owner != laser.owner) {
                if let Some(tank) = snapshot.tanks().iter().find(|tank| tank.id == laser.owner) {
                    if let Some(&muzzle) = laser.points.first() {
                        self.muzzle(muzzle, tank.pose.angle_deg, unit);
                    }
                }
            }
        }
    }

    fn muzzle(&mut self, center: Point, angle: f64, unit: f64) {
        self.flashes.push(Flash {
            position: center,
            muzzle_angle: Some(angle),
            radius: 3.8 * unit,
            age: 0,
            lifetime: 2,
        });
        let direction = local(Point::new(0.0, 0.0), angle, unit, 0.0, -1.5);
        for _ in 0..3 {
            let velocity = translated(direction, scaled(jitter(&mut self.rng), unit));
            self.clouds
                .push(cloud(center, velocity, unit, 0x666666, 25.0, MUZZLE_SMOKE));
        }
    }

    fn emit_continuous(&mut self, previous: &RenderSnapshot, snapshot: &RenderSnapshot, unit: f64) {
        for shot in snapshot.projectiles().iter().filter(|shot| {
            matches!(
                shot.kind,
                ProjectileKind::Homing | ProjectileKind::RcMissile
            )
        }) {
            let backwards = local(Point::new(0.0, 0.0), shot.angle_deg, unit, 0.0, 8.0);
            for _ in 0..MISSILE_SMOKE_CLOUDS {
                let velocity = translated(
                    scaled(shot.velocity, -0.2),
                    scaled(jitter(&mut self.rng), 0.5 * unit),
                );
                let offset = translated(backwards, scaled(jitter(&mut self.rng), 2.5 * unit));
                let rgb = (2 + self.rng.rand_int(4)) * GRAY_STEP;
                self.clouds.push(cloud(
                    translated(shot.position, offset),
                    velocity,
                    unit,
                    rgb,
                    20.0,
                    EXHAUST,
                ));
            }
        }
        for tank in snapshot.tanks().iter().filter(|tank| tank.alive) {
            if let Some(old) = previous
                .tanks()
                .iter()
                .find(|old| old.alive && old.id == tank.id)
            {
                let motion = delta(tank.pose.position, old.pose.position);
                if magnitude(motion) > 0.05 * unit {
                    self.track_dust(tank.pose, motion, unit);
                }
            }
        }
        for &equipment in snapshot.equipment() {
            if let EquipmentSnapshot::ElToro {
                owner,
                phase: ToroPhase::Charging { ticks_left },
                horns,
                ..
            } = equipment
            {
                if ticks_left > ELTOROCHARGETIME - 5 {
                    if let Some(tank) = snapshot.tanks().iter().find(|tank| tank.id == owner) {
                        let nose = between(horns[0], horns[1], 0.5);
                        self.snort(nose, tank.pose.angle_deg, unit);
                    }
                }
            }
        }
    }

    fn track_dust(&mut self, pose: TankPose, motion: Point, unit: f64) {
        let backward = scaled(motion, -3.0 * unit / magnitude(motion));
        for side in [-1.0, 1.0] {
            let position = local(pose.position, pose.angle_deg, unit, side * 6.0, 9.0);
            let velocity = translated(backward, scaled(jitter(&mut self.rng), unit));
            self.clouds
                .push(cloud(position, velocity, unit, DUST, 45.0, LANDING));
        }
    }

    fn snort(&mut self, center: Point, angle: f64, unit: f64) {
        for _ in 0..TORO_SNORTS {
            let side = if self.rng.rand_01() > 0.5 { 1.0 } else { -1.0 };
            let position = local(center, angle, unit, 3.125 * side, 3.125);
            let direction = local(
                Point::new(0.0, 0.0),
                angle - 0.9_f64.to_degrees() * side,
                unit,
                5.0 * side,
                0.0,
            );
            let velocity = translated(direction, scaled(jitter(&mut self.rng), unit));
            let rgb = (6 + self.rng.rand_int(4)) * GRAY_STEP;
            self.clouds
                .push(cloud(position, velocity, unit, rgb, 20.0, SNORT));
        }
    }

    pub(super) fn draw_clouds(&self, canvas: &mut Canvas<'_>, origin: Point, ground: bool) {
        for cloud in self
            .clouds
            .iter()
            .filter(|cloud| cloud.style.ground == ground)
        {
            canvas.circle(
                translated(cloud.position, origin),
                cloud.radius,
                cloud.rgb,
                opacity(cloud.alpha),
            );
        }
    }

    pub(super) fn draw_particles(
        &self,
        canvas: &mut Canvas<'_>,
        origin: Point,
        unit: f64,
        laika: bool,
    ) {
        for fragment in &self.debris {
            let center = translated(fragment.position, origin);
            let points = fragment
                .corners
                .map(|p| local(center, fragment.angle, unit, p.x, p.y));
            let rgb = if fragment.track {
                // AS1 uses the player's trac color, independently of the turret.
                match (fragment.owner, laika) {
                    (0, _) => 0xFF0000,
                    (1, true) => 0x262626,
                    (1, false) => 0x00FF00,
                    _ => 0x0000FF,
                }
            } else {
                TankColors::player(fragment.owner, laika).turret
            };
            if let Some(path) = polyline(&points, true) {
                let alpha = opacity(fragment.alpha);
                canvas.fill(&path, rgb, alpha);
                canvas.stroke(&path, BLACK, alpha, &beam_style(1.0));
            }
        }
        self.draw_clouds(canvas, origin, false);
        for flash in &self.flashes {
            let progress = f64::from(flash.age) / f64::from(flash.lifetime);
            let radius = flash.radius * (1.0 + progress);
            let center = translated(flash.position, origin);
            let alpha = (255.0 * (1.0 - progress)) as u8;
            if let Some(angle) = flash.muzzle_angle {
                let points = [
                    (0.0, -1.6),
                    (0.24, -0.4),
                    (0.66, 0.1),
                    (0.19, 0.22),
                    (0.0, 0.65),
                    (-0.19, 0.22),
                    (-0.66, 0.1),
                    (-0.24, -0.4),
                ]
                .map(|(x, y)| local(center, angle, radius, x, y));
                if let Some(path) = polyline(&points, true) {
                    canvas.fill(&path, 0xFFAE39, alpha);
                }
                canvas.circle(center, 0.35 * radius, WHITE, alpha);
            } else {
                canvas.radial_disc(
                    center,
                    radius,
                    &[
                        (0.0, WHITE, alpha),
                        (0.4, 0xFFDC8C, alpha),
                        (0.75, 0xFF8F37, alpha / 3),
                        (1.0, 0xFF8F37, 0),
                    ],
                );
            }
        }
    }

    pub(super) fn draw_aimers(
        &self,
        canvas: &mut Canvas<'_>,
        snapshot: &RenderSnapshot,
        origin: Point,
        laika: bool,
    ) {
        let unit = snapshot.scale() / 50.0;
        let mut rng = SplitMix64::new(self.aimer_frame);
        for mark in snapshot.aimers() {
            if let Some(path) = aimer_path(&mark.points, origin, unit, &mut rng) {
                canvas.laser_stroke(&path, unit, TankColors::player(mark.owner, laika).turret);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Shot {
    owner: usize,
    kind: Option<ProjectileKind>,
    position: Point,
    velocity: Point,
}

fn shots(snapshot: &RenderSnapshot) -> impl Iterator<Item = Shot> + '_ {
    snapshot
        .bullets()
        .iter()
        .map(|shot| Shot {
            owner: shot.owner,
            kind: None,
            position: shot.position,
            velocity: shot.velocity,
        })
        .chain(
            snapshot
                .projectiles()
                .iter()
                .filter(|shot| shot.kind != ProjectileKind::Fragment)
                .map(|shot| Shot {
                    owner: shot.owner,
                    kind: Some(shot.kind),
                    position: shot.position,
                    velocity: shot.velocity,
                }),
        )
}

fn cloud(
    position: Point,
    velocity: Point,
    unit: f64,
    rgb: u32,
    alpha: f64,
    style: CloudStyle,
) -> Cloud {
    let radius = style.diameter * unit / 2.0;
    Cloud {
        position,
        velocity,
        rgb,
        alpha,
        radius,
        growth: radius * style.growth,
        style,
    }
}

fn opacity(percent: f64) -> u8 {
    (percent * 255.0 / 100.0).round() as u8
}

fn magnitude(point: Point) -> f64 {
    point.x.hypot(point.y)
}

fn distance(a: Point, b: Point) -> f64 {
    magnitude(delta(a, b))
}

fn scaled(p: Point, factor: f64) -> Point {
    Point::new(p.x * factor, p.y * factor)
}

fn delta(a: Point, b: Point) -> Point {
    Point::new(a.x - b.x, a.y - b.y)
}

fn between(from: Point, to: Point, fraction: f64) -> Point {
    translated(from, scaled(delta(to, from), fraction))
}

fn signed(rng: &mut SplitMix64) -> f64 {
    2.0 * rng.rand_01() - 1.0
}

fn jitter(rng: &mut SplitMix64) -> Point {
    Point::new(signed(rng), signed(rng))
}

fn beam_style(width: f64) -> Stroke {
    Stroke {
        width: width as f32,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    }
}

fn aimer_path(points: &[Point], origin: Point, unit: f64, rng: &mut impl GameRng) -> Option<Path> {
    let mut path = PathBuilder::new();
    let stride = 2.0 * unit;
    let mut remaining = 0.0;
    let mut lit = false;
    let mut segments = 0;
    for edge in points.windows(2) {
        let length = distance(edge[0], edge[1]);
        let mut covered = 0.0;
        while covered + 1e-9 < length {
            if remaining <= 1e-9 {
                if segments == AIMER_SEGMENTS {
                    return path.finish();
                }
                segments += 1;
                remaining = stride;
                lit = rng.rand_01() > 0.7;
                if lit {
                    let start = translated(between(edge[0], edge[1], covered / length), origin);
                    path.move_to(start.x as f32, start.y as f32);
                }
            }
            let step = remaining.min(length - covered);
            covered += step;
            remaining -= step;
            if lit {
                let end = translated(between(edge[0], edge[1], covered / length), origin);
                path.line_to(end.x as f32, end.y as f32);
            }
        }
    }
    path.finish()
}

impl Canvas<'_> {
    fn radial_disc(&mut self, center: Point, radius: f64, stops: &[(f32, u32, u8)]) {
        self.radial_layer(center, center, radius, radius, stops);
    }

    fn radial_layer(
        &mut self,
        clip_center: Point,
        center: Point,
        clip_radius: f64,
        radius: f64,
        stops: &[(f32, u32, u8)],
    ) {
        let Some(path) = PathBuilder::from_circle(
            clip_center.x as f32,
            clip_center.y as f32,
            clip_radius as f32,
        ) else {
            return;
        };
        let center = sk_point(center);
        if let Some(shader) = RadialGradient::new(
            center,
            center,
            radius as f32,
            gradient_stops(stops),
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let paint = Paint {
                shader,
                anti_alias: true,
                ..Paint::default()
            };
            self.scene
                .fill_path(&path, &paint, FillRule::Winding, self.transform, None);
        }
    }

    fn laser_stroke(&mut self, path: &Path, unit: f64, turret: u32) {
        self.stroke(path, BLACK, 76, &beam_style(3.0 * unit));
        self.stroke(path, turret, 255, &beam_style(2.0 * unit));
    }

    pub(super) fn lasers(&mut self, snapshot: &RenderSnapshot, origin: Point, laika: bool) {
        let unit = snapshot.scale() / 50.0;
        for beam in snapshot.lasers() {
            let points: Vec<_> = beam.points.iter().map(|&p| translated(p, origin)).collect();
            if let Some(path) = polyline(&points, false) {
                self.laser_stroke(&path, unit, TankColors::player(beam.owner, laika).turret);
            }
        }
    }

    pub(super) fn equipment(&mut self, snapshot: &RenderSnapshot, origin: Point, laika: bool) {
        let unit = snapshot.scale() / 50.0;
        for &equipment in snapshot.equipment() {
            match equipment {
                EquipmentSnapshot::Shield {
                    owner,
                    center,
                    radius,
                    impacts_left,
                    wave_phase,
                    impacts,
                } => {
                    let center = translated(center, origin);
                    let rgb = TankColors::player(owner, laika).turret;
                    let strength = if impacts_left == 0 { 0.55 } else { 1.0 };
                    let alpha = |value: f64| (value * strength) as u8;
                    self.radial_disc(
                        center,
                        radius,
                        &[
                            (0.0, rgb, alpha(12.0)),
                            (0.62, rgb, alpha(17.0)),
                            (0.79, rgb, alpha(38.0)),
                            (0.9, rgb, alpha(130.0)),
                            (0.965, WHITE, alpha(152.0)),
                            (0.99, rgb, alpha(130.0)),
                            (1.0, rgb, 0),
                        ],
                    );
                    let wave = 0.1 + 0.81 * f64::from(wave_phase) / 42.0;
                    let radius_ratio = wave as f32;
                    self.radial_disc(
                        center,
                        radius,
                        &[
                            ((radius_ratio - 0.12).max(0.0), WHITE, 0),
                            (radius_ratio, WHITE, alpha(134.0 * (1.0 - wave * 0.5))),
                            ((radius_ratio + 0.075).min(1.0), rgb, 0),
                        ],
                    );
                    for impact in impacts
                        .into_iter()
                        .flatten()
                        .filter(|impact| impact.age < 12)
                    {
                        let point = translated(center, impact.offset);
                        let t = f64::from(impact.age) / 12.0;
                        let spread = (2.0 + t * 15.0) * unit;
                        let light = (220.0 * (1.0 - t)) as u8;
                        // A clipped radial wave travels inward while a separate crest expands outside.
                        self.radial_layer(
                            center,
                            point,
                            radius,
                            spread,
                            &[
                                (0.0, WHITE, light / 2),
                                (0.6, rgb, 0),
                                (0.82, WHITE, light),
                                (1.0, rgb, 0),
                            ],
                        );
                        self.radial_disc(
                            point,
                            spread * 0.74,
                            &[
                                (0.0, WHITE, 0),
                                (0.68, rgb, 0),
                                (0.84, WHITE, light / 2),
                                (1.0, rgb, 0),
                            ],
                        );
                    }
                }
                EquipmentSnapshot::ElToro {
                    owner,
                    phase,
                    horns,
                    radius,
                    ..
                } => {
                    let rgb = TankColors::player(owner, laika).turret;
                    let strength = match phase {
                        ToroPhase::Ready => 0.28,
                        ToroPhase::Charging { ticks_left } => {
                            1.0 - 0.6 * f64::from(ticks_left) / f64::from(ELTOROCHARGETIME)
                        }
                        ToroPhase::Running { .. } => 1.0,
                    };
                    for horn in horns.map(|p| translated(p, origin)) {
                        self.radial_disc(
                            horn,
                            radius * (0.7 + 0.62 * strength),
                            &[
                                (0.0, WHITE, (225.0 * strength) as u8),
                                (0.28, rgb, (230.0 * strength) as u8),
                                (0.66, rgb, (127.0 * strength) as u8),
                                (1.0, rgb, 0),
                            ],
                        );
                    }
                }
            }
        }
    }

    pub(super) fn toro_trails(&mut self, snapshot: &RenderSnapshot, origin: Point, laika: bool) {
        for trail in snapshot.toro_trails().iter().rev() {
            let corners = trail.corners.map(|p| translated(p, origin));
            let start = between(corners[0], corners[3], 0.5);
            let end = between(corners[1], corners[2], 0.5);
            let rgb = TankColors::player(trail.owner, laika).turret;
            let alpha = opacity(80.0 - f64::from(trail.age) * 20.0);
            let Some(path) = polyline(&corners, true) else {
                continue;
            };
            if let Some(shader) = LinearGradient::new(
                sk_point(start),
                sk_point(end),
                gradient_stops(&[
                    (0.0, rgb, alpha / 4),
                    (0.65, rgb, alpha / 2),
                    (1.0, rgb, alpha),
                ]),
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let paint = Paint {
                    shader,
                    anti_alias: true,
                    ..Paint::default()
                };
                self.scene
                    .fill_path(&path, &paint, FillRule::Winding, self.transform, None);
            }
        }
    }

    pub(super) fn death_rays(&mut self, snapshot: &RenderSnapshot, origin: Point, laika: bool) {
        let unit = snapshot.scale() / 50.0;
        for ray in snapshot.death_rays() {
            let rgb = TankColors::player(ray.owner, laika).turret;
            let center = translated(ray.origin, origin);
            if ray.charge_radius > 0.0 {
                let pulse = 1.0 - f64::from(ray.warmup_left % 5) / 5.0;
                self.radial_disc(
                    center,
                    ray.charge_radius * (1.2 + 0.3 * pulse),
                    &[
                        (0.0, BLACK, 255),
                        (0.51, BLACK, 248),
                        (0.64, rgb, 180),
                        (0.76, BLACK, 225),
                        (0.87, BLACK, 68),
                        (1.0, BLACK, 0),
                    ],
                );
                self.ring(
                    center,
                    ray.charge_radius * (1.0 + 0.45 * pulse),
                    BLACK,
                    opacity(70.0 * (1.0 - pulse)),
                    unit,
                );
            }
            let points: Vec<_> = ray.points.iter().map(|&p| translated(p, origin)).collect();
            let Some(path) = polyline(&points, false) else {
                continue;
            };
            let width = ray.thickness * (1.0 + 0.14 * (f64::from(ray.active_left) * 1.7).sin());
            self.stroke(&path, BLACK, 230, &beam_style(width + unit));
            self.stroke(&path, rgb, 255, &beam_style(width));
            let heading = delta(points[1], points[0]);
            let length = magnitude(heading);
            if length <= f64::EPSILON {
                self.stroke(&path, WHITE, 255, &beam_style(width * 0.5));
                continue;
            }
            let heading = scaled(heading, 1.0 / length);
            let start = translated(
                center,
                scaled(heading, f64::from(ray.active_left) * 5.0 * unit),
            );
            let end = translated(start, scaled(heading, 55.0 * unit));
            if let Some(shader) = LinearGradient::new(
                sk_point(start),
                sk_point(end),
                gradient_stops(&[(0.0, WHITE, 255), (0.5, rgb, 255), (1.0, WHITE, 255)]),
                SpreadMode::Repeat,
                Transform::identity(),
            ) {
                let paint = Paint {
                    shader,
                    anti_alias: true,
                    ..Paint::default()
                };
                self.scene.stroke_path(
                    &path,
                    &paint,
                    &beam_style(width * 0.5),
                    self.transform,
                    None,
                );
            }
        }
    }

    pub(super) fn remote_waves(&mut self, snapshot: &RenderSnapshot, origin: Point, laika: bool) {
        let unit = snapshot.scale() / 50.0;
        for signal in snapshot.remote_signals() {
            let from = translated(signal.source, origin);
            let to = translated(signal.target, origin);
            let rgb = TankColors::player(signal.owner, laika).turret;
            let heading = delta(to, from);
            let angle = heading.y.atan2(heading.x);
            if let Some(path) = polyline(&[from, to], false) {
                self.stroke(&path, rgb, 37, &beam_style(0.65 * unit));
            }
            for offset in [0.0, 1.0 / 3.0, 2.0 / 3.0] {
                let phase = (signal.phase + offset) % 1.0;
                let center = between(from, to, phase);
                let radius = signal.diameter * (0.07 + phase * 0.3);
                let points = [-0.85, -0.57, -0.28, 0.0, 0.28, 0.57, 0.85].map(|bend| {
                    let direction = angle + bend;
                    translated(
                        center,
                        Point::new(radius * direction.cos(), radius * direction.sin()),
                    )
                });
                if let Some(path) = polyline(&points, false) {
                    let alpha = (142.0 * (1.0 - phase)) as u8;
                    self.stroke(&path, rgb, alpha, &beam_style(1.6 * unit));
                    self.stroke(&path, WHITE, alpha, &beam_style(0.65 * unit));
                }
            }
        }
    }

    pub(super) fn mine_warning(&mut self, mine: &MineSnapshot, center: Point, unit: f64) {
        let pulse = match mine.detonation_left {
            Some(left) => {
                f64::from(MINEDETONATETIME - left.min(MINEDETONATETIME))
                    / f64::from(MINEDETONATETIME)
            }
            None if mine.deadly_delay > 0 => f64::from(mine.deadly_delay % 6) / 6.0,
            None => return,
        };
        let alpha = (mine.opacity * (70.0 + 155.0 * pulse)) as u8;
        self.radial_disc(
            center,
            (8.0 + 4.0 * pulse) * unit,
            &[
                (0.0, 0xFF9C25, alpha),
                (0.52, 0xFF5129, alpha / 2),
                (0.77, 0xFF5129, 0),
                (0.88, 0xFF5129, alpha),
                (1.0, 0xFF5129, 0),
            ],
        );
    }
}

fn sk_point(point: Point) -> SkPoint {
    SkPoint::from_xy(point.x as f32, point.y as f32)
}

fn gradient_stops(stops: &[(f32, u32, u8)]) -> Vec<GradientStop> {
    stops
        .iter()
        .map(|&(stop, rgb, alpha)| GradientStop::new(stop, color(rgb, alpha)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interpolate::RenderFrame;
    use crate::render::{arena_origin, Frame, HudCache, FLOOR, HEIGHT, WIDTH};
    use tank_core::battle::AFTERMATH_TICKS;
    use tank_core::{Battle, BattleSettings, Cell, EquipmentKind, Maze, TankInput, WeaponKind};
    use tiny_skia::Pixmap;

    const SIZE: (usize, usize) = (WIDTH * 2, HEIGHT * 2);
    const IDLE: TankInput = TankInput {
        forward: false,
        backward: false,
        left: false,
        right: false,
        fire: false,
    };
    const FIRE: TankInput = TankInput { fire: true, ..IDLE };

    fn corridor(spawn_columns: &[u32]) -> Battle {
        let passages: Vec<_> = (1..12)
            .map(|x| (Cell::new(x - 1, 0), Cell::new(x, 0)))
            .collect();
        let maze = Maze::from_passages(12, 1, &passages).unwrap();
        let spawns: Vec<_> = spawn_columns
            .iter()
            .map(|&column| TankPose::new(maze.cell_center(Cell::new(column, 0)).unwrap(), 90.0))
            .collect();
        Battle::new(maze, BattleSettings::default(), &spawns).unwrap()
    }

    fn headless() -> Frame {
        Frame::with_hud(HudCache::default(), None)
    }

    fn draw(frame: &mut Frame, snapshot: &RenderSnapshot) {
        frame
            .draw(RenderFrame::still(snapshot), false, None, SIZE)
            .unwrap();
    }

    fn index(point: Point) -> usize {
        (point.y * 2.0) as usize * SIZE.0 + (point.x * 2.0) as usize
    }

    #[test]
    fn aimer_flickers_from_the_muzzle_and_fired_laser_keeps_the_turret_and_shadow_colors() {
        let mut battle = corridor(&[1, 10]);
        assert!(battle.debug_set_weapon(0, WeaponKind::Laser));
        battle.step(&[IDLE, IDLE]).unwrap();
        let ready = battle.snapshot();
        let unit = ready.scale() / 50.0;
        let muzzle = translated(ready.aimers()[0].points[0], arena_origin(&ready));
        let turret = TankColors::player(0, false).turret;
        let mut frame = headless();
        let samples = (2..18).map(|x| index(Point::new(muzzle.x + f64::from(x) * unit, muzzle.y)));
        let mut pixels = Vec::new();
        for _ in 0..8 {
            draw(&mut frame, &ready);
            pixels.push(
                samples
                    .clone()
                    .map(|index| frame.pixels()[index])
                    .collect::<Vec<_>>(),
            );
        }
        assert!(pixels.iter().flatten().any(|&pixel| pixel == turret));
        assert!(pixels.iter().flatten().any(|&pixel| pixel == FLOOR));
        assert!(pixels.windows(2).all(|pair| pair[0] != pair[1]));

        battle.step(&[FIRE, IDLE]).unwrap();
        battle.step(&[IDLE, IDLE]).unwrap();
        let fired = battle.snapshot();
        assert_eq!(fired.lasers().len(), 1);
        draw(&mut frame, &fired);
        let x = muzzle.x + 23.0 * unit;
        assert_eq!(frame.pixels()[index(Point::new(x, muzzle.y))], turret);
        let shadow = frame.pixels()[index(Point::new(x, muzzle.y + 1.25 * unit))];
        assert!(shadow < FLOOR && shadow != turret);
    }

    #[test]
    fn aimer_samples_one_hundred_segments_across_a_reflection() {
        struct AllLit(usize);
        impl GameRng for AllLit {
            fn rand_01(&mut self) -> f64 {
                self.0 += 1;
                0.8
            }

            fn rand_int(&mut self, _: u32) -> u32 {
                unreachable!()
            }
        }
        let points = [
            Point::new(10.0, 10.0),
            Point::new(85.0, 10.0),
            Point::new(85.0, 210.0),
        ];
        let mut rng = AllLit(0);
        let path = aimer_path(&points, Point::new(0.0, 0.0), 1.0, &mut rng).unwrap();
        assert_eq!(rng.0, 100);
        let mut scene = Pixmap::new(100, 220).unwrap();
        let mut canvas = Canvas {
            scene: &mut scene,
            transform: Transform::identity(),
        };
        canvas.laser_stroke(&path, 1.0, 0xE61919);
        for (x, y) in [(12, 10), (84, 10), (85, 50), (85, 130)] {
            assert_eq!(scene.pixel(x, y).unwrap().red(), 0xE6);
        }
        assert_eq!(scene.pixel(85, 140).unwrap().alpha(), 0);
    }

    #[test]
    fn destruction_draws_smoke_and_debris_and_shakes_the_arena_until_round_reset() {
        let mut battle = corridor(&[3, 4]);
        let mut frame = headless();
        draw(&mut frame, &battle.snapshot());
        battle.step(&[FIRE, IDLE]).unwrap();
        let destroyed = (0..20)
            .find_map(|_| {
                let snapshot = battle.snapshot();
                if !snapshot.tanks()[1].alive {
                    Some(snapshot)
                } else {
                    draw(&mut frame, &snapshot);
                    battle.step(&[IDLE, IDLE]).unwrap();
                    None
                }
            })
            .expect("the tank in the next cell is hit");
        draw(&mut frame, &destroyed);
        assert_eq!(frame.vfx.debris.len(), TANK_FRAGMENTS);
        assert_eq!(
            frame
                .vfx
                .clouds
                .iter()
                .filter(|c| c.style.diameter == EXPLOSION.diameter)
                .count(),
            TANK_SMOKE_CLOUDS
        );
        assert_eq!(frame.vfx.shake, 7.0);
        let offset = frame.vfx.screen_offset(2.0);
        assert_ne!(offset, (0, 0));
        let both = frame.pixels().to_vec();
        draw(&mut frame, &destroyed);
        assert_eq!(frame.pixels(), both);

        let origin = arena_origin(&destroyed);
        let wall = Point::new(origin.x + destroyed.scale() * 2.0, origin.y);
        assert_eq!(
            both[index(translated(
                wall,
                Point::new(offset.0 as f64 / 2.0, offset.1 as f64 / 2.0)
            ))],
            super::super::WALL
        );
        let debris = std::mem::take(&mut frame.vfx.debris);
        draw(&mut frame, &destroyed);
        let smoke_only = frame.pixels().to_vec();
        assert!(both
            .iter()
            .zip(&smoke_only)
            .any(|(&with_debris, &without)| with_debris != without));
        let clouds = std::mem::take(&mut frame.vfx.clouds);
        draw(&mut frame, &destroyed);
        assert!(smoke_only
            .iter()
            .zip(frame.pixels())
            .any(|(&with_smoke, &without)| {
                without == FLOOR
                    && with_smoke < 0xAAAAAA
                    && (with_smoke >> 16) == (with_smoke & 0xFF)
            }));
        frame.vfx.debris = debris;
        frame.vfx.clouds = clouds;

        // Restoring the same entities on a new round clears the remembered destruction.
        battle.restart_round().unwrap();
        let next = battle.snapshot();
        draw(&mut frame, &next);
        let mut fresh = headless();
        draw(&mut fresh, &next);
        assert_eq!(frame.pixels(), fresh.pixels());
        assert!(
            frame.vfx.clouds.is_empty()
                && frame.vfx.debris.is_empty()
                && frame.vfx.flashes.is_empty()
        );
        assert_eq!(frame.vfx.screen_offset(2.0), (0, 0));
    }

    #[test]
    fn debris_corner_stops_at_the_wall_and_starts_fading() {
        let battle = corridor(&[3, 4]);
        let snapshot = battle.snapshot();
        let unit = snapshot.scale() / 50.0;
        let half_wall = snapshot.wall_thickness() / 2.0;
        let start = Point::new(half_wall + 2.0 * unit, snapshot.scale() / 2.0);
        let mut debris = Debris {
            owner: 0,
            track: false,
            corners: [
                Point::new(-1.0, -1.0),
                Point::new(1.0, -1.0),
                Point::new(1.0, 1.0),
                Point::new(-1.0, 1.0),
            ],
            position: start,
            velocity: Point::new(-1.5 * unit, 0.0),
            angle: 0.0,
            spin: 0.0,
            age: 0,
            alpha: 100.0,
            active: true,
        };
        let corner = local(start, 0.0, unit, -2.5, -1.0);
        assert!(battle.maze().hit_wall(corner.x, corner.y));
        debris.tick(&snapshot, unit);
        assert!(!debris.active);
        assert_eq!(debris.position, start);
        assert_eq!(debris.alpha, 95.0);
    }

    #[test]
    fn crate_spawn_and_landing_render_dust_and_freeze_holds_the_particles() {
        let mut battle = corridor(&[3]);
        let mut frame = headless();
        for _ in 0..AFTERMATH_TICKS - 21 {
            battle.step(&[IDLE]).unwrap();
        }
        draw(&mut frame, &battle.snapshot());
        assert!(battle.debug_spawn_crate());
        let spawned = battle.snapshot();
        let center = translated(spawned.crates()[0].position, arena_origin(&spawned));
        draw(&mut frame, &spawned);
        assert_eq!(frame.vfx.clouds.len(), CRATE_PUFF_CLOUDS);
        assert!(frame.pixels()[index(center)] < FLOOR);

        let landed = (0..25)
            .find_map(|_| {
                battle.step(&[IDLE]).unwrap();
                let snapshot = battle.snapshot();
                draw(&mut frame, &snapshot);
                snapshot.crates()[0].landed.then_some(snapshot)
            })
            .expect("crate lands before the freeze");
        assert_eq!(
            frame
                .vfx
                .clouds
                .iter()
                .filter(|c| c.style.diameter == LANDING.diameter)
                .count(),
            CRATE_DUST_CLOUDS,
        );
        let dusty = frame.pixels().to_vec();
        let clouds = std::mem::take(&mut frame.vfx.clouds);
        draw(&mut frame, &landed);
        assert!(dusty.iter().zip(frame.pixels()).any(|(&dust, &bare)| {
            bare == FLOOR && dust < bare && (dust >> 16) == (dust & 0xFF)
        }));
        frame.vfx.clouds = clouds;

        while !battle.snapshot().frozen() {
            battle.step(&[IDLE]).unwrap();
            draw(&mut frame, &battle.snapshot());
        }
        assert!(!frame.vfx.clouds.is_empty());
        let frozen = frame.pixels()[..SIZE.0 * 2 * super::super::ARENA as usize].to_vec();
        let age = (
            frame.vfx.clouds[0].radius,
            frame.vfx.clouds[0].alpha,
            frame.vfx.clouds[0].position,
        );
        battle.step(&[IDLE]).unwrap();
        draw(&mut frame, &battle.snapshot());
        let cloud = &frame.vfx.clouds[0];
        assert_eq!(age, (cloud.radius, cloud.alpha, cloud.position));
        assert_eq!(frozen, frame.pixels()[..frozen.len()]);
    }

    #[test]
    fn frag_detonation_flashes_once_at_the_fragment_origin() {
        let mut battle = corridor(&[1, 10]);
        let mut frame = headless();
        assert!(battle.debug_set_weapon(0, WeaponKind::Frag));
        draw(&mut frame, &battle.snapshot());

        battle.step(&[FIRE, IDLE]).unwrap();
        draw(&mut frame, &battle.snapshot());
        assert!(frame
            .vfx
            .flashes
            .iter()
            .any(|flash| flash.muzzle_angle.is_some()));
        battle.step(&[IDLE, IDLE]).unwrap();
        draw(&mut frame, &battle.snapshot());
        battle.step(&[FIRE, IDLE]).unwrap();
        let burst = battle.snapshot();
        draw(&mut frame, &burst);
        let position = burst.projectiles()[0].position;
        assert_eq!(burst.projectiles().len(), FRAGFRAGMENTS);
        assert_eq!(frame.vfx.flashes.len(), 1);
        assert_eq!(frame.vfx.flashes[0].position, position);
        assert_eq!(
            frame
                .vfx
                .clouds
                .iter()
                .filter(|cloud| cloud.style.diameter == EXPLOSION.diameter)
                .count(),
            FRAG_SMOKE_CLOUDS
        );

        let (dx, dy) = frame.vfx.screen_offset(2.0);
        let world = translated(position, arena_origin(&burst));
        let sample = Point::new(
            world.x + f64::from(dx) / 2.0,
            world.y + f64::from(dy) / 2.0 - 3.0,
        );
        assert!(frame.pixels()[index(sample)] > FLOOR);
        draw(&mut frame, &burst);
        assert_eq!(frame.vfx.flashes.len(), 1);
    }

    #[test]
    fn shield_rasterizes_gradient_rim_and_impact_wave() {
        let mut battle = corridor(&[3, 4]);
        assert!(battle.set_equipment(1, Some(EquipmentKind::Shield)));
        for _ in 0..35 {
            battle.step(&[IDLE, IDLE]).unwrap();
        }
        let charged = battle.snapshot();
        battle.step(&[FIRE, IDLE]).unwrap();
        let impacted = (0..20)
            .find_map(|_| {
                let snapshot = battle.snapshot();
                if matches!(
                    snapshot.equipment()[0],
                    EquipmentSnapshot::Shield {
                        impacts_left: 1,
                        ..
                    }
                ) {
                    Some(snapshot)
                } else {
                    battle.step(&[IDLE, IDLE]).unwrap();
                    None
                }
            })
            .expect("the shield repels a bullet");
        assert!(impacted.tanks()[1].alive);
        let raster = |snapshot: &RenderSnapshot| {
            let mut scene = Pixmap::new(SIZE.0 as u32, SIZE.1 as u32).unwrap();
            let mut canvas = Canvas {
                scene: &mut scene,
                transform: Transform::from_scale(2.0, 2.0),
            };
            canvas.equipment(snapshot, arena_origin(snapshot), false);
            scene
        };
        let idle = raster(&charged);
        assert!(idle.pixels().iter().any(|pixel| pixel.green() > 115));
        assert!(idle
            .pixels()
            .iter()
            .any(|pixel| (25..65).contains(&pixel.alpha())));
        let impact = raster(&impacted);
        assert!(idle
            .pixels()
            .iter()
            .zip(impact.pixels())
            .any(|(old, new)| { new.red() > old.red() + 45 && new.blue() > old.blue() + 45 }));
    }
}
