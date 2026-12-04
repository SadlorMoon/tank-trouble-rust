//! 25 Hz 对战状态。每次成功的步进提交一个 tick。

use std::fmt;

use crate::bullet::Bullet;
use crate::config::{
    BattleOptions, BattleSettings, CrateSettings, FriendlyFirePolicy, MazeOptions, MazeSymmetry,
    RuleProfile, MAX_TANKS,
};
use crate::crate_pickup::{AirdropSystem, CrateSystem};
use crate::equipment::{Equipment, EquipmentKind};
use crate::maze::{Cell, Maze, MazeError};
use crate::rng::{GameRng, SplitMix64};
use crate::snapshot::RenderSnapshot;
use crate::special::SpecialWeapons;
use crate::tank::{SkidEffects, SkidParticle, Tank, TankId, TankInput, TankPose};
use crate::weapon::WeaponKind;
use crate::Point;

/// 单坦克回合自开局到冻结的可操作帧数。
pub const AFTERMATH_TICKS: u16 = 125;
pub const FROZEN_TICKS: u16 = 50;
pub const RESET_TICKS: u16 = 5;
pub const END_COUNTDOWN_TICKS: u16 = AFTERMATH_TICKS + FROZEN_TICKS;
const KILL_END_COUNTDOWN_TICKS: u16 = 125;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RoundPhase {
    #[default]
    Playing,
    Aftermath {
        ticks_left: u16,
    },
    Frozen {
        ticks_left: u16,
    },
    Reset {
        ticks_left: u16,
    },
}

impl RoundPhase {
    pub const fn end_countdown(self) -> u16 {
        match self {
            Self::Playing => END_COUNTDOWN_TICKS,
            Self::Aftermath { ticks_left } => ticks_left.saturating_add(FROZEN_TICKS),
            Self::Frozen { ticks_left } => ticks_left,
            Self::Reset { .. } => 0,
        }
    }

    pub const fn frozen(self) -> bool {
        matches!(self, Self::Frozen { .. } | Self::Reset { .. })
    }

    pub const fn reset_countdown(self) -> u16 {
        match self {
            Self::Reset { ticks_left } => ticks_left,
            _ => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BattleError {
    InvalidSpawn { tank: TankId },
    InputCount { expected: usize, actual: usize },
    InvalidTankCount { count: usize },
    SpawnAreaTooSmall,
    Maze(MazeError),
}

impl fmt::Display for BattleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSpawn { tank } => {
                write!(formatter, "坦克 {tank} 的出生位姿无效或与墙重叠")
            }
            Self::InputCount { expected, actual } => write!(
                formatter,
                "每 tick 必须提交 {expected} 份输入，实际收到 {actual} 份"
            ),
            Self::InvalidTankCount { count } => {
                write!(formatter, "对战需要 1 到 {MAX_TANKS} 辆坦克，实际收到 {count} 辆")
            }
            Self::SpawnAreaTooSmall => write!(formatter, "连通出生区域至少需要每辆坦克对应两格"),
            Self::Maze(error) => fmt::Display::fmt(error, formatter),
        }
    }
}

impl std::error::Error for BattleError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Maze(error) => Some(error),
            _ => None,
        }
    }
}

