//! Structured JSON logs via `tracing`, one JSON object per line (CloudWatch
//! friendly), plus error reporting to Sentry. Level comes from `RUST_LOG`,
//! default `info`.
//!
//! Call [`init`] once at the top of `main` and keep the guard alive:
//! `let _observability = infra_observability::init();`. Code everywhere
//! (domain included) logs with the `tracing` macros; only binaries depend on
//! this crate.
//!
//! Sentry (errors only: no tracing/performance, no sessions, no logs):
//! - `SENTRY_DSN`: unset or empty = Sentry off (local dev, tests).
//! - `SENTRY_ENVIRONMENT`: default `APP_ENV`, else `local`.
//! - `SENTRY_RELEASE`: e.g. `waba-watchdog@<git sha>` (set by Pulumi).
//!
//! `tracing::error!` becomes a Sentry event, `warn!`/`info!` become
//! breadcrumbs, panics are reported. Every event and breadcrumb passes
//! [`scrub`]: no emails, tokens, phone numbers, cookies, request bodies or
//! query strings leave the process; the user keeps only its opaque id.

pub mod scrub;

use sentry::integrations::tracing::{BreadcrumbLayer, ErrorLayer};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::{LevelFilter, filter_fn};
use tracing_subscriber::prelude::*;

/// Sentry settings from env. `None` = Sentry off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentryConfig {
    pub dsn: String,
    pub environment: String,
    pub release: Option<String>,
}

impl SentryConfig {
    pub fn from_env() -> Option<Self> {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    pub fn from_lookup(var: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let get = |k: &str| {
            var(k)
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        let dsn = get("SENTRY_DSN")?;
        let environment = get("SENTRY_ENVIRONMENT")
            .or_else(|| get("APP_ENV"))
            .unwrap_or_else(|| "local".to_owned());
        Some(SentryConfig {
            dsn,
            environment,
            release: get("SENTRY_RELEASE"),
        })
    }
}

/// Keeps Sentry running; dropping it flushes pending events.
pub struct Guard {
    sentry: Option<sentry::ClientInitGuard>,
}

impl Guard {
    pub fn sentry_enabled(&self) -> bool {
        self.sentry.as_ref().is_some_and(|g| g.is_enabled())
    }
}

/// Logs to stdout as JSON; reports errors to Sentry when `SENTRY_DSN` is set.
/// A second call (e.g. from tests) does not replace the subscriber.
pub fn init() -> Guard {
    let sentry = SentryConfig::from_env().and_then(start_sentry);
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let fmt = tracing_subscriber::fmt::layer()
        .json()
        .flatten_event(true)
        .with_current_span(true)
        .with_target(true);
    // Errors only: no span layer (no performance data), no log layer.
    // Breadcrumbs first so a WARN/INFO line before an error is attached to it.
    let on = sentry.is_some();
    let breadcrumbs = on.then(|| {
        BreadcrumbLayer::new().with_filter(filter_fn(|m| {
            *m.level() == tracing::Level::WARN || *m.level() == tracing::Level::INFO
        }))
    });
    let errors = on.then(|| ErrorLayer::new().with_filter(LevelFilter::ERROR));
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(fmt)
        .with(breadcrumbs)
        .with(errors)
        .try_init();
    Guard { sentry }
}

fn start_sentry(config: SentryConfig) -> Option<sentry::ClientInitGuard> {
    let dsn = match config.dsn.parse::<sentry::types::Dsn>() {
        Ok(dsn) => dsn,
        Err(_) => {
            // Not via tracing: the subscriber is not installed yet.
            eprintln!("SENTRY_DSN is not a valid DSN: Sentry off");
            return None;
        }
    };
    let mut options = sentry::ClientOptions::new()
        .environment(config.environment)
        .maybe_release(config.release)
        .send_default_pii(false)
        .sample_rate(1.0)
        .max_breadcrumbs(50)
        .before_send(|event| Some(scrub::scrub_event(event)))
        .before_breadcrumb(|b| Some(scrub::scrub_breadcrumb(b)));
    // Tracing (performance) stays at its default (disabled); no
    // `release-health` feature, so no sessions.
    options.dsn = Some(dsn);
    Some(sentry::init(options))
}
