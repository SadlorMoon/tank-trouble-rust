//! 128 维零稳态堆分配自我中心（Ego-Centric）结构化 RL 特征编码器。
//!
//! 特征布局（`RL_FEAT_DIM = 128`，全部为有限 `f32`，严格过滤未显形隐身地雷）：
//! - `[0..16]`   自身状态：`alive`, `norm_x`, `norm_y`, `cos(h)`, `sin(h)`, 武器 8 维 one-hot,
//!               `live_bullets/5`, `lives/5`, `invuln>0`
//! - `[16..20]`  自身装备与控车锁：`has_el_toro`, `has_shield`, `has_electro_shield`, `control_locked`
//!               （无装备时前 3 维全 0）
//! - `[20..36]`  16 方向自我中心墙体射线距离（每 `22.5°` 相对车头，按 `6.0 * scale` 归一化）
//! - `[36..68]`  最近 4 名存活敌车（`4 × 8`：相对 `dx`, `dy`, `dist`, `cos/sin` 相对朝向,
//!               `weapon_is_special`, `invuln`, `direct_los_clear`）
//! - `[68..100]` 最近 4 个来袭威胁（子弹 + 特武弹体 + 显形地雷，`4 × 8`：相对 `dx`, `dy`,
//!               相对速度 `vx`, `vy`, `dist`, `closing_speed`, `is_mine`, `is_own`）
//! - `[100..116]` 最近 2 个道具箱 / 空投（`2 × 8`：相对 `dx`, `dy`, `dist`, `is_airdrop`,
//!               `landed`, `is_equipment`, `countdown_norm`, `present`）
//! - `[116..124]` 缩圈与回合状态：`storm_present`, `storm_active`, 相对毒圈中心 `dx/dy`,
//!               `dist/radius`, `ticks_until_start_norm`, `round_progress`, `team_mode`
//! - `[124..128]` 战术摘要：`alive_enemies_norm`, `alive_allies_norm`, `score_diff_norm`, `bias=1.0`

use std::cell::RefCell;

use tank_core::det_math;
use tank_core::math::direction_from_angle_deg;
use tank_core::{
    AirdropReward, Battle, EquipmentSnapshot, Maze, Point, ProjectileKind, RenderSnapshot, TankId,
    WeaponKind,
};

use crate::RL_FEAT_DIM;

const RAY_COUNT: usize = 16;
const MAX_ENEMIES: usize = 4;
const MAX_THREATS: usize = 4;
const MAX_CRATES: usize = 2;

thread_local! {
    static SCRATCH_SNAPSHOT: RefCell<Option<RenderSnapshot>> = const { RefCell::new(None) };
}

#[inline]
fn weapon_index(w: WeaponKind) -> usize {
    match w {
        WeaponKind::Bullet => 0,
        WeaponKind::Laser => 1,
        WeaponKind::Frag => 2,
        WeaponKind::Gatling => 3,
        WeaponKind::Homing => 4,
        WeaponKind::RcMissile => 5,
        WeaponKind::DeathRay => 6,
        WeaponKind::Mine => 7,
    }
}

/// 将世界坐标偏移 `(dx, dy)` 旋转至坦克自我中心局部系（`rx` 向车右，`ry` 向车前）。
#[inline]
fn to_ego_norm(dx: f64, dy: f64, sin_h: f64, cos_h: f64, norm: f64) -> (f32, f32) {
    let inv = 1.0 / norm.max(1e-6);
    let rx = (dx * cos_h + dy * sin_h) * inv;
    let ry = (dx * sin_h - dy * cos_h) * inv;
    (rx.clamp(-1.0, 1.0) as f32, ry.clamp(-1.0, 1.0) as f32)
}

#[inline]
fn insert_top_k<T: Copy, const K: usize>(slots: &mut [(f64, T); K], key: f64, val: T) {
    let mut pos = K;
    for (i, &(k, _)) in slots.iter().enumerate() {
        if key < k {
            pos = i;
            break;
        }
    }
    if pos < K {
        for j in (pos + 1..K).rev() {
            slots[j] = slots[j - 1];
        }
        slots[pos] = (key, val);
    }
}

/// 将 `Battle` 中指定坦克视角编码为 `RL_FEAT_DIM` (128) 维归一化 `f32` 特征向量。
///
/// 内部复用线程局部 `RenderSnapshot` 缓冲以实现稳态零堆分配。
pub fn encode_features(battle: &Battle, slot: TankId, out: &mut [f32]) {
    let round_progress = (battle.tick() as f32 / 1500.0).clamp(0.0, 1.0);
    encode_features_with_progress(battle, slot, round_progress, out);
}

