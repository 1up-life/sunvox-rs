# Portable SunVox subset

The portable module accepts one mono pattern of up to 1024 lines, default FM or Kicker routed directly to Output, speed 1–32, BPM 32–512 and no pattern effects or embedded samples. It rejects unknown blocks, routing and event forms. A 64 KiB limit applies before parsing. The parser handles untrusted bytes entirely in safe Rust.

This is sample-based playback. The two 48 kHz stereo voices were recorded from the native sunvox-rs engine with the generated one-note test projects in assets. Run the portable_reference example in the sibling repository to regenerate them. Notes other than the reference C use pitch transposition, and sustained notes end when the 3.84-second sample ends. This subset does not reproduce arbitrary SunVox synthesis graphs. The full native engine still requires trusted inputs and one active instance. The portable sessions own independent playback state and run in browsers.

The tranxmit workspace carries the same portable crate source for reproducible builds until the sibling has a published revision.