impl From<MazeError> for BattleError {
    fn from(error: MazeError) -> Self {
        Self::Maze(error)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub owner: TankId,
    pub victim: TankId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TickReport {
    pub tick: u64,
    /// 本 tick 的击毁处理顺序为普通弹、激光、其他弹体，各类按创建顺序。
    pub hits: Vec<Hit>,
}

/// 缩圈毒雾（StormZone）实时状态快照；未开启缩圈时为 `None`。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StormSnapshot {
    pub center: Point,
    pub radius: f64,
    pub max_radius: f64,
    pub active: bool,
    pub ticks_until_start: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Battle {
    maze: Maze,
    settings: BattleSettings,
    rule_profile: RuleProfile,
    friendly_fire: FriendlyFirePolicy,
    round_timeout_ticks: Option<u32>,
    round_ticks: u32,
    teams: [Option<u8>; MAX_TANKS],
    lives_per_tank: u8,
    symmetry: MazeSymmetry,
    storm_start_tick: Option<u32>,
    mine_limit_per_tank: Option<u8>,
    mine_ttl_ticks: Option<u32>,
    tick: u64,
    round_number: u64,
    phase: RoundPhase,
    scores: [u64; MAX_TANKS],
    fixed_maze: Option<MazeOptions>,
    rng: SplitMix64,
    tanks: Vec<Tank>,
    bullets: Vec<Bullet>,
    skid_particles: Vec<SkidParticle>,
    pub(crate) crates: CrateSystem,
    pub(crate) airdrops: AirdropSystem,
    pub(crate) special: SpecialWeapons,
}

impl Battle {
    /// 导出完整确定性二进制战场状态快照（含迷宫、RNG 状态、全部实体、武器、计时器与比分），
    /// 供远程联机断线重连、中途观战与校验失步自愈使用。
    pub fn to_state_bytes(&self) -> Vec<u8> {
        use crate::state_codec::{BinWriter, STATE_MAGIC, STATE_VERSION};
        let Self {
            maze,
            settings,
            rule_profile,
            friendly_fire,
            round_timeout_ticks,
            round_ticks,
            teams,
            lives_per_tank,
            symmetry,
            storm_start_tick,
            mine_limit_per_tank,
            mine_ttl_ticks,
            tick,
            round_number,
            phase,
            scores,
            fixed_maze,
            rng,
            tanks,
            bullets,
            skid_particles,
            crates,
            airdrops,
            special,
        } = self;
        let mut w = BinWriter::with_capacity(1024);
        w.write_bytes(&STATE_MAGIC);
        w.write_u8(STATE_VERSION);
        maze.encode_state(&mut w);
        w.write_battle_settings(*settings);
        w.write_rule_profile(*rule_profile);
        w.write_friendly_fire(*friendly_fire);
        w.write_bool(round_timeout_ticks.is_some());
        if let Some(t) = *round_timeout_ticks {
            w.write_u32(t);
        }
        w.write_u32(*round_ticks);
        w.write_u8(tanks.len() as u8);
        for &team in teams.iter().take(tanks.len()) {
            w.write_u8(team.unwrap_or(u8::MAX));
        }
        w.write_u64(*tick);
        w.write_u64(*round_number);
        w.write_round_phase(*phase);
        for &score in scores.iter().take(tanks.len()) {
            w.write_u64(score);
        }
        w.write_bool(fixed_maze.is_some());
        if let Some(m) = *fixed_maze {
            w.write_maze_options(m);
        }
        w.write_u64(rng.state());
        for tank in tanks {
            tank.encode_state(&mut w);
        }
        w.write_u32(bullets.len() as u32);
        for bullet in bullets {
            bullet.encode_state(&mut w);
        }
        w.write_u32(skid_particles.len() as u32);
        for skid in skid_particles {
            skid.encode_state(&mut w);
        }
        crates.encode_state(&mut w);
        airdrops.encode_state(&mut w);
        w.write_u8(*lives_per_tank);
        w.write_maze_symmetry(*symmetry);
        w.write_bool(storm_start_tick.is_some());
        if let Some(t) = *storm_start_tick {
            w.write_u32(t);
        }
        w.write_bool(mine_limit_per_tank.is_some());
        if let Some(m) = *mine_limit_per_tank {
            w.write_u8(m);
        }
        w.write_bool(mine_ttl_ticks.is_some());
        if let Some(t) = *mine_ttl_ticks {
            w.write_u32(t);
        }
        special.encode_state(&mut w);
        w.into_bytes()
    }

    /// 从 `Battle::to_state_bytes` 导出的二进制字节流比特级精确还原完整战场状态。
    pub fn from_state_bytes(bytes: &[u8]) -> Result<Self, String> {
        use crate::state_codec::{BinReader, STATE_MAGIC, STATE_VERSION};
        let mut r = BinReader::new(bytes);
        if r.read_exact::<4>()? != STATE_MAGIC {
            return Err("无效战场状态快照魔数".to_string());
        }
        let ver = r.read_u8()?;
        if ver != STATE_VERSION {
            return Err(format!("不支持的状态快照版本: {ver}"));
        }
        let maze = Maze::decode_state(&mut r)?;
        let settings = r.read_battle_settings()?;
        let rule_profile = r.read_rule_profile()?;
        let friendly_fire = r.read_friendly_fire()?;
        let round_timeout_ticks = if r.read_bool()? {
            Some(r.read_u32()?)
        } else {
            None
        };
        let round_ticks = r.read_u32()?;
        let tank_count = usize::from(r.read_u8()?);
        if tank_count == 0 || tank_count > MAX_TANKS {
            return Err(format!("状态快照坦克数量无效: {tank_count}"));
        }
        let mut teams = [None; MAX_TANKS];
        for slot in teams.iter_mut().take(tank_count) {
            let t = r.read_u8()?;
            *slot = (t != u8::MAX).then_some(t);
        }
        let tick = r.read_u64()?;
        let round_number = r.read_u64()?;
        let phase = r.read_round_phase()?;
        let mut scores = [0u64; MAX_TANKS];
        for slot in scores.iter_mut().take(tank_count) {
            *slot = r.read_u64()?;
        }
        let fixed_maze = if r.read_bool()? {
            Some(r.read_maze_options()?)
        } else {
            None
        };
        let rng = SplitMix64::new(r.read_u64()?);
        let mut tanks = Vec::with_capacity(tank_count);
        for _ in 0..tank_count {
            tanks.push(Tank::decode_state(&mut r)?);
        }
        let b_len = r.read_len(512)?;
        let mut bullets = Vec::with_capacity(b_len);
        for _ in 0..b_len {
            bullets.push(Bullet::decode_state(&mut r)?);
        }
        let s_len = r.read_len(4096)?;
        let mut skid_particles = Vec::with_capacity(s_len);
        for _ in 0..s_len {
            skid_particles.push(SkidParticle::decode_state(&mut r)?);
        }
        let crates = CrateSystem::decode_state(&mut r)?;
        let airdrops = AirdropSystem::decode_state(&mut r)?;
        let lives_per_tank = r.read_u8()?.clamp(1, 5);
        let symmetry = r.read_maze_symmetry()?;
        let storm_start_tick = if r.read_bool()? {
            Some(r.read_u32()?)
        } else {
            None
        };
        let mine_limit_per_tank = if r.read_bool()? {
            Some(r.read_u8()?)
        } else {
            None
        };
        let mine_ttl_ticks = if r.read_bool()? {
            Some(r.read_u32()?)
        } else {
            None
        };
        let special = SpecialWeapons::decode_state(&mut r, &maze, &tanks)?;
        Ok(Self {
            maze,
            settings,
            rule_profile,
            friendly_fire,
            round_timeout_ticks,
            round_ticks,
            teams,
            lives_per_tank,
            symmetry,
            storm_start_tick,
            mine_limit_per_tank,
            mine_ttl_ticks,
            tick,
            round_number,
            phase,
            scores,
            fixed_maze,
            rng,
            tanks,
            bullets,
            skid_particles,
            crates,
            airdrops,
            special,
        })
    }

    /// 出生位置必须在迷宫内，位姿为有限数值，并且坦克轮廓不与墙相交。
    pub fn new(
        maze: Maze,
        settings: BattleSettings,
        spawns: &[TankPose],
    ) -> Result<Self, BattleError> {
        Self::new_with_options(maze, settings.with_crates(CrateSettings::default()), spawns)
    }

    /// 固定出生点及迷宫，使用指定的对战与道具箱规则。
    pub fn new_with_options(
        maze: Maze,
        options: BattleOptions,
        spawns: &[TankPose],
    ) -> Result<Self, BattleError> {
        Self::from_round(maze, options, spawns, None, SplitMix64::new(0))
    }

    /// 用给定种子生成初局。提供选项时，每次重开都沿用给定网格尺寸。
    pub fn new_random_round(
        tank_count: usize,
        settings: BattleSettings,
        fixed_maze: Option<MazeOptions>,
        seed: u64,
    ) -> Result<Self, BattleError> {
        Self::new_random_round_with_options(
            tank_count,
            settings.with_crates(CrateSettings::default()),
            fixed_maze,
            seed,
        )
    }

    /// 随机生成迷宫和出生点，坦克以普通炮出生。箱子规则随对战保留。
    pub fn new_random_round_with_options(
        tank_count: usize,
        options: BattleOptions,
        fixed_maze: Option<MazeOptions>,
        seed: u64,
    ) -> Result<Self, BattleError> {
        let mut rng = SplitMix64::new(seed);
        let (maze, spawns) = Self::generate_round_with_symmetry(
            tank_count,
            fixed_maze,
            options.symmetry,
            &options.teams,
            &mut rng,
        )?;
        Self::from_round(maze, options, &spawns, fixed_maze, rng)
    }

    fn from_round(
        maze: Maze,
        options: BattleOptions,
        spawns: &[TankPose],
        fixed_maze: Option<MazeOptions>,
        mut rng: SplitMix64,
    ) -> Result<Self, BattleError> {
        let lives_per_tank = options.lives_per_tank.clamp(1, 5);
        let mut tanks = Self::spawn_tanks(&maze, spawns)?;
        for tank in &mut tanks {
            tank.lives = lives_per_tank;
        }
        let crates = CrateSystem::new(&maze, &tanks, options.crates, &mut rng);
        let airdrops = AirdropSystem::new(options.airdrop_enabled);
        let special = SpecialWeapons::new(tanks.len());
        Ok(Self {
            maze,
            settings: options.battle,
            rule_profile: options.rule_profile,
            friendly_fire: options.friendly_fire,
            round_timeout_ticks: options.round_timeout_ticks,
            round_ticks: 0,
            teams: options.teams,
            lives_per_tank,
            symmetry: options.symmetry,
            storm_start_tick: options.storm_start_tick,
            mine_limit_per_tank: options.mine_limit_per_tank,
            mine_ttl_ticks: options.mine_ttl_ticks,
            tick: 0,
            round_number: 1,
            phase: Self::initial_phase(tanks.len()),
            scores: [0; MAX_TANKS],
            fixed_maze,
            rng,
            tanks,
            bullets: Vec::new(),
            skid_particles: Vec::new(),
            crates,
            airdrops,
            special,
        })
    }

    fn initial_phase(tank_count: usize) -> RoundPhase {
        if tank_count == 1 {
            RoundPhase::Aftermath {
                ticks_left: AFTERMATH_TICKS,
            }
        } else {
            RoundPhase::Playing
        }
    }

    fn validate_tank_count(count: usize) -> Result<(), BattleError> {
        if (1..=MAX_TANKS).contains(&count) {
            Ok(())
        } else {
            Err(BattleError::InvalidTankCount { count })
        }
    }

    fn spawn_tanks(maze: &Maze, spawns: &[TankPose]) -> Result<Vec<Tank>, BattleError> {
        Self::validate_tank_count(spawns.len())?;
        let mut tanks = Vec::with_capacity(spawns.len());
        let (width, height) = maze.dimensions();
        let scale = maze.scale();
        for (id, &pose) in spawns.iter().enumerate() {
            let position = pose.position;
            if !(0.0..f64::from(width) * scale).contains(&position.x)
                || !(0.0..f64::from(height) * scale).contains(&position.y)
                || !pose.angle_deg.is_finite()
            {
                return Err(BattleError::InvalidSpawn { tank: id });
            }
            let tank = Tank::new(id, pose, scale);
            if tank.is_blocked(maze) {
                return Err(BattleError::InvalidSpawn { tank: id });
            }
            tanks.push(tank);
        }
        Ok(tanks)
    }

    fn generate_round_with_symmetry(
        tank_count: usize,
        fixed_maze: Option<MazeOptions>,
        symmetry: MazeSymmetry,
        teams: &[Option<u8>; MAX_TANKS],
        rng: &mut SplitMix64,
    ) -> Result<(Maze, Vec<TankPose>), BattleError> {
        if symmetry == MazeSymmetry::None {
            return Self::generate_round(tank_count, fixed_maze, rng);
        }
        Self::validate_tank_count(tank_count)?;
        let options = fixed_maze.unwrap_or_else(|| MazeOptions::for_arena(tank_count));
        let cell_count = u64::from(options.width) * u64::from(options.height);
        if cell_count < 2 * tank_count as u64 {
            return Err(BattleError::SpawnAreaTooSmall);
        }
        let maze = Maze::generate_symmetric(options, symmetry, rng)?;
        let (w, h) = maze.dimensions();
        let half_w = w.div_ceil(2);
        let mirror_cell = |c: Cell| match symmetry {
            MazeSymmetry::None => c,
            MazeSymmetry::MirrorX => Cell::new(w - 1 - c.x, c.y),
            MazeSymmetry::Point180 => Cell::new(w - 1 - c.x, h - 1 - c.y),
        };
        let mut left_cells: Vec<Cell> = (0..h)
            .flat_map(|y| (0..half_w).map(move |x| Cell::new(x, y)))
            .collect();
        let mut right_cells: Vec<Cell> = (0..h)
            .flat_map(|y| (w - half_w..w).map(move |x| Cell::new(x, y)))
            .collect();
        let has_teams = teams.iter().take(tank_count).any(Option::is_some);
        let mut used = vec![false; (w * h) as usize];
        let mut spawns = Vec::with_capacity(tank_count);
        let first_team = if has_teams {
            teams.iter().take(tank_count).find_map(|t| *t)
        } else {
            None
        };
        let mut left_picked: Vec<(Cell, f64)> = Vec::new();
        let mut right_mirror_cursor = 0usize;
        for id in 0..tank_count {
            let on_left = if has_teams {
                teams[id] == first_team
            } else {
                id < tank_count.div_ceil(2)
            };
            let (cell, angle) = if on_left {
                let mut chosen = None;
                while !left_cells.is_empty() {
                    let idx = rng.rand_int(left_cells.len() as u32) as usize;
                    let c = left_cells.swap_remove(idx);
                    if !used[(c.y * w + c.x) as usize] {
                        chosen = Some(c);
                        break;
                    }
                }
                let c = chosen.unwrap_or_else(|| {
                    (0..w * h)
                        .find(|&k| !used[k as usize])
                        .map(|k| Cell::new(k % w, k / w))
                        .unwrap_or(Cell::new(0, 0))
                });
                let ang = 90.0 + (rng.rand_01() - 0.5) * 60.0;
                left_picked.push((c, ang));
                (c, ang)
            } else {
                let mut chosen = None;
                while right_mirror_cursor < left_picked.len() {
                    let (lc, lang) = left_picked[right_mirror_cursor];
                    right_mirror_cursor += 1;
                    let mc = mirror_cell(lc);
                    if !used[(mc.y * w + mc.x) as usize] {
                        let mang = match symmetry {
                            MazeSymmetry::MirrorX => (360.0 - lang).rem_euclid(360.0),
                            MazeSymmetry::Point180 => (lang + 180.0).rem_euclid(360.0),
                            MazeSymmetry::None => lang,
                        };
                        chosen = Some((mc, mang));
                        break;
                    }
                }
                chosen.unwrap_or_else(|| {
                    let mut fallback = Cell::new(w - 1, h - 1);
                    while !right_cells.is_empty() {
                        let idx = rng.rand_int(right_cells.len() as u32) as usize;
                        let c = right_cells.swap_remove(idx);
                        if !used[(c.y * w + c.x) as usize] {
                            fallback = c;
                            break;
                        }
                    }
                    (fallback, 270.0)
                })
            };
            used[(cell.y * w + cell.x) as usize] = true;
            let pos = maze.cell_center(cell).expect("对称出生格有效");
            spawns.push(TankPose::new(pos, angle));
        }
        Ok((maze, spawns))
    }

    fn generate_round(
        tank_count: usize,
        fixed_maze: Option<MazeOptions>,
        rng: &mut SplitMix64,
    ) -> Result<(Maze, Vec<TankPose>), BattleError> {
        Self::validate_tank_count(tank_count)?;
        let options = fixed_maze.unwrap_or_else(|| MazeOptions {
            width: 4 + rng.rand_int(9),
            height: 4 + rng.rand_int(7),
            ..MazeOptions::default()
        });
        let cell_count = u64::from(options.width) * u64::from(options.height);
        if cell_count < 2 * tank_count as u64 {
            return Err(BattleError::SpawnAreaTooSmall);
        }
        if cell_count > u64::from(u32::MAX) {
            return Err(BattleError::Maze(MazeError::GridTooLarge));
        }

        // 小固定网格可能完全分隔。逐迷宫检查连通区并限制重试次数。
        for _ in 0..128 {
            let maze = Maze::generate(options, rng)?;
            let first = rng.rand_int(cell_count as u32) as usize;
            let mut visited = vec![false; cell_count as usize];
            let width = options.width as usize;
            for index in (first..cell_count as usize).chain(0..first) {
                if visited[index] {
                    continue;
                }
                let cell = Cell::new((index % width) as u32, (index / width) as u32);
                let mut available = maze.reachable_from(cell);
                if available.len() < 2 * tank_count {
                    for cell in available {
                        visited[cell.x as usize + cell.y as usize * width] = true;
                    }
                    continue;
                }
                let mut spawns = Vec::with_capacity(tank_count);
                for _ in 0..tank_count {
                    let index = rng.rand_int(available.len() as u32) as usize;
                    let cell = available.swap_remove(index);
                    let position = maze.cell_center(cell).expect("连通分量中的格子必然有效");
                    spawns.push(TankPose::new(position, rng.rand_01() * 360.0));
                }
                return Ok((maze, spawns));
            }
        }
        Err(BattleError::SpawnAreaTooSmall)
    }

    /// 重开一个随机回合并保留比分。调用成功后仍处于当前逻辑 tick。
    pub fn restart_round(&mut self) -> Result<(), BattleError> {
        let mut rng = self.rng.clone();
        let (maze, spawns) = Self::generate_round_with_symmetry(
            self.tanks.len(),
            self.fixed_maze,
            self.symmetry,
            &self.teams,
            &mut rng,
        )?;
        let mut tanks = Self::spawn_tanks(&maze, &spawns)?;
        for tank in &mut tanks {
            tank.lives = self.lives_per_tank;
        }
        self.special = SpecialWeapons::new(tanks.len());
        self.crates.reset_round(&maze, &tanks);
        self.airdrops.reset_round();
        self.maze = maze;
        self.tanks = tanks;
        self.bullets.clear();
        self.skid_particles.clear();
        self.phase = Self::initial_phase(self.tanks.len());
        self.round_ticks = 0;
        self.round_number += 1;
        self.rng = rng;
        Ok(())
    }

    pub const fn tick(&self) -> u64 {
        self.tick
    }

    pub const fn rule_profile(&self) -> RuleProfile {
        self.rule_profile
    }
    pub const fn friendly_fire(&self) -> FriendlyFirePolicy {
        self.friendly_fire
    }
    pub const fn round_number(&self) -> u64 {
        self.round_number
    }

    pub const fn phase(&self) -> RoundPhase {
        self.phase
    }

    pub fn scores(&self) -> &[u64] {
        &self.scores[..self.tanks.len()]
    }

    pub fn teams(&self) -> &[Option<u8>] {
        &self.teams
    }

    pub const fn lives_per_tank(&self) -> u8 {
        self.lives_per_tank
    }

    pub const fn symmetry(&self) -> MazeSymmetry {
        self.symmetry
    }

    /// 返回当前缩圈毒雾快照（关闭缩圈时为 `None`）。
    pub fn storm_snapshot(&self) -> Option<StormSnapshot> {
        let start = self.storm_start_tick?;
        let (w, h) = self.maze.dimensions();
        let scale = self.maze.scale();
        let center = Point::new(f64::from(w) * scale * 0.5, f64::from(h) * scale * 0.5);
        let max_radius = crate::det_math::hypot(center.x, center.y) + scale * 0.25;
        let min_radius = scale * 1.1;
        if self.round_ticks < start {
            Some(StormSnapshot {
                center,
                radius: max_radius,
                max_radius,
                active: false,
                ticks_until_start: start - self.round_ticks,
            })
        } else {
            let elapsed = self.round_ticks - start;
            let shrink_span = 500.0;
            let t = (f64::from(elapsed) / shrink_span).clamp(0.0, 1.0);
            let radius = max_radius + (min_radius - max_radius) * t;
            Some(StormSnapshot {
                center,
                radius,
                max_radius,
                active: true,
                ticks_until_start: 0,
            })
        }
    }

    pub const fn maze(&self) -> &Maze {
        &self.maze
    }

    pub fn tanks(&self) -> &[Tank] {
        &self.tanks
    }

    pub fn bullets(&self) -> &[Bullet] {
        &self.bullets
    }

    pub fn crate_settings(&self) -> CrateSettings {
        self.crates.settings()
    }

    pub(crate) fn bullet_limit(&self) -> usize {
        self.settings.bullet_limit()
    }

    /// 设置之后生成的箱子奖池。过滤普通弹，合并重复项，按固定列表顺序均匀抽取。
    /// 空列表关闭奖池。已有箱子保持原奖品，筛选规则跨回合保留。
    pub fn set_enabled_specials(&mut self, weapons: &[WeaponKind]) {
        self.crates.set_enabled(weapons);
    }

    pub fn enabled_specials(&self) -> &[WeaponKind] {
        self.crates.enabled()
    }

    /// Immediately equips a living tank in the debug sandbox.
    pub fn debug_set_weapon(&mut self, id: TankId, weapon: WeaponKind) -> bool {
        let Some(tank) = self.tanks.get_mut(id).filter(|tank| tank.is_alive()) else {
            return false;
        };
        self.special.debug_cancel_weapon(id);
        if weapon != WeaponKind::Bullet && tank.equipment() == Some(EquipmentKind::ElToro) {
            tank.equipment = Equipment::None;
        }
        tank.set_weapon(weapon);
        true
    }

    /// Attempts one crate spawn without waiting for the regular spawn timer.
    pub fn debug_spawn_crate(&mut self) -> bool {
        self.crates
            .try_spawn(&self.maze, &self.tanks, &mut self.rng)
    }

    /// Equips a living tank for the current round. El Toro uses the primary fire input,
    /// so it can only be equipped while the tank holds the ordinary cannon.
    pub fn set_equipment(&mut self, id: TankId, kind: Option<EquipmentKind>) -> bool {
        let Some(tank) = self.tanks.get_mut(id) else {
            return false;
        };
        if !tank.is_alive()
            || (kind == Some(EquipmentKind::ElToro) && tank.weapon() != WeaponKind::Bullet)
        {
            return false;
        }
        if tank.equipment() != kind {
            tank.equipment = Equipment::new(kind);
        }
        true
    }

    /// Sets the persistent remote missile aim in maze-local logical coordinates.
    /// Passing None restores keyboard steering for this tank.
    pub fn set_remote_aim(&mut self, id: TankId, aim: Option<Point>) -> bool {
        self.special.set_remote_aim(id, aim)
    }

    pub fn snapshot(&self) -> RenderSnapshot {
        RenderSnapshot::capture_battle(self)
    }

    /// 复用已有 `RenderSnapshot` 缓冲刷新当前帧快照，避免稳态堆分配。
    pub fn snapshot_into(&self, snapshot: &mut RenderSnapshot) {
        snapshot.capture_battle_into(self);
    }

    /// 计算与 `self.snapshot().state_checksum()` 完全一致的 64 位 FNV-1a 状态校验和，
    /// 供联机同步失步检测与回放验真使用。
    pub fn state_checksum(&self) -> u64 {
        self.snapshot().state_checksum()
    }

    /// 输入按坦克 ID 排列。先移动和发射，再处理拾取、飞行物和新箱子。
    pub fn step(&mut self, inputs: &[TankInput]) -> Result<TickReport, BattleError> {
        let mut hits = Vec::new();
        let tick = self.step_into(inputs, &mut hits)?;
        Ok(TickReport { tick, hits })
    }

    /// 复用外部 `hits` 缓冲推进一个逻辑 tick，返回推进后的 tick 编号。
    pub fn step_into(
        &mut self,
        inputs: &[TankInput],
        hits: &mut Vec<Hit>,
    ) -> Result<u64, BattleError> {
        if inputs.len() != self.tanks.len() {
            return Err(BattleError::InputCount {
                expected: self.tanks.len(),
                actual: inputs.len(),
            });
        }
        hits.clear();
        if !self.phase.frozen() {
            self.step_simulation(inputs, hits);
        }
        self.advance_phase(!hits.is_empty())?;
        self.tick += 1;
        Ok(self.tick)
    }

    fn advance_phase(&mut self, tank_destroyed: bool) -> Result<(), BattleError> {
        let has_teams = self.teams.iter().any(Option::is_some);
        let is_3v3 = !has_teams && self.tanks.len() == 6 && self.rule_profile == RuleProfile::Classic4399;
        let red_alive = self
            .tanks
            .iter()
            .filter(|tank| tank.id() < 3 && tank.has_remaining_presence())
            .count();
        let blue_alive = self
            .tanks
            .iter()
            .filter(|tank| tank.id() >= 3 && tank.has_remaining_presence())
            .count();
        let faction_of = |id: usize| -> u16 {
            self.teams
                .get(id)
                .copied()
                .flatten()
                .map_or(1000 + id as u16, u16::from)
        };
        let mut surviving_factions = [0u16; MAX_TANKS];
        let mut surviving_count = 0usize;
        if has_teams {
            for tank in self.tanks.iter().filter(|t| t.has_remaining_presence()) {
                let f = faction_of(tank.id());
                if !surviving_factions[..surviving_count].contains(&f) {
                    surviving_factions[surviving_count] = f;
                    surviving_count += 1;
                }
            }
        }
        let round_ended = if has_teams {
            surviving_count <= 1
        } else if is_3v3 {
            red_alive == 0 || blue_alive == 0
        } else {
            self.tanks.iter().filter(|tank| tank.has_remaining_presence()).count() <= 1
        };
        self.phase = match self.phase {
            RoundPhase::Playing | RoundPhase::Aftermath { .. }
                if (self.phase == RoundPhase::Playing || tank_destroyed) && round_ended =>
            {
                // destroyTank resets endCount, then the main loop decrements it this frame.
                RoundPhase::Aftermath {
                    ticks_left: KILL_END_COUNTDOWN_TICKS - FROZEN_TICKS - 1,
                }
            }
            RoundPhase::Playing => {
                self.round_ticks = self.round_ticks.saturating_add(1);
                if self.round_timeout_ticks.map_or(false, |limit| self.round_ticks >= limit) {
                    RoundPhase::Aftermath { ticks_left: 1 }
                } else {
                    RoundPhase::Playing
                }
            }
            RoundPhase::Aftermath { ticks_left: 1 } => {
                if has_teams {
                    if surviving_count == 1 {
                        let win_f = surviving_factions[0];
                        for tank in &self.tanks {
                            if faction_of(tank.id()) == win_f {
                                self.scores[tank.id()] += 1;
                            }
                        }
                    }
                } else if is_3v3 {
                    if red_alive > 0 && blue_alive == 0 {
                        self.scores[0] += 1;
                    } else if blue_alive > 0 && red_alive == 0 {
                        self.scores[3] += 1;
                    }
                } else {
                    let mut survivors = self.tanks.iter().filter(|tank| tank.has_remaining_presence());
                    if let (Some(winner), None) = (survivors.next(), survivors.next()) {
                        self.scores[winner.id()] += 1;
                    }
                }
                RoundPhase::Frozen {
                    ticks_left: FROZEN_TICKS,
                }
            }
            RoundPhase::Aftermath { ticks_left } => RoundPhase::Aftermath {
                ticks_left: ticks_left - 1,
            },
            RoundPhase::Frozen { ticks_left: 1 } => {
                self.bullets.clear();
                self.skid_particles.clear();
                self.special = SpecialWeapons::new(self.tanks.len());
                self.crates.clear();
                self.airdrops.reset_round();
                // The cleanup frame also consumes the first reset tick.
                RoundPhase::Reset {
                    ticks_left: RESET_TICKS - 1,
                }
            }
            RoundPhase::Frozen { ticks_left } => RoundPhase::Frozen {
                ticks_left: ticks_left - 1,
            },
            RoundPhase::Reset { ticks_left: 1 } => return self.restart_round(),
            RoundPhase::Reset { ticks_left } => RoundPhase::Reset {
                ticks_left: ticks_left - 1,
            },
        };
        Ok(())
    }

    fn advance_respawns(&mut self) {
        if self.lives_per_tank <= 1 {
            return;
        }
        let (w, h) = self.maze.dimensions();
        let storm = self.storm_snapshot();
        let tank_count = self.tanks.len();
        for id in 0..tank_count {
            if self.tanks[id].is_alive() {
                self.tanks[id].tick_invuln();
                continue;
            }
            if self.tanks[id].respawn_delay == 0 {
                continue;
            }
            self.tanks[id].respawn_delay -= 1;
            if self.tanks[id].respawn_delay > 0 || self.tanks[id].lives == 0 {
                continue;
            }
            let origin = self
                .tanks
                .iter()
                .find(|t| t.is_alive())
                .and_then(|t| self.maze.cell_at(t.pose().position))
                .unwrap_or(Cell::new(w / 2, h / 2));
            let candidates = self.maze.reachable_from(origin);
            let my_team = self.teams.get(id).copied().flatten();
            let mut best_cell = origin;
            let mut best_score = f64::NEG_INFINITY;
            for cell in candidates {
                let Some(pos) = self.maze.cell_center(cell) else { continue };
                if let Some(s) = storm {
                    if s.active && crate::det_math::hypot(pos.x - s.center.x, pos.y - s.center.y) > s.radius * 0.9 {
                        continue;
                    }
                }
                let mut min_hostile_d = f64::INFINITY;
                let mut overlap = false;
                for other in &self.tanks {
                    if !other.is_alive() || other.id() == id {
                        continue;
                    }
                    let d = crate::det_math::hypot(
                        pos.x - other.pose().position.x,
                        pos.y - other.pose().position.y,
                    );
                    if d < self.maze.scale() * 0.75 {
                        overlap = true;
                        break;
                    }
                    let ot = self.teams.get(other.id()).copied().flatten();
                    let friendly = my_team.is_some() && my_team == ot;
                    if !friendly {
                        min_hostile_d = min_hostile_d.min(d);
                    }
                }
                if overlap {
                    continue;
                }
                if min_hostile_d > best_score {
                    best_score = min_hostile_d;
                    best_cell = cell;
                }
            }
            let pos = self.maze.cell_center(best_cell).unwrap_or(self.tanks[id].pose().position);
            let angle = self.rng.rand_01() * 360.0;
            self.tanks[id].respawn_at(TankPose::new(pos, angle));
        }
    }

    fn step_simulation(&mut self, inputs: &[TankInput], hits: &mut Vec<Hit>) {
        self.advance_respawns();
        // AS1 先取得本帧的 clip 列表。新建弹体立即可见，从下一帧才开始推进。
        let existing_bullets = self.bullets.len();
        let existing_specials = self.special.frame_start();
        let existing_particles = self.skid_particles.len();
        let mut skid_effects = SkidEffects {
            rng: &mut self.rng,
            particles: &mut self.skid_particles,
        };
        for (tank, &input) in self.tanks.iter_mut().zip(inputs) {
            if tank.is_alive()
                && !self.special.locks_control(tank)
                && !tank.equipment_locks_control()
            {
                tank.advance(
                    &self.maze,
                    input,
                    self.settings.use_smooth_collision,
                    &mut skid_effects,
                );
            }
        }
        self.special.sample_aimers(&self.maze, &self.tanks);
        for (tank, &input) in self.tanks.iter_mut().zip(inputs) {
            let pulled = input.fire && !tank.trigger_pressed;
            tank.trigger_pressed = input.fire;
            if pulled
                && tank.is_alive()
                && tank.weapon() == WeaponKind::Bullet
                && tank.equipment() != Some(EquipmentKind::ElToro)
            {
                let active = self
                    .bullets
                    .iter()
                    .filter(|bullet| bullet.owner() == tank.id())
                    .count();
                if active < self.settings.bullet_limit() {
                    self.bullets.push(Bullet::fire(tank, &self.maze));
                }
            }
            self.special.handle_trigger_with_limits(
                tank,
                &self.maze,
                pulled,
                input.fire,
                &mut self.rng,
                self.mine_limit_per_tank,
            );
        }
        self.crates.advance(&self.maze, &mut self.tanks);
        self.airdrops
            .advance(&self.maze, &mut self.tanks, &mut self.rng);

        let storm_active = self.storm_snapshot().filter(|s| s.active);
        let tanks = &mut self.tanks;
        self.special.steer_remotes(inputs, existing_specials);
        let policy = DamagePolicy {
            arena_balanced: self.rule_profile == RuleProfile::ArenaBalanced,
            friendly_fire: self.friendly_fire,
            teams: self.teams,
        };
        self.special.advance_equipment(
            &self.maze,
            tanks,
            self.settings.use_smooth_collision,
            policy,
            hits,
            &mut SkidEffects {
                rng: &mut self.rng,
                particles: &mut self.skid_particles,
            },
        );
        crate::equipment::advance_electro_zaps(tanks, self.maze.scale(), policy, hits);
        let mut repulsor_mask = 0u16;
        for (idx, tank) in tanks.iter_mut().enumerate() {
            let alive = tank.is_alive();
            tank.equipment.advance_shield(alive);
            if alive && tank.equipment().is_some() {
                repulsor_mask |= 1u16 << idx;
            }
        }
        retain_existing(&mut self.bullets, existing_bullets, |bullet| {
            bullet.advance(&self.maze, tanks, hits, policy, repulsor_mask)
        });
        self.special.advance_with_limits(
            &self.maze,
            tanks,
            &mut self.rng,
            hits,
            existing_specials,
            policy,
            self.mine_ttl_ticks,
        );
        if let Some(storm) = storm_active {
            for tank in tanks.iter_mut() {
                if !tank.is_alive() {
                    continue;
                }
                let p = tank.pose().position;
                let dist = crate::det_math::hypot(p.x - storm.center.x, p.y - storm.center.y);
                if dist > storm.radius && tank.apply_lethal_hit() {
                    let id = tank.id();
                    hits.push(Hit {
                        owner: id,
                        victim: id,
                    });
                }
            }
        }
        retain_existing(&mut self.skid_particles, existing_particles, |particle| {
            particle.advance(&self.maze.drawn_walls(), &mut self.rng)
        });
        for tank in tanks {
            let alive = tank.is_alive();
            tank.equipment.finish_tick(alive);
        }
        self.crates
            .advance_spawn_timer(&self.maze, &self.tanks, &mut self.rng);
    }
}

#[derive(Clone, Copy)]
pub(crate) struct DamagePolicy {
    pub(crate) arena_balanced: bool,
    pub(crate) friendly_fire: FriendlyFirePolicy,
    pub(crate) teams: [Option<u8>; MAX_TANKS],
}

impl DamagePolicy {
    pub(crate) const fn classic_default() -> Self {
        Self {
            arena_balanced: false,
            friendly_fire: FriendlyFirePolicy::Full,
            teams: [None; MAX_TANKS],
        }
    }

    #[cfg(test)]
    pub(crate) const fn classic() -> Self {
        Self {
            arena_balanced: false,
            friendly_fire: FriendlyFirePolicy::Full,
            teams: [None; MAX_TANKS],
        }
    }

    pub(crate) fn is_teammate(self, tank_count: usize, a: TankId, b: TankId) -> bool {
        if a == b {
            return false;
        }
        let has_teams = self.teams.iter().take(tank_count).any(Option::is_some);
        if has_teams {
            let ta = self.teams.get(a).copied().flatten();
            let tb = self.teams.get(b).copied().flatten();
            return ta.is_some() && ta == tb;
        }
        !self.arena_balanced && tank_count == 6 && (a < 3) == (b < 3)
    }

    pub(crate) fn can_damage(self, tank_count: usize, owner: TankId, victim: TankId) -> bool {
        match self.friendly_fire {
            FriendlyFirePolicy::Full => {
                self.arena_balanced || !self.is_teammate(tank_count, owner, victim)
            }
            FriendlyFirePolicy::SelfOnly => !self.is_teammate(tank_count, owner, victim),
            FriendlyFirePolicy::Off => owner != victim && !self.is_teammate(tank_count, owner, victim),
        }
    }
}

pub(crate) fn retain_existing<T>(
    entities: &mut Vec<T>,
    existing: usize,
    mut advance: impl FnMut(&mut T) -> bool,
) {
    let mut index = 0;
    entities.retain_mut(|entity| {
        let keep = index >= existing || advance(entity);
        index += 1;
        keep
    });
}

#[cfg(test)]
mod weapon_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cell, Point};

