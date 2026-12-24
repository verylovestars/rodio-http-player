# rodio-http-player

Play audio from an HTTP URL with [rodio](https://crates.io/crates/rodio).

- Decoding starts on the first bytes, not after the whole download.
- Seek, pause, resume, volume, crossfade, and a hard end bound.
- Position and end-of-track events by polling, so it fits any UI loop.
- MP3 and AAC/MP4 via Symphonia. Pure-Rust TLS (rustls).
- Owns its own small tokio runtime, so callers need no async runtime.
- `test-support` feature: a `FakeEngine` for headless tests.

## Usage

```rust
use std::time::Duration;
use rodio_http_player::{AudioEngine, AudioEvent, PlayRequest, RodioEngine};

let engine = RodioEngine::new();
engine.play(PlayRequest {
    url: "https://example.com/song.mp3".into(),
    byte_len: None,      // pass Content-Length to enable backward seeking
    mime_hint: Some("mp3".into()),
    end_bound: None,
    crossfade: None,
})?;

loop {
    println!("{:?}", engine.position());
    while let Some(event) = engine.poll_event() {
        println!("{event:?}");
    }
    std::thread::sleep(Duration::from_millis(250));
}
```

Run the demo: `cargo run --example smoke -- [url]`

In tests:

```toml
[dev-dependencies]
rodio-http-player = { version = "0.1", features = ["test-support"] }
```

## License

MIT or Apache-2.0, at your option.
