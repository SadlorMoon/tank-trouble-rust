//! Authentic Pure 4399 human-only mouse controller (`GameTank.swf` / `mouseTank`)
//! and 60px-tethered scope reticle over [`Painter`].
//!
//! Two modes (user 12-15): fair `New` sends only the five keys, like the keyboard and bots;
//! flexible `Classic` aims instantly. Mouse coordinates are bound to local human slots only —
//! AI slots never receive them.

use tank_core::{Point, ProjectileKind, RenderSnapshot, TankInput};

use crate::assets::{Skin, PIXELS_PER_UNIT};
use crate::interpolate::RenderFrame;
use crate::painter::{Affine2d, Painter, PathCmd, Rgba, StrokeStyle};
use crate::render::{ArenaCamera, TankColors};

const DEADZONE_RADIUS: f64 = 60.0;
const TURN_SPEED_DEG: f64 = 10.0;
const TURN_DEADZONE_DEG: f64 = TURN_SPEED_DEG - 1.0; // 9.0 deg
const THROTTLE_CONE_DEG: f64 = 45.0;
/// Half of the engine's 15°/tick remote-missile turn, so fair steering settles instead of
/// flapping left/right around the cursor.
const REMOTE_TURN_DEADZONE_DEG: f64 = 7.5;
const MAX_PENDING_CLICKS: usize = 9;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MouseMode {
    #[default]
    Off,
    /// Flexible, not fair (menu "灵活"; original 4399 default `settingsUseNewMouseControl = false`):
    /// instant 360° tank rotation toward cursor + >60px forward drive + instant RC missile cursor tracking.
    Classic,
    /// Fair (menu "公平", user 12-15): plain 5-key input like the keyboard and bots. Turns at the
    /// keyboard rate toward the cursor (10° steps), drives forward inside a 45° cone beyond 60px,
    /// never reverses, and steers a flying RC missile with left/right at its own turn rate.
    New,
}

