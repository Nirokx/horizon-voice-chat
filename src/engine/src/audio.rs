//! The sound card: the microphone feeds 48 kHz mono samples to the mic
//! thread, the speakers pull from the mixer.
//!
//! On Windows and macOS this goes through cpal. On Linux and the BSDs it talks to ALSA
//! (libasound) directly, loaded at run time: the game already links its own copy of
//! the `alsa-sys` crate there, and Horizon won't build a mod that brings a second one.
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use crate::opus::SAMPLE_RATE;

#[cfg(not(any(target_os = "linux", target_os = "dragonfly", target_os = "freebsd", target_os = "netbsd")))]
#[path = "audio/cpal_card.rs"]
mod card;
#[cfg(any(target_os = "linux", target_os = "dragonfly", target_os = "freebsd", target_os = "netbsd"))]
#[path = "audio/alsa_card.rs"]
mod card;

pub use card::{AudioIo, names};

/// Microphone samples waiting for the mic thread; a second at most.
#[derive(Default)]
pub struct MicQueue {
    pub samples: Mutex<VecDeque<f32>>,
    pub ready: Condvar,
}

impl MicQueue {
    pub fn push(&self, samples: &[f32]) {
        let mut q = self.samples.lock().unwrap();
        q.extend(samples);
        let excess = q.len().saturating_sub(SAMPLE_RATE as usize);
        q.drain(..excess);
        drop(q);
        self.ready.notify_one();
    }
}

/// The microphone and speakers the player picked by name ([input, output]); None is the
/// system default. Read each time the devices open.
pub static CHOSEN: Mutex<[Option<String>; 2]> = Mutex::new([None, None]);

/// What opened, for the HUD and `/vc status`.
#[derive(Clone, Debug)]
pub struct Devices {
    pub input: Result<String, String>,
    pub output: Result<String, String>,
}

impl Default for Devices {
    fn default() -> Self {
        Self { input: Err("not open".into()), output: Err("not open".into()) }
    }
}

