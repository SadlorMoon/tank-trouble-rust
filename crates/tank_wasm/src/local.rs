//! Mode 1: Local Instant Play vs Laika AI.

use tank_ai::{LaikaBot, WorldThreats};
use tank_core::{
    Battle, BattleOptions, Hit, MazeOptions, RenderSnapshot, TankInput, TeamPing, TeamPingBoard,
    WeaponKind, MAX_TANKS,
};
use tank_net::decode_input_byte;

use crate::json::serialize_render_snapshot;

pub struct LocalSession {
    pub battle: Battle,
    bots: Vec<Option<LaikaBot>>,
    world_threats: WorldThreats,
    ping_board: TeamPingBoard,
    names: Vec<String>,
    hits_buf: Vec<Hit>,
    snap_buf: RenderSnapshot,
}

impl LocalSession {
    pub fn new(
        seed: u64,
        tank_count: u32,
        arena_balanced: bool,
        team_mode: bool,
    ) -> Result<Self, String> {
        let count = (tank_count as usize).clamp(1, MAX_TANKS);
        let mut options = if arena_balanced {
            BattleOptions::arena(count)
        } else {
            BattleOptions::default()
        };
        if team_mode && count >= 2 {
            let team1_count = count.div_ceil(2);
            for slot in 0..count {
                options.teams[slot] = Some(if slot < team1_count { 1 } else { 2 });
            }
        }
        let fixed_maze = if arena_balanced || count > 4 {
            Some(MazeOptions::for_arena(count))
        } else {
            None
        };

        let battle = Battle::new_random_round_with_options(count, options, fixed_maze, seed)
            .map_err(|e| format!("local battle init failed: {e}"))?;

        let mut bots = Vec::with_capacity(count);
        let mut names = Vec::with_capacity(count);
        for slot in 0..count {
            if slot == 0 {
                bots.push(None);
                names.push("You".to_string());
            } else {
                let bot_seed = seed
                    .wrapping_add(0x9E37_79B9_7F4A_7C15)
                    .wrapping_add((slot as u64).wrapping_mul(17));
                bots.push(Some(
                    LaikaBot::new(slot, options.battle).with_round_start_seed(bot_seed),
                ));
                names.push(format!("Laika-{slot}"));
            }
        }

        let snap_buf = battle.snapshot();
        Ok(Self {
            battle,
            bots,
            world_threats: WorldThreats::new(),
            ping_board: TeamPingBoard::new(),
            names,
            hits_buf: Vec::new(),
            snap_buf,
        })
    }

    pub fn step(&mut self, input_byte: u8) -> Result<u64, String> {
        let n = self.battle.tanks().len();
        self.ping_board
            .sync(self.battle.round_number(), self.battle.tick());

        self.battle.snapshot_into(&mut self.snap_buf);
        let visible = self.snap_buf.visible_for(None);
        self.world_threats.update(self.battle.maze(), &visible);

        let mut inputs = vec![TankInput::default(); n];
        if n > 0 {
            inputs[0] = decode_input_byte(input_byte);
        }

        let mut new_pings: Vec<TeamPing> = Vec::new();
        for slot in 1..n {
            if let Some(bot) = &mut self.bots[slot] {
                let team = self.battle.teams().get(slot).copied().flatten();
                let team_pings: Vec<TeamPing> = self
                    .ping_board
                    .visible_for(team, slot)
                    .copied()
                    .collect();
                inputs[slot] = bot.input_with_world_and_pings(
                    self.battle.maze(),
                    &visible,
                    Some(&self.world_threats),
                    &team_pings,
                );
                if let Some(p) = bot.pending_ping() {
                    new_pings.push(p);
                }
            }
        }
        for p in new_pings {
            self.ping_board.push(p);
        }

        self.battle
            .step_into(&inputs, &mut self.hits_buf)
            .map_err(|e| format!("local step failed: {e}"))
    }

    pub fn restart_round(&mut self) -> Result<u64, String> {
        self.battle
            .restart_round()
            .map_err(|e| format!("restart round failed: {e}"))?;
        self.ping_board = TeamPingBoard::new();
        Ok(self.battle.round_number())
    }

    pub fn set_weapon(&mut self, slot: usize, weapon_id: u32) -> bool {
        let Some(weapon) = weapon_from_id(weapon_id) else {
            return false;
        };
        if !self.battle.debug_set_weapon(slot, weapon) {
            return false;
        }
        if let Some(Some(bot)) = self.bots.get_mut(slot) {
            bot.reset_loadout();
        }
        true
    }

    pub fn render_snapshot_json(&mut self) -> Vec<u8> {
        self.ping_board
            .sync(self.battle.round_number(), self.battle.tick());
        self.battle.snapshot_into(&mut self.snap_buf);
        let checksum = self.snap_buf.state_checksum();
        let viewer_team = self.battle.teams().first().copied().flatten();
        let pings: Vec<TeamPing> = match viewer_team {
            Some(t) => self
                .ping_board
                .all()
                .iter()
                .copied()
                .filter(|p| p.team == t)
                .collect(),
            None => Vec::new(),
        };
        serialize_render_snapshot(
            &self.snap_buf,
            Some(0),
            &pings,
            self.battle.scores(),
            self.battle.teams(),
            &self.names,
            checksum,
        )
    }
}

pub fn weapon_from_id(id: u32) -> Option<WeaponKind> {
    match id {
        0 => Some(WeaponKind::Bullet),
        1 => Some(WeaponKind::Laser),
        2 => Some(WeaponKind::Frag),
        3 => Some(WeaponKind::Gatling),
        4 => Some(WeaponKind::Homing),
        5 => Some(WeaponKind::RcMissile),
        6 => Some(WeaponKind::DeathRay),
        7 => Some(WeaponKind::Mine),
        _ => None,
    }
}
