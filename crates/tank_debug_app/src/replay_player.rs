//! Pure-4399 v4.0 `.ttrep` replay player with 100-tick keyframes, kill markers, and Endgame Takeover.

use std::path::Path;

use tank_ai::{LaikaBot, WorldThreats};
use tank_arena::ttrep::TtrepReplay;
use tank_core::{decode_input, Battle, Hit, TankInput};

pub const KEYFRAME_INTERVAL: u32 = 100;
pub const SPEED_TIERS: [f64; 5] = [0.25, 0.5, 1.0, 2.0, 4.0];
const DEFAULT_SPEED_INDEX: usize = 2;

#[derive(Clone, Debug, Default)]
pub struct ReplayStepResult {
    pub advanced: bool,
    pub hits: Vec<Hit>,
    pub inputs: Vec<TankInput>,
}

struct TakeoverState {
    origin_tick: u32,
    origin_state: Vec<u8>,
    pre_pause: bool,
    control_slot: usize,
    laika_bots: Vec<LaikaBot>,
}

pub struct ReplayPlayer {
    replay: TtrepReplay,
    battle: Battle,
    current_tick: u32,
    kill_ticks: Vec<u32>,
    keyframes: Vec<(u32, Vec<u8>)>,
    speed_index: usize,
    paused: bool,
    takeover: Option<TakeoverState>,
    hits_scratch: Vec<Hit>,
    inputs_scratch: Vec<TankInput>,
}

impl ReplayPlayer {
    pub fn load_file(path: impl AsRef<Path>) -> Result<Self, String> {
        let replay = TtrepReplay::load_from_file(path.as_ref())
            .map_err(|e| format!("无法加载录像 `{}`: {e}", path.as_ref().display()))?;
        Self::from_replay(replay)
    }

    pub fn from_replay(replay: TtrepReplay) -> Result<Self, String> {
        let mut battle = replay
            .build_battle()
            .map_err(|e| format!("初始化录像对局失败: {e}"))?;
        let tank_count = usize::from(replay.tank_count);

        let mut keyframes = Vec::with_capacity((replay.total_ticks / KEYFRAME_INTERVAL) as usize + 2);
        let mut kill_ticks = Vec::new();
        let mut hits_scratch = Vec::new();
        let mut inputs_scratch = Vec::with_capacity(tank_count);

        keyframes.push((0, battle.to_state_bytes()));

        for t in 0..replay.total_ticks {
            if t > 0 && t % KEYFRAME_INTERVAL == 0 {
                keyframes.push((t, battle.to_state_bytes()));
            }
            let Some(raw) = replay.tick_inputs(t) else {
                return Err(format!("录像输入数据在 tick {t} 截断"));
            };
            inputs_scratch.clear();
            for &b in raw {
                inputs_scratch.push(decode_input(b));
            }
            battle
                .step_into(&inputs_scratch, &mut hits_scratch)
                .map_err(|e| format!("录像预扫描在 tick {t} 步进失败: {e}"))?;
            if !hits_scratch.is_empty() {
                kill_ticks.push(t + 1);
            }
        }
        if replay.total_ticks > 0 && replay.total_ticks % KEYFRAME_INTERVAL == 0 {
            keyframes.push((replay.total_ticks, battle.to_state_bytes()));
        }

        let initial_battle = Battle::from_state_bytes(&keyframes[0].1)
            .map_err(|e| format!("还原初始录像关键帧失败: {e}"))?;

        Ok(Self {
            replay,
            battle: initial_battle,
            current_tick: 0,
            kill_ticks,
            keyframes,
            speed_index: DEFAULT_SPEED_INDEX,
            paused: false,
            takeover: None,
            hits_scratch,
            inputs_scratch,
        })
    }

    pub fn battle(&self) -> &Battle {
        &self.battle
    }

    pub fn names(&self) -> Vec<String> {
        let count = usize::from(self.replay.tank_count);
        (0..count)
            .map(|i| {
                self.replay
                    .names
                    .get(i)
                    .filter(|s| !s.trim().is_empty())
                    .cloned()
                    .unwrap_or_else(|| format!("P{}", i + 1))
            })
            .collect()
    }

