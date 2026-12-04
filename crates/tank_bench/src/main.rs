//! Headless performance harness and golden hash reporter for tank_core / tank_ai / tank_arena.
//!
//! Avoids per-tick `Instant::now()` inside hot loops (which costs ~11-12 us on Win2016 VMs);
//! uses whole-run wall-clock timing, a global allocation counter, and optional `rdtsc` AI stage profiling.

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use tank_ai::profile::{ai_profile_snapshot, reset_ai_profile};
use tank_ai::{LaikaBot, WorldThreats};
use tank_arena::protocol::{parse_action_with_tick, PreparedTickObservation};
use tank_bench::{all_golden_digests, RandomDriver};
use tank_core::{
    Battle, BattleOptions, EquipmentKind, GameRng, MazeOptions, RenderSnapshot, SplitMix64,
    TankInput, WeaponKind,
};

struct CountingAlloc;

static ALLOC_COUNT: AtomicU64 = AtomicU64::new(0);
static ALLOC_BYTES: AtomicU64 = AtomicU64::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOC_COUNT.fetch_add(1, Relaxed);
        ALLOC_BYTES.fetch_add(layout.size() as u64, Relaxed);
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOC_COUNT.fetch_add(1, Relaxed);
        ALLOC_BYTES.fetch_add(new_size as u64, Relaxed);
        System.realloc(ptr, layout, new_size)
    }
}

#[global_allocator]
static GLOBAL_ALLOC: CountingAlloc = CountingAlloc;

#[inline]
fn alloc_counters() -> (u64, u64) {
    (ALLOC_COUNT.load(Relaxed), ALLOC_BYTES.load(Relaxed))
}

fn measure_timer_overhead() {
    let n = 50_000u64;
    let s = Instant::now();
    let mut acc = 0u128;
    for _ in 0..n {
        acc += Instant::now().elapsed().as_nanos();
    }
    let inst_ns = s.elapsed().as_secs_f64() * 1e9 / n as f64;

    #[cfg(target_arch = "x86_64")]
    let (tsc_ns, tsc_guard) = {
        let s = Instant::now();
        let mut a = 0u64;
        for _ in 0..n {
            a = a.wrapping_add(unsafe { std::arch::x86_64::_rdtsc() });
        }
        (s.elapsed().as_secs_f64() * 1e9 / n as f64, a)
    };
    #[cfg(not(target_arch = "x86_64"))]
    let (tsc_ns, tsc_guard) = (0.0, 0u64);

    println!(
        "timer: Instant::now()+elapsed = {inst_ns:.0} ns | rdtsc = {tsc_ns:.1} ns [guard={}]",
        (acc as u64 ^ tsc_guard) & 1
    );
}

fn equip_special_stress(battle: &mut Battle, tanks: usize, rng: &mut SplitMix64) {
    for id in 0..tanks {
        let w = WeaponKind::IMPLEMENTED_SPECIALS
            [rng.rand_int(WeaponKind::IMPLEMENTED_SPECIALS.len() as u32) as usize];
        battle.debug_set_weapon(id, w);
        let r = rng.rand_int(6);
        if r == 0 {
            battle.set_equipment(id, Some(EquipmentKind::Shield));
        } else if r == 1 {
            battle.set_equipment(id, Some(EquipmentKind::ElToro));
        }
    }
}