    fn corridor(width: u32) -> Maze {
        let passages: Vec<_> = (1..width)
            .map(|x| (Cell::new(x - 1, 0), Cell::new(x, 0)))
            .collect();
        Maze::from_passages(width, 1, &passages).unwrap()
    }

    #[test]
    fn a_reflected_shot_can_hit_its_owner() {
        let maze = corridor(1);
        let spawn = TankPose::new(maze.cell_center(Cell::new(0, 0)).unwrap(), 0.0);
        let mut battle = Battle::new(maze, BattleSettings::default(), &[spawn]).unwrap();
        let fire = TankInput {
            fire: true,
            ..TankInput::default()
        };
        assert!(battle.step(&[fire]).unwrap().hits.is_empty());
        assert_eq!(battle.bullets().len(), 1);
        let hit = (0..8).find_map(|_| battle.step(&[fire]).unwrap().hits.first().copied());
        assert_eq!(
            hit,
            Some(Hit {
                owner: 0,
                victim: 0
            })
        );
        assert!(!battle.tanks()[0].is_alive());
        assert!(battle.bullets().is_empty());
        battle.step(&[TankInput::default()]).unwrap();
        battle.step(&[fire]).unwrap();
        assert!(battle.bullets().is_empty());
    }

    #[test]
    fn firing_with_the_muzzle_inside_a_wall_can_reflect_back_on_the_first_move() {
        let maze = corridor(1);
        let s = maze.scale();
        let edge = maze.wall_thickness() / 2.0;
        let spawn = TankPose::new(Point::new(s / 2.0, edge + 0.26 * s), 0.0);
        let initial = TankPose::new(maze.cell_center(Cell::new(0, 0)).unwrap(), 0.0);
        let mut battle = Battle::new(maze, BattleSettings::default(), &[initial]).unwrap();
        battle.tanks[0] = Tank::new(0, spawn, s);
        let muzzle = crate::bullet::muzzle(&battle.tanks[0], s);
        assert!(battle.maze.hit_wall(muzzle.x, muzzle.y));
        let fire = [TankInput {
            fire: true,
            ..TankInput::default()
        }];
        assert!(battle.step(&fire).unwrap().hits.is_empty());
        assert_eq!(battle.bullets()[0].position(), muzzle);
        assert_eq!(
            battle.bullets()[0].ticks_left(),
            crate::bullet::BULLET_LIFETIME
        );
        assert_eq!(
            battle.step(&fire).unwrap().hits,
            [Hit {
                owner: 0,
                victim: 0
            }]
        );
    }

