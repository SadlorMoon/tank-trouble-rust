//! Mode 1: Local Instant Play vs Laika AI.

use tank_ai::{LaikaBot, WorldThreats};
use tank_core::{
    Battle, BattleOptions, BattleSettings, EquipmentKind, Hit, MazeOptions, MazeSymmetry,
    RenderSnapshot, TankInput, TeamPing, TeamPingBoard, WeaponKind, MAX_TANKS,
};
use tank_net::decode_input_byte;

use crate::json::serialize_render_snapshot;

pub struct LocalSession {
    pub battle: Battle,
    human_slot: usize,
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
        Self::new_ex(seed, tank_count, arena_balanced, team_mode, 1, 0, false, 0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_ex(
        seed: u64,
        tank_count: u32,
        arena_balanced: bool,
        team_mode: bool,
        lives: u32,
        symmetry: u32,
        airdrop: bool,
        storm_start: u32,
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
        options.lives_per_tank = lives.clamp(1, 5) as u8;
        options.symmetry = symmetry_from_id(symmetry);
        options.airdrop_enabled = airdrop;
        options.storm_start_tick = (storm_start > 0).then_some(storm_start);

        let fixed_maze = if arena_balanced || count > 4 || options.symmetry != MazeSymmetry::None {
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
            human_slot: 0,
            bots,
            world_threats: WorldThreats::new(),
            ping_board: TeamPingBoard::new(),
            names,
            hits_buf: Vec::new(),
            snap_buf,
        })
    }

    pub fn from_takeover(
        battle: Battle,
        human_slot: usize,
        names: Vec<String>,
        ping_board: TeamPingBoard,
    ) -> Result<Self, String> {
        let count = battle.tanks().len();
        if human_slot >= count {
            return Err(format!("invalid takeover slot: {human_slot}"));
        }
        if !battle.tanks()[human_slot].is_alive() {
            return Err(format!("tank {human_slot} is not alive for takeover"));
        }

        let base_seed = battle
            .state_checksum()
            .wrapping_add(battle.tick().wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut bots = Vec::with_capacity(count);
        let battle_settings = BattleSettings::default();
        for slot in 0..count {
            if slot == human_slot {
                bots.push(None);
            } else {
                let bot_seed = base_seed.wrapping_add((slot as u64).wrapping_mul(31));
                bots.push(Some(
                    LaikaBot::new(slot, battle_settings).with_round_start_seed(bot_seed),
                ));
            }
        }

        let mut final_names = names;
        if final_names.len() < count {
            for slot in final_names.len()..count {
                final_names.push(format!("Tank-{}", slot + 1));
            }
        } else {
            final_names.truncate(count);
        }

        let snap_buf = battle.snapshot();
        Ok(Self {
            battle,
            human_slot,
            bots,
            world_threats: WorldThreats::new(),
            ping_board,
            names: final_names,
            hits_buf: Vec::new(),
            snap_buf,
        })
    }

    pub const fn human_slot(&self) -> usize {
        self.human_slot
    }

    pub fn step(&mut self, input_byte: u8) -> Result<u64, String> {
        let n = self.battle.tanks().len();
        self.ping_board
            .sync(self.battle.round_number(), self.battle.tick());

        self.battle.snapshot_into(&mut self.snap_buf);
        let visible = self.snap_buf.visible_for(None);
        self.world_threats.update(self.battle.maze(), &visible);

        let mut inputs = vec![TankInput::default(); n];
        if self.human_slot < n {
            inputs[self.human_slot] = decode_input_byte(input_byte);
        }

        let mut new_pings: Vec<TeamPing> = Vec::new();
        for slot in 0..n {
            if slot == self.human_slot {
                continue;
            }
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

    pub fn set_equipment(&mut self, slot: usize, equip_id: u32) -> bool {
        let Some(equip) = equipment_from_id(equip_id) else {
            return false;
        };
        if equip == Some(EquipmentKind::ElToro) {
            let Some(tank) = self.battle.tanks().get(slot) else {
                return false;
            };
            if !tank.is_alive() {
                return false;
            }
            if tank.weapon() != WeaponKind::Bullet {
                let _ = self.battle.debug_set_weapon(slot, WeaponKind::Bullet);
            }
        }
        if !self.battle.set_equipment(slot, equip) {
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
        let viewer_team = self.battle.teams().get(self.human_slot).copied().flatten();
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
            Some(self.human_slot),
            &pings,
            self.battle.scores(),
            self.battle.teams(),
            &self.names,
            checksum,
        )
    }
}

pub fn symmetry_from_id(id: u32) -> MazeSymmetry {
    match id {
        1 => MazeSymmetry::MirrorX,
        2 => MazeSymmetry::Point180,
        _ => MazeSymmetry::None,
    }
}

pub fn equipment_from_id(id: u32) -> Option<Option<EquipmentKind>> {
    match id {
        0 => Some(None),
        1 => Some(Some(EquipmentKind::ElToro)),
        2 => Some(Some(EquipmentKind::Shield)),
        3 => Some(Some(EquipmentKind::ElectroShield)),
        _ => None,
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
