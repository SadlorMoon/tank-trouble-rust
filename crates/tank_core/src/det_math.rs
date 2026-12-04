//! Cross-platform deterministic `f64` transcendental and `hypot` math primitives.
//!
//! When the `deterministic-math` feature is enabled (the default), all calls route
//! through the pure-Rust `libm` implementation so Windows, Linux, macOS, Android,
//! and WebAssembly produce bit-identical results regardless of host C libm.

/// `true` when compiled with pure-Rust cross-platform `libm` math.
pub const USING_LIBM: bool = cfg!(feature = "deterministic-math");

#[inline]
pub fn sin(x: f64) -> f64 {
    #[cfg(feature = "deterministic-math")]
    {
        libm::sin(x)
    }
    #[cfg(not(feature = "deterministic-math"))]
    {
        x.sin()
    }
}

#[inline]
pub fn cos(x: f64) -> f64 {
    #[cfg(feature = "deterministic-math")]
    {
        libm::cos(x)
    }
    #[cfg(not(feature = "deterministic-math"))]
    {
        x.cos()
    }
}

#[inline]
pub fn sin_cos(x: f64) -> (f64, f64) {
    #[cfg(feature = "deterministic-math")]
    {
        libm::sincos(x)
    }
    #[cfg(not(feature = "deterministic-math"))]
    {
        x.sin_cos()
    }
}

#[inline]
pub fn atan2(y: f64, x: f64) -> f64 {
    #[cfg(feature = "deterministic-math")]
    {
        libm::atan2(y, x)
    }
    #[cfg(not(feature = "deterministic-math"))]
    {
        y.atan2(x)
    }
}

#[inline]
pub fn hypot(x: f64, y: f64) -> f64 {
    #[cfg(feature = "deterministic-math")]
    {
        libm::hypot(x, y)
    }
    #[cfg(not(feature = "deterministic-math"))]
    {
        x.hypot(y)
    }
}
