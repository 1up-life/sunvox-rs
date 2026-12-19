//! DrumSynth's C3 bass drum and E4 closed hi-hat.
use super::{Controls, Voice, random};

pub(super) fn render(v: &mut Voice, c: &Controls) -> Option<([f32; 2], f32, i32)> {
    let t = v.age;
    let (sample, level, pan) = match v.key as u8 {
        37 => {
            // A short downward sweep excites a quadrature resonator. Then
            // both the rotation rate and amplitude fall linearly to zero.
            let decay = 1 + 6000 * c[6] as u32 / 128;
            if t >= 8 + decay {
                return None;
            }
            let knee = 400 + 4000 * (c[5] * c[5] / 256) / 256;
            let power = c[4] * 128;
            let (rotation, amp) = if t < 8 {
                (ramp(32768, knee, t, 8), ramp(32768, power, t, 8))
            } else {
                (ramp(knee, 0, t - 8, decay), ramp(power, 0, t - 8, decay))
            };
            let [a, b] = &mut v.kick;
            *a -= (*b * rotation) >> 15;
            *b += (*a * rotation) >> 15;
            let level = ((i64::from(*b) * i64::from(amp)) >> 15) as f32 / 32768.;
            (level, c[3], c[12])
        }
        53 => {
            let first = 1 + 5000 * c[8] as u32 / 128;
            let tail = 1 + 30000 * c[8] as u32 / 128;
            if t >= first + tail {
                return None;
            }
            let env = if t < first {
                ramp(32768, 16384, t, first)
            } else {
                ramp(16384, 0, t - first, tail)
            };
            let noise = (random(&mut v.random) as i32 - 16384) * (env >> 1);
            let input = (noise >> 13) as f32 / 32768.;
            let high = (input - v.last[0]) * 0.5;
            v.last[0] = input;
            (high, c[7], c[13])
        }
        _ => return None,
    };
    Some((
        [sample; 2],
        c[0] as f32 * level as f32 / 65536.,
        c[1] + pan - 128,
    ))
}

// Preserve the instrument's fixed-point slope over the full segment.
fn ramp(a: i32, b: i32, age: u32, len: u32) -> i32 {
    let step = ((b - a) << 15) / len as i32;
    a + ((step * age as i32) >> 15)
}
