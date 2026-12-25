//! Dual oscillator with independent amplitude and state-variable filter envelopes.
use super::{Patch, Voice};
use crate::dsp;

#[allow(
    clippy::arithmetic_side_effects,
    reason = "Envelope knobs are 0–256, so speed is 0–704 and its square plus 32 fits i32."
)]
fn slope(knob: i32) -> f32 {
    let speed = (256 - knob) + 7 * (64 - knob).max(0);
    dsp::sample(speed * speed + 32) / 33_554_432.
}

#[allow(
    clippy::indexing_slicing,
    reason = "Noise mode allocates 32768 samples and masks the phase to 15 bits."
)]
fn oscillator(pos: u32, step: u32, p: &Patch) -> f32 {
    if p.values[1] == 3 {
        return f32::from(p.noise[dsp::frames(pos >> 16) & 32767]) / 128.;
    }
    // Average over one sampling interval. The saw's discontinuity needs
    // splitting when a period ends partway through this sample.
    let start = dsp::sample(pos & 0xfffff) / 1_048_576.;
    let span = dsp::sample(step) / 1_048_576.;
    let mid = start + span * 0.5;
    if p.values[1] == 0 {
        let tri = |x: f32| 4. * (x - 0.5).abs() - 1.;
        if start < 0.5 && start + span > 0.5 {
            return -1. + 2. * ((0.5 - start).powi(2) + (start + span - 0.5).powi(2)) / span;
        }
        if start + span > 1. {
            return 1. - 2. * ((1. - start).powi(2) + (start + span - 1.).powi(2)) / span;
        }
        return tri(mid);
    }
    let correction = if start + span > 1. {
        2. * (start + span - 1.) / span
    } else {
        0.
    };
    1. - 2. * mid + correction
}

pub(super) fn render(v: &mut Voice, p: &Patch) -> Option<f32> {
    let c = &p.values;
    let released = v.released.is_some();
    let level = v.amp.next(slope(c[3]), slope(c[4]), c[5] != 0, released);
    if v.amp.done() {
        return None;
    }
    let mut sample = oscillator(v.phase[0], v.step[0], p);
    if v.step[1] != 0 {
        let other = oscillator(v.phase[1], v.step[1], p) * dsp::sample(c[19]) / 32768.;
        sample += if c[20] == 1 { -other } else { other };
    }
    if c[18] > 0 {
        v.random = v.random.wrapping_mul(196_314_165).wrapping_add(907_633_515);
        sample += dsp::sample(v.random.cast_signed() >> 16) * dsp::sample(c[18]) / 8_388_608.;
    }
    if c[9] != 0 {
        if v.age.is_multiple_of(64) {
            v.filter.next(
                64. * slope(c[13]),
                64. * slope(c[14]),
                c[15] == 2,
                released && c[15] == 2,
            );
        }
        let mut freq = if p.options[10] != 0 {
            dsp::sample(v.step[0]) * 44100. / 1_048_576.
        } else {
            dsp::sample(c[10])
        };
        if p.options[4] != 0 {
            freq *= v.level;
        }
        if c[15] != 0 {
            freq *= v.filter.level;
        }
        if c[12] != 0 && p.options[10] == 0 {
            freq *= freq / 14000.;
        }
        // Two half-steps per sample. Average the adjacent half-steps at
        // the output to suppress the image above the new Nyquist limit.
        let f = ((freq.floor() * 16384. / 44100.).floor() * 6433. / 32768.)
            .floor()
            .min(1023.)
            / 1024.;
        let damping = (1536. - dsp::sample(c[11])) / 1024.;
        let [low, band, prior] = &mut v.last;
        let mut step = || {
            *low += f * *band;
            let high = sample - *low - damping * *band;
            *band += f * high;
            if c[9] == 3 { *band } else { high + *low }
        };
        let out = dsp::average(step(), *prior);
        *prior = step();
        sample = out;
    }
    Some(sample * if c[6] != 0 { level * level } else { level })
}