fn bench_core_steady(tanks: usize, ticks: u64, with_snap: bool, weapon_stress: bool, seed: u64) {
    let (opts, maze_opts) = if tanks == 2 {
        (BattleOptions::default(), None)
    } else {
        (BattleOptions::arena(tanks), Some(MazeOptions::for_arena(tanks)))
    };
    let mut battle = Battle::new_random_round_with_options(tanks, opts, maze_opts, seed).unwrap();
    let mut driver = RandomDriver::new(tanks, seed ^ 0x9E37_79B9);
    let mut wrng = SplitMix64::new(seed ^ 0x7777);
    let mut inputs = Vec::with_capacity(tanks);
    let mut sink = 0usize;

    let (a0, b0) = alloc_counters();
    let t0 = Instant::now();
    for t in 0..ticks {
        if weapon_stress && t % 40 == 0 {
            equip_special_stress(&mut battle, tanks, &mut wrng);
        }
        driver.fill_inputs(&mut inputs);
        let rep = battle.step(black_box(&inputs)).unwrap();
        sink = sink.wrapping_add(rep.hits.len());
        if with_snap {
            let snap = battle.snapshot();
            sink = sink.wrapping_add(snap.tanks().len());
        }
    }
    let secs = t0.elapsed().as_secs_f64();
    let (a1, b1) = alloc_counters();
    let label = match (with_snap, weapon_stress) {
        (false, false) => "core_step",
        (true, false) => "core_step+snap",
        (false, true) => "core_step_weapons",
        (true, true) => "core_step+snap_weap",
    };
    println!(
        "{label:<20} {tanks:>2}P | {:>9.0} ticks/s | {:>6.2} us/tick | allocs/t {:>5.1} | bytes/t {:>7.0} | rounds={:<4} [{}]",
        ticks as f64 / secs,
        secs * 1e6 / ticks as f64,
        (a1 - a0) as f64 / ticks as f64,
        (b1 - b0) as f64 / ticks as f64,
        battle.round_number(),
        sink & 7
    );
}

fn bench_micro_and_mcts(tanks: usize) {
    let (opts, maze_opts) = if tanks == 2 {
        (BattleOptions::default(), None)
    } else {
        (BattleOptions::arena(tanks), Some(MazeOptions::for_arena(tanks)))
    };
    let mut battle =
        Battle::new_random_round_with_options(tanks, opts, maze_opts, 0xCAFE + tanks as u64)
            .unwrap();
    let mut wrng = SplitMix64::new(0x1234 + tanks as u64);
    equip_special_stress(&mut battle, tanks, &mut wrng);
    let mut driver = RandomDriver::new(tanks, 0x4321 + tanks as u64);
    let mut inputs = Vec::with_capacity(tanks);
    for _ in 0..18 {
        driver.fill_inputs(&mut inputs);
        battle.step(&inputs).unwrap();
    }

    let snap_iters = 20_000u64;
    let (a0, b0) = alloc_counters();
    let s = Instant::now();
    let mut sink = 0usize;
    for _ in 0..snap_iters {
        let snap: RenderSnapshot = battle.snapshot();
        sink = sink.wrapping_add(snap.tanks().len());
    }
    let snap_us = s.elapsed().as_secs_f64() * 1e6 / snap_iters as f64;
    let (a1, b1) = alloc_counters();
    let snap_allocs = (a1 - a0) as f64 / snap_iters as f64;
    let snap_bytes = (b1 - b0) as f64 / snap_iters as f64;

    let clone_iters = 40_000u64;
    let (ca0, _) = alloc_counters();
    let s = Instant::now();
    for _ in 0..clone_iters {
        let c = black_box(&battle).clone();
        sink = sink.wrapping_add(c.tanks().len());
    }
    let clone_us = s.elapsed().as_secs_f64() * 1e6 / clone_iters as f64;
    let clone_allocs = (alloc_counters().0 - ca0) as f64 / clone_iters as f64;

    let restart_iters = 1_500u64;
    let mut b_res = battle.clone();
    let s = Instant::now();
    for _ in 0..restart_iters {
        b_res.restart_round().unwrap();
    }
    let restart_us = s.elapsed().as_secs_f64() * 1e6 / restart_iters as f64;

    // 8-step forward MCTS rollout (clone + 8 steps)
    let rollout_iters = 4_000u64;
    let fixed_inputs: Vec<TankInput> = (0..tanks)
        .map(|i| TankInput {
            forward: true,
            left: i % 2 == 0,
            right: i % 2 == 1,
            fire: i % 3 == 0,
            backward: false,
        })
        .collect();
    let s = Instant::now();
    for _ in 0..rollout_iters {
        let mut c = black_box(&battle).clone();
        for _ in 0..8 {
            let rep = c.step(black_box(&fixed_inputs)).unwrap();
            sink = sink.wrapping_add(rep.hits.len());
        }
    }
    let rollout_us = s.elapsed().as_secs_f64() * 1e6 / rollout_iters as f64;
    let rollouts_per_8ms = 8_000.0 / rollout_us;

    let mut reused_snap = battle.snapshot();
    let (sa0, sb0) = alloc_counters();
    let s = Instant::now();
    for _ in 0..snap_iters {
        battle.snapshot_into(&mut reused_snap);
        sink = sink.wrapping_add(reused_snap.tanks().len());
    }
    let snap_into_us = s.elapsed().as_secs_f64() * 1e6 / snap_iters as f64;
    let (sa1, sb1) = alloc_counters();
    let snap_into_allocs = (sa1 - sa0) as f64 / snap_iters as f64;
    let snap_into_bytes = (sb1 - sb0) as f64 / snap_iters as f64;

    println!(
        "micro {tanks:>2}P | snap {snap_us:>5.2} us ({snap_allocs:>4.1} allocs, {snap_bytes:>5.0} B) | snap_into {snap_into_us:>4.2} us ({snap_into_allocs:>3.1} allocs, {snap_into_bytes:>4.0} B) | clone {clone_us:>5.2} us ({clone_allocs:>4.1} allocs) | restart {restart_us:>5.1} us | MCTS-8 {rollout_us:>6.1} us ({rollouts_per_8ms:>5.0}/8ms) [{}]",
        sink & 7
    );
}

