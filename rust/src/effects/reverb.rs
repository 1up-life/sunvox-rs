//! Freeverb-style parallel comb bank followed by serial diffusers.
use super::{Stereo, Values, gain};

const COMBS: [u32; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const DIFFUSERS: [u32; 4] = [556, 441, 341, 225];

struct Line {
    buffer: Vec<f32>,
    size: usize,
    cursor: usize,
    last: f32,
    base: u32,
}
impl Line {
    fn new(delay: u32, rate: u32) -> Self {
        // Length in 1/2048 frames for the nominal room. Allocate enough for
        // the full eightfold range before accepting automation.
        let base = delay * (rate * 2048 / 44100);
        Self {
            buffer: vec![0.; base as usize / 256],
            size: 1,
            cursor: 0,
            last: 0.,
            base,
        }
    }
    fn resize(&mut self, room: u32) {
        self.size = (self.base * room.max(1) / 32768) as usize;
        self.cursor %= self.size;
    }
    fn push(&mut self, sample: f32) {
        self.buffer[self.cursor] = sample;
        self.cursor += 1;
        if self.cursor == self.size {
            self.cursor = 0;
        }
    }
    fn clear(&mut self) {
        self.buffer.fill(0.);
        self.cursor = 0;
        self.last = 0.;
    }
}
struct Tank {
    combs: [Line; 8],
    diffusers: [Line; 4],
}
impl Tank {
    fn new(rate: u32, spread: u32) -> Self {
        let line = |delay| Line::new(delay + spread, rate);
        Self {
            combs: COMBS.map(line),
            diffusers: DIFFUSERS.map(line),
        }
    }
    fn lines(&mut self) -> impl Iterator<Item = &mut Line> {
        self.combs.iter_mut().chain(&mut self.diffusers)
    }
    fn diffuse(
        &mut self,
        input: f32,
        feedback: f32,
        alpha: f32,
        quality: usize,
        allpass: bool,
    ) -> f32 {
        let mut sum = 0.;
        for comb in self.combs.iter_mut().step_by(quality) {
            let delayed = comb.buffer[comb.cursor];
            comb.last += alpha * (delayed - comb.last);
            comb.push(input + feedback * comb.last);
            sum += delayed;
        }
        if allpass {
            for diffuser in self.diffusers.iter_mut().step_by(quality) {
                let delayed = diffuser.buffer[diffuser.cursor];
                diffuser.push(sum + 0.5 * delayed);
                sum = delayed - sum;
            }
            sum *= 0.25;
        }
        sum * (quality as f32 / 4.)
    }
}

pub(super) struct Reverb {
    tanks: [Tank; 2],
    pole: f32,
    dc: f32,
    feedback: f32,
    alpha: f32,
}
impl Reverb {
    pub fn new(rate: u32) -> Self {
        Self {
            tanks: [Tank::new(rate, 0), Tank::new(rate, 23)],
            pole: std::f32::consts::TAU * 5. / rate as f32,
            dc: 0.,
            feedback: 0.,
            alpha: 0.,
        }
    }
    pub fn clear(&mut self) {
        self.dc = 0.;
        for tank in &mut self.tanks {
            tank.lines().for_each(Line::clear);
        }
    }
    pub fn configure(&mut self, c: &Values, rate: u32) {
        for tank in &mut self.tanks {
            for line in tank.lines() {
                line.resize(c[8]);
            }
        }
        if c[5] != 0 {
            self.feedback = 1.;
            self.alpha = 1.;
        } else {
            self.feedback = gain(179 + c[2] * 71 / 256);
            let omega = std::f32::consts::TAU * (257 - c[3]) as f32 * 128.;
            self.alpha = (256. * omega / (omega + rate as f32)).floor() / 256.;
        }
    }
    pub fn frame(&mut self, input: Stereo, c: &Values) -> Stereo {
        let mono = c[6] & 1 != 0;
        let source = if mono {
            input[0]
        } else {
            0.5 * (input[0] + input[1])
        };
        let ac = source - self.dc;
        self.dc += self.pole * ac;
        let excite = if c[5] == 0 { ac } else { 0. };
        let mut out = [0.; 2];
        for (i, tank) in self
            .tanks
            .iter_mut()
            .enumerate()
            .take(if mono { 1 } else { 2 })
        {
            let wet = tank.diffuse(
                excite,
                self.feedback,
                self.alpha,
                if c[6] >= 2 { 2 } else { 1 },
                c[7] != 0,
            );
            out[i] = input[i] * gain(c[0]) + wet * gain(c[1]);
        }
        if mono {
            return [out[0]; 2];
        }
        let bleed = (1. - gain(c[4])) * 0.5;
        [
            out[0] + bleed * (out[1] - out[0]),
            out[1] + bleed * (out[0] - out[1]),
        ]
    }
}
