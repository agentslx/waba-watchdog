//! Structured JSON logs via `tracing`, one JSON object per line (CloudWatch
//! friendly). Level comes from `RUST_LOG`, default `info`.
//!
//! Call [`init`] once at the top of `main`. Code everywhere (domain included)
//! logs with the `tracing` macros; only binaries depend on this crate.

use tracing_subscriber::EnvFilter;

pub fn init() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    // `try_init` so a second call (e.g. from tests) is a no-op instead of a panic.
    let _ = tracing_subscriber::fmt()
        .json()
        .flatten_event(true)
        .with_current_span(true)
        .with_target(true)
        .with_env_filter(filter)
        .try_init();
}
