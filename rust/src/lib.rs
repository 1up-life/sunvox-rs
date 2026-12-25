//! Live, device-independent synthesis of a bounded subset of `SunVox` projects.
#![forbid(unsafe_code)]
mod blocks;
mod dsp;
mod effects;
mod fm;
mod graph;
mod kicker;
mod modulation;
mod mono;
mod patch;
mod sampler;
mod synth;
mod timeline;
use graph::Graph;
use std::io;
use timeline::Timeline;

/// A prepared project with an independent playhead, graph and delay storage.
pub struct Project {
    title: String,
    score: Timeline,
    graph: Graph,
}

impl Project {
    /// Load at 48 kHz.
    ///
    /// # Errors
    /// Returns an error for malformed projects or unsupported features.
    pub fn load(bytes: &[u8]) -> io::Result<Self> {
        Self::at_rate(bytes, 48000)
    }

    /// Prepare a project at the given output rate in Hz.
    ///
    /// # Errors
    /// Returns an error for rates outside 44,100–192,000 Hz, malformed
    /// projects, or unsupported features.
    pub fn at_rate(bytes: &[u8], rate: u32) -> io::Result<Self> {
        if !(44_100..=192_000).contains(&rate) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Expected 44100–192000 Hz",
            ));
        }
        let mut budget = blocks::Budget::default();
        let file = budget.read(bytes, 0)?;
        let modules = patch::Module::read_all(&file.modules)?;
        let active: Vec<_> = modules.iter().map(|m| !m.kind.is_empty()).collect();
        let score = timeline::compile(
            &file.patterns,
            file.bpm,
            file.speed,
            rate,
            file.supertracks,
            &active,
        )?;
        if score.frames == 0 {
            return Err(blocks::invalid("SunVox timeline has no playable rows"));
        }
        graph::validate(&modules, &score.events)?;
        let graph = Graph::build(&modules, rate, file.bpm, file.volume, &mut budget, 0)?;
        Ok(Self {
            title: file.title,
            score,
            graph,
        })
    }

    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }
    #[must_use]
    pub const fn frames(&self) -> usize {
        self.score.frames
    }
    #[must_use]
    pub const fn lines(&self) -> usize {
        self.score.lines
    }
    /// Counts of original patterns and placed clones, respectively.
    #[must_use]
    pub const fn patterns(&self) -> (usize, usize) {
        (self.score.originals, self.score.clones)
    }
    #[must_use]
    pub const fn into_samples(self) -> Stream {
        self.stream(false)
    }
    #[must_use]
    pub const fn stream(self, looping: bool) -> Stream {
        Stream {
            project: self,
            looping,
            frame: 0,
            cursor: 0,
        }
    }
}

pub struct Stream {
    project: Project,
    looping: bool,
    frame: usize,
    cursor: usize,
}

impl Stream {
    pub fn restart(&mut self) {
        self.frame = 0;
        self.cursor = 0;
        self.project.graph.reset();
    }

    /// Return the length of the valid prefix. The remainder stays untouched.
    pub fn render(&mut self, output: &mut [[f32; 2]]) -> usize {
        for (index, target) in output.iter_mut().enumerate() {
            let Some(sample) = self.next() else {
                return index;
            };
            *target = sample;
        }
        output.len()
    }
}
impl Iterator for Stream {
    type Item = [f32; 2];
    #[allow(
        clippy::arithmetic_side_effects,
        reason = "Each increment follows a successful event lookup or a frame below the validated one-hour limit."
    )]
    fn next(&mut self) -> Option<Self::Item> {
        if self.frame == self.project.frames() {
            if !self.looping {
                return None;
            }
            self.restart();
        }
        let events = &self.project.score.events;
        while let Some(e) = events.get(self.cursor).filter(|e| e.frame == self.frame) {
            self.project.graph.event(e.module, e.lane, e.kind);
            self.cursor += 1;
        }
        self.frame += 1;
        Some(self.project.graph.frame())
    }
}
