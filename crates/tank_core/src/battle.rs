//! 25 Hz 对战状态。每次成功的步进提交一个 tick。

use std::fmt;

use crate::bullet::Bullet;
use crate::config::{BattleOptions, BattleSettings, CrateSettings, MazeOptions, MAX_TANKS};
use crate::crate_pickup::CrateSystem;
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
pub(crate) const KILL_END_COUNTDOWN_TICKS: u16 = 125;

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
    pub const fn remaining_ticks(self) -> Option<u16> {
        match self {
            Self::Playing => None,
            Self::Aftermath { ticks_left } | Self::Frozen { ticks_left } | Self::Reset { ticks_left } => Some(ticks_left),
        }
    }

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
                write!(
                    formatter,
                    "对战需要 1 到 {MAX_TANKS} 辆坦克，实际收到 {count} 辆"
                )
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

/// 击毁来源武器/装备（纯只读观测类型，不参与物理与状态哈希）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KillWeapon {
    Bullet,
    Laser,
    Frag,
    Gatling,
    Homing,
    RcMissile,
    DeathRay,
    Mine,
    ElToro,
}

impl KillWeapon {
    pub const fn as_sdk_str(self) -> &'static str {
        match self {
            Self::Bullet => "bullet",
            Self::Laser => "laser",
            Self::Frag => "frag",
            Self::Gatling => "gatling",
            Self::Homing => "homing",
            Self::RcMissile => "remote",
            Self::DeathRay => "death_ray",
            Self::Mine => "mine",
            Self::ElToro => "el_toro",
        }
    }

    pub const fn display_tag(self) -> &'static str {
        match self {
            Self::Bullet => "Bullet",
            Self::Laser => "Laser",
            Self::Frag => "Frag",
            Self::Gatling => "Gatling",
            Self::Homing => "Homing",
            Self::RcMissile => "Remote",
            Self::DeathRay => "DeathRay",
            Self::Mine => "Mine",
            Self::ElToro => "ElToro",
        }
    }
}

/// 单 tick 只读模拟事件流（不影响 `GameRng`、`state_checksum` 与 `to_state_bytes`）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SimEvent {
    Kill {
        owner: TankId,
        victim: TankId,
        weapon: KillWeapon,
    },
    Detonated {
        owner: TankId,
        weapon: KillWeapon,
        position: Point,
    },
    WeaponFired {
        owner: TankId,
        weapon: WeaponKind,
        position: Point,
        angle_deg: f64,
    },
    BulletBounced {
        owner: TankId,
        position: Point,
    },
    BulletExpired {
        owner: TankId,
        position: Point,
    },
    CrateSpawned {
        reward: crate::CrateReward,
        position: Point,
    },
    CrateLanded {
        position: Point,
    },
    CratePicked {
        reward: crate::CrateReward,
        picker: TankId,
        position: Point,
    },
    MineSettled {
        owner: TankId,
        position: Point,
    },
    MineArmed {
        owner: TankId,
        position: Point,
    },
    ShieldHit {
        shooter: TankId,
        owner: TankId,
        position: Point,
    },
    ToroChargeStart {
        owner: TankId,
        position: Point,
    },
}

type Inventory = (WeaponKind,Option<EquipmentKind>);
#[derive(Clone, Debug, Default)]
struct TransientEvents(Vec<SimEvent>, Option<crate::DropAttempt>, [Option<Inventory>;MAX_TANKS]);