fn bench_laika(tanks: usize, ticks: u64, seed: u64, print_profile: bool) {
    let (opts, maze_opts) = if tanks == 2 {
        (BattleOptions::default(), None)
    } else {
        (BattleOptions::arena(tanks), Some(MazeOptions::for_arena(tanks)))
    };

    // 1. Round-start initialization (all N bots on fresh maze)
    let init_rounds = 40u64;
    let (ia0, _) = alloc_counters();
    let s_init = Instant::now();
    let mut sink = 0usize;
    for r in 0..init_rounds {
        let b = Battle::new_random_round_with_options(
            tanks,
            opts,
            maze_opts,
            seed.wrapping_add(r * 97),
        )
        .unwrap();
        let snap = b.snapshot();
        let mut fresh: Vec<LaikaBot> = (0..tanks)
            .map(|id| LaikaBot::new(id, opts.battle).with_round_start_seed(seed + id as u64))
            .collect();
        for bot in &mut fresh {
            let inp = bot.input(b.maze(), &snap);
            sink = sink.wrapping_add(usize::from(inp.fire));
        }
    }
    let init_us = s_init.elapsed().as_secs_f64() * 1e6 / init_rounds as f64;
    let init_allocs = (alloc_counters().0 - ia0) as f64 / init_rounds as f64;

    // 2. Steady-state full Laika match (whole-run timing, zero per-tick Instant overhead)
    let mut battle = Battle::new_random_round_with_options(tanks, opts, maze_opts, seed).unwrap();
    let mut bots: Vec<LaikaBot> = (0..tanks)
        .map(|id| LaikaBot::new(id, opts.battle).with_round_start_seed(seed ^ (id as u64 + 13)))
        .collect();
    let mut inputs = Vec::with_capacity(tanks);
    let mut snapshot = battle.snapshot();
    let mut world = WorldThreats::new();
    let mut alive_bot_ticks = 0u64;
    let mut hits = 0usize;

    reset_ai_profile();
    let (a0, b0) = alloc_counters();
    let t0 = Instant::now();
    for _ in 0..ticks {
        inputs.clear();
        alive_bot_ticks += snapshot.tanks().iter().filter(|t| t.alive).count() as u64;
        world.update(battle.maze(), &snapshot);
        for bot in &mut bots {
            inputs.push(bot.input_with_world(battle.maze(), &snapshot, &world));
        }
        let rep = battle.step(&inputs).unwrap();
        hits += rep.hits.len();
        battle.snapshot_into(&mut snapshot);
    }
    let secs = t0.elapsed().as_secs_f64();
    let (a1, b1) = alloc_counters();
    let prof = ai_profile_snapshot();

    println!(
        "laika {tanks:>2}P | init {init_us:>7.1} us/rnd ({init_allocs:>5.0} allocs) | {:>6.0} ticks/s | {:>6.1} us/tick ({:>5.1} us/alive-bot) | allocs/t {:>5.1} ({:>6.0} B) | rnd={} hits={} [{}]",
        ticks as f64 / secs,
        secs * 1e6 / ticks as f64,
        secs * 1e6 / alive_bot_ticks.max(1) as f64,
        (a1 - a0) as f64 / ticks as f64,
        (b1 - b0) as f64 / ticks as f64,
        battle.round_number(),
        hits,
        sink & 7
    );

    if print_profile && prof.calls > 0 {
        let total = prof.init_round_cycles
            + prof.targets_cycles
            + prof.reposition_cycles
            + prof.timed_opening_cycles
            + prof.threats_observe_cycles
            + prof.goal_and_nav_cycles
            + prof.dodge_cycles
            + prof.fire_and_aim_cycles
            + prof.specials_cycles;
        if total > 0 {
            let pct = |c: u64| 100.0 * c as f64 / total as f64;
            println!(
                "  rdtsc profile ({tanks}P, calls={}): init={:.1}% targets={:.1}% repos={:.1}% timed_open={:.1}% threats={:.1}% nav={:.1}% DODGE={:.1}% fire_aim={:.1}% specials={:.1}%",
                prof.calls,
                pct(prof.init_round_cycles),
                pct(prof.targets_cycles),
                pct(prof.reposition_cycles),
                pct(prof.timed_opening_cycles),
                pct(prof.threats_observe_cycles),
                pct(prof.goal_and_nav_cycles),
                pct(prof.dodge_cycles),
                pct(prof.fire_and_aim_cycles),
                pct(prof.specials_cycles),
            );
        }
    }
}

