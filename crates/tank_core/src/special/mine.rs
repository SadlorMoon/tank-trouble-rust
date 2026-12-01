use crate::bullet::bounce_step;
use crate::math::direction_from_angle_deg;
use crate::{Maze, Point, Tank, TankId};

pub const MINESPEED: f64 = 5.5;
pub const MINEHITCHECKINTERVALS: usize = 4;
pub const MINENUMBER: u32 = 3;
pub const MINEDEADLY: u32 = 20;
pub const MINEDETONATETIME: u32 = 6;
pub const MINEFRAGMENTS: usize = 40;
const MINE_PROBE_RADIUS: f64 = 25.0 * 0.25;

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
}

impl Mine {
    pub(super) fn new(tank: &Tank, maze: &Maze) -> Self {
        let unit = maze.scale() / 50.0;
        let speed = -MINESPEED * unit / MINEHITCHECKINTERVALS as f64;
        Self {
            view: MineSnapshot {
                owner: tank.id(),
                position: tank.pose().position,
                angle_deg: (tank.pose().angle_deg + 180.0).rem_euclid(360.0),
                settled: false,
                opacity: 1.0,
                deadly_delay: MINEDEADLY,
                armed: false,
                detonation_left: None,
                trigger_radius: MINE_PROBE_RADIUS * unit,
            },
            step: Point::new(0.0, 0.0).offset(tank.forward(), speed),
            alpha: 100,
        }
    }

    pub(super) fn view(self) -> MineSnapshot {
        self.view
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
            let occupied = (0..13).any(|probe| {
                let direction = direction_from_angle_deg(
                    mine.angle_deg + 90.0 + (0.5 * f64::from(probe)).to_degrees(),
                );
                let position = mine.position.offset(direction, mine.trigger_radius);
                tanks
                    .iter()
                    .any(|tank| tank.is_alive() && tank.hull_contains(position))
            });
            if occupied {
                mine.armed = true;
            } else if mine.armed {
                mine.detonation_left = Some(MINEDETONATETIME);
            }
        }
        if let Some(left) = &mut mine.detonation_left {
            *left -= 1;
            if *left == 0 {
                return false;
            }
        }
        mine.deadly_delay = mine.deadly_delay.saturating_sub(1);
        if mine.armed {
            self.alpha = (self.alpha + 10).min(100);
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
}
