//! Optional bullet trails: a short fading line behind every ordinary bullet and
//! gatling round, in the colour of the tank that fired it.
//!
//! Display only. The trail is rebuilt from the snapshots the screen already shows,
//! so it never touches physics, replay files or what bots are told. It is off by
//! default (settings → 画面 → 子弹轨迹) to keep the original look.
//!
//! Snapshots carry no bullet ids, so shots are paired tick to tick by owner and by
//! where they could have flown. At a bounce the corner is put back where the old and
//! the new flight lines meet, so the line turns at the wall instead of cutting across.

use tank_core::{Point, ProjectileKind, RenderSnapshot, TankId};

use crate::interpolate::RenderFrame;
use crate::painter::{Painter, Rgba, StrokeStyle};

/// How long a trail lasts, in 25 Hz ticks (0.4 s).
pub const TRAIL_TICKS: f64 = 10.0;
/// A jump of more ticks than this (seek, fast catch-up) starts every trail afresh.
const MAX_CONTINUOUS_GAP: u64 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShotKind {
    Bullet,
    Gatling,
}

#[derive(Clone, Copy, Debug)]
struct Shot {
    kind: ShotKind,
    owner: TankId,
    position: Point,
    velocity: Point,
    /// Index in `snapshot.bullets()` or `snapshot.projectiles()`.
    index: usize,
}

#[derive(Clone, Debug)]
struct Trail {
    kind: ShotKind,
    owner: TankId,
    /// (tick, position), oldest first. Bounce corners get a fractional tick.
    points: Vec<(f64, Point)>,
    velocity: Point,
    /// Index of the shot in the latest snapshot, `None` once it is gone.
    live_index: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct BulletTrails {
    last: Option<(u64, u64)>,
    trails: Vec<Trail>,
    scratch: Vec<Shot>,
    pairs: Vec<(f64, usize, usize)>,
}

fn shots_of(snapshot: &RenderSnapshot, out: &mut Vec<Shot>) {
    out.clear();
    for (index, b) in snapshot.bullets().iter().enumerate() {
        out.push(Shot {
            kind: ShotKind::Bullet,
            owner: b.owner,
            position: b.position,
            velocity: b.velocity,
            index,
        });
    }
    for (index, p) in snapshot.projectiles().iter().enumerate() {
        if p.kind == ProjectileKind::Gatling {
            out.push(Shot {
                kind: ShotKind::Gatling,
                owner: p.owner,
                position: p.position,
                velocity: p.velocity,
                index,
            });
        }
    }
}

fn len(p: Point) -> f64 {
    p.x.hypot(p.y)
}

/// Where the line through `a` along `va` meets the line through `b` along `vb`,
/// if that lies between the two positions.
fn corner(a: Point, va: Point, b: Point, vb: Point) -> Option<Point> {
    let cross = va.x * vb.y - va.y * vb.x;
    if cross.abs() < 1e-9 {
        return None;
    }
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let t = (dx * vb.y - dy * vb.x) / cross;
    let s = (dx * va.y - dy * va.x) / cross;
    // a + t·va == b + s·vb; the corner sits ahead of `a` and behind `b`.
    let step = len(va).max(len(vb)).max(1e-6);
    let reach = 1.6 * step;
    (t > 0.0 && s < 0.0 && t * len(va) <= reach && -s * len(vb) <= reach)
        .then(|| Point::new(a.x + t * va.x, a.y + t * va.y))
}

impl BulletTrails {
    pub fn clear(&mut self) {
        self.trails.clear();
        self.last = None;
    }

    pub fn is_empty(&self) -> bool {
        self.trails.is_empty()
    }

