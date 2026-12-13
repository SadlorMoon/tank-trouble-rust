//! 无头核心向表现层提供的只读数据。

use std::sync::Arc;

use crate::battle::{Battle, RoundPhase};
use crate::config::MAX_TANKS;
use crate::math::Point;
use crate::maze::{Maze, WallSegment};
use crate::tank::{first_hit_with_outline, CollisionPoints, TankId, TankPose};
use crate::{
    AimerSnapshot, CrateReward, CrateSnapshot, DeathRaySnapshot, EquipmentKind, EquipmentSnapshot,
    LaserSnapshot, MineSnapshot, ProjectileSnapshot, RemoteSignalSnapshot, ToroTrail, WeaponKind,
};

#[derive(Clone, Debug, PartialEq)]
pub struct TankSnapshot {
    pub id: TankId,
    pub pose: TankPose,
    pub alive: bool,
    pub score: u64,
    pub live_bullets: usize,
    pub collision_points: CollisionPoints,
    pub weapon: WeaponKind,
    pub mines_left: u32,
    pub control_locked: bool,
    pub tank_scale: f64,
    pub hull: [Point; 4],
    pub turret: [Point; 4],
    pub turret_profile: &'static [(f64, f64)],
    /// 当帧触发 `gameTank.as:125-154` 撞墙平滑脱困烟尘与深灰碎石时的单子步指令位移 `moveSize`。
    pub skid_move_step: Option<f64>,
    /// Actual horn contacts this tick: (contact point, reflected bullet substep velocity).
    pub toro_hits: Vec<(Point, Point)>,
    pub toro_wall_crash: bool,
    /// 加特林电机是否处于预热、连射或松键减速旋转期（`gatling.as:17-82`）。
    pub gatling_spinning: bool,
    /// 追踪导弹或遥控导弹已发射升空（`homing_spent` / `remote_spent` 空弹架状态）。
    pub missile_launched: bool,
}

