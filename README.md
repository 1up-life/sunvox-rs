# sunvox-rs

Play [Ganymede by congusbongus](https://opengameart.org/content/ganymede) from the original 91,648-byte SunVox project (CC0). The engine synthesizes stereo audio on demand and loops at the project's restart point. No recording or installed SunVox library is needed.

## Listen

From the repository root, run the example and press Enter to stop.

```sh
cargo run --locked --example ganymede
```

A C++17 compiler builds the bundled SunVox sources. The example uses CPAL for audio output. On Debian or Ubuntu, install `pkg-config` and `libasound2-dev` to build the example and tests.

## Use in a Rust project

```sh
cargo add sunvox-rs
```

Pull stereo frames from the player at your mixer's sample rate.

```rust
let mut player = sunvox_rs::Player::ganymede(48_000).unwrap();
let mut frames = [[0.0_f32; 2]; 512];
player.render(&mut frames);
```

Supply the output rate in Hz (44,100 through 192,000). Each frame is a left/right pair. The mix can peak above 1.0, so leave headroom before converting to device samples. The example applies 0.75 gain. Pause by suspending calls to `render`. Drop the player to release SunDog's process-wide state before creating another one.

## Scope

The Rust API currently plays only the bundled project on native targets. WebAssembly builds omit the player. The C++ engine includes Ganymede's 17 module types, including the instruments inside its two MetaModules. It loads from memory with the editor, recording, MIDI and other tracker importers disabled. A new song needs its module graph checked and a reference playback test before exposing it.

## Verification

`cargo test --locked` renders through the first loop without opening an audio device. The test checks the length reported by SunVox 2.1.4d at 44.1 and 48 kHz, stereo separation, and per-channel levels and first differences at selected points. The synths randomize some voices between runs, so a whole-song PCM hash would vary.

To reproduce the reference, use the stock SDK with stereo output and `SV_INIT_FLAG_OFFLINE | SV_INIT_FLAG_AUDIO_FLOAT32 | SV_INIT_FLAG_ONE_THREAD`. Load [the project](https://github.com/1up-life/sunvox-rs/blob/main/assets/ganymede.sunvox) at 48 kHz, disable autostop, play from the beginning and call `sv_audio_callback` in 1,024-frame blocks. The test values are the RMS of each channel and of changes between consecutive samples over one-second windows, before device gain.

## License and credits

The Rust crate and integration code are available under the [MIT License](https://github.com/1up-life/sunvox-rs/blob/main/LICENSE). [Ganymede by congusbongus](https://opengameart.org/content/ganymede) is included under [CC0](https://creativecommons.org/publicdomain/zero/1.0/). The bundled engine sources retain their original copyright and license notices.

[SunVox Library 2.1.4d](https://warmplace.ru/soft/sunvox/sunvox_lib.php) supplies the engine. To rebuild the vendored subset from the original SDK archive, run `python3 vendor.py /path/to/sunvox_lib-2.1.4d.zip`. The script verifies the archive SHA-256 before copying and adapting the sources.

Powered by SunVox (modular synth & tracker)

Copyright (c) 2008 - 2026, Alexander Zolotov <nightradio@gmail.com>, WarmPlace.ru

Include the [SunVox license](https://github.com/1up-life/sunvox-rs/blob/main/vendor/lib_sunvox/LICENSE), [SunDog license](https://github.com/1up-life/sunvox-rs/blob/main/vendor/lib_sundog/docs/license/sundog.txt), [region code notices](https://github.com/1up-life/sunvox-rs/blob/main/vendor/lib_sundog/docs/license/devrgn.txt) and [all SDK notice files](https://github.com/1up-life/sunvox-rs/tree/main/vendor/sunvox_lib/docs/license/) with distributions.
