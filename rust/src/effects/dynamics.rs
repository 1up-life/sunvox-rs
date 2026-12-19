use super::{Stereo, Values, gain};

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
            lookahead: vec![[0.; 2]; rate as usize / 1000],
            cursor: 0,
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
        let ms = if c[5] == 2 { 1000. / rate as f32 } else { 1. };
        let pole = |time: u32| {
            if time == 0 {
                0.
            } else {
                (-ms / time as f32).exp()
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
            threshold / (threshold + (level - threshold) * (c[2] as f32 / 100.))
        };
        let retain = if target < self.envelope {
            self.attack
        } else {
            self.release
        };
        self.envelope = target + (self.envelope - target) * retain;
        self.envelope * gain(c[0])
    }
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
                (self.detector / (2 * self.count) as f32).sqrt()
            } else {
                self.detector
            };
            self.step = (self.ratio(level, c) - self.output_gain) / self.lookahead.len() as f32;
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
    pub fn frame(&mut self, input: Stereo, c: &Values, rate: u32) -> Stereo {
        let quantized = input.map(|x| {
            let shift = 16 - c[3];
            if shift == 0 {
                return x;
            }
            let bits = (x * 32768.) as i32;
            ((bits >> shift) << shift) as f32 / 32768.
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
        let clip = (256 - c[2].min(255)) as f32 / 256.;
        let volume = c[0] as f32 / 128.;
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
