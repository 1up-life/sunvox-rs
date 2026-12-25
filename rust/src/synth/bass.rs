//! Ganymede's FMX patch routes only operator five to the output. The
//! amplitude envelope also controls the phase feedback into that operator.
use super::{Controls, Patch, Result, Voice, unsupported};
use crate::dsp::{frames, sample};
use std::f64::consts::TAU;

pub(super) fn prepare(c: &Controls) -> Result<Vec<f32>> {
    if c[2] != 5
        || c[78] != 6
        || c[113] != 9
        || c[114..118] != [0; 4]
        || c[103] != 0
        || c[98] != 8192
        || c[48] != 0
        || c[83] != 0
        || c[88] != 0
        || c[38] != 0
        || c[43] != 0
        || c[118] != 1000
    {
        return Err(unsupported("unsupported FMX routing or envelope"));
    }
    Ok((0..256)
        .map(|n| sample((TAU * f64::from(n) / 256.).sin()))
        .collect())
}

#[allow(
    clippy::arithmetic_side_effects,
    reason = "At 44100 Hz each 0–32768 ms stage takes 1–1445069 ticks, so increments stay positive and the voice retires long before age overflow. Q15 products fit Q30."
)]
pub(super) fn render(v: &mut Voice, p: &Patch) -> Option<f32> {
    // Timing uses a Q30 counter and Q15 levels. Keeping this precision is
    // important because phase feedback magnifies small amplitude changes.
    const FULL: u32 = 1 << 30;
    let c = &p.values;
    let ticks = |ms: i32| ((ms.cast_unsigned() * p.hz) / 1000).max(1);
    let increment = |ms| FULL / ticks(ms);
    let up = increment(c[18]);
    let down = increment(c[23]);
    let tail = increment(c[33]);
    let peak = if c[18] == 0 { 0 } else { FULL.div_ceil(up) };
    let t = v.age + 1;
    let off = v.released.unwrap_or(u32::MAX).min(peak + FULL / down + 1);
    let gate = FULL.saturating_sub(t.saturating_sub(off).saturating_mul(tail)) >> 15;
    if gate == 0 {
        return None;
    }
    let level = if t < peak {
        (t * up) >> 15
    } else {
        let remaining = FULL.saturating_sub((t - peak).saturating_mul(down)) >> 15;
        let sustain = c[28].cast_unsigned();
        sustain + ((remaining * (32768 - sustain)) >> 15)
    };
    let gain = sample(level * gate) / sample(FULL) * v.level * sample(c[13]) / 32768.;
    #[allow(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "Phase feedback is quantized toward zero to a signed phase offset before wrapping."
    )]
    let offset = (v.last[0] * sample(c[108]) * 512.) as i32;
    let phase = v.phase[0].wrapping_add_signed(offset);
    let index = frames((phase >> 16) & 255);
    let weight = sample(phase & 65535) / 65536.;
    #[allow(
        clippy::indexing_slicing,
        reason = "Both oscillator indices are masked to the 256-entry sine table built in prepare."
    )]
    let signal = interpolate(p.wave[index], p.wave[(index + 1) & 255], weight);
    v.last[0] = gain * signal;
    Some(v.last[0])
}

// Keep both products rounded separately. A fused multiply-add can change
// the integer phase offset fed back into the oscillator on the next frame.
fn interpolate(left: f32, right: f32, weight: f32) -> f32 {
    left * (1. - weight) + right * weight
}

#[test]
fn interpolation_preserves_the_next_feedback_offset() {
    // Sine bins 1 and 2, with a Q16 phase fraction just below a
    // feedback boundary. Fusing the right product yields 312550.
    let signal = interpolate(0.024_541_229, 0.049_067_676, 226. / 65536.);
    assert_eq!((signal * 24789. * 512.).trunc(), 312_549.);
}
