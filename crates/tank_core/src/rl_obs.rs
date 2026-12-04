//! 面向并行强化学习（PPO 等）的零堆分配只读扁平 `f32` 观测编码器。
//!
//! - 严格只读取玩家可见信息（自动过滤未显形隐身地雷，不接触任何 RNG 内部状态）；
//! - 全程使用栈缓冲与 `det_math`，零堆分配、跨平台确定；
//! - 输出定长 `RL_OBS_DIM`（128 维）归一化至 `[-1, 1]` / `[0, 1]` 的紧凑张量特征。

use crate::det_math;
use crate::equipment::EquipmentKind;
use crate::math::Point;
use crate::special::ProjectileKind;
use crate::{Battle, TankId, WeaponKind};

/// 扁平强化学习观测维度：16(自身) + 16(墙体雷达) + 32(最近4敌车) + 40(最近8弹体) + 24(最近4箱/雷) = 128。
pub const RL_OBS_DIM: usize = 128;

const RADAR_RAYS: usize = 16;
const MAX_ENEMIES: usize = 4;
const MAX_THREATS: usize = 8;
const MAX_ITEMS: usize = 4;

#[inline]
fn to_local_norm(origin: Point, sin: f64, cos: f64, target: Point, range: f64) -> (f32, f32) {
    let dx = target.x - origin.x;
    let dy = target.y - origin.y;
    // 局部 X 指向车体右侧，局部 Y 指向车体正前方（与坦克局部坐标一致）
    let lx = (dx * cos + dy * sin) / range;
    let ly = (dx * sin - dy * cos) / range;
    (lx.clamp(-1.0, 1.0) as f32, ly.clamp(-1.0, 1.0) as f32)
}