fn bench_arena_ipc_16p() {
    let opts = BattleOptions::arena(16);
    let maze_opts = MazeOptions::for_arena(16);
    let mut battle =
        Battle::new_random_round_with_options(16, opts, Some(maze_opts), 0xA1E4).unwrap();
    let mut wrng = SplitMix64::new(0x9999);
    equip_special_stress(&mut battle, 16, &mut wrng);
    let mut driver = RandomDriver::new(16, 0x5555);
    let mut inputs = Vec::with_capacity(16);
    for _ in 0..10 {
        driver.fill_inputs(&mut inputs);
        battle.step(&inputs).unwrap();
    }
    let snap = battle.snapshot();
    let sample_reply = "  {\"tick\": 10, \"forward\": true, \"backward\": false, \"left\": true, \"right\": false, \"fire\": true}\n";
    let iters = 1_000u64;
    let mut prepared = PreparedTickObservation::default();
    let mut slot_buf = String::with_capacity(4096);
    // warm up buffer capacities
    prepared.prepare(&snap);
    prepared.encode_into(&snap, 0, &mut slot_buf);
    let (a0, _) = alloc_counters();
    let s = Instant::now();
    let mut payload_bytes = 0usize;
    let mut sink = 0usize;
    for _ in 0..iters {
        payload_bytes = 0;
        prepared.prepare(black_box(&snap));
        for slot in 0..16 {
            prepared.encode_into(black_box(&snap), slot, &mut slot_buf);
            payload_bytes += slot_buf.len();
            let act = parse_action_with_tick(black_box(sample_reply));
            sink = sink.wrapping_add(usize::from(act.0.is_some()));
            black_box(&slot_buf);
        }
    }
    let us = s.elapsed().as_secs_f64() * 1e6 / iters as f64;
    let allocs = (alloc_counters().0 - a0) as f64 / iters as f64;
    println!(
        "arena_ipc_16p        | {:>7.1} us/tick | payload={:>7} B/tick | allocs/t {:>6.1} [{}]",
        us,
        payload_bytes,
        allocs,
        sink & 7
    );

    // 16P zero-alloc RL f32 observation encoding benchmark
    let rl_iters = 5_000u64;
    let mut rl_buf = [0.0f32; tank_core::RL_OBS_DIM];
    let (ra0, _) = alloc_counters();
    let sr = Instant::now();
    let mut rl_acc = 0.0f32;
    for _ in 0..rl_iters {
        for slot in 0..16 {
            tank_core::encode_observation(black_box(&battle), slot, black_box(&mut rl_buf));
            rl_acc += rl_buf[0] + rl_buf[16];
        }
    }
    let rl_us = sr.elapsed().as_secs_f64() * 1e6 / rl_iters as f64;
    let rl_allocs = (alloc_counters().0 - ra0) as f64 / rl_iters as f64;
    println!(
        "rl_obs_f32_16p       | {:>7.2} us/tick ({:>5.2} us/bot) | dim={} | allocs/t {:>4.1} [{:.0}]",
        rl_us,
        rl_us / 16.0,
        tank_core::RL_OBS_DIM,
        rl_allocs,
        rl_acc * 0.0
    );
}

