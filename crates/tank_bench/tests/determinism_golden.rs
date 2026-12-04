//! Bit-exact FNV-1a determinism guardrails across core physics, special weapons, and Laika AI.

use tank_bench::{
    run_golden_arena_16p_weapons, run_golden_arena_4p_weapons, run_golden_classic_2p,
    run_golden_laika_2p_classic, run_golden_laika_8p_arena, GoldenDigest,
};

const EXPECTED_CLASSIC_2P: GoldenDigest = GoldenDigest {
    name: "classic_2p_random_1200",
    state_hash: 0xdfcd_d204_ca25_2388,
    input_hash: 0xac06_23ba_3fbd_f817,
    rounds: 8,
    hits: 14,
};

const EXPECTED_ARENA_4P: GoldenDigest = GoldenDigest {
    name: "arena_4p_weapons_600",
    state_hash: 0x0452_b3a0_4d33_f100,
    input_hash: 0x072b_37ad_82b3_abb3,
    rounds: 4,
    hits: 13,
};

const EXPECTED_ARENA_16P: GoldenDigest = GoldenDigest {
    name: "arena_16p_weapons_300",
    state_hash: 0xd10f_bdf5_37fa_e3a8,
    input_hash: 0x7fbe_9646_9364_22f8,
    rounds: 2,
    hits: 28,
};

const EXPECTED_LAIKA_2P: GoldenDigest = GoldenDigest {
    name: "laika_2p_classic_600",
    state_hash: 0x626a_8e1a_d44d_a121,
    input_hash: 0x4a06_11e0_326b_17d7,
    rounds: 3,
    hits: 2,
};

const EXPECTED_LAIKA_8P: GoldenDigest = GoldenDigest {
    name: "laika_8p_arena_300",
    state_hash: 0x5838_0bb3_9723_6fbe,
    input_hash: 0xf2d3_77f5_0bc1_ceb9,
    rounds: 1,
    hits: 4,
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
