//! Peak follower and random amplitude modulation used by the clap instrument.
use crate::blocks::invalid;
use std::io::Result;

pub struct Follower {
    rate: u32,
    frequency: u32,
    elapsed: u32,
    peak: f32,
    low: f32,
    high: f32,
    value: f32,
}
impl Follower {
    pub fn new(controls: &[i32], rate: u32) -> Result<Self> {
        let [frequency, 0, 1, 256, 0, 1, lo, hi, 3] = *controls else {
            return Err(invalid("Unsupported Sound2Ctl mode"));
        };
        if !(1..=8192).contains(&frequency) || lo > 32768 || hi > 32768 {
            return Err(invalid("Invalid Sound2Ctl range"));
        }
        Ok(Self {
            rate,
            frequency: frequency.cast_unsigned(),
            elapsed: 0,
            peak: 0.,
            low: crate::dsp::sample(lo) / 32768.,
            high: crate::dsp::sample(hi) / 32768.,
            value: 0.,
        })
    }
    pub const fn reset(&mut self) {
        self.elapsed = 0;
        self.peak = 0.;
        self.value = 0.;
    }
    #[allow(
        clippy::arithmetic_side_effects,
        reason = "The accumulator stays below rate ≤ 192000, advances by at most 16384 and subtracts rate only after crossing it."
    )]
    pub fn frame(&mut self, input: [f32; 2]) -> f32 {
        self.peak = self.peak.max(crate::dsp::average(input[0], input[1]).abs());
        self.elapsed += self.frequency;
        if self.elapsed >= self.rate {
            self.elapsed -= self.rate;
            self.value = self.low + (self.high - self.low) * self.peak.min(1.);
            self.peak = 0.;
        }
        self.value
    }
}

pub struct Modulator {
    rate: u32,
    frequency: u32,
    phase: u32,
    seed: u32,
    level: f32,
}
impl Modulator {
    pub fn new(controls: &[i32], rate: u32) -> Result<Self> {
        let [256, 0, 0, hz, 4, 0, 0, 2, 128, 0, 100, 1, 0] = *controls else {
            return Err(invalid("Unsupported LFO mode"));
        };
        if !(1..=16384).contains(&hz) {
            return Err(invalid("Invalid LFO frequency"));
        }
        Ok(Self {
            rate,
            frequency: hz.cast_unsigned(),
            phase: 0,
            seed: 1,
            level: 0.,
        })
    }
    pub const fn reset(&mut self) {
        self.phase = 0;
        self.seed = 1;
        self.level = 0.;
    }
    #[allow(
        clippy::arithmetic_side_effects,
        reason = "The accumulator stays below rate ≤ 192000, advances by at most 16384 and subtracts rate only after crossing it."
    )]
    pub fn frame(&mut self, input: [f32; 2], depth: f32) -> [f32; 2] {
        self.phase += self.frequency;
        if self.phase >= self.rate {
            self.phase -= self.rate;
            self.seed = self
                .seed
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            self.level = crate::dsp::sample(self.seed) / crate::dsp::sample(u32::MAX);
        }
        input.map(|x| x * (1. - self.level * depth))
    }
}
