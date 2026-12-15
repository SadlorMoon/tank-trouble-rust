use crate::bullet::bounce_step;
use crate::math::{as1_weapon_direction, direction_from_angle_deg};
use crate::{Maze, Point, Tank, TankId};

pub const MINESPEED: f64 = 5.5;
pub const MINEHITCHECKINTERVALS: usize = 4;
pub const MINENUMBER: u32 = 3;
pub const MINEDEADLY: u32 = 20;
pub const MINEDETONATETIME: u32 = 6;
pub const MINEFRAGMENTS: usize = 40;
/// Radius of the ring of 13 probe points, in units of `scale / 50`.
pub const MINE_PROBE_RADIUS: f64 = 25.0 * 0.25;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MineSnapshot {
    pub owner: TankId,
    pub position: Point,
    pub angle_deg: f64,
    pub settled: bool,
    pub opacity: f64,
    pub deadly_delay: u32,
    pub armed: bool,
    pub detonation_left: Option<u32>,
    pub trigger_radius: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Mine {
    view: MineSnapshot,
    step: Point,
    alpha: u8,
    probe_offsets: [Point; 13],
}

impl Mine {
    pub(super) fn encode_state(&self, w: &mut crate::state_codec::BinWriter) {
        let Self {
            view,
            step,
            alpha,
            probe_offsets: _,
        } = self;
        w.write_u8(view.owner as u8);
        w.write_point(view.position);
        w.write_f64(view.angle_deg);
        w.write_bool(view.settled);
        w.write_f64(view.opacity);
        w.write_u32(view.deadly_delay);
        w.write_bool(view.armed);
        w.write_bool(view.detonation_left.is_some());
        if let Some(left) = view.detonation_left {
            w.write_u32(left);
        }
        w.write_f64(view.trigger_radius);
        w.write_point(*step);
        w.write_u8(*alpha);
    }

    pub(super) fn decode_state(r: &mut crate::state_codec::BinReader<'_>) -> Result<Self, String> {
        let owner = usize::from(r.read_u8()?);
        let position = r.read_point()?;
        let angle_deg = r.read_f64()?;
        let settled = r.read_bool()?;
        let opacity = r.read_f64()?;
        let deadly_delay = r.read_u32()?;
        let armed = r.read_bool()?;
        let detonation_left = if r.read_bool()? {
            Some(r.read_positive_ticks()?)
        } else {
            None
        };
        let trigger_radius = r.read_f64()?;
        let step = r.read_point()?;
        let alpha = r.read_u8()?;
        let probe_offsets = std::array::from_fn(|probe| {
            let direction =
                direction_from_angle_deg(angle_deg + 90.0 + (0.5 * (probe as f64)).to_degrees());
            Point::new(direction.x * trigger_radius, direction.y * trigger_radius)
        });
        Ok(Self {
            view: MineSnapshot {
                owner,
                position,
                angle_deg,
                settled,
                opacity,
                deadly_delay,
                armed,
                detonation_left,
                trigger_radius,
            },
            step,
            alpha,
            probe_offsets,
        })
    }

    pub(super) fn new(tank: &Tank, maze: &Maze) -> Self {
        let unit = maze.scale() / 50.0;
        let speed = -MINESPEED * unit / MINEHITCHECKINTERVALS as f64;
        let angle_deg = (tank.pose().angle_deg + 180.0).rem_euclid(360.0);
        let trigger_radius = MINE_PROBE_RADIUS * unit;
        let probe_offsets = std::array::from_fn(|probe| {
            let direction =
                direction_from_angle_deg(angle_deg + 90.0 + (0.5 * (probe as f64)).to_degrees());
            Point::new(direction.x * trigger_radius, direction.y * trigger_radius)
        });
        Self {
            view: MineSnapshot {
                owner: tank.id(),
                position: tank.pose().position,
                angle_deg,
                settled: false,
                opacity: 1.0,
                deadly_delay: MINEDEADLY,
                armed: false,
                detonation_left: None,
                trigger_radius,
            },
            step: Point::new(0.0, 0.0).offset(as1_weapon_direction(tank.weapon_rotation()), speed),
            alpha: 100,
            probe_offsets,
        }
    }

    pub(super) fn view(self) -> MineSnapshot {
        self.view
    }

    /// Reconstructs a visible mine for `SimWorld`. Strictly rejects cloaked mines (`opacity <= 0.0`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn from_sim(
        owner: TankId,
        position: Point,
        angle_deg: f64,
        settled: bool,
        opacity: f64,
        deadly_delay: u32,
        armed: bool,
        detonation_left: Option<u32>,
        trigger_radius: f64,
        maze: &Maze,
    ) -> Option<Self> {
        if !opacity.is_finite() || opacity <= 0.0 {
            return None;
        }
        let unit = maze.scale() / 50.0;
        let radius = if trigger_radius.is_finite() && trigger_radius > 0.0 {
            trigger_radius
        } else {
            MINE_PROBE_RADIUS * unit
        };
        let norm_angle = if angle_deg.is_finite() {
            angle_deg.rem_euclid(360.0)
        } else {
            0.0
        };
        let probe_offsets = std::array::from_fn(|probe| {
            let direction =
                direction_from_angle_deg(norm_angle + 90.0 + (0.5 * (probe as f64)).to_degrees());
            Point::new(direction.x * radius, direction.y * radius)
        });
        let alpha = (opacity.clamp(0.0, 1.0) * 100.0).round().clamp(1.0, 100.0) as u8;
        let resolved_delay = if armed || detonation_left.is_some() {
            0
        } else {
            deadly_delay
        };
        Some(Self {
            view: MineSnapshot {
                owner,
                position,
                angle_deg: norm_angle,
                settled,
                opacity: f64::from(alpha) / 100.0,
                deadly_delay: resolved_delay,
                armed: armed || detonation_left.is_some(),
                detonation_left,
                trigger_radius: radius,
            },
            step: Point::new(0.0, 0.0),
            alpha,
            probe_offsets,
        })
    }

    /// Returns false when the mine must be replaced with fragments.
    pub(super) fn advance(&mut self, maze: &Maze, tanks: &[Tank]) -> bool {
        let mine = &mut self.view;
        if !mine.settled {
            for _ in 0..MINEHITCHECKINTERVALS {
                bounce_step(maze, &mut mine.position, &mut self.step);
            }
            self.step = Point::new(0.0, 0.0).offset(self.step, 0.75);
            if self.step.x.abs() < 0.15 && self.step.y.abs() < 0.15 {
                mine.settled = true;
                self.step = Point::new(0.0, 0.0);
            }
        }

        if mine.deadly_delay == 0 && mine.detonation_left.is_none() {
            let mut occupied = false;
            for tank in tanks.iter().filter(|tank| tank.is_alive()) {
                let bound = mine.trigger_radius + tank.hull_bound_radius();
                let dx = tank.pose().position.x - mine.position.x;
                let dy = tank.pose().position.y - mine.position.y;
                if dx * dx + dy * dy > bound * bound {
                    continue;
                }
                if self.probe_offsets.iter().any(|&delta| {
                    let position = Point::new(mine.position.x + delta.x, mine.position.y + delta.y);
                    tank.hull_contains(position)
                }) {
                    occupied = true;
                    break;
                }
            }
            if occupied {
                mine.armed = true;
            } else if mine.armed {
                mine.detonation_left = Some(MINEDETONATETIME);
            }
        }
        if let Some(left) = &mut mine.detonation_left {
            *left = left.saturating_sub(1);
            if *left == 0 {
                return false;
            }
        }
        mine.deadly_delay = mine.deadly_delay.saturating_sub(1);
        if mine.armed {
            self.alpha = self.alpha.saturating_add(10).min(100);
        } else if mine.deadly_delay == 0 {
            self.alpha = self.alpha.saturating_sub(10);
        }
        mine.opacity = f64::from(self.alpha) / 100.0;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TankPose;

    #[test]
    fn mine_uses_four_wall_probes_damps_each_axis_and_cannot_arm_during_delay() {
        assert_eq!(
            (
                MINEHITCHECKINTERVALS,
                MINEDEADLY,
                MINEDETONATETIME,
                MINEFRAGMENTS
            ),
            (4, 20, 6, 40)
        );
        let maze = Maze::from_passages(8, 8, &[]).unwrap();
        let scale = maze.scale();
        let edge = maze.wall_thickness() / 2.0;
        let start = Point::new(edge + 1.5, scale / 2.0);
        let tank = Tank::new(0, TankPose::new(start, 90.0), scale);
        let mut mine = Mine::new(&tank, &maze);
        let velocity = mine.step.x;
        assert!(velocity < 0.0);
        assert!(mine.advance(&maze, &[]));
        assert!((mine.step.x + velocity * 0.75).abs() < 1e-9);
        assert!(mine.view().position.x > start.x);
        for tick in 2..=MINEDEADLY {
            let other = Tank::new(0, TankPose::new(mine.view().position, 90.0), scale);
            assert!(mine.advance(&maze, &[other]));
            assert_eq!(mine.view().deadly_delay, MINEDEADLY - tick);
            assert!(!mine.view().armed);
        }
        let tank = Tank::new(0, TankPose::new(mine.view().position, 90.0), scale);
        assert!(mine.advance(&maze, &[tank]));
        assert!(mine.view().armed);
    }

    #[test]
    fn mine_reveals_for_either_tank_and_a_committed_countdown_ignores_reentry() {
        let maze = Maze::from_passages(8, 8, &[]).unwrap();
        let scale = maze.scale();
        let center = maze.cell_center(crate::Cell::new(3, 3)).unwrap();
        let tanks = [0, 1].map(|id| Tank::new(id, TankPose::new(center, 90.0), scale));
        for tank in &tanks {
            let mut mine = Mine::new(&tanks[0], &maze);
            mine.view.settled = true;
            for tick in 1..=MINEDEADLY + 9 {
                assert!(mine.advance(&maze, &[]));
                let expected = 1.0 - f64::from(tick.saturating_sub(MINEDEADLY - 1)) / 10.0;
                assert!((mine.view().opacity - expected).abs() < 1e-9);
                assert!(!mine.view().armed);
            }
            assert!(mine.advance(&maze, std::slice::from_ref(tank)));
            assert!(mine.view().armed);
            assert_eq!(mine.view().opacity, 0.1);
            assert!(mine.advance(&maze, &[]));
            assert_eq!(mine.view().detonation_left, Some(5));
            for remaining in (1..5).rev() {
                assert!(mine.advance(&maze, &tanks));
                assert_eq!(mine.view().detonation_left, Some(remaining));
            }
            assert!(!mine.advance(&maze, &tanks));
        }
    }
}