    #[test]
    fn configured_live_bullet_limit_is_per_tank_and_expiration_reopens_capacity() {
        let maze = corridor(64);
        let spawns = [
            TankPose::new(maze.cell_center(Cell::new(31, 0)).unwrap(), 270.0),
            TankPose::new(maze.cell_center(Cell::new(32, 0)).unwrap(), 90.0),
        ];
        let fire = [TankInput {
            fire: true,
            ..TankInput::default()
        }; 2];
        let idle = [TankInput::default(); 2];
        for (max_bullets, expected) in [(0, 0), (1, 1), (5, 5), (6, 6), (10, 10), (usize::MAX, 10)]
        {
            let settings = BattleSettings {
                max_bullets,
                ..BattleSettings::default()
            };
            let mut battle = Battle::new(maze.clone(), settings, &spawns).unwrap();
            for presses in 1..=11 {
                battle.step(&fire).unwrap();
                battle.step(&fire).unwrap();
                battle.step(&idle).unwrap();
                for id in 0..2 {
                    let count = battle
                        .bullets()
                        .iter()
                        .filter(|shot| shot.owner() == id)
                        .count();
                    assert_eq!(count, presses.min(expected));
                }
            }
            for _ in 0..250 {
                assert!(battle.step(&idle).unwrap().hits.is_empty());
            }
            assert!(battle.bullets().is_empty());
            battle.step(&fire).unwrap();
            assert_eq!(battle.bullets().len(), 2 * expected.min(1));
        }
    }

