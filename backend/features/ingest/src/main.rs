use ingest::Infra;
use ingest::config::Config;
use ingest::dev_seed::{SeedOptions, seed};

#[tokio::main]
async fn main() -> Result<(), infra_runtime::Error> {
    let _observability = infra_observability::init();
    let config = Config::from_env()?;
    let infra = Infra::from_config(&config).await?;
    // Local in-memory dev only: seed one connection so the server is usable.
    if !infra_runtime::on_lambda()
        && config.db.is_memory()
        && let Some(options) = SeedOptions::from_env()
    {
        seed(&infra, options).await?;
    }
    let jobs = ingest::jobs(&infra);
    let events = ingest::events(&infra);
    infra_runtime::App::new("ingest", ingest::app(infra))
        .local_port(8081)
        .on_schedule(jobs)
        .on_events(events)
        .run()
        .await
}
