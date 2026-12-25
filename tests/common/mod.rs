// A one-track project with a single note routed straight to Output.
pub fn project(instrument: &[u8], lines: u16) -> Result<Vec<u8>, std::num::TryFromIntError> {
    let mut bytes = b"SVOX\0\0\0\0".to_vec();
    let mut block = |name: [u8; 4], data: &[u8]| -> Result<(), std::num::TryFromIntError> {
        bytes.extend(name);
        bytes.extend(u32::try_from(data.len())?.to_le_bytes());
        bytes.extend(data);
        Ok(())
    };
    block(*b"VERS", &0x0109_0602_u32.to_le_bytes())?;
    block(*b"BPM ", &125_u32.to_le_bytes())?;
    block(*b"SPED", &6_u32.to_le_bytes())?;
    block(*b"GVOL", &256_u32.to_le_bytes())?;
    let mut notes = vec![[0; 8]; usize::from(lines)];
    if let Some(first) = notes.first_mut() {
        *first = [49, 129, 2, 0, 0, 0, 0, 0];
    }
    block(*b"PDTA", notes.as_flattened())?;
    block(*b"PCHN", &1_u32.to_le_bytes())?;
    block(*b"PLIN", &u32::from(lines).to_le_bytes())?;
    block(*b"PICO", &[0; 32])?;
    block(*b"PEND", &[])?;
    block(*b"SFFF", &0x43_u32.to_le_bytes())?;
    block(*b"SLNK", &1_u32.to_le_bytes())?;
    block(*b"SEND", &[])?;
    block(*b"SFFF", &0x49_u32.to_le_bytes())?;
    block(*b"STYP", instrument)?;
    block(*b"SLNK", &[])?;
    block(*b"SEND", &[])?;
    Ok(bytes)
}