    #[test]
    fn reflected_bullet_destroys_overlapping_tanks_and_draws_the_round() {
        let maze = Maze::from_passages(1, 1, &[]).unwrap();
        let center = maze.cell_center(Cell::new(0, 0)).unwrap();
        let spawns = [TankPose::new(center, 45.0), TankPose::new(center, 225.0)];
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        let idle = [TankInput::default(); 2];
        let mut inputs = idle;
        inputs[0].fire = true;
        assert!(battle.step(&inputs).unwrap().hits.is_empty());
        assert_eq!(battle.bullets()[0].ticks_left(), 250);
        for tick in 2..9 {
            assert!(battle.step(&idle).unwrap().hits.is_empty());
            assert_eq!(battle.bullets()[0].ticks_left(), 251 - tick);
        }
        let report = battle.step(&idle).unwrap();
        assert_eq!(report.tick, 9);
        assert_eq!(
            report.hits,
            [
                Hit {
                    owner: 0,
                    victim: 0
                },
                Hit {
                    owner: 0,
                    victim: 1
                }
            ]
        );
        assert!(battle.bullets().is_empty());
        assert!(battle.tanks().iter().all(|tank| !tank.is_alive()));
        assert_eq!(battle.phase().end_countdown(), 124);

        for _ in 0..74 {
            battle.step(&idle).unwrap();
        }
        let frozen = battle.snapshot();
        assert_eq!(frozen.tick(), 83);
        assert_eq!(frozen.phase(), RoundPhase::Frozen { ticks_left: 50 });
        assert_eq!(battle.scores(), &[0, 0]);
        for _ in 0..50 {
            assert!(battle.step(&inputs).unwrap().hits.is_empty());
        }
        let reset = battle.snapshot();
        assert_eq!(reset.tick(), 133);
        assert_eq!(reset.phase(), RoundPhase::Reset { ticks_left: 4 });
        assert!(reset.tanks().is_empty());
        for _ in 0..4 {
            battle.step(&inputs).unwrap();
        }
        let next = battle.snapshot();
        assert_eq!(next.tick(), 137);
        assert_eq!(next.round_number(), 2);
        assert_eq!(next.phase(), RoundPhase::Playing);
        assert!(next.bullets().is_empty());
        assert!(next
            .tanks()
            .iter()
            .all(|tank| tank.alive && tank.score == 0));
    }

