//! Preset families exercised by Ganymede. All sample tables are built from
//! oscillator parameters at load. Voices never share a clock or noise state.
mod analog;
mod bass;
mod drums;
mod spectral;

use crate::graph::Module;
use std::io::{Error, ErrorKind, Result};

const FIXED_RATE: u32 = 44_100;
const UNIT: u32 = 65536;
type Controls = [i32; 119];

fn unsupported(reason: &str) -> Error {
    Error::new(ErrorKind::Unsupported, reason.to_owned())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Analog,
    Generator,
    Drums,
    Bass,
    Spectrum,
}

struct Patch {
    kind: Kind,
    values: Controls,
    hz: u32,
    transpose: f32,
    options: [u8; 15],
    wave: Vec<f32>,
    noise: Vec<i8>,
}

#[derive(Clone, Default)]
struct Voice {
    lane: usize,
    key: f32,
    level: f32,
    age: u32,
    released: Option<u32>,
    phase: [u32; 2],
    step: [u32; 2],
    random: u32,
    last: [f32; 3],
    amp: Envelope,
    filter: Envelope,
    kick: [i32; 2],
}

#[derive(Clone, Default)]
struct Envelope {
    level: f32,
    falling: bool,
}

impl Envelope {
    fn next(&mut self, attack: f32, decay: f32, sustain: bool, off: bool) -> f32 {
        let out = self.level;
        self.falling |= off || (!sustain && self.level >= 1.);
        if self.falling {
            self.level = (self.level - decay).max(0.);
        } else {
            self.level = (self.level + attack).min(1.);
        }
        out
    }
    fn done(&self) -> bool {
        self.falling && self.level <= 0.
    }
}

fn amplitude(velocity: u8) -> f32 {
    if velocity == 0 {
        1.
    } else {
        f32::from(velocity.min(129) - 1) / 128.
    }
}

fn random(seed: &mut u32) -> u32 {
    *seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
    (*seed >> 16) & 32767
}

fn tuning(key: f32) -> f64 {
    8363. * ((f64::from(key) - 49.) / 12.).exp2()
}

impl Voice {
    fn tune(&mut self, p: &Patch, note: f32) {
        if !note.is_finite() {
            return;
        }
        self.key = (note + p.transpose).clamp(1., 120.);
        let rate = f64::from(p.hz);
        let c = &p.values;
        let mut freq = tuning(self.key);
        if p.kind == Kind::Bass {
            // FMX carries three extra fractional bits of pitch precision.
            let increment = ((freq * 8.).floor() * f64::from(UNIT) / rate).floor();
            self.step[0] = (increment * f64::from(c[93]) / 1000.) as u32;
            return;
        }
        if p.kind == Kind::Analog && p.options[5] != 0 {
            freq *= 0.5;
        }
        let phase_step = |f: f64| ((f.floor() * f64::from(UNIT) / rate) as u32) & !3;
        self.step[0] = phase_step(freq);
        if p.kind == Kind::Analog && c[8] != 1000 {
            self.step[1] = phase_step(freq * (f64::from(c[8] - 1000) / 768.).exp2());
        }
    }
    fn advance(&mut self) {
        for (pos, step) in self.phase.iter_mut().zip(self.step) {
            *pos = pos.wrapping_add(step);
        }
        self.age = self.age.saturating_add(1);
    }
    fn next(&mut self, p: &Patch) -> Option<[f32; 2]> {
        let c = &p.values;
        let (mut signal, volume, pan) = match p.kind {
            Kind::Drums => drums::render(self, c)?,
            Kind::Bass => ([bass::render(self, p)?; 2], c[0] as f32 / 32768., c[1]),
            Kind::Analog => ([analog::render(self, p)?; 2], c[0] as f32 / 256., c[2]),
            Kind::Generator | Kind::Spectrum => {
                let attack =
                    (p.hz * c[if p.kind == Kind::Generator { 3 } else { 2 }] as u32 / 256).max(1);
                let release =
                    (p.hz * c[if p.kind == Kind::Generator { 4 } else { 3 }] as u32 / 256).max(1);
                let sustain = c[if p.kind == Kind::Generator { 7 } else { 6 }] != 0;
                let env = self.amp.next(
                    1. / attack as f32,
                    1. / release as f32,
                    sustain,
                    self.released.is_some(),
                );
                if self.amp.done() {
                    return None;
                }
                if p.kind == Kind::Generator {
                    let pos = (self.phase[0] >> 16) as usize;
                    let value = if c[1] == 3 {
                        let offset = if c[6] == 0 { 16384 } else { 0 };
                        [pos, pos + offset].map(|i| p.noise[i & 32767] as f32 / 128.)
                    } else {
                        [p.wave[(pos >> 2) & 31]; 2]
                    };
                    (value, env * c[0] as f32 / 256., c[2])
                } else {
                    let pos = (self.phase[0] >> 16) as usize;
                    let read = |i: usize| p.wave[i & (p.wave.len() - 1)];
                    (
                        [read(pos), read(pos + p.wave.len() / 2)],
                        env * c[0] as f32 / 256.,
                        c[1],
                    )
                }
            }
        };
        self.advance();
        let gain = if p.kind == Kind::Bass {
            volume
        } else {
            volume * self.level
        };
        signal[0] *= gain * ((256 - pan) as f32 / 128.).clamp(0., 1.);
        signal[1] *= gain * (pan as f32 / 128.).clamp(0., 1.);
        Some(signal)
    }
}

