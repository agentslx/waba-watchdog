# Backend conventions

Rust Cargo workspace. Rules in root `CLAUDE.md` apply. Run everything from the repo root with `make`.

## Layout

```
shared/entities/          package `shared-entities`: entities used by several features (domain code)
shared/modules/<name>/    package `infra-<name>`: trait + impls (impls behind cargo features)
features/<domain>/        package `<domain>`: one crate, one binary = one Lambda
  src/main.rs             init observability, read Config, `infra_runtime::App::new(..).run()`
  src/lib.rs              `pub fn app(config) -> Router`: composition root (wires data impls into state)
  src/config.rs           env config (`Config::from_env`); tests build `Config` directly
  src/presentation/       lambda_handler.rs (router + handlers), schemas.rs (request/response types)
  src/domain/             usecases/<usecase>.rs, entities/<entity>.rs, repositories.rs (traits)
  src/data/               repository_impl.rs, datasources/<x>_datasource.rs (db, cache, meta_api)
  tests/                  Seam-1 and Seam-2 tests
```

Local ports (`PORT` overrides): ingest 8081. Next features take 8082, 8083, ...

## Layer rule

`domain` must not name `infra_*`, `axum`, `lambda_*`, `tokio`, `tower*`, `hyper`, `reqwest`, `aws_*`, `std::{env,fs,net}`, or `crate::{data,presentation,config}`. `tracing`, `serde`, `thiserror`, `async-trait` are fine. `scripts/check-layers.sh` greps for these (part of `make lint`); it works because every infra crate has the `infra-` prefix, so never name an infra crate otherwise. Keep tests out of `src/domain/` (put them in `tests/`), since test code would need tokio.

Repository traits: `#[async_trait] pub trait XRepository: Send + Sync`, held in state as `Arc<dyn XRepository>`.

## Add a module

1. `shared/modules/<name>/` with package `infra-<name>`, `edition.workspace = true` etc.
2. Trait in `src/lib.rs`; each impl in its own file behind a cargo feature (e.g. `memory`, `dynamodb`).
3. Add it to `[workspace.dependencies]` in `backend/Cargo.toml`.
4. Contract suite (Seam 3) run against every impl.

## Add a feature

1. Copy the `features/ingest` shape: package name = domain name = binary name (so `cargo lambda build --release --arm64 -p <domain>` makes its `bootstrap`).
2. Use only `[workspace.dependencies]` versions (`foo.workspace = true`). New external crates go there first.
3. Pick the next local port, add a row above.

## Notifier and i18n

- `infra-i18n`: build `Catalog::embedded()` once at cold start; `catalog.render(Locale::from_tag(tag), "key", &Args::new().str("name", v))`. Keys live in `shared/modules/i18n/locales/<tag>.ftl`; `en.ftl` is the source. A new key goes into all 6 files in the same change, else `make test` fails (`tests/catalog_parity.rs`). Never-translated terms stay as is.
- `infra-notifier`: render text first (i18n), then `notifier.send(&Destination, &Notification)`. Hold one `Arc<dyn Notifier>` (a `Dispatcher` with one route per `ChannelKind`) in state; share one `http_client(DEFAULT_TIMEOUT)`. Notification fields are plain text, never markup. Retry only `DeliveryError::Retryable` (respect `retry_after`); `Permanent` marks the delivery failed.
- Seam-1 tests use `RecordingNotifier` (feature `memory`) and assert on `sent()`.
- `tools/*`: dev-only binaries (not Lambdas), e.g. `make notify-test CHANNEL=telegram LOCALE=vi`.

## Tests

- Seam 1: `features/<domain>/tests/*.rs` build the router with `<domain>::app(Config { .. })` (in-memory infra) and call `infra_runtime::testing::{get, send}` (dev-dependency `infra-runtime` with `features = ["testing"]`). Assert on status and body only.
- Seam 2: dense domain logic, test-first, in `tests/`, calling `domain::usecases` directly.
- Shared fakes (in-memory db, bus, fake clock) live in their module crate behind a feature, not in features.
