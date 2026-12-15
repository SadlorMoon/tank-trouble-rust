//! Optional bullet trails: a short, thin dashed line behind every ordinary bullet
//! and gatling round, in the colour of the tank that fired it. See-through, no
//! outline; only the older half fades out (user 12-15: simple, and it must not
//! draw the eye away from the shots).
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
    /// Length of the path already dropped from the front of `points`, so the
    /// dashes stay where they are on the ground while the trail moves on.
    dropped_len: f64,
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
                    dropped_len: 0.0,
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
                trail.dropped_len += trail.points[..=keep_from]
                    .windows(2)
                    .map(|w| len(Point::new(w[1].1.x - w[0].1.x, w[1].1.y - w[0].1.y)))
                    .sum::<f64>();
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
            let (width, dash, gap) = match trail.kind {
                ShotKind::Bullet => BULLET_DASH,
                ShotKind::Gatling => GATLING_DASH,
            };
            let stroke = StrokeStyle::solid((width * unit).max(1.0) as f32);
            draw_dashes(painter, &line, trail.dropped_len, dash, dash + gap, now, rgb, stroke, translate);
        }
    }
}

/// Dashed trail sizes in arena units: (line width, dash, gap). Thin and see-through
/// so it never draws the eye away from the shot itself (bullet 5 units across,
/// gatling round 2.5).
const BULLET_DASH: (f64, f64, f64) = (1.2, 3.5, 3.0);
const GATLING_DASH: (f64, f64, f64) = (0.7, 2.5, 2.5);
/// Opacity of the newest dashes. They stay flat for the first half of the trail
/// and fade to nothing over the older half.
const TRAIL_ALPHA: f32 = 0.45;
const TRAIL_FLAT_TICKS: f64 = TRAIL_TICKS * 0.5;

fn trail_alpha(age: f64) -> f32 {
    let fade = ((TRAIL_TICKS - age) / (TRAIL_TICKS - TRAIL_FLAT_TICKS)).clamp(0.0, 1.0) as f32;
    TRAIL_ALPHA * fade
}

/// Cuts the flight path into dashes laid out by distance travelled (counted from
/// where the shot was fired, so they keep their place on the ground) and draws
/// each one flat, at the opacity of its age. Dashes run round bounce corners.
#[allow(clippy::too_many_arguments)]
fn draw_dashes(
    painter: &mut dyn Painter,
    line: &[(f64, Point)],
    start_len: f64,
    dash: f64,
    period: f64,
    now: f64,
    rgb: u32,
    stroke: StrokeStyle,
    translate: &dyn Fn(Point) -> (f32, f32),
) {
    let mut s0 = start_len;
    for pair in line.windows(2) {
        let (t0, p0) = pair[0];
        let (t1, p1) = pair[1];
        let seg = len(Point::new(p1.x - p0.x, p1.y - p0.y));
        if seg <= 1e-9 {
            continue;
        }
        let s1 = s0 + seg;
        let mut k = (s0 / period).floor();
        while k * period < s1 {
            let a = (k * period).max(s0);
            let b = (k * period + dash).min(s1);
            k += 1.0;
            if b <= a {
                continue;
            }
            let at = |s: f64| {
                let f = (s - s0) / seg;
                (t0 + (t1 - t0) * f, Point::new(p0.x + (p1.x - p0.x) * f, p0.y + (p1.y - p0.y) * f))
            };
            let ((ta, pa), (tb, pb)) = (at(a), at(b));
            let alpha = trail_alpha(now - 0.5 * (ta + tb));
            if alpha <= 0.0 {
                continue;
            }
            let (x0, y0) = translate(pa);
            let (x1, y1) = translate(pb);
            painter.stroke_line(x0, y0, x1, y1, Rgba::rgba(rgb, (alpha * 255.0).round() as u8), stroke);
        }
        s0 = s1;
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
