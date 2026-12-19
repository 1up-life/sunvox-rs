//! Preflight all routes and allocate DSP before the first frame.
pub(crate) use crate::patch::Module;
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
    Multi(Vec<usize>),
    Envelope(Follower),
    Lfo(Modulator, usize),
}

pub(crate) struct Graph {
    order: Vec<usize>,
    nodes: Vec<Node>,
    inputs: Vec<Vec<usize>>,
    audio: Vec<Frame>,
    gain: f32,
    rate: u32,
}

fn validate_event(m: &Module, kind: Kind) -> Result<()> {
    match (&*m.kind, kind) {
        (
            "FMX",
            Kind::Control {
                index: 28,
                value: 0..=32768,
            },
        ) => Ok(()),
        (
            "Filter" | "EQ" | "Vibrato" | "Echo" | "Compressor" | "Distortion" | "Reverb",
            Kind::Control {
                index,
                value: 0..=32768,
            },
        ) if index < m.controls.len() => Ok(()),
        (
            "FM" | "Kicker",
            Kind::Control {
                index: 0,
                value: 0..=32768,
            },
        ) => Ok(()),
        (_, Kind::Control { .. }) => Err(invalid(format!("Unsupported {} automation", m.kind))),
        ("DrumSynth", Kind::Note { note: 37 | 53, .. } | Kind::Off | Kind::Velocity(_)) => Ok(()),
        ("FM" | "Kicker", Kind::Note { .. } | Kind::Off) => Ok(()),
        (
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

pub(crate) fn validate(modules: &[Module], events: &[Event]) -> Result<()> {
    for e in events {
        validate_event(&modules[e.module], e.kind)?;
    }
    Ok(())
}

impl Graph {
    pub fn build(
        modules: Vec<Module>,
        rate: u32,
        bpm: u32,
        volume: i32,
        budget: &mut Budget,
        depth: usize,
    ) -> Result<Self> {
        let order = patch::sort(&modules)?;
        let mut nodes = Vec::with_capacity(modules.len());
        let mut inputs = Vec::with_capacity(modules.len());
        for (slot, m) in modules.iter().enumerate() {
            let mut sources = Vec::new();
            let mut control = None;
            for &src in &m.inputs {
                match modules[src].kind.as_str() {
                    "MultiSynth" if m.kind == "Generator" => (),
                    "Sound2Ctl" if m.kind == "LFO" && control.is_none() => control = Some(src),
                    "MultiSynth" | "Sound2Ctl" => {
                        return Err(invalid("Unsupported control routing"));
                    }
                    _ => sources.push(src),
                }
            }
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
                "MetaModule" => {
                    let file = budget.read(m.chunk(0)?, depth + 1)?;
                    let mut children = Module::read_all(&file.modules)?;
                    let target = m.map_controls(&mut children)?;
                    if !matches!(
                        &*children[target].kind,
                        "Analog generator" | "Generator" | "MultiSynth" | "MetaModule"
                    ) {
                        return Err(invalid("Unsupported MetaModule input route"));
                    }
                    Node::Meta(
                        Box::new(Self::build(
                            children,
                            rate,
                            m.controls[3] as u32,
                            m.controls[0],
                            budget,
                            depth + 1,
                        )?),
                        target,
                    )
                }
                "MultiSynth" if m.controls == [128, 0, 256, 256, 32768, 0, 0, 256] => {
                    let routes = targets();
                    if routes.is_empty()
                        || m.chunk(0)? != [255; 128]
                        || m.chunk(1)? != [1, 0, 0, 0, 0, 0, 0, 0]
                        || m.chunk(2)?.len() != 257
                        || m.chunk(2)?
                            .iter()
                            .enumerate()
                            .any(|(i, &v)| v != i.min(255) as u8)
                    {
                        return Err(invalid("Unsupported MultiSynth mapping"));
                    }
                    Node::Multi(routes)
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
            nodes.push(node);
            inputs.push(sources);
        }
        Ok(Self {
            order,
            nodes,
            inputs,
            audio: vec![[0.; 2]; modules.len()],
            gain: volume as f32 / 256.,
            rate,
        })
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

    pub fn event(&mut self, slot: usize, lane: usize, kind: Kind) {
        if let Node::Multi(routes) = &self.nodes[slot] {
            // MultiSynth feeds only Generator nodes, never another router.
            for i in 0..routes.len() {
                let Node::Multi(routes) = &self.nodes[slot] else {
                    unreachable!()
                };
                let dest = routes[i];
                self.trigger(dest, lane, kind);
                if matches!(kind, Kind::Note { .. })
                    && let Node::Synth(voice) = &mut self.nodes[dest]
                {
                    voice.random_phase(lane);
                }
            }
        } else {
            self.trigger(slot, lane, kind);
        }
    }

    fn trigger(&mut self, slot: usize, lane: usize, kind: Kind) {
        match &mut self.nodes[slot] {
            Node::Mono(m) => m.event(kind, lane, self.rate),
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
                    e.control(index, value)
                }
            }
            _ => (),
        }
    }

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
