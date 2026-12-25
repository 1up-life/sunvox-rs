//! Stateful stereo effects for the supported `SunVox` graph presets.
//! Storage is provisioned when opening the graph, never on a control event.
mod delay;
mod dynamics;
mod reverb;
mod tone;

use crate::graph::Module;
use delay::{Echo, Vibrato};
use dynamics::{Compressor, Distortion};
use reverb::Reverb;
use std::io;
use tone::{Eq, Filter};

type Stereo = [f32; 2];
type Values = [u32; 15];
fn gain(value: u32) -> f32 {
    crate::dsp::sample(value) / 256.0
}

#[derive(Clone, Copy)]
enum Kind {
    Echo,
    Vibrato,
    Filter,
    Eq,
    Compressor,
    Distortion,
    Reverb,
}
enum Processor {
    Echo(Echo),
    Vibrato(Vibrato),
    Filter(Filter),
    Eq(Eq),
    Compressor(Compressor),
    Distortion(Distortion),
    Reverb(Box<Reverb>),
}

pub struct Effect {
    kind: Kind,
    state: Processor,
    saved: Values,
    values: Values,
    rate: u32,
    bpm: u32,
}

impl Kind {
    // Saved CVALs are raw units. Pattern controls use a 15-bit fraction
    // of each parameter's range. Delay and LFO units change that range.
    const fn defaults(self) -> &'static [u32] {
        match self {
            Self::Echo => &[256, 40, 128, 256, 1, 0, 16384, 0, 2000],
            Self::Vibrato => &[256, 16, 256, 0, 0, 0, 0],
            Self::Filter => &[256, 14000, 0, 0, 8, 0, 0, 256, 8, 0, 0, 0, 0, 0, 0],
            Self::Eq => &[256, 256, 256, 0],
            Self::Compressor => &[256, 256, 100, 1, 300, 0, 0],
            Self::Distortion => &[128, 0, 0, 16, 44100, 0, 0],
            Self::Reverb => &[256, 40, 256, 128, 256, 0, 0, 1, 16, 0],
        }
    }

    #[allow(
        clippy::indexing_slicing,
        reason = "Each bounds table has one entry per default. Loading enumerates defaults and automation rejects larger indices."
    )]
    const fn bounds(self, c: &Values, i: usize) -> (u32, u32) {
        let min = match (self, i) {
            (Self::Vibrato, 2) | (Self::Compressor, 4) | (Self::Distortion, 3) => 1,
            _ => 0,
        };
        let max = match self {
            Self::Echo => [
                256,
                256,
                256,
                match c[5] {
                    1 => 4000,
                    2 => 8192,
                    _ => 256,
                },
                1,
                6,
                32768,
                2,
                22000,
            ][i],
            Self::Vibrato => [
                256,
                256,
                match c[5] {
                    1 => 4000,
                    2 => 16384,
                    _ => 2048,
                },
                1,
                256,
                6,
                1,
            ][i],
            Self::Filter => [
                256, 14000, 1530, 3, 256, 3, 14000, 256, 1024, 256, 256, 1, 3, 6, 4,
            ][i],
            Self::Eq => [512, 512, 512, 1][i],
            Self::Compressor => [512, 512, 200, 500, 1000, 2, 32][i],
            Self::Distortion => [256, 10, 256, 16, 44100, 256, 2][i],
            Self::Reverb => [256, 256, 256, 256, 256, 1, 3, 2, 128, 32768][i],
        };
        (min, max)
    }

    const fn supported(self, c: &Values) -> bool {
        match self {
            Self::Filter => c[9] == 0,
            Self::Compressor => c[6] == 0,
            Self::Distortion => c[1] <= 1 && c[5] == 0 && c[6] == 0,
            Self::Reverb => c[9] == 0 && c[7] <= 1,
            _ => true,
        }
    }
}

