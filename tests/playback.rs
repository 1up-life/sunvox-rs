#![cfg(not(target_family = "wasm"))]

use sunvox_rs::{Error, Player};

mod common;

#[test]
fn plays_different_projects_and_releases_the_engine() {
    for (module, lines) in [(b"FM\0".as_slice(), 4), (b"Kicker\0", 8)] {
        let bytes = common::project(module, lines).unwrap();
        // SAFETY: these are complete test projects constructed above.
        let open = |rate| unsafe { Player::from_bytes(&bytes, rate) };
        assert_eq!(open(0).unwrap_err(), Error::InvalidSampleRate);
        assert_eq!(open(192_001).unwrap_err(), Error::InvalidSampleRate);
        let mut player = open(48_000).unwrap();
        assert_eq!(open(44_100).unwrap_err(), Error::PlayerInUse);
        drop(bytes);
        assert_eq!(
            player.length_frames(),
            u32::from(lines).checked_mul(5760).unwrap()
        );
        assert!(!player.is_finished());
        player.set_looping(false);
        let mut output = vec![
            [f32::NAN; 2];
            usize::try_from(player.length_frames())
                .unwrap()
                .checked_add(101)
                .unwrap()
        ];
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
