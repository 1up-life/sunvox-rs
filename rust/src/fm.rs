//! Default FM voice. The two sine operators share their tuning and envelope,
//! so we can evaluate both directly at an arbitrary point on the source clock.

const CLOCK: u32 = 44_100;
const FRACTION: u64 = 1 << 16;
const ATTACK: u64 = 8192;
const SUSTAIN: u64 = 2 * ATTACK;
const TURN: u64 = 1 << 20;

pub struct Fm {
    wave: &'static [i16; 4096],
    tick: u64,
    stride: u64,
    pitch: u32,
    gain: f32,
    release_at: u64,
}

// Initialize the shared immutable sine table before the first audio callback.
pub fn prepare() {
    std::sync::LazyLock::force(&SINE);
}

impl Fm {
    /// Pattern note 49 is C4. Both 0 and 129 mean full velocity.
    pub fn new(rate: u32, note: u8, velocity: u8) -> Self {
        // Quantize the key to 1/32 Hz and tune the carrier an octave below it.
        let frequency = crate::dsp::frequency(note);
        #[allow(
            clippy::as_conversions,
            clippy::cast_possible_truncation,
            clippy::arithmetic_side_effects,
            reason = "At note 120 the Q20 pitch is below 200000 and the intermediate product fits u64."
        )]
        let pitch = (frequency * (TURN / 64) / u64::from(CLOCK)) as u32;
        let level = velocity.checked_sub(1).unwrap_or(128);
        Self {
            wave: &SINE,
            tick: 0,
            #[allow(
                clippy::arithmetic_side_effects,
                reason = "The fixed numerator is below 2^32 and rate.max(1) is positive."
            )]
            stride: u64::from(CLOCK) * FRACTION / u64::from(rate.max(1)),
            pitch,
            gain: f32::from(level) / 256.,
            release_at: u64::MAX,
        }
    }

    /// An early note-off lets attack and decay finish before release.
    pub fn release(&mut self) {
        // The interpolator has already sounded part of the next source tick.
        let lookahead = u64::from(self.stride != FRACTION);
        #[allow(
            clippy::arithmetic_side_effects,
            reason = "Division by 65536 leaves room for the single lookahead tick."
        )]
        let release = self.tick / FRACTION + lookahead;
        self.release_at = self.release_at.min(release);
    }

    pub fn frame(&mut self) -> [f32; 2] {
        self.tick = self.tick.saturating_add(self.stride);
        let time = self.tick / FRACTION;
        let left = self.sample(time);
        let value = if self.stride == FRACTION {
            left
        } else {
            // Legacy 16-bit weights sum to 65535 but scale by 65536.
            #[allow(
                clippy::as_conversions,
                clippy::cast_precision_loss,
                reason = "Only the low 16 bits are used, exactly representable as f32."
            )]
            let weight = (self.tick % FRACTION) as f32;
            #[allow(
                clippy::arithmetic_side_effects,
                reason = "time is a u64 tick count divided by 65536, leaving room for one tick."
            )]
            let right = self.sample(time + 1);
            (left * (65535. - weight) + right * weight) / 65536.
        };
        [value; 2]
    }

    #[allow(
        clippy::arithmetic_side_effects,
        reason = "Q15 sine times level or depth fits i32. The shifted phase has 24 bits before modulation."
    )]
    fn sample(&self, time: u64) -> f32 {
        // Both operators ramp to full level over 8192 ticks, decay to half
        // over another 8192, then release at one Q15 unit per tick.
        #[allow(
            clippy::as_conversions,
            clippy::cast_possible_truncation,
            reason = "Attack and decay branches bound the Q15 envelope to 0..=32768, including the peak."
        )]
        let level = if time < ATTACK {
            4 * time
        } else if time < SUSTAIN {
            SUSTAIN + 2 * (SUSTAIN - time)
        } else {
            let released = time.saturating_sub(self.release_at.max(SUSTAIN));
            SUSTAIN.saturating_sub(released)
        } as i32;
        if level == 0 {
            return 0.;
        }
        // Phase uses 12 of the 20 fractional bits. The default modulation
        // depth is 48/256 and is quantized before applying the modulator.
        #[allow(
            clippy::as_conversions,
            clippy::cast_possible_truncation,
            reason = "Phase wraps modulo 2^32 by design. Higher time bits cannot affect the low product."
        )]
        let phase = ((time as u32).wrapping_mul(self.pitch) >> 8).cast_signed();
        let depth = 3 * level / 16;
        #[allow(
            clippy::indexing_slicing,
            reason = "Euclidean remainder selects one of the 4096 sine bins."
        )]
        let sine =
            |p: i32| i32::from(self.wave[crate::dsp::frames(p.rem_euclid(4096).cast_unsigned())]);
        let shift = sine(phase) * depth / 32768;
        let wave = sine(phase + shift) * level;
        crate::dsp::sample(wave) * self.gain / (32768. * 32768.)
    }
}