    #[test]
    fn straight_shot_scores_once_and_keeps_the_score_across_reset() {
        let maze = corridor(16);
        let spawns = [
            TankPose::new(maze.cell_center(Cell::new(1, 0)).unwrap(), 90.0),
            TankPose::new(maze.cell_center(Cell::new(15, 0)).unwrap(), 270.0),
        ];
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        let mut inputs = [TankInput::default(); 2];
        inputs[0].fire = true;
        battle.step(&inputs).unwrap();
        inputs[0].fire = false;
        for _ in 2..151 {
            assert!(battle.step(&inputs).unwrap().hits.is_empty());
        }
        let hit = battle.step(&inputs).unwrap();
        assert_eq!(hit.tick, 151);
        assert_eq!(
            hit.hits,
            [Hit {
                owner: 0,
                victim: 1
            }]
        );
        assert_eq!(battle.phase(), RoundPhase::Aftermath { ticks_left: 74 });
        assert_eq!(battle.scores(), &[0, 0]);
        for _ in 0..74 {
            battle.step(&inputs).unwrap();
        }
        let frozen = battle.snapshot();
        assert_eq!(frozen.tick(), 225);
        assert_eq!(frozen.phase(), RoundPhase::Frozen { ticks_left: 50 });
        assert_eq!(frozen.tanks()[0].score, 1);
        for _ in 0..50 {
            battle.step(&inputs).unwrap();
        }
        assert_eq!(battle.phase(), RoundPhase::Reset { ticks_left: 4 });
        assert_eq!(battle.scores(), &[1, 0]);
        for _ in 0..4 {
            battle.step(&inputs).unwrap();
        }
        let next = battle.snapshot();
        assert_eq!(next.tick(), 279);
        assert_eq!(next.phase(), RoundPhase::Playing);
        assert_eq!(next.round_number(), 2);
        assert_eq!(next.tanks()[0].score, 1);
        assert!(next.tanks().iter().all(|tank| tank.alive));
    }

    #[test]
    fn configured_crate_limit_applies_to_manual_and_automatic_spawns() {
        let maze = corridor(32);
        let spawns = [
            TankPose::new(maze.cell_center(Cell::new(0, 0)).unwrap(), 90.0),
            TankPose::new(maze.cell_center(Cell::new(31, 0)).unwrap(), 270.0),
        ];
        for limit in [0, 1, 3, 10] {
            let crates = CrateSettings::new(limit, 0.05);
            let options = BattleSettings::default().with_crates(crates);
            let battle = Battle::new_with_options(maze.clone(), options, &spawns).unwrap();
            assert_eq!(battle.crate_settings(), crates);
            let mut manual = battle.clone();
            for _ in 0..100 {
                manual.debug_spawn_crate();
            }
            assert_eq!(manual.snapshot().crates().len(), limit);
            let mut automatic = battle;
            for _ in 0..400 {
                automatic.step(&[TankInput::default(); 2]).unwrap();
            }
            assert_eq!(automatic.snapshot().crates().len(), limit);
        }
    }

    #[test]
    fn seeded_rounds_keep_the_filtered_crate_pool_and_start_with_standard_cannons() {
        let crates = CrateSettings::new(2, 0.05);
        let options = BattleSettings::default().with_crates(crates);
        let mut battle = Battle::new_random_round_with_options(2, options, None, 17).unwrap();
        assert_eq!(battle.enabled_specials(), &WeaponKind::IMPLEMENTED_SPECIALS);
        battle.set_enabled_specials(&[WeaponKind::Mine, WeaponKind::Bullet, WeaponKind::Mine]);
        battle.debug_set_weapon(0, WeaponKind::Frag);
        battle.restart_round().unwrap();
        assert_eq!(battle.crate_settings(), crates);
        assert_eq!(battle.enabled_specials(), &[WeaponKind::Mine]);
        assert!(battle
            .tanks()
            .iter()
            .all(|tank| tank.weapon() == WeaponKind::Bullet));
        for _ in 0..100 {
            battle.debug_spawn_crate();
        }
        assert_eq!(battle.snapshot().crate_weapons(), &[WeaponKind::Mine; 2]);
        battle.set_enabled_specials(&[]);
        battle.restart_round().unwrap();
        for _ in 0..100 {
            assert!(!battle.debug_spawn_crate());
        }
        assert!(battle.snapshot().crates().is_empty());
    }

    #[test]
    fn rejects_bad_spawn_and_input_count_without_advancing() {
        let maze = corridor(1);
        for spawn in [
            TankPose::new(Point::new(0.0, 0.0), 0.0),
            TankPose::new(Point::new(f64::NAN, 0.0), 0.0),
            TankPose::new(maze.cell_center(Cell::new(0, 0)).unwrap(), f64::INFINITY),
        ] {
            assert_eq!(
                Battle::new(maze.clone(), BattleSettings::default(), &[spawn]),
                Err(BattleError::InvalidSpawn { tank: 0 })
            );
        }
        let spawn = TankPose::new(maze.cell_center(Cell::new(0, 0)).unwrap(), 0.0);
        let mut battle = Battle::new(maze, BattleSettings::default(), &[spawn]).unwrap();
        let initial = battle.clone();
        assert_eq!(
            battle.step(&[]),
            Err(BattleError::InputCount {
                expected: 1,
                actual: 0
            })
        );
        assert_eq!(battle, initial);
    }

