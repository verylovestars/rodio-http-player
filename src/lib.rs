//! HTTP audio streaming playback on top of `rodio`.
//!
//! [`RodioEngine`] implements [`AudioEngine`]. With the `test-support` feature,
//! [`FakeEngine`] records calls without opening an output device.

mod net;
mod port;
mod rodio_engine;

pub use port::{AudioEngine, AudioEvent, AudioFault, EndReason, PlayRequest};
pub use rodio_engine::RodioEngine;

#[cfg(feature = "test-support")]
mod fake;
#[cfg(feature = "test-support")]
pub use fake::{Call, FakeEngine};