pub(crate) struct Synth {
    patch: Patch,
    initial: Controls,
    voices: Vec<Voice>,
    limit: usize,
    sequence: u32,
    stride: u32,
    fraction: u32,
    prev: [f32; 2],
    next: Option<[f32; 2]>,
}

impl Synth {
    pub(crate) fn new(module: &Module, rate: u32, _bpm: u32) -> Result<Self> {
        if !(8000..=192000).contains(&rate) {
            return Err(unsupported("invalid synthesis rate"));
        }
        let (kind, count, poly) = match module.kind.as_str() {
            "FMX" => (Kind::Bass, 119, 3),
            "Analog generator" => (Kind::Analog, 22, 16),
            "SpectraVoice" => (Kind::Spectrum, 13, 4),
            "DrumSynth" => (Kind::Drums, 15, 2),
            "Generator" => (Kind::Generator, 10, 5),
            _ => return Err(unsupported("unsupported synthesizer")),
        };
        if module.controls.len() != count
            || module.controls.iter().any(|n| !(0..=32768).contains(n))
        {
            return Err(unsupported("unsupported synthesizer controls"));
        }
        let mut c = [0; 119];
        c[..count].copy_from_slice(&module.controls);
        let limit = c[poly] as usize;
        if !(1..=32).contains(&limit) {
            return Err(unsupported("unsupported polyphony"));
        }
        let mut wave = Vec::new();
        let mut options = [0; 15];
        match kind {
            Kind::Analog => {
                if !matches!(c[1], 0 | 1 | 3)
                    || !matches!(c[9], 0 | 3 | 4)
                    || c[17] != 1
                    || c[20] > 1
                    || c[11] > 1530
                    || c[8] > 2000
                    || c[10] > 14000
                    || [3, 4, 13, 14].into_iter().any(|i| c[i] > 256)
                {
                    return Err(unsupported("unsupported Analog generator settings"));
                }
                if let Some(flags) = module.chunks.get(&1) {
                    if flags.len() > options.len() {
                        return Err(unsupported("unsupported oscillator options"));
                    }
                    options[..flags.len()].copy_from_slice(flags);
                }
            }
            Kind::Generator => {
                if !matches!(c[1], 3 | 4) || c[8] != 0 || c[3] > 512 || c[4] > 512 {
                    return Err(unsupported("unsupported Generator waveform"));
                }
                if c[1] == 4 {
                    let bytes = module
                        .chunks
                        .get(&0)
                        .filter(|b| b.len() == 32)
                        .ok_or_else(|| unsupported("missing Generator waveform"))?;
                    wave.extend(bytes.iter().map(|b| f32::from(*b as i8) / 128.));
                }
            }
            Kind::Bass => wave = bass::prepare(&c)?,
            Kind::Spectrum => wave = spectral::prepare(&module.chunks, &c)?,
            Kind::Drums => {
                if [4, 5, 6, 8].into_iter().any(|i| c[i] > 256) {
                    return Err(unsupported("invalid DrumSynth controls"));
                }
            }
        }
        let noise = if matches!(kind, Kind::Analog | Kind::Generator) && c[1] == 3 {
            let mut seed = 12345;
            (0..32768).map(|_| random(&mut seed) as i8).collect()
        } else {
            Vec::new()
        };
        let hz = if matches!(kind, Kind::Generator | Kind::Spectrum) {
            rate
        } else {
            FIXED_RATE
        };
        Ok(Self {
            patch: Patch {
                kind,
                values: c,
                hz,
                transpose: module.relative as f32,
                options,
                wave,
                noise,
            },
            initial: c,
            limit,
            voices: Vec::with_capacity(limit),
            sequence: 0,
            stride: (u64::from(hz) * u64::from(UNIT) / u64::from(rate)) as u32,
            fraction: 0,
            prev: [0.; 2],
            next: None,
        })
    }

