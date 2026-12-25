//! Bounded single-pattern `SunVox` reader and sampled default FM/Kicker voices.
//! Import bytes never enter the native `SunVox` engine.
#![forbid(unsafe_code)]
mod parse;
use std::io;
pub struct Project {
    notes: Vec<[u8; 8]>,
    samples: &'static [[[u8; 4]; 2]],
    frames: usize,
    frames_per_line: usize,
}
impl Project {
    /// Load one mono pattern using the default FM or Kicker instrument.
    ///
    /// # Errors
    /// Returns invalid data for malformed or unsupported projects.
    pub fn load(bytes: &[u8]) -> io::Result<Self> {
        parse::read(bytes)
    }
    #[must_use]
    pub const fn frames(&self) -> usize {
        self.frames
    }
    pub fn into_samples(self) -> impl Iterator<Item = [f32; 2]> {
        let mut voice = Voice::default();
        (0..self.frames()).map(move |i| voice.output(&self, i))
    }
}
#[derive(Default)]
struct Voice {
    phase: f64,
    step: f64,
    volume: f32,
}
impl Voice {
    fn output(&mut self, project: &Project, frame: usize) -> [f32; 2] {
        if frame.is_multiple_of(project.frames_per_line) {
            #[allow(
                clippy::indexing_slicing,
                clippy::arithmetic_side_effects,
                reason = "frame is below notes.len() times the positive, validated line length"
            )]
            let [note, vel, ..] = project.notes[frame / project.frames_per_line];
            if note == 128 {
                self.volume = 0.;
            } else if note > 0 {
                self.step = ((f64::from(note) - 49.) / 12.).exp2();
                self.phase = 0.;
                self.volume = if vel == 0 {
                    1.
                } else {
                    (f32::from(vel) - 1.) / 128.
                }
            }
        }
        #[allow(
            clippy::as_conversions,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "Nonnegative sample phase selects the preceding whole frame. Out-of-range reads yield silence."
        )]
        let index = self.phase as usize;
        self.phase += self.step;
        let Some(frame) = project.samples.get(index) else {
            return [0.; 2];
        };
        frame.map(|bytes| f32::from_le_bytes(bytes) * self.volume)
    }
}