    #[test]
    fn snapshots_keep_old_values_and_steps_replay_from_same_inputs() {
        let maze = corridor(8);
        let spawn = TankPose::new(maze.cell_center(Cell::new(3, 0)).unwrap(), 90.0);
        let mut battle = Battle::new(maze, BattleSettings::default(), &[spawn]).unwrap();
        let mut replay = battle.clone();
        let initial = battle.snapshot();
        for step in 0..48 {
            let input = [TankInput {
                forward: step % 3 == 0,
                right: step % 5 == 0,
                fire: step % 7 == 0,
                ..TankInput::default()
            }];
            assert_eq!(battle.step(&input), replay.step(&input));
            assert_eq!(battle.snapshot(), replay.snapshot());
            if step == 0 {
                assert_eq!(battle.snapshot().bullets()[0].owner, 0);
            }
        }
        assert_eq!(initial.tick(), 0);
        assert_eq!(initial.tanks()[0].pose, spawn);
        assert!(initial.bullets().is_empty());
        assert_eq!(battle.tick(), 48);
    }

    #[test]
    fn solo_round_scores_once_and_cleans_up_before_reset() {
        let maze = corridor(64);
        let spawn = TankPose::new(maze.cell_center(Cell::new(26, 0)).unwrap(), 90.0);
        let mut battle = Battle::new(maze, BattleSettings::default(), &[spawn]).unwrap();
        let idle = [TankInput::default()];
        assert_eq!(battle.snapshot().end_countdown(), 175);
        assert!(!battle.snapshot().frozen());
        for tick in 1..125 {
            battle.step(&idle).unwrap();
            assert_eq!(battle.phase().end_countdown(), 175 - tick);
            assert_eq!(battle.scores(), &[0]);
        }

        let drive_and_fire = [TankInput {
            forward: true,
            fire: true,
            ..TankInput::default()
        }];
        battle.step(&drive_and_fire).unwrap();
        let frozen = battle.snapshot();
        assert_eq!(frozen.end_countdown(), 50);
        assert!(frozen.frozen());
        assert_eq!(frozen.tanks()[0].score, 1);
        assert_eq!(frozen.tanks()[0].live_bullets, 1);
        assert_ne!(frozen.tanks()[0].pose, spawn);
        let shot_lifetime = battle.bullets()[0].ticks_left();

        for tick in 1..=50 {
            battle.step(&drive_and_fire).unwrap();
            let frame = battle.snapshot();
            assert_eq!(frame.round_number(), 1);
            assert_eq!(frame.end_countdown(), 50 - tick);
            assert!(frame.frozen());
            if tick < 50 {
                assert_eq!(frame.tanks(), frozen.tanks());
                assert_eq!(frame.bullets(), frozen.bullets());
                assert_eq!(battle.bullets()[0].ticks_left(), shot_lifetime);
            }
        }
        for left in (1..RESET_TICKS).rev() {
            let frame = battle.snapshot();
            assert_eq!(frame.reset_countdown(), left);
            assert_eq!(frame.round_number(), 1);
            assert!(frame.tanks().is_empty());
            assert!(frame.bullets().is_empty());
            assert_eq!(battle.scores(), &[1]);
            battle.step(&drive_and_fire).unwrap();
        }

        let next = battle.snapshot();
        assert_eq!(next.tick(), 179);
        assert_eq!(next.round_number(), 2);
        assert_eq!(next.end_countdown(), 175);
        assert!(!next.frozen());
        assert_eq!(next.tanks()[0].score, 1);
        assert_eq!(next.tanks()[0].live_bullets, 0);
        assert_ne!(next.dimensions(), frozen.dimensions());
    }

    #[test]
    fn second_projectile_can_draw_the_round_during_aftermath() {
        let maze = corridor(4);
        let spawns = [
            TankPose::new(maze.cell_center(Cell::new(1, 0)).unwrap(), 90.0),
            TankPose::new(maze.cell_center(Cell::new(2, 0)).unwrap(), 270.0),
        ];
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        let fire = TankInput {
            fire: true,
            ..TankInput::default()
        };
        let idle = TankInput::default();
        assert_eq!(battle.phase(), RoundPhase::Playing);
        battle.step(&[fire, idle]).unwrap();
        battle.step(&[idle, fire]).unwrap();

        let first = (0..10).find_map(|_| {
            let report = battle.step(&[idle, idle]).unwrap();
            report.hits.first().copied()
        });
        assert_eq!(
            first,
            Some(Hit {
                owner: 0,
                victim: 1
            })
        );
        assert_eq!(battle.phase(), RoundPhase::Aftermath { ticks_left: 74 });
        assert_eq!(battle.phase().end_countdown(), 124);
        assert!(!battle.tanks()[1].is_alive());
        assert!(battle.tanks()[0].is_alive());
        let report = battle.step(&[idle, idle]).unwrap();
        assert_eq!(
            report.hits,
            [Hit {
                owner: 1,
                victim: 0
            }]
        );
        assert_eq!(battle.phase().end_countdown(), 124);
        assert!(battle.tanks().iter().all(|tank| !tank.is_alive()));
        for left in (1..=74).rev() {
            assert_eq!(battle.phase(), RoundPhase::Aftermath { ticks_left: left });
            battle.step(&[idle, idle]).unwrap();
        }
        assert_eq!(battle.phase(), RoundPhase::Frozen { ticks_left: 50 });
        assert_eq!(battle.scores(), &[0, 0]);
    }

    #[test]
    fn special_snapshot_freezes_and_restart_clears_projectiles_but_keeps_pool() {
        let maze = corridor(32);
        let start = TankPose::new(maze.cell_center(Cell::new(5, 0)).unwrap(), 90.0);
        let mut battle = Battle::new(maze, BattleSettings::default(), &[start]).unwrap();
        battle.set_enabled_specials(&[WeaponKind::Bullet, WeaponKind::Laser]);
        assert_eq!(battle.enabled_specials(), &[WeaponKind::Laser]);
        battle.tanks[0].set_weapon(WeaponKind::Laser);
        assert!(battle.snapshot().aimers().is_empty());
        assert_eq!(battle.snapshot().tanks()[0].collision_points.len(), 23);
        let idle = [TankInput::default()];
        for _ in 1..AFTERMATH_TICKS {
            battle.step(&idle).unwrap();
        }
        assert_eq!(battle.snapshot().aimers().len(), 1);
        battle
            .step(&[TankInput {
                fire: true,
                ..idle[0]
            }])
            .unwrap();
        let frame = battle.snapshot();
        assert!(frame.frozen());
        assert_eq!(frame.lasers().len(), 1);
        assert_eq!(frame.tanks()[0].live_bullets, 1);
        assert!(frame.aimers().is_empty());
        battle.step(&idle).unwrap();
        assert_eq!(battle.snapshot().lasers(), frame.lasers());
        battle.restart_round().unwrap();
        let restarted = battle.snapshot();
        assert!(restarted.lasers().is_empty() && restarted.aimers().is_empty());
        assert!(restarted.crates().is_empty() && restarted.projectiles().is_empty());
        assert_eq!(restarted.tanks()[0].weapon, WeaponKind::Bullet);
        assert_eq!(restarted.tanks()[0].live_bullets, 0);
        assert_eq!(battle.enabled_specials(), &[WeaponKind::Laser]);
    }

    #[test]
    fn random_rounds_are_seeded_with_distinct_connected_spawn_cells() {
        for count in 1..=3 {
            for seed in 0..12 {
                let mut left =
                    Battle::new_random_round(count, BattleSettings::default(), None, seed).unwrap();
                let mut right = left.clone();
                for _ in 0..3 {
                    let (width, height) = left.maze().dimensions();
                    assert!((4..=12).contains(&width));
                    assert!((4..=10).contains(&height));

                    let scale = left.maze().scale();
                    let mut cells = Vec::new();
                    for tank in left.tanks() {
                        let pose = tank.pose();
                        let cell = Cell::new(
                            (pose.position.x / scale) as u32,
                            (pose.position.y / scale) as u32,
                        );
                        assert!((0.0..360.0).contains(&pose.angle_deg));
                        assert!(!cells.contains(&cell));
                        assert_eq!(left.maze().cell_center(cell), Some(pose.position));
                        let snapshot = left.snapshot();
                        assert_eq!(
                            snapshot.tanks()[tank.id()].collision_points,
                            tank.collision_points()
                        );
                        cells.push(cell);
                    }
                    let reachable = left.maze().reachable_from(cells[0]);
                    assert!(reachable.len() >= 2 * count);
                    assert!(cells.iter().all(|cell| reachable.contains(cell)));
                    left.restart_round().unwrap();
                    right.restart_round().unwrap();
                    assert_eq!(left, right);
                }
                assert_eq!(left.tick(), 0);
            }
        }
    }

