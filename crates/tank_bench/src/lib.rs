//! Shared deterministic scenarios and bit-exact FNV-1a 64-bit state hashing
//! for benchmarking and regression gating.

use tank_ai::LaikaBot;
use tank_core::{
    Battle, BattleOptions, EquipmentKind, EquipmentSnapshot, GameRng, Hit, MazeOptions, Point,
    ProjectileKind, RenderSnapshot, RoundPhase, SplitMix64, TankInput, ToroPhase, WeaponKind,
};

/// Standard 64-bit FNV-1a hasher for bit-exact state verification (Rapier-style).
#[derive(Clone, Copy, Debug)]
pub struct Fnv1a64(u64);

impl Default for Fnv1a64 {
    fn default() -> Self {
        Self::new()
    }
}

impl Fnv1a64 {
    pub const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    pub const PRIME: u64 = 0x0100_0000_01b3;

    #[inline]
    pub const fn new() -> Self {
        Self(Self::OFFSET)
    }

    #[inline]
    pub fn finish(self) -> u64 {
        self.0
    }

    #[inline]
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        let mut h = self.0;
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(Self::PRIME);
        }
        self.0 = h;
    }

    #[inline]
    pub fn write_u8(&mut self, v: u8) {
        self.write_bytes(&[v]);
    }

    #[inline]
    pub fn write_u16(&mut self, v: u16) {
        self.write_bytes(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_u32(&mut self, v: u32) {
        self.write_bytes(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_u64(&mut self, v: u64) {
        self.write_bytes(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_usize(&mut self, v: usize) {
        self.write_u64(v as u64);
    }

    #[inline]
    pub fn write_bool(&mut self, v: bool) {
        self.write_u8(u8::from(v));
    }

    #[inline]
    pub fn write_f64(&mut self, v: f64) {
        self.write_u64(v.to_bits());
    }

    #[inline]
    pub fn write_point(&mut self, p: Point) {
        self.write_f64(p.x);
        self.write_f64(p.y);
    }
}

pub fn input_bits(input: TankInput) -> u8 {
    u8::from(input.forward)
        | (u8::from(input.backward) << 1)
        | (u8::from(input.left) << 2)
        | (u8::from(input.right) << 3)
        | (u8::from(input.fire) << 4)
}

fn weapon_disc(w: WeaponKind) -> u8 {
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

fn projectile_disc(k: ProjectileKind) -> u8 {
    match k {
        ProjectileKind::FragBomb => 0,
        ProjectileKind::Fragment => 1,
        ProjectileKind::Gatling => 2,
        ProjectileKind::Homing => 3,
        ProjectileKind::RcMissile => 4,
    }
}

fn toro_phase_disc(p: ToroPhase) -> (u8, u32) {
    match p {
        ToroPhase::Ready => (0, 0),
        ToroPhase::Charging { ticks_left } => (1, ticks_left),
        ToroPhase::Running { ticks_left } => (2, ticks_left),
    }
}

/// Bit-exact hash of a full `RenderSnapshot` and the tick's `Hit` events.
pub fn hash_tick_state(h: &mut Fnv1a64, snap: &RenderSnapshot, hits: &[Hit]) {
    h.write_u64(snap.tick());
    h.write_u64(snap.round_number());
    match snap.phase() {
        RoundPhase::Playing => h.write_u8(0),
        RoundPhase::Aftermath { ticks_left } => {
            h.write_u8(1);
            h.write_u16(ticks_left);
        }
        RoundPhase::Frozen { ticks_left } => {
            h.write_u8(2);
            h.write_u16(ticks_left);
        }
        RoundPhase::Reset { ticks_left } => {
            h.write_u8(3);
            h.write_u16(ticks_left);
        }
    }
    let (w, ht) = snap.dimensions();
    h.write_u32(w);
    h.write_u32(ht);
    h.write_f64(snap.scale());

    h.write_usize(snap.tanks().len());
    for t in snap.tanks() {
        h.write_usize(t.id);
        h.write_u8(t.team.unwrap_or(255));
        h.write_point(t.pose.position);
        h.write_f64(t.pose.angle_deg);
        h.write_bool(t.alive);
        h.write_u64(t.score);
        h.write_usize(t.live_bullets);
        h.write_u8(weapon_disc(t.weapon));
        h.write_u32(t.mines_left);
        h.write_bool(t.control_locked);
        h.write_usize(t.collision_points.len());
        for &cp in &t.collision_points {
            h.write_point(cp);
        }
    }

    h.write_usize(snap.bullets().len());
    for b in snap.bullets() {
        h.write_usize(b.owner);
        h.write_point(b.position);
        h.write_point(b.velocity);
    }

    h.write_usize(snap.projectiles().len());
    for p in snap.projectiles() {
        h.write_u8(projectile_disc(p.kind));
        h.write_usize(p.owner);
        h.write_point(p.position);
        h.write_point(p.velocity);
        h.write_f64(p.angle_deg);
        h.write_f64(p.opacity);
        h.write_bool(p.homing_active);
        h.write_usize(p.homing_target.unwrap_or(usize::MAX));
    }

    h.write_usize(snap.lasers().len());
    for l in snap.lasers() {
        h.write_usize(l.owner);
        h.write_usize(l.points.len());
        for &pt in &l.points {
            h.write_point(pt);
        }
    }

    h.write_usize(snap.aimers().len());
    for a in snap.aimers() {
        h.write_usize(a.owner);
        h.write_usize(a.reflection.unwrap_or(usize::MAX));
        h.write_usize(a.points.len());
        for &pt in &a.points {
            h.write_point(pt);
        }
    }

    h.write_usize(snap.death_rays().len());
    for dr in snap.death_rays() {
        h.write_usize(dr.owner);
        h.write_u32(dr.warmup_left);
        h.write_u32(dr.active_left);
        h.write_usize(dr.points.len());
        for &pt in &dr.points {
            h.write_point(pt);
        }
    }

    h.write_usize(snap.mines().len());
    for m in snap.mines() {
        h.write_usize(m.owner);
        h.write_point(m.position);
        h.write_f64(m.opacity);
        h.write_bool(m.armed);
        h.write_u32(m.deadly_delay);
    }

    h.write_usize(snap.crates().len());
    for (i, c) in snap.crates().iter().enumerate() {
        h.write_point(c.position);
        h.write_bool(c.landed);
        h.write_f64(c.angle_deg);
        h.write_u8(snap.crate_weapon(i).map_or(255, weapon_disc));
    }

    h.write_usize(snap.equipment().len());
    for eq in snap.equipment() {
        match *eq {
            EquipmentSnapshot::Shield {
                owner,
                radius,
                impacts_left,
                ..
            } => {
                h.write_u8(1);
                h.write_usize(owner);
                h.write_f64(radius);
                h.write_usize(impacts_left);
            }
            EquipmentSnapshot::ElToro {
                owner,
                phase,
                impacts_left,
                ..
            } => {
                h.write_u8(2);
                h.write_usize(owner);
                let (d, left) = toro_phase_disc(phase);
                h.write_u8(d);
                h.write_u32(left);
                h.write_u32(impacts_left);
            }
            EquipmentSnapshot::ElectroShield {
                owner,
                radius,
                charges_left,
                ticks_left,
                ..
            } => {
                h.write_u8(3);
                h.write_usize(owner);
                h.write_f64(radius);
                h.write_u8(charges_left);
                h.write_u32(ticks_left);
            }
        }
    }

    h.write_usize(hits.len());
    for hit in hits {
        h.write_usize(hit.owner);
        h.write_usize(hit.victim);
    }
}

/// Deterministic random held-input driver so tanks move, turn, slide on walls, and fire.
pub struct RandomDriver {
    rng: SplitMix64,
    held: Vec<(TankInput, u32)>,
}

impl RandomDriver {
    pub fn new(tanks: usize, seed: u64) -> Self {
        Self {
            rng: SplitMix64::new(seed),
            held: vec![(TankInput::default(), 0); tanks],
        }
    }

    pub fn fill_inputs(&mut self, out: &mut Vec<TankInput>) {
        out.clear();
        for (inp, left) in &mut self.held {
            if *left == 0 {
                let r = self.rng.rand_int(16);
                *inp = TankInput {
                    forward: (r & 1) != 0 || r > 11,
                    backward: r == 2,
                    left: (r & 4) != 0,
                    right: (r & 8) != 0 && (r & 4) == 0,
                    fire: false,
                };
                *left = 3 + self.rng.rand_int(20);
            }
            *left -= 1;
            inp.fire = self.rng.rand_int(6) == 0;
            out.push(*inp);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GoldenDigest {
    pub name: &'static str,
    pub state_hash: u64,
    pub input_hash: u64,
    pub rounds: u64,
    pub hits: usize,
}

pub fn run_golden_classic_2p() -> GoldenDigest {
    let mut battle =
        Battle::new_random_round_with_options(2, BattleOptions::default(), None, 0x1001).unwrap();
    let mut driver = RandomDriver::new(2, 0x2002);
    let mut inputs = Vec::with_capacity(2);
    let mut sh = Fnv1a64::new();
    let mut ih = Fnv1a64::new();
    let mut hits = 0usize;
    for _ in 0..1_200 {
        driver.fill_inputs(&mut inputs);
        for &inp in &inputs {
            ih.write_u8(input_bits(inp));
        }
        let rep = battle.step(&inputs).unwrap();
        hits += rep.hits.len();
        let snap = battle.snapshot();
        hash_tick_state(&mut sh, &snap, &rep.hits);
    }
    GoldenDigest {
        name: "classic_2p_random_1200",
        state_hash: sh.finish(),
        input_hash: ih.finish(),
        rounds: battle.round_number(),
        hits,
    }
}

fn run_golden_arena_weapons(
    name: &'static str,
    tanks: usize,
    ticks: u64,
    seed: u64,
) -> GoldenDigest {
    let maze_opts = MazeOptions::for_arena(tanks);
    let opts = BattleOptions::arena(tanks);
    let mut battle =
        Battle::new_random_round_with_options(tanks, opts, Some(maze_opts), seed).unwrap();
    let mut driver = RandomDriver::new(tanks, seed ^ 0x5A5A_1234);
    let mut wrng = SplitMix64::new(seed ^ 0xBEEF);
    let mut inputs = Vec::with_capacity(tanks);
    let mut sh = Fnv1a64::new();
    let mut ih = Fnv1a64::new();
    let mut hits = 0usize;
    for t in 0..ticks {
        if t % 30 == 0 {
            for id in 0..tanks {
                let w = WeaponKind::IMPLEMENTED_SPECIALS
                    [wrng.rand_int(WeaponKind::IMPLEMENTED_SPECIALS.len() as u32) as usize];
                battle.debug_set_weapon(id, w);
                if (id + (t as usize / 30)) % 4 == 0 {
                    battle.set_equipment(id, Some(EquipmentKind::Shield));
                } else if (id + (t as usize / 30)) % 5 == 0 {
                    battle.set_equipment(id, Some(EquipmentKind::ElToro));
                }
            }
        }
        driver.fill_inputs(&mut inputs);
        for &inp in &inputs {
            ih.write_u8(input_bits(inp));
        }
        let rep = battle.step(&inputs).unwrap();
        hits += rep.hits.len();
        let snap = battle.snapshot();
        hash_tick_state(&mut sh, &snap, &rep.hits);
    }
    GoldenDigest {
        name,
        state_hash: sh.finish(),
        input_hash: ih.finish(),
        rounds: battle.round_number(),
        hits,
    }
}

pub fn run_golden_arena_4p_weapons() -> GoldenDigest {
    run_golden_arena_weapons("arena_4p_weapons_600", 4, 600, 0x4004)
}

pub fn run_golden_arena_16p_weapons() -> GoldenDigest {
    run_golden_arena_weapons("arena_16p_weapons_300", 16, 300, 0x1616)
}

fn run_golden_laika(
    name: &'static str,
    tanks: usize,
    ticks: u64,
    arena: bool,
    seed: u64,
) -> GoldenDigest {
    let (opts, maze_opts) = if arena {
        (BattleOptions::arena(tanks), Some(MazeOptions::for_arena(tanks)))
    } else {
        (BattleOptions::default(), None)
    };
    let mut battle =
        Battle::new_random_round_with_options(tanks, opts, maze_opts, seed).unwrap();
    let mut bots: Vec<LaikaBot> = (0..tanks)
        .map(|id| LaikaBot::new(id, opts.battle).with_round_start_seed(seed ^ (id as u64 + 17)))
        .collect();
    let mut inputs = Vec::with_capacity(tanks);
    let mut snapshot = battle.snapshot();
    let mut sh = Fnv1a64::new();
    let mut ih = Fnv1a64::new();
    let mut hits = 0usize;
    for _ in 0..ticks {
        inputs.clear();
        for bot in &mut bots {
            let inp = bot.input(battle.maze(), &snapshot);
            ih.write_u8(input_bits(inp));
            inputs.push(inp);
        }
        let rep = battle.step(&inputs).unwrap();
        hits += rep.hits.len();
        snapshot = battle.snapshot();
        hash_tick_state(&mut sh, &snapshot, &rep.hits);
    }
    GoldenDigest {
        name,
        state_hash: sh.finish(),
        input_hash: ih.finish(),
        rounds: battle.round_number(),
        hits,
    }
}

pub fn run_golden_laika_2p_classic() -> GoldenDigest {
    run_golden_laika("laika_2p_classic_600", 2, 600, false, 0x7777)
}

pub fn run_golden_laika_8p_arena() -> GoldenDigest {
    run_golden_laika("laika_8p_arena_300", 8, 300, true, 0x8888)
}

pub fn all_golden_digests() -> [GoldenDigest; 5] {
    [
        run_golden_classic_2p(),
        run_golden_arena_4p_weapons(),
        run_golden_arena_16p_weapons(),
        run_golden_laika_2p_classic(),
        run_golden_laika_8p_arena(),
    ]
}
