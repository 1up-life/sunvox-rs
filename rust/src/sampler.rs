//! Single-zone, mono 16-bit XI instruments. Decode PCM at import time.
use crate::{
    blocks::{invalid, number},
    graph::Module,
    timeline::Kind,
};
use std::io::Result;

#[derive(Clone, Copy)]
struct Voice {
    lane: usize,
    cursor: f64,
    step: f64,
    gain: f32,
}

pub struct Sampler {
    data: Vec<f32>,
    voices: Vec<Option<Voice>>,
    next: usize,
    pan: [f32; 2],
    gain: f32,
    base: f64,
    rate: u32,
}

fn velocity(v: u8) -> f32 {
    if v == 0 {
        1.
    } else {
        (f32::from(v) - 1.) / 128.
    }
}

impl Sampler {
    pub fn new(m: &Module, rate: u32) -> Result<Self> {
        let [gain, pan, 2, 1, poly, 0] = m.controls[..] else {
            return Err(invalid("Unsupported Sampler mode"));
        };
        let invalid_sample = || invalid("Expected one non-looping 16-bit mono sample");
        let inst = <&[u8; 388]>::try_from(m.chunk(0)?).map_err(|_| invalid_sample())?;
        let header = <&[u8; 40]>::try_from(m.chunk(1)?).map_err(|_| invalid_sample())?;
        let pcm = m.chunk(2)?;
        let freq = *m
            .rates
            .get(&2)
            .ok_or_else(|| invalid("Missing sample rate"))?;
        if inst[28..30] != [1, 0]
            || inst[30..126].iter().any(|&x| x != 0)
            || header[14] != 0x10
            || header[12] > 64
            || header[15] != 128
            || pcm.is_empty()
            || !pcm.len().is_multiple_of(2)
            || usize::try_from(number(&header[..4])?).ok() != Some(pcm.len() / 2)
            || m.flags.get(&2) != Some(&2)
            || !(1000..=192_000).contains(&freq)
            || gain > 512
            || pan > 256
            || !(1..=32).contains(&poly)
        {
            return Err(invalid_sample());
        }
        for (&id, data) in &m.chunks {
            match id {
                0..=2 => (),
                257 if data == &[0; 7] => (),
                258 if data.len() == 28
                    && data.first() == Some(&1)
                    && data.get(22..24) == Some(&[0, 128])
                    && data.ends_with(&[0, 128]) => {}
                259..=264 if data.first() == Some(&0) => (),
                _ => return Err(invalid("Unsupported Sampler zone, option or envelope")),
            }
        }
        let data = pcm
            .as_chunks::<2>()
            .0
            .iter()
            .map(|x| f32::from(i16::from_le_bytes(*x)) / 32768.)
            .collect();
        let tune = f64::from(m.relative)
            + f64::from(header[16].cast_signed())
            + f64::from(header[13].cast_signed()) / 128.;
        // XI stores the tuning relative to C4 at 8363 Hz. CHFR describes
        // the original recording and is already reflected in the tuning.
        let base = 8363. * ((tune - 49.) / 12.).exp2();
        let pan = crate::dsp::sample(pan) / 128.;
        Ok(Self {
            data,
            voices: vec![None; usize::try_from(poly).map_err(|_| invalid_sample())?],
            next: 0,
            pan: [(2. - pan).min(1.), pan.min(1.)],
            gain: crate::dsp::sample(gain) / 512. * f32::from(header[12]) / 64.,
            base,
            rate,
        })
    }
    pub fn reset(&mut self) {
        self.next = 0;
        self.voices.fill(None);
    }
    #[allow(
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects,
        reason = "Polyphony is 1–32. Both position searches and the modulo replacement cursor select an allocated voice."
    )]
    pub fn event(&mut self, lane: usize, kind: Kind) {
        if let Kind::Note { note, velocity: v } = kind {
            let idx = self
                .voices
                .iter()
                .position(|v| v.is_some_and(|v| v.lane == lane))
                .or_else(|| self.voices.iter().position(Option::is_none))
                .unwrap_or(self.next);
            self.voices[idx] = Some(Voice {
                lane,
                cursor: 0.,
                step: stride(self.base, self.rate, f64::from(note)),
                gain: velocity(v) * self.gain,
            });
            self.next = (idx + 1) % self.voices.len();
        } else if let Some(slot) = self
            .voices
            .iter_mut()
            .find(|v| v.is_some_and(|v| v.lane == lane))
        {
            match (kind, slot) {
                (Kind::Off, slot) => *slot = None,
                (Kind::Pitch(n), Some(voice)) => {
                    voice.step = stride(self.base, self.rate, f64::from(n));
                }
                (Kind::Velocity(v), Some(voice)) => voice.gain = velocity(v) * self.gain,
                _ => (),
            }
        }
    }
    #[allow(
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects,
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "Voices start at zero and retire at sample end. Truncation picks the preceding frame. The 4 MiB input cap keeps lengths exact in f64 and leaves room for two lookahead indices."
    )]
    pub fn frame(&mut self) -> [f32; 2] {
        let mut mix = 0.;
        for slot in &mut self.voices {
            let Some(voice) = slot else { continue };
            let index = voice.cursor as usize;
            let previous = index.checked_sub(1).map_or(0., |j| self.data[j]);
            let current = self.data[index];
            let next = self.data.get(index + 1).copied().unwrap_or(0.);
            let after = self.data.get(index + 2).copied().unwrap_or(0.);
            // Four-point Hermite interpolation with zero outside the sample.
            let t = crate::dsp::sample(voice.cursor.fract());
            let slope = (next - previous) * 0.5;
            let change = 3. * (next - current) - 2. * slope - (after - current) * 0.5;
            let cubic = (next - current) - slope - change;
            mix += (current + t * (slope + t * (change + t * cubic))) * voice.gain;
            voice.cursor += voice.step;
            if voice.cursor >= self.data.len() as f64 {
                *slot = None;
            }
        }
        self.pan.map(|p| mix * p)
    }
}

fn stride(base: f64, rate: u32, key: f64) -> f64 {
    let hz = (base * (key / 12.).exp2()).floor();
    (hz * 65536. / f64::from(rate)).floor().max(1.) / 65536.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_frame_sample_uses_signed_tuning_and_zero_padding() {
        let mut instrument = vec![0; 388];
        instrument[28] = 1;
        let mut header = vec![0; 40];
        header[0] = 1;
        header[12..17].copy_from_slice(&[64, 0, 0x10, 128, 244]); // -12 semitones
        let mut module = Module {
            controls: vec![512, 128, 2, 1, 1, 0],
            ..Module::default()
        };
        module.chunks.insert(0, instrument);
        module.chunks.insert(1, header);
        module.chunks.insert(2, i16::MIN.to_le_bytes().to_vec());
        module.rates.insert(2, 8363);
        module.flags.insert(2, 2);
        // The sampler floors 8363 / 2 to 4181 Hz. Choose an exact 1/16-frame step.
        let mut sampler = Sampler::new(&module, 66_896).unwrap();
        sampler.event(
            0,
            Kind::Note {
                note: 49,
                velocity: 129,
            },
        );
        let output: [[f32; 2]; 17] = std::array::from_fn(|_| sampler.frame());
        assert_eq!(output[0], [-1.; 2]);
        assert_eq!(output[8], [-0.5625; 2]);
        assert_eq!(output[16], [0.; 2]);
    }
}