    pub(crate) fn note(&mut self, lane: usize, note: u8, velocity: u8) {
        if !(1..=120).contains(&note) {
            return;
        }
        self.off(lane);
        if self.voices.len() == self.limit {
            let oldest = self
                .voices
                .iter()
                .position(|v| v.released.is_some())
                .unwrap_or(0);
            self.voices.remove(oldest);
        }
        let mut v = Voice {
            lane,
            level: amplitude(velocity),
            kick: [32768, 0],
            random: self.sequence.wrapping_mul(328753),
            ..Default::default()
        };
        v.tune(&self.patch, f32::from(note));
        match self.patch.kind {
            Kind::Analog => {
                if self.patch.options[9] != 0 {
                    v.phase[0] = random(&mut v.random) | (random(&mut v.random) << 16);
                    v.phase[1] = random(&mut v.random) | (random(&mut v.random) << 16);
                } else {
                    v.phase[1] = (self.patch.values[21] as u32) << 5;
                }
            }
            Kind::Generator => v.phase[0] = 4 << 16,
            Kind::Spectrum => v.phase[0] = self.sequence.wrapping_mul(333) << 16,
            _ => {}
        }
        self.sequence = self.sequence.wrapping_add(1);
        self.voices.push(v);
    }

    /// MultiSynth can issue a random sample offset just after note-on.
    /// Derive a repeatable offset from this voice's seed for offline renders.
    pub(crate) fn random_phase(&mut self, lane: usize) {
        if self.patch.kind != Kind::Generator {
            return;
        }
        let shift = if self.patch.values[1] == 3 { 16 } else { 8 };
        if let Some(v) = self
            .voices
            .iter_mut()
            .rev()
            .find(|v| v.lane == lane && v.released.is_none())
        {
            v.phase[0] = random(&mut v.random) << shift;
        }
    }

    pub(crate) fn off(&mut self, lane: usize) {
        for v in &mut self.voices {
            if v.lane == lane {
                v.released.get_or_insert(v.age);
            }
        }
    }
    pub(crate) fn pitch(&mut self, lane: usize, note: f32) {
        for v in &mut self.voices {
            if v.lane == lane && v.released.is_none() {
                v.tune(&self.patch, note);
            }
        }
    }
    pub(crate) fn velocity(&mut self, lane: usize, velocity: u8) {
        for v in &mut self.voices {
            if v.lane == lane && v.released.is_none() {
                v.level = amplitude(velocity);
            }
        }
    }
    pub(crate) fn control(&mut self, index: usize, value: u16) {
        let max = match (self.patch.kind, index) {
            (Kind::Bass, 28 | 0) => 32768,
            (Kind::Analog, 0 | 2 | 3 | 4) | (Kind::Generator, 0 | 2) | (Kind::Spectrum, 0 | 1) => {
                256
            }
            (Kind::Drums, 0) => 512,
            (Kind::Generator, 3 | 4) => 512,
            _ => return,
        };
        self.patch.values[index] = i32::from(value.min(32768)) * max / 32768;
    }
    fn source(&mut self) -> [f32; 2] {
        let mut out = [0.; 2];
        self.voices.retain_mut(|v| {
            if let Some([l, r]) = v.next(&self.patch) {
                out[0] += l;
                out[1] += r;
                true
            } else {
                false
            }
        });
        out
    }
    pub(crate) fn frame(&mut self) -> [f32; 2] {
        if self.stride == UNIT {
            if self.next.is_none() {
                self.source();
                self.next = Some([0.; 2]);
            }
            return self.source();
        }
        let mut right = if let Some(sample) = self.next {
            sample
        } else {
            self.prev = self.source();
            self.source()
        };
        self.fraction += self.stride;
        while self.fraction >= UNIT {
            self.fraction -= UNIT;
            self.prev = right;
            right = self.source();
        }
        self.next = Some(right);
        let t = self.fraction as f32;
        std::array::from_fn(|i| (self.prev[i] * (65535. - t) + right[i] * t) / 65536.)
    }
    pub(crate) fn reset(&mut self) {
        self.voices.clear();
        self.sequence = 0;
        self.patch.values = self.initial;
        self.fraction = 0;
        self.next = None;
        self.prev = [0.; 2];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_pitch_and_envelope() {
        let mut a = Envelope::default();
        let mut b = Envelope::default();
        assert_eq!(a.next(0.5, 0.25, true, false), 0.);
        assert_eq!(a.next(0.5, 0.25, true, false), 0.5);
        assert_eq!(a.next(0.5, 0.25, true, true), 1.);
        assert_eq!(b.next(1., 0.5, true, false), 0.);
        assert_eq!(a.next(0.5, 0.25, true, false), 0.75);
        assert_eq!(b.next(1., 0.5, true, false), 1.);
        assert_eq!(tuning(49.), 8363.);
        assert_eq!(tuning(61.), 2. * tuning(49.));
    }
    #[test]
    fn kick_decays_to_silence() {
        let mut v = Voice {
            key: 37.,
            kick: [32768, 0],
            ..Default::default()
        };
        let mut c = [0; 119];
        c[..7].copy_from_slice(&[256, 128, 4, 200, 256, 64, 64]);
        let mut energy = 0.;
        while let Some(([s, _], gain, _)) = drums::render(&mut v, &c) {
            energy += (s * gain).powi(2);
            v.advance();
            assert!(v.age <= 3009);
        }
        assert!(energy > 400.);
        assert_eq!(v.age, 3009);
    }
}
