//! Preflight all routes and allocate DSP before the first frame.
pub use crate::patch::Module;
use crate::{
    blocks::{Budget, invalid},
    effects::Effect,
    modulation::{Follower, Modulator},
    mono::Mono,
    patch,
    sampler::Sampler,
    synth::Synth,
    timeline::{Event, Kind},
};
use std::io::Result;
type Frame = [f32; 2];

enum Node {
    Empty,
    Output,
    Mono(Mono),
    Synth(Box<Synth>),
    Sample(Sampler),
    Effect(Box<Effect>),
    Meta(Box<Graph>, usize),
    Multi,
    Envelope(Follower),
    Lfo(Modulator, usize),
}

pub struct Graph {
    order: Vec<usize>,
    nodes: Vec<Node>,
    routes: Vec<Vec<usize>>,
    inputs: Vec<Vec<usize>>,
    audio: Vec<Frame>,
    gain: f32,
    rate: u32,
}

fn validate_event(m: &Module, kind: Kind) -> Result<()> {
    if let Kind::Control { index, value } = kind {
        let supported = match m.kind.as_str() {
            "Filter" | "EQ" | "Vibrato" | "Echo" | "Compressor" | "Distortion" | "Reverb" => {
                index < m.controls.len()
            }
            "FMX" => index == 28,
            "FM" | "Kicker" => index == 0,
            _ => false,
        };
        return if supported && value <= 32768 {
            Ok(())
        } else {
            Err(invalid(format!("Unsupported {} automation", m.kind)))
        };
    }
    match (&*m.kind, kind) {
        ("DrumSynth", Kind::Note { note: 37 | 53, .. } | Kind::Off | Kind::Velocity(_))
        | ("FM" | "Kicker", Kind::Note { .. } | Kind::Off)
        | (
            "Analog generator" | "Generator" | "SpectraVoice" | "FMX" | "Sampler" | "MetaModule"
            | "MultiSynth",
            _,
        ) => Ok(()),
        _ => Err(invalid(format!(
            "Unsupported event on {}: {kind:?}",
            m.kind
        ))),
    }
}

pub fn validate(modules: &[Module], events: &[Event]) -> Result<()> {
    for e in events {
        let module = modules
            .get(e.module)
            .ok_or_else(|| invalid("Missing event module"))?;
        validate_event(module, e.kind)?;
    }
    Ok(())
}

