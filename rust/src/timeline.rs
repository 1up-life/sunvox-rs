//! Compile pattern placements into a bounded list of sample-clock events.
//! A pattern owns cells. A clone borrows those cells at a different position.
//! Only the timeline compiler allocates. Playback reads the finished list.
use crate::blocks::{self, Block, invalid};

#[cfg(test)]
mod tests;
use std::{
    collections::BTreeMap,
    io::{Error, ErrorKind, Result},
};

pub(crate) const MAX_LANES: usize = 256;
const MAX_LINES: usize = 65_536;
const MAX_PATTERNS: usize = 4096;
const MAX_CELLS: usize = 262_144;
const MAX_EVENTS: usize = 262_144;

#[derive(Debug)]
pub struct Timeline {
    pub frames: usize,
    pub events: Vec<Event>,
    pub lines: usize,
    pub originals: usize,
    pub clones: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub frame: usize,
    pub lane: usize,
    pub module: usize,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Note { note: u8, velocity: u8 },
    Off,
    Velocity(u8),
    Pitch(f32),
    Control { index: usize, value: u16 },
}

fn unsupported(message: &'static str) -> Error {
    Error::new(ErrorKind::Unsupported, message)
}

type Cell = [u8; 8];

#[derive(Clone, Copy)]
struct Score<'a> {
    cells: &'a [Cell],
    width: usize,
    hold: bool,
}

enum Source<'a> {
    Original(Score<'a>),
    Clone(usize),
}

struct Pattern<'a> {
    x: i64,
    y: i64,
    flags: i32,
    source: Source<'a>,
}

fn parse<'a>(group: &[Block<'a>], modules: &[bool]) -> Result<Option<Pattern<'a>>> {
    if group.is_empty() {
        return Ok(None);
    }
    let mut fields = BTreeMap::new();
    for b in group {
        if fields.insert(b.tag, b.data).is_some() {
            return Err(invalid("Duplicate SunVox pattern field"));
        }
    }
    let number = |tag: &[u8; 4], fallback| -> Result<i32> {
        let Some(bytes) = fields.get(tag) else {
            return Ok(fallback);
        };
        blocks::number(bytes)
    };
    let flags = number(b"PFFF", 0)?;
    let content_flags = number(b"PFLG", 0)?;
    if flags & !31 != 0 || content_flags & !3 != 0 {
        return Err(unsupported("Unsupported SunVox pattern flags"));
    }
    if fields.get(b"PICO").is_some_and(|icon| icon.len() != 32) {
        return Err(invalid("Invalid SunVox pattern icon length"));
    }
    let source = if fields.contains_key(b"PPAR") {
        if fields.contains_key(b"PDTA")
            || fields.contains_key(b"PCHN")
            || fields.contains_key(b"PLIN")
        {
            return Err(invalid("SunVox clone contains its own cells"));
        }
        let parent = usize::try_from(number(b"PPAR", -1)?)
            .map_err(|_| invalid("Negative SunVox pattern reference"))?;
        Source::Clone(parent)
    } else {
        let lines = number(b"PLIN", 0)?;
        let width = number(b"PCHN", 0)?;
        if !(1..=MAX_LINES as i32).contains(&lines) || !(1..=32).contains(&width) || flags & 1 != 0
        {
            return Err(invalid(
                "Invalid SunVox pattern dimensions or missing clone parent",
            ));
        }
        let data = fields
            .get(b"PDTA")
            .ok_or_else(|| invalid("Missing SunVox pattern data"))?;
        let (cells, rest) = data.as_chunks::<8>();
        if !rest.is_empty()
            || cells.len() != lines as usize * width as usize
            || cells.len() > MAX_CELLS
        {
            return Err(invalid("Invalid SunVox pattern data length"));
        }
        for &[note, velocity, lo, hi, fx, _, a, b] in cells {
            if !matches!(note, 0..=120 | 128) || velocity > 129 {
                return Err(invalid("Invalid or unsupported SunVox note or velocity"));
            }
            let target = u16::from_le_bytes([lo, hi]) as usize;
            if target != 0 && (target == 1 || !modules.get(target - 1).copied().unwrap_or(false)) {
                return Err(invalid("SunVox pattern references an absent instrument"));
            }
            let value = u16::from_le_bytes([a, b]);
            match fx {
                0 | 3 | 4 => (),
                0x0f | 0x1f if (1..=16000).contains(&value) => (),
                0x1d if value <= 31 => (),
                _ => {
                    return Err(Error::new(
                        ErrorKind::Unsupported,
                        format!("Unsupported SunVox effect {fx:02X} with value {value:04X}"),
                    ));
                }
            }
        }
        Source::Original(Score {
            cells,
            width: width as usize,
            hold: content_flags & 2 != 0,
        })
    };
    Ok(Some(Pattern {
        x: i64::from(number(b"PXXX", 0)?),
        y: i64::from(number(b"PYYY", 0)?),
        flags,
        source,
    }))
}