    pub fn current_tick(&self) -> u32 {
        self.current_tick
    }

    pub fn total_ticks(&self) -> u32 {
        self.replay.total_ticks
    }

    pub fn kill_ticks(&self) -> &[u32] {
        &self.kill_ticks
    }

    #[cfg(test)]
    pub fn keyframe_count(&self) -> usize {
        self.keyframes.len()
    }

    pub fn speed(&self) -> f64 {
        SPEED_TIERS[self.speed_index]
    }

    pub fn speed_label(&self) -> &'static str {
        match self.speed_index {
            0 => "0.25x",
            1 => "0.5x",
            2 => "1.0x",
            3 => "2.0x",
            _ => "4.0x",
        }
    }

    pub fn speed_up(&mut self) {
        if self.speed_index + 1 < SPEED_TIERS.len() {
            self.speed_index += 1;
        }
    }

    pub fn speed_down(&mut self) {
        self.speed_index = self.speed_index.saturating_sub(1);
    }

    pub fn set_speed_tier(&mut self, index: usize) {
        self.speed_index = index.min(SPEED_TIERS.len() - 1);
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn toggle_pause(&mut self) {
        if self.takeover.is_some() {
            return;
        }
        if self.paused && self.current_tick >= self.replay.total_ticks {
            let _ = self.seek(0);
            self.paused = false;
        } else {
            self.paused = !self.paused;
        }
    }

    pub fn is_takeover(&self) -> bool {
        self.takeover.is_some()
    }

    pub fn takeover_slot(&self) -> Option<usize> {
        self.takeover.as_ref().map(|t| t.control_slot)
    }

    pub fn takeover_origin_tick(&self) -> Option<u32> {
        self.takeover.as_ref().map(|t| t.origin_tick)
    }

    /// Instant seek to `target_tick` (clamped to `0..=total_ticks`) using the nearest keyframe.
    pub fn seek(&mut self, target_tick: u32) -> Result<bool, String> {
        self.takeover = None;
        let target = target_tick.min(self.replay.total_ticks);
        let kf_idx = self
            .keyframes
            .partition_point(|(t, _)| *t <= target)
            .saturating_sub(1);
        let (kf_tick, ref kf_bytes) = self.keyframes[kf_idx];
        let mut battle = Battle::from_state_bytes(kf_bytes)
            .map_err(|e| format!("还原关键帧 tick {kf_tick} 失败: {e}"))?;

        for t in kf_tick..target {
            let Some(raw) = self.replay.tick_inputs(t) else {
                return Err(format!("录像输入数据在 tick {t} 截断"));
            };
            self.inputs_scratch.clear();
            for &b in raw {
                self.inputs_scratch.push(decode_input(b));
            }
            battle
                .step_into(&self.inputs_scratch, &mut self.hits_scratch)
                .map_err(|e| format!("录像跳转在 tick {t} 步进失败: {e}"))?;
        }
        self.battle = battle;
        self.current_tick = target;
        Ok(true)
    }

    /// Advances the replay by 1 deterministic tick (no-op when at end or in takeover).
    pub fn step_forward(&mut self) -> Result<ReplayStepResult, String> {
        if self.takeover.is_some() {
            return Ok(ReplayStepResult::default());
        }
        if self.current_tick >= self.replay.total_ticks {
            self.paused = true;
            return Ok(ReplayStepResult::default());
        }
        let Some(raw) = self.replay.tick_inputs(self.current_tick) else {
            self.paused = true;
            return Ok(ReplayStepResult::default());
        };
        self.inputs_scratch.clear();
        for &b in raw {
            self.inputs_scratch.push(decode_input(b));
        }
        self.battle
            .step_into(&self.inputs_scratch, &mut self.hits_scratch)
            .map_err(|e| format!("录像步进失败(tick {}): {e}", self.current_tick))?;
        self.current_tick += 1;
        if self.current_tick >= self.replay.total_ticks {
            self.paused = true;
        }
        Ok(ReplayStepResult {
            advanced: true,
            hits: self.hits_scratch.clone(),
            inputs: self.inputs_scratch.clone(),
        })
    }

    /// Steps backward by `delta` ticks (10 ticks while playing, 1 tick when paused).
    pub fn step_backward(&mut self, delta: u32) -> Result<bool, String> {
        if self.takeover.is_some() {
            return Ok(false);
        }
        let target = self.current_tick.saturating_sub(delta.max(1));
        self.seek(target)
    }

    /// Freezes the replay at `current_tick` and switches to live interactive Endgame Takeover.
    /// The human player controls `slot` (default 0, switchable via `cycle_takeover_slot`), while
    /// all other tanks are driven by live `LaikaBot`s using shared `WorldThreats`.
    pub fn start_takeover(&mut self, slot: Option<usize>) -> Result<(), String> {
        if self.takeover.is_some() {
            return Ok(());
        }
        let tank_count = usize::from(self.replay.tank_count);
        let control_slot = slot.unwrap_or(0).min(tank_count.saturating_sub(1));
        let settings = self.replay.battle_options().battle;
        let laika_bots = (0..tank_count)
            .map(|id| LaikaBot::new(id, settings))
            .collect();
        let origin_state = self.battle.to_state_bytes();
        self.takeover = Some(TakeoverState {
            origin_tick: self.current_tick,
            origin_state,
            pre_pause: self.paused,
            control_slot,
            laika_bots,
        });
        self.paused = false;
        Ok(())
    }

    /// Cycles the human-controlled tank slot during Endgame Takeover (`C` key).
    pub fn cycle_takeover_slot(&mut self) -> Option<usize> {
        let tk = self.takeover.as_mut()?;
        let count = usize::from(self.replay.tank_count);
        if count == 0 {
            return None;
        }
        tk.control_slot = (tk.control_slot + 1) % count;
        Some(tk.control_slot)
    }

    /// Steps the live Endgame Takeover `Battle` by 1 tick.
    pub fn step_takeover(&mut self, human_input: TankInput) -> Result<ReplayStepResult, String> {
        let Some(tk) = self.takeover.as_mut() else {
            return Ok(ReplayStepResult::default());
        };
        let tank_count = self.battle.tanks().len();
        self.inputs_scratch.clear();
        self.inputs_scratch.resize(tank_count, TankInput::default());

        if !self.battle.phase().frozen() {
            let full_snap = self.battle.snapshot();
            let visible_snap = full_snap.visible_for(None);
            let threats = WorldThreats::from_snapshot(self.battle.maze(), &visible_snap);
            for slot in 0..tank_count {
                if slot == tk.control_slot {
                    self.inputs_scratch[slot] = human_input;
                } else if let Some(bot) = tk.laika_bots.get_mut(slot) {
                    self.inputs_scratch[slot] = bot.decide_snapshot_with_threats(
                        self.battle.maze(),
                        &visible_snap,
                        &threats,
                    );
                }
            }
        }

        self.battle
            .step_into(&self.inputs_scratch, &mut self.hits_scratch)
            .map_err(|e| format!("残局接管步进失败: {e}"))?;

        Ok(ReplayStepResult {
            advanced: true,
            hits: self.hits_scratch.clone(),
            inputs: self.inputs_scratch.clone(),
        })
    }

    /// Exits Endgame Takeover and seamlessly restores the original `.ttrep` replay at
    /// `takeover_origin_tick` with bit-exact state.
    pub fn cancel_takeover(&mut self) -> Result<bool, String> {
        let Some(tk) = self.takeover.take() else {
            return Ok(false);
        };
        let restored = Battle::from_state_bytes(&tk.origin_state)
            .map_err(|e| format!("恢复残局接管前录像状态失败: {e}"))?;
        self.battle = restored;
        self.current_tick = tk.origin_tick;
        self.paused = tk.pre_pause;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_arena::{run_arena, ArenaConfig, BotSpec};

    #[test]
    fn replay_player_scans_kills_seeks_steps_and_takeover_restores_exact_checksum() {
        let cfg = ArenaConfig {
            bots: vec![BotSpec::Laika, BotSpec::Laika],
            names: vec!["Alpha".to_string(), "Beta".to_string()],
            seed: 4399,
            rounds: 1,
            max_ticks: 450,
            ..ArenaConfig::default()
        };
        let res = run_arena(&cfg).expect("run deterministic arena for replay");
        let replay = res.replay;
        assert!(replay.total_ticks >= 120, "need >1 keyframe interval");

        let mut player = ReplayPlayer::from_replay(replay.clone()).expect("load replay player");
        assert_eq!(player.current_tick(), 0);
        assert_eq!(player.total_ticks(), replay.total_ticks);
        assert!(player.keyframe_count() >= 2);
        assert_eq!(player.names(), vec!["Alpha".to_string(), "Beta".to_string()]);

        // Verify speed tier controls.
        assert_eq!(player.speed(), 1.0);
        player.speed_down();
        assert_eq!(player.speed(), 0.5);
        player.speed_down();
        assert_eq!(player.speed(), 0.25);
        player.set_speed_tier(4);
        assert_eq!(player.speed(), 4.0);
        player.set_speed_tier(2);
        assert_eq!(player.speed(), 1.0);

        // Step forward 15 ticks and capture checksum.
        for _ in 0..15 {
            let step = player.step_forward().unwrap();
            assert!(step.advanced);
        }
        assert_eq!(player.current_tick(), 15);
        let cs_15 = player.battle().state_checksum();

        // Seek past first keyframe (115), then seek backward and verify exact match at tick 15.
        let seek_target = 115.min(replay.total_ticks);
        player.seek(seek_target).unwrap();
        assert_eq!(player.current_tick(), seek_target);
        let cs_seek = player.battle().state_checksum();

        player.step_backward(10).unwrap();
        assert_eq!(player.current_tick(), seek_target - 10);
        for _ in 0..10 {
            player.step_forward().unwrap();
        }
        assert_eq!(player.battle().state_checksum(), cs_seek);

        player.seek(15).unwrap();
        assert_eq!(player.battle().state_checksum(), cs_15);

        // Verify kill_ticks match actual hits during playback if any kills occurred.
        if !player.kill_ticks().is_empty() {
            let first_kill = player.kill_ticks()[0];
            assert!(first_kill >= 1 && first_kill <= replay.total_ticks);
            player.seek(first_kill - 1).unwrap();
            let kill_step = player.step_forward().unwrap();
            assert!(!kill_step.hits.is_empty(), "kill_tick must correspond to real Hit");
        }

        // Endgame Takeover at tick 25: diverge with human input, then cancel & verify bit-exact restore!
        let takeover_tick = 25.min(replay.total_ticks);
        player.seek(takeover_tick).unwrap();
        let origin_cs = player.battle().state_checksum();

        player.start_takeover(None).unwrap();
        assert!(player.is_takeover());
        assert_eq!(player.takeover_slot(), Some(0));
        assert_eq!(player.takeover_origin_tick(), Some(takeover_tick));
        assert_eq!(player.cycle_takeover_slot(), Some(1));
        assert_eq!(player.cycle_takeover_slot(), Some(0));

        let human = TankInput {
            forward: true,
            right: true,
            fire: true,
            ..TankInput::default()
        };
        for _ in 0..12 {
            let st = player.step_takeover(human).unwrap();
            assert!(st.advanced);
        }
        assert_ne!(
            player.battle().state_checksum(),
            origin_cs,
            "takeover gameplay should diverge from original state"
        );

        assert!(player.cancel_takeover().unwrap());
        assert!(!player.is_takeover());
        assert_eq!(player.current_tick(), takeover_tick);
        assert_eq!(
            player.battle().state_checksum(),
            origin_cs,
            "cancel_takeover must restore bit-exact Battle checksum"
        );
    }
}
