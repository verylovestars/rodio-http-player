use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rodio::source::Source;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player};

use crate::net;
use crate::port::{AudioEngine, AudioEvent, AudioFault, EndReason, PlayRequest};

const FADE_STEP: Duration = Duration::from_millis(20);

/// Two players on one mixer so a crossfade can run two sources at once.
struct Output {
    _sink: MixerDeviceSink,
    players: [Arc<Player>; 2],
    active: usize,
}

impl Output {
    fn active(&self) -> Arc<Player> {
        self.players[self.active].clone()
    }

    fn inactive(&self) -> Arc<Player> {
        self.players[1 - self.active].clone()
    }
}

/// Plays HTTP streams through `rodio`. The output device opens lazily on the
/// first [`AudioEngine::play`].
pub struct RodioEngine {
    output: Mutex<Option<Output>>,
    events: Arc<Mutex<VecDeque<AudioEvent>>>,
    /// Bumped by `play` and `stop`. Loader threads discard work from an older
    /// generation.
    generation: Arc<AtomicU64>,
    loading: Arc<AtomicBool>,
    volume: Arc<Mutex<f32>>,
    seeking: Arc<Mutex<Option<Duration>>>,
    /// Bumped to cancel a crossfade ramp in flight.
    fade: Arc<AtomicU64>,
    fading: Arc<AtomicBool>,
}

impl Default for RodioEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl RodioEngine {
    pub fn new() -> Self {
        Self {
            output: Mutex::new(None),
            events: Arc::new(Mutex::new(VecDeque::new())),
            generation: Arc::new(AtomicU64::new(0)),
            loading: Arc::new(AtomicBool::new(false)),
            volume: Arc::new(Mutex::new(1.)),
            seeking: Arc::new(Mutex::new(None)),
            fade: Arc::new(AtomicU64::new(0)),
            fading: Arc::new(AtomicBool::new(false)),
        }
    }

    fn level(&self) -> f32 {
        *self.volume.lock().expect("the volume lock is held")
    }

    fn end_fade(&self) {
        self.fade.fetch_add(1, Ordering::SeqCst);
        self.fading.store(false, Ordering::SeqCst);
    }

    /// Returns the player for the next source and, when crossfading, the one to
    /// fade out.
    fn take_for(&self, crossfade: bool) -> Result<(Arc<Player>, Option<Arc<Player>>), AudioFault> {
        let mut output = self.output.lock().expect("the audio output lock is held");

        let output = match output.as_mut() {
            Some(output) => output,
            None => {
                let mut sink =
                    DeviceSinkBuilder::open_default_sink().map_err(|_| AudioFault::Output)?;
                sink.log_on_drop(false);

                let players = [
                    Arc::new(Player::connect_new(sink.mixer())),
                    Arc::new(Player::connect_new(sink.mixer())),
                ];
                output.insert(Output {
                    _sink: sink,
                    players,
                    active: 0,
                })
            }
        };

        self.end_fade();
        let level = self.level();

        let outgoing = output.active();
        let can_fade = crossfade && outgoing.len() > 0 && !self.loading.load(Ordering::SeqCst);

        if can_fade {
            let stale = output.inactive();
            Self::discard(&stale);
            stale.pause();

            output.active = 1 - output.active;
            let incoming = output.active();
            incoming.set_volume(0.);
            incoming.play();
            outgoing.set_volume(level);
            outgoing.play();

            Ok((incoming, Some(outgoing)))
        } else {
            for player in &output.players {
                Self::discard(player);
            }
            output.inactive().pause();

            let player = output.active();
            player.set_volume(level);
            player.play();

            Ok((player, None))
        }
    }

    /// Non-blocking alternative to `Player::clear`, which waits for the audio
    /// thread and can hang while a stream is still downloading.
    fn discard(player: &Player) {
        for _ in 0..player.len() {
            player.skip_one();
        }
    }

    fn ramp(
        fade: Duration,
        incoming: &Player,
        outgoing: &Player,
        volume: &Mutex<f32>,
        fades: &AtomicU64,
        generation: u64,
    ) {
        let start = Instant::now();

        loop {
            if fades.load(Ordering::SeqCst) != generation {
                return;
            }

            let t = (start.elapsed().as_secs_f32() / fade.as_secs_f32()).min(1.);
            let level = *volume.lock().expect("the volume lock is held");
            incoming.set_volume(level * t);
            outgoing.set_volume(level * (1. - t));

            if t >= 1. {
                return;
            }

            std::thread::sleep(FADE_STEP);
        }
    }

    fn push(events: &Mutex<VecDeque<AudioEvent>>, event: AudioEvent) {
        events
            .lock()
            .expect("the audio event lock is held")
            .push_back(event);
    }
}

