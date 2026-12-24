use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

use crate::port::{AudioEngine, AudioEvent, AudioFault, PlayRequest};

/// A call recorded by [`FakeEngine`].
#[derive(Debug, Clone, PartialEq)]
pub enum Call {
    Play(PlayRequest),
    Pause,
    Resume,
    Stop,
    Seek(Duration),
    Volume(f32),
}

#[derive(Debug, Default)]
struct State {
    calls: Vec<Call>,
    events: VecDeque<AudioEvent>,
    position: Duration,
    play_fails_with: Option<AudioFault>,
    seek_fails_with: Option<AudioFault>,
}

/// A silent engine that records calls, for tests.
#[derive(Debug, Default)]
pub struct FakeEngine {
    state: Mutex<State>,
}

impl FakeEngine {
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("the fake engine lock is held")
    }

    pub fn calls(&self) -> Vec<Call> {
        self.state().calls.clone()
    }

    pub fn last_play(&self) -> Option<PlayRequest> {
        self.state().calls.iter().rev().find_map(|call| match call {
            Call::Play(request) => Some(request.clone()),
            _ => None,
        })
    }

    pub fn set_position(&self, position: Duration) {
        self.state().position = position;
    }

    pub fn emit(&self, event: AudioEvent) {
        self.state().events.push_back(event);
    }

    /// Make the next `play` fail.
    pub fn fail_next_play(&self, fault: AudioFault) {
        self.state().play_fails_with = Some(fault);
    }

    /// Make every `seek` fail.
    pub fn fail_seeks(&self, fault: AudioFault) {
        self.state().seek_fails_with = Some(fault);
    }
}

impl AudioEngine for FakeEngine {
    fn play(&self, request: PlayRequest) -> Result<(), AudioFault> {
        let mut state = self.state();
        state.calls.push(Call::Play(request));
        state.position = Duration::ZERO;

        match state.play_fails_with.take() {
            Some(fault) => Err(fault),
            None => Ok(()),
        }
    }

    fn pause(&self) {
        self.state().calls.push(Call::Pause);
    }

    fn resume(&self) {
        self.state().calls.push(Call::Resume);
    }

    fn stop(&self) {
        let mut state = self.state();
        state.calls.push(Call::Stop);
        state.position = Duration::ZERO;
    }

    fn seek(&self, position: Duration) -> Result<(), AudioFault> {
        let mut state = self.state();
        state.calls.push(Call::Seek(position));

        match state.seek_fails_with {
            Some(fault) => Err(fault),
            None => {
                state.position = position;
                Ok(())
            }
        }
    }

    fn set_volume(&self, level: f32) {
        self.state().calls.push(Call::Volume(level));
    }

    fn position(&self) -> Duration {
        self.state().position
    }

    fn poll_event(&self) -> Option<AudioEvent> {
        self.state().events.pop_front()
    }
}
