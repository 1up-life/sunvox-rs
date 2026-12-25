//! `DrumSynth`'s C3 bass drum and E4 closed hi-hat.
use super::{Controls, Voice, random};

#[allow(
    clippy::arithmetic_side_effects,
    reason = "Controls 4–6 and 8 are ≤ 256. Drum segments total at most 70002 frames. The Q15 resonator and noise products fit i32, with amplitude scaling widened to i64."
)]
pub(super) fn render(v: &mut Voice, c: &Controls) -> Option<([f32; 2], f32, i32)> {
    let age = v.age;
    #[allow(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Tuning clamps to keys 1–120. Drum selection uses the integer key below any fractional pitch."
    )]
    let key = v.key as u8;
    let (sample, level, pan) = match key {
        37 => {
            // A short downward sweep excites a quadrature resonator. Then
            // both the rotation rate and amplitude fall linearly to zero.
            let decay = 1 + 6000 * c[6].cast_unsigned() / 128;
            if age >= 8 + decay {
                return None;
            }
            let knee = 400 + 4000 * (c[5] * c[5] / 256) / 256;
            let power = c[4] * 128;
            let (rotation, amp) = if age < 8 {
                (ramp(32768, knee, age, 8), ramp(32768, power, age, 8))
            } else {
                (
                    ramp(knee, 0, age - 8, decay),
                    ramp(power, 0, age - 8, decay),
                )
            };
            let [a, b] = &mut v.kick;
            *a -= (*b * rotation) >> 15;
            *b += (*a * rotation) >> 15;
            #[allow(
                clippy::as_conversions,
                clippy::cast_precision_loss,
                reason = "The shifted Q15 drum output is rounded to mixer precision after the widened multiply."
            )]
            let level = ((i64::from(*b) * i64::from(amp)) >> 15) as f32 / 32768.;
            (level, c[3], c[12])
        }
        53 => {
            let first = 1 + 5000 * c[8].cast_unsigned() / 128;
            let tail = 1 + 30000 * c[8].cast_unsigned() / 128;
            if age >= first + tail {
                return None;
            }
            let env = if age < first {
                ramp(32768, 16384, age, first)
            } else {
                ramp(16384, 0, age - first, tail)
            };
            let noise = (random(&mut v.random).cast_signed() - 16384) * (env >> 1);
            let input = crate::dsp::sample(noise >> 13) / 32768.;
            let high = (input - v.last[0]) * 0.5;
            v.last[0] = input;
            (high, c[7], c[13])
        }
        _ => return None,
    };
    Some((
        [sample; 2],
        crate::dsp::sample(c[0]) * crate::dsp::sample(level) / 65536.,
        c[1] + pan - 128,
    ))
}

// Preserve the instrument's fixed-point slope over the full segment.
#[allow(
    clippy::arithmetic_side_effects,
    reason = "Endpoints are in 0–32768 and age < len ≤ 60001. The scaled delta and step × age are bounded by 2^30."
)]
const fn ramp(a: i32, b: i32, age: u32, len: u32) -> i32 {
    let step = ((b - a) << 15) / len.cast_signed();
    a + ((step * age.cast_signed()) >> 15)
}
