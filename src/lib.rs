#![cfg(not(target_family = "wasm"))]
#![doc = include_str!("../README.md")]

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

static ACTIVE: AtomicBool = AtomicBool::new(false);

unsafe extern "C" {
    fn sx_open(data: *mut u8, bytes: usize, rate: i32) -> u32;
    fn sx_render(output: *mut f32, frames: i32);
    fn sx_set_looping(enabled: bool);
    fn sx_restart();
    fn sx_finished() -> bool;
    fn sx_close();
}

/// Reasons a project could not be opened.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidSampleRate,
    InvalidProject,
    PlayerInUse,
    LoadFailed,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidSampleRate => "supported sample rates are 44100 through 192000 Hz",
            Self::InvalidProject => "invalid or incomplete SunVox project",
            Self::PlayerInUse => "another SunVox player is active",
            Self::LoadFailed => "the engine could not load a playable project",
        })
    }
}

impl std::error::Error for Error {}

// Catch wrong formats and truncated blocks before starting the engine.
// This checks the container only. Module data is parsed by SunVox.
fn check_container(project: &[u8]) -> Result<(), Error> {
    let mut blocks = project
        .strip_prefix(b"SVOX\0\0\0\0")
        .ok_or(Error::InvalidProject)?;
    let mut has_version = false;
    let mut has_module = false;
    while !blocks.is_empty() {
        let (tag, rest) = blocks
            .split_first_chunk::<4>()
            .ok_or(Error::InvalidProject)?;
        let (length, rest) = rest.split_first_chunk().ok_or(Error::InvalidProject)?;
        let size =
            usize::try_from(u32::from_le_bytes(*length)).map_err(|_| Error::InvalidProject)?;
        blocks = rest.get(size..).ok_or(Error::InvalidProject)?;
        match tag {
            b"VERS" if size == 4 => has_version = true,
            b"SEND" if size == 0 => has_module = true,
            _ => {}
        }
    }
    if !has_version || !has_module {
        return Err(Error::InvalidProject);
    }
    Ok(())
}

/// A stereo player. `SunDog` uses global state, so only one player can be
/// active in a process. Drop it to release the engine.
#[derive(Debug)]
pub struct Player {
    length: u32,
}

impl Player {
    /// Start a project at the output sample rate in Hz. Playback loops by
    /// default. The input buffer can be dropped immediately after this call.
    ///
    /// # Errors
    ///
    /// Returns an error for an unsupported rate, invalid container, busy
    /// engine or a project the engine cannot load.
    ///
    /// # Safety
    ///
    /// Supply a trusted, well-formed `SunVox` project. The native engine assumes
    /// valid pattern and module data. Malformed input can violate its memory
    /// safety assumptions even if the outer container passes validation.
    pub unsafe fn from_bytes(project: &[u8], sample_rate: u32) -> Result<Self, Error> {
        if !(44_100..=192_000).contains(&sample_rate) {
            return Err(Error::InvalidSampleRate);
        }
        let rate = i32::try_from(sample_rate).map_err(|_| Error::InvalidSampleRate)?;
        check_container(project)?;
        if ACTIVE.swap(true, Ordering::Acquire) {
            return Err(Error::PlayerInUse);
        }
        let mut player = Self { length: 0 };
        let mut file = project.to_vec();
        // SAFETY: the caller guarantees a valid project. We own the engine
        // lease and writable buffer for the duration of the synchronous load.
        player.length = unsafe { sx_open(file.as_mut_ptr(), file.len(), rate) };
        if player.length == 0 {
            return Err(Error::LoadFailed);
        }
        Ok(player)
    }

    /// Nominal length of one pass through the project, in stereo frames.
    #[must_use]
    pub const fn length_frames(&self) -> u32 {
        self.length
    }

    /// Choose whether to loop at the project's restart position.
    pub fn set_looping(&mut self, enabled: bool) {
        // SAFETY: the player has exclusive access to the initialized engine.
        unsafe { sx_set_looping(enabled) }
    }

    /// Resume playback from line zero.
    pub fn restart(&mut self) {
        // SAFETY: the player has exclusive access to the initialized engine.
        unsafe { sx_restart() }
    }

    /// Whether the sequencer has stopped. Effects can still ring out.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        // SAFETY: shared access only reads the single-threaded engine.
        unsafe { sx_finished() }
    }

    /// Fill a buffer with left/right frames. Stop pulling frames to pause.
    /// Samples preserve the project's gain and may exceed ±1.0.
    pub fn render(&mut self, frames: &mut [[f32; 2]]) {
        for block in frames.chunks_mut(1024) {
            #[allow(
                clippy::as_conversions,
                clippy::cast_possible_truncation,
                clippy::cast_possible_wrap,
                reason = "chunks_mut limits the native frame count to 1024, well within i32"
            )]
            let count = block.len() as i32;
            // SAFETY: the lease is unique, arrays are contiguous, and each
            // native call writes two floats per frame into this block.
            unsafe { sx_render(block.as_mut_ptr().cast(), count) };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_incomplete_or_foreign_containers() {
        for bytes in [
            &b"not a project"[..],
            b"SVOX\0\0\0\0",
            b"SVOX\0\0\0\0VERS\x04\0\0\0\x01",
            b"SVOX\0\0\0\0VERS\x04\0\0\0\x01\0\0\0SEND\0\0\0\0x",
        ] {
            assert_eq!(check_container(bytes), Err(Error::InvalidProject));
        }
    }
}
