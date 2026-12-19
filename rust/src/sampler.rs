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

pub(crate) struct Sampler {
    data: Vec<f32>,
    voices: Vec<Option<Voice>>,
    next: usize,
    pan: [f32; 2],
    gain: f32,
    base: f64,
    rate: u32,
}

fn velocity(v: u8) -> f32 {
    if v == 0 { 1. } else { f32::from(v - 1) / 128. }
}

impl Sampler {
    pub fn new(m: &Module, rate: u32) -> Result<Self> {
        let [gain, pan, 2, 1, poly, 0] = m.controls[..] else {
            return Err(invalid("Unsupported Sampler mode"));
        };
        let inst = m.chunk(0)?;
        let header = m.chunk(1)?;
        let pcm = m.chunk(2)?;
        let freq = *m
            .rates
            .get(&2)
            .ok_or_else(|| invalid("Missing sample rate"))?;
        if inst.len() != 388
            || inst[28..30] != [1, 0]
            || inst[30..126].iter().any(|&x| x != 0)
            || header.len() != 40
            || header[14] != 0x10
            || header[12] > 64
            || header[15] != 128
            || pcm.is_empty()
            || !pcm.len().is_multiple_of(2)
            || number(&header[..4])? as usize != pcm.len() / 2
            || m.flags.get(&2) != Some(&2)
            || !(1000..=192000).contains(&freq)
            || gain > 512
            || pan > 256
            || !(1..=32).contains(&poly)
        {
            return Err(invalid("Expected one non-looping 16-bit mono sample"));
        }
        for (&id, data) in &m.chunks {
            match id {
                0..=2 => (),
                257 if data == &[0; 7] => (),
                258 if data.len() == 28
                    && data[0] == 1
                    && data[22..24] == [0, 128]
                    && data[26..28] == [0, 128] => {}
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
            + f64::from(header[16] as i8)
            + f64::from(header[13] as i8) / 128.;
        // XI stores the tuning relative to C4 at 8363 Hz. CHFR describes
        // the original recording and is already reflected in the tuning.
        let base = 8363. * ((tune - 49.) / 12.).exp2();
        let pan = pan as f32 / 128.;
        Ok(Self {
            data,
            voices: vec![None; poly as usize],
            next: 0,
            pan: [(2. - pan).min(1.), pan.min(1.)],
            gain: gain as f32 / 512. * f32::from(header[12]) / 64.,
            base,
            rate,
        })
    }
    pub fn reset(&mut self) {
        self.next = 0;
        self.voices.fill(None);
    }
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
            match kind {
                Kind::Off => *slot = None,
                Kind::Pitch(n) => {
                    slot.as_mut().unwrap().step = stride(self.base, self.rate, f64::from(n))
                }
                Kind::Velocity(v) => slot.as_mut().unwrap().gain = velocity(v) * self.gain,
                _ => (),
            }
        }
    }
    pub fn frame(&mut self) -> [f32; 2] {
        let mut mix = 0.;
        for slot in &mut self.voices {
            let Some(v) = slot else { continue };
            let i = v.cursor as usize;
            let w = i.checked_sub(1).map_or(0., |j| self.data[j]);
            let x = self.data[i];
            let y = self.data.get(i + 1).copied().unwrap_or(0.);
            let z = self.data.get(i + 2).copied().unwrap_or(0.);
            // Four-point Hermite interpolation with zero outside the sample.
            let t = v.cursor.fract() as f32;
            let slope = (y - w) * 0.5;
            let change = 3. * (y - x) - 2. * slope - (z - x) * 0.5;
            let cubic = (y - x) - slope - change;
            mix += (x + t * (slope + t * (change + t * cubic))) * v.gain;
            v.cursor += v.step;
            if v.cursor >= self.data.len() as f64 {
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
