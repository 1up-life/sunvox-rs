//! Precision boundaries shared by the sample generators and effects.

/// Round once to the engine's single-precision sample format. All 32-bit
/// control and phase integers convert exactly to f64 before this rounding.
#[allow(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "The mixer uses f32. Rounding coefficients and fixed-point values here preserves the original DSP precision."
)]
pub fn sample(value: impl Into<f64>) -> f32 {
    value.into() as f32
}

/// Convert an engine clock or table length to the host's indexing width.
#[allow(
    clippy::as_conversions,
    reason = "The engine requires at least 32-bit indices on native and WebAssembly targets."
)]
pub const fn frames(count: u32) -> usize {
    count as usize
}

/// Keep the two default instruments on the same 1/32 Hz pitch grid.
#[allow(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Notes 1–120 give positive frequencies below 510000 grid units. The instrument truncates fractional units."
)]
pub fn frequency(note: u8) -> u64 {
    let semitones = f64::from(note) - 49.;
    (8363. * (semitones / 12.).exp2()) as u64
}

/// Average consecutive filter states or stereo channels in mixer order.
#[allow(
    clippy::manual_midpoint,
    reason = "The reference adds in f32 before scaling, including for extreme input samples."
)]
pub fn average(a: f32, b: f32) -> f32 {
    (a + b) * 0.5
}
