use super::Project;
use std::io::{self, Result};
fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Unsupported SunVox project. Use one mono pattern and default FM or Kicker directly connected to Output.",
    )
}
struct Input<'a>(&'a [u8]);
impl<'a> Input<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (data, rest) = self.0.split_at_checked(n).ok_or_else(invalid)?;
        self.0 = rest;
        Ok(data)
    }
    fn block(&mut self, name: [u8; 4]) -> Result<&'a [u8]> {
        if self.take(4)? != name {
            return Err(invalid());
        }
        let len = u32::from_le_bytes(self.take(4)?.try_into().map_err(|_| invalid())?);
        self.take(usize::try_from(len).map_err(|_| invalid())?)
    }
    fn number(&mut self, name: [u8; 4]) -> Result<usize> {
        let bytes = self.block(name)?.try_into().map_err(|_| invalid())?;
        usize::try_from(u32::from_le_bytes(bytes)).map_err(|_| invalid())
    }
    fn check(&mut self, name: [u8; 4], expected: &[u8]) -> Result<()> {
        if self.block(name)? != expected {
            return Err(invalid());
        }
        Ok(())
    }
    fn instrument(&mut self) -> Result<&'static [u8]> {
        self.check(*b"PEND", b"")?;
        self.check(*b"SFFF", &0x43u32.to_le_bytes())?;
        self.check(*b"SLNK", &1u32.to_le_bytes())?;
        self.check(*b"SEND", b"")?;
        self.check(*b"SFFF", &0x49u32.to_le_bytes())?;
        let samples: &[u8] = match self.block(*b"STYP")? {
            b"FM\0" => include_bytes!("../assets/fm.f32"),
            b"Kicker\0" => include_bytes!("../assets/kicker.f32"),
            _ => return Err(invalid()),
        };
        self.check(*b"SLNK", b"")?;
        self.check(*b"SEND", b"")?;
        if !self.0.is_empty() {
            return Err(invalid());
        }
        Ok(samples)
    }
}
pub fn read(bytes: &[u8]) -> Result<Project> {
    if bytes.len() > 64 * 1024 {
        return Err(invalid());
    }
    let mut input = Input(bytes.strip_prefix(b"SVOX\0\0\0\0").ok_or_else(invalid)?);
    input.number(*b"VERS")?;
    let bpm = input.number(*b"BPM ")?;
    let speed = input.number(*b"SPED")?;
    if !(32..=512).contains(&bpm) || !(1..=32).contains(&speed) {
        return Err(invalid());
    }
    input.check(*b"GVOL", &256u32.to_le_bytes())?;
    let data = input.block(*b"PDTA")?;
    input.check(*b"PCHN", &1u32.to_le_bytes())?;
    let lines = input.number(*b"PLIN")?;
    if !(1..=1024).contains(&lines) || lines.checked_mul(8) != Some(data.len()) {
        return Err(invalid());
    }
    let notes = data.as_chunks::<8>().0;
    if !notes.iter().copied().all(supported) {
        return Err(invalid());
    }
    input.block(*b"PICO")?;
    let frames_per_line = 120_000_usize
        .checked_mul(speed)
        .and_then(|n| n.checked_div(bpm))
        .ok_or_else(invalid)?;
    let samples = input.instrument()?;
    let (channels, trailing) = samples.as_chunks::<4>();
    let (samples, unpaired) = channels.as_chunks::<2>();
    if !trailing.is_empty() || !unpaired.is_empty() {
        return Err(invalid());
    }
    Ok(Project {
        notes: notes.into(),
        samples,
        frames: lines.checked_mul(frames_per_line).ok_or_else(invalid)?,
        frames_per_line,
    })
}
const fn supported(event: [u8; 8]) -> bool {
    matches!(
        event,
        [1..=120, 0..=129, 2, 0, 0, 0, 0, 0] | [0 | 128, 0, 0, 0, 0, 0, 0, 0]
    )
}