impl MouseMode {
    pub const fn cycle(self) -> Self {
        match self {
            Self::Off => Self::Classic,
            Self::Classic => Self::New,
            Self::New => Self::Off,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "关闭",
            Self::Classic => "灵活（瞬间转向）",
            Self::New => "公平（和键盘一样转）",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Off => "鼠标:关",
            Self::Classic => "鼠标:灵活",
            Self::New => "鼠标:公平",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MouseTickOutput {
    pub input: TankInput,
    pub engine_mouse_aim: Option<Point>,
    pub engine_remote_aim: Option<Point>,
}

#[derive(Clone, Debug, Default)]
pub struct MouseController {
    mode: MouseMode,
    pointer_inside: bool,
    css_x: f32,
    css_y: f32,
    mouse_down: bool,
    pending_clicks: usize,
    last_mouse_fire: bool,
}

impl MouseController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn mode(&self) -> MouseMode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: MouseMode) {
        self.mode = mode;
        if mode == MouseMode::Off {
            self.clear_trigger_state();
        }
    }

    pub fn cycle_mode(&mut self) -> MouseMode {
        let next = self.mode.cycle();
        self.set_mode(next);
        next
    }

    pub fn pointer_inside(&self) -> bool {
        self.pointer_inside
    }

    pub fn css_pos(&self) -> (f32, f32) {
        (self.css_x, self.css_y)
    }

    pub fn on_pointer_move(&mut self, css_x: f32, css_y: f32, inside: bool) {
        if css_x.is_finite() && css_y.is_finite() {
            self.css_x = css_x;
            self.css_y = css_y;
            self.pointer_inside = inside;
        } else {
            self.pointer_inside = false;
        }
    }

    pub fn on_mouse_down(&mut self, css_x: f32, css_y: f32) {
        if css_x.is_finite() && css_y.is_finite() {
            self.css_x = css_x;
            self.css_y = css_y;
            self.pointer_inside = true;
        }
        if !self.mouse_down && self.mode != MouseMode::Off {
            self.pending_clicks = (self.pending_clicks + 1).min(MAX_PENDING_CLICKS);
        }
        self.mouse_down = true;
    }

    /// DOM pointer events use the aggregate mask during button chords. Never create a
    /// press for a mouse that entered the canvas with its button already held.
    pub fn sync_primary_buttons(&mut self, buttons:u16) {
        if buttons & 1 == 0 {self.on_mouse_up();}
    }
    pub fn on_mouse_up(&mut self) {
        self.mouse_down = false;
    }

    pub fn on_leave(&mut self) {
        self.pointer_inside = false;
    }

    pub fn on_blur(&mut self) {
        self.pointer_inside = false;
        self.clear_trigger_state();
    }

    pub fn clear_trigger_state(&mut self) {
        self.mouse_down = false;
        self.pending_clicks = 0;
        self.last_mouse_fire = false;
    }

    pub fn should_hide_os_cursor(&self, menu_open: bool, has_human_slot: bool) -> bool {
        self.mode != MouseMode::Off && self.pointer_inside && !menu_open && has_human_slot
    }

    /// Flash `mazemc.globalToLocal`: invert the same complete transform used to draw.
    pub fn world_cursor(&self, camera: ArenaCamera) -> Option<Point> {
        if self.mode == MouseMode::Off || !self.pointer_inside { return None; }
        camera.css_to_world(self.css_x, self.css_y)
    }

    /// Computes the live display-rate (60/120/144 Hz) instant aim heading for human `slot`
    /// in [`MouseMode::Classic`], eliminating 40–80 ms interpolated angular drag behind the cursor.
    pub fn live_classic_aim_deg(
        &self,
        slot: usize,
        camera: ArenaCamera,
        frame: RenderFrame<'_>,
        menu_open: bool,
        use_smooth_collision: bool,
    ) -> Option<f64> {
        if menu_open
            || self.mode != MouseMode::Classic
            || !self.pointer_inside
            || frame.snapshot.frozen()
        {
            return None;
        }
        let tank = frame
            .snapshot
            .tanks()
            .iter()
            .find(|t| t.id == slot && t.alive && !t.control_locked)?;
        let world = self.world_cursor(camera)?;
        if !use_smooth_collision {
            return Some(tank.pose.angle_deg.rem_euclid(360.0));
        }
        let pos = frame.tank_pose(slot, tank.pose).position;
        let dx = world.x - pos.x;
        let dy = world.y - pos.y;
        let aim_deg = if dx == 0.0 && dy == 0.0 {
            180.0
        } else {
            dy.atan2(dx).to_degrees() + 90.0
        };
        Some(aim_deg.rem_euclid(360.0))
    }

    /// Consumes one 25 Hz logical tick of mouse steering and trigger state for human `slot`.
    /// Consume real mouse edges even while the joystick owns aim. In that case the
    /// click is still a fire button, not a stale movement/steering target for a later tick.
    pub fn sample_owned_tick(&mut self, owns_aim:bool, slot:usize, camera:ArenaCamera, snap:&RenderSnapshot) -> MouseTickOutput {
        let out = self.sample_human_tick(slot,camera,snap);
        if owns_aim { out } else { MouseTickOutput {
            input: TankInput {fire:out.input.fire,..Default::default()}, ..Default::default()
        }}
    }

    pub fn sample_human_tick(
        &mut self,
        slot: usize,
        camera: ArenaCamera,
        snapshot: &RenderSnapshot,
    ) -> MouseTickOutput {
        if snapshot.frozen() {
            self.pending_clicks = 0;
            self.last_mouse_fire = false;
            return MouseTickOutput::default();
        }
        let Some(tank) = snapshot.tanks().iter().find(|t| t.id == slot && t.alive) else {
            self.pending_clicks = 0;
            self.last_mouse_fire = false;
            return MouseTickOutput::default();
        };
        let Some(world) = self.world_cursor(camera) else {
            self.last_mouse_fire = false;
            return MouseTickOutput::default();
        };

        let fire = if self.pending_clicks == 0 {
            self.mouse_down
        } else if self.last_mouse_fire {
            // Insert one released tick between queued clicks so `tank_core`'s trigger latch unlocks.
            false
        } else {
            self.pending_clicks -= 1;
            true
        };
        self.last_mouse_fire = fire;

        match self.mode {
            MouseMode::Off => MouseTickOutput::default(),
            MouseMode::Classic => MouseTickOutput {
                input: TankInput {
                    fire,
                    ..TankInput::default()
                },
                engine_mouse_aim: Some(world),
                engine_remote_aim: Some(world),
            },
            MouseMode::New => {
                // A flying RC missile turns with left/right like the keyboard, toward the cursor.
                if let Some(rc) = snapshot
                    .projectiles()
                    .iter()
                    .find(|p| p.owner == slot && p.kind == ProjectileKind::RcMissile)
                {
                    let (dx, dy) = (world.x - rc.position.x, world.y - rc.position.y);
                    let delta = if dx == 0.0 && dy == 0.0 {
                        0.0
                    } else {
                        normalize_signed_180(dy.atan2(dx).to_degrees() + 90.0 - rc.angle_deg)
                    };
                    return MouseTickOutput {
                        input: TankInput {
                            left: delta < -REMOTE_TURN_DEADZONE_DEG,
                            right: delta > REMOTE_TURN_DEADZONE_DEG,
                            fire,
                            ..TankInput::default()
                        },
                        engine_mouse_aim: None,
                        engine_remote_aim: None,
                    };
                }

                let dx = world.x - tank.pose.position.x;
                let dy = world.y - tank.pose.position.y;
                let delta_length = dx.hypot(dy);
                let cur_rot = normalize_signed_180(tank.pose.angle_deg);

                let mut target_rot = if dx != 0.0 {
                    (if dx > 0.0 { 90.0 } else { -90.0 }) + (dy / dx).atan().to_degrees()
                } else if dy > 0.0 {
                    180.0
                } else if dy < 0.0 {
                    0.0
                } else {
                    cur_rot
                };
                // Quantize to 10-degree `turnSpeed` steps (`GameTank.swf` L2829-2840, JS `Math.round` tie behavior).
                target_rot = (target_rot / TURN_SPEED_DEG + 0.5).floor() * TURN_SPEED_DEG;

                // No smart reverse (user 12-15): a target behind the hull means turning around.

                // +/-180 seam normalization (`GameTank.swf` L2883-2907).
                if ((target_rot - 180.0).abs() < 1e-9 && cur_rot < 0.0)
                    || ((target_rot + 180.0).abs() < 1e-9 && cur_rot > 0.0)
                {
                    target_rot = -target_rot;
                }

                let mut left = false;
                let mut right = false;
                if target_rot > cur_rot + TURN_DEADZONE_DEG {
                    if (target_rot - cur_rot).abs() > 180.0 {
                        left = true;
                    } else {
                        right = true;
                    }
                } else if target_rot < cur_rot - TURN_DEADZONE_DEG {
                    if (target_rot - cur_rot).abs() > 180.0 {
                        right = true;
                    } else {
                        left = true;
                    }
                }

                let angle_diff_abs = (target_rot - cur_rot).abs();
                let in_throttle_cone =
                    !(THROTTLE_CONE_DEG..=360.0 - THROTTLE_CONE_DEG).contains(&angle_diff_abs);
                let forward = delta_length > DEADZONE_RADIUS && in_throttle_cone;

                MouseTickOutput {
                    input: TankInput {
                        forward,
                        backward: false,
                        left,
                        right,
                        fire,
                    },
                    engine_mouse_aim: None,
                    engine_remote_aim: None,
                }
            }
        }
    }

    /// Draws the authentic 4399 `scopeCross` (cursor crosshair) and 60px-tethered `scopeCircle`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_reticle(
        &self,
        painter: &mut dyn Painter,
        camera: ArenaCamera,
        frame: RenderFrame<'_>,
        controlled_slot: usize,
        laika: bool,
        skin: Option<&Skin>,
    ) {
        if self.mode == MouseMode::Off || !self.pointer_inside {
            return;
        }
        let snapshot = frame.snapshot;
        let Some(world) = self.world_cursor(camera) else {
            return;
        };

        let tank = snapshot.tanks().iter().find(|t| t.id == controlled_slot);
        let alive = tank.is_some_and(|t| t.alive);
        let (tx, ty) = tank.map_or((world.x, world.y), |t| {
            let p = frame.tank_pose(t.id, t.pose).position;
            (p.x, p.y)
        });

        let dx = world.x - tx;
        let dy = world.y - ty;
        let delta_len = dx.hypot(dy);
        let (circle_wx, circle_wy) = if alive && delta_len > DEADZONE_RADIUS {
            (
                tx + (dx / delta_len) * DEADZONE_RADIUS,
                ty + (dy / delta_len) * DEADZONE_RADIUS,
            )
        } else {
            (world.x, world.y)
        };
        let is_outer_forward =
            self.mode == MouseMode::New && alive && delta_len > DEADZONE_RADIUS;

        let origin = camera.origin;
        let shaken_xf = camera.local_to_backing();
        let team_rgb = TankColors::player_for_snapshot(controlled_slot, snapshot, laika).turret;

        let circ_ax = (circle_wx + origin.x) as f32;
        let circ_ay = (circle_wy + origin.y) as f32;
        let cross_ax = (world.x + origin.x) as f32;
        let cross_ay = (world.y + origin.y) as f32;

        // 1. Tethered 60px scopeCircle (shakes with tank so the tether ring stays locked on hull).
        painter.set_transform(shaken_xf);
        let circle_key = if is_outer_forward {
            "effects/scope_circle_active.png"
        } else {
            "effects/scope_circle.png"
        };
        if let Some(sp) = skin.and_then(|s| s.sprite_named(circle_key)) {
            sp.ensure_registered(painter);
            painter.draw_sprite(
                sp.id,
                circ_ax + sp.offset.0,
                circ_ay + sp.offset.1,
                sp.image.width as f32 / PIXELS_PER_UNIT,
                sp.image.height as f32 / PIXELS_PER_UNIT,
                1.0,
            );
        } else {
            let circ_r = 6.8_f32;
            if is_outer_forward {
                painter.fill_circle(circ_ax, circ_ay, circ_r, Rgba::rgba(team_rgb, 46));
                painter.stroke_circle(
                    circ_ax,
                    circ_ay,
                    circ_r,
                    Rgba::rgb(team_rgb),
                    StrokeStyle::solid(2.0),
                );
            } else {
                painter.stroke_circle(
                    circ_ax,
                    circ_ay,
                    circ_r,
                    Rgba::rgba(0x181C24, 217),
                    StrokeStyle::solid(1.5),
                );
            }
        }

        // 2. Cursor scopeCross (pinned to unshaken cursor so pointer never jitters under explosion shake).
        // world was obtained from this exact inverse: forward(world) is the CSS pointer.
        painter.set_transform(shaken_xf);
        if let Some(sp) = skin.and_then(|s| s.sprite_named("effects/scope_cross.png")) {
            sp.ensure_registered(painter);
            painter.draw_sprite(
                sp.id,
                cross_ax + sp.offset.0,
                cross_ay + sp.offset.1,
                sp.image.width as f32 / PIXELS_PER_UNIT,
                sp.image.height as f32 / PIXELS_PER_UNIT,
                1.0,
            );
        } else {
            let arm = 7.5_f32;
            let gap = 2.8_f32;
            let cmds = [
                PathCmd::MoveTo(cross_ax - arm, cross_ay),
                PathCmd::LineTo(cross_ax - gap, cross_ay),
                PathCmd::MoveTo(cross_ax + gap, cross_ay),
                PathCmd::LineTo(cross_ax + arm, cross_ay),
                PathCmd::MoveTo(cross_ax, cross_ay - arm),
                PathCmd::LineTo(cross_ax, cross_ay - gap),
                PathCmd::MoveTo(cross_ax, cross_ay + gap),
                PathCmd::LineTo(cross_ax, cross_ay + arm),
            ];
            painter.stroke_path(&cmds, Rgba::rgba(0xFFFFFF, 225), StrokeStyle::round(3.2));
            painter.stroke_path(&cmds, Rgba::rgb(0x14171F), StrokeStyle::round(1.5));
            painter.fill_circle(cross_ax, cross_ay, 1.5, Rgba::rgb(team_rgb));
        }

        painter.set_transform(Affine2d::IDENTITY);
    }
}