impl Graph {
    pub fn build(
        modules: &[Module],
        rate: u32,
        bpm: u32,
        volume: i32,
        budget: &mut Budget,
        depth: usize,
    ) -> Result<Self> {
        let order = patch::sort(modules)?;
        let mut routes = Vec::with_capacity(modules.len());
        let mut nodes = Vec::with_capacity(modules.len());
        let mut inputs = Vec::with_capacity(modules.len());
        for (slot, m) in modules.iter().enumerate() {
            let (sources, control) = Self::sources(m, modules)?;
            let mut destinations = Vec::new();
            let targets = || {
                modules
                    .iter()
                    .enumerate()
                    .filter_map(|(i, d)| d.inputs.contains(&slot).then_some(i))
                    .collect::<Vec<_>>()
            };
            if !sources.is_empty()
                && !matches!(
                    &*m.kind,
                    "Output"
                        | "Echo"
                        | "Filter"
                        | "EQ"
                        | "Compressor"
                        | "Vibrato"
                        | "Distortion"
                        | "Reverb"
                        | "Sound2Ctl"
                        | "LFO"
                )
            {
                return Err(invalid("Unexpected audio input on instrument"));
            }
            let node = match &*m.kind {
                "" => Node::Empty,
                "Output" if m.controls.is_empty() && !sources.is_empty() => Node::Output,
                "FM" | "Kicker" if m.relative == 0 && m.chunks.is_empty() => {
                    Node::Mono(Mono::new(m)?)
                }
                "FMX" | "Analog generator" | "Generator" | "DrumSynth" | "SpectraVoice" => {
                    budget.reserve(&m.kind)?;
                    Node::Synth(Box::new(Synth::new(m, rate, bpm)?))
                }
                "Sampler" => Node::Sample(Sampler::new(m, rate)?),
                "MetaModule" => Self::meta(m, rate, budget, depth)?,
                "MultiSynth" if m.controls == [128, 0, 256, 256, 32768, 0, 0, 256] => {
                    destinations = targets();
                    if destinations.is_empty()
                        || m.chunk(0)? != [255; 128]
                        || m.chunk(1)? != [1, 0, 0, 0, 0, 0, 0, 0]
                        || m.chunk(2)?.len() != 257
                        || m.chunk(2)?
                            .iter()
                            .enumerate()
                            .any(|(i, &v)| usize::from(v) != i.min(255))
                    {
                        return Err(invalid("Unsupported MultiSynth mapping"));
                    }
                    Node::Multi
                }
                "LFO" => Node::Lfo(
                    Modulator::new(&m.controls, rate)?,
                    control.ok_or_else(|| invalid("Missing LFO control source"))?,
                ),
                "Sound2Ctl" => Node::Envelope(Follower::new(&m.controls, rate)?),
                "Filter" | "EQ" | "Vibrato" | "Echo" | "Compressor" | "Distortion" | "Reverb" => {
                    budget.reserve(&m.kind)?;
                    Node::Effect(Box::new(Effect::new(m, rate, bpm)?))
                }
                _ => {
                    return Err(invalid(format!(
                        "Unsupported module or configuration {}",
                        m.kind
                    )));
                }
            };
            routes.push(destinations);
            nodes.push(node);
            inputs.push(sources);
        }
        Ok(Self {
            order,
            nodes,
            routes,
            inputs,
            audio: vec![[0.; 2]; modules.len()],
            gain: crate::dsp::sample(volume) / 256.,
            rate,
        })
    }

    fn sources(m: &Module, modules: &[Module]) -> Result<(Vec<usize>, Option<usize>)> {
        let mut sources = Vec::new();
        let mut control = None;
        for &src in &m.inputs {
            match modules
                .get(src)
                .ok_or_else(|| invalid("Missing source module"))?
                .kind
                .as_str()
            {
                "MultiSynth" if m.kind == "Generator" => (),
                "Sound2Ctl" if m.kind == "LFO" && control.is_none() => control = Some(src),
                "MultiSynth" | "Sound2Ctl" => {
                    return Err(invalid("Unsupported control routing"));
                }
                _ => sources.push(src),
            }
        }
        Ok((sources, control))
    }

    fn meta(m: &Module, rate: u32, budget: &mut Budget, depth: usize) -> Result<Node> {
        let depth = depth
            .checked_add(1)
            .ok_or_else(|| invalid("Excessive SunVox nesting or project size"))?;
        let file = budget.read(m.chunk(0)?, depth)?;
        let mut children = Module::read_all(&file.modules)?;
        let target = m.map_controls(&mut children)?;
        if !matches!(
            children
                .get(target)
                .ok_or_else(|| invalid("Missing MetaModule target"))?
                .kind
                .as_str(),
            "Analog generator" | "Generator" | "MultiSynth" | "MetaModule"
        ) {
            return Err(invalid("Unsupported MetaModule input route"));
        }
        let &[volume, _, _, bpm, ..] = m.controls.as_slice() else {
            return Err(invalid("Incomplete MetaModule controls"));
        };
        Ok(Node::Meta(
            Box::new(Self::build(
                &children,
                rate,
                bpm.cast_unsigned(),
                volume,
                budget,
                depth,
            )?),
            target,
        ))
    }

    pub fn reset(&mut self) {
        self.audio.fill([0.; 2]);
        for node in &mut self.nodes {
            match node {
                Node::Mono(m) => m.reset(),
                Node::Synth(v) => v.reset(),
                Node::Effect(v) => v.reset(),
                Node::Sample(v) => v.reset(),
                Node::Meta(g, _) => g.reset(),
                Node::Envelope(v) => v.reset(),
                Node::Lfo(v, _) => v.reset(),
                _ => (),
            }
        }
    }