impl TankSnapshot {
    /// 用快照公开的武器轮廓查询指定姿态下的线段命中比例。
    pub fn hit_fraction_at(&self, pose: TankPose, from: Point, to: Point) -> Option<f64> {
        first_hit_with_outline(
            pose,
            self.tank_scale,
            self.turret_profile,
            from,
            to.offset(from, -1.0),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BulletSnapshot {
    pub owner: TankId,
    pub position: Point,
    pub velocity: Point,
}

/// 一个逻辑 tick 对应的表现数据。墙段以不可变切片共享。
#[derive(Clone, Debug, PartialEq)]
pub struct RenderSnapshot {
    tick: u64,
    round_number: u64,
    phase: RoundPhase,
    team_2v2: bool,
    custom_teams: Option<[u8; crate::MAX_TANKS]>,
    /// 仅供显示：各席外观色板编号（作者在 bot.json 里选的颜色），由客户端写入；
    /// 不进校验和，不进任何 bot 观测，战斗快照刷新时保留原值。
    seat_palette: Option<[u8; crate::MAX_TANKS]>,
    dimensions: (u32, u32),
    scale: f64,
    wall_thickness: f64,
    walls: Arc<[WallSegment]>,
    tanks: Vec<TankSnapshot>,
    bullets: Vec<BulletSnapshot>,
    crates: Vec<CrateSnapshot>,
    crate_rewards: Vec<CrateReward>,
    crate_weapons: Vec<WeaponKind>,
    projectiles: Vec<ProjectileSnapshot>,
    lasers: Vec<LaserSnapshot>,
    aimers: Vec<AimerSnapshot>,
    remote_signals: Vec<RemoteSignalSnapshot>,
    death_rays: Vec<DeathRaySnapshot>,
    mines: Vec<MineSnapshot>,
    equipment: Vec<EquipmentSnapshot>,
    toro_trails: Vec<ToroTrail>,
}

impl RenderSnapshot {
    /// `tick` 由调用方的固定步长模拟提供，初态约定为零。
    pub fn capture(maze: &Maze, tick: u64) -> Self {
        Self {
            tick,
            round_number: 0,
            phase: RoundPhase::Playing,
            team_2v2: false,
            custom_teams: None,
            seat_palette: None,
            dimensions: maze.dimensions(),
            scale: maze.scale(),
            wall_thickness: maze.wall_thickness(),
            walls: maze.shared_wall_segments(),
            tanks: Vec::new(),
            bullets: Vec::new(),
            crates: Vec::new(),
            crate_rewards: Vec::new(),
            crate_weapons: Vec::new(),
            projectiles: Vec::new(),
            lasers: Vec::new(),
            aimers: Vec::new(),
            remote_signals: Vec::new(),
            death_rays: Vec::new(),
            mines: Vec::new(),
            equipment: Vec::new(),
            toro_trails: Vec::new(),
        }
    }

    pub fn capture_battle(battle: &Battle) -> Self {
        let mut snapshot = Self::capture(battle.maze(), battle.tick());
        snapshot.capture_battle_into(battle);
        snapshot
    }

    /// 复用已有 `RenderSnapshot` 的所有内部 `Vec` 容量刷新当前帧快照，消除稳态堆分配。
    pub fn capture_battle_into(&mut self, battle: &Battle) {
        let maze = battle.maze();
        self.tick = battle.tick();
        self.round_number = battle.round_number();
        self.phase = battle.phase();
        self.team_2v2 = battle.is_team_2v2();
        self.custom_teams = battle.custom_teams();
        self.dimensions = maze.dimensions();
        self.scale = maze.scale();
        self.wall_thickness = maze.wall_thickness();
        if !std::ptr::eq(self.walls.as_ref(), maze.wall_segments()) {
            self.walls = maze.shared_wall_segments();
        }
        self.tanks.clear();
        self.bullets.clear();
        self.crates.clear();
        self.crate_rewards.clear();
        self.crate_weapons.clear();
        self.projectiles.clear();
        self.lasers.clear();
        self.aimers.clear();
        self.remote_signals.clear();
        self.death_rays.clear();
        self.mines.clear();
        self.equipment.clear();
        self.toro_trails.clear();
        if matches!(self.phase, RoundPhase::Reset { .. }) {
            return;
        }
        let scores = battle.scores();
        self.tanks.extend(battle.tanks().iter().map(|tank| {
            let [hull, turret] = tank.hitbox_corners();
            TankSnapshot {
                id: tank.id(),
                pose: tank.pose(),
                alive: tank.is_alive(),
                score: scores[tank.id()],
                live_bullets: 0,
                collision_points: tank.collision_points_inline(),
                weapon: tank.weapon(),
                mines_left: tank.mines_left,
                control_locked: battle.special.locks_control(tank)
                    || (tank.is_alive() && tank.equipment_locks_control()),
                tank_scale: tank.tank_scale(),
                hull,
                turret,
                turret_profile: tank.turret_outline(),
                skid_move_step: tank.last_skid_step.0,
                toro_hits: tank.toro_visuals.hits.clone(),
                toro_wall_crash: tank.toro_visuals.wall_crash,
                gatling_spinning: battle.special.is_gatling_spinning(tank.id()),
                missile_launched: tank.missile_launched,
            }
        }));
        self.bullets.extend(battle.bullets().iter().map(|bullet| BulletSnapshot {
            owner: bullet.owner(),
            position: bullet.position(),
            velocity: bullet.velocity(),
        }));
        for bullet in &self.bullets {
            self.tanks[bullet.owner].live_bullets += 1;
        }
        for (crate_view, reward) in battle.crates.views() {
            self.crates.push(crate_view);
            self.crate_rewards.push(reward);
            if let CrateReward::Weapon(weapon) = reward {
                self.crate_weapons.push(weapon);
            }
        }
        self.projectiles.extend(battle.special.projectiles());
        self.lasers.extend(battle.special.lasers());
        self.remote_signals
            .extend(battle.special.remote_signals(battle.tanks(), self.scale));
        self.death_rays
            .extend(battle.special.death_rays().cloned());
        self.mines.extend(battle.special.mines());
        self.equipment.extend(
            battle
                .tanks()
                .iter()
                .filter(|tank| tank.is_alive())
                .filter_map(|tank| tank.equipment.view(tank, self.scale)),
        );
        self.toro_trails
            .extend_from_slice(&battle.special.toro_trails);
        self.aimers
            .extend(battle.special.aiming_lines(battle.tanks()).cloned());
        for owner in battle.special.live_owners() {
            self.tanks[owner].live_bullets += 1;
        }
    }

    pub const fn tick(&self) -> u64 {
        self.tick
    }

    pub const fn round_number(&self) -> u64 {
        self.round_number
    }

    pub const fn phase(&self) -> RoundPhase {
        self.phase
    }

    pub const fn end_countdown(&self) -> u16 {
        self.phase.end_countdown()
    }

    pub const fn frozen(&self) -> bool {
        self.phase.frozen()
    }

    pub const fn reset_countdown(&self) -> u16 {
        self.phase.reset_countdown()
    }

    pub fn is_team_2v2(&self) -> bool {
        self.team_2v2 && self.tanks.len() == 4
    }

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

    /// 显示用的席位色板编号；`None` 表示按默认配色。
    pub fn seat_palette(&self, id: TankId) -> Option<u8> {
        self.seat_palette.and_then(|p| p.get(id).copied())
    }

    /// 整张显示用席位色板。
    pub fn seat_palette_all(&self) -> Option<[u8; crate::MAX_TANKS]> {
        self.seat_palette
    }

    /// 写入显示用席位色板（客户端按 bot.json 颜色算好后调用）。不影响判定和校验和。
    pub fn set_seat_palette(&mut self, palette: Option<[u8; crate::MAX_TANKS]>) {
        self.seat_palette = palette;
    }

    /// 判断 `a` 与 `b` 是否属于同一支队伍（用于团队协作、不抢箱子、防误伤队友等）。
    pub fn is_ally(&self, a: TankId, b: TankId) -> bool {
        a != b && self.team_of(a).is_some() && self.team_of(a) == self.team_of(b)
    }

    /// 唯一真源：判定 `owner` 对 `victim` 是否处于免友伤状态（与 `tank_core::battle::same_team` 完全一致）。
    pub fn is_friendly_fire_immune(&self, owner: TankId, victim: TankId) -> bool {
        crate::battle::same_team(self.custom_teams.as_ref(), self.tanks.len(), owner, victim)
    }

    pub const fn dimensions(&self) -> (u32, u32) {
        self.dimensions
    }

    pub const fn scale(&self) -> f64 {
        self.scale
    }

    pub const fn wall_thickness(&self) -> f64 {
        self.wall_thickness
    }

    pub fn wall_segments(&self) -> &[WallSegment] {
        &self.walls
    }

    pub fn tanks(&self) -> &[TankSnapshot] {
        &self.tanks
    }

    pub fn bullets(&self) -> &[BulletSnapshot] {
        &self.bullets
    }
    pub fn crates(&self) -> &[CrateSnapshot] {
        &self.crates
    }

    /// 返回与 `crates()[index]` 对应的奖励（武器或装备），越界时返回 `None`。
    pub fn crate_reward(&self, index: usize) -> Option<CrateReward> {
        self.crate_rewards.get(index).copied()
    }

    /// 奖励与 `crates()` 按同一顺序排列。
    pub fn crate_rewards(&self) -> &[CrateReward] {
        &self.crate_rewards
    }

    /// 返回与 `crates()[index]` 对应的武器，若是装备箱或越界则返回 `None`。
    pub fn crate_weapon(&self, index: usize) -> Option<WeaponKind> {
        self.crate_rewards
            .get(index)
            .and_then(|reward| reward.weapon())
    }

    /// 返回与 `crates()[index]` 对应的装备，若是武器箱或越界则返回 `None`。
    pub fn crate_equipment(&self, index: usize) -> Option<EquipmentKind> {
        self.crate_rewards
            .get(index)
            .and_then(|reward| reward.equipment())
    }

    /// 返回当前场上所有武器箱对应的武器列表（按出现顺序，不含护盾/蛮牛装备箱）。
    pub fn crate_weapons(&self) -> &[WeaponKind] {
        &self.crate_weapons
    }

    /// 判断 `tank_id` 当前是否有资格拾取 `crates()[crate_index]`（与 `CrateSystem::advance` 完全同源）。
    pub fn can_collect_crate(&self, tank_id: TankId, crate_index: usize) -> bool {
        let Some(tank) = self.tanks.iter().find(|t| t.id == tank_id) else {
            return false;
        };
        if !tank.alive {
            return false;
        }
        let Some(reward) = self.crate_reward(crate_index) else {
            return false;
        };
        let own_equip = self.equipment.iter().find_map(|eq| match *eq {
            EquipmentSnapshot::Shield { owner, .. } if owner == tank_id => {
                Some(EquipmentKind::Shield)
            }
            EquipmentSnapshot::ElToro { owner, .. } if owner == tank_id => {
                Some(EquipmentKind::ElToro)
            }
            _ => None,
        });
        match reward {
            CrateReward::Weapon(_) => {
                tank.weapon == WeaponKind::Bullet && own_equip != Some(EquipmentKind::ElToro)
            }
            CrateReward::Equipment(EquipmentKind::Shield) => own_equip.is_none(),
            CrateReward::Equipment(EquipmentKind::ElToro) => {
                tank.weapon == WeaponKind::Bullet && own_equip.is_none()
            }
        }
    }
    pub fn projectiles(&self) -> &[ProjectileSnapshot] {
        &self.projectiles
    }
    pub fn lasers(&self) -> &[LaserSnapshot] {
        &self.lasers
    }
    pub fn remote_signals(&self) -> &[RemoteSignalSnapshot] {
        &self.remote_signals
    }

    pub fn death_rays(&self) -> &[DeathRaySnapshot] {
        &self.death_rays
    }

    pub fn mines(&self) -> &[MineSnapshot] {
        &self.mines
    }

    pub fn equipment(&self) -> &[EquipmentSnapshot] {
        &self.equipment
    }

    pub fn toro_trails(&self) -> &[ToroTrail] {
        &self.toro_trails
    }

    pub fn aimers(&self) -> &[AimerSnapshot] {
        &self.aimers
    }

    /// 返回按 4399 可见性规则裁剪后的视角快照，用于人类客户端与 AI 信息公平。
    ///
    /// 4399 原版地雷落地并进入潜伏后 `_alpha = 0`（对所有玩家不可见，直到有坦克进入触发圈显形），
    /// 因此裁剪所有 `opacity <= 0.0` 的隐形地雷，避免客户端或 AI 读取潜伏雷坐标。
    pub fn visible_for(&self, _viewer: Option<TankId>) -> Self {
        let mut filtered = self.clone();
        for mine in &filtered.mines {
            if mine.opacity <= 0.0 { filtered.tanks[mine.owner].live_bullets = filtered.tanks[mine.owner].live_bullets.saturating_sub(1); }
        }
        filtered.mines.retain(|mine| mine.opacity > 0.0);
        filtered
    }

    /// 计算跨平台一致的 64 位 FNV-1a 状态校验和（零堆分配），
    /// 供远程联机服务端/客户端周期性比对失步（Desync）及回放验真。
    pub fn state_checksum(&self) -> u64 {
        let mut h = fnv_header(
            self.round_number,
            self.tick,
            self.phase,
            self.dimensions,
            self.scale,
        );

        fnv_mix(&mut h, self.tanks.len() as u64);
        for t in &self.tanks {
            fnv_mix_tank(
                &mut h,
                t.id,
                t.alive,
                t.control_locked,
                t.score,
                t.weapon,
                t.mines_left,
                t.live_bullets,
                t.pose,
            );
        }

        fnv_mix(&mut h, self.bullets.len() as u64);
        for b in &self.bullets {
            fnv_mix_bullet(&mut h, b.owner, b.position, b.velocity);
        }

        fnv_mix(&mut h, self.projectiles.len() as u64);
        for p in &self.projectiles {
            fnv_mix_projectile(&mut h, p);
        }

        fnv_mix(&mut h, self.crates.len() as u64);
        for (i, c) in self.crates.iter().enumerate() {
            fnv_mix_crate(&mut h, c, self.crate_rewards.get(i).copied());
        }

        fnv_mix(&mut h, self.mines.len() as u64);
        for m in &self.mines {
            fnv_mix_mine(&mut h, m);
        }

        fnv_mix(&mut h, self.equipment.len() as u64);
        for eq in &self.equipment {
            fnv_mix_equipment(&mut h, eq);
        }

        fnv_mix(&mut h, self.lasers.len() as u64);
        for l in &self.lasers {
            fnv_mix_laser(&mut h, l.owner, &l.points);
        }

        fnv_mix(&mut h, self.death_rays.len() as u64);
        for d in &self.death_rays {
            fnv_mix_death_ray(&mut h, d);
        }

        h
    }
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

#[inline]
fn fnv_mix(h: &mut u64, v: u64) {
    *h ^= v;
    *h = h.wrapping_mul(FNV_PRIME);
}

#[inline]
fn fnv_mix_f64(h: &mut u64, v: f64) {
    // 规范化 -0.0 与 +0.0，避免符号位差异
    let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
    fnv_mix(h, bits);
}

fn fnv_header(
    round_number: u64,
    tick: u64,
    phase: RoundPhase,
    dimensions: (u32, u32),
    scale: f64,
) -> u64 {
    let mut h = FNV_OFFSET;
    fnv_mix(&mut h, round_number);
    fnv_mix(&mut h, tick);
    let (phase_tag, phase_ticks) = match phase {
        RoundPhase::Playing => (0u64, 0u64),
        RoundPhase::Aftermath { ticks_left } => (1, u64::from(ticks_left)),
        RoundPhase::Frozen { ticks_left } => (2, u64::from(ticks_left)),
        RoundPhase::Reset { ticks_left } => (3, u64::from(ticks_left)),
    };
    fnv_mix(&mut h, phase_tag);
    fnv_mix(&mut h, phase_ticks);
    fnv_mix(&mut h, u64::from(dimensions.0));
    fnv_mix(&mut h, u64::from(dimensions.1));
    fnv_mix_f64(&mut h, scale);
    h
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn fnv_mix_tank(
    h: &mut u64,
    id: TankId,
    alive: bool,
    control_locked: bool,
    score: u64,
    weapon: WeaponKind,
    mines_left: u32,
    live_bullets: usize,
    pose: TankPose,
) {
    fnv_mix(h, id as u64);
    fnv_mix(h, u64::from(alive));
    fnv_mix(h, u64::from(control_locked));
    fnv_mix(h, score);
    fnv_mix(h, weapon as u64);
    fnv_mix(h, u64::from(mines_left));
    fnv_mix(h, live_bullets as u64);
    fnv_mix_f64(h, pose.position.x);
    fnv_mix_f64(h, pose.position.y);
    fnv_mix_f64(h, pose.angle_deg);
}

#[inline]
fn fnv_mix_bullet(h: &mut u64, owner: TankId, position: Point, velocity: Point) {
    fnv_mix(h, owner as u64);
    fnv_mix_f64(h, position.x);
    fnv_mix_f64(h, position.y);
    fnv_mix_f64(h, velocity.x);
    fnv_mix_f64(h, velocity.y);
}

#[inline]
fn fnv_mix_projectile(h: &mut u64, p: &ProjectileSnapshot) {
    fnv_mix(h, p.owner as u64);
    fnv_mix(h, p.kind as u64);
    fnv_mix(h, u64::from(p.homing_active));
    fnv_mix(h, p.homing_target.map_or(u64::MAX, |id| id as u64));
    fnv_mix_f64(h, p.position.x);
    fnv_mix_f64(h, p.position.y);
    fnv_mix_f64(h, p.velocity.x);
    fnv_mix_f64(h, p.velocity.y);
    fnv_mix_f64(h, p.angle_deg);
}

#[inline]
fn fnv_mix_crate(h: &mut u64, c: &CrateSnapshot, reward: Option<CrateReward>) {
    fnv_mix(h, u64::from(c.landed));
    fnv_mix(h, reward.map_or(255u64, |r| u64::from(r.encode_tag())));
    fnv_mix_f64(h, c.position.x);
    fnv_mix_f64(h, c.position.y);
}

#[inline]
fn fnv_mix_mine(h: &mut u64, m: &MineSnapshot) {
    fnv_mix(h, m.owner as u64);
    fnv_mix(h, u64::from(m.armed));
    fnv_mix(h, u64::from(m.settled));
    fnv_mix(h, m.detonation_left.map_or(u64::MAX, u64::from));
    fnv_mix_f64(h, m.position.x);
    fnv_mix_f64(h, m.position.y);
}

#[inline]
fn fnv_mix_equipment(h: &mut u64, eq: &EquipmentSnapshot) {
    match *eq {
        EquipmentSnapshot::Shield {
            owner,
            radius,
            impacts_left,
            wave_phase,
            ..
        } => {
            fnv_mix(h, 1);
            fnv_mix(h, owner as u64);
            fnv_mix(h, impacts_left as u64);
            fnv_mix(h, u64::from(wave_phase));
            fnv_mix_f64(h, radius);
        }
        EquipmentSnapshot::ElToro {
            owner,
            phase,
            impacts_left,
            ..
        } => {
            fnv_mix(h, 2);
            fnv_mix(h, owner as u64);
            fnv_mix(h, u64::from(impacts_left));
            let (pt, pl) = match phase {
                crate::equipment::ToroPhase::Ready => (0u64, 0u64),
                crate::equipment::ToroPhase::Charging { ticks_left } => (1, u64::from(ticks_left)),
                crate::equipment::ToroPhase::Running { ticks_left } => (2, u64::from(ticks_left)),
            };
            fnv_mix(h, pt);
            fnv_mix(h, pl);
        }
    }
}

#[inline]
fn fnv_mix_laser(h: &mut u64, owner: TankId, points: &[Point]) {
    fnv_mix(h, owner as u64);
    fnv_mix(h, points.len() as u64);
    if let Some(last) = points.last() {
        fnv_mix_f64(h, last.x);
        fnv_mix_f64(h, last.y);
    }
}

#[inline]
fn fnv_mix_death_ray(h: &mut u64, d: &DeathRaySnapshot) {
    fnv_mix(h, d.owner as u64);
    fnv_mix(h, u64::from(d.warmup_left));
    fnv_mix(h, u64::from(d.active_left));
    fnv_mix(h, d.points.len() as u64);
}

/// 直接在 `Battle` 上零堆分配计算与 `RenderSnapshot::state_checksum()` 比特一致的 64 位校验和。
pub(crate) fn checksum_battle(battle: &Battle) -> u64 {
    let maze = battle.maze();
    let phase = battle.phase();
    let scale = maze.scale();
    let mut h = fnv_header(
        battle.round_number(),
        battle.tick(),
        phase,
        maze.dimensions(),
        scale,
    );
    if matches!(phase, RoundPhase::Reset { .. }) {
        for _ in 0..8 {
            fnv_mix(&mut h, 0);
        }
        return h;
    }

    let mut live_bullets = [0usize; MAX_TANKS];
    for b in battle.bullets() {
        live_bullets[b.owner()] += 1;
    }
    for owner in battle.special.live_owners() {
        live_bullets[owner] += 1;
    }

    let scores = battle.scores();
    let tanks = battle.tanks();
    fnv_mix(&mut h, tanks.len() as u64);
    for t in tanks {
        let control_locked =
            battle.special.locks_control(t) || (t.is_alive() && t.equipment_locks_control());
        fnv_mix_tank(
            &mut h,
            t.id(),
            t.is_alive(),
            control_locked,
            scores[t.id()],
            t.weapon(),
            t.mines_left,
            live_bullets[t.id()],
            t.pose(),
        );
    }

    let bullets = battle.bullets();
    fnv_mix(&mut h, bullets.len() as u64);
    for b in bullets {
        fnv_mix_bullet(&mut h, b.owner(), b.position(), b.velocity());
    }

    let proj_count = battle.special.projectiles().count();
    fnv_mix(&mut h, proj_count as u64);
    for p in battle.special.projectiles() {
        fnv_mix_projectile(&mut h, &p);
    }

    let crate_count = battle.crates.views().count();
    fnv_mix(&mut h, crate_count as u64);
    for (c, w) in battle.crates.views() {
        fnv_mix_crate(&mut h, &c, Some(w));
    }

    let mine_count = battle.special.mines().count();
    fnv_mix(&mut h, mine_count as u64);
    for m in battle.special.mines() {
        fnv_mix_mine(&mut h, &m);
    }

    let equip_count = tanks
        .iter()
        .filter(|t| t.is_alive() && t.equipment().is_some())
        .count();
    fnv_mix(&mut h, equip_count as u64);
    for t in tanks.iter().filter(|t| t.is_alive()) {
        if let Some(eq) = t.equipment.view(t, scale) {
            fnv_mix_equipment(&mut h, &eq);
        }
    }

    let laser_count = battle.special.lasers_ref().count();
    fnv_mix(&mut h, laser_count as u64);
    for (owner, points) in battle.special.lasers_ref() {
        fnv_mix_laser(&mut h, owner, points);
    }

    let ray_count = battle.special.death_rays().count();
    fnv_mix(&mut h, ray_count as u64);
    for d in battle.special.death_rays() {
        fnv_mix_death_ray(&mut h, d);
    }

    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_shares_immutable_geometry_and_survives_the_maze() {
        let maze = Maze::from_passages(1, 1, &[]).unwrap();
        let first = RenderSnapshot::capture(&maze, 0);
        let later = RenderSnapshot::capture(&maze, 25);
        assert_eq!(first.tick(), 0);
        assert_eq!(later.tick(), 25);
        assert_eq!(first.dimensions(), (1, 1));
        assert_eq!(first.scale(), maze.scale());
        assert_eq!(first.wall_thickness(), maze.wall_thickness());
        assert!(std::ptr::eq(first.wall_segments(), maze.wall_segments()));
        assert!(std::ptr::eq(first.wall_segments(), later.wall_segments()));

        drop(maze);
        assert_eq!(first.wall_segments().len(), 4);
        assert!(first.wall_segments().iter().any(|wall| {
            wall.start() == Point::new(0.0, 0.0) && wall.end() == Point::new(first.scale(), 0.0)
        }));
    }

    #[test]
    fn visible_for_hides_settled_invisible_mines_and_keeps_revealed_ones() {
        use crate::config::BattleSettings;
        use crate::tank::{TankInput, TankPose};
        use crate::Cell;
        use crate::WeaponKind;

        let maze = Maze::from_passages(
            3,
            1,
            &[
                (Cell::new(0, 0), Cell::new(1, 0)),
                (Cell::new(1, 0), Cell::new(2, 0)),
            ],
        )
        .unwrap();
        let s = maze.scale();
        let spawns = [
            TankPose::new(Point::new(0.5 * s, 0.5 * s), 90.0),
            TankPose::new(Point::new(2.5 * s, 0.5 * s), 270.0),
        ];
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        assert!(battle.debug_set_weapon(0, WeaponKind::Mine));

        // 埋雷首帧：地雷可见
        let fire = TankInput {
            fire: true,
            ..TankInput::default()
        };
        let idle = TankInput::default();
        battle.step(&[fire, idle]).unwrap();
        let laid = battle.snapshot();
        assert_eq!(laid.mines().len(), 1);
        assert!(laid.mines()[0].opacity > 0.0);
        assert_eq!(laid.visible_for(Some(1)).mines().len(), 1);

        // 坦克 0 远离并等待地雷完成潜伏（opacity == 0.0）
        let mut hidden_seen = false;
        let drive = TankInput {
            forward: true,
            ..TankInput::default()
        };
        for tick in 0..80 {
            let p0 = if tick < 18 { drive } else { idle };
            battle.step(&[p0, idle]).unwrap();
            let snap = battle.snapshot();
            if snap.mines().len() == 1 && snap.mines()[0].opacity == 0.0 {
                assert!(snap.visible_for(Some(0)).mines().is_empty());
                let fair = snap.visible_for(Some(1));
                assert!(fair.mines().is_empty());
                assert_eq!(fair.tanks()[0].live_bullets + 1, snap.tanks()[0].live_bullets);
                hidden_seen = true;
                break;
            }
        }
        assert!(
            hidden_seen,
            "mine should settle and become hidden from visible_for"
        );
    }

    #[test]
    fn hit_fraction_at_matches_entity_after_remote_launch_and_with_el_toro() {
        use crate::battle::Battle;
        use crate::equipment::EquipmentKind;
        use crate::maze::Maze;
        use crate::tank::TankInput;

        let mut edges = Vec::new();
        for x in 0..4u32 {
            for y in 0..3u32 {
                if x + 1 < 4 {
                    edges.push((
                        crate::maze::Cell::new(x, y),
                        crate::maze::Cell::new(x + 1, y),
                    ));
                }
                if y + 1 < 3 {
                    edges.push((
                        crate::maze::Cell::new(x, y),
                        crate::maze::Cell::new(x, y + 1),
                    ));
                }
            }
        }
        let maze = Maze::from_passages(4, 3, &edges).unwrap();
        let center = maze.cell_center(crate::maze::Cell::new(1, 1)).unwrap();
        let other = maze.cell_center(crate::maze::Cell::new(3, 1)).unwrap();
        let mut battle = Battle::new(
            maze,
            crate::config::BattleSettings::default(),
            &[TankPose::new(center, 0.0), TankPose::new(other, 180.0)],
        )
        .unwrap();

        // 1) 发射遥控导弹后，原弹头位置已为空弹架，实体与快照都应报告未命中。
        battle.debug_set_weapon(0, WeaponKind::RcMissile);
        let fire = [
            TankInput {
                fire: true,
                ..TankInput::default()
            },
            TankInput::default(),
        ];
        battle.step(&fire).unwrap();
        let snap = battle.snapshot();
        let tank = &battle.tanks()[0];
        let tank_snap = &snap.tanks()[0];
        let scale = tank_snap.tank_scale;
        // 原遥控导弹弹头伸出至本地 y = -52（在底盘 HULL -40.5 之外），发射后空弹架已收缩至 y = -36
        let from = Point::new(
            tank.pose().position.x - 6.0 * scale,
            tank.pose().position.y - 47.0 * scale,
        );
        let to = Point::new(
            tank.pose().position.x + 6.0 * scale,
            tank.pose().position.y - 47.0 * scale,
        );
        assert_eq!(tank.first_hit(from, to.offset(from, -1.0)), None);
        assert_eq!(tank_snap.hit_fraction_at(tank.pose(), from, to), None);

        // 2) 装备蛮牛后，侧角区域（本地 x ∈ [20..35], y = -47，在底盘 HULL 之外）实体与快照应完全一致。
        battle.debug_set_weapon(1, WeaponKind::Bullet);
        assert!(battle.set_equipment(1, Some(EquipmentKind::ElToro)));
        let snap2 = battle.snapshot();
        let toro = &battle.tanks()[1];
        let toro_snap = &snap2.tanks()[1];
        let s2 = toro_snap.tank_scale;
        // 朝向 180° 时本地 (+x, -47) 对应世界 (-x, +47)
        let h_from = Point::new(
            toro.pose().position.x - 42.0 * s2,
            toro.pose().position.y + 47.0 * s2,
        );
        let h_to = Point::new(
            toro.pose().position.x - 18.0 * s2,
            toro.pose().position.y + 47.0 * s2,
        );
        let entity_hit = toro.first_hit(h_from, h_to.offset(h_from, -1.0));
        let snap_hit = toro_snap.hit_fraction_at(toro.pose(), h_from, h_to);
        assert!(entity_hit.is_some(), "entity should hit El Toro horn");
        assert_eq!(snap_hit, entity_hit);
    }
}
