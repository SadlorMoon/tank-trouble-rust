//! Mode 2: Browser `.ttrep` Deterministic Replay Player with sparse 100-tick checkpoints.

use tank_core::{
    Battle, BattleOptions, FriendlyFirePolicy, Hit, MazeOptions, MazeSymmetry, Point,
    RenderSnapshot, RuleProfile, TankId, TankInput, TeamPing, TeamPingBoard, TeamPingKind,
    MAX_TANKS,
};
use tank_net::decode_input_byte;

use crate::json::{serialize_render_snapshot, JsonWriter};

const CHECKPOINT_STRIDE: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq)]
struct ReplayPingEvent {
    frame_index: usize,
    ping: TeamPing,
}

pub struct ReplaySession {
    tank_count: usize,
    names: Vec<String>,
    teams: Vec<Option<u8>>,
    pings: Vec<ReplayPingEvent>,
    frames: Vec<u8>,
    checkpoints: Vec<(usize, Battle)>,
    kill_ticks: Vec<usize>,
    cursor: usize,
    battle: Battle,
    ping_board: TeamPingBoard,
    snap_buf: RenderSnapshot,
    hits_buf: Vec<Hit>,
}

fn parse_ping_kind(tag: &str, target: Option<TankId>) -> Option<TeamPingKind> {
    match tag {
        "focus" => Some(TeamPingKind::Focus { target: target? }),
        "hold_line" => Some(TeamPingKind::HoldLine),
        "take_crate" => Some(TeamPingKind::TakeCrate),
        "mine_warning" => Some(TeamPingKind::MineWarning),
        "retreat" => Some(TeamPingKind::Retreat),
        _ => None,
    }
}

fn decode_hex_into(hex: &str, out: &mut Vec<u8>) -> Result<(), String> {
    let trimmed = hex.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    if trimmed.len() % 2 != 0 {
        return Err("invalid hex stream length (odd)".to_string());
    }
    let bytes = trimmed.as_bytes();
    out.reserve(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let s = std::str::from_utf8(pair).map_err(|_| "invalid hex utf8".to_string())?;
        let b = u8::from_str_radix(s, 16).map_err(|_| format!("invalid hex byte: {s}"))?;
        out.push(b);
    }
    Ok(())
}

