//! Default Kicker. A single decaying envelope drives both pitch and amplitude.
//! This is the legacy timing used by projects without a BVER block.

const PEAK: u32 = 1 << 30;
const KNEE: u32 = 3 * (PEAK / 4);
const TURN: u64 = 1 << 21;

pub struct Kicker {
    age: u32,
    knee_frame: u32,
    decay: u32,
    angle: u64,
    pitch: u64,
    gain: f32,
}

impl Kicker {
    /// `SunVox` pattern bytes use 49 for C4 and 0 or 129 for full velocity.
    #[allow(
        clippy::arithmetic_side_effects,
        reason = "At 44100–192000 Hz duration is 5120–23552 frames, decay is positive and doubled decay fits u32. Pitch uses a widened u64 product."
    )]
    pub fn new(rate: u32, note: u8, velocity: u8) -> Self {
        // The default 1/8-second release is measured in whole 1024-frame
        // blocks. Its initial slope is twice the final slope. Round the
        // crossing to the first frame whose half-step reaches the knee.
        let duration = (rate / 8192) * 1024;
        let decay = PEAK / duration.max(1);
        let knee_frame = (PEAK - KNEE + decay).div_ceil(2 * decay);

        // C4 is 8363/32 Hz. The pitch grid quantizes frequency to 1/32 Hz,
        // then quantizes phase increments to four units per 2^21-unit turn.
        let frequency = crate::dsp::frequency(note);
        let pitch = 4 * (frequency * (TURN / 128) / u64::from(rate.max(1)));
        let gain = match velocity {
            0 => 1.,
            v => (f32::from(v) - 1.) / 128.,
        };
        Self {
            age: 0,
            knee_frame,
            decay,
            angle: TURN / 4,
            pitch,
            gain,
        }
    }

    /// With zero attack the drum starts decaying immediately. Releasing
    /// the key leaves the tail playing.
    #[allow(
        clippy::unused_self,
        reason = "Note-off is a per-voice operation, deliberately inert for a one-shot drum."
    )]
    pub const fn release(&self) {}

    #[allow(
        clippy::arithmetic_side_effects,
        reason = "Before the knee, age × double decay is below PEAK. The voice stops aging at silence and the Q21 pitch product fits u64."
    )]
    pub fn frame(&mut self) -> [f32; 2] {
        let level = if self.age < self.knee_frame {
            PEAK.saturating_sub(self.age * (2 * self.decay))
        } else {
            KNEE.saturating_sub((self.age - self.knee_frame).saturating_mul(self.decay))
        };
        if level == 0 {
            return [0.; 2];
        }

        // Pitch follows a 10-bit envelope, while gain has 16 bits. Round
        // the angle to f32 only after conversion from turns to radians.
        #[allow(
            clippy::as_conversions,
            clippy::cast_precision_loss,
            reason = "Q21 phase and turn length are exactly representable in f64."
        )]
        let radians = std::f64::consts::TAU * self.angle as f64 / TURN as f64;
        let amplitude = crate::dsp::sample(level >> 14) / 65536.;
        let sample = crate::dsp::sample(radians).sin() * amplitude * self.gain;
        let step = self.pitch * u64::from(level >> 20) / 1024;
        self.angle = (self.angle + step) % TURN;
        self.age += 1;
        [sample; 2]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drum_rings_after_release_and_becomes_silent() {
        let mut kick = Kicker::new(48_000, 49, 129);
        assert_eq!(kick.frame(), [1.; 2]);
        kick.release();
        assert!(kick.frame()[0] > 0.99);
        for _ in 2..4481 {
            kick.frame();
        }
        for _ in 0..2048 {
            assert_eq!(kick.frame(), [0.; 2]);
        }
    }

    #[test]
    fn pitch_rate_and_velocity_are_per_voice() {
        let mut base = Kicker::new(44_100, 49, 0);
        let mut quiet = Kicker::new(44_100, 49, 65);
        let mut octave = Kicker::new(44_100, 61, 0);
        let mut faster_clock = Kicker::new(48_000, 49, 0);
        let mut crossings = [0; 3];
        for frame in 0..256 {
            let mono = base.frame()[0];
            assert_eq!(quiet.frame(), [mono * 0.5; 2]);
            for (i, sample) in [mono, octave.frame()[0], faster_clock.frame()[0]]
                .into_iter()
                .enumerate()
            {
                if sample < 0. && crossings[i] == 0 {
                    crossings[i] = frame;
                }
            }
        }
        assert!(0 < crossings[1] && crossings[1] < crossings[0] && crossings[0] < crossings[2]);
    }
}
