use spend::Infra;
use spend::config::Config;

#[tokio::main]
async fn main() -> Result<(), infra_runtime::Error> {
    let _observability = infra_observability::init();
    let config = Config::from_env()?;
    let infra = Infra::from_config(&config).await?;
    // Repo Rate Card versions of this build: added once, at the first cold
    // start after a deploy. A failure only delays it to the next cold start
    // (the routes and stored versions keep working).
    match spend::seed_rate_cards(&infra).await {
        Ok(0) => {}
        Ok(added) => tracing::info!(added, "seeded repo rate card versions"),
        Err(e) => tracing::error!(error = %e, "rate card seed failed"),
    }
    let events = spend::events(&infra);
    infra_runtime::App::new("spend", spend::app(infra))
        .local_port(8086)
        .on_events(events)
        .run()
        .await
}
