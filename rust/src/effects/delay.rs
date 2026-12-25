use super::{Stereo, Values, gain};
use crate::dsp::{frames, sample};

/// The supported outer patterns have six ticks per line. Preserve the host's
/// fractional tick until the complete delay interval is known.
#[allow(
    clippy::arithmetic_side_effects,
    reason = "Effect clocks have positive BPM and rates ≤ 192000. The scaled numerator fits u64."
)]
fn ticks(rate: u32, bpm: u32) -> u64 {
    u64::from(rate) * 60 * 256 / u64::from(bpm) / 24
}
#[allow(
    clippy::arithmetic_side_effects,
    reason = "n ≤ 8192 and ticks ≤ 122880000. Products fit u64. The last arm only handles units above 3."
)]
fn period(unit: u32, n: u32, rate: u32, bpm: u32) -> u64 {
    let n = u64::from(n);
    match unit {
        0 => u64::from(rate) * n / 256,
        1 => u64::from(rate) * n / 1000,
        2 => u64::from(rate) / n.max(1),
        3 => ticks(rate, bpm) * n / 256,
        _ => ticks(rate, bpm) * 6 * n / 256 / u64::from(unit - 3),
    }
}

pub(super) struct Echo {
    line: Vec<Stereo>,
    cursor: usize,
    length: usize,
    offset: usize,
    memory: Stereo,
    pole: f32,
}
impl Echo {
    #[allow(
        clippy::arithmetic_side_effects,
        reason = "Four seconds at 192 kHz is at most 768000 frames."
    )]
    pub fn new(rate: u32) -> Self {
        Self {
            line: vec![[0.; 2]; 4 * frames(rate)],
            cursor: 0,
            length: 1,
            offset: 0,
            memory: [0.; 2],
            pole: 0.,
        }
    }
    #[allow(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        clippy::arithmetic_side_effects,
        reason = "Length is clamped to 1–768000 frames. Q15 offset ≤ length and its intermediate product fits u64."
    )]
    pub fn configure(&mut self, c: &Values, rate: u32, bpm: u32) {
        self.length = period(c[5], c[3], rate, bpm).clamp(1, self.line.len() as u64) as usize;
        self.cursor %= self.length;
        self.offset = if c[4] != 0 {
            (self.length as u64 * u64::from(c[6]) / 32768) as usize
        } else {
            0
        };
        self.pole = sample((-std::f64::consts::TAU * f64::from(c[8]) / f64::from(rate)).exp());
    }
    pub fn clear(&mut self) {
        self.line.fill([0.; 2]);
        self.cursor = 0;
        self.memory = [0.; 2];
    }
    #[allow(
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects,
        reason = "Both taps wrap within the active delay of 1–768000 frames. Offset ≤ length, so one subtraction suffices. Channel indices come from Stereo."
    )]
    pub fn frame(&mut self, input: Stereo, c: &Values) -> Stereo {
        // Offset only the right input tap. Feedback still traverses a full
        // delay each time, so the stereo repeats keep their relative timing.
        let cursor = self.cursor;
        let mut wet = self.line[cursor];
        if c[7] != 0 {
            for (v, z) in wet.iter_mut().zip(&mut self.memory) {
                *z += (*v - *z) * (1. - self.pole);
                *v = if c[7] == 1 { *z } else { *v - *z };
            }
        }
        self.line[cursor] = wet.map(|v| v * gain(c[2]));
        self.line[cursor][0] += input[0];
        let right = cursor + self.offset;
        let right = if right >= self.length {
            right - self.length
        } else {
            right
        };
        self.line[right][1] += input[1];
        self.cursor = if cursor + 1 == self.length {
            0
        } else {
            cursor + 1
        };
        std::array::from_fn(|i| input[i] * gain(c[0]) + wet[i] * gain(c[1]))
    }
}

const CYCLE: u64 = 1 << 26;
pub(super) struct Vibrato {
    line: Vec<Stereo>,
    cursor: usize,
    phase: u64,
    speed: u64,
    depth: f32,
}
impl Vibrato {
    pub fn new(rate: u32) -> Self {
        Self {
            line: vec![[0.; 2]; frames(rate) / 25],
            cursor: 0,
            phase: 0,
            speed: 0,
            depth: 0.,
        }
    }
    pub fn clear(&mut self) {
        self.line.fill([0.; 2]);
        self.cursor = 0;
    }
    #[allow(
        clippy::arithmetic_side_effects,
        reason = "Rate and n are positive, n ≤ 16384, tick products fit u64 and depth uses at most 7680 × 256² in u32."
    )]
    pub fn configure(&mut self, c: &Values, rate: u32, bpm: u32, changed: Option<usize>) {
        if changed.is_none() || changed == Some(4) {
            self.phase = u64::from(c[4]) * CYCLE / 256 % CYCLE;
        }
        let n = u64::from(c[2]);
        let rate64 = u64::from(rate);
        self.speed = match c[5] {
            0 => CYCLE * n / (64 * rate64),
            1 => CYCLE * 1000 / (n * rate64),
            2 => CYCLE * n / rate64,
            unit => {
                let duration = if unit == 3 {
                    ticks(rate, bpm) * n
                } else {
                    ticks(rate, bpm) * 6 * n / u64::from(unit - 3)
                };
                CYCLE * 256 / duration.max(1)
            }
        };
        let length = rate / 25;
        let depth = match c[6] {
            0 => length * c[1] / 256,
            _ if c[1] != 0 => (length * c[1] * c[1] / 65536).max(1),
            _ => 0,
        };
        self.depth = sample(if depth > 1 { depth - 1 } else { depth });
    }
    #[allow(
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects,
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "The 1764–7680 frame ring and Q26 phase fit their floats exactly. Speed ≤ 256 cycles. Modulo bounds both taps and Stereo supplies the channel indices."
    )]
    pub fn frame(&mut self, input: Stereo, c: &Values) -> Stereo {
        let size = self.line.len();
        self.line[self.cursor] = input;
        let radians = sample(self.phase as f64 * std::f64::consts::TAU / CYCLE as f64);
        let lag = self.depth * (0.5 + 0.5 * radians.sin());
        let mut x = self.cursor as f32 - lag;
        if x < 0. {
            x += size as f32;
        }
        let frac = x.fract();
        #[allow(
            clippy::as_conversions,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "The wrapped position is nonnegative. Interpolation needs the whole frame below it."
        )]
        let i = x as usize % size;
        let j = (i + 1) % size;
        self.phase = (self.phase + self.speed) % CYCLE;
        self.cursor = (self.cursor + 1) % size;
        std::array::from_fn(|channel| {
            let ch = if c[3] == 1 { 0 } else { channel };
            ((1. - frac) * self.line[i][ch] + frac * self.line[j][ch]) * gain(c[0])
        })
    }
}