    #[allow(
        clippy::indexing_slicing,
        reason = "Event slots and MetaModule targets are checked at load. Routes come from enumerating the same fixed node table."
    )]
    pub fn event(&mut self, slot: usize, lane: usize, kind: Kind) {
        let routes = &self.routes[slot];
        if routes.is_empty() {
            Self::trigger(&mut self.nodes[slot], self.rate, lane, kind);
        } else {
            for &dest in routes {
                let node = &mut self.nodes[dest];
                Self::trigger(node, self.rate, lane, kind);
                if matches!(kind, Kind::Note { .. })
                    && let Node::Synth(voice) = node
                {
                    voice.random_phase(lane);
                }
            }
        }
    }

    fn trigger(node: &mut Node, rate: u32, lane: usize, kind: Kind) {
        match node {
            Node::Mono(m) => m.event(kind, lane, rate),
            Node::Meta(g, index) => g.event(*index, lane, kind),
            Node::Sample(s) => s.event(lane, kind),
            Node::Synth(s) => match kind {
                Kind::Note { note, velocity } => s.note(lane, note, velocity),
                Kind::Off => s.off(lane),
                Kind::Pitch(n) => s.pitch(lane, n),
                Kind::Velocity(v) => s.velocity(lane, v),
                Kind::Control { index, value } => s.control(index, value),
            },
            Node::Effect(e) => {
                if let Kind::Control { index, value } = kind {
                    e.control(index, value);
                }
            }
            _ => (),
        }
    }

    #[allow(
        clippy::indexing_slicing,
        reason = "sort validates all input and control edges. Each module has one node, input list and frame, including Output at slot zero."
    )]
    pub fn frame(&mut self) -> Frame {
        for &slot in &self.order {
            let mut input = [0.; 2];
            for &src in &self.inputs[slot] {
                let [l, r] = self.audio[src];
                input[0] += l;
                input[1] += r;
            }
            self.audio[slot] = match &mut self.nodes[slot] {
                Node::Output => input.map(|x| x * self.gain),
                Node::Mono(m) => m.frame(),
                Node::Synth(v) => v.frame(),
                Node::Effect(e) => e.frame(input),
                Node::Meta(g, _) => g.frame(),
                Node::Sample(s) => s.frame(),
                Node::Lfo(l, src) => l.frame(input, self.audio[*src][0]),
                Node::Envelope(f) => [f.frame(input); 2],
                _ => [0.; 2],
            };
        }
        self.audio[0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn router_starts_and_releases_generators_on_both_sides_of_its_slot() {
        let output = Module {
            kind: "Output".into(),
            inputs: vec![1, 3],
            ..Module::default()
        };
        let mut router = Module {
            kind: "MultiSynth".into(),
            controls: vec![128, 0, 256, 256, 32768, 0, 0, 256],
            ..Module::default()
        };
        router.chunks.insert(0, vec![255; 128]);
        router.chunks.insert(1, vec![1, 0, 0, 0, 0, 0, 0, 0]);
        router.chunks.insert(2, (0..=255).chain([255]).collect());
        let generator = |pan, value| {
            let mut module = Module {
                kind: "Generator".into(),
                controls: vec![256, 4, pan, 0, 0, 1, 0, 1, 0, 0],
                inputs: vec![2],
                ..Module::default()
            };
            // The first routed note starts at phase zero. Direct notes
            // would start at the second entry, which is silent.
            let mut wave = vec![0; 32];
            wave[0] = value;
            module.chunks.insert(0, wave);
            module
        };
        let modules = [output, generator(0, 128), router, generator(256, 64)];
        let mut graph =
            Graph::build(&modules, 48_000, 125, 256, &mut Budget::default(), 0).unwrap();
        graph.event(
            2,
            0,
            Kind::Note {
                note: 49,
                velocity: 129,
            },
        );
        assert_eq!(graph.frame(), [-1., 0.5]);
        graph.event(2, 0, Kind::Off);
        assert_eq!(graph.frame(), [0.; 2]);
    }
}
