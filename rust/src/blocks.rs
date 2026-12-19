//! Bounded SunVox block framing. Payloads borrow the caller's input.
use std::io::{Error, ErrorKind, Result};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Block<'a> {
    pub tag: [u8; 4],
    pub data: &'a [u8],
}

pub(crate) fn invalid(reason: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidData, reason.into())
}

pub(crate) fn number(data: &[u8]) -> Result<i32> {
    Ok(i32::from_le_bytes(
        data.try_into()
            .map_err(|_| invalid("Expected a four-byte integer"))?,
    ))
}

pub(crate) fn text(data: &[u8]) -> Result<String> {
    if data.len() > 1024 {
        return Err(invalid("SunVox string too long"));
    }
    let value = data.split(|&b| b == 0).next().unwrap_or_default();
    std::str::from_utf8(value)
        .map(str::to_owned)
        .map_err(|_| invalid("Invalid SunVox string"))
}

pub(crate) struct File<'a> {
    pub bpm: u32,
    pub speed: u32,
    pub volume: i32,
    pub title: String,
    pub supertracks: bool,
    pub patterns: Vec<Vec<Block<'a>>>,
    pub modules: Vec<Vec<Block<'a>>>,
}

#[derive(Default)]
pub(crate) struct Budget {
    bytes: usize,
    blocks: usize,
    modules: usize,
    large: usize,
}

impl Budget {
    pub fn read<'a>(&mut self, bytes: &'a [u8], depth: usize) -> Result<File<'a>> {
        if depth > 4 || bytes.len() > (4 << 20) - self.bytes {
            return Err(invalid("Excessive SunVox nesting or project size"));
        }
        self.bytes += bytes.len();
        let mut input = bytes
            .strip_prefix(b"SVOX\0\0\0\0")
            .ok_or_else(|| invalid("Expected a SunVox project"))?;
        let mut file = File {
            bpm: 0,
            speed: 0,
            volume: 256,
            title: String::new(),
            supertracks: false,
            patterns: vec![],
            modules: vec![],
        };
        let mut version = None;
        let mut pattern = Vec::new();
        let mut module = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        while !input.is_empty() {
            self.blocks += 1;
            if self.blocks > 65536 {
                return Err(invalid("Too many SunVox blocks"));
            }
            let (header, tail) = input
                .split_at_checked(8)
                .ok_or_else(|| invalid("Truncated block header"))?;
            let tag = <[u8; 4]>::try_from(&header[..4]).unwrap();
            let size = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
            let (data, rest) = tail.split_at_checked(size).ok_or_else(|| {
                invalid(format!(
                    "Truncated {:?} block",
                    String::from_utf8_lossy(&tag)
                ))
            })?;
            input = rest;
            let block = Block { tag, data };
            match &tag {
                b"PEND" => {
                    if !data.is_empty()
                        || file.patterns.len() >= 4096
                        || depth != 0
                        || !file.modules.is_empty()
                        || !module.is_empty()
                    {
                        return Err(invalid("Unexpected pattern or too many placements"));
                    }
                    file.patterns.push(std::mem::take(&mut pattern));
                }
                b"SEND" => {
                    self.modules += 1;
                    if !data.is_empty() || self.modules > 96 || !pattern.is_empty() {
                        return Err(invalid("Unexpected module end or too many modules"));
                    }
                    file.modules.push(std::mem::take(&mut module));
                }
                b"PDTA" | b"PPAR" | b"PXXX" | b"PYYY" | b"PFFF" | b"PFLG" | b"PCHN" | b"PLIN"
                | b"PICO" | b"PYSZ" | b"PFGC" | b"PBGC" | b"PNME" => {
                    if pattern.len() >= 32 {
                        return Err(invalid("Excessive pattern fields"));
                    }
                    pattern.push(block);
                }
                b"SFFF" | b"STYP" | b"SNAM" | b"SFIN" | b"SREL" | b"SXXX" | b"SYYY" | b"SZZZ"
                | b"SSCL" | b"SVPR" | b"SCOL" | b"SMII" | b"SMIC" | b"SMIB" | b"SMIP" | b"SLNK"
                | b"SLnK" | b"CVAL" | b"CMID" | b"CHNK" | b"CHNM" | b"CHDT" | b"CHFF" | b"CHFR" => {
                    if module.len() >= 1024 {
                        return Err(invalid("Excessive module fields"));
                    }
                    module.push(block);
                }
                _ => {
                    if !seen.insert(tag)
                        || !pattern.is_empty()
                        || !module.is_empty()
                        || !file.modules.is_empty()
                    {
                        return Err(invalid("Duplicate or misplaced project header"));
                    }
                    match &tag {
                        b"VERS" => version = Some(number(data)?),
                        b"BPM " => file.bpm = number(data)? as u32,
                        b"SPED" => file.speed = number(data)? as u32,
                        b"GVOL" => file.volume = number(data)?,
                        b"NAME" => file.title = text(data)?,
                        b"FLGS" => file.supertracks = number(data)? & 1 != 0,
                        b"REPS" if number(data)? == 0 => {}
                        b"BVER" | b"SFGS" | b"TGRD" | b"TGD2" | b"MSCL" | b"MZOO" | b"MXOF"
                        | b"MYOF" | b"LMSK" | b"CURL" | b"TIME" | b"SELS" | b"LGEN" | b"PATN"
                        | b"PATT" | b"PATL" => {
                            number(data)?;
                        }
                        _ => {
                            return Err(invalid(format!(
                                "Unsupported SunVox block {:?}",
                                String::from_utf8_lossy(&tag)
                            )));
                        }
                    }
                }
            }
        }
        if !pattern.is_empty()
            || !module.is_empty()
            || file.modules.is_empty()
            || (depth == 0 && file.patterns.is_empty())
        {
            return Err(invalid("Incomplete project, pattern or module"));
        }
        if !matches!(version, Some(0x01090602 | 0x02000005)) {
            return Err(invalid("Unsupported SunVox version"));
        }
        if !(32..=512).contains(&file.bpm)
            || !(1..=32).contains(&file.speed)
            || !(0..=1024).contains(&file.volume)
        {
            return Err(invalid("Unsupported project clock or volume"));
        }
        Ok(file)
    }
}

impl Budget {
    // Delay lines and spectra dominate memory usage at high sample rates.
    pub fn reserve(&mut self, kind: &str) -> Result<()> {
        self.large += match kind {
            "Echo" => 4,
            "Reverb" | "SpectraVoice" => 2,
            "Vibrato" => 1,
            _ => 0,
        };
        if self.large > 32 {
            return Err(invalid("Excessive delay and spectral storage"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn budgets_are_cumulative_across_children() {
        let bytes = include_bytes!("../../examples/ganymede.sunvox");
        let mut budget = Budget::default();
        assert!(budget.read(bytes, 5).is_err());
        for _ in 0..8 {
            budget.reserve("Echo").unwrap();
        }
        assert!(budget.reserve("Echo").is_err());
        let mut valid = Budget::default();
        assert!(valid.read(bytes, 0).is_ok());
    }
}
