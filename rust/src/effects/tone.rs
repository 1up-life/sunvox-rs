use super::{Stereo, Values, gain};
use crate::dsp::sample;

/// State variable section. HQ runs at twice the device rate and integrates
/// the two sub-samples across each output boundary.
#[derive(Default, Clone, Copy)]
struct Section {
    low: f32,
    band: f32,
    previous: f32,
}
impl Section {
    fn integrate(&mut self, x: f32, f: f32, damping: f32, mode: u32) -> f32 {
        self.low += f * self.band;
        let high = (x - self.low) - damping * self.band;
        self.band += f * high;
        match mode {
            0 => self.low,
            1 => high,
            2 => self.band,
            _ => self.low + high,
        }
    }
    fn sample(&mut self, input: f32, coefficient: f32, damping: f32, mode: u32, hq: bool) -> f32 {
        let first = self.integrate(input, coefficient, damping, mode);
        if !hq {
            return first;
        }
        let average = crate::dsp::average(first, self.previous);
        self.previous = self.integrate(input, coefficient, damping, mode);
        average
    }
}

#[derive(Default)]
pub(super) struct Filter {
    stages: [[Section; 2]; 4],
    current: [u32; 3],
    target: [u32; 3],
    countdown: u32,
    coefficient: f32,
    damping: f32,
    volume: f32,
}
impl Filter {
    #[allow(
        clippy::arithmetic_side_effects,
        reason = "Cutoffs ≤ 14000 fit u32 when squared. All three control targets fit after Q8 scaling."
    )]
    pub fn configure(&mut self, c: &Values, rate: u32, change: Option<usize>) {
        let curve = |hz: u32| if c[11] == 0 { hz } else { hz * hz / 14000 };
        self.target = [c[0] * 256, curve(c[1]) * 256, c[2] * 256];
        if change.is_none() {
            self.current = self.target;
        }
        if (change == Some(6) || change.is_none()) && c[6] > 0 {
            self.current[1] = curve(c[6]) * 256;
        }
        self.tune(rate, c[5] < 2);
    }
    #[allow(
        clippy::arithmetic_side_effects,
        reason = "Resonance ≤ 1530 and cutoff ≤ 14000. With rate ≥ 44100 the bin is below 5202 and both products fit u32."
    )]
    fn tune(&mut self, rate: u32, hq: bool) {
        let [volume, cutoff, resonance] = self.current.map(|v| v / 256);
        self.volume = gain(volume);
        self.damping = sample(1536 - resonance) / 1024.;
        let hz = if hq { cutoff } else { cutoff & !1 };
        let bin = hz * 16384 / rate;
        self.coefficient = sample((bin * 6433 / 32768).min(1023)) / 1024.;
    }
    #[allow(
        clippy::arithmetic_side_effects,
        reason = "The Q8 current and step are each at most 14000 × 256. Their sum fits u32."
    )]
    fn slew(&mut self, c: &Values, rate: u32) {
        self.countdown = rate / 200;
        for ((current, target), range) in self
            .current
            .iter_mut()
            .zip(self.target)
            .zip([256, 14000, 1530])
        {
            let step = c[4] * range;
            *current = target.clamp(current.saturating_sub(step), *current + step);
        }
        self.tune(rate, c[5] < 2);
    }
    #[allow(
        clippy::arithmetic_side_effects,
        clippy::indexing_slicing,
        reason = "A zero countdown reloads to rate / 200 ≥ 220 before decrement. Stage index is validated at 0–3 and both mixes are stereo."
    )]
    pub fn frame(&mut self, input: Stereo, c: &Values, rate: u32) -> Stereo {
        if self.current != self.target {
            if self.countdown == 0 {
                self.slew(c, rate);
            }
            self.countdown -= 1;
        }
        let dry = if c[5] & 1 != 0 { [input[0]; 2] } else { input };
        let mut wet = dry;
        if c[7] > 0 {
            let last = crate::dsp::frames(c[12]);
            for (i, stage) in self.stages[..=last].iter_mut().enumerate() {
                let q = if i == last { self.damping } else { 1.5 };
                for (section, sample) in stage.iter_mut().zip(&mut wet) {
                    *sample = section.sample(*sample, self.coefficient, q, c[3], c[5] < 2);
                }
            }
        }
        let mix = gain(c[7]);
        std::array::from_fn(|i| self.volume * (mix * wet[i] + (1. - mix) * dry[i]))
    }
}

/// Four one-pole sections per crossover. Derive mids by subtraction so
/// unity gains reconstruct the dry signal delayed by three samples.
#[derive(Default)]
struct BandSplit {
    poles: [[f32; 4]; 2],
    history: [f32; 3],
}
impl BandSplit {
    fn split(&mut self, x: f32, coeff: [f32; 2]) -> [f32; 3] {
        let mut filtered = [x; 2];
        for ((out, state), a) in filtered.iter_mut().zip(&mut self.poles).zip(coeff) {
            for p in state {
                *p += a * (*out - *p);
                *out = *p;
            }
        }
        let [delayed, b, c] = self.history;
        self.history = [b, c, x];
        let low = filtered[0];
        let high = delayed - filtered[1];
        [low, delayed - (low + high), high]
    }
}
pub(super) struct Eq {
    coefficients: [f32; 2],
    channels: [BandSplit; 2],
}
impl Eq {
    pub fn new(rate: u32) -> Self {
        let coefficients = [1000., 5000.]
            .map(|hz| sample(2. * (std::f64::consts::PI * hz / f64::from(rate)).sin()));
        Self {
            coefficients,
            channels: Default::default(),
        }
    }
    pub fn frame(&mut self, input: Stereo, c: &Values) -> Stereo {
        #[allow(
            clippy::indexing_slicing,
            reason = "The two output channels correspond one-to-one with the stereo input and filter state."
        )]
        std::array::from_fn(|i| {
            let x = if c[3] == 1 { input[0] } else { input[i] };
            let [low, mid, high] = self.channels[i].split(x, self.coefficients);
            low * gain(c[0]) + mid * gain(c[1]) + high * gain(c[2])
        })
    }
}
