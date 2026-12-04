//! 观战与复盘工作台核心状态：
//! - `ReplayPlayer`：确定性回放播放器（稀疏 100-tick 关键帧快照、任意时间点秒跳、暂停/单帧进退、0.25x–4x 倍速、击杀事件时间轴标记与团队信号同步）；
//! - `SpectatorCamera`：大地图自由缩放/拖拽/点击榜单跟随视角，默认 1.0x 全图自适应零额外开销。

use std::error::Error;
use std::sync::Arc;

use tank_ai::LaikaBot;
use tank_arena::replay_io::ArenaReplay;
use tank_core::{Battle, BattleOptions, Hit, Point, RenderSnapshot, TankInput, TeamPingBoard};
use tiny_skia::Transform;

use crate::arena_menu::{SeatKind, SeatSpec};
use crate::render::{KillFeedEntry, ARENA_SIDEBAR_W, ARENA_STAGE_H, WIDTH};

pub const REPLAY_BAR_H: f32 = 36.0;
const CHECKPOINT_STRIDE: usize = 100;
const REPLAY_SPEEDS: [f64; 5] = [0.25, 0.5, 1.0, 2.0, 4.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplayKillMarker {
    pub frame_index: usize,
    pub killer: Option<usize>,
    pub victim: usize,
    pub battle_tick: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReplayBarState {
    pub cursor: usize,
    pub total: usize,
    pub paused: bool,
    pub speed_label: &'static str,
    pub follow_label: String,
    pub kill_frames: Vec<usize>,
}

/// 确定性 `.ttrep` 回放工作台控制器。
pub struct ReplayPlayer {
    replay: ArenaReplay,
    battle_opts: BattleOptions,
    checkpoints: Vec<(usize, Battle)>,
    kill_markers: Vec<ReplayKillMarker>,
    cursor: usize,
    paused: bool,
    speed_idx: usize,
}

impl ReplayPlayer {
    pub fn new(replay: ArenaReplay) -> Result<(Self, Battle), Box<dyn Error>> {
        let mut battle_opts = BattleOptions::arena(replay.tank_count);
        for (slot, team) in replay.teams.iter().take(battle_opts.teams.len()).enumerate() {
            battle_opts.teams[slot] = *team;
        }
        let initial_battle = Battle::new_random_round_with_options(
            replay.tank_count,
            battle_opts,
            Some(replay.maze),
            replay.seed,
        )?;
        let total = replay.tick_count();
        let mut checkpoints = Vec::with_capacity(total / CHECKPOINT_STRIDE + 1);
        checkpoints.push((0, initial_battle.clone()));

        let mut scan_battle = initial_battle.clone();
        let mut kill_markers = Vec::new();
        let mut hits: Vec<Hit> = Vec::new();
        for frame_idx in 0..total {
            if let Some(inputs) = replay.tick_inputs(frame_idx) {
                scan_battle.step_into(&inputs, &mut hits)?;
                let btick = scan_battle.tick();
                for hit in &hits {
                    kill_markers.push(ReplayKillMarker {
                        frame_index: frame_idx + 1,
                        killer: Some(hit.owner),
                        victim: hit.victim,
                        battle_tick: btick,
                    });
                }
                let next_idx = frame_idx + 1;
                if next_idx % CHECKPOINT_STRIDE == 0 && next_idx < total {
                    checkpoints.push((next_idx, scan_battle.clone()));
                }
            }
        }

        let player = Self {
            replay,
            battle_opts,
            checkpoints,
            kill_markers,
            cursor: 0,
            paused: false,
            speed_idx: 2, // 1.0x
        };
        Ok((player, initial_battle))
    }

    #[allow(dead_code)]
    pub fn replay(&self) -> &ArenaReplay {
        &self.replay
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn total_ticks(&self) -> usize {
        self.replay.tick_count()
    }

    pub fn is_finished(&self) -> bool {
        self.cursor >= self.total_ticks()
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn toggle_pause(&mut self) -> bool {
        self.paused = !self.paused;
        self.paused
    }

    pub fn speed(&self) -> f64 {
        REPLAY_SPEEDS[self.speed_idx]
    }

    pub fn speed_label(&self) -> &'static str {
        match self.speed_idx {
            0 => "0.25x",
            1 => "0.5x",
            2 => "1.0x",
            3 => "2.0x",
            _ => "4.0x",
        }
    }

    pub fn slower(&mut self) {
        self.speed_idx = self.speed_idx.saturating_sub(1);
    }

    pub fn faster(&mut self) {
        self.speed_idx = (self.speed_idx + 1).min(REPLAY_SPEEDS.len() - 1);
    }

    pub fn cycle_speed(&mut self) {
        self.speed_idx = (self.speed_idx + 1) % REPLAY_SPEEDS.len();
    }

    pub fn kill_frames(&self) -> Vec<usize> {
        self.kill_markers.iter().map(|m| m.frame_index).collect()
    }

    pub fn bar_state(&self, follow_label: String) -> ReplayBarState {
        ReplayBarState {
            cursor: self.cursor,
            total: self.total_ticks(),
            paused: self.paused,
            speed_label: self.speed_label(),
            follow_label,
            kill_frames: self.kill_frames(),
        }
    }

    /// 前进 1 个逻辑 tick，同步该帧记录的 TeamPing，返回输入与击杀事件。
    pub fn step_forward(
        &mut self,
        battle: &mut Battle,
        ping_board: &mut TeamPingBoard,
    ) -> Result<Option<(Vec<TankInput>, Vec<Hit>)>, Box<dyn Error>> {
        let Some(inputs) = self.replay.tick_inputs(self.cursor) else {
            return Ok(None);
        };
        let snap_round = battle.round_number();
        let snap_tick = battle.tick();
        ping_board.sync(snap_round, snap_tick);
        self.inject_pings_at(self.cursor, ping_board);
        self.cursor += 1;
        let report = battle.step(&inputs)?;
        Ok(Some((inputs, report.hits)))
    }

    /// 任意时间点秒跳（自动寻找最近关键帧检查点并确定性快进），同时重构击杀播报与活跃 TeamPing。
    pub fn seek(
        &mut self,
        battle: &mut Battle,
        target_frame: usize,
        ping_board: &mut TeamPingBoard,
    ) -> Result<Vec<KillFeedEntry>, Box<dyn Error>> {
        let target = target_frame.min(self.total_ticks());
        let cp_idx = self
            .checkpoints
            .partition_point(|(f, _)| *f <= target)
            .saturating_sub(1);
        let (start_frame, cp_battle) = &self.checkpoints[cp_idx];
        *battle = cp_battle.clone();
        let mut hits: Vec<Hit> = Vec::new();
        for f in *start_frame..target {
            if let Some(inputs) = self.replay.tick_inputs(f) {
                battle.step_into(&inputs, &mut hits)?;
            }
        }
        self.cursor = target;

        // 重建当前时刻的活跃 TeamPing（回溯最近 120 帧）
        *ping_board = TeamPingBoard::new();
        ping_board.sync(battle.round_number(), battle.tick());
        let ping_start = target.saturating_sub(120);
        for ev in &self.replay.pings {
            if ev.frame_index >= ping_start && ev.frame_index <= target {
                if ev.ping.tick <= battle.tick() {
                    ping_board.push(ev.ping);
                }
            }
        }
        ping_board.sync(battle.round_number(), battle.tick());

        // 重建当前时刻仍可见的击杀播报（最近 100 tick）
        let cur_tick = battle.tick();
        let mut feed: Vec<KillFeedEntry> = self
            .kill_markers
            .iter()
            .filter(|m| {
                m.frame_index <= target
                    && m.battle_tick <= cur_tick
                    && cur_tick.saturating_sub(m.battle_tick) <= 100
                    && target.saturating_sub(m.frame_index) <= 100
            })
            .map(|m| KillFeedEntry {
                killer: m.killer,
                victim: m.victim,
                tick: m.battle_tick,
            })
            .collect();
        if feed.len() > 16 {
            let drain = feed.len() - 16;
            feed.drain(..drain);
        }
        Ok(feed)
    }

    /// 后退 1 帧并自动暂停，方便逐帧慢放复盘。
    pub fn step_backward(
        &mut self,
        battle: &mut Battle,
        ping_board: &mut TeamPingBoard,
    ) -> Result<Vec<KillFeedEntry>, Box<dyn Error>> {
        self.paused = true;
        let target = self.cursor.saturating_sub(1);
        self.seek(battle, target, ping_board)
    }

    #[allow(dead_code)]
    pub fn battle_options(&self) -> BattleOptions {
        self.battle_opts
    }

    fn inject_pings_at(&self, frame_index: usize, ping_board: &mut TeamPingBoard) {
        let start = self
            .replay
            .pings
            .partition_point(|ev| ev.frame_index < frame_index);
        for ev in &self.replay.pings[start..] {
            if ev.frame_index != frame_index {
                break;
            }
            ping_board.push(ev.ping);
        }
    }
}

/// 残局接管会话（Endgame Fork Challenge）：
/// 从回放任意 tick 通过 `Battle::to_state_bytes()` -> `Battle::from_state_bytes()` 克隆确定性战场，
/// 接管指定坦克为人类操作，其余存活坦克由 `LaikaBot` 接管，支持 `Backspace` 无损返回原回放。
pub struct TakeoverSession {
    replay_player: ReplayPlayer,
    pub fork_frame: usize,
    pub fork_tick: u64,
    pub controlled_slot: usize,
    saved_bot_names: Arc<[String]>,
    saved_camera: SpectatorCamera,
}

impl TakeoverSession {
    #[allow(clippy::type_complexity)]
    pub fn begin_takeover(
        replay_player: ReplayPlayer,
        current_battle: &Battle,
        preferred_slot: Option<usize>,
        saved_bot_names: Arc<[String]>,
        saved_camera: SpectatorCamera,
    ) -> Result<
        (
            Self,
            Battle,
            Vec<Option<LaikaBot>>,
            Vec<SeatSpec>,
            Arc<[String]>,
        ),
        Box<dyn Error>,
    > {
        let state_bytes = current_battle.to_state_bytes();
        let forked_battle = Battle::from_state_bytes(&state_bytes)
            .map_err(|e| std::io::Error::other(format!("残局状态分叉失败: {e}")))?;
        let snap = forked_battle.snapshot();
        let tank_count = snap.tanks().len();
        let controlled_slot = preferred_slot
            .filter(|&slot| snap.tanks().get(slot).is_some_and(|t| t.alive))
            .or_else(|| snap.tanks().iter().find(|t| t.alive).map(|t| t.id))
            .unwrap_or(0)
            .min(tank_count.saturating_sub(1));

        let settings = replay_player.battle_options().battle;
        let mut bots = Vec::with_capacity(tank_count);
        let mut seats = Vec::with_capacity(tank_count);
        let mut names = Vec::with_capacity(tank_count);
        for slot in 0..tank_count {
            let team = snap.tanks().get(slot).and_then(|t| t.team);
            let orig = saved_bot_names
                .get(slot)
                .cloned()
                .unwrap_or_else(|| format!("P{}", slot + 1));
            if slot == controlled_slot {
                bots.push(None);
                seats.push(SeatSpec::new(SeatKind::HumanKeyboard(0), team));
                names.push(format!("P{}(你)", slot + 1));
            } else {
                bots.push(Some(LaikaBot::new(slot, settings)));
                seats.push(SeatSpec::new(SeatKind::Laika, team));
                names.push(orig);
            }
        }

        let fork_frame = replay_player.cursor();
        let fork_tick = forked_battle.tick();
        let session = Self {
            replay_player,
            fork_frame,
            fork_tick,
            controlled_slot,
            saved_bot_names,
            saved_camera,
        };
        Ok((session, forked_battle, bots, seats, Arc::from(names)))
    }

    pub fn banner_text(&self) -> String {
        format!(
            "[残局接管] 接管 P{} @ Tick {} | 按 Backspace 返回原回放",
            self.controlled_slot + 1,
            self.fork_tick
        )
    }

    #[allow(clippy::type_complexity)]
    pub fn restore_replay(
        mut self,
        battle: &mut Battle,
        ping_board: &mut TeamPingBoard,
    ) -> Result<(ReplayPlayer, Vec<KillFeedEntry>, Arc<[String]>, SpectatorCamera), Box<dyn Error>> {
        let feed = self.replay_player.seek(battle, self.fork_frame, ping_board)?;
        self.replay_player.set_paused(true);
        Ok((
            self.replay_player,
            feed,
            self.saved_bot_names,
            self.saved_camera,
        ))
    }
}

/// 观战镜头状态：支持全图自适应、滚轮放大、拖拽平移与点击榜单跟随坦克。
#[derive(Clone, Debug)]
pub struct SpectatorCamera {
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub follow_tank: Option<usize>,
    pub show_labels: bool,
    pub show_pings: bool,
}

impl Default for SpectatorCamera {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            follow_tank: None,
            show_labels: false,
            show_pings: true,
        }
    }
}

impl SpectatorCamera {
    pub fn is_zoomed(&self) -> bool {
        self.zoom > 1.02
    }

    pub fn reset(&mut self) {
        self.zoom = 1.0;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.follow_tank = None;
    }

    pub fn zoom_by(&mut self, factor: f32) {
        self.zoom = (self.zoom * factor).clamp(1.0, 3.0);
        if self.zoom <= 1.02 {
            self.zoom = 1.0;
            self.pan_x = 0.0;
            self.pan_y = 0.0;
            self.follow_tank = None;
        }
    }

    pub fn pan_by(&mut self, dx: f32, dy: f32) {
        if !self.is_zoomed() {
            return;
        }
        self.follow_tank = None;
        self.pan_x += dx;
        self.pan_y += dy;
        self.clamp_pan();
    }

    pub fn toggle_follow(&mut self, slot: usize) {
        if self.follow_tank == Some(slot) {
            self.reset();
        } else {
            self.follow_tank = Some(slot);
            if self.zoom < 1.65 {
                self.zoom = 1.85;
            }
            self.pan_x = 0.0;
            self.pan_y = 0.0;
        }
    }

    pub fn cycle_follow(&mut self, snapshot: &RenderSnapshot) {
        let alive: Vec<usize> = snapshot
            .tanks()
            .iter()
            .filter(|t| t.alive)
            .map(|t| t.id)
            .collect();
        if alive.is_empty() {
            self.reset();
            return;
        }
        match self.follow_tank {
            None => self.toggle_follow(alive[0]),
            Some(cur) => {
                if let Some(pos) = alive.iter().position(|&id| id == cur) {
                    if pos + 1 < alive.len() {
                        self.follow_tank = Some(alive[pos + 1]);
                    } else {
                        self.reset();
                    }
                } else {
                    self.follow_tank = Some(alive[0]);
                }
            }
        }
    }

    fn clamp_pan(&mut self) {
        let max_x = (WIDTH as f32 * 0.5) * (self.zoom - 1.0).max(0.0);
        let max_y = (ARENA_STAGE_H * 0.5) * (self.zoom - 1.0).max(0.0);
        self.pan_x = self.pan_x.clamp(-max_x, max_x);
        self.pan_y = self.pan_y.clamp(-max_y, max_y);
    }

    /// 计算带相机缩放/平移/跟随后的竞技场局部→舞台变换，同时返回归一化视口框 `(x0, y0, x1, y1)`（用于小地图）。
    pub fn apply_view(
        &self,
        snapshot: &RenderSnapshot,
        origin: Point,
        base_view: Transform,
        reserve_bottom_bar: bool,
    ) -> (Transform, [f32; 4]) {
        let view_h = if reserve_bottom_bar {
            ARENA_STAGE_H - REPLAY_BAR_H
        } else {
            ARENA_STAGE_H
        };
        let cx = ARENA_SIDEBAR_W + WIDTH as f32 / 2.0;
        let cy = view_h / 2.0;
        if !self.is_zoomed() {
            let shifted = if reserve_bottom_bar {
                let s = (view_h - 12.0) / (ARENA_STAGE_H - 16.0);
                base_view
                    .post_translate(-cx, -(ARENA_STAGE_H / 2.0))
                    .post_scale(s, s)
                    .post_translate(cx, cy)
            } else {
                base_view
            };
            return (shifted, [0.0, 0.0, 1.0, 1.0]);
        }

        let mut focus = tiny_skia::Point::from_xy(cx, ARENA_STAGE_H / 2.0);
        if let Some(slot) = self.follow_tank {
            if let Some(tank) = snapshot.tanks().get(slot) {
                let mut pt = tiny_skia::Point::from_xy(
                    (origin.x + tank.pose.position.x) as f32,
                    (origin.y + tank.pose.position.y) as f32,
                );
                base_view.map_point(&mut pt);
                focus = pt;
            }
        } else {
            focus.x -= self.pan_x / self.zoom;
            focus.y -= self.pan_y / self.zoom;
        }

        // 将焦点钳制在迷宫视口内，防止镜头移出黑边过多
        let (gw, gh) = snapshot.dimensions();
        let maze_w = (f64::from(gw) * snapshot.scale()).floor() as f32;
        let maze_h = (f64::from(gh) * snapshot.scale()).floor() as f32;
        let mut p_min = tiny_skia::Point::from_xy(origin.x as f32, origin.y as f32);
        let mut p_max =
            tiny_skia::Point::from_xy(origin.x as f32 + maze_w, origin.y as f32 + maze_h);
        base_view.map_point(&mut p_min);
        base_view.map_point(&mut p_max);

        let half_vis_w = (WIDTH as f32 * 0.5) / self.zoom;
        let half_vis_h = (view_h * 0.5) / self.zoom;
        let clamp_axis = |v: f32, lo: f32, hi: f32, half: f32| {
            if hi - lo <= 2.0 * half {
                (lo + hi) * 0.5
            } else {
                v.clamp(lo + half, hi - half)
            }
        };
        focus.x = clamp_axis(focus.x, p_min.x, p_max.x, half_vis_w);
        focus.y = clamp_axis(focus.y, p_min.y, p_max.y, half_vis_h);

        let view = base_view
            .post_translate(-focus.x, -focus.y)
            .post_scale(self.zoom, self.zoom)
            .post_translate(cx, cy);

        let span_x = (p_max.x - p_min.x).max(1.0);
        let span_y = (p_max.y - p_min.y).max(1.0);
        let norm = [
            ((focus.x - half_vis_w - p_min.x) / span_x).clamp(0.0, 1.0),
            ((focus.y - half_vis_h - p_min.y) / span_y).clamp(0.0, 1.0),
            ((focus.x + half_vis_w - p_min.x) / span_x).clamp(0.0, 1.0),
            ((focus.y + half_vis_h - p_min.y) / span_y).clamp(0.0, 1.0),
        ];
        (view, norm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_core::MazeOptions;

    #[test]
    fn replay_player_seeks_forward_and_backward_bit_exact() {
        let maze = MazeOptions::for_arena(4);
        let mut battle_opts = BattleOptions::arena(4);
        battle_opts.teams[0] = Some(1);
        battle_opts.teams[1] = Some(1);
        battle_opts.teams[2] = Some(2);
        battle_opts.teams[3] = Some(2);
        let mut src_battle =
            Battle::new_random_round_with_options(4, battle_opts, Some(maze), 2026).unwrap();
        let mut rep = ArenaReplay::new(
            2026,
            4,
            maze,
            vec!["A".into(), "B".into(), "C".into(), "D".into()],
        )
        .with_teams(&[Some(1), Some(1), Some(2), Some(2)]);
        let mut checksums = Vec::new();
        for t in 0..240usize {
            let inp = [
                TankInput {
                    forward: true,
                    right: t % 17 < 4,
                    fire: t % 23 == 0,
                    ..TankInput::default()
                },
                TankInput {
                    forward: true,
                    left: t % 13 < 3,
                    ..TankInput::default()
                },
                TankInput {
                    backward: t % 19 < 5,
                    fire: t % 31 == 0,
                    ..TankInput::default()
                },
                TankInput::default(),
            ];
            rep.push_tick(&inp);
            src_battle.step(&inp).unwrap();
            checksums.push(src_battle.state_checksum());
        }

        let (mut player, mut battle) = ReplayPlayer::new(rep).unwrap();
        let mut ping_board = TeamPingBoard::new();
        assert_eq!(player.total_ticks(), 240);

        // Seek directly to frame 225, verify bit-exact checksum
        player.seek(&mut battle, 225, &mut ping_board).unwrap();
        assert_eq!(battle.state_checksum(), checksums[224]);
        assert_eq!(player.cursor(), 225);

        // Step backward to 224 and seek back to 45, verify bit-exact checksum
        player.step_backward(&mut battle, &mut ping_board).unwrap();
        assert_eq!(player.cursor(), 224);
        assert_eq!(battle.state_checksum(), checksums[223]);

        player.seek(&mut battle, 45, &mut ping_board).unwrap();
        assert_eq!(battle.state_checksum(), checksums[44]);
        let snap = battle.snapshot();
        assert_eq!(snap.tanks()[0].team, Some(1));
        assert_eq!(snap.tanks()[2].team, Some(2));
    }

    #[test]
    fn replay_takeover_forks_exact_checksum_diverges_live_and_restores_exact_tick() {
        let maze = MazeOptions::for_arena(4);
        let mut battle_opts = BattleOptions::arena(4);
        battle_opts.teams[0] = Some(1);
        battle_opts.teams[1] = Some(1);
        battle_opts.teams[2] = Some(2);
        battle_opts.teams[3] = Some(2);
        let mut src_battle =
            Battle::new_random_round_with_options(4, battle_opts, Some(maze), 4096).unwrap();
        let names = vec![
            "Alpha".to_string(),
            "Beta".to_string(),
            "Gamma".to_string(),
            "Delta".to_string(),
        ];
        let mut rep = ArenaReplay::new(4096, 4, maze, names.clone())
            .with_teams(&[Some(1), Some(1), Some(2), Some(2)]);
        let mut checksums = Vec::new();
        for t in 0..160usize {
            let inp = [
                TankInput {
                    forward: true,
                    right: t % 11 < 3,
                    ..TankInput::default()
                },
                TankInput {
                    forward: true,
                    left: t % 13 < 2,
                    ..TankInput::default()
                },
                TankInput {
                    backward: t % 17 < 4,
                    ..TankInput::default()
                },
                TankInput::default(),
            ];
            rep.push_tick(&inp);
            src_battle.step(&inp).unwrap();
            checksums.push(src_battle.state_checksum());
        }

        let (mut player, mut battle) = ReplayPlayer::new(rep).unwrap();
        let mut ping_board = TeamPingBoard::new();
        let fork_frame = 90usize;
        player.seek(&mut battle, fork_frame, &mut ping_board).unwrap();
        let fork_checksum = battle.state_checksum();
        let fork_tick = battle.tick();
        assert_eq!(fork_checksum, checksums[fork_frame - 1]);

        let mut cam = SpectatorCamera::default();
        cam.toggle_follow(1);
        let (session, mut live_battle, mut bots, seats, takeover_names) =
            TakeoverSession::begin_takeover(
                player,
                &battle,
                cam.follow_tank,
                Arc::from(names.clone()),
                cam.clone(),
            )
            .unwrap();
        // 分叉瞬间比特级精确一致
        assert_eq!(live_battle.state_checksum(), fork_checksum);
        assert_eq!(session.fork_frame, fork_frame);
        assert_eq!(session.fork_tick, fork_tick);
        let controlled = session.controlled_slot;
        assert!(bots[controlled].is_none(), "controlled slot must be human");
        assert!(matches!(seats[controlled].kind, SeatKind::HumanKeyboard(0)));
        assert!(takeover_names[controlled].contains("你"));
        assert!(session.banner_text().contains("[残局接管]"));
        for (slot, bot) in bots.iter().enumerate() {
            if slot != controlled {
                assert!(bot.is_some(), "non-controlled slot must be LaikaBot");
            }
        }

        // 实时接管推进 20 tick（人类转向+前进+开火，其余由 Laika 驱动），应与原回放自然分叉
        for step in 0..20usize {
            let snap = live_battle.snapshot();
            let mut inputs = vec![TankInput::default(); 4];
            for slot in 0..4 {
                if slot == controlled {
                    inputs[slot] = TankInput {
                        forward: true,
                        left: step % 2 == 0,
                        fire: step == 2,
                        ..TankInput::default()
                    };
                } else if let Some(bot) = bots[slot].as_mut() {
                    inputs[slot] = bot.input(live_battle.maze(), &snap);
                }
            }
            live_battle.step(&inputs).unwrap();
        }
        assert_ne!(live_battle.state_checksum(), checksums[fork_frame + 19]);

        // 按 Backspace 返回原回放：精确恢复原 tick、原校验和与原相机/名单
        let (restored_player, _feed, restored_names, restored_cam) = session
            .restore_replay(&mut battle, &mut ping_board)
            .unwrap();
        assert_eq!(restored_player.cursor(), fork_frame);
        assert!(restored_player.is_paused());
        assert_eq!(battle.tick(), fork_tick);
        assert_eq!(battle.state_checksum(), fork_checksum);
        assert_eq!(restored_names.as_ref(), names.as_slice());
        assert_eq!(restored_cam.follow_tank, cam.follow_tank);
    }
}