impl Effect {
    pub(crate) fn new(module: &Module, rate: u32, bpm: u32) -> io::Result<Self> {
        Self::from_controls(&module.kind, &module.controls, rate, bpm)
    }
    fn from_controls(name: &str, saved: &[i32], rate: u32, bpm: u32) -> io::Result<Self> {
        use io::ErrorKind::{InvalidData, Unsupported};
        if !(44_100..=192_000).contains(&rate) || !(1..=1024).contains(&bpm) {
            return Err(io::Error::new(InvalidData, "Invalid effect clock"));
        }
        let kind = match name {
            "Echo" => Kind::Echo,
            "Vibrato" => Kind::Vibrato,
            "Filter" => Kind::Filter,
            "EQ" => Kind::Eq,
            "Compressor" => Kind::Compressor,
            "Distortion" => Kind::Distortion,
            "Reverb" => Kind::Reverb,
            _ => return Err(io::Error::new(Unsupported, "Unsupported SunVox effect")),
        };
        let defaults = kind.defaults();
        if saved.len() > defaults.len() {
            return Err(io::Error::new(Unsupported, "Unexpected effect controls"));
        }
        let mut values = [0; 15];
        values
            .split_at_mut(defaults.len())
            .0
            .copy_from_slice(defaults);
        for (dest, value) in values.iter_mut().zip(saved) {
            *dest = value.cast_unsigned();
        }
        for (i, &v) in values.iter().take(defaults.len()).enumerate() {
            let (min, max) = kind.bounds(&values, i);
            if !(min..=max).contains(&v) {
                return Err(io::Error::new(
                    InvalidData,
                    format!("Invalid {name} control {i}"),
                ));
            }
        }
        if !kind.supported(&values) {
            return Err(io::Error::new(
                Unsupported,
                format!("Unsupported {name} preset"),
            ));
        }
        let state = match kind {
            Kind::Echo => Processor::Echo(Echo::new(rate)),
            Kind::Vibrato => Processor::Vibrato(Vibrato::new(rate)),
            Kind::Filter => Processor::Filter(Filter::default()),
            Kind::Eq => Processor::Eq(Eq::new(rate)),
            Kind::Compressor => Processor::Compressor(Compressor::new(rate)),
            Kind::Distortion => Processor::Distortion(Distortion::default()),
            Kind::Reverb => Processor::Reverb(Box::new(Reverb::new(rate))),
        };
        let mut result = Self {
            kind,
            state,
            saved: values,
            values,
            rate,
            bpm,
        };
        result.configure(None);
        Ok(result)
    }

    #[allow(
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects,
        reason = "Indices are checked against at most 15 defaults. Dependent indices are 2 or 3. The largest range times 32768 is 44100 × 32768, within u32."
    )]
    pub(crate) fn control(&mut self, index: usize, value: u16) {
        if index >= self.kind.defaults().len() {
            return;
        }
        let (lo, hi) = self.kind.bounds(&self.values, index);
        let mut next = self.values;
        next[index] = lo + (hi - lo) * u32::from(value.min(32768)) / 32768;
        // A unit switch can narrow the range of an existing time control.
        if index == 5 {
            let dependent = match self.kind {
                Kind::Echo => Some(3),
                Kind::Vibrato => Some(2),
                _ => None,
            };
            if let Some(i) = dependent {
                let (min, max) = self.kind.bounds(&next, i);
                next[i] = next[i].clamp(min, max);
            }
        }
        if !self.kind.supported(&next) {
            return;
        }
        self.values = next;
        self.configure(Some(index));
    }

    fn configure(&mut self, changed: Option<usize>) {
        let c = &self.values;
        match &mut self.state {
            Processor::Echo(v) => v.configure(c, self.rate, self.bpm),
            Processor::Vibrato(v) => v.configure(c, self.rate, self.bpm, changed),
            Processor::Filter(v) => v.configure(c, self.rate, changed),
            Processor::Compressor(v) => v.configure(c, self.rate),
            Processor::Reverb(v) => v.configure(c, self.rate),
            _ => {}
        }
    }

    pub(crate) fn reset(&mut self) {
        self.values = self.saved;
        match &mut self.state {
            Processor::Echo(v) => v.clear(),
            Processor::Vibrato(v) => v.clear(),
            Processor::Compressor(v) => v.clear(),
            Processor::Reverb(v) => v.clear(),
            Processor::Filter(v) => *v = Filter::default(),
            Processor::Eq(v) => *v = Eq::new(self.rate),
            Processor::Distortion(v) => *v = Distortion::default(),
        }
        self.configure(None);
    }

    pub(crate) fn frame(&mut self, input: Stereo) -> Stereo {
        let c = &self.values;
        match &mut self.state {
            Processor::Echo(v) => v.frame(input, c),
            Processor::Vibrato(v) => v.frame(input, c),
            Processor::Filter(v) => v.frame(input, c, self.rate),
            Processor::Eq(v) => v.frame(input, c),
            Processor::Compressor(v) => v.frame(input, c),
            Processor::Distortion(v) => v.frame(input, c, self.rate),
            Processor::Reverb(v) => v.frame(input, c),
        }
    }
}
#[cfg(test)]
mod tests;