fn normalize_signed_180(deg: f64) -> f64 {
    if !deg.is_finite() {
        return 0.0;
    }
    let mut a = (deg % 360.0 + 540.0) % 360.0 - 180.0;
    if a <= -180.0 {
        a += 360.0;
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{arena_origin, arena_stage_view};
    use crate::painter::Viewport;
    use tank_core::{Battle, BattleSettings, Cell, Maze, TankPose, WeaponKind};

    fn world_to_css(
        world: Point,
        viewport: Viewport,
        snapshot: &RenderSnapshot,
        origin: Point,
    ) -> (f32, f32) {
        let arena_xf = arena_stage_view(snapshot, origin, viewport);
        let (sx, sy) = arena_xf.apply((world.x + origin.x) as f32, (world.y + origin.y) as f32);
        let (bx, by) = viewport.stage_to_backing().apply(sx, sy);
        (bx / viewport.dpr, by / viewport.dpr)
    }

    #[test]
    fn classic_and_new_mouse_modes_invert_world_coords_and_preserve_rapid_clicks() {
        let passages = [
            (Cell::new(0, 0), Cell::new(1, 0)),
            (Cell::new(1, 0), Cell::new(2, 0)),
            (Cell::new(2, 0), Cell::new(3, 0)),
        ];
        let maze = Maze::from_passages(4, 1, &passages).unwrap();
        let p0 = maze.cell_center(Cell::new(1, 0)).unwrap();
        let p1 = maze.cell_center(Cell::new(3, 0)).unwrap();
        // Tank 0 faces East (90 deg).
        let spawns = [TankPose::new(p0, 90.0), TankPose::new(p1, 270.0)];
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        let snap = battle.snapshot();
        let origin = arena_origin(&snap);
        let vp = Viewport::compute(1384.0, 960.0, 2.0, 2.0);

        let mut mouse = MouseController::new();
        assert_eq!(mouse.mode(), MouseMode::Off);
        assert_eq!(mouse.cycle_mode(), MouseMode::Classic);
        assert!(!mouse.should_hide_os_cursor(false, false));

        // Place cursor 150 world units East of Tank 0 (beyond the 60px deadzone).
        let target_east = Point::new(p0.x + 150.0, p0.y);
        let (css_x, css_y) = world_to_css(target_east, vp, &snap, origin);
        mouse.on_pointer_move(css_x, css_y, true);
        assert!(mouse.should_hide_os_cursor(false, true));
        assert!(!mouse.should_hide_os_cursor(true, true));

        let mapped = mouse.world_cursor(ArenaCamera::at_rest(vp, &snap)).unwrap();
        assert!((mapped.x - target_east.x).abs() < 1e-2);
        assert!((mapped.y - target_east.y).abs() < 1e-2);

        // Queue 3 rapid clicks in one sampling interval -> must emit [true, false, true, false, true, false].
        for _ in 0..3 {
            mouse.on_mouse_down(css_x, css_y);
            mouse.on_mouse_up();
        }
        let fires: [bool; 6] =
            std::array::from_fn(|_| mouse.sample_human_tick(0, ArenaCamera::at_rest(vp, &snap), &snap).input.fire);
        assert_eq!(fires, [true, false, true, false, true, false]);

        // Classic mode populates both `engine_mouse_aim` and `engine_remote_aim`.
        let classic_out = mouse.sample_human_tick(0, ArenaCamera::at_rest(vp, &snap), &snap);
        assert!(classic_out.engine_mouse_aim.is_some());
        assert!(classic_out.engine_remote_aim.is_some());

        // Switch to New mode: cursor straight ahead at +150px East -> forward=true, no turn.
        assert_eq!(mouse.cycle_mode(), MouseMode::New);
        let new_fwd = mouse.sample_human_tick(0, ArenaCamera::at_rest(vp, &snap), &snap);
        assert!(new_fwd.engine_mouse_aim.is_none());
        assert!(new_fwd.engine_remote_aim.is_none(), "fair mode sends only keys");
        assert!(new_fwd.input.forward && !new_fwd.input.backward);
        assert!(!new_fwd.input.left && !new_fwd.input.right);

        // Cursor 85px behind Tank 0: no reverse, the tank turns around in place.
        let target_behind_near = Point::new(p0.x - 85.0, p0.y);
        let (bx_css, by_css) = world_to_css(target_behind_near, vp, &snap, origin);
        mouse.on_pointer_move(bx_css, by_css, true);
        let new_turn = mouse.sample_human_tick(0, ArenaCamera::at_rest(vp, &snap), &snap);
        assert!(!new_turn.input.backward && !new_turn.input.forward);
        assert!(new_turn.input.left || new_turn.input.right);

        // A flying RcMissile is steered with left/right keys toward the cursor, no instant aim.
        battle.debug_set_weapon(0, WeaponKind::RcMissile);
        battle
            .step(&[
                TankInput {
                    fire: true,
                    ..TankInput::default()
                },
                TankInput::default(),
            ])
            .unwrap();
        let rc_snap = battle.snapshot();
        let rc_out = mouse.sample_human_tick(0, ArenaCamera::at_rest(vp, &rc_snap), &rc_snap);
        assert!(rc_out.input.left != rc_out.input.right, "turns one way toward the cursor");
        assert!(!rc_out.input.forward && !rc_out.input.backward);
        assert!(rc_out.engine_mouse_aim.is_none());
        assert!(rc_out.engine_remote_aim.is_none());
    }
}

#[cfg(test)]
mod t8_chord {
    use super::*;
    #[test] fn primary_release_inside_right_chord_never_sticks_or_invents_a_press() {
        let mut m=MouseController::default();
        m.sync_primary_buttons(1);assert!(!m.mouse_down);
        m.on_mouse_down(144.,130.);m.sync_primary_buttons(3);assert!(m.mouse_down);
        m.sync_primary_buttons(2);assert!(!m.mouse_down);
        m.sync_primary_buttons(0);assert!(!m.mouse_down);
    }
}
