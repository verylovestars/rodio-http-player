use std::time::Duration;

/// What to play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayRequest {
    pub url: String,
    /// Stream length in bytes. Falls back to the response's `Content-Length`.
    /// Without it Symphonia cannot seek backward or compute an MP3's duration.
    pub byte_len: Option<u64>,
    /// Container hint for probing, such as `"mp3"`.
    pub mime_hint: Option<String>,
    /// Stop playback at this position.
    pub end_bound: Option<Duration>,
    /// Crossfade from the current source over this duration. `None` cuts.
    pub crossfade: Option<Duration>,
}

/// Why a track stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    FileEnd,
    /// [`PlayRequest::end_bound`] was reached.
    Bound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioEvent {
    EndOfTrack { reason: EndReason },
    Fault(AudioFault),
}

/// Audio pipeline failure. Carries no payload so stream URLs, which may contain
/// credentials, cannot leak into logs or UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AudioFault {
    #[error("no audio output device is available")]
    Output,
    #[error("the audio stream could not be read")]
    Stream,
    #[error("the audio stream could not be decoded")]
    Decode,
    #[error("the requested position could not be reached")]
    Seek,
}

/// An audio player. Every method returns immediately.
pub trait AudioEngine: Send + Sync + 'static {
    /// Replaces whatever is playing. Stream and decode failures arrive later
    /// through [`AudioEngine::poll_event`].
    fn play(&self, request: PlayRequest) -> Result<(), AudioFault>;

    fn pause(&self);
    fn resume(&self);

    fn stop(&self);

    fn seek(&self, position: Duration) -> Result<(), AudioFault>;

    /// Linear gain in `0.0..=1.0`.
    fn set_volume(&self, level: f32);

    /// Zero while nothing is loaded or a load is in flight.
    fn position(&self) -> Duration;

    fn poll_event(&self) -> Option<AudioEvent>;
}