// Compute the Q15 oscillator once. Split each angle into a 1/512-turn grid
// point and a small residual, rounding both contributions of the
// sine addition formula separately. This keeps all 4096 phase bins identical
// on native and WASM where sinf can straddle a truncation boundary.
#[allow(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::arithmetic_side_effects,
    reason = "Indices 0..4096 and the rounded grid fit both floats exactly. The Q15 table truncates sine toward zero."
)]
static SINE: std::sync::LazyLock<[i16; 4096]> = std::sync::LazyLock::new(|| {
    std::array::from_fn(|i| {
        let radians = i as f32 * std::f32::consts::TAU / 4096.;
        let coarse = ((i + 4) / 8) as f64 * (std::f64::consts::TAU / 512.);
        let (a, b) = coarse.sin_cos();
        let (x, y) = (f64::from(radians) - coarse).sin_cos();
        let value = crate::dsp::sample(a * y) + crate::dsp::sample(b * x);
        (value * 32767.) as i16
    })
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_is_idempotent_and_finishes_the_envelope() {
        let mut held = Fm::new(CLOCK, 49, 129);
        let mut short = Fm::new(CLOCK, 49, 129);
        short.release();
        for _ in 0..SUSTAIN {
            assert_eq!(held.frame(), short.frame());
        }
        short.release();
        for _ in 0..SUSTAIN {
            short.frame();
        }
        for _ in 0..512 {
            assert_eq!(short.frame(), [0.; 2]);
        }
        assert!((0..512).any(|_| held.frame()[0].abs() > 0.1));
    }

    #[test]
    fn velocity_scales_both_channels_without_changing_modulation() {
        for rate in [44_100, 48_000, 96_000] {
            let mut full = Fm::new(rate, 58, 0);
            let mut half = Fm::new(rate, 58, 65);
            let mut muted = Fm::new(rate, 58, 1);
            for _ in 0..2048 {
                let [left, right] = full.frame();
                assert_eq!(left, right);
                assert_eq!(half.frame(), [left * 0.5; 2]);
                assert_eq!(muted.frame(), [0.; 2]);
            }
        }
    }

    #[test]
    fn pitch_and_timing_follow_the_key_and_output_clock() {
        for rate in [44_100, 48_000] {
            for note in [37, 49, 61] {
                let mut voice = Fm::new(rate, note, 0);
                // At sustain both operators repeat each fundamental period.
                for _ in 0..rate / 2 {
                    voice.frame();
                }
                let mut prior = voice.frame()[0];
                let mut up = 0;
                for _ in 0..rate {
                    let current = voice.frame()[0];
                    if prior <= 0. && current > 0. {
                        up += 1;
                    }
                    prior = current;
                }
                let cycles = (8363. / 64.) * ((f64::from(note) - 49.) / 12.).exp2();
                // The sustained FM waveform has four positive crossings per cycle.
                assert!((f64::from(up) - 4. * cycles).abs() < 4.);
            }
        }
    }
}
