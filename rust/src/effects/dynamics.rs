use super::{Stereo, Values, gain};
use crate::dsp::{frames, sample};

/// Linked stereo compressor. Peak and RMS modes measure one millisecond
/// at a time, applying a gain ramp to the matching delayed audio.
pub(super) struct Compressor {
    lookahead: Vec<Stereo>,
    cursor: usize,
    interval: u32,
    clock: u32,
    detector: f32,
    count: u32,
    envelope: f32,
    attack: f32,
    release: f32,
    output_gain: f32,
    step: f32,
}
impl Compressor {
    pub fn new(rate: u32) -> Self {
        Self {
            lookahead: vec![[0.; 2]; frames(rate) / 1000],
            cursor: 0,
            #[allow(
                clippy::arithmetic_side_effects,
                reason = "The maximum rate is 192000, so its Q8 representation fits u32."
            )]
            interval: rate * 256 / 1000,
            clock: 0,
            detector: 0.,
            count: 0,
            envelope: 1.,
            attack: 0.,
            release: 0.,
            output_gain: 0.,
            step: 0.,
        }
    }
    pub fn configure(&mut self, c: &Values, rate: u32) {
        let ms = if c[5] == 2 { 1000. / sample(rate) } else { 1. };
        let pole = |time: u32| {
            if time == 0 {
                0.
            } else {
                (-ms / sample(time)).exp()
            }
        };
        self.attack = pole(c[3]);
        self.release = pole(c[4]);
    }
    pub fn clear(&mut self) {
        self.lookahead.fill([0.; 2]);
        self.cursor = 0;
        self.clock = 0;
        self.detector = 0.;
        self.count = 0;
        self.envelope = 1.;
        self.output_gain = 0.;
        self.step = 0.;
    }
    fn ratio(&mut self, level: f32, c: &Values) -> f32 {
        let threshold = gain(c[1]);
        let target = if level <= threshold {
            1.
        } else if threshold == 0. {
            0.
        } else {
            threshold / (threshold + (level - threshold) * (sample(c[2]) / 100.))
        };
        let retain = if target < self.envelope {
            self.attack
        } else {
            self.release
        };
        self.envelope = target + (self.envelope - target) * retain;
        self.envelope * gain(c[0])
    }
    #[allow(
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects,
        reason = "Lookahead is 44–192 frames and the cursor wraps at its length. Each detector window resets after at most 192 frames of 256 clock units."
    )]
    pub fn frame(&mut self, input: Stereo, c: &Values) -> Stereo {
        let peak = input[0].abs().max(input[1].abs());
        if c[5] == 2 {
            let scale = self.ratio(peak, c);
            return input.map(|x| x * scale);
        }
        let delayed = std::mem::replace(&mut self.lookahead[self.cursor], input);
        self.cursor = (self.cursor + 1) % self.lookahead.len();
        let result = delayed.map(|x| x * self.output_gain);
        self.output_gain += self.step;
        if c[5] == 1 {
            self.detector += input[0] * input[0] + input[1] * input[1];
        } else {
            self.detector = self.detector.max(peak);
        }
        self.count += 1;
        self.clock += 256;
        if self.clock >= self.interval {
            self.clock -= self.interval;
            let level = if c[5] == 1 {
                (self.detector / sample(2 * self.count)).sqrt()
            } else {
                self.detector
            };
            #[allow(
                clippy::as_conversions,
                clippy::cast_precision_loss,
                reason = "Lookahead is at most 192 frames, exactly representable as f32."
            )]
            let length = self.lookahead.len() as f32;
            self.step = (self.ratio(level, c) - self.output_gain) / length;
            self.detector = 0.;
            self.count = 0;
        }
        result
    }
}

#[derive(Default)]
pub(super) struct Distortion {
    held: Stereo,
    phase: u32,
    initialized: bool,
}
impl Distortion {
    #[allow(
        clippy::arithmetic_side_effects,
        reason = "Bit depth is 1–16, clipping is capped at 255 and phase below rate ≤ 192000 advances by at most 44100 before modulo."
    )]
    pub fn frame(&mut self, input: Stereo, c: &Values, rate: u32) -> Stereo {
        let quantized = input.map(|x| {
            let shift = 16 - c[3];
            if shift == 0 {
                return x;
            }
            #[allow(
                clippy::as_conversions,
                clippy::cast_possible_truncation,
                reason = "Bit reduction truncates toward zero on the signed Q15 grid before shifting."
            )]
            let bits = (x * 32768.) as i32;
            sample((bits >> shift) << shift) / 32768.
        });
        if c[4] == 44100 {
            self.held = quantized;
        } else {
            self.phase += c[4].max(1);
            if self.phase >= rate || !self.initialized {
                self.phase %= rate;
                self.held = quantized;
                self.initialized = true;
            }
        }
        let clip = sample(256 - c[2].min(255)) / 256.;
        let volume = sample(c[0]) / 128.;
        self.held.map(|mut x| {
            if c[2] != 0 {
                if c[1] == 1 {
                    x = x.signum() * (clip - (x.abs() - clip).abs());
                }
                x = x.clamp(-clip, clip) * (32767. / 32768.) / clip;
            }
            x * volume
        })
    }
}
