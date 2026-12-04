//! 可注入、可用种子复现的随机数接口。

pub trait GameRng {
    /// 取 `[0, 1)` 的浮点数，对应 `Math.random()` 的调用语义。
    fn rand_01(&mut self) -> f64;

    /// 取 `[0, n)` 的整数，对应 AS1 `random(n)` 的调用语义。
    /// `n == 0` 时返回零且不推进随机状态。
    fn rand_int(&mut self, n: u32) -> u32;
}

/// 运算按无符号 64 位回绕。相同种子和调用序列产生相同输出。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub(crate) const fn state(&self) -> u64 {
        self.state
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.state;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ (value >> 31)
    }
}

impl GameRng for SplitMix64 {
    fn rand_01(&mut self) -> f64 {
        const INVERSE_TWO_TO_53: f64 = 1.0 / ((1_u64 << 53) as f64);
        ((self.next_u64() >> 11) as f64) * INVERSE_TWO_TO_53
    }

    fn rand_int(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        let bound = u64::from(n);
        // 排除低端余数后，剩余区间的长度可被 n 整除。
        let threshold = bound.wrapping_neg() % bound;
        loop {
            let value = self.next_u64();
            if value >= threshold {
                return (value % bound) as u32;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_seed_matches_splitmix64_reference_sequence() {
        let mut rng = SplitMix64::new(0);
        assert_eq!(rng.next_u64(), 0xe220_a839_7b1d_cdaf);
        assert_eq!(rng.next_u64(), 0x6e78_9e6a_a1b9_65f4);
        assert_eq!(rng.next_u64(), 0x06c4_5d18_8009_454f);
    }

    #[test]
    fn mixed_draws_are_in_range_and_reproducible() {
        let mut left = SplitMix64::new(23);
        let mut right = left.clone();
        assert_eq!(left.rand_int(0), 0);
        for n in [1, 2, 7, u32::MAX].into_iter().cycle().take(512) {
            let decimal = left.rand_01();
            assert!((0.0..1.0).contains(&decimal));
            assert_eq!(decimal, right.rand_01());
            let integer = left.rand_int(n);
            assert!(integer < n);
            assert_eq!(integer, right.rand_int(n));
        }
    }
}
