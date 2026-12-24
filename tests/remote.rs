//! Needs the network and an output device: `cargo test -- --ignored`.

use std::time::Duration;

use rodio_http_player::{AudioEngine, AudioEvent, EndReason, PlayRequest, RodioEngine};

const SAMPLE: &str = "https://download.samplelib.com/mp3/sample-15s.mp3";

#[test]
#[ignore = "needs the network and an audio output device"]
fn a_remote_mp3_plays_and_the_position_advances() {
    let engine = RodioEngine::new();
    engine.set_volume(0.2);

    engine
        .play(PlayRequest {
            url: SAMPLE.to_string(),
            byte_len: None,
            mime_hint: Some("mp3".to_string()),
            end_bound: None,
            crossfade: None,
        })
        .expect("an output device opens");

    std::thread::sleep(Duration::from_secs(3));
    let played = engine.position();
    assert!(
        played >= Duration::from_secs(1),
        "the decoder reported {played:?} after three seconds of playing"
    );

    engine.pause();
    let paused_at = engine.position();
    std::thread::sleep(Duration::from_secs(1));
    assert!(
        engine.position().saturating_sub(paused_at) < Duration::from_millis(100),
        "the position moved while paused"
    );

    engine.resume();
    engine
        .seek(Duration::from_secs(1))
        .expect("a backward seek is supported");
    assert!(engine.position() < played);

    engine.stop();
}

#[test]
#[ignore = "needs the network and an audio output device"]
fn an_end_bound_stops_the_audio_and_reports_why() {
    let engine = RodioEngine::new();
    engine.set_volume(0.2);

    engine
        .play(PlayRequest {
            url: SAMPLE.to_string(),
            byte_len: None,
            mime_hint: Some("mp3".to_string()),
            end_bound: Some(Duration::from_secs(3)),
            crossfade: None,
        })
        .expect("an output device opens");

    let mut end = None;
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(250));
        if let Some(event) = engine.poll_event() {
            end = Some(event);
            break;
        }
    }

    assert_eq!(
        end,
        Some(AudioEvent::EndOfTrack {
            reason: EndReason::Bound
        })
    );

    let stopped_at = engine.position();
    assert!(
        stopped_at >= Duration::from_millis(2900) && stopped_at <= Duration::from_millis(3300),
        "the bound stopped playback at {stopped_at:?} rather than at three seconds"
    );
}

#[test]
#[ignore = "needs the network and an audio output device"]
fn an_unreachable_url_faults_instead_of_panicking() {
    let engine = RodioEngine::new();

    engine
        .play(PlayRequest {
            url: "https://example.invalid/nothing.mp3".to_string(),
            byte_len: None,
            mime_hint: None,
            end_bound: None,
            crossfade: None,
        })
        .expect("an output device opens");

    let mut fault = None;
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(250));
        if let Some(event) = engine.poll_event() {
            fault = Some(event);
            break;
        }
    }

    assert!(
        matches!(fault, Some(AudioEvent::Fault(_))),
        "an unreachable URL reported {fault:?}"
    );
}
