//! Bit-exact FNV-1a determinism guardrails across core physics, special weapons, and Laika AI.
//!
//! Default builds lock onto cross-platform pure-Rust `libm` golden hashes so Windows, Linux,
//! macOS, Android, and WASM stay bit-identical.

use tank_bench::{
    run_golden_arena_16p_weapons, run_golden_arena_4p_weapons, run_golden_classic_2p,
    run_golden_laika_2p_classic, run_golden_laika_8p_arena, GoldenDigest,
};
use tank_core::det_math::USING_LIBM;

const EXPECTED_CLASSIC_2P: GoldenDigest = if USING_LIBM {
    GoldenDigest {
        name: "classic_2p_random_1200",
        state_hash: 0x97f3_65a3_9da0_555c,
        input_hash: 0xac06_23ba_3fbd_f817,
        rounds: 8,
        hits: 14,
    }
} else {
    GoldenDigest {
        name: "classic_2p_random_1200",
        state_hash: 0xdfcd_d204_ca25_2388,
        input_hash: 0xac06_23ba_3fbd_f817,
        rounds: 8,
        hits: 14,
    }
};

const EXPECTED_ARENA_4P: GoldenDigest = if USING_LIBM {
    GoldenDigest {
        name: "arena_4p_weapons_600",
        state_hash: 0x158f_8b99_2b49_e6d0,
        input_hash: 0x072b_37ad_82b3_abb3,
        rounds: 4,
        hits: 13,
    }
} else {
    GoldenDigest {
        name: "arena_4p_weapons_600",
        state_hash: 0x0452_b3a0_4d33_f100,
        input_hash: 0x072b_37ad_82b3_abb3,
        rounds: 4,
        hits: 13,
    }
};

const EXPECTED_ARENA_16P: GoldenDigest = if USING_LIBM {
    GoldenDigest {
        name: "arena_16p_weapons_300",
        state_hash: 0x027a_317e_acf4_76b6,
        input_hash: 0x7fbe_9646_9364_22f8,
        rounds: 2,
        hits: 28,
    }
} else {
    GoldenDigest {
        name: "arena_16p_weapons_300",
        state_hash: 0xd10f_bdf5_37fa_e3a8,
        input_hash: 0x7fbe_9646_9364_22f8,
        rounds: 2,
        hits: 28,
    }
};

const EXPECTED_LAIKA_2P: GoldenDigest = if USING_LIBM {
    GoldenDigest {
        name: "laika_2p_classic_600",
        state_hash: 0xa472_f59d_d048_c016,
        input_hash: 0x4a06_11e0_326b_17d7,
        rounds: 3,
        hits: 2,
    }
} else {
    GoldenDigest {
        name: "laika_2p_classic_600",
        state_hash: 0x626a_8e1a_d44d_a121,
        input_hash: 0x4a06_11e0_326b_17d7,
        rounds: 3,
        hits: 2,
    }
};

const EXPECTED_LAIKA_8P: GoldenDigest = if USING_LIBM {
    GoldenDigest {
        name: "laika_8p_arena_300",
        state_hash: 0xf6f1_6ecf_a10c_1b0e,
        input_hash: 0xf2d3_77f5_0bc1_ceb9,
        rounds: 1,
        hits: 4,
    }
} else {
    GoldenDigest {
        name: "laika_8p_arena_300",
        state_hash: 0x5838_0bb3_9723_6fbe,
        input_hash: 0xf2d3_77f5_0bc1_ceb9,
        rounds: 1,
        hits: 4,
    }
};

#[test]
fn golden_classic_2p_bit_exact() {
    assert_eq!(run_golden_classic_2p(), EXPECTED_CLASSIC_2P);
}

#[test]
fn golden_arena_4p_weapons_bit_exact() {
    assert_eq!(run_golden_arena_4p_weapons(), EXPECTED_ARENA_4P);
}

#[test]
fn golden_arena_16p_weapons_bit_exact() {
    assert_eq!(run_golden_arena_16p_weapons(), EXPECTED_ARENA_16P);
}

#[test]
fn golden_laika_2p_classic_bit_exact() {
    assert_eq!(run_golden_laika_2p_classic(), EXPECTED_LAIKA_2P);
}

#[test]
fn golden_laika_8p_arena_bit_exact() {
    assert_eq!(run_golden_laika_8p_arena(), EXPECTED_LAIKA_8P);
}

#[test]
fn world_threats_matches_independent_laika_bit_exact() {
    use tank_ai::{LaikaBot, WorldThreats};
    use tank_bench::{hash_tick_state, input_bits, Fnv1a64};
    use tank_core::{Battle, BattleOptions, MazeOptions};

    let tanks = 8usize;
    let seed = 0x8888u64;
    let opts = BattleOptions::arena(tanks);
    let maze_opts = MazeOptions::for_arena(tanks);
    let mut battle =
        Battle::new_random_round_with_options(tanks, opts, Some(maze_opts), seed).unwrap();
    let mut bots: Vec<LaikaBot> = (0..tanks)
        .map(|id| LaikaBot::new(id, opts.battle).with_round_start_seed(seed ^ (id as u64 + 17)))
        .collect();
    let mut world = WorldThreats::new();
    let mut inputs = Vec::with_capacity(tanks);
    let mut snapshot = battle.snapshot();
    let mut sh = Fnv1a64::new();
    let mut ih = Fnv1a64::new();
    let mut hits = 0usize;
    for _ in 0..300 {
        inputs.clear();
        world.update(battle.maze(), &snapshot);
        for bot in &mut bots {
            let inp = bot.input_with_world(battle.maze(), &snapshot, &world);
            ih.write_u8(input_bits(inp));
            inputs.push(inp);
        }
        let rep = battle.step(&inputs).unwrap();
        hits += rep.hits.len();
        battle.snapshot_into(&mut snapshot);
        hash_tick_state(&mut sh, &snapshot, &rep.hits);
    }
    assert_eq!(sh.finish(), EXPECTED_LAIKA_8P.state_hash);
    assert_eq!(ih.finish(), EXPECTED_LAIKA_8P.input_hash);
    assert_eq!(battle.round_number(), EXPECTED_LAIKA_8P.rounds);
    assert_eq!(hits, EXPECTED_LAIKA_8P.hits);
}
