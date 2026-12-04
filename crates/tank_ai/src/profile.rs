//! Optional zero-overhead-when-disabled `rdtsc` stage profiler for `tank_ai`.

#[cfg(feature = "perf-profile")]
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

#[derive(Clone, Copy, Debug, Default)]
pub struct AiProfileSnapshot {
    pub calls: u64,
    pub init_round_cycles: u64,
    pub targets_cycles: u64,
    pub reposition_cycles: u64,
    pub timed_opening_cycles: u64,
    pub threats_observe_cycles: u64,
    pub goal_and_nav_cycles: u64,
    pub dodge_cycles: u64,
    pub fire_and_aim_cycles: u64,
    pub specials_cycles: u64,
}

#[cfg(feature = "perf-profile")]
mod inner {
    use super::*;

    pub static CALLS: AtomicU64 = AtomicU64::new(0);
    pub static INIT_ROUND: AtomicU64 = AtomicU64::new(0);
    pub static TARGETS: AtomicU64 = AtomicU64::new(0);
    pub static REPOSITION: AtomicU64 = AtomicU64::new(0);
    pub static TIMED_OPENING: AtomicU64 = AtomicU64::new(0);
    pub static THREATS_OBSERVE: AtomicU64 = AtomicU64::new(0);
    pub static GOAL_AND_NAV: AtomicU64 = AtomicU64::new(0);
    pub static DODGE: AtomicU64 = AtomicU64::new(0);
    pub static FIRE_AND_AIM: AtomicU64 = AtomicU64::new(0);
    pub static SPECIALS: AtomicU64 = AtomicU64::new(0);

    #[inline]
    pub fn rdtsc() -> u64 {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            std::arch::x86_64::_rdtsc()
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            0
        }
    }

    pub fn reset() {
        CALLS.store(0, Relaxed);
        INIT_ROUND.store(0, Relaxed);
        TARGETS.store(0, Relaxed);
        REPOSITION.store(0, Relaxed);
        TIMED_OPENING.store(0, Relaxed);
        THREATS_OBSERVE.store(0, Relaxed);
        GOAL_AND_NAV.store(0, Relaxed);
        DODGE.store(0, Relaxed);
        FIRE_AND_AIM.store(0, Relaxed);
        SPECIALS.store(0, Relaxed);
    }

    pub fn snapshot() -> AiProfileSnapshot {
        AiProfileSnapshot {
            calls: CALLS.load(Relaxed),
            init_round_cycles: INIT_ROUND.load(Relaxed),
            targets_cycles: TARGETS.load(Relaxed),
            reposition_cycles: REPOSITION.load(Relaxed),
            timed_opening_cycles: TIMED_OPENING.load(Relaxed),
            threats_observe_cycles: THREATS_OBSERVE.load(Relaxed),
            goal_and_nav_cycles: GOAL_AND_NAV.load(Relaxed),
            dodge_cycles: DODGE.load(Relaxed),
            fire_and_aim_cycles: FIRE_AND_AIM.load(Relaxed),
            specials_cycles: SPECIALS.load(Relaxed),
        }
    }
}

pub fn reset_ai_profile() {
    #[cfg(feature = "perf-profile")]
    inner::reset();
}

pub fn ai_profile_snapshot() -> AiProfileSnapshot {
    #[cfg(feature = "perf-profile")]
    {
        inner::snapshot()
    }
    #[cfg(not(feature = "perf-profile"))]
    {
        AiProfileSnapshot::default()
    }
}

#[cfg(feature = "perf-profile")]
#[inline]
pub(crate) fn mark_call() {
    inner::CALLS.fetch_add(1, Relaxed);
}

#[cfg(not(feature = "perf-profile"))]
#[inline]
pub(crate) fn mark_call() {}

#[cfg(feature = "perf-profile")]
pub(crate) struct Scope {
    start: u64,
    slot: &'static AtomicU64,
}

#[cfg(feature = "perf-profile")]
impl Drop for Scope {
    #[inline]
    fn drop(&mut self) {
        let delta = inner::rdtsc().wrapping_sub(self.start);
        self.slot.fetch_add(delta, Relaxed);
    }
}

#[cfg(not(feature = "perf-profile"))]
pub(crate) struct Scope;

macro_rules! scope_fn {
    ($name:ident, $static_name:ident) => {
        #[inline]
        pub(crate) fn $name() -> Scope {
            #[cfg(feature = "perf-profile")]
            {
                Scope {
                    start: inner::rdtsc(),
                    slot: &inner::$static_name,
                }
            }
            #[cfg(not(feature = "perf-profile"))]
            {
                Scope
            }
        }
    };
}

scope_fn!(init_round, INIT_ROUND);
scope_fn!(targets, TARGETS);
scope_fn!(reposition, REPOSITION);
scope_fn!(timed_opening, TIMED_OPENING);
scope_fn!(threats_observe, THREATS_OBSERVE);
scope_fn!(goal_and_nav, GOAL_AND_NAV);
scope_fn!(dodge, DODGE);
scope_fn!(fire_and_aim, FIRE_AND_AIM);
scope_fn!(specials, SPECIALS);