impl ReplaySession {
    pub fn load_from_str(text: &str) -> Result<Self, String> {
        let mut saw_header = false;
        let mut seed = 0u64;
        let mut tank_count = 0usize;
        let mut maze_opt: Option<MazeOptions> = None;
        let mut rule_override: Option<RuleProfile> = None;
        let mut ff_override: Option<FriendlyFirePolicy> = None;
        let mut lives_override: Option<u8> = None;
        let mut symmetry_override: Option<MazeSymmetry> = None;
        let mut airdrop_override: Option<bool> = None;
        let mut storm_override: Option<Option<u32>> = None;
        let mut mine_limit_override: Option<Option<u8>> = None;
        let mut mine_ttl_override: Option<Option<u32>> = None;
        let mut names: Vec<String> = Vec::new();
        let mut teams: Vec<Option<u8>> = Vec::new();
        let mut pings: Vec<ReplayPingEvent> = Vec::new();
        let mut frames: Vec<u8> = Vec::new();

        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line == "TTREP_V1" || line == "v1" {
                saw_header = true;
            } else if let Some(v) = line.strip_prefix("seed=") {
                seed = v.trim().parse().map_err(|_| "invalid seed".to_string())?;
                saw_header = true;
            } else if let Some(v) = line.strip_prefix("tanks=") {
                tank_count = v.trim().parse().map_err(|_| "invalid tanks".to_string())?;
                saw_header = true;
            } else if let Some(v) = line.strip_prefix("maze=") {
                let mut parts = v.split(':');
                let dims = parts.next().unwrap_or("10x8");
                let mut wh = dims.split('x');
                let w: u32 = wh
                    .next()
                    .and_then(|x| x.parse().ok())
                    .ok_or_else(|| "invalid maze width".to_string())?;
                let h: u32 = wh
                    .next()
                    .and_then(|x| x.parse().ok())
                    .ok_or_else(|| "invalid maze height".to_string())?;
                let open = parts.next().map_or(true, |p| p == "1" || p == "true");
                maze_opt = Some(MazeOptions {
                    width: w,
                    height: h,
                    open_dead_ends: open,
                });
            } else if let Some(v) = line.strip_prefix("rule=") {
                rule_override = match v.trim() {
                    "classic" | "classic4399" => Some(RuleProfile::Classic4399),
                    "arena" | "arena_balanced" => Some(RuleProfile::ArenaBalanced),
                    _ => return Err(format!("unknown rule: {v}")),
                };
            } else if let Some(v) = line.strip_prefix("ff=") {
                ff_override = match v.trim() {
                    "full" => Some(FriendlyFirePolicy::Full),
                    "self" | "self_only" => Some(FriendlyFirePolicy::SelfOnly),
                    "off" => Some(FriendlyFirePolicy::Off),
                    _ => return Err(format!("unknown ff policy: {v}")),
                };
            } else if let Some(v) = line.strip_prefix("lives=") {
                let parsed: u8 = v.trim().parse().map_err(|_| format!("invalid lives: {v}"))?;
                lives_override = Some(parsed.clamp(1, 5));
            } else if let Some(v) = line.strip_prefix("symmetry=") {
                symmetry_override = Some(match v.trim().to_ascii_lowercase().as_str() {
                    "none" | "0" | "off" => MazeSymmetry::None,
                    "mirror_x" | "mirrorx" | "mirror" | "1" => MazeSymmetry::MirrorX,
                    "point180" | "point_180" | "180" | "2" => MazeSymmetry::Point180,
                    _ => return Err(format!("unknown symmetry: {v}")),
                });
            } else if let Some(v) = line.strip_prefix("airdrop=") {
                airdrop_override = Some(match v.trim().to_ascii_lowercase().as_str() {
                    "1" | "true" | "on" | "yes" => true,
                    "0" | "false" | "off" | "no" => false,
                    _ => return Err(format!("invalid airdrop flag: {v}")),
                });
            } else if let Some(v) = line.strip_prefix("storm=") {
                let trimmed = v.trim().to_ascii_lowercase();
                storm_override = Some(if matches!(trimmed.as_str(), "" | "none" | "off" | "0") {
                    None
                } else {
                    let t: u32 = trimmed
                        .parse()
                        .map_err(|_| format!("invalid storm start tick: {v}"))?;
                    (t > 0).then_some(t)
                });
            } else if let Some(v) = line.strip_prefix("mine_limit=") {
                let trimmed = v.trim().to_ascii_lowercase();
                mine_limit_override =
                    Some(if matches!(trimmed.as_str(), "" | "none" | "off" | "0") {
                        None
                    } else {
                        let n: u8 = trimmed
                            .parse()
                            .map_err(|_| format!("invalid mine_limit: {v}"))?;
                        (n > 0).then_some(n)
                    });
            } else if let Some(v) = line.strip_prefix("mine_ttl=") {
                let trimmed = v.trim().to_ascii_lowercase();
                mine_ttl_override =
                    Some(if matches!(trimmed.as_str(), "" | "none" | "off" | "0") {
                        None
                    } else {
                        let t: u32 = trimmed
                            .parse()
                            .map_err(|_| format!("invalid mine_ttl: {v}"))?;
                        (t > 0).then_some(t)
                    });
            } else if let Some(v) = line
                .strip_prefix("bots=")
                .or_else(|| line.strip_prefix("names="))
            {
                if !v.is_empty() {
                    names = v.split(',').map(|s| s.trim().to_string()).collect();
                }
            } else if let Some(v) = line.strip_prefix("teams=") {
                teams = v
                    .split(',')
                    .map(|part| match part.trim().parse::<u8>() {
                        Ok(t) if (1..=4).contains(&t) => Some(t),
                        _ => None,
                    })
                    .collect();
            } else if let Some(v) = line.strip_prefix("pings=") {
                for item in v.split(';').filter(|s| !s.is_empty()) {
                    let parts: Vec<&str> = item.split(':').collect();
                    if parts.len() < 8 {
                        continue;
                    }
                    let Ok(frame_index) = parts[0].parse::<usize>() else {
                        continue;
                    };
                    let Ok(sender) = parts[1].parse::<TankId>() else {
                        continue;
                    };
                    let Ok(team) = parts[2].parse::<u8>() else {
                        continue;
                    };
                    let target = parts[4]
                        .parse::<isize>()
                        .ok()
                        .and_then(|val| (val >= 0).then_some(val as TankId));
                    let Some(kind) = parse_ping_kind(parts[3], target) else {
                        continue;
                    };
                    let (Ok(x), Ok(y)) = (parts[5].parse::<f64>(), parts[6].parse::<f64>()) else {
                        continue;
                    };
                    let Ok(tick) = parts[7].parse::<u64>() else {
                        continue;
                    };
                    pings.push(ReplayPingEvent {
                        frame_index,
                        ping: TeamPing {
                            sender,
                            team,
                            tick,
                            kind,
                            position: Point::new(x, y),
                        },
                    });
                }
            } else if let Some(hex) = line.strip_prefix("hex=") {
                decode_hex_into(hex, &mut frames)?;
            } else if let Some(rest) = line.strip_prefix("R ") {
                // Support optional round-seed marker `R <round> <seed>`
                let mut parts = rest.split_whitespace();
                let _round_num = parts.next();
                if let Some(s) = parts.next() {
                    if seed == 0 {
                        if let Ok(parsed) = s.parse::<u64>() {
                            seed = parsed;
                            saw_header = true;
                        }
                    }
                }
            } else if saw_header && line.bytes().all(|b| b.is_ascii_hexdigit()) {
                // Support per-tick raw hex lines if present
                decode_hex_into(line, &mut frames)?;
            }
        }