impl AudioEngine for RodioEngine {
    fn play(&self, request: PlayRequest) -> Result<(), AudioFault> {
        let (player, outgoing) = self.take_for(request.crossfade.is_some())?;
        let crossfade = request.crossfade.zip(outgoing);

        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let fade_generation = self.fade.load(Ordering::SeqCst);
        self.loading.store(true, Ordering::SeqCst);
        *self.seeking.lock().expect("the seek lock is held") = None;

        let events = self.events.clone();
        let generations = self.generation.clone();
        let loading = self.loading.clone();
        let volume = self.volume.clone();
        let fades = self.fade.clone();
        let fading = self.fading.clone();

        std::thread::Builder::new()
            .name("audio-load".to_string())
            .spawn(move || {
                let current = || generations.load(Ordering::SeqCst) == generation;

                let fail = |fault: AudioFault| {
                    if !current() {
                        return;
                    }
                    if let Some((_, outgoing)) = &crossfade {
                        Self::discard(outgoing);
                        outgoing.pause();
                    }
                    loading.store(false, Ordering::SeqCst);
                    Self::push(&events, AudioEvent::Fault(fault));
                };

                let reader = match net::open(&request.url) {
                    Ok(reader) => reader,
                    Err(fault) => return fail(fault),
                };

                if !current() {
                    return;
                }

                let byte_len = request.byte_len.or_else(|| reader.content_length());

                let mut builder = Decoder::builder().with_data(reader).with_seekable(true);
                if let Some(byte_len) = byte_len {
                    builder = builder.with_byte_len(byte_len);
                }
                if let Some(hint) = request.mime_hint.as_deref() {
                    builder = builder.with_hint(hint);
                }

                let decoder = match builder.build() {
                    Ok(decoder) => decoder,
                    Err(_) => return fail(AudioFault::Decode),
                };

                if !current() {
                    return;
                }

                match request.end_bound {
                    Some(bound) => player.append(decoder.take_duration(bound)),
                    None => player.append(decoder),
                }
                loading.store(false, Ordering::SeqCst);

                if let Some((fade, outgoing)) = &crossfade
                    && fades.load(Ordering::SeqCst) == fade_generation
                {
                    fading.store(true, Ordering::SeqCst);
                    Self::ramp(*fade, &player, outgoing, &volume, &fades, fade_generation);

                    if fades.load(Ordering::SeqCst) == fade_generation {
                        Self::discard(outgoing);
                        outgoing.pause();
                        player.set_volume(*volume.lock().expect("the volume lock is held"));
                        fading.store(false, Ordering::SeqCst);
                    }
                }

                player.sleep_until_end();

                if !current() {
                    return;
                }

                let reason = match request.end_bound {
                    Some(_) => EndReason::Bound,
                    None => EndReason::FileEnd,
                };
                Self::push(&events, AudioEvent::EndOfTrack { reason });
            })
            .map_err(|_| AudioFault::Stream)?;

        Ok(())
    }

    fn pause(&self) {
        self.end_fade();

        if let Some(output) = self
            .output
            .lock()
            .expect("the audio output lock is held")
            .as_ref()
        {
            let outgoing = output.inactive();
            Self::discard(&outgoing);
            outgoing.pause();

            let player = output.active();
            player.set_volume(self.level());
            player.pause();
        }
    }

    fn resume(&self) {
        if let Some(output) = self
            .output
            .lock()
            .expect("the audio output lock is held")
            .as_ref()
        {
            output.active().play();
        }
    }

    fn stop(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.loading.store(false, Ordering::SeqCst);
        *self.seeking.lock().expect("the seek lock is held") = None;
        self.end_fade();

        if let Some(output) = self
            .output
            .lock()
            .expect("the audio output lock is held")
            .as_ref()
        {
            for player in &output.players {
                Self::discard(player);
                player.pause();
            }
        }
    }

    fn seek(&self, position: Duration) -> Result<(), AudioFault> {
        let player = {
            let output = self.output.lock().expect("the audio output lock is held");
            let Some(output) = output.as_ref() else {
                return Ok(());
            };
            output.active()
        };

        // `try_seek` blocks until the bytes at the target have downloaded.
        let generation = self.generation.load(Ordering::SeqCst);
        let generations = self.generation.clone();
        let events = self.events.clone();
        let seeking = self.seeking.clone();

        *seeking.lock().expect("the seek lock is held") = Some(position);

        std::thread::Builder::new()
            .name("audio-seek".to_string())
            .spawn(move || {
                let result = player.try_seek(position);

                let mut pending = seeking.lock().expect("the seek lock is held");
                if *pending == Some(position) {
                    *pending = None;
                }
                drop(pending);

                if result.is_err() && generations.load(Ordering::SeqCst) == generation {
                    Self::push(&events, AudioEvent::Fault(AudioFault::Seek));
                }
            })
            .map_err(|_| {
                *self.seeking.lock().expect("the seek lock is held") = None;
                AudioFault::Seek
            })?;

        Ok(())
    }

    fn set_volume(&self, level: f32) {
        let level = level.clamp(0., 1.);
        *self.volume.lock().expect("the volume lock is held") = level;

        // A running ramp picks up the new level on its next step.
        if self.fading.load(Ordering::SeqCst) {
            return;
        }

        if let Some(output) = self
            .output
            .lock()
            .expect("the audio output lock is held")
            .as_ref()
        {
            output.active().set_volume(level);
        }
    }

    fn position(&self) -> Duration {
        if self.loading.load(Ordering::SeqCst) {
            return Duration::ZERO;
        }

        if let Some(target) = *self.seeking.lock().expect("the seek lock is held") {
            return target;
        }

        self.output
            .lock()
            .expect("the audio output lock is held")
            .as_ref()
            .map(|output| output.active().get_pos())
            .unwrap_or(Duration::ZERO)
    }

    fn poll_event(&self) -> Option<AudioEvent> {
        self.events
            .lock()
            .expect("the audio event lock is held")
            .pop_front()
    }
}
