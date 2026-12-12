#![cfg(not(target_family = "wasm"))]

use sunvox_rs::{Error, Player};

// A one-track project with a single note routed straight to Output.
fn project(instrument: &[u8], lines: u32) -> Vec<u8> {
    let mut bytes = b"SVOX\0\0\0\0".to_vec();
    let mut block = |name: &[u8; 4], data: &[u8]| {
        bytes.extend(name);
        bytes.extend((data.len() as u32).to_le_bytes());
        bytes.extend(data);
    };
    block(b"VERS", &0x01090602_u32.to_le_bytes());
    block(b"BPM ", &125_u32.to_le_bytes());
    block(b"SPED", &6_u32.to_le_bytes());
    block(b"GVOL", &256_u32.to_le_bytes());
    let mut notes = vec![0; lines as usize * 8];
    notes[..4].copy_from_slice(&[49, 129, 2, 0]);
    block(b"PDTA", &notes);
    block(b"PCHN", &1_u32.to_le_bytes());
    block(b"PLIN", &lines.to_le_bytes());
    block(b"PICO", &[0; 32]);
    block(b"PEND", &[]);
    block(b"SFFF", &0x43_u32.to_le_bytes());
    block(b"SLNK", &1_u32.to_le_bytes());
    block(b"SEND", &[]);
    block(b"SFFF", &0x49_u32.to_le_bytes());
    block(b"STYP", instrument);
    block(b"SLNK", &[]);
    block(b"SEND", &[]);
    bytes
}

#[test]
fn plays_different_projects_and_releases_the_engine() {
    for (module, lines) in [(b"FM\0".as_slice(), 4), (b"Kicker\0", 8)] {
        let bytes = project(module, lines);
        // SAFETY: these are complete test projects constructed above.
        let open = |rate| unsafe { Player::from_bytes(&bytes, rate) };
        assert_eq!(open(0).unwrap_err(), Error::InvalidSampleRate);
        assert_eq!(open(192_001).unwrap_err(), Error::InvalidSampleRate);
        let mut player = open(48_000).unwrap();
        assert_eq!(open(44_100).unwrap_err(), Error::PlayerInUse);
        drop(bytes);
        assert_eq!(player.length_frames(), lines * 5760);
        assert!(!player.is_finished());
        player.set_looping(false);
        let mut output = vec![[f32::NAN; 2]; player.length_frames() as usize + 101];
        player.render(&mut []);
        player.render(&mut output);
        assert!(output.iter().flatten().all(|s| s.is_finite()));
        assert!(output.iter().flatten().any(|s| s.abs() > 0.01));
        assert!(player.is_finished());
        player.set_looping(true);
        player.restart();
        player.render(&mut output);
        assert!(!player.is_finished());
    }
}
