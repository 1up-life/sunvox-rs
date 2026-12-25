#[path = "../tests/common/mod.rs"]
mod common;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for (name, instrument) in [
        ("fm", b"FM\0".as_slice()),
        ("kicker", b"Kicker\0".as_slice()),
    ] {
        let bytes = common::project(instrument, 32)?;
        // SAFETY: this project was constructed here from fixed, trusted test values.
        let mut player = unsafe { sunvox_rs::Player::from_bytes(&bytes, 48_000)? };
        player.set_looping(false);
        let mut frames = vec![[0.; 2]; usize::try_from(player.length_frames())?];
        player.render(&mut frames);
        let pcm: Vec<_> = frames
            .into_iter()
            .flatten()
            .flat_map(f32::to_le_bytes)
            .collect();
        let dir = "portable/assets";
        std::fs::write(format!("{dir}/{name}.f32"), pcm)?;
        std::fs::write(format!("{dir}/{name}.sunvox"), bytes)?;
    }
    Ok(())
}
