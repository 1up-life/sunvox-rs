//! Read saved modules and expand MetaModule control mappings before constructing DSP.
use crate::blocks::{Block, invalid, number, text};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Result,
};

#[derive(Default)]
pub(crate) struct Module {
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
                            match i32::from_le_bytes(*link) {
                                -1 => (),
                                n if n > 0 && !m.inputs.contains(&(n as usize)) => {
                                    m.inputs.push(n as usize)
                                }
                                _ => return Err(invalid("Invalid or duplicate module source")),
                            }
                        }
                    }
                }
                b"CVAL" => {
                    let value = number(data)?;
                    if m.controls.len() >= 256 || !(0..=192000).contains(&value) {
                        return Err(invalid("Invalid module controller"));
                    }
                    m.controls.push(value);
                }
                b"CHNK" => {
                    capacity = number(data)? as u32;
                    if capacity > 1024 {
                        return Err(invalid("Excessive chunk slots"));
                    }
                }
                b"CHNM" => {
                    let id = number(data)? as u32;
                    if pending || id >= capacity || m.chunks.contains_key(&id) {
                        return Err(invalid("Invalid or repeated chunk index"));
                    }
                    chunk = Some(id);
                    pending = true;
                }
                b"CHDT" if pending => {
                    m.chunks.insert(chunk.unwrap(), data.to_owned());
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

    pub fn map_controls(&self, children: &mut [Module]) -> Result<usize> {
        let [volume, target, mode, bpm, speed, knobs @ ..] = self.controls.as_slice() else {
            return Err(invalid("Incomplete MetaModule controls"));
        };
        if *volume > 1024
            || *mode != 0
            || !(32..=512).contains(bpm)
            || !(1..=32).contains(speed)
            || *target == 0
            || *target as usize >= children.len()
        {
            return Err(invalid("Unsupported MetaModule clock, mode or target"));
        }
        let count = self.chunk(2)?;
        let map = self.chunk(1)?;
        if count.len() != 8
            || number(&count[..4])? as usize != knobs.len()
            || map.len() != 384
            || knobs.len() > 96
        {
            return Err(invalid("Invalid MetaModule control map"));
        }
        for (bytes, &value) in map.as_chunks::<4>().0.iter().zip(knobs) {
            let [a, b, c, d] = *bytes;
            let child = u16::from_le_bytes([a, b]) as usize;
            let index = u16::from_le_bytes([c, d]) as usize;
            *children
                .get_mut(child)
                .and_then(|m| m.controls.get_mut(index))
                .ok_or_else(|| invalid("Missing mapped control"))? = value;
        }
        Ok(*target as usize)
    }
}

// Control edges also impose an evaluation order. Walk disconnected components
// as well, so a dormant feedback cycle cannot slip through the reader.
pub(crate) fn sort(modules: &[Module]) -> Result<Vec<usize>> {
    fn visit(
        slot: usize,
        modules: &[Module],
        states: &mut [u8],
        order: &mut Vec<usize>,
    ) -> Result<()> {
        if slot >= modules.len() || modules[slot].kind.is_empty() {
            return Err(invalid("Link to absent SunVox module"));
        }
        match states[slot] {
            1 => return Err(invalid("SunVox feedback cycle unsupported")),
            2 => return Ok(()),
            _ => states[slot] = 1,
        }
        for &source in &modules[slot].inputs {
            visit(source, modules, states, order)?;
        }
        states[slot] = 2;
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
