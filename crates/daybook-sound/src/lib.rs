//! The microphone and the loudspeakers behind one small interface. Linux uses GStreamer, as Earwitness does; macOS uses
//! Core Audio through cpal.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod queue;
#[cfg(any(test, target_os = "macos"))]
mod rate;

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(target_os = "macos")]
use macos as system;

/// Of the microphone.
pub const HEARD_RATE: usize = 16_000;
/// Of what is played.
pub const SPOKEN_RATE: usize = 24_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Use {
    pub microphone: bool,
    pub loudspeaker: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// About 20 ms from the microphone, one channel.
    Sound(Vec<i16>),
    /// Everything given to [`Sound::play`] was played or dropped.
    Quiet,
    Failed(String),
}

/// Open devices. They are closed when it is dropped.
pub struct Sound(system::Devices);

impl Sound {
    pub fn open(what: Use, on: impl Fn(Event) + Send + Sync + 'static) -> Result<Self, String> {
        system::Devices::open(what, std::sync::Arc::new(on)).map(Self)
    }

    /// Say this after what is already waiting.
    pub fn play(&self, sound: Vec<i16>) {
        self.0.play(sound);
    }

    /// Be silent at once.
    pub fn hush(&self) {
        self.0.hush();
    }

    /// Whether our own voice is taken out of what the microphone hears. Without it the user cannot interrupt, because
    /// the app would hear itself.
    pub fn cancels_echo(&self) -> bool {
        self.0.cancels_echo()
    }
}
