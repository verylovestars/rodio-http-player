use std::sync::LazyLock;

use stream_download::storage::temp::TempStorageProvider;
use stream_download::{Settings, StreamDownload};
use tokio::runtime::{Builder, Runtime};

use crate::port::AudioFault;

pub(crate) type StreamReader = StreamDownload<TempStorageProvider>;

/// `stream-download` needs an ambient tokio runtime, which callers may not have.
static RUNTIME: LazyLock<Option<Runtime>> = LazyLock::new(|| {
    Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("audio-net")
        .enable_all()
        .build()
        .ok()
});

fn runtime() -> Result<&'static Runtime, AudioFault> {
    RUNTIME.as_ref().ok_or(AudioFault::Stream)
}

const TEMP_PREFIX: &str = "ym-audio-";

/// Blocks until enough is prefetched to start decoding.
pub(crate) fn open(url: &str) -> Result<StreamReader, AudioFault> {
    let url = url.parse().map_err(|_| AudioFault::Stream)?;

    runtime()?
        .block_on(StreamDownload::new_http(
            url,
            TempStorageProvider::with_prefix(TEMP_PREFIX),
            Settings::default(),
        ))
        .map_err(|_| AudioFault::Stream)
}