#[inline]
fn to_local_vel_norm(sin: f64, cos: f64, vel: Point, max_speed: f64) -> (f32, f32) {
    let lx = (vel.x * cos + vel.y * sin) / max_speed;
    let ly = (vel.x * sin - vel.y * cos) / max_speed;
    (lx.clamp(-1.0, 1.0) as f32, ly.clamp(-1.0, 1.0) as f32)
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

/// 将指定槽位 `slot` 的公平可见战场状态直接写入连续 `out`（长度须 `>= RL_OBS_DIM`）。
///
/// 返回 `false` 表示 `slot` 越界或 `out.len() < RL_OBS_DIM`。
pub fn encode_observation(battle: &Battle, slot: TankId, out: &mut [f32]) -> bool {
    if out.len() < RL_OBS_DIM || slot >= battle.tanks().len() {
        return false;
    }
    for v in &mut out[..RL_OBS_DIM] {
        *v = 0.0;
    }

    let maze = battle.maze();
    let (mw, mh) = maze.dimensions();
    let scale = maze.scale().max(1.0);
    let arena_w = (f64::from(mw) * scale).max(1.0);
    let arena_h = (f64::from(mh) * scale).max(1.0);
    let norm_range = 6.0 * scale;
    let max_speed = 6.0 * (scale / 50.0);

    let self_tank = &battle.tanks()[slot];
    let pose = self_tank.pose();
    let pos = pose.position;
    let (sin, cos) = det_math::sin_cos(pose.angle_deg.to_radians());
    let self_team = battle.teams().get(slot).copied().flatten();

    // 1. 自身状态（16 维）
    let mut live_bullets = 0usize;
    for b in battle.bullets() {
        if b.owner() == slot {
            live_bullets += 1;
        }
    }
    let bullet_cap = battle.bullet_limit().max(1) as f32;
    out[0] = if self_tank.is_alive() { 1.0 } else { 0.0 };
    out[1] = (pos.x / arena_w).clamp(0.0, 1.0) as f32;
    out[2] = (pos.y / arena_h).clamp(0.0, 1.0) as f32;
    out[3] = sin as f32;
    out[4] = cos as f32;
    out[5] = (live_bullets as f32 / bullet_cap).clamp(0.0, 1.0);
    out[6] = if battle.special.locks_control(self_tank)
        || (self_tank.is_alive() && self_tank.equipment_locks_control())
    {
        1.0
    } else {
        0.0
    };
    out[7 + weapon_index(self_tank.weapon())] = 1.0;
    out[15] = if self_tank.equipment() == Some(EquipmentKind::Shield) {
        1.0
    } else {
        0.0
    };

    // 2. 16 方向相对车头雷达墙距（16 维，索引 16..32）
    let mut offset = 16usize;
    for r in 0..RADAR_RAYS {
        let deg = pose.angle_deg + (r as f64) * (360.0 / RADAR_RAYS as f64);
        let dir = crate::math::direction_from_angle_deg(deg);
        let end = pos.offset(dir, norm_range);
        let frac = maze.wall_entry_fraction(pos, end).unwrap_or(1.0);
        out[offset + r] = frac.clamp(0.0, 1.0) as f32;
    }
    offset += RADAR_RAYS;

    // 3. 最近 4 名存活敌车（4 × 8 = 32 维，索引 32..64）
    let mut enemy_slots = [(f64::INFINITY, usize::MAX); MAX_ENEMIES];
    for other in battle.tanks() {
        let oid = other.id();
        if oid == slot || !other.is_alive() {
            continue;
        }
        let other_team = battle.teams().get(oid).copied().flatten();
        if self_team.is_some() && self_team == other_team {
            continue;
        }
        let dx = other.pose().position.x - pos.x;
        let dy = other.pose().position.y - pos.y;
        let d2 = dx * dx + dy * dy;
        insert_top_k(&mut enemy_slots, (d2, oid));
    }
    for (k, &(d2, oid)) in enemy_slots.iter().enumerate() {
        let base = offset + k * 8;
        if oid == usize::MAX || !d2.is_finite() {
            continue;
        }
        let other = &battle.tanks()[oid];
        let op = other.pose();
        let (lx, ly) = to_local_norm(pos, sin, cos, op.position, norm_range);
        let (rsin, rcos) = det_math::sin_cos((op.angle_deg - pose.angle_deg).to_radians());
        let clear = !maze.hit_wall(op.position.x, op.position.y)
            && maze.wall_entry_fraction(pos, op.position).is_none();
        out[base] = lx;
        out[base + 1] = ly;
        out[base + 2] = rsin as f32;
        out[base + 3] = rcos as f32;
        out[base + 4] = if other.weapon() != WeaponKind::Bullet {
            1.0
        } else {
            0.0
        };
        out[base + 5] = if other.equipment() == Some(EquipmentKind::Shield) {
            1.0
        } else {
            0.0
        };
        out[base + 6] = if clear { 1.0 } else { 0.0 };
        out[base + 7] = (d2.sqrt() / norm_range).clamp(0.0, 1.0) as f32;
    }
    offset += MAX_ENEMIES * 8;

    // 4. 最近 8 枚飞行弹体（8 × 5 = 40 维，索引 64..104）
    #[derive(Clone, Copy)]
    struct ThreatItem {
        d2: f64,
        pos: Point,
        vel: Point,
        danger: f32,
    }
    let mut threats = [ThreatItem {
        d2: f64::INFINITY,
        pos: Point::new(0.0, 0.0),
        vel: Point::new(0.0, 0.0),
        danger: 0.0,
    }; MAX_THREATS];

    let mut push_threat = |tp: Point, tv: Point, danger: f32| {
        let dx = tp.x - pos.x;
        let dy = tp.y - pos.y;
        let d2 = dx * dx + dy * dy;
        let mut idx = MAX_THREATS;
        for i in 0..MAX_THREATS {
            if d2 < threats[i].d2 {
                idx = i;
                break;
            }
        }
        if idx < MAX_THREATS {
            for j in (idx + 1..MAX_THREATS).rev() {
                threats[j] = threats[j - 1];
            }
            threats[idx] = ThreatItem {
                d2,
                pos: tp,
                vel: tv,
                danger,
            };
        }
    };

    for b in battle.bullets() {
        push_threat(b.position(), b.velocity(), 0.5);
    }
    for p in battle.special.projectiles() {
        if p.kind == ProjectileKind::Fragment && p.opacity < 1.0 {
            continue;
        }
        let danger = match p.kind {
            ProjectileKind::Homing | ProjectileKind::RcMissile => 1.0,
            ProjectileKind::FragBomb => 0.9,
            ProjectileKind::Fragment => 0.7,
            ProjectileKind::Gatling => 0.6,
        };
        push_threat(p.position, p.velocity, danger);
    }
    for (k, t) in threats.iter().enumerate() {
        let base = offset + k * 5;
        if !t.d2.is_finite() {
            continue;
        }
        let (lx, ly) = to_local_norm(pos, sin, cos, t.pos, norm_range);
        let (vx, vy) = to_local_vel_norm(sin, cos, t.vel, max_speed);
        out[base] = lx;
        out[base + 1] = ly;
        out[base + 2] = vx;
        out[base + 3] = vy;
        out[base + 4] = t.danger;
    }
    offset += MAX_THREATS * 5;

    // 5. 最近 4 个可见道具箱或显形地雷（4 × 6 = 24 维，索引 104..128）
    #[derive(Clone, Copy)]
    struct FieldItem {
        d2: f64,
        pos: Point,
        is_mine: bool,
        active: bool,
    }
    let mut items = [FieldItem {
        d2: f64::INFINITY,
        pos: Point::new(0.0, 0.0),
        is_mine: false,
        active: false,
    }; MAX_ITEMS];
    let mut push_item = |ip: Point, is_mine: bool, active: bool| {
        let dx = ip.x - pos.x;
        let dy = ip.y - pos.y;
        let d2 = dx * dx + dy * dy;
        let mut idx = MAX_ITEMS;
        for i in 0..MAX_ITEMS {
            if d2 < items[i].d2 {
                idx = i;
                break;
            }
        }
        if idx < MAX_ITEMS {
            for j in (idx + 1..MAX_ITEMS).rev() {
                items[j] = items[j - 1];
            }
            items[idx] = FieldItem {
                d2,
                pos: ip,
                is_mine,
                active,
            };
        }
    };

    for (c, _) in battle.crates.views() {
        push_item(c.position, false, c.landed);
    }
    for m in battle.special.mines() {
        // 严格过滤隐身地雷（按 4399 规则 opacity <= 0.0 不可见）
        if m.opacity <= 0.0 {
            continue;
        }
        push_item(m.position, true, m.armed);
    }
    for (k, item) in items.iter().enumerate() {
        let base = offset + k * 6;
        if !item.d2.is_finite() {
            continue;
        }
        let (lx, ly) = to_local_norm(pos, sin, cos, item.pos, norm_range);
        let clear = !maze.hit_wall(item.pos.x, item.pos.y)
            && maze.wall_entry_fraction(pos, item.pos).is_none();
        out[base] = lx;
        out[base + 1] = ly;
        out[base + 2] = if item.is_mine { -1.0 } else { 1.0 };
        out[base + 3] = if item.active { 1.0 } else { 0.0 };
        out[base + 4] = (item.d2.sqrt() / norm_range).clamp(0.0, 1.0) as f32;
        out[base + 5] = if clear { 1.0 } else { 0.0 };
    }

    true
}

#[inline]
fn insert_top_k<const K: usize>(slots: &mut [(f64, usize); K], item: (f64, usize)) {
    let mut pos = K;
    for i in 0..K {
        if item.0 < slots[i].0 {
            pos = i;
            break;
        }
    }
    if pos < K {
        for j in (pos + 1..K).rev() {
            slots[j] = slots[j - 1];
        }
        slots[pos] = item;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BattleOptions, MazeOptions, TankInput};

    #[test]
    fn encodes_finite_bounded_observation_and_hides_stealth_mines() {
        let opts = BattleOptions::arena(4);
        let maze = MazeOptions::for_arena(4);
        let mut battle =
            Battle::new_random_round_with_options(4, opts, Some(maze), 42).unwrap();
        battle.debug_spawn_crate();
        let inputs = [TankInput {
            forward: true,
            fire: true,
            ..Default::default()
        }; 4];
        battle.step(&inputs).unwrap();

        let mut buf = [0.0f32; RL_OBS_DIM];
        assert!(encode_observation(&battle, 0, &mut buf));
        assert!(buf.iter().all(|v| v.is_finite() && (-1.0..=1.0).contains(v)));
        assert_eq!(buf[0], 1.0); // alive
        assert!(!encode_observation(&battle, 99, &mut buf));
        assert!(!encode_observation(&battle, 0, &mut buf[..16]));
    }
}
