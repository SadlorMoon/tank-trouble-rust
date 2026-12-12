//! T12: the only owner of post-step scheduling, independent draws and round transitions.
//! Classic remains byte-for-byte unchanged: a classic battle with no request has no extension.
use crate::state_codec::{BinReader, BinWriter};
use crate::{Battle, CrateReward, CrateSettings, EquipmentKind, GameRng, SplitMix64, WeaponKind};

pub const BRAWL_FIRST_TICK: u64 = 75;
pub const MODE_VERSION: u8 = 1;
pub const ITEMS: [CrateReward; 9] = [
    CrateReward::Weapon(WeaponKind::Laser),
    CrateReward::Weapon(WeaponKind::Frag),
    CrateReward::Weapon(WeaponKind::Gatling),
    CrateReward::Weapon(WeaponKind::Homing),
    CrateReward::Weapon(WeaponKind::RcMissile),
    CrateReward::Weapon(WeaponKind::DeathRay),
    CrateReward::Weapon(WeaponKind::Mine),
    CrateReward::Equipment(EquipmentKind::Shield),
    CrateReward::Equipment(EquipmentKind::ElToro),
];

#[derive(Debug, Copy, Clone, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum MatchMode {
    #[default]
    Classic,
    Brawl,
    ItemSame,
    ItemDifferent,
}

impl CrateReward {
    pub fn sdk_name(self) -> &'static str {
        match self {
            Self::Weapon(WeaponKind::Bullet) => "bullet",
            Self::Weapon(WeaponKind::Laser) => "laser",
            Self::Weapon(WeaponKind::Frag) => "frag",
            Self::Weapon(WeaponKind::Gatling) => "gatling",
            Self::Weapon(WeaponKind::Homing) => "homing",
            Self::Weapon(WeaponKind::RcMissile) => "remote",
            Self::Weapon(WeaponKind::DeathRay) => "death_ray",
            Self::Weapon(WeaponKind::Mine) => "mine",
            Self::Equipment(EquipmentKind::Shield) => "shield",
            Self::Equipment(EquipmentKind::ElToro) => "el_toro",
        }
    }
}