        if !saw_header {
            return Err("missing TTREP_V1 header or seed/tanks fields".to_string());
        }
        if tank_count == 0 {
            tank_count = names.len().max(2);
        }
        if tank_count > MAX_TANKS {
            return Err(format!("invalid tank count: {tank_count}"));
        }

        if names.len() < tank_count {
            for slot in names.len()..tank_count {
                names.push(format!("Tank-{}", slot + 1));
            }
        } else {
            names.truncate(tank_count);
        }
        teams.resize(tank_count, None);

        let maze = maze_opt.unwrap_or_else(|| MazeOptions::for_arena(tank_count));
        let mut battle_opts = BattleOptions::arena(tank_count);
        if let Some(rule) = rule_override {
            battle_opts.rule_profile = rule;
        }
        if let Some(ff) = ff_override {
            battle_opts.friendly_fire = ff;
        }
        if let Some(lives) = lives_override {
            battle_opts.lives_per_tank = lives;
        }
        if let Some(sym) = symmetry_override {
            battle_opts.symmetry = sym;
        }
        if let Some(airdrop) = airdrop_override {
            battle_opts.airdrop_enabled = airdrop;
        }
        if let Some(storm) = storm_override {
            battle_opts.storm_start_tick = storm;
        }
        if let Some(limit) = mine_limit_override {
            battle_opts.mine_limit_per_tank = limit;
        }
        if let Some(ttl) = mine_ttl_override {
            battle_opts.mine_ttl_ticks = ttl;
        }
        for (slot, team) in teams.iter().take(battle_opts.teams.len()).enumerate() {
            battle_opts.teams[slot] = *team;
        }

        let initial_battle =
            Battle::new_random_round_with_options(tank_count, battle_opts, Some(maze), seed)
                .map_err(|e| format!("replay battle init failed: {e}"))?;

        let total = frames.len().checked_div(tank_count).unwrap_or(0);
        let mut checkpoints = Vec::with_capacity(total / CHECKPOINT_STRIDE + 1);
        checkpoints.push((0, initial_battle.clone()));

        let mut scan_battle = initial_battle.clone();
        let mut kill_ticks = Vec::new();
        let mut hits_buf: Vec<Hit> = Vec::new();
        let mut inputs_buf = vec![TankInput::default(); tank_count];

        for frame_idx in 0..total {
            let start = frame_idx * tank_count;
            for (slot, &b) in frames[start..start + tank_count].iter().enumerate() {
                inputs_buf[slot] = decode_input_byte(b);
            }
            scan_battle
                .step_into(&inputs_buf, &mut hits_buf)
                .map_err(|e| format!("replay scan failed at tick {frame_idx}: {e}"))?;
            if !hits_buf.is_empty() {
                kill_ticks.push(frame_idx + 1);
            }
            let next_idx = frame_idx + 1;
            if next_idx % CHECKPOINT_STRIDE == 0 && next_idx < total {
                checkpoints.push((next_idx, scan_battle.clone()));
            }
        }