    /// Follows one logical snapshot. Calling it again with the same tick is a no-op.
    pub fn update(&mut self, snapshot: &RenderSnapshot) {
        let now = (snapshot.round_number(), snapshot.tick());
        match self.last {
            Some(last) if last == now => return,
            Some((round, tick))
                if round == now.0 && tick < now.1 && now.1 - tick <= MAX_CONTINUOUS_GAP => {}
            _ => self.trails.clear(),
        }
        self.last = Some(now);
        let tick = now.1 as f64;

        let mut shots = std::mem::take(&mut self.scratch);
        shots_of(snapshot, &mut shots);

        // Pair live trails with the shots that could be them, nearest first.
        self.pairs.clear();
        for (ti, trail) in self.trails.iter().enumerate() {
            if trail.live_index.is_none() {
                continue;
            }
            let Some(&(_, from)) = trail.points.last() else { continue };
            for (si, shot) in shots.iter().enumerate() {
                if shot.kind != trail.kind || shot.owner != trail.owner {
                    continue;
                }
                let d = len(Point::new(shot.position.x - from.x, shot.position.y - from.y));
                let step = len(trail.velocity).max(len(shot.velocity));
                if d <= 1.6 * step * MAX_CONTINUOUS_GAP as f64 + 1.0 {
                    self.pairs.push((d, ti, si));
                }
            }
        }
        self.pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut trail_taken = vec![false; self.trails.len()];
        let mut shot_taken = vec![false; shots.len()];
        for &(_, ti, si) in &self.pairs {
            if trail_taken[ti] || shot_taken[si] {
                continue;
            }
            trail_taken[ti] = true;
            shot_taken[si] = true;
            let shot = shots[si];
            let trail = &mut self.trails[ti];
            if let Some(&(last_tick, from)) = trail.points.last() {
                let turned = (trail.velocity.x * shot.velocity.y - trail.velocity.y * shot.velocity.x)
                    .abs()
                    > 1e-6
                    || trail.velocity.x * shot.velocity.x + trail.velocity.y * shot.velocity.y < 0.0;
                if turned {
                    if let Some(c) = corner(from, trail.velocity, shot.position, shot.velocity) {
                        trail.points.push((0.5 * (last_tick + tick), c));
                    }
                }
            }
            trail.points.push((tick, shot.position));
            trail.velocity = shot.velocity;
            trail.live_index = Some(shot.index);
        }
        for (ti, trail) in self.trails.iter_mut().enumerate() {
            if !trail_taken[ti] {
                trail.live_index = None;
            }
        }
        for (si, shot) in shots.iter().enumerate() {
            if !shot_taken[si] {
                self.trails.push(Trail {
                    kind: shot.kind,
                    owner: shot.owner,
                    points: vec![(tick, shot.position)],
                    velocity: shot.velocity,
                    live_index: Some(shot.index),
                });
            }
        }
        // Forget what has faded out. Keep one older point so the tail end stays put.
        for trail in &mut self.trails {
            let cutoff = tick - TRAIL_TICKS - 1.0;
            let keep_from = trail
                .points
                .iter()
                .rposition(|&(t, _)| t < cutoff)
                .unwrap_or(0);
            if keep_from > 0 {
                trail.points.drain(..keep_from);
            }
        }
        self.trails.retain(|t| {
            t.live_index.is_some() || t.points.last().is_some_and(|&(pt, _)| pt > tick - TRAIL_TICKS)
        });
        self.scratch = shots;
    }

    /// Draws the trails under the bullets. `colour` gives each tank's colour,
    /// `translate` turns a world point into arena-local drawing coordinates.
    pub fn draw(
        &self,
        painter: &mut dyn Painter,
        frame: RenderFrame<'_>,
        unit: f64,
        colour: &dyn Fn(TankId) -> u32,
        translate: &dyn Fn(Point) -> (f32, f32),
    ) {
        let snapshot = frame.snapshot;
        let Some((round, tick)) = self.last else { return };
        if round != snapshot.round_number() || tick != snapshot.tick() {
            return;
        }
        let now = tick as f64 - 1.0 + frame.alpha().clamp(0.0, 1.0);
        let max_width = (2.2 * unit) as f32;
        let mut line: Vec<(f64, Point)> = Vec::with_capacity(24);
        for trail in &self.trails {
            line.clear();
            line.extend(trail.points.iter().copied().filter(|&(t, _)| t <= now));
            if let Some(index) = trail.live_index {
                let head = match trail.kind {
                    ShotKind::Bullet => snapshot
                        .bullets()
                        .get(index)
                        .map(|b| frame.bullet_position(index, b.position)),
                    ShotKind::Gatling => snapshot
                        .projectiles()
                        .get(index)
                        .map(|&p| frame.projectile(index, p).position),
                };
                if let Some(head) = head {
                    line.push((now, head));
                }
            }
            if line.len() < 2 {
                continue;
            }
            let rgb = colour(trail.owner);
            let width_scale = if trail.kind == ShotKind::Gatling { 0.55 } else { 1.0 };
            for pair in line.windows(2) {
                let (t0, p0) = pair[0];
                let (t1, p1) = pair[1];
                let age = now - 0.5 * (t0 + t1);
                let fresh = (1.0 - age / TRAIL_TICKS).clamp(0.0, 1.0) as f32;
                if fresh <= 0.0 {
                    continue;
                }
                let alpha = (fresh * 0.62 * 255.0).round() as u8;
                let width = (max_width * width_scale * (0.35 + 0.65 * fresh)).max(0.6);
                let (x0, y0) = translate(p0);
                let (x1, y1) = translate(p1);
                painter.stroke_line(x0, y0, x1, y1, Rgba::rgba(rgb, alpha), StrokeStyle::round(width));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bounce_corner_is_where_both_flight_lines_meet() {
        // Flying right along y = 0, hits a wall at x = 10, comes back up-left.
        let c = corner(
            Point::new(8.0, 0.0),
            Point::new(4.0, 0.0),
            Point::new(8.0, 2.0),
            Point::new(-2.0, 2.0),
        )
        .expect("corner");
        assert!((c.x - 10.0).abs() < 1e-9 && c.y.abs() < 1e-9, "{c:?}");
        // Parallel lines have no corner.
        assert!(corner(Point::new(0.0, 0.0), Point::new(1.0, 0.0), Point::new(0.0, 1.0), Point::new(1.0, 0.0)).is_none());
    }
}