impl PartialEq for TransientEvents {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

#[derive(Clone, Debug)]
struct TransientMouseAim([Option<Point>; MAX_TANKS]);

impl Default for TransientMouseAim {
    fn default() -> Self {
        Self([None; MAX_TANKS])
    }
}

impl PartialEq for TransientMouseAim {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TickReport {
    pub tick: u64,
    /// 本 tick 的击毁处理顺序为普通弹、激光、其他弹体，各类按创建顺序。
    pub hits: Vec<Hit>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Battle {
    maze: Maze,
    settings: BattleSettings,
    tick: u64,
    round_number: u64,
    phase: RoundPhase,
    scores: [u64; MAX_TANKS],
    fixed_maze: Option<MazeOptions>,
    spread_spawns: bool,
    team_2v2: bool,
    custom_teams: Option<[u8; MAX_TANKS]>,
    rng: SplitMix64,
    pub(crate) mode_state: Option<crate::mode::ModeState>,
    tanks: Vec<Tank>,
    bullets: Vec<Bullet>,
    skid_particles: Vec<SkidParticle>,
    pub(crate) crates: CrateSystem,
    pub(crate) special: SpecialWeapons,
    last_events: TransientEvents,
    mouse_aim: TransientMouseAim,
}

impl Battle {
    /// 将当前完整对战状态序列化为跨平台确定性的纯 4399 二进制字节流（`TTST` v1）。
    pub fn to_state_bytes(&self) -> Vec<u8> {
        use crate::state_codec::{BinWriter, STATE_MAGIC, STATE_VERSION};

        let Self {
            maze,
            settings,
            tick,
            round_number,
            phase,
            scores,
            fixed_maze,
            spread_spawns,
            team_2v2,
            custom_teams,
            rng,
            mode_state,
            tanks,
            bullets,
            skid_particles,
            crates,
            special,
            last_events: _,
            mouse_aim: _,
        } = self;

        let mut w = BinWriter::with_capacity(2048);
        w.write_bytes(&STATE_MAGIC);
        w.write_u8(STATE_VERSION);
        maze.encode_state(&mut w);
        w.write_battle_settings(*settings);
        w.write_u64(*tick);
        w.write_u64(*round_number);
        w.write_round_phase(*phase);
        w.write_u8(tanks.len() as u8);
        for &score in scores.iter().take(tanks.len()) {
            w.write_u64(score);
        }
        w.write_bool(fixed_maze.is_some());
        if let Some(m) = fixed_maze {
            w.write_maze_options(*m);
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
        special.encode_state(&mut w);
        let flags = u8::from(*spread_spawns)
            | (u8::from(*team_2v2) << 1)
            | (u8::from(custom_teams.is_some()) << 4)
            | (u8::from(mode_state.is_some()) << 5);
        if flags != 0 {
            w.write_u8(flags);
            if let Some(teams) = custom_teams {
                for &t in teams.iter().take(tanks.len()) {
                    w.write_u8(t);
                }
            }
        }
        if let Some(mode) = mode_state { mode.encode(&mut w); }
        w.into_bytes()
    }

    /// 从 `Battle::to_state_bytes` 导出的二进制字节流比特级精确还原完整对战状态。
    pub fn from_state_bytes(bytes: &[u8]) -> Result<Self, String> {
        use crate::state_codec::{BinReader, STATE_MAGIC, STATE_VERSION};

        let mut r = BinReader::new(bytes);
        let magic = r.read_exact::<4>()?;
        if magic != STATE_MAGIC {
            return Err("无效的状态快照魔数".to_string());
        }
        let version = r.read_u8()?;
        if version != STATE_VERSION {
            return Err(format!("不支持的状态快照版本: {version}"));
        }
        let maze = Maze::decode_state(&mut r)?;
        let settings = r.read_battle_settings()?;
        let tick = r.read_u64()?;
        let round_number = r.read_u64()?;
        let phase = r.read_round_phase()?;
        let tank_count = usize::from(r.read_u8()?);
        if tank_count == 0 || tank_count > MAX_TANKS {
            return Err(format!("无效坦克数量: {tank_count}"));
        }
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
        for expected_id in 0..tank_count {
            let tank = Tank::decode_state(&mut r)?;
            if tank.id() != expected_id {
                return Err(format!(
                    "坦克槽位索引不匹配: 期望 {expected_id}, 实际 {}",
                    tank.id()
                ));
            }
            tanks.push(tank);
        }
        let b_len = r.read_len(256)?;
        let mut bullets = Vec::with_capacity(b_len);
        for _ in 0..b_len {
            let bullet = Bullet::decode_state(&mut r)?;
            if bullet.owner() >= tank_count {
                return Err(format!("无效普通弹归属坦克 ID: {}", bullet.owner()));
            }
            bullets.push(bullet);
        }
        let s_len = r.read_len(2048)?;
        let mut skid_particles = Vec::with_capacity(s_len);
        for _ in 0..s_len {
            skid_particles.push(SkidParticle::decode_state(&mut r)?);
        }
        let crates = CrateSystem::decode_state(&mut r, &maze)?;
        let special = SpecialWeapons::decode_state(&mut r, tank_count)?;
        let mut mode_state = None;
        let mut custom_teams: Option<[u8; MAX_TANKS]> = None;
        let (spread_spawns, team_2v2) = if r.remaining() >= 1 {
            let flags = r.read_u8()?;
            let spread = (flags & 1) != 0;
            let team = (flags & 2) != 0;
            // 兼容旧版状态流中可能携带的 grace 字节（已废除无敌帧，读取并忽略）
            if (flags & 8) != 0 {
                for _ in 0..tank_count {
                    let _ = r.read_u8()?;
                }
            }
            if (flags & 16) != 0 {
                let mut arr = [0u8; MAX_TANKS];
                for slot in arr.iter_mut().take(tank_count) {
                    *slot = r.read_u8()?;
                }
                custom_teams = Some(arr);
            }
            if flags & 32 != 0 { mode_state = Some(crate::mode::ModeState::decode(&mut r, tank_count, tick)?); }
            (spread, team)
        } else {
            (false, false)
        };
        if r.remaining() != 0 {
            return Err(format!("状态快照末尾存在 {} 字节多余数据", r.remaining()));
        }
        Ok(Self {
            maze,
            settings,
            tick,
            round_number,
            phase,
            scores,
            fixed_maze,
            spread_spawns,
            team_2v2,
            custom_teams,
            rng,
            mode_state,
            tanks,
            bullets,
            skid_particles,
            crates,
            special,
            last_events: TransientEvents::default(),
            mouse_aim: TransientMouseAim::default(),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_sim_parts(
        maze: Maze,
        settings: BattleSettings,
        tick: u64,
        round_number: u64,
        team_2v2: bool,
        custom_teams: Option<[u8; MAX_TANKS]>,
        tanks: Vec<Tank>,
        bullets: Vec<Bullet>,
        crates: CrateSystem,
        special: SpecialWeapons,
        observed_phase: Option<RoundPhase>,
    ) -> Self {
        let phase = observed_phase.unwrap_or_else(|| Self::initial_phase(tanks.len()));
        Self {
            maze,
            settings,
            tick,
            round_number,
            phase,
            scores: [0; MAX_TANKS],
            fixed_maze: None,
            spread_spawns: false,
            team_2v2: team_2v2 && tanks.len() == 4,
            custom_teams,
            mode_state: None,
            rng: SplitMix64::new(0x51A0_0000_0000_0001),
            tanks,
            bullets,
            skid_particles: Vec::new(),
            crates,
            special,
            last_events: TransientEvents::default(),
            mouse_aim: TransientMouseAim::default(),
        }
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
        Self::new_configured_round(tank_count, options, fixed_maze, seed, false, false)
    }

    /// 带可选远距分散出生（`spread_spawns`）与 2v2 团队模式（`team_2v2`）的随机回合构造。
    /// 当两项均为 `false` 时与原版 4399 出生序列 100% 比特级一致。
    pub fn new_configured_round(
        tank_count: usize,
        options: BattleOptions,
        fixed_maze: Option<MazeOptions>,
        seed: u64,
        spread_spawns: bool,
        team_2v2: bool,
    ) -> Result<Self, BattleError> {
        let team_2v2 = team_2v2 && tank_count == 4;
        let mut rng = SplitMix64::new(seed);
        let (maze, spawns) = Self::generate_round_with_policy(
            tank_count,
            fixed_maze,
            spread_spawns,
            team_2v2,
            &mut rng,
        )?;
        let mut battle = Self::from_round(maze, options, &spawns, fixed_maze, rng)?;
        battle.spread_spawns = spread_spawns;
        battle.team_2v2 = team_2v2;
        Ok(battle)
    }

    fn from_round(
        maze: Maze,
        options: BattleOptions,
        spawns: &[TankPose],
        fixed_maze: Option<MazeOptions>,
        mut rng: SplitMix64,
    ) -> Result<Self, BattleError> {
        let tanks = Self::spawn_tanks(&maze, spawns)?;
        let crates = CrateSystem::new(&maze, &tanks, options.crates, &mut rng);
        let special = SpecialWeapons::new(tanks.len());
        Ok(Self {
            maze,
            settings: options.battle,
            tick: 0,
            round_number: 1,
            phase: Self::initial_phase(tanks.len()),
            scores: [0; MAX_TANKS],
            fixed_maze,
            spread_spawns: false,
            team_2v2: false,
            custom_teams: None,
            rng,
            mode_state: None,
            tanks,
            bullets: Vec::new(),
            skid_particles: Vec::new(),
            crates,
            special,
            last_events: TransientEvents::default(),
            mouse_aim: TransientMouseAim::default(),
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

    fn random_spawn_angle(rng: &mut SplitMix64) -> f64 {
        // 原版 4399 frame_53.as:714: Math.floor(Math.random() * 36) * 10
        f64::from(rng.rand_int(36)) * 10.0
    }

    fn generate_round_with_policy(
        tank_count: usize,
        fixed_maze: Option<MazeOptions>,
        spread_spawns: bool,
        team_2v2: bool,
        rng: &mut SplitMix64,
    ) -> Result<(Maze, Vec<TankPose>), BattleError> {
        Self::validate_tank_count(tank_count)?;
        if let Some(options) = fixed_maze {
            let cell_count = u64::from(options.width) * u64::from(options.height);
            if cell_count < 2 * tank_count as u64 {
                return Err(BattleError::SpawnAreaTooSmall);
            }
            if !MazeOptions::supported_size(options.width, options.height) {
                return Err(BattleError::Maze(MazeError::GridTooLarge));
            }
        }

        // 小固定网格可能完全分隔；未固定尺寸的随机图在循环内重抽宽高与迷宫（对齐原版 frame_53.as:1765-1785）。
        for _ in 0..128 {
            let options = fixed_maze.unwrap_or_else(|| MazeOptions {
                width: 4 + rng.rand_int(9),
                height: 4 + rng.rand_int(7),
                ..MazeOptions::default()
            });
            let cell_count = u64::from(options.width) * u64::from(options.height);
            if cell_count < 2 * tank_count as u64 {
                continue;
            }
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
                if team_2v2 && tank_count == 4 {
                    let spawns = Self::pick_team_2v2_spawns(&maze, &available, rng);
                    return Ok((maze, spawns));
                }
                if spread_spawns && tank_count >= 2 {
                    let spawns = Self::pick_spread_spawns(&maze, &available, tank_count, rng);
                    return Ok((maze, spawns));
                }
                let mut spawns = Vec::with_capacity(tank_count);
                // 原版 frame_53.as:1771-1785：首车落于连通区起点，其余无放回随机抽取；朝向为 36 档 10° 整倍数。
                let first_cell = available.swap_remove(0);
                let first_pos = maze
                    .cell_center(first_cell)
                    .expect("连通分量中的格子必然有效");
                spawns.push(TankPose::new(first_pos, Self::random_spawn_angle(rng)));
                for _ in 1..tank_count {
                    let index = rng.rand_int(available.len() as u32) as usize;
                    let cell = available.swap_remove(index);
                    let position = maze.cell_center(cell).expect("连通分量中的格子必然有效");
                    spawns.push(TankPose::new(position, Self::random_spawn_angle(rng)));
                }
                return Ok((maze, spawns));
            }
        }
        Err(BattleError::SpawnAreaTooSmall)
    }

    /// 贪心最远 BFS 距离分散采样，彻底避免 4~8 人出生贴脸。
    fn pick_spread_spawns(
        maze: &Maze,
        available: &[Cell],
        tank_count: usize,
        rng: &mut SplitMix64,
    ) -> Vec<TankPose> {
        let mut chosen: Vec<Cell> = Vec::with_capacity(tank_count);
        let mut fields = Vec::with_capacity(tank_count);

        let first_idx = rng.rand_int(available.len() as u32) as usize;
        let first_cell = available[first_idx];
        chosen.push(first_cell);
        if let Some(df) = maze.distances_from(first_cell) {
            fields.push(df);
        }

        while chosen.len() < tank_count {
            let mut best_cell = available[0];
            let mut best_score = -1.0_f64;
            let mut tie_count = 0u32;
            for &cand in available {
                if chosen.contains(&cand) {
                    continue;
                }
                let min_bfs = fields
                    .iter()
                    .filter_map(|df| df.distance_to(cand))
                    .fold(f64::INFINITY, f64::min);
                let min_euclid = chosen
                    .iter()
                    .map(|c| {
                        let dx = f64::from(cand.x) - f64::from(c.x);
                        let dy = f64::from(cand.y) - f64::from(c.y);
                        crate::det_math::hypot(dx, dy)
                    })
                    .fold(f64::INFINITY, f64::min);
                let score = if min_bfs.is_finite() {
                    min_bfs * 100.0 + min_euclid * 10.0
                } else {
                    min_euclid * 10.0
                };
                if score > best_score + 1e-6 {
                    best_score = score;
                    best_cell = cand;
                    tie_count = 1;
                } else if (score - best_score).abs() <= 1e-6 {
                    tie_count += 1;
                    if rng.rand_int(tie_count) == 0 {
                        best_cell = cand;
                    }
                }
            }
            chosen.push(best_cell);
            if let Some(df) = maze.distances_from(best_cell) {
                fields.push(df);
            }
        }

        chosen
            .into_iter()
            .map(|cell| {
                let pos = maze.cell_center(cell).expect("连通分量中的格子必然有效");
                TankPose::new(pos, Self::random_spawn_angle(rng))
            })
            .collect()
    }

    /// 2v2 团队左右分边出生：红队 (0, 1) 落左半区上下错开，蓝队 (2, 3) 落右半区上下错开。
    fn pick_team_2v2_spawns(
        maze: &Maze,
        available: &[Cell],
        rng: &mut SplitMix64,
    ) -> Vec<TankPose> {
        let (w, _h) = maze.dimensions();
        let left_max_x = (w / 3).max(1).min(w.saturating_sub(1));
        let right_min_x = w.saturating_sub(1).saturating_sub((w / 3).max(1));

        let left_pool: Vec<Cell> = available.iter().copied().filter(|c| c.x <= left_max_x).collect();
        let right_pool: Vec<Cell> = available
            .iter()
            .copied()
            .filter(|c| c.x >= right_min_x)
            .collect();

        if left_pool.len() < 2 || right_pool.len() < 2 {
            return Self::pick_spread_spawns(maze, available, 4, rng);
        }

        let pick_far_pair = |pool: &[Cell], rng: &mut SplitMix64| -> (Cell, Cell) {
            let a = pool[rng.rand_int(pool.len() as u32) as usize];
            let df_a = maze.distances_from(a);
            let mut b = pool[0];
            let mut best = -1.0_f64;
            for &cand in pool {
                if cand == a {
                    continue;
                }
                let d_bfs = df_a.as_ref().and_then(|df| df.distance_to(cand)).unwrap_or(0.0);
                let dy = (f64::from(cand.y) - f64::from(a.y)).abs();
                let score = d_bfs * 10.0 + dy * 15.0;
                if score > best {
                    best = score;
                    b = cand;
                }
            }
            (a, b)
        };

        let (r0, r1) = pick_far_pair(&left_pool, rng);
        let (b0, b1) = pick_far_pair(&right_pool, rng);
        let red_angles = [60.0, 90.0, 120.0];
        let blue_angles = [240.0, 270.0, 300.0];
        let to_pose = |cell: Cell, angles: [f64; 3], rng: &mut SplitMix64| {
            let pos = maze.cell_center(cell).expect("连通分量中的格子必然有效");
            TankPose::new(pos, angles[rng.rand_int(3) as usize])
        };
        vec![
            to_pose(r0, red_angles, rng),
            to_pose(r1, red_angles, rng),
            to_pose(b0, blue_angles, rng),
            to_pose(b1, blue_angles, rng),
        ]
    }

    /// 重开一个回合并保留比分。调用成功后仍处于当前逻辑 tick。
    pub fn restart_round(&mut self) -> Result<(), BattleError> {
        let mut rng = self.rng.clone();
        let (maze, spawns) = Self::generate_round_with_policy(
            self.tanks.len(),
            self.fixed_maze,
            self.spread_spawns,
            self.team_2v2,
            &mut rng,
        )?;
        let tanks = Self::spawn_tanks(&maze, &spawns)?;
        self.special = SpecialWeapons::new(tanks.len());
        let prev = self.mode_state.take();
        if let Some(m)=&prev {self.crates.set_settings(m.classic);}
        self.crates.reset_round(&maze, &tanks, &mut rng);
        self.maze = maze;
        self.tanks = tanks;
        self.bullets.clear();
        self.skid_particles.clear();
        self.last_events.0.clear();
        self.last_events.1=None;
        self.last_events.2.fill(None);
        self.phase = Self::initial_phase(self.tanks.len());
        self.round_number += 1;
        self.rng = rng;
        if let Some(m) = prev {self.deal_round(m.next,m.seed,if m.active==m.next {m.index.wrapping_add(1)} else {0},if m.active==m.next {&m.pool} else {&crate::ITEMS});}
        Ok(())
    }

    pub const fn spread_spawns(&self) -> bool {
        self.spread_spawns
    }

    pub fn set_spread_spawns(&mut self, enabled: bool) {
        self.spread_spawns = enabled;
    }

    pub fn is_team_2v2(&self) -> bool {
        self.team_2v2 && self.tanks.len() == 4
    }

    pub fn set_team_2v2(&mut self, enabled: bool) {
        self.team_2v2 = enabled && self.tanks.len() == 4;
    }

    pub fn set_fixed_maze(&mut self, fixed_maze: Option<MazeOptions>) {
        self.fixed_maze = fixed_maze;
    }

    /// 原版 4399 护盾规则（已移除无敌帧与全伤吸收，始终为 `false`；保留接口以兼容既有协议与调用方）。
    /// 自定义任意多人编队（例如 1v2: `[0,1,1]`、2v3: `[0,0,1,1,1]`、2v2v2: `[0,0,1,1,2,2]`、4v4: `[0,0,0,0,1,1,1,1]`）。
    /// 不调用时保持默认 FFA / 2v2 / 3v3 规则，经典 4399 零影响。
    pub fn set_custom_teams(&mut self, teams: &[u8]) -> Result<(), String> {
        if teams.len() != self.tanks.len() {
            return Err(format!(
                "custom teams length ({}) must match tank_count ({})",
                teams.len(),
                self.tanks.len()
            ));
        }
        let first = teams[0];
        if teams.iter().all(|&t| t == first) {
            return Err("custom teams must contain at least 2 distinct teams".to_string());
        }
        let mut arr = [0u8; MAX_TANKS];
        for (i, &t) in teams.iter().enumerate() {
            arr[i] = t;
        }
        self.custom_teams = Some(arr);
        Ok(())
    }

    pub fn clear_custom_teams(&mut self) {
        self.custom_teams = None;
    }

    pub fn custom_teams(&self) -> Option<[u8; MAX_TANKS]> {
        self.custom_teams
    }

    /// 返回坦克所属阵营：`Some(team_id)`；FFA 混战返回 `None`。
    pub fn team_of(&self, id: TankId) -> Option<u8> {
        if let Some(teams) = self.custom_teams {
            if id < self.tanks.len() {
                return Some(teams[id]);
            }
            return None;
        }
        if self.is_team_2v2() {
            Some(u8::from(id >= 2))
        } else {
            None
        }
    }

    /// Capture before shield/round cleanup, not the previous tick's potentially stale inventory.
    pub fn held_on_death(&self,slot:usize)->Option<(WeaponKind,Option<EquipmentKind>)>{
        self.last_events.2.get(slot).copied().flatten()
    }

    pub fn last_drop_attempt(&self) -> Option<crate::DropAttempt> { self.last_events.1 }

    pub const fn tick(&self) -> u64 {
        self.tick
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

    pub const fn maze(&self) -> &Maze {
        &self.maze
    }

    pub fn tanks(&self) -> &[Tank] {
        &self.tanks
    }

    pub fn bullets(&self) -> &[Bullet] {
        &self.bullets
    }

    pub const fn settings(&self) -> BattleSettings {
        self.settings
    }

    pub fn crate_settings(&self) -> CrateSettings {
        self.crates.settings()
    }

    /// 当前回合是否已经触发过第一波公平等距刷箱。
    pub fn first_crate_wave_done(&self) -> bool {
        self.crates.first_wave_done()
    }

    /// 设置之后生成的箱子奖池。过滤普通弹，合并重复项，按固定列表顺序均匀抽取。
    /// 空列表关闭奖池。已有箱子保持原奖品，筛选规则跨回合保留。
    pub fn set_enabled_specials(&mut self, weapons: &[WeaponKind]) {
        self.crates.set_enabled(weapons);
    }

    pub fn enabled_specials(&self) -> &[WeaponKind] {
        self.crates.enabled()
    }

    /// 设置之后生成的箱子装备奖池（护盾 / 蛮牛），按固定顺序均匀参与抽取。
    pub fn set_enabled_equipment(&mut self, equipment: &[EquipmentKind]) {
        self.crates.set_enabled_equipment(equipment);
    }

    pub fn enabled_equipment(&self) -> &[EquipmentKind] {
        self.crates.enabled_equipment()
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
        self.crates.try_spawn(
            &self.maze,
            &self.tanks,
            &mut self.rng,
            &mut self.last_events.0,
        )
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
    /// Quantizes to f32 once at entry so live simulation, net wire, and `.ttrep` v2 replay are bit-identical.
    /// Passing None restores keyboard steering for this tank.
    pub fn remote_aim(&self, id: TankId) -> Option<Point> { self.special.remote_aim(id) }

    pub fn set_remote_aim(&mut self, id: TankId, aim: Option<Point>) -> bool {
        let q = aim.map(|p| Point::new(f64::from(p.x as f32), f64::from(p.y as f32)));
        self.special.set_remote_aim(id, q)
    }

    /// 设置或清除原版 4399 经典鼠标控制目标点（迷宫局部世界坐标，`settingsUseNewMouseControl == false`）。
    /// 入口统一量化到 f32 精度，保证实战、联机协议与 `.ttrep` v2 回放逐位一致；传入 `None` 恢复键盘/新版鼠标控制。
    pub fn set_mouse_aim(&mut self, id: TankId, aim: Option<Point>) -> bool {
        if id >= self.tanks.len() || aim.is_some_and(|p| !p.x.is_finite() || !p.y.is_finite()) {
            return false;
        }
        self.mouse_aim.0[id] = aim.map(|p| Point::new(f64::from(p.x as f32), f64::from(p.y as f32)));
        true
    }

    /// 查询指定坦克的加特林活动状态，返回 `(warmup_left, fire_ticks_left)`。
    /// 若该坦克当前未处于加特林发射/预热/收枪流程中则返回 `None`。
    pub fn gatling_state(&self, id: TankId) -> Option<(u32, u32)> {
        self.special.gatling_state(id)
    }

    /// 返回当前可见特殊飞行物的剩余寿命 tick 列表（与 `snapshot().projectiles()` 顺序一一对应）。
    pub fn projectile_ticks_left(&self) -> Vec<Option<u32>> {
        self.special.projectile_ticks_left()
    }

    pub fn snapshot(&self) -> RenderSnapshot {
        RenderSnapshot::capture_battle(self)
    }

    /// 复用已有 `RenderSnapshot` 的内部缓冲刷新当前帧快照（零稳态堆分配）。
    pub fn snapshot_into(&self, snapshot: &mut RenderSnapshot) {
        snapshot.capture_battle_into(self);
    }

    /// 零堆分配计算当前对战状态的 64 位 FNV-1a 校验和，与 `self.snapshot().state_checksum()` 比特一致。
    pub fn state_checksum(&self) -> u64 {
        crate::snapshot::checksum_battle(self)
    }

    /// 返回上一 tick 产生的只读模拟事件（击杀武器来源、破片/地雷引爆等），不影响确定性状态与校验和。
    pub fn last_events(&self) -> &[SimEvent] {
        &self.last_events.0
    }

    /// 复用调用方 `hits` 缓冲步进一个 tick，消除稳态 `Vec<Hit>` 分配。返回步进后的逻辑 tick。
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
        // Even a frozen/countdown frame must not repeat last tick's impact or shake.
        for tank in &mut self.tanks {
            tank.toro_visuals.hits.clear();
            tank.toro_visuals.wall_crash = false;
        }
        self.last_events.0.clear();
        self.last_events.1=None;
        self.last_events.2.fill(None);
        if !self.phase.frozen() {
            self.step_simulation_into(inputs, hits);
        }
        let prior_round = self.round_number;
        self.advance_phase(!hits.is_empty())?;
        self.tick += 1;
        if prior_round == self.round_number && self.phase == RoundPhase::Playing {
            if let Some(m) = self.mode_state.as_mut().filter(|m|m.active == crate::MatchMode::Brawl) {
                m.elapsed += 1;
                let first = crate::BRAWL_FIRST_TICK;
                if m.elapsed >= first && (m.elapsed-first) % crate::BRAWL_CRATE_INTERVAL_TICKS == 0 {
                    self.last_events.1=Some(self.crates.brawl_attempt(m.elapsed == first, &self.maze, &self.tanks, &mut m.rng, &mut self.last_events.0));
                }
            }
        }
        Ok(self.tick)
    }

    /// 输入按坦克 ID 排列。先移动和发射，再处理拾取、飞行物和新箱子。
    pub fn step(&mut self, inputs: &[TankInput]) -> Result<TickReport, BattleError> {
        let mut hits = Vec::new();
        let tick = self.step_into(inputs, &mut hits)?;
        Ok(TickReport { tick, hits })
    }

    #[allow(clippy::needless_range_loop)]
    fn advance_phase(&mut self, tank_destroyed: bool) -> Result<(), BattleError> {
        let custom_teams = self.custom_teams;
        let is_2v2 = custom_teams.is_none() && self.is_team_2v2();
        let red_alive = self
            .tanks
            .iter()
            .filter(|tank| tank.id() < 2 && tank.is_alive())
            .count();
        let blue_alive = self
            .tanks
            .iter()
            .filter(|tank| tank.id() >= 2 && tank.is_alive())
            .count();

        let mut custom_sole_team: Option<u8> = None;
        let mut custom_multiple_teams = false;
        if let Some(teams) = custom_teams {
            for tank in self.tanks.iter().filter(|t| t.is_alive()) {
                let tid = teams[tank.id()];
                match custom_sole_team {
                    None => custom_sole_team = Some(tid),
                    Some(prev) if prev != tid => {
                        custom_multiple_teams = true;
                        break;
                    }
                    _ => {}
                }
            }
        }

        let round_ended = if custom_teams.is_some() {
            !custom_multiple_teams
        } else if is_2v2 {
            red_alive == 0 || blue_alive == 0
        } else {
            self.tanks.iter().filter(|tank| tank.is_alive()).count() <= 1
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
            RoundPhase::Playing => RoundPhase::Playing,
            RoundPhase::Aftermath { ticks_left: 1 } => {
                if let Some(teams) = custom_teams {
                    if !custom_multiple_teams {
                        if let Some(win_team) = custom_sole_team {
                            for slot in 0..self.tanks.len() {
                                if teams[slot] == win_team {
                                    self.scores[slot] += 1;
                                }
                            }
                        }
                    }
                } else if is_2v2 {
                    if red_alive > 0 && blue_alive == 0 {
                        self.scores[0] += 1;
                    } else if blue_alive > 0 && red_alive == 0 {
                        self.scores[2] += 1;
                    }
                } else {
                    let mut survivors = self.tanks.iter().filter(|tank| tank.is_alive());
                    if let (Some(winner), None) = (survivors.next(), survivors.next()) {
                        self.scores[winner.id()] += 1;
                    }
                }
                RoundPhase::Frozen {
                    ticks_left: FROZEN_TICKS,
                }
            }
            RoundPhase::Aftermath { ticks_left } => RoundPhase::Aftermath {
                ticks_left: ticks_left.saturating_sub(1),
            },
            RoundPhase::Frozen { ticks_left: 1 } => {
                self.bullets.clear();
                self.skid_particles.clear();
                self.special = SpecialWeapons::new(self.tanks.len());
                self.crates.clear();
                // The cleanup frame also consumes the first reset tick.
                RoundPhase::Reset {
                    ticks_left: RESET_TICKS - 1,
                }
            }
            RoundPhase::Frozen { ticks_left } => RoundPhase::Frozen {
                ticks_left: ticks_left.saturating_sub(1),
            },
            RoundPhase::Reset { ticks_left: 1 } => return self.restart_round(),
            RoundPhase::Reset { ticks_left } => RoundPhase::Reset {
                ticks_left: ticks_left.saturating_sub(1),
            },
        };
        Ok(())
    }

    fn step_simulation_into(&mut self, inputs: &[TankInput], hits: &mut Vec<Hit>) {
        // AS1 先取得本帧的 clip 列表。新建弹体立即可见，从下一帧才开始推进。
        let existing_bullets = self.bullets.len();
        let existing_specials = self.special.frame_start();
        let existing_particles = self.skid_particles.len();
        let mut skid_effects = SkidEffects {
            rng: &mut self.rng,
            particles: &mut self.skid_particles,
        };
        for tank in &mut self.tanks {
            tank.last_skid_step = crate::tank::TransientSkidStep(None);
        }
        for (tank, &input) in self.tanks.iter_mut().zip(inputs) {
            if tank.is_alive()
                && !self.special.locks_control(tank)
                && !tank.equipment_locks_control()
            {
                if let Some(target) = self.mouse_aim.0[tank.id()] {
                    tank.advance_classic_mouse(
                        &self.maze,
                        input,
                        target,
                        self.settings.use_smooth_collision,
                        &mut skid_effects,
                    );
                } else {
                    tank.advance(
                        &self.maze,
                        input,
                        self.settings.use_smooth_collision,
                        &mut skid_effects,
                    );
                }
            }
        }
        self.special.sample_aimers(&self.maze, &self.tanks);
        for (tank, &input) in self.tanks.iter_mut().zip(inputs) {
            let pulled = input.fire && !tank.trigger_pressed;
            let mut bullet_blocked_by_limit = false;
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
                    let bullet = Bullet::fire(tank, &self.maze);
                    self.last_events.0.push(SimEvent::WeaponFired {
                        owner: tank.id(),
                        weapon: WeaponKind::Bullet,
                        position: bullet.position(),
                        angle_deg: tank.pose().angle_deg,
                    });
                    self.bullets.push(bullet);
                } else {
                    // 原版 4399 gameTank.as:553-560：普通弹已满额时不锁存 trigger，空出弹位后按住即自动击发一发。
                    bullet_blocked_by_limit = true;
                }
            }
            tank.trigger_pressed = input.fire && !bullet_blocked_by_limit;
            self.special.handle_trigger(
                tank,
                &self.maze,
                pulled,
                input.fire,
                &mut self.rng,
                &mut self.last_events.0,
            );
        }
        self.crates
            .advance(&self.maze, &mut self.tanks, &mut self.last_events.0);

        let custom_teams = self.custom_teams;
        let tanks = &mut self.tanks;
        let events = &mut self.last_events.0;
        self.special.steer_remotes(tanks, inputs, existing_specials);
        let hits_before_toro = hits.len();
        // 全友伤统一规则（docs/DECISIONS.md）：所有武器含蛮牛均开启友军伤害，队友仅用于同队胜负、颜色与 AI 识别。
        self.special.advance_equipment(
            &self.maze,
            tanks,
            self.settings.use_smooth_collision,
            hits,
            &mut SkidEffects {
                rng: &mut self.rng,
                particles: &mut self.skid_particles,
            },
            None,
        );
        for &hit in &hits[hits_before_toro..] {
            let victim=&tanks[hit.victim];
            self.last_events.2[hit.victim]=Some((victim.weapon(),victim.equipment()));
            events.push(SimEvent::Kill {
                owner: hit.owner,
                victim: hit.victim,
                weapon: KillWeapon::ElToro,
            });
        }
        for tank in &mut *tanks {
            let alive = tank.is_alive();
            tank.equipment.advance_shield(alive);
        }
        let hits_before_bullets = hits.len();
        retain_existing(&mut self.bullets, existing_bullets, |bullet| {
            bullet.advance(&self.maze, tanks, hits, events, custom_teams.as_ref())
        });
        for &hit in &hits[hits_before_bullets..] {
            events.push(SimEvent::Kill {
                owner: hit.owner,
                victim: hit.victim,
                weapon: KillWeapon::Bullet,
            });
        }
        self.special.advance_with_teams(
            &self.maze,
            tanks,
            &mut self.rng,
            hits,
            events,
            existing_specials,
            custom_teams.as_ref(),
        );
        for hit in &hits[hits_before_bullets..] {
            let victim=&tanks[hit.victim];
            self.last_events.2[hit.victim]=Some((victim.weapon(),victim.equipment()));
        }
        retain_existing(&mut self.skid_particles, existing_particles, |particle| {
            particle.advance(&self.maze.drawn_walls(), &mut self.rng)
        });
        for tank in tanks {
            let alive = tank.is_alive();
            tank.equipment.finish_tick(alive);
        }
        if self.mode() != crate::MatchMode::Classic {return;}
        self.last_events.1 = self.crates.advance_spawn_timer(
            &self.maze,
            &self.tanks,
            &mut self.rng,
            &mut self.last_events.0,
        );
    }
}

pub(crate) fn same_team(
    _custom_teams: Option<&[u8; MAX_TANKS]>,
    _tank_count: usize,
    _owner: TankId,
    _victim: TankId,
) -> bool {
    // 原版 4399 规则与当前所有显式编队模式（FFA / 2v2 / 自定义编队）均开启友军伤害；
    // 全友伤规则：所有武器与蛮牛冲锋均对队友生效；组队仅决定同队胜负结算、颜色与 AI 友军识别。
    false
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
            Battle::new_random_round(MAX_TANKS + 1, BattleSettings::default(), None, 10),
            Err(BattleError::InvalidTankCount {
                count: MAX_TANKS + 1
            })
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
    fn battle_state_bytes_round_trip_matches_future_simulation_bit_exact() {
        let mut passages = Vec::new();
        for x in 0..8u32 {
            for y in 0..6u32 {
                if x + 1 < 8 {
                    passages.push((Cell::new(x, y), Cell::new(x + 1, y)));
                }
                if y + 1 < 6 {
                    passages.push((Cell::new(x, y), Cell::new(x, y + 1)));
                }
            }
        }
        let maze = Maze::from_passages(8, 6, &passages).unwrap();
        let spawns = [
            TankPose::new(maze.cell_center(Cell::new(1, 1)).unwrap(), 90.0),
            TankPose::new(maze.cell_center(Cell::new(6, 1)).unwrap(), 180.0),
            TankPose::new(maze.cell_center(Cell::new(1, 4)).unwrap(), 0.0),
            TankPose::new(maze.cell_center(Cell::new(6, 4)).unwrap(), 270.0),
        ];
        let options = BattleSettings::default().with_crates(CrateSettings::new(4, 0.25));
        let mut original = Battle::new_with_options(maze, options, &spawns).unwrap();

        // 覆盖 Gatling、Laser、Mine、DeathRay、Frag、RcMissile、Shield、ElToro 与普通弹/道具箱
        assert!(original.set_equipment(0, Some(EquipmentKind::Shield)));
        assert!(original.set_equipment(1, Some(EquipmentKind::ElToro)));
        assert!(original.debug_set_weapon(0, WeaponKind::Gatling));
        assert!(original.debug_set_weapon(2, WeaponKind::Mine));
        assert!(original.debug_set_weapon(3, WeaponKind::Frag));
        original.debug_spawn_crate();

        let make_inputs = |tick: u32| -> [TankInput; 4] {
            [
                TankInput {
                    forward: tick % 5 < 3,
                    backward: false,
                    left: tick % 9 < 2,
                    right: tick % 11 == 0,
                    fire: tick < 45 || (55..75).contains(&tick) || tick % 17 == 0,
                },
                TankInput {
                    forward: tick % 4 < 2,
                    backward: tick % 13 == 0,
                    left: false,
                    right: tick % 7 < 3,
                    fire: tick == 5 || tick % 21 == 0,
                },
                TankInput {
                    forward: tick % 6 < 4,
                    backward: false,
                    left: tick % 8 < 2,
                    right: false,
                    fire: tick == 2 || tick == 10 || tick == 30 || tick == 60 || tick % 19 == 0,
                },
                TankInput {
                    forward: tick % 5 < 2,
                    backward: tick % 11 < 2,
                    left: tick % 7 == 0,
                    right: tick % 9 < 2,
                    fire: tick == 3 || tick == 22 || tick == 48 || tick == 70 || tick % 23 == 0,
                },
            ]
        };

        for tick in 0..80u32 {
            if tick == 25 {
                if original.tanks()[1].is_alive() {
                    original.debug_set_weapon(1, WeaponKind::Laser);
                }
                if original.tanks()[3].is_alive() {
                    original.debug_set_weapon(3, WeaponKind::RcMissile);
                    original.set_remote_aim(3, Some(Point::new(260.0, 180.0)));
                }
            }
            if tick == 45 && original.tanks()[2].is_alive() {
                original.debug_set_weapon(2, WeaponKind::DeathRay);
            }
            if tick == 65 {
                if original.tanks()[0].is_alive() {
                    original.debug_set_weapon(0, WeaponKind::Homing);
                }
                original.set_remote_aim(3, None);
            }
            let inputs = make_inputs(tick);
            original.step(&inputs).unwrap();
            assert_eq!(original.state_checksum(), original.snapshot().state_checksum());
        }

        let bytes = original.to_state_bytes();
        let mut restored = Battle::from_state_bytes(&bytes).expect("state bytes must decode");
        assert_eq!(restored.state_checksum(), original.state_checksum());
        assert_eq!(restored.snapshot(), original.snapshot());

        for tick in 80..180u32 {
            let inputs = make_inputs(tick);
            let rep_orig = original.step(&inputs).unwrap();
            let rep_rest = restored.step(&inputs).unwrap();
            assert_eq!(rep_rest.tick, rep_orig.tick);
            assert_eq!(rep_rest.hits, rep_orig.hits, "hits diverged at tick {tick}");
            assert_eq!(
                restored.state_checksum(),
                original.state_checksum(),
                "checksum diverged at tick {tick}"
            );
            assert_eq!(
                restored.state_checksum(),
                restored.snapshot().state_checksum(),
                "Battle vs RenderSnapshot checksum diverged at tick {tick}"
            );
        }
    }

    #[test]
    fn step_into_snapshot_into_gatling_state_and_eight_tanks_work() {
        let maze_opts = Some(MazeOptions {
            width: 8,
            height: 6,
            open_dead_ends: true,
        });
        let mut a =
            Battle::new_random_round(MAX_TANKS, BattleSettings::default(), maze_opts, 4399)
                .unwrap();
        let mut b = a.clone();
        assert_eq!(a.tanks().len(), MAX_TANKS);
        assert_eq!(a.scores().len(), MAX_TANKS);

        a.debug_set_weapon(0, WeaponKind::Gatling);
        b.debug_set_weapon(0, WeaponKind::Gatling);
        assert_eq!(a.gatling_state(0), None);

        let mut reusable_snap = a.snapshot();
        let mut hits = Vec::new();
        for tick in 0..40u32 {
            let mut inputs = [TankInput::default(); MAX_TANKS];
            inputs[0].fire = true;
            inputs[1].forward = tick % 2 == 0;
            inputs[2].right = tick % 3 == 0;
            let report = a.step(&inputs).unwrap();
            let tick_b = b.step_into(&inputs, &mut hits).unwrap();
            assert_eq!(tick_b, report.tick);
            assert_eq!(hits, report.hits);
            b.snapshot_into(&mut reusable_snap);
            assert_eq!(reusable_snap, a.snapshot());
            assert_eq!(b.state_checksum(), reusable_snap.state_checksum());
            if tick == 0 {
                assert_eq!(a.gatling_state(0), Some((10, 69)));
            }
        }
    }

    #[test]
    fn shield_matches_original_4399_without_grace_frames() {
        let maze = Maze::from_passages(
            5,
            3,
            &[(Cell::new(1, 1), Cell::new(2, 1)), (Cell::new(2, 1), Cell::new(3, 1))],
        )
        .unwrap();
        let left = maze.cell_center(Cell::new(1, 1)).unwrap();
        let right = maze.cell_center(Cell::new(3, 1)).unwrap();
        let spawns = [TankPose::new(left, 90.0), TankPose::new(right, 270.0)];

        // 1) Pure 4399 Shield has NO all-damage absorption or grace frames: Laser pierces Shield immediately.
        let mut b = Battle::new(maze.clone(), BattleSettings::default(), &spawns).unwrap();
        // Pure 4399 Shield rules: shields deflect normal bullets up to 2 hits without grace frames.
        assert!(b.set_equipment(1, Some(EquipmentKind::Shield)));
        assert!(b.debug_set_weapon(0, WeaponKind::Laser));
        for _ in 0..35 {
            b.step(&[TankInput::default(), TankInput::default()]).unwrap();
        }
        let mut fire_p0 = [TankInput::default(), TankInput::default()];
        fire_p0[0].fire = true;
        let mut laser_killed = false;
        for _ in 0..12 {
            let rep = b.step(&fire_p0).unwrap();
            if rep.hits.iter().any(|h| h.victim == 1) {
                laser_killed = true;
                break;
            }
            fire_p0[0].fire = false;
        }
        assert!(laser_killed, "Pure 4399 Laser must pierce Shield without grace frames");

        // 2) Original 4399 Shield reflects normal bullets cleanly up to 2 impacts without grace frames.
        let mut b2 = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        assert!(b2.set_equipment(1, Some(EquipmentKind::Shield)));
        for _ in 0..35 {
            b2.step(&[TankInput::default(), TankInput::default()]).unwrap();
        }
        assert_eq!(b2.tanks()[1].equipment.shield_impacts_left(), 2);
        let mut inp = [TankInput::default(), TankInput::default()];
        inp[0].fire = true;
        for _ in 0..25 {
            b2.step(&inp).unwrap();
            inp[0].fire = false;
        }
        assert!(b2.tanks()[1].is_alive(), "Shield must deflect normal bullet");
        assert!(
            b2.tanks()[1].equipment.shield_impacts_left() < 2,
            "Deflected normal bullet must record shield impact"
        );
    }

    #[test]
    fn custom_teams_6p_2v2v2_rc_missile_and_bullet_hit_slot2_vs_slot1() {
        // 回归测试：6 人自定义 2v2v2 (0,0,1,1,2,2) 下，Slot 2 (蓝) 发射的遥控导弹与普通弹
        // 必须正常命中 Slot 1 (红)，绝不可误套旧版 6 人 3v3 (<3) 友军免疫！
        let maze = Maze::from_passages(
            6,
            2,
            &[
                (Cell::new(0, 0), Cell::new(1, 0)),
                (Cell::new(1, 0), Cell::new(2, 0)),
                (Cell::new(2, 0), Cell::new(3, 0)),
                (Cell::new(3, 0), Cell::new(4, 0)),
                (Cell::new(4, 0), Cell::new(5, 0)),
                (Cell::new(0, 1), Cell::new(1, 1)),
                (Cell::new(1, 1), Cell::new(2, 1)),
                (Cell::new(2, 1), Cell::new(3, 1)),
                (Cell::new(3, 1), Cell::new(4, 1)),
                (Cell::new(4, 1), Cell::new(5, 1)),
            ],
        )
        .unwrap();
        let spawns = [
            TankPose::new(maze.cell_center(Cell::new(0, 1)).unwrap(), 90.0), // Slot 0: Red
            TankPose::new(maze.cell_center(Cell::new(3, 0)).unwrap(), 270.0), // Slot 1: Red (target!)
            TankPose::new(maze.cell_center(Cell::new(1, 0)).unwrap(), 90.0), // Slot 2: Blue (shooter!)
            TankPose::new(maze.cell_center(Cell::new(2, 1)).unwrap(), 90.0), // Slot 3: Blue
            TankPose::new(maze.cell_center(Cell::new(4, 1)).unwrap(), 90.0), // Slot 4: Green
            TankPose::new(maze.cell_center(Cell::new(5, 1)).unwrap(), 90.0), // Slot 5: Green
        ];

        // 1) 显式 2v2v2 下：Slot 2 遥控导弹必须直接命中并击杀 Slot 1；普通 6 人局也无隐式 3v3 免友伤。
        let mut b = Battle::new(maze.clone(), BattleSettings::default(), &spawns).unwrap();
        b.set_custom_teams(&[0, 0, 1, 1, 2, 2]).unwrap();
        assert!(!same_team(b.custom_teams.as_ref(), 6, 2, 1));
        assert!(!same_team(None, 6, 2, 1));

        assert!(b.debug_set_weapon(2, WeaponKind::RcMissile));
        let mut inputs = [TankInput::default(); 6];
        inputs[2].fire = true;
        let mut killed = false;
        for _ in 0..80 {
            let rep = b.step(&inputs).unwrap();
            inputs[2].fire = false;
            if rep.hits.iter().any(|h| h.owner == 2 && h.victim == 1) {
                killed = true;
                break;
            }
        }
        assert!(killed, "In 6p 2v2v2 custom teams, Slot 2 RcMissile must kill Slot 1");

        // 2) 显式 2v2v2 下：Slot 2 普通子弹同样必须击杀 Slot 1
        let mut b2 = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        b2.set_custom_teams(&[0, 0, 1, 1, 2, 2]).unwrap();
        inputs[2].fire = true;
        let mut bullet_killed = false;
        for _ in 0..60 {
            let rep = b2.step(&inputs).unwrap();
            inputs[2].fire = false;
            if rep.hits.iter().any(|h| h.owner == 2 && h.victim == 1) {
                bullet_killed = true;
                break;
            }
        }
        assert!(bullet_killed, "In 6p 2v2v2 custom teams, Slot 2 Bullet must kill Slot 1");
    }

    #[test]
    fn sim_events_cover_weapons_bullets_crates_mines_shield_toro_and_preserve_state_roundtrip() {
        let maze = corridor(16);
        let scale = maze.scale();
        let spawns = [
            TankPose::new(maze.cell_center(Cell::new(1, 0)).unwrap(), 90.0),
            TankPose::new(maze.cell_center(Cell::new(14, 0)).unwrap(), 270.0),
        ];
        let options = BattleSettings::default().with_crates(CrateSettings::new(3, 0.01));
        let mut battle = Battle::new_with_options(maze.clone(), options, &spawns).unwrap();
        let idle = [TankInput::default(); 2];
        let mut fire0 = idle;
        fire0[0].fire = true;

        // 1. Bullet WeaponFired -> BulletBounced (off wall) -> BulletExpired
        battle.tanks[0] = Tank::new(
            0,
            TankPose::new(maze.cell_center(Cell::new(1, 0)).unwrap(), 0.0),
            scale,
        );
        battle.step(&fire0).unwrap();
        assert!(battle.last_events().iter().any(|ev| matches!(
            ev,
            SimEvent::WeaponFired {
                owner: 0,
                weapon: WeaponKind::Bullet,
                ..
            }
        )));
        // Round-trip state bytes while last_events is non-empty must remain equal & bit-exact.
        let bytes = battle.to_state_bytes();
        let restored = Battle::from_state_bytes(&bytes).unwrap();
        assert_eq!(restored, battle);
        assert_eq!(restored.state_checksum(), battle.state_checksum());
        assert!(restored.last_events().is_empty());

        // Move tank 0 out of the way so its bullet bounces off top/bottom walls and expires.
        battle.tanks[0] = Tank::new(
            0,
            TankPose::new(maze.cell_center(Cell::new(4, 0)).unwrap(), 90.0),
            scale,
        );
        let mut saw_bounce = false;
        let mut saw_expired = false;
        let mut saw_crate_spawned = false;
        let mut saw_crate_landed = false;
        for _ in 0..260 {
            battle.step(&idle).unwrap();
            for ev in battle.last_events() {
                match ev {
                    SimEvent::BulletBounced { owner: 0, .. } => saw_bounce = true,
                    SimEvent::BulletExpired { owner: 0, .. } => saw_expired = true,
                    SimEvent::CrateSpawned { .. } => saw_crate_spawned = true,
                    SimEvent::CrateLanded { .. } => saw_crate_landed = true,
                    _ => {}
                }
            }
            if saw_bounce && saw_expired && saw_crate_spawned && saw_crate_landed {
                break;
            }
        }
        assert!(saw_bounce, "expected BulletBounced event");
        assert!(saw_expired, "expected BulletExpired event");
        assert!(saw_crate_spawned, "expected CrateSpawned event");
        assert!(saw_crate_landed, "expected CrateLanded event");

        // 2. CratePicked: teleport tank 0 onto an existing crate and step.
        let crate_pos = battle.snapshot().crates()[0].position;
        battle.tanks[0] = Tank::new(0, TankPose::new(crate_pos, 90.0), scale);
        battle.step(&idle).unwrap();
        assert!(
            battle
                .last_events()
                .iter()
                .any(|ev| matches!(ev, SimEvent::CratePicked { picker: 0, .. })),
            "expected CratePicked event, got {:?}",
            battle.last_events()
        );
        // Next idle tick clears prior events (or only emits new ones).
        let prev_count = battle.last_events().len();
        assert!(prev_count > 0);
        battle.restart_round().unwrap();
        assert!(
            battle.last_events().is_empty(),
            "restart_round must clear last_events"
        );

        // 3. Special weapons WeaponFired + Detonated + MineSettled + MineArmed + ShieldHit + ToroChargeStart
        let mut b = Battle::new(maze.clone(), BattleSettings::default(), &spawns).unwrap();
        // Laser
        assert!(b.debug_set_weapon(0, WeaponKind::Laser));
        b.step(&fire0).unwrap();
        assert!(b.last_events().iter().any(|ev| matches!(
            ev,
            SimEvent::WeaponFired {
                owner: 0,
                weapon: WeaponKind::Laser,
                ..
            }
        )));
        b.step(&idle).unwrap();
        assert!(
            !b.last_events().iter().any(|ev| matches!(
                ev,
                SimEvent::WeaponFired {
                    weapon: WeaponKind::Laser,
                    ..
                }
            )),
            "events must clear at start of each step_into"
        );

        // Frag fire + manual detonation
        assert!(b.debug_set_weapon(0, WeaponKind::Frag));
        b.step(&fire0).unwrap();
        assert!(b.last_events().iter().any(|ev| matches!(
            ev,
            SimEvent::WeaponFired {
                owner: 0,
                weapon: WeaponKind::Frag,
                ..
            }
        )));
        b.step(&idle).unwrap();
        b.step(&fire0).unwrap();
        assert!(b.last_events().iter().any(|ev| matches!(
            ev,
            SimEvent::Detonated {
                owner: 0,
                weapon: KillWeapon::Frag,
                ..
            }
        )));

        // Gatling round (fresh battle so Frag fragments don't interfere and trigger is unpressed)
        let mut bg = Battle::new(maze.clone(), BattleSettings::default(), &spawns).unwrap();
        assert!(bg.debug_set_weapon(0, WeaponKind::Gatling));
        let mut saw_gatling = false;
        for _ in 0..20 {
            bg.step(&fire0).unwrap();
            if bg.last_events().iter().any(|ev| matches!(
                ev,
                SimEvent::WeaponFired {
                    owner: 0,
                    weapon: WeaponKind::Gatling,
                    ..
                }
            )) {
                saw_gatling = true;
                break;
            }
        }
        assert!(saw_gatling, "expected Gatling WeaponFired event");

        // Homing
        bg.step(&idle).unwrap();
        assert!(bg.debug_set_weapon(0, WeaponKind::Homing));
        bg.step(&fire0).unwrap();
        assert!(bg.last_events().iter().any(|ev| matches!(
            ev,
            SimEvent::WeaponFired {
                owner: 0,
                weapon: WeaponKind::Homing,
                ..
            }
        )));

        // RcMissile
        bg.step(&idle).unwrap();
        assert!(bg.debug_set_weapon(0, WeaponKind::RcMissile));
        bg.step(&fire0).unwrap();
        assert!(bg.last_events().iter().any(|ev| matches!(
            ev,
            SimEvent::WeaponFired {
                owner: 0,
                weapon: WeaponKind::RcMissile,
                ..
            }
        )));

        // DeathRay
        bg.step(&idle).unwrap();
        assert!(bg.debug_set_weapon(0, WeaponKind::DeathRay));
        bg.step(&fire0).unwrap();
        assert!(bg.last_events().iter().any(|ev| matches!(
            ev,
            SimEvent::WeaponFired {
                owner: 0,
                weapon: WeaponKind::DeathRay,
                ..
            }
        )));

        // Mine: WeaponFired -> MineSettled -> MineArmed -> Detonated
        let mut bm = Battle::new(maze.clone(), BattleSettings::default(), &spawns).unwrap();
        assert!(bm.debug_set_weapon(0, WeaponKind::Mine));
        bm.step(&fire0).unwrap();
        assert!(bm.last_events().iter().any(|ev| matches!(
            ev,
            SimEvent::WeaponFired {
                owner: 0,
                weapon: WeaponKind::Mine,
                ..
            }
        )));
        let mut saw_settled = false;
        let mut saw_armed = false;
        let mut saw_mine_det = false;
        for tick in 0..45 {
            if tick == 22 {
                // Place tank 1 on top of the settled mine to arm it
                let mpos = bm.snapshot().mines()[0].position;
                bm.tanks[1] = Tank::new(1, TankPose::new(mpos, 270.0), scale);
            } else if tick == 24 {
                // Move tank 1 off the mine so countdown starts and detonates
                bm.tanks[1] = Tank::new(
                    1,
                    TankPose::new(maze.cell_center(Cell::new(14, 0)).unwrap(), 270.0),
                    scale,
                );
            }
            bm.step(&idle).unwrap();
            for ev in bm.last_events() {
                match ev {
                    SimEvent::MineSettled { owner: 0, .. } => saw_settled = true,
                    SimEvent::MineArmed { owner: 0, .. } => saw_armed = true,
                    SimEvent::Detonated {
                        owner: 0,
                        weapon: KillWeapon::Mine,
                        ..
                    } => saw_mine_det = true,
                    _ => {}
                }
            }
        }
        assert!(saw_settled, "expected MineSettled event");
        assert!(saw_armed, "expected MineArmed event");
        assert!(saw_mine_det, "expected Mine Detonated event");

        // ShieldHit (bullet deflected by shield) + ToroChargeStart
        let close_spawns = [
            TankPose::new(maze.cell_center(Cell::new(2, 0)).unwrap(), 90.0),
            TankPose::new(maze.cell_center(Cell::new(4, 0)).unwrap(), 270.0),
        ];
        let mut bs = Battle::new(maze, BattleSettings::default(), &close_spawns).unwrap();
        assert!(bs.set_equipment(1, Some(EquipmentKind::Shield)));
        for _ in 0..35 {
            bs.step(&idle).unwrap();
        }
        bs.step(&fire0).unwrap();
        let mut saw_shield_hit = false;
        for _ in 0..30 {
            bs.step(&idle).unwrap();
            if bs
                .last_events()
                .iter()
                .any(|ev| matches!(ev, SimEvent::ShieldHit { owner: 1, .. }))
            {
                saw_shield_hit = true;
                break;
            }
        }
        assert!(saw_shield_hit, "expected ShieldHit event");

        // ToroChargeStart
        assert!(bs.set_equipment(0, Some(EquipmentKind::ElToro)));
        bs.step(&fire0).unwrap();
        assert!(bs
            .last_events()
            .iter()
            .any(|ev| matches!(ev, SimEvent::ToroChargeStart { owner: 0, .. })));
        let bs_bytes = bs.to_state_bytes();
        assert_eq!(Battle::from_state_bytes(&bs_bytes).unwrap(), bs);
    }

    #[test]
    fn six_player_ffa_does_not_end_early_as_implicit_3v3() {
        let maze = corridor(6);
        let spawns: Vec<_> = (0..6)
            .map(|i| TankPose::new(maze.cell_center(Cell::new(i, 0)).unwrap(), 90.0))
            .collect();
        let mut ffa = Battle::new(maze.clone(), BattleSettings::default(), &spawns).unwrap();
        assert_eq!(ffa.team_of(0), None);
        assert_eq!(ffa.team_of(5), None);
        assert_eq!(ffa.snapshot().team_of(0), None);
        // Eliminate slots 3, 4, 5 — in FFA slots 0, 1, 2 are still alive so round MUST continue!
        for slot in 3..6 {
            ffa.tanks[slot].alive = false;
        }
        ffa.step(&[TankInput::default(); 6]).unwrap();
        assert_eq!(
            ffa.phase(),
            RoundPhase::Playing,
            "6P FFA must keep playing when 3 tanks remain on slots 0..3"
        );

        // Explicit 3v3 via set_custom_teams DOES end the round when Team 1 is eliminated.
        let mut team3v3 = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        team3v3.set_custom_teams(&[0, 0, 0, 1, 1, 1]).unwrap();
        for slot in 3..6 {
            team3v3.tanks[slot].alive = false;
        }
        team3v3.step(&[TankInput::default(); 6]).unwrap();
        assert!(
            matches!(team3v3.phase(), RoundPhase::Aftermath { .. }),
            "Explicit 3v3 must enter Aftermath when team 1 is eliminated"
        );
    }

    #[test]
    fn team_mode_uses_full_friendly_fire_for_bullets_and_el_toro() {
        let maze = corridor(8);
        let spawns = [
            TankPose::new(maze.cell_center(Cell::new(1, 0)).unwrap(), 90.0), // Slot 0 (Red)
            TankPose::new(maze.cell_center(Cell::new(2, 0)).unwrap(), 90.0), // Slot 1 (Red teammate)
            TankPose::new(maze.cell_center(Cell::new(3, 0)).unwrap(), 270.0), // Slot 2 (Blue enemy)
            TankPose::new(maze.cell_center(Cell::new(7, 0)).unwrap(), 270.0), // Slot 3 (Blue enemy)
        ];
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        battle.set_custom_teams(&[0, 0, 1, 1]).unwrap();
        assert!(battle.set_equipment(0, Some(EquipmentKind::ElToro)));
        let idle = [TankInput::default(); 4];
        let mut fire0 = idle;
        fire0[0].fire = true;
        battle.step(&fire0).unwrap();
        let mut hit_teammate = false;
        for _ in 0..40 {
            let report = battle.step(&idle).unwrap();
            if report.hits.iter().any(|h| h.owner == 0 && h.victim == 1) {
                hit_teammate = true;
                break;
            }
        }
        assert!(
            hit_teammate,
            "Under full friendly-fire rules, El Toro ramming also hits teammate Slot 1"
        );
    }

    #[test]
    fn sixteen_player_random_rounds_resample_small_dimensions_and_use_10_deg_spawn_angles() {
        for seed in 1..=50u64 {
            let battle =
                Battle::new_random_round(16, BattleSettings::default(), None, seed).unwrap();
            let (w, h) = battle.maze().dimensions();
            assert!(u64::from(w) * u64::from(h) >= 32);
            for tank in battle.tanks() {
                let angle = tank.pose().angle_deg;
                assert!(
                    (0.0..360.0).contains(&angle) && (angle % 10.0).abs() < 1e-9,
                    "seed {seed} tank {} angle {angle} is not a 10-deg multiple",
                    tank.id()
                );
            }
        }
    }

    #[test]
    fn holding_fire_at_bullet_limit_auto_fires_when_slot_opens() {
        let maze = corridor(32);
        let spawns = [
            TankPose::new(maze.cell_center(Cell::new(1, 0)).unwrap(), 90.0),
            TankPose::new(maze.cell_center(Cell::new(30, 0)).unwrap(), 270.0),
        ];
        let settings = BattleSettings {
            max_bullets: 1,
            ..BattleSettings::default()
        };
        let mut battle = Battle::new(maze, settings, &spawns).unwrap();
        let idle = [TankInput::default(); 2];
        let mut fire0 = idle;
        fire0[0].fire = true;

        // Press & release to fire bullet #1 (fills limit=1).
        battle.step(&fire0).unwrap();
        assert_eq!(battle.bullets().len(), 1);
        battle.step(&idle).unwrap();

        // Now press and HOLD fire while at 1/1 limit until bullet #1 expires after 250 ticks.
        let mut refired = false;
        for _ in 0..255 {
            battle.step(&fire0).unwrap();
            if battle
                .last_events()
                .iter()
                .any(|e| matches!(e, SimEvent::WeaponFired { owner: 0, weapon: WeaponKind::Bullet, .. }))
            {
                refired = true;
                break;
            }
        }
        assert!(
            refired,
            "holding fire at max_bullets must auto-fire one shot once a bullet slot frees"
        );
        // Continuing to hold fire after auto-firing MUST latch and NOT fire again immediately.
        battle.step(&fire0).unwrap();
        assert_eq!(battle.bullets().len(), 1);
    }

    #[test]
    fn mine_fragment_kill_attribution_survives_state_bytes_roundtrip() {
        let maze = corridor(8);
        let spawns = [
            TankPose::new(maze.cell_center(Cell::new(1, 0)).unwrap(), 90.0),
            TankPose::new(maze.cell_center(Cell::new(2, 0)).unwrap(), 270.0),
        ];
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        assert!(battle.debug_set_weapon(0, WeaponKind::Mine));
        let idle = [TankInput::default(); 2];
        let mut fire0 = idle;
        fire0[0].fire = true;
        battle.step(&fire0).unwrap();

        // Advance until mine arms, then walk tank 1 right into it until detonation spawns fragments.
        let mut detonated = false;
        for tick in 0..200 {
            let mut inp = idle;
            if tick >= 75 {
                inp[1].forward = true;
            }
            battle.step(&inp).unwrap();
            if battle
                .last_events()
                .iter()
                .any(|e| matches!(e, SimEvent::Detonated { weapon: KillWeapon::Mine, .. }))
            {
                detonated = true;
                break;
            }
        }
        assert!(detonated, "mine must detonate and emit fragments");
        assert!(battle
            .snapshot()
            .projectiles()
            .iter()
            .any(|p| p.kind == crate::ProjectileKind::Fragment));

        // Round-trip via TTST state bytes while mine fragments are in flight!
        let bytes = battle.to_state_bytes();
        let mut restored = Battle::from_state_bytes(&bytes).unwrap();
        let mut mine_kill = false;
        for _ in 0..30 {
            restored.step(&idle).unwrap();
            if restored.last_events().iter().any(|e| {
                matches!(
                    e,
                    SimEvent::Kill {
                        weapon: KillWeapon::Mine,
                        ..
                    }
                )
            }) {
                mine_kill = true;
                break;
            }
        }
        assert!(
            mine_kill,
            "mine fragment kill after TTST snapshot round-trip must still be attributed to KillWeapon::Mine"
        );
    }
}

#[cfg(test)]
mod mode_clock_tests {
    use super::*;
    #[test]
    fn t13_classic_drop_attempt_matches_the_actual_event_without_changing_state() {
        for cap in [0, 3] {
            let options = BattleSettings::default().with_crates(CrateSettings::new(cap,1.0));
            let mut b=Battle::new_configured_round(2,options,None,4399,false,false).unwrap();
            let idle=vec![TankInput::default();2];
            for t in 1..=550 {
                b.step(&idle).unwrap();
                if let Some(attempt)=b.last_drop_attempt() {
                    assert!((350..=550).contains(&t));
                    let n=b.last_events().iter().filter(|e|matches!(e,SimEvent::CrateSpawned{..})).count();
                    if cap==0 {assert_eq!(attempt,crate::DropAttempt::Full);}
                    else {assert_eq!(attempt,crate::DropAttempt::Placed(n));assert_eq!(n,1);}
                    let restored=Battle::from_state_bytes(&b.to_state_bytes()).unwrap();
                    assert_eq!(restored.last_drop_attempt(),None);
                    assert_eq!(restored.to_state_bytes(),b.to_state_bytes());
                    break;
                }
                assert!(t<550);
            }
        }
    }
    #[test]
    fn t12_death_precedes_first_drop_and_transition_resets_clock() {
        for n in [2,5] {
            let mut b=Battle::new_configured_round(n,BattleOptions::default(),None,4399,false,false).unwrap();
            b.start_mode(crate::MatchMode::Brawl,4399,0);
            let idle=vec![TankInput::default();n];
            for _ in 0..74 {b.step(&idle).unwrap();}
            let target=b.tanks[1].pose().position;
            b.bullets.push(Bullet::from_sim(0,target,Point::new(0.,0.),100));
            let report=b.step(&idle).unwrap();
            assert_eq!(report.hits[0].victim,1);
            if n==2 {
                assert!(matches!(b.phase(),RoundPhase::Aftermath{..}));
                while b.round_number()==1 {
                    assert!(b.snapshot().crates().is_empty());assert_eq!(b.last_drop_attempt(),None);
                    b.step(&idle).unwrap();
                }
                assert_eq!(b.brawl_elapsed(),Some(0));
                for _ in 0..74 {b.step(&idle).unwrap();assert_eq!(b.last_drop_attempt(),None);}
                b.step(&idle).unwrap();assert_eq!(b.last_drop_attempt(),Some(crate::DropAttempt::Placed(1)));
            } else {
                assert_eq!(b.crate_settings().max_crates(),5);
                assert_eq!(b.last_drop_attempt(),Some(crate::DropAttempt::Placed(2)));
            }
        }
    }
}
