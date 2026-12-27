# Rust on AWS Lambda, infra behind swappable modules

Backend is Rust on AWS Lambda (arm64, `cargo-lambda`), because the hard constraint is serverless Rust at $0/month fixed cost, and Lambda gives full native crates, ~20–60ms cold starts and an always-free tier. To avoid lock-in, every infra concern (db, event bus, secrets, auth, notifier, payments...) is a module in `backend/shared/modules/` holding its trait and implementations together; features use clean architecture (`presentation/`, `domain/`, `data/`) and one Lambda per domain. HTTP uses axum wrapped by `lambda_http`, so the same router runs locally or on another platform.

## Considered Options

- Cloudflare Workers (`workers-rs`): no cold start, but wasm-only crates, 10ms CPU on free plan, D1 100k writes/day.
- Actix-web: not tower-based, no official Lambda adapter.
