#![cfg(not(target_family = "wasm"))]
#![doc = include_str!("../README.md")]

use std::sync::atomic::{AtomicBool, Ordering};

static ACTIVE: AtomicBool = AtomicBool::new(false);
const PROJECT: &[u8] = include_bytes!("../assets/ganymede.sunvox");

unsafe extern "C" {
    fn sx_open(data: *mut u8, bytes: usize, rate: i32) -> u32;
    fn sx_render(output: *mut f32, frames: i32);
    fn sx_close();
}

/// One looping player. SunDog owns global tables, so only one player can be
/// active in the process. Drop it before loading another sample rate.
pub struct Player {
    length: u32,
}

impl Player {
    /// Load the bundled project at the output device's sample rate, in Hz.
    pub fn ganymede(sample_rate: u32) -> Result<Self, &'static str> {
        if !(44_100..=192_000).contains(&sample_rate) {
            return Err("supported sample rates are 44100 through 192000 Hz");
        }
        if ACTIVE.swap(true, Ordering::Acquire) {
            return Err("another SunVox player is already active");
        }
        let mut player = Self { length: 0 };
        // The loader consumes the in-memory file synchronously. Only expose
        // our known project to the reduced set of native module handlers.
        let mut file = PROJECT.to_vec();
        // SAFETY: we own the exclusive engine lease and the entire writable buffer.
        player.length = unsafe { sx_open(file.as_mut_ptr(), file.len(), sample_rate as i32) };
        if player.length == 0 {
            return Err("could not start Ganymede");
        }
        Ok(player)
    }

    /// Nominal length of one pass through the project, in stereo frames.
    pub fn length_frames(&self) -> u32 {
        self.length
    }

    /// Fill a device buffer with interleaved left/right audio, looping at the
    /// project's restart position. Stop pulling frames to pause playback.
    /// Samples preserve the project's gain and may exceed ±1.0.
    pub fn render(&mut self, frames: &mut [[f32; 2]]) {
        for block in frames.chunks_mut(1024) {
            // SAFETY: the lease is unique, arrays are contiguous, and each
            // native call writes two floats per frame into this block.
            unsafe { sx_render(block.as_mut_ptr().cast(), block.len() as i32) };
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // SAFETY: no other owner can use the native state until we release it.
        unsafe { sx_close() };
        ACTIVE.store(false, Ordering::Release);
    }
}
