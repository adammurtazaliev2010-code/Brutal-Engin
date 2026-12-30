//! Sound effects and music (feature `audio`, built on `rodio`).
//!
//! ```ignore
//! let jump = Sound::new(include_bytes!("jump.wav"));
//! engine.audio.as_ref().unwrap().play(&jump, 1.0);
//! let music = engine.audio.as_ref().unwrap().play_music(&Sound::new(include_bytes!("theme.ogg")), 0.5);
//! ```
//! `Engine::audio` is `None` when no output device exists (e.g. a headless
//! server), so games keep running silently.

use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};
use std::io::Cursor;
use std::sync::Arc;

/// Encoded audio data (WAV/OGG/MP3/FLAC). Cheap to clone and share.
#[derive(Clone)]
pub struct Sound(Arc<[u8]>);

impl Sound {
    pub fn new(bytes: &[u8]) -> Self {
        Self(Arc::from(bytes))
    }
}

/// A playing, looping music track.
pub struct Music {
    sink: Sink,
}

impl Music {
    pub fn set_volume(&self, v: f32) {
        self.sink.set_volume(v);
    }
    pub fn pause(&self) {
        self.sink.pause();
    }
    pub fn resume(&self) {
        self.sink.play();
    }
    pub fn stop(&self) {
        self.sink.stop();
    }
}

/// Audio output device.
pub struct Audio {
    // The stream must stay alive for sound to play.
    _stream: OutputStream,
    handle: OutputStreamHandle,
}

impl Audio {
    /// Open the default output device. Returns `None` if there is none.
    pub fn new() -> Option<Self> {
        match OutputStream::try_default() {
            Ok((stream, handle)) => Some(Self { _stream: stream, handle }),
            Err(e) => {
                log::warn!("audio disabled: {e}");
                None
            }
        }
    }

    /// Fire-and-forget sound effect. `volume` is 1.0 for the original level.
    pub fn play(&self, sound: &Sound, volume: f32) {
        match Decoder::new(Cursor::new(sound.0.clone())) {
            Ok(src) => {
                if let Err(e) = self.handle.play_raw(src.convert_samples::<f32>().amplify(volume)) {
                    log::warn!("could not play sound: {e}");
                }
            }
            Err(e) => log::warn!("could not decode sound: {e}"),
        }
    }

    /// Start a looping music track.
    pub fn play_music(&self, sound: &Sound, volume: f32) -> Option<Music> {
        let src = Decoder::new_looped(Cursor::new(sound.0.clone())).map_err(|e| log::warn!("music: {e}")).ok()?;
        let sink = Sink::try_new(&self.handle).map_err(|e| log::warn!("music: {e}")).ok()?;
        sink.set_volume(volume);
        sink.append(src);
        Some(Music { sink })
    }
}
