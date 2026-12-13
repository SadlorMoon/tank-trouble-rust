//! Cross-platform deterministic `f64` transcendental, `hypot`, and `sqrt` primitives.
//!
//! All calls route through pure-Rust `libm` so Windows x86_64, Linux, macOS,
//! and `wasm32-unknown-unknown` produce bit-identical trajectories.

/// Always `true`: `tank_core` unconditionally routes trig, `hypot`, and `sqrt` through `libm`.
pub const USING_LIBM: bool = true;

#[inline]
pub fn sin(x: f64) -> f64 {
    libm::sin(x)
}

#[inline]
pub fn cos(x: f64) -> f64 {
    libm::cos(x)
}

#[inline]
pub fn sin_cos(x: f64) -> (f64, f64) {
    libm::sincos(x)
}

#[inline]
pub fn atan(x: f64) -> f64 {
    libm::atan(x)
}

#[inline]
pub fn atan2(y: f64, x: f64) -> f64 {
    libm::atan2(y, x)
}

#[inline]
pub fn hypot(x: f64, y: f64) -> f64 {
    libm::hypot(x, y)
}

#[inline]
pub fn sqrt(x: f64) -> f64 {
    libm::sqrt(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::assertions_on_constants)]
    fn det_math_primitives_are_consistent_and_libm_backed() {
        assert!(USING_LIBM);
        let (s, c) = sin_cos(0.75);
        assert_eq!(s, sin(0.75));
        assert_eq!(c, cos(0.75));
        assert!((hypot(3.0, 4.0) - 5.0).abs() < 1e-12);
        assert_eq!(sqrt(9.0), 3.0);
        assert!((atan(1.0) - std::f64::consts::FRAC_PI_4).abs() < 1e-12);
        assert!((atan2(1.0, 1.0) - std::f64::consts::FRAC_PI_4).abs() < 1e-12);
    }
}