/// 与 [`encode_features`] 等价，但允许调用方传入精确的回合进度 `[0.0, 1.0]`。
pub fn encode_features_with_progress(
    battle: &Battle,
    slot: TankId,
    round_progress: f32,
    out: &mut [f32],
) {
    if out.len() < RL_FEAT_DIM {
        for v in out.iter_mut() {
            *v = 0.0;
        }
        return;
    }
    SCRATCH_SNAPSHOT.with(|cell| {
        let mut guard = cell.borrow_mut();
        let snap = match guard.as_mut() {
            Some(existing) => {
                battle.snapshot_into(existing);
                existing
            }
            None => {
                *guard = Some(RenderSnapshot::capture_battle(battle));
                guard.as_mut().expect("snapshot initialized")
            }
        };
        encode_features_from_snapshot(battle.maze(), snap, slot, round_progress, out);
    });
}

/// 直接基于已有 `Maze` 与 `RenderSnapshot` 零堆分配编码 128 维自我中心特征（供 `VecEnv` 热路径复用）。
pub fn encode_features_from_snapshot(
    maze: &Maze,
    snapshot: &RenderSnapshot,
    slot: TankId,
    round_progress: f32,
    out: &mut [f32],
) {
    let len = out.len().min(RL_FEAT_DIM);
    for v in &mut out[..len] {
        *v = 0.0;
    }
    if len < RL_FEAT_DIM {
        return;
    }

    let tanks = snapshot.tanks();
    let Some(self_tank) = tanks.get(slot) else {
        out[127] = 1.0;
        return;
    };

    let (mw, mh) = maze.dimensions();
    let scale = maze.scale().max(1.0);
    let arena_w = (f64::from(mw) * scale).max(1.0);
    let arena_h = (f64::from(mh) * scale).max(1.0);
    let norm_range = 6.0 * scale;
    let max_speed = 6.0 * (scale / 50.0);

    let pose = self_tank.pose;
    let pos = pose.position;
    let (sin_h, cos_h) = det_math::sin_cos(pose.angle_deg.to_radians());
    let self_team = self_tank.team;

    // 1. [0..16] 自身状态
    out[0] = if self_tank.alive { 1.0 } else { 0.0 };
    out[1] = (pos.x / arena_w).clamp(0.0, 1.0) as f32;
    out[2] = (pos.y / arena_h).clamp(0.0, 1.0) as f32;
    out[3] = cos_h as f32;
    out[4] = sin_h as f32;
    out[5 + weapon_index(self_tank.weapon)] = 1.0;
    out[13] = (self_tank.live_bullets as f32 / 5.0).clamp(0.0, 1.0);
    out[14] = (f32::from(self_tank.lives) / 5.0).clamp(0.0, 1.0);
    out[15] = if self_tank.invuln_ticks > 0 { 1.0 } else { 0.0 };

    // 2. [16..20] 自身装备（none=全0 / toro / shield / electro）与 control_locked
    for eq in snapshot.equipment() {
        match *eq {
            EquipmentSnapshot::ElToro { owner, .. } if owner == slot => out[16] = 1.0,
            EquipmentSnapshot::Shield { owner, .. } if owner == slot => out[17] = 1.0,
            EquipmentSnapshot::ElectroShield { owner, .. } if owner == slot => out[18] = 1.0,
            _ => {}
        }
    }
    out[19] = if self_tank.control_locked { 1.0 } else { 0.0 };

    // 3. [20..36] 16 方向自我中心墙体射线距离（每 22.5° 相对车头，按 6.0 * scale 归一化）
    for r in 0..RAY_COUNT {
        let deg = pose.angle_deg + (r as f64) * (360.0 / RAY_COUNT as f64);
        let dir = direction_from_angle_deg(deg);
        let end = Point::new(pos.x + dir.x * norm_range, pos.y + dir.y * norm_range);
        let frac = maze.wall_entry_fraction(pos, end).unwrap_or(1.0);
        out[20 + r] = frac.clamp(0.0, 1.0) as f32;
    }

    // 4. [36..68] 最近 4 名存活敌车（4 × 8）
    let mut enemy_slots = [(f64::INFINITY, usize::MAX); MAX_ENEMIES];
    let mut alive_enemies = 0u32;
    let mut alive_allies = 0u32;
    let mut best_enemy_score = 0u64;
    let mut team_mode = self_team.is_some();

    for (idx, other) in tanks.iter().enumerate() {
        if other.team.is_some() {
            team_mode = true;
        }
        if idx == slot {
            continue;
        }
        let is_ally = self_team.is_some() && self_team == other.team;
        if is_ally {
            if other.alive {
                alive_allies += 1;
            }
            continue;
        }
        if other.score > best_enemy_score {
            best_enemy_score = other.score;
        }
        if !other.alive {
            continue;
        }
        alive_enemies += 1;
        let dx = other.pose.position.x - pos.x;
        let dy = other.pose.position.y - pos.y;
        let d2 = dx * dx + dy * dy;
        insert_top_k(&mut enemy_slots, d2, idx);
    }

    for (k, &(d2, idx)) in enemy_slots.iter().enumerate() {
        if idx == usize::MAX || !d2.is_finite() {
            continue;
        }
        let base = 36 + k * 8;
        let other = &tanks[idx];
        let op = other.pose;
        let dx = op.position.x - pos.x;
        let dy = op.position.y - pos.y;
        let (ex, ey) = to_ego_norm(dx, dy, sin_h, cos_h, norm_range);
        let dist_norm = (d2.sqrt() / norm_range).clamp(0.0, 1.0) as f32;
        let (rsin, rcos) = det_math::sin_cos((op.angle_deg - pose.angle_deg).to_radians());
        let direct_los = !maze.hit_wall(op.position.x, op.position.y)
            && maze.wall_entry_fraction(pos, op.position).is_none();

        out[base] = ex;
        out[base + 1] = ey;
        out[base + 2] = dist_norm;
        out[base + 3] = rcos as f32;
        out[base + 4] = rsin as f32;
        out[base + 5] = if other.weapon != WeaponKind::Bullet {
            1.0
        } else {
            0.0
        };
        out[base + 6] = if other.invuln_ticks > 0 { 1.0 } else { 0.0 };
        out[base + 7] = if direct_los { 1.0 } else { 0.0 };
    }

    // 5. [68..100] 最近 4 个来袭威胁（子弹 + 特武弹体 + 显形地雷，4 × 8）
    #[derive(Clone, Copy)]
    struct Threat {
        pos: Point,
        vel: Point,
        is_mine: bool,
        is_own: bool,
    }
    let empty_threat = Threat {
        pos: Point::new(0.0, 0.0),
        vel: Point::new(0.0, 0.0),
        is_mine: false,
        is_own: false,
    };
    let mut threats = [(f64::INFINITY, empty_threat); MAX_THREATS];

    for b in snapshot.bullets() {
        let dx = b.position.x - pos.x;
        let dy = b.position.y - pos.y;
        let d2 = dx * dx + dy * dy;
        insert_top_k(
            &mut threats,
            d2,
            Threat {
                pos: b.position,
                vel: b.velocity,
                is_mine: false,
                is_own: b.owner == slot,
            },
        );
    }
    for p in snapshot.projectiles() {
        if p.kind == ProjectileKind::Fragment && p.opacity < 1.0 {
            continue;
        }
        let dx = p.position.x - pos.x;
        let dy = p.position.y - pos.y;
        let d2 = dx * dx + dy * dy;
        insert_top_k(
            &mut threats,
            d2,
            Threat {
                pos: p.position,
                vel: p.velocity,
                is_mine: false,
                is_own: p.owner == slot,
            },
        );
    }
    for m in snapshot.mines() {
        // 严格过滤隐身地雷（按 4399 公平可见性规则 opacity <= 0.0 不可见）
        if m.opacity <= 0.0 {
            continue;
        }
        let dx = m.position.x - pos.x;
        let dy = m.position.y - pos.y;
        let d2 = dx * dx + dy * dy;
        insert_top_k(
            &mut threats,
            d2,
            Threat {
                pos: m.position,
                vel: Point::new(0.0, 0.0),
                is_mine: true,
                is_own: m.owner == slot,
            },
        );
    }

    for (k, &(d2, t)) in threats.iter().enumerate() {
        if !d2.is_finite() {
            continue;
        }
        let base = 68 + k * 8;
        let dx = t.pos.x - pos.x;
        let dy = t.pos.y - pos.y;
        let dist = d2.sqrt();
        let (ex, ey) = to_ego_norm(dx, dy, sin_h, cos_h, norm_range);
        let (vx, vy) = to_ego_norm(t.vel.x, t.vel.y, sin_h, cos_h, max_speed);
        let closing = if dist > 1e-6 {
            -(dx * t.vel.x + dy * t.vel.y) / dist
        } else {
            0.0
        };

        out[base] = ex;
        out[base + 1] = ey;
        out[base + 2] = vx;
        out[base + 3] = vy;
        out[base + 4] = (dist / norm_range).clamp(0.0, 1.0) as f32;
        out[base + 5] = (closing / max_speed.max(1e-6)).clamp(-1.0, 1.0) as f32;
        out[base + 6] = if t.is_mine { 1.0 } else { 0.0 };
        out[base + 7] = if t.is_own { 1.0 } else { 0.0 };
    }

    // 6. [100..116] 最近 2 个道具箱 / 空投（2 × 8）
    #[derive(Clone, Copy)]
    struct CrateItem {
        pos: Point,
        is_airdrop: bool,
        landed: bool,
        is_equipment: bool,
        countdown_norm: f32,
    }
    let empty_crate = CrateItem {
        pos: Point::new(0.0, 0.0),
        is_airdrop: false,
        landed: false,
        is_equipment: false,
        countdown_norm: 0.0,
    };
    let mut crates = [(f64::INFINITY, empty_crate); MAX_CRATES];

    for c in snapshot.crates() {
        let dx = c.position.x - pos.x;
        let dy = c.position.y - pos.y;
        let d2 = dx * dx + dy * dy;
        insert_top_k(
            &mut crates,
            d2,
            CrateItem {
                pos: c.position,
                is_airdrop: false,
                landed: c.landed,
                is_equipment: false,
                countdown_norm: 0.0,
            },
        );
    }
    for d in snapshot.airdrops() {
        let dx = d.position.x - pos.x;
        let dy = d.position.y - pos.y;
        let d2 = dx * dx + dy * dy;
        let countdown_norm = if d.total_ticks > 0 {
            (d.ticks_left as f32 / d.total_ticks as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        insert_top_k(
            &mut crates,
            d2,
            CrateItem {
                pos: d.position,
                is_airdrop: true,
                landed: d.ticks_left == 0,
                is_equipment: matches!(d.reward, AirdropReward::Equipment(_)),
                countdown_norm,
            },
        );
    }

    for (k, &(d2, item)) in crates.iter().enumerate() {
        if !d2.is_finite() {
            continue;
        }
        let base = 100 + k * 8;
        let dx = item.pos.x - pos.x;
        let dy = item.pos.y - pos.y;
        let (ex, ey) = to_ego_norm(dx, dy, sin_h, cos_h, norm_range);
        out[base] = ex;
        out[base + 1] = ey;
        out[base + 2] = (d2.sqrt() / norm_range).clamp(0.0, 1.0) as f32;
        out[base + 3] = if item.is_airdrop { 1.0 } else { 0.0 };
        out[base + 4] = if item.landed { 1.0 } else { 0.0 };
        out[base + 5] = if item.is_equipment { 1.0 } else { 0.0 };
        out[base + 6] = item.countdown_norm;
        out[base + 7] = 1.0; // present
    }

    // 7. [116..124] StormZone 与回合状态
    if let Some(storm) = snapshot.storm() {
        let dx = storm.center.x - pos.x;
        let dy = storm.center.y - pos.y;
        let dist = det_math::hypot(dx, dy);
        let (ex, ey) = to_ego_norm(dx, dy, sin_h, cos_h, storm.max_radius.max(1.0));
        out[116] = 1.0;
        out[117] = if storm.active { 1.0 } else { 0.0 };
        out[118] = ex;
        out[119] = ey;
        out[120] = (dist / storm.radius.max(1.0)).clamp(0.0, 2.0) as f32;
        out[121] = (storm.ticks_until_start as f32 / 1500.0).clamp(0.0, 1.0);
    }
    out[122] = round_progress.clamp(0.0, 1.0);
    out[123] = if team_mode { 1.0 } else { 0.0 };

    // 8. [124..128] 战术摘要
    let total_others = tanks.len().saturating_sub(1).max(1) as f32;
    out[124] = (alive_enemies as f32 / total_others).clamp(0.0, 1.0);
    out[125] = (alive_allies as f32 / total_others).clamp(0.0, 1.0);
    out[126] = ((self_tank.score as f32 - best_enemy_score as f32) / 10.0).clamp(-1.0, 1.0);
    out[127] = 1.0;
}

#[cfg(test)]
mod tests {
    use super::*;
    use tank_core::{BattleOptions, BattleSettings, Cell, MazeOptions, TankInput, TankPose};

    #[test]
    fn encode_features_produces_128_finite_values_with_positive_raycasts() {
        let mut opts = BattleOptions::arena(4);
        opts.storm_start_tick = Some(100);
        opts.airdrop_enabled = true;
        opts.lives_per_tank = 2;
        let maze_opts = MazeOptions::for_arena(4);
        let mut battle =
            Battle::new_random_round_with_options(4, opts, Some(maze_opts), 2026).unwrap();
        battle.debug_spawn_crate();

        let drive_only = TankInput {
            forward: true,
            ..Default::default()
        };
        let fire_once = TankInput {
            fire: true,
            ..Default::default()
        };
        // 坦克 1..3 开火以在场上生成可观测弹幕，坦克 0 仅前进避免贴墙自杀
        battle.step(&[drive_only, fire_once, fire_once, fire_once]).unwrap();
        battle.step(&[drive_only; 4]).unwrap();

        let mut feat = [f32::NAN; RL_FEAT_DIM];
        encode_features(&battle, 0, &mut feat);

        assert!(
            feat.iter().all(|v| v.is_finite()),
            "all 128 features must be finite"
        );
        assert_eq!(feat[0], 1.0, "hero tank must be alive");
        assert_eq!(feat[127], 1.0, "bias slot must be 1.0");
        assert_eq!(feat[116], 1.0, "storm should be present");
        // 16 方向墙体射线应当全部 > 0 且 <= 1
        for r in 0..16 {
            let d = feat[20 + r];
            assert!(
                d > 0.0 && d <= 1.0,
                "ray {r} distance should be in (0, 1], got {d}"
            );
        }
        // 最近敌车应当已填充（dist > 0）
        assert!(feat[36 + 2] > 0.0, "nearest enemy dist should be > 0");
        // 道具箱应当已编码进 [100..116]（present == 1.0）
        assert_eq!(feat[100 + 7], 1.0, "spawned crate should be present in obs");
    }

    #[test]
    fn ego_rotation_invariance_sanity() {
        // 构造对称 3x3 全通开放房间，验证车头顺时针旋转 90° 时敌车相对位置与射线按预期旋转
        let mut passages = Vec::new();
        for y in 0..3u32 {
            for x in 0..3u32 {
                if x + 1 < 3 {
                    passages.push((Cell::new(x, y), Cell::new(x + 1, y)));
                }
                if y + 1 < 3 {
                    passages.push((Cell::new(x, y), Cell::new(x, y + 1)));
                }
            }
        }
        let maze_a = Maze::from_passages(3, 3, &passages).unwrap();
        let maze_b = Maze::from_passages(3, 3, &passages).unwrap();
        let center = maze_a.cell_center(Cell::new(1, 1)).unwrap();
        let north = maze_a.cell_center(Cell::new(1, 0)).unwrap();
        let east = maze_a.cell_center(Cell::new(2, 1)).unwrap();

        // 场景 A：自己居中朝北(0°)，敌人在正北(1,0)朝南(180°)
        let battle_a = Battle::new(
            maze_a,
            BattleSettings::default(),
            &[TankPose::new(center, 0.0), TankPose::new(north, 180.0)],
        )
        .unwrap();
        // 场景 B：整体顺时针旋转 90°：自己居中朝东(90°)，敌人在正东(2,1)朝西(270°)
        let battle_b = Battle::new(
            maze_b,
            BattleSettings::default(),
            &[TankPose::new(center, 90.0), TankPose::new(east, 270.0)],
        )
        .unwrap();

        let mut fa = [0.0f32; RL_FEAT_DIM];
        let mut fb = [0.0f32; RL_FEAT_DIM];
        encode_features(&battle_a, 0, &mut fa);
        encode_features(&battle_b, 0, &mut fb);

        // 16 方向自我中心射线完全一致（对称 3x3 中心）
        for r in 0..16 {
            assert!(
                (fa[20 + r] - fb[20 + r]).abs() < 1e-4,
                "ray {r} mismatch: {} vs {}",
                fa[20 + r],
                fb[20 + r]
            );
        }
        // 敌车在自我中心系下都位于正前方 (dx≈0, dy>0) 且相对朝向一致
        assert!(fa[36].abs() < 1e-4 && fb[36].abs() < 1e-4);
        assert!(fa[37] > 0.1 && (fa[37] - fb[37]).abs() < 1e-4);
        assert!((fa[38] - fb[38]).abs() < 1e-4); // dist
        assert!((fa[39] - fb[39]).abs() < 1e-4); // cos(rel_heading)
        assert!((fa[40] - fb[40]).abs() < 1e-4); // sin(rel_heading)
        assert_eq!(fa[43], 1.0); // direct LOS clear
        assert_eq!(fb[43], 1.0);
    }
}