    #[test]
    fn fixed_maze_size_is_preserved_and_invalid_round_settings_return_errors() {
        let tiny = Some(MazeOptions {
            width: 1,
            height: 2,
            ..MazeOptions::default()
        });
        assert_eq!(
            Battle::new_random_round(2, BattleSettings::default(), tiny, 10),
            Err(BattleError::SpawnAreaTooSmall)
        );
        assert_eq!(
            Battle::new_random_round(17, BattleSettings::default(), None, 10),
            Err(BattleError::InvalidTankCount { count: 17 })
        );
        let options = Some(MazeOptions {
            width: 3,
            height: 2,
            ..MazeOptions::default()
        });
        let mut battle =
            Battle::new_random_round(3, BattleSettings::default(), options, 10).unwrap();
        battle.restart_round().unwrap();
        assert_eq!(battle.maze().dimensions(), (3, 2));
        assert_eq!(battle.round_number(), 2);
        assert_eq!(battle.scores(), &[0, 0, 0]);
    }

    #[test]
    fn arena_balanced_supports_sixteen_tanks_ram_kill_and_point_blank_death_ray() {
        let arena_opts = BattleOptions::arena(16);
        let maze_opts = MazeOptions::for_arena(16);
        let mut battle =
            Battle::new_random_round_with_options(16, arena_opts, Some(maze_opts), 2026).unwrap();
        assert_eq!(battle.tanks().len(), 16);
        assert_eq!(battle.rule_profile(), RuleProfile::ArenaBalanced);
        assert_eq!(battle.friendly_fire(), FriendlyFirePolicy::Full);
        let inputs = vec![TankInput::default(); 16];
        battle.step(&inputs).unwrap();

        // Point-blank Death Ray facing victim's right side (0 deg) now kills in ArenaBalanced
        let open: Vec<_> = (0..6)
            .flat_map(|x| {
                (0..6).flat_map(move |y| {
                    let mut v = Vec::new();
                    if x + 1 < 6 {
                        v.push((Cell::new(x, y), Cell::new(x + 1, y)));
                    }
                    if y + 1 < 6 {
                        v.push((Cell::new(x, y), Cell::new(x, y + 1)));
                    }
                    v
                })
            })
            .collect();
        let maze = Maze::from_passages(6, 6, &open).unwrap();
        let c = maze.cell_center(Cell::new(2, 2)).unwrap();
        let spawns = [
            TankPose::new(c, 90.0),
            TankPose::new(Point::new(c.x + 15.0, c.y), 0.0),
        ];
        let mut duel = Battle::new_with_options(maze, BattleOptions::arena(2), &spawns).unwrap();
        assert!(duel.debug_set_weapon(0, WeaponKind::DeathRay));
        duel.step(&[TankInput { fire: true, ..TankInput::default() }, TankInput::default()]).unwrap();
        for _ in 0..20 {
            duel.step(&[TankInput::default(), TankInput::default()]).unwrap();
        }
        assert!(!duel.tanks()[1].is_alive(), "ArenaBalanced Death Ray must hit point-blank");
    }

    #[test]
    fn battle_state_bytes_round_trip_matches_future_simulation_bit_exact() {
        let mut opts = BattleOptions::arena(6);
        opts.teams = [
            Some(0), Some(0), Some(0), Some(1), Some(1), Some(1),
            None, None, None, None, None, None, None, None, None, None,
        ];
        let maze_opts = MazeOptions::for_arena(6);
        let mut a = Battle::new_random_round_with_options(6, opts, Some(maze_opts), 4242).unwrap();
        let _ = a.debug_set_weapon(0, WeaponKind::Gatling);
        let _ = a.debug_set_weapon(1, WeaponKind::Laser);
        let _ = a.debug_set_weapon(2, WeaponKind::Mine);
        let _ = a.debug_set_weapon(3, WeaponKind::DeathRay);
        let _ = a.debug_set_weapon(4, WeaponKind::RcMissile);
        let _ = a.debug_set_weapon(5, WeaponKind::Frag);

        for tick in 0..80_u32 {
            let inputs: Vec<TankInput> = (0..6)
                .map(|i| TankInput {
                    forward: (tick + i as u32) % 3 != 0,
                    backward: (tick + i as u32) % 11 == 0,
                    left: (tick + i as u32) % 5 == 0,
                    right: (tick + i as u32) % 7 == 0,
                    fire: (tick % 12) == (i as u32 * 2),
                })
                .collect();
            a.step(&inputs).unwrap();
        }

        let bytes = a.to_state_bytes();
        let mut b = Battle::from_state_bytes(&bytes).expect("decode battle state bytes");
        assert_eq!(a.state_checksum(), b.state_checksum(), "immediate checksum mismatch");

        for tick in 80..180_u32 {
            let inputs: Vec<TankInput> = (0..6)
                .map(|i| TankInput {
                    forward: (tick + i as u32 * 3) % 4 != 0,
                    backward: (tick + i as u32) % 9 == 0,
                    left: (tick + i as u32) % 6 == 0,
                    right: (tick + i as u32) % 8 == 0,
                    fire: (tick % 10) == (i as u32),
                })
                .collect();
            let ra = a.step(&inputs).unwrap();
            let rb = b.step(&inputs).unwrap();
            assert_eq!(ra.hits.len(), rb.hits.len(), "hit count diverged at tick {tick}");
            assert_eq!(
                a.state_checksum(),
                b.state_checksum(),
                "checksum diverged at tick {tick}"
            );
        }
    }

    #[test]
    fn wave_a0_multi_lives_symmetry_airdrop_electro_mine_limits_and_storm_work_and_round_trip() {
        let mut opts = BattleOptions::arena(4);
        opts.teams = [
            Some(1), Some(1), Some(2), Some(2),
            None, None, None, None, None, None, None, None, None, None, None, None,
        ];
        opts.lives_per_tank = 3;
        opts.symmetry = MazeSymmetry::MirrorX;
        opts.airdrop_enabled = true;
        opts.storm_start_tick = Some(20);
        opts.mine_limit_per_tank = Some(2);
        opts.mine_ttl_ticks = Some(40);
        let maze_opts = MazeOptions { width: 8, height: 6, open_dead_ends: true };
        let mut b = Battle::new_random_round_with_options(4, opts, Some(maze_opts), 9001).unwrap();
        // Verify symmetric spawns (Team 1 on left half, Team 2 on right half)
        let mid_x = 4.0 * b.maze().scale();
        assert!(b.tanks()[0].pose().position.x <= mid_x);
        assert!(b.tanks()[2].pose().position.x >= mid_x);
        assert_eq!(b.tanks()[0].lives(), 3);
        // Equip ElectroShield and Mine
        assert!(b.set_equipment(0, Some(EquipmentKind::ElectroShield)));
        assert!(b.debug_set_weapon(1, WeaponKind::Mine));

        let mut saw_airdrop = false;
        let mut saw_storm = false;
        for tick in 0..220_u32 {
            let inputs = [
                TankInput { forward: tick % 2 == 0, fire: tick % 9 == 0, ..TankInput::default() },
                TankInput { fire: tick % 5 == 0, ..TankInput::default() },
                TankInput { left: tick % 3 == 0, forward: true, ..TankInput::default() },
                TankInput { right: tick % 4 == 0, forward: true, ..TankInput::default() },
            ];
            b.step(&inputs).unwrap();
            let snap = b.snapshot();
            if !snap.airdrops().is_empty() {
                saw_airdrop = true;
            }
            if snap.storm().map_or(false, |s| s.active) {
                saw_storm = true;
            }
            let mine_cnt = snap.mines().iter().filter(|m| m.owner == 1).count();
            assert!(mine_cnt <= 2, "mine limit per tank exceeded: {mine_cnt}");
        }
        assert!(saw_airdrop, "expected at least one airdrop telegraph/crate");
        assert!(saw_storm, "expected storm zone to activate");

        // Full binary state codec v2 round-trip must remain bit-exact
        let bytes = b.to_state_bytes();
        let mut b2 = Battle::from_state_bytes(&bytes).expect("decode v2 state");
        assert_eq!(b.state_checksum(), b2.state_checksum());
        for _ in 0..40 {
            let inp = [TankInput::default(); 4];
            b.step(&inp).unwrap();
            b2.step(&inp).unwrap();
            assert_eq!(b.state_checksum(), b2.state_checksum());
        }
    }
}
