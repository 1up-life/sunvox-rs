//! Ganymede's FMX patch routes only operator five to the output. The
//! amplitude envelope also controls the phase feedback into that operator.
use super::{Controls, Patch, Result, Voice, unsupported};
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
        .map(|n| (TAU * n as f64 / 256.).sin() as f32)
        .collect())
}

pub(super) fn render(v: &mut Voice, p: &Patch) -> Option<f32> {
    let c = &p.values;
    let ticks = |ms: i32| ((ms as u32 * p.hz) / 1000).max(1);
    // Timing uses a Q30 counter and Q15 levels. Keeping this precision is
    // important because phase feedback magnifies small amplitude changes.
    const FULL: u32 = 1 << 30;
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
        let sustain = c[28] as u32;
        sustain + ((remaining * (32768 - sustain)) >> 15)
    };
    let gain = (level * gate) as f32 / FULL as f32 * v.level * c[13] as f32 / 32768.;
    let offset = (v.last[0] * c[108] as f32 * 512.) as i32;
    let phase = v.phase[0].wrapping_add_signed(offset);
    let i = ((phase >> 16) & 255) as usize;
    let w = (phase & 65535) as f32 / 65536.;
    let signal = p.wave[i] * (1. - w) + p.wave[(i + 1) & 255] * w;
    v.last[0] = gain * signal;
    Some(v.last[0])
}