fn bench_multicore_matches(threads: usize, matches_per_thread: usize, ticks_per_match: u64) {
    let s = Instant::now();
    let total_hits: usize = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|tid| {
                scope.spawn(move || {
                    let mut hits = 0usize;
                    let mut inputs = Vec::with_capacity(2);
                    for m in 0..matches_per_thread {
                        let seed = 0x10_0000 + (tid as u64) * 1000 + m as u64;
                        let mut b = Battle::new_random_round_with_options(
                            2,
                            BattleOptions::default(),
                            None,
                            seed,
                        )
                        .unwrap();
                        let mut bots = [
                            LaikaBot::new(0, BattleOptions::default().battle)
                                .with_round_start_seed(seed ^ 1),
                            LaikaBot::new(1, BattleOptions::default().battle)
                                .with_round_start_seed(seed ^ 2),
                        ];
                        let mut snap = b.snapshot();
                        for _ in 0..ticks_per_match {
                            inputs.clear();
                            for bot in &mut bots {
                                inputs.push(bot.input(b.maze(), &snap));
                            }
                            hits += b.step(&inputs).unwrap().hits.len();
                            snap = b.snapshot();
                        }
                    }
                    hits
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).sum()
    });
    let secs = s.elapsed().as_secs_f64();
    let total_matches = (threads * matches_per_thread) as f64;
    let total_ticks = total_matches * ticks_per_match as f64;
    println!(
        "multicore_2p_laika   | threads={threads} | {:>6.1} matches/s ({ticks_per_match} ticks/match) | {:>7.0} ticks/s | hits={total_hits}",
        total_matches / secs,
        total_ticks / secs
    );
}

fn print_golden_hashes() {
    println!("== Golden FNV-1a 64-bit Digests ==");
    for d in all_golden_digests() {
        println!(
            "{:<24} | state=0x{:016x} | input=0x{:016x} | rounds={:<3} | hits={}",
            d.name, d.state_hash, d.input_hash, d.rounds, d.hits
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let only_hash = args.iter().any(|a| a == "--hash");
    let quick = args.iter().any(|a| a == "--quick");
    let profile_ai = args.iter().any(|a| a == "--profile-ai");

    if only_hash {
        print_golden_hashes();
        return;
    }

    println!("=== TankTrouble-Rust Foundation Benchmark ===");
    measure_timer_overhead();

    let scale = if quick { 1u64 } else { 3u64 };

    println!("\n-- 1. Core Steady-State (whole-run timing, no per-tick Instant) --");
    for &n in &[2usize, 4, 8, 16] {
        let base_ticks = (120_000 * scale) / (n as u64);
        bench_core_steady(n, base_ticks, false, false, 21);
        bench_core_steady(n, base_ticks, true, false, 21);
        bench_core_steady(n, base_ticks / 2, false, true, 22);
    }

    println!("\n-- 2. Micro Ops & MCTS 8-Step Rollout --");
    for &n in &[2usize, 8, 16] {
        bench_micro_and_mcts(n);
    }

    println!("\n-- 3. LaikaBot Scaling & AI Substage Profile --");
    for &n in &[2usize, 4, 8, 16] {
        let ticks = (12_000 * scale) / (n as u64);
        bench_laika(n, ticks, 31 + n as u64, profile_ai || cfg!(feature = "profile-ai"));
    }

    println!("\n-- 4. Arena 16P External JSON IPC --");
    bench_arena_ipc_16p();

    println!("\n-- 5. Multi-Core Whole-Machine Throughput (4 threads, 2P Laika) --");
    bench_multicore_matches(4, if quick { 4 } else { 8 }, 600);

    println!();
    print_golden_hashes();
}
