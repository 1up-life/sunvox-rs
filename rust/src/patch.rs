//! Read saved modules and expand `MetaModule` control mappings before constructing DSP.
use crate::blocks::{Block, invalid, number, text};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Result,
};

#[derive(Default)]
pub struct Module {
    pub kind: String,
    pub controls: Vec<i32>,
    pub relative: i32,
    pub chunks: BTreeMap<u32, Vec<u8>>,
    pub flags: BTreeMap<u32, i32>,
    pub rates: BTreeMap<u32, i32>,
    pub inputs: Vec<usize>,
}

impl Module {
    pub fn read_all(blocks: &[Vec<Block<'_>>]) -> Result<Vec<Self>> {
        blocks
            .iter()
            .enumerate()
            .map(|(slot, fields)| Self::read(slot, fields))
            .collect()
    }

    fn read(slot: usize, fields: &[Block<'_>]) -> Result<Self> {
        let mut m = Self::default();
        if fields.is_empty() && slot != 0 {
            return Ok(m);
        }
        let mut seen = BTreeSet::new();
        let mut capacity = 0;
        let mut chunk = None;
        let mut pending = false;
        let mut flags = 0;
        for &Block { tag, data } in fields {
            if !matches!(
                &tag,
                b"CVAL" | b"CMID" | b"CHNM" | b"CHDT" | b"CHFF" | b"CHFR"
            ) && !seen.insert(tag)
            {
                return Err(invalid("Duplicate module field"));
            }
            match &tag {
                b"SFFF" => flags = number(data)?,
                b"STYP" => m.kind = text(data)?,
                b"SREL" => m.relative = number(data)?,
                b"SFIN" if number(data)? != 0 => {
                    return Err(invalid("Module fine tuning unsupported"));
                }
                b"SLNK" | b"SLnK" => {
                    let (links, rest) = data.as_chunks::<4>();
                    if links.len() > 64 || !rest.is_empty() {
                        return Err(invalid("Invalid module link array"));
                    }
                    if tag == *b"SLNK" {
                        for link in links {
                            let source = i32::from_le_bytes(*link);
                            if source == -1 {
                                continue;
                            }
                            let source = usize::try_from(source)
                                .ok()
                                .filter(|&n| n != 0 && !m.inputs.contains(&n))
                                .ok_or_else(|| invalid("Invalid or duplicate module source"))?;
                            m.inputs.push(source);
                        }
                    }
                }
                b"CVAL" => {
                    let value = number(data)?;
                    if m.controls.len() >= 256 || !(0..=192_000).contains(&value) {
                        return Err(invalid("Invalid module controller"));
                    }
                    m.controls.push(value);
                }
                b"CHNK" => {
                    capacity = number(data)?.cast_unsigned();
                    if capacity > 1024 {
                        return Err(invalid("Excessive chunk slots"));
                    }
                }
                b"CHNM" => {
                    let id = number(data)?.cast_unsigned();
                    if pending || id >= capacity || m.chunks.contains_key(&id) {
                        return Err(invalid("Invalid or repeated chunk index"));
                    }
                    chunk = Some(id);
                    pending = true;
                }
                b"CHDT" if pending => {
                    let id = chunk.ok_or_else(|| invalid("Missing chunk index"))?;
                    m.chunks.insert(id, data.to_owned());
                    pending = false;
                }
                b"CHFF" | b"CHFR" if !pending => {
                    let id = chunk.ok_or_else(|| invalid("Missing chunk index"))?;
                    let map = if tag == *b"CHFF" {
                        &mut m.flags
                    } else {
                        &mut m.rates
                    };
                    if map.insert(id, number(data)?).is_some() {
                        return Err(invalid("Duplicate chunk metadata"));
                    }
                }
                b"CHDT" | b"CHFF" | b"CHFR" => return Err(invalid("Misplaced chunk data")),
                _ => (), // editor layout, labels, MIDI bindings
            }
        }
        if pending || flags & 1 == 0 || !(-96..=96).contains(&m.relative) || !seen.contains(b"SLNK")
        {
            return Err(invalid("Incomplete module or unsupported tuning"));
        }
        if slot == 0 && !seen.contains(b"STYP") {
            m.kind = "Output".into();
        }
        if m.kind.is_empty() || (slot == 0) != (m.kind == "Output") {
            return Err(invalid("Invalid module type or output slot"));
        }
        Ok(m)
    }

    pub fn chunk(&self, id: u32) -> Result<&[u8]> {
        self.chunks
            .get(&id)
            .map(Vec::as_slice)
            .ok_or_else(|| invalid(format!("Missing {} chunk {id}", self.kind)))
    }

    pub fn map_controls(&self, children: &mut [Self]) -> Result<usize> {
        let [volume, target, mode, bpm, speed, knobs @ ..] = self.controls.as_slice() else {
            return Err(invalid("Incomplete MetaModule controls"));
        };
        let target = usize::try_from(*target)
            .map_err(|_| invalid("Unsupported MetaModule clock, mode or target"))?;
        if *volume > 1024
            || *mode != 0
            || !(32..=512).contains(bpm)
            || !(1..=32).contains(speed)
            || target == 0
            || target >= children.len()
        {
            return Err(invalid("Unsupported MetaModule clock, mode or target"));
        }
        let bad_map = || invalid("Invalid MetaModule control map");
        let count = self.chunk(2)?;
        let map = self.chunk(1)?;
        let (length, rest) = count.split_first_chunk().ok_or_else(bad_map)?;
        let length = usize::try_from(u32::from_le_bytes(*length)).map_err(|_| bad_map())?;
        if rest.len() != 4 || length != knobs.len() || map.len() != 384 || knobs.len() > 96 {
            return Err(bad_map());
        }
        for (bytes, &value) in map.as_chunks::<4>().0.iter().zip(knobs) {
            let [a, b, c, d] = *bytes;
            let child = usize::from(u16::from_le_bytes([a, b]));
            let index = usize::from(u16::from_le_bytes([c, d]));
            *children
                .get_mut(child)
                .and_then(|m| m.controls.get_mut(index))
                .ok_or_else(|| invalid("Missing mapped control"))? = value;
        }
        Ok(target)
    }
}

// Control edges also impose an evaluation order. Walk disconnected components
// as well, so a dormant feedback cycle cannot slip through the reader.
pub fn sort(modules: &[Module]) -> Result<Vec<usize>> {
    fn visit(
        slot: usize,
        modules: &[Module],
        states: &mut [u8],
        order: &mut Vec<usize>,
    ) -> Result<()> {
        let module = modules
            .get(slot)
            .filter(|m| !m.kind.is_empty())
            .ok_or_else(|| invalid("Link to absent SunVox module"))?;
        let missing = || invalid("Missing module state");
        match states.get_mut(slot).ok_or_else(missing)? {
            1 => return Err(invalid("SunVox feedback cycle unsupported")),
            2 => return Ok(()),
            mark => *mark = 1,
        }
        for &source in &module.inputs {
            visit(source, modules, states, order)?;
        }
        *states.get_mut(slot).ok_or_else(missing)? = 2;
        order.push(slot);
        Ok(())
    }
    let mut states = vec![0; modules.len()];
    let mut order = Vec::new();
    for (slot, m) in modules.iter().enumerate() {
        if !m.kind.is_empty() {
            visit(slot, modules, &mut states, &mut order)?;
        }
    }
    Ok(order)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn feedback_and_dormant_cycles_are_invalid() {
        let node = |source| Module {
            kind: "Filter".into(),
            inputs: vec![source],
            ..Default::default()
        };
        assert!(sort(&[node(1), node(1)]).is_err());
        assert!(sort(&[node(1), node(2), node(1)]).is_err());
        let mut root = node(1);
        root.inputs.clear();
        assert!(sort(&[root, node(2), node(1)]).is_err());
    }
}