impl MatchMode {
    pub fn decode(value: u8) -> Result<Self, String> {
        match value {
            0 => Ok(Self::Classic),
            1 => Ok(Self::Brawl),
            2 => Ok(Self::ItemSame),
            3 => Ok(Self::ItemDifferent),
            _ => Err(format!("不支持的对战模式 {value}，请同步升级")),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Brawl => "brawl",
            _ => "item",
        }
    }
    pub fn item_mode(self) -> Option<&'static str> {
        match self {
            Self::ItemSame => Some("same"),
            Self::ItemDifferent => Some("different"),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "经典",
            Self::Brawl => "乱斗",
            Self::ItemSame => "相同道具",
            Self::ItemDifferent => "不同道具",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Classic => Self::Brawl,
            Self::Brawl => Self::ItemSame,
            Self::ItemSame => Self::ItemDifferent,
            Self::ItemDifferent => Self::Classic,
        }
    }
    pub fn cap(self, seats: usize, classic: CrateSettings) -> CrateSettings {
        match self {
            Self::Classic => classic,
            Self::Brawl => CrateSettings::new(2 + seats.div_ceil(2), 1.0),
            _ => CrateSettings::new(0, 1.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropAttempt {
    Full,
    NoPosition,
    Placed(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ModeState {
    pub active: MatchMode,
    pub next: MatchMode,
    pub seed: u64,
    pub index: u64,
    pub elapsed: u64,
    pub rng: SplitMix64,
    pub assigned: Vec<CrateReward>,
    pub pool: Vec<CrateReward>,
    pub classic: CrateSettings,
}

fn shuffle<T>(items: &mut [T], rng: &mut SplitMix64) {
    for i in (1..items.len()).rev() {
        items.swap(i, rng.rand_int((i + 1) as u32) as usize);
    }
}

// A uniform random cycle gives each seat a different symbol, without replacement.
// The order of base symbols is shuffled every nine rounds. Training batches span seven:
// keep the unfinished batch's symbols at the back of the next bag. 7*9 boundaries
// coincide, so random access to a draw reconstructs at most seven shuffles, never a
// user-controlled number of rounds. No part of this deck is serialized to bots.
fn deal(
    mode: MatchMode,
    seed: u64,
    index: u64,
    count: usize,
    pool: &[CrateReward],
) -> Vec<CrateReward> {
    if mode.item_mode().is_none() || pool.is_empty() {
        return vec![];
    }
    let n = pool.len();
    let mut cycle = pool.to_vec();
    let mut rng = SplitMix64::new(
        seed ^ 0x49d4_ea77_5466_231b ^ (index / (n as u64 * 7)).wrapping_mul(0xb4f7_1eda_3acb_7881),
    );
    shuffle(&mut cycle, &mut rng);
    let mut order: Vec<_> = (0..n).collect();
    for bag in 0..=(index / n as u64 % 7) as usize {
        let carried = if n == 9 { bag * n % 7 } else { 0 };
        let tail = order[n - carried..].to_vec();
        shuffle(&mut order, &mut rng);
        if carried != 0 {
            // Uniform from the eligible symbols, then reshuffle the remaining ones.
            order.sort_by_key(|v| tail.contains(v));
            shuffle(&mut order[7 - carried..], &mut rng);
        }
    }
    let first = order[(index % n as u64) as usize];
    (0..count)
        .map(|i| cycle[(first + if mode == MatchMode::ItemSame { 0 } else { i }) % n])
        .collect()
}

impl ModeState {
    pub fn encode(&self, w: &mut BinWriter) {
        w.write_u8(MODE_VERSION);
        w.write_u8(self.active as u8);
        w.write_u8(self.next as u8);
        w.write_u64(self.seed);
        w.write_u64(self.index);
        w.write_u64(self.elapsed);
        w.write_u64(self.rng.state());
        w.write_crate_settings(self.classic);
        w.write_u8(self.pool.len() as u8);
        for &v in &self.pool {
            w.write_u8(v.encode_tag());
        }
        w.write_u8(self.assigned.len() as u8);
        for &v in &self.assigned {
            w.write_u8(v.encode_tag());
        }
    }
    pub fn decode(r: &mut BinReader<'_>, seats: usize, tick: u64) -> Result<Self, String> {
        if r.read_u8()? != MODE_VERSION {
            return Err("不支持的模式快照版本，请同步升级".into());
        }
        let active = MatchMode::decode(r.read_u8()?)?;
        let next = MatchMode::decode(r.read_u8()?)?;
        let seed = r.read_u64()?;
        let index = r.read_u64()?;
        let elapsed = r.read_u64()?;
        let rng = SplitMix64::new(r.read_u64()?);
        let classic = r.read_crate_settings()?;
        let n = usize::from(r.read_u8()?);
        if !(1..=ITEMS.len()).contains(&n) {
            return Err("模式奖池大小无效".into());
        }
        let mut pool = Vec::with_capacity(n);
        for _ in 0..n {
            let x = CrateReward::decode_tag(r.read_u8()?)?;
            if !ITEMS.contains(&x) || pool.contains(&x) {
                return Err("模式奖池重复或越界".into());
            }
            pool.push(x);
        }
        let len = usize::from(r.read_u8()?);
        if elapsed > tick
            || len
                != (if active.item_mode().is_some() {
                    seats
                } else {
                    0
                })
        {
            return Err("模式快照时钟或席位数不匹配".into());
        }
        let mut assigned = Vec::with_capacity(len);
        for _ in 0..len {
            let reward = CrateReward::decode_tag(r.read_u8()?)?;
            if !ITEMS.contains(&reward) {
                return Err("开局道具不在奖池".into());
            }
            assigned.push(reward);
        }
        if assigned != deal(active, seed, index, seats, &pool) {
            return Err("模式分配与轮换位置不一致".into());
        }
        Ok(Self {
            active,
            next,
            seed,
            index,
            elapsed,
            rng,
            classic,
            assigned,
            pool,
        })
    }
}

impl Battle {
    pub fn mode(&self) -> MatchMode {
        self.mode_state
            .as_ref()
            .map_or(MatchMode::Classic, |m| m.active)
    }
    pub fn next_mode(&self) -> MatchMode {
        self.mode_state
            .as_ref()
            .map_or(MatchMode::Classic, |m| m.next)
    }
    pub fn opening_items(&self) -> &[CrateReward] {
        self.mode_state.as_ref().map_or(&[], |m| &m.assigned)
    }
    pub fn brawl_elapsed(&self) -> Option<u64> {
        self.mode_state
            .as_ref()
            .filter(|m| m.active == MatchMode::Brawl)
            .map(|m| m.elapsed)
    }
    /// Call once after generating the classic map/spawns. A later change is queued, never applied mid-fight.
    pub fn start_mode(&mut self, mode: MatchMode, seed: u64, index: u64) {
        if self.tick() != 0 || self.mode_state.is_some() {
            self.queue_mode(mode, seed);
            return;
        }
        self.deal_round(mode, seed, index, &ITEMS);
    }
    /// Explicit item-only drill. A one-element pool is the fixed-loadout variant.
    pub fn start_item_drill(
        &mut self,
        mode: MatchMode,
        seed: u64,
        index: u64,
        pool: &[CrateReward],
    ) -> Result<(), String> {
        if self.tick() != 0
            || self.mode_state.is_some()
            || mode.item_mode().is_none()
            || pool.is_empty()
            || pool.len() > ITEMS.len()
            || pool
                .iter()
                .enumerate()
                .any(|(i, v)| !ITEMS.contains(v) || pool[..i].contains(v))
        {
            return Err(
                "item drill requires a fresh round and nonempty unique special items".into(),
            );
        }
        self.deal_round(mode, seed, index, pool);
        Ok(())
    }
    pub(crate) fn deal_round(
        &mut self,
        mode: MatchMode,
        seed: u64,
        index: u64,
        pool: &[CrateReward],
    ) {
        if mode == MatchMode::Classic {
            self.mode_state = None;
            return;
        }
        let classic = self.crate_settings();
        self.crates
            .set_settings(mode.cap(self.tanks().len(), classic));
        let assigned = deal(mode, seed, index, self.tanks().len(), pool);
        for (i, &reward) in assigned.iter().enumerate() {
            match reward {
                CrateReward::Weapon(w) => {
                    self.debug_set_weapon(i, w);
                }
                CrateReward::Equipment(e) => {
                    self.set_equipment(i, Some(e));
                }
            }
        }
        self.mode_state = Some(ModeState {
            active: mode,
            next: mode,
            seed,
            index,
            elapsed: 0,
            rng: SplitMix64::new(
                seed ^ 0xad92_a541_5466_231b ^ index.wrapping_mul(0x9e37_79b9_7f4a_7c15),
            ),
            assigned,
            pool: pool.to_vec(),
            classic,
        });
    }
    pub fn queue_mode(&mut self, mode: MatchMode, seed: u64) {
        if self.mode() == MatchMode::Classic && mode == MatchMode::Classic {
            self.mode_state = None;
            return;
        }
        let classic = self.crate_settings();
        self.mode_state
            .get_or_insert_with(|| ModeState {
                active: MatchMode::Classic,
                next: mode,
                seed,
                index: 0,
                elapsed: 0,
                rng: SplitMix64::new(seed),
                assigned: vec![],
                pool: ITEMS.to_vec(),
                classic,
            })
            .next = mode;
    }
    /// Only for pre-T12 local toggles, legacy room flag and --brawl-crates. Record even failed RNG draws.
    pub fn finish_legacy_brawl_tick(&mut self, due: &mut Option<u64>) -> bool {
        if self.mode() != MatchMode::Classic
            || self.phase() != crate::RoundPhase::Playing
            || !self.first_crate_wave_done()
        {
            return false;
        }
        let next = self
            .tick()
            .saturating_add(crate::BRAWL_CRATE_INTERVAL_TICKS);
        if self.tick() < *due.get_or_insert(next) {
            return false;
        }
        let _ = self.debug_spawn_crate();
        *due = Some(next);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BattleOptions, RoundRecorder, SimEvent, TankInput, TtrepReplay};
    fn battle(n: usize, mode: MatchMode) -> Battle {
        let mut b =
            Battle::new_configured_round(n, BattleOptions::default(), None, 4399, false, false)
                .unwrap();
        b.start_mode(mode, 4399, 0);
        b
    }
    fn step(b: &mut Battle) {
        b.step(&vec![TankInput::default(); b.tanks().len()])
            .unwrap();
    }
    #[test]
    fn t12_equivalent_construction_and_only_one_absolute_clock() {
        for n in 2..=8 {
            let c = battle(n, MatchMode::Classic);
            let mut b = battle(n, MatchMode::Brawl);
            assert_eq!(b.maze(), c.maze());
            assert_eq!(b.tanks(), c.tanks());
            assert_eq!(b.spread_spawns(), c.spread_spawns());
            assert_eq!(b.crate_settings().max_crates(), 2 + n.div_ceil(2));
            for i in 1..=750 {
                let prev = b.to_state_bytes();
                step(&mut b);
                assert_eq!(
                    b.last_drop_attempt().is_some(),
                    i >= 75 && (i - 75) % 50 == 0,
                    "n={n} i={i}"
                );
                if i == 75 {
                    assert_eq!(
                        b.last_drop_attempt(),
                        Some(DropAttempt::Placed(n.div_ceil(2)))
                    );
                }
                if i > 75 {
                    assert!(
                        b.last_events()
                            .iter()
                            .filter(|e| matches!(e, SimEvent::CrateSpawned { .. }))
                            .count()
                            <= 1
                    );
                }
                if matches!(i,74..=76|124..=126|349..=550) {
                    let mut other = Battle::from_state_bytes(&prev).unwrap();
                    step(&mut other);
                    assert_eq!(other.to_state_bytes(), b.to_state_bytes());
                    assert_eq!(other.last_events(), b.last_events());
                    assert_eq!(other.last_drop_attempt(), b.last_drop_attempt());
                }
                assert!(b.snapshot().crates().len() <= 2 + n.div_ceil(2));
            }
            b.restart_round().unwrap();
            assert_eq!(b.brawl_elapsed(), Some(0));
            for _ in 0..74 {
                step(&mut b);
                assert_eq!(b.last_drop_attempt(), None);
            }
            step(&mut b);
            assert!(b.last_drop_attempt().is_some());
        }
    }

    #[test]
    fn t12_nine_bag_seven_batch_balance_and_no_replacement() {
        for seed in 0..16 {
            for mode in [MatchMode::ItemSame, MatchMode::ItemDifferent] {
                let hands: Vec<_> = (0..126)
                    .map(|idx| deal(mode, seed, idx, 8, &ITEMS))
                    .collect();
                for hand in &hands {
                    for i in 1..8 {
                        assert_eq!(hand[..i].contains(&hand[i]), mode == MatchMode::ItemSame);
                    }
                }
                for packet in [7, 9] {
                    for group in hands.chunks_exact(packet) {
                        for seat in 0..8 {
                            for i in 0..packet {
                                assert!(group[..i].iter().all(|h| h[seat] != group[i][seat]));
                            }
                        }
                    }
                }
            }
            let small = deal(MatchMode::ItemDifferent, seed, 1, 8, &ITEMS[..3]);
            assert_ne!(small[0], small[1]);
            assert_ne!(small[1], small[2]);
            assert_ne!(small[0], small[2]);
            assert_eq!(small[0], small[3]);
        }
    }

    #[test]
    fn t12_initial_grants_are_real_exclusive_and_draws_never_change_map_rng() {
        for mode in [MatchMode::ItemSame, MatchMode::ItemDifferent] {
            let mut b = battle(8, mode);
            let mut c = battle(8, MatchMode::Classic);
            let mut seen = Vec::new();
            for index in 0..9 {
                assert_eq!(b.maze(), c.maze());
                assert_eq!(b.opening_items(), deal(mode, 4399, index, 8, &ITEMS));
                for (i, &item) in b.opening_items().iter().enumerate() {
                    let t = &b.tanks()[i];
                    assert_eq!(t.pose(), c.tanks()[i].pose());
                    assert_eq!(t.weapon(), item.weapon().unwrap_or(WeaponKind::Bullet));
                    assert_eq!(t.equipment(), item.equipment());
                }
                assert!(!seen.contains(&b.opening_items()[0]));
                seen.push(b.opening_items()[0]);
                assert_eq!(Battle::from_state_bytes(&b.to_state_bytes()).unwrap(), b);
                b.restart_round().unwrap();
                c.restart_round().unwrap();
            }
            assert_eq!(seen.len(), 9);
            for _ in 0..650 {
                step(&mut b);
                assert!(b.snapshot().crates().is_empty());
            }
        }
    }
    #[test]
    fn t12_queue_boundary_and_mid_clock_segment_replay_roundtrip() {
        for mode in [
            MatchMode::Brawl,
            MatchMode::ItemSame,
            MatchMode::ItemDifferent,
            MatchMode::Classic,
        ] {
            let mut b = battle(2, mode);
            for _ in 0..74 {
                step(&mut b);
            }
            let mut rec = RoundRecorder::start(&b, 4399, None, vec!["l".into(), "r".into()]);
            for i in 0..53 {
                if i == 2 {
                    b.queue_mode(mode.next(), 4399);
                    rec.record_next_mode(mode.next(), 4399);
                }
                rec.record_tick_inputs(&[0, 0]);
                step(&mut b);
            }
            b.queue_mode(mode.next().next(), 4399);
            rec.record_next_mode(mode.next().next(), 4399);
            assert_eq!(b.mode(), mode);
            let replay =
                TtrepReplay::decode(&rec.build_replay(1).unwrap().encode().unwrap()).unwrap();
            let mut copy = replay.build_battle().unwrap();
            let (mut input, mut hits) = (vec![], vec![]);
            for i in 0..replay.total_ticks {
                assert!(replay.step_replay_tick(&mut copy, i, &mut input, &mut hits));
            }
            assert_eq!(copy.to_state_bytes(), b.to_state_bytes());
            b.restart_round().unwrap();
            copy.restart_round().unwrap();
            assert_eq!(copy.mode(), mode.next().next());
            assert_eq!(copy.to_state_bytes(), b.to_state_bytes());
        }
    }
}