        let snap_buf = initial_battle.snapshot();
        Ok(Self {
            tank_count,
            names,
            teams,
            pings,
            frames,
            checkpoints,
            kill_ticks,
            cursor: 0,
            battle: initial_battle,
            ping_board: TeamPingBoard::new(),
            snap_buf,
            hits_buf: Vec::new(),
        })
    }

    pub fn total_ticks(&self) -> usize {
        self.frames.len().checked_div(self.tank_count).unwrap_or(0)
    }

    pub fn current_tick(&self) -> usize {
        self.cursor
    }

    pub fn battle(&self) -> &Battle {
        &self.battle
    }

    /// Clones the current battle state via deterministic binary state serialization
    /// along with tank names and active pings for live endgame takeover.
    pub fn clone_takeover_state(
        &self,
        human_slot: usize,
    ) -> Result<(Battle, Vec<String>, TeamPingBoard), String> {
        let count = self.battle.tanks().len();
        if human_slot >= count {
            return Err(format!("invalid takeover slot: {human_slot}"));
        }
        if !self.battle.tanks()[human_slot].is_alive() {
            return Err(format!("tank {human_slot} is eliminated at current frame"));
        }
        let state_bytes = self.battle.to_state_bytes();
        let cloned = Battle::from_state_bytes(&state_bytes)
            .map_err(|e| format!("replay takeover state clone failed: {e}"))?;
        let mut board = TeamPingBoard::new();
        board.sync(cloned.round_number(), cloned.tick());
        for &p in self.ping_board.all() {
            board.push(p);
        }
        Ok((cloned, self.names.clone(), board))
    }

    fn tick_inputs_into(&self, frame_idx: usize, out: &mut [TankInput]) -> bool {
        let Some(start) = frame_idx.checked_mul(self.tank_count) else {
            return false;
        };
        let Some(end) = start.checked_add(self.tank_count) else {
            return false;
        };
        let Some(slice) = self.frames.get(start..end) else {
            return false;
        };
        for (dst, &b) in out.iter_mut().zip(slice) {
            *dst = decode_input_byte(b);
        }
        true
    }

    pub fn step(&mut self) -> Result<usize, String> {
        let total = self.total_ticks();
        if self.cursor >= total {
            return Ok(self.cursor);
        }
        let mut inputs = vec![TankInput::default(); self.tank_count];
        if !self.tick_inputs_into(self.cursor, &mut inputs) {
            return Ok(self.cursor);
        }
        self.ping_board
            .sync(self.battle.round_number(), self.battle.tick());
        for ev in &self.pings {
            if ev.frame_index == self.cursor {
                self.ping_board.push(ev.ping);
            }
        }
        self.battle
            .step_into(&inputs, &mut self.hits_buf)
            .map_err(|e| format!("replay step failed: {e}"))?;
        self.cursor += 1;
        Ok(self.cursor)
    }

    pub fn seek(&mut self, target_tick: usize) -> Result<usize, String> {
        let target = target_tick.min(self.total_ticks());
        let cp_idx = self
            .checkpoints
            .partition_point(|(f, _)| *f <= target)
            .saturating_sub(1);
        let (start_frame, cp_battle) = &self.checkpoints[cp_idx];
        self.battle = cp_battle.clone();

        let mut inputs = vec![TankInput::default(); self.tank_count];
        for f in *start_frame..target {
            if self.tick_inputs_into(f, &mut inputs) {
                self.battle
                    .step_into(&inputs, &mut self.hits_buf)
                    .map_err(|e| format!("replay seek failed at frame {f}: {e}"))?;
            }
        }
        self.cursor = target;

        // Rebuild active TeamPingBoard around the seeked frame
        self.ping_board = TeamPingBoard::new();
        self.ping_board
            .sync(self.battle.round_number(), self.battle.tick());
        let ping_start = target.saturating_sub(500);
        for ev in &self.pings {
            if ev.frame_index >= ping_start
                && ev.frame_index <= target
                && ev.ping.tick <= self.battle.tick()
            {
                self.ping_board.push(ev.ping);
            }
        }
        self.ping_board
            .sync(self.battle.round_number(), self.battle.tick());

        Ok(self.cursor)
    }

    pub fn info_json(&self) -> Vec<u8> {
        let mut w = JsonWriter::with_capacity(512);
        w.ch('{');
        w.key("total_ticks");
        w.usize(self.total_ticks());
        w.comma();
        w.key("current_tick");
        w.usize(self.cursor);
        w.comma();
        w.key("tank_count");
        w.usize(self.tank_count);
        w.comma();
        w.key("names");
        w.ch('[');
        for (i, n) in self.names.iter().enumerate() {
            if i > 0 {
                w.comma();
            }
            w.str(n);
        }
        w.ch(']');
        w.comma();
        w.key("teams");
        w.ch('[');
        for (i, &t) in self.teams.iter().enumerate() {
            if i > 0 {
                w.comma();
            }
            w.opt_u8(t);
        }
        w.ch(']');
        w.comma();
        w.key("kill_ticks");
        w.ch('[');
        for (i, &kt) in self.kill_ticks.iter().enumerate() {
            if i > 0 {
                w.comma();
            }
            w.usize(kt);
        }
        w.ch(']');
        w.ch('}');
        w.into_bytes()
    }

    pub fn render_snapshot_json(&mut self) -> Vec<u8> {
        self.ping_board
            .sync(self.battle.round_number(), self.battle.tick());
        self.battle.snapshot_into(&mut self.snap_buf);
        let checksum = self.snap_buf.state_checksum();
        serialize_render_snapshot(
            &self.snap_buf,
            None,
            self.ping_board.all(),
            self.battle.scores(),
            self.battle.teams(),
            &self.names,
            checksum,
        )
    }
}
