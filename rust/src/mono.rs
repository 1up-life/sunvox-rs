//! Default monophonic patches. The first controller is carrier volume for
//! FM and master volume for Kicker. A new note replaces the previous voice.
use crate::{
    blocks::invalid,
    fm::{self, Fm},
    graph::Module,
    kicker::Kicker,
    timeline::Kind,
};
use std::io::Result;

enum Voice {
    Fm(Fm),
    Kick(Kicker),
}
pub struct Mono {
    fm: bool,
    voice: Option<Voice>,
    lane: usize,
    saved: i32,
    volume: i32,
}

impl Mono {
    pub fn new(m: &Module) -> Result<Self> {
        let fm = m.kind == "FM";
        let saved = match &m.controls[..] {
            [] if fm => 128,
            [] => 256,
            [volume @ 0..=256] => *volume,
            _ => return Err(invalid("Unsupported FM or Kicker patch")),
        };
        if fm {
            fm::prepare();
        }
        Ok(Self {
            fm,
            voice: None,
            lane: 0,
            saved,
            volume: saved,
        })
    }

    pub const fn reset(&mut self) {
        self.voice = None;
        self.volume = self.saved;
    }

    pub fn event(&mut self, kind: Kind, lane: usize, rate: u32) {
        match kind {
            Kind::Note { note, velocity } => {
                self.lane = lane;
                self.voice = Some(if self.fm {
                    Voice::Fm(Fm::new(rate, note, velocity))
                } else {
                    Voice::Kick(Kicker::new(rate, note, velocity))
                });
            }
            Kind::Off if lane == self.lane => match &mut self.voice {
                Some(Voice::Fm(v)) => v.release(),
                Some(Voice::Kick(v)) => v.release(),
                None => (),
            },
            Kind::Control { index: 0, value } => self.volume = i32::from(value) / 128,
            _ => (),
        }
    }

    pub fn frame(&mut self) -> [f32; 2] {
        let gain = crate::dsp::sample(self.volume);
        match &mut self.voice {
            Some(Voice::Fm(v)) => v.frame().map(|x| x * (gain / 128.)),
            Some(Voice::Kick(v)) => v.frame().map(|x| x * (gain / 256.)),
            None => [0.; 2],
        }
    }
}