#[derive(Default)]
struct Row {
    // End old patterns before starting any new notes on the same line.
    releases: Vec<usize>,
    cells: Vec<(usize, Cell)>,
}

fn arrange(patterns: &[Option<Pattern<'_>>], supertracks: bool) -> Result<Vec<Row>> {
    let solo = patterns.iter().flatten().any(|p| p.flags & 16 != 0);
    let mut rows = Vec::new();
    let mut lanes = BTreeMap::new();
    let mut budget = MAX_CELLS;
    for (id, p) in patterns.iter().enumerate() {
        let Some(p) = p else { continue };
        let score = match &p.source {
            Source::Original(score) => score,
            Source::Clone(index) => match patterns.get(*index).and_then(Option::as_ref) {
                Some(Pattern {
                    source: Source::Original(score),
                    ..
                }) => score,
                _ => {
                    return Err(invalid(
                        "Missing, chained or cyclic SunVox pattern reference",
                    ));
                }
            },
        };
        budget = budget
            .checked_sub(score.cells.len())
            .ok_or_else(|| invalid("SunVox pattern expansion limit"))?;
        let end = p.x + (score.cells.len() / score.width) as i64;
        if end <= 0 {
            continue;
        }
        if end > MAX_LINES as i64 {
            return Err(invalid("SunVox timeline too long"));
        }
        if end as usize > rows.len() {
            rows.resize_with(end as usize, Row::default);
        }
        if p.flags & 8 != 0 || (solo && p.flags & 16 == 0) {
            continue;
        }
        // Supertrack positions are in 32-unit bands centered on multiples of 32.
        let group = if supertracks {
            (p.y + 16).div_euclid(32)
        } else {
            id as i64
        };
        for ch in 0..score.width {
            let next = lanes.len();
            let lane = *lanes.entry((group, ch)).or_insert(next);
            if lane >= MAX_LANES {
                return Err(invalid("SunVox lane limit"));
            }
            for line in p.x.max(0)..end {
                let row = &mut rows[line as usize];
                let cell = score.cells[(line - p.x) as usize * score.width + ch];
                row.cells.push((lane, cell));
            }
            if !score.hold {
                rows[end as usize - 1].releases.push(lane);
            }
        }
    }
    Ok(rows)
}

#[derive(Default)]
struct Lane {
    module: Option<usize>,
    playing: bool,
    pitch: f32,
    target: f32,
    slide: f32,
    vibrato: u16,
    phase: u8,
    modulated: bool,
}

struct Clock {
    rate: u32,
    bpm: u32,
    speed: u32,
    // Fractional frames accumulate across tempo changes.
    position: u64,
    tick: u64,
}

impl Clock {
    fn begin(&mut self, row: &Row) -> Result<()> {
        for (_, [_, _, _, _, fx, _, lo, hi]) in &row.cells {
            let value = u32::from(u16::from_le_bytes([*lo, *hi]));
            match fx {
                0x0f if value < 32 => self.speed = value,
                0x0f | 0x1f => self.bpm = value,
                _ => {}
            }
        }
        self.tick = (u64::from(self.rate) * 60 * 256) / u64::from(self.bpm) / 24;
        if self.position + self.tick * u64::from(self.speed) > u64::from(self.rate) * 3600 * 256 {
            return Err(invalid("SunVox playback exceeds one hour"));
        }
        Ok(())
    }

    fn frame(&self, tick: u32) -> usize {
        ((self.position + self.tick * u64::from(tick)) / 256) as usize
    }
}

impl Lane {
    fn schedule(
        &mut self,
        lane: usize,
        cell: Cell,
        clock: &Clock,
        events: &mut Vec<Event>,
    ) -> Result<()> {
        let [note, velocity, lo, hi, fx, ctl, a, b] = cell;
        let explicit = usize::from(u16::from_le_bytes([lo, hi])).checked_sub(1);
        let value = u16::from_le_bytes([a, b]);
        let delay = if fx == 0x1d { u32::from(value) } else { 0 };
        if delay >= clock.speed {
            return Ok(());
        }
        let mut emit = |tick, module, kind| -> Result<()> {
            if events.len() >= MAX_EVENTS {
                return Err(invalid("SunVox event limit"));
            }
            events.push(Event {
                frame: clock.frame(tick),
                lane,
                module,
                kind,
            });
            Ok(())
        };
        if self.modulated && fx != 4 {
            if let Some(module) = self.module {
                emit(0, module, Kind::Pitch(self.pitch))?;
            }
            self.modulated = false;
            self.phase = 0;
        }
        if note == 128 {
            if self.playing
                && let Some(module) = self.module
            {
                emit(delay, module, Kind::Off)?;
            }
            self.playing = false;
        } else if note != 0 && fx != 3 {
            let module = explicit
                .or(self.module)
                .ok_or_else(|| invalid("SunVox note without instrument"))?;
            if self.playing
                && let Some(previous) = self.module
                && previous != module
            {
                emit(delay, previous, Kind::Off)?;
            }
            self.playing = true;
            self.module = Some(module);
            self.pitch = f32::from(note);
            self.target = self.pitch;
            self.phase = 0;
            emit(delay, module, Kind::Note { note, velocity })?;
        } else if velocity != 0
            && self.playing
            && let Some(module) = self.module
        {
            emit(delay, module, Kind::Velocity(velocity))?;
        }
        if ctl != 0 {
            let module = explicit
                .or(self.module)
                .ok_or_else(|| invalid("SunVox control without module"))?;
            emit(
                delay,
                module,
                Kind::Control {
                    index: usize::from(ctl - 1),
                    value,
                },
            )?;
        }
        let Some(module) = self.module.filter(|_| self.playing) else {
            return Ok(());
        };
        match fx {
            3 => {
                // A portamento note changes the destination without a fresh attack.
                if note != 0 {
                    self.target = f32::from(note);
                }
                if value != 0 {
                    self.slide = f32::from(value) / 64.;
                }
                for tick in 0..clock.speed {
                    let distance = self.target - self.pitch;
                    if distance == 0. || self.slide == 0. {
                        break;
                    }
                    self.pitch += distance.clamp(-self.slide, self.slide);
                    emit(tick, module, Kind::Pitch(self.pitch))?;
                }
            }
            4 => {
                if value != 0 {
                    self.vibrato = value;
                }
                let [depth, step] = self.vibrato.to_le_bytes();
                for tick in 0..clock.speed {
                    let angle = f32::from(self.phase) * std::f32::consts::TAU / 256.;
                    let pitch = self.pitch + angle.sin() * f32::from(depth) / 64.;
                    emit(tick, module, Kind::Pitch(pitch))?;
                    self.phase = self.phase.wrapping_add(step);
                }
                self.modulated = true;
            }
            _ => {}
        }
        Ok(())
    }
}

pub(crate) fn compile(
    patterns: &[Vec<Block<'_>>],
    bpm: u32,
    speed: u32,
    rate: u32,
    supertracks: bool,
    modules: &[bool],
) -> Result<Timeline> {
    if patterns.len() > MAX_PATTERNS
        || !(1..=16_000).contains(&bpm)
        || !(1..=32).contains(&speed)
        || !(44_100..=192_000).contains(&rate)
    {
        return Err(invalid(
            "Invalid SunVox tempo, sample rate or pattern count",
        ));
    }
    let patterns = patterns
        .iter()
        .map(|p| parse(p, modules))
        .collect::<Result<Vec<_>>>()?;
    let originals = patterns
        .iter()
        .flatten()
        .filter(|p| matches!(p.source, Source::Original(_)))
        .count();
    let clones = patterns.iter().flatten().count() - originals;
    let rows = arrange(&patterns, supertracks)?;
    if rows.is_empty() && !patterns.is_empty() {
        return Err(invalid("No SunVox pattern reaches the playback range"));
    }
    let mut clock = Clock {
        rate,
        bpm,
        speed,
        position: 0,
        tick: 0,
    };
    let mut lanes: Vec<Lane> = (0..MAX_LANES).map(|_| Lane::default()).collect();
    let mut events = Vec::new();
    for line in 0..rows.len() {
        if line > 0 {
            for &lane in &rows[line - 1].releases {
                let voice = &mut lanes[lane];
                if voice.playing
                    && let Some(module) = voice.module
                {
                    if events.len() >= MAX_EVENTS {
                        return Err(invalid("SunVox event limit"));
                    }
                    events.push(Event {
                        frame: clock.frame(0),
                        lane,
                        module,
                        kind: Kind::Off,
                    });
                }
                *voice = Lane::default();
            }
        }
        let row = &rows[line];
        if row.cells.len() > MAX_LANES {
            return Err(unsupported("Too many simultaneous SunVox tracks"));
        }
        // Preserve placement order for simultaneous tempo and controller writes.
        let mut occupied = [false; MAX_LANES];
        for &(lane, _) in &row.cells {
            if std::mem::replace(&mut occupied[lane], true) {
                return Err(unsupported(
                    "Overlapping SunVox patterns on the same supertrack",
                ));
            }
        }
        clock.begin(row)?;
        let start = events.len();
        for &(lane, cell) in &row.cells {
            lanes[lane].schedule(lane, cell, &clock, &mut events)?;
        }
        // Delay and pitch automation can interleave events from adjacent channels.
        events[start..].sort_by_key(|e| e.frame);
        clock.position += clock.tick * u64::from(clock.speed);
    }
    Ok(Timeline {
        frames: clock.frame(0),
        events,
        lines: rows.len(),
        originals,
        clones,
    })
}
