# sunvox-rs

The [standalone Rust crate](rust/README.md) plays Ganymede and the default FM and Kicker projects on native targets and WebAssembly. Matsuba uses this crate through a sibling path. See its compatibility notes before importing other projects.

## Legacy native player and reference engine

Render `SunVox` projects as stereo audio in Rust. The crate builds the native [SunVox engine](https://warmplace.ru/soft/sunvox/sunvox_lib.php) from source. You supply the project bytes, sample rate and output buffers. No separate `SunVox` installation or audio device is required.

## Use in a Rust project

```sh
cargo add sunvox-rs --git https://github.com/1up-life/sunvox-rs.git --tag v0.1.0
```

Use **trusted projects only**. The loader checks the file signature and outer block sizes. The native engine assumes valid patterns, samples and module data, so loading a project requires an unsafe call. Do not pass untrusted uploads to it.

```rust,no_run
use sunvox_rs::Player;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let project = std::fs::read("my-project.sunvox")?;
    // SAFETY: this is a known-good project exported from SunVox.
    let mut player = unsafe { Player::from_bytes(&project, 48_000)? };
    player.set_looping(false);

    let mut frames = [[0.0_f32; 2]; 512];
    while !player.is_finished() {
        player.render(&mut frames);
        // Send these left/right frames to your mixer.
    }
    Ok(())
}
```

Playback starts at line zero and loops by default. Call `restart()` to return to the beginning. Stop requesting frames to pause. `length_frames()` gives the nominal length of one pass. Effects may ring out after the sequencer stops. The mix preserves project gain, so allow headroom for samples above 1.0.

## Listen

From the repository root, run the example with a trusted project or omit the path to hear [Ganymede by congusbongus](https://opengameart.org/content/ganymede) ([CC0](https://creativecommons.org/publicdomain/zero/1.0/)). Press Enter to stop. The demo song is used only by the example and reference test.

```sh
cargo run --locked --example play -- my-project.sunvox
cargo run --locked --example play
```

## Build and scope

- A C and C++17 toolchain builds the engine. The listening example uses CPAL. On Debian or Ubuntu, install `pkg-config` and `libasound2-dev` to build the example and tests.
- The native player accepts 44,100 through 192,000 Hz. `SunDog` uses process-wide state, so drop the current player before opening another. WebAssembly builds omit the player.
- The engine includes the `SunVox` 2.1.4d module registry, `MetaModules` and the Tremor Vorbis decoder. This playback build disables hardware input and GPIO access, recording, editing, external file access, MIDI and other tracker importers.

## Verification

`cargo test --locked` checks generated FM and Kicker projects, stopping, restarting, looping and a complete pass through the demo. The reference test compares timing at 44.1 and 48 kHz and stereo levels at several points. Some synths randomize their voices between plays.

To reproduce the reference, use the stock SDK with stereo output and `SV_INIT_FLAG_OFFLINE | SV_INIT_FLAG_AUDIO_FLOAT32 | SV_INIT_FLAG_ONE_THREAD`. Load the demo at 48 kHz, disable autostop, play from the beginning and call `sv_audio_callback` in 1,024-frame blocks. The test measures the RMS of each channel and of changes between consecutive samples over one-second windows, before device gain.

## License and credits

The Rust crate and integration code use the [MIT License](https://github.com/1up-life/sunvox-rs/blob/main/LICENSE). The bundled sources retain their original notices. To reproduce them from the official `SunVox` Library 2.1.4d SDK archive, run `python3 vendor.py /path/to/sunvox_lib-2.1.4d.zip`. The script verifies the archive SHA-256 before extracting and adapting the sources.

Powered by `SunVox` (modular synth & tracker)

Copyright (c) 2008 - 2026, Alexander Zolotov <nightradio@gmail.com>, WarmPlace.ru

Include the [SunVox license](https://github.com/1up-life/sunvox-rs/blob/main/vendor/lib_sunvox/LICENSE), [SunDog license](https://github.com/1up-life/sunvox-rs/blob/main/vendor/lib_sundog/docs/license/sundog.txt), [region code notices](https://github.com/1up-life/sunvox-rs/blob/main/vendor/lib_sundog/docs/license/devrgn.txt), [Tremor license](https://github.com/1up-life/sunvox-rs/blob/main/vendor/lib_vorbis/tremor/COPYING) and [all SDK notice files](https://github.com/1up-life/sunvox-rs/tree/main/vendor/sunvox_lib/docs/license/) with distributions.

## Rust lint checks

Run `bash scripts/preflight.sh rust-lint` with Rust 1.99.0 and Clippy installed via rustup. The checks cover the native and pure Rust crates, plus the portable crate when present.
The checks cover the workspace, all targets and all features. Compiler warnings,
Clippy warnings, pedantic findings and 13 selected restrictions block preflight.
Nursery suggestions are reported separately and may remain open.

Keep the four exceptions in `clippy.toml` limited to tests. Preserve behavior
when fixing findings. If a lint misses a proven invariant, scope the exception
to that lint and the smallest relevant item, and document the reason in code.
Blanket suppressions are prohibited.
