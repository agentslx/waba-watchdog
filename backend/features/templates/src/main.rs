use templates::Infra;
use templates::config::Config;

#[tokio::main]
async fn main() -> Result<(), infra_runtime::Error> {
    let _observability = infra_observability::init();
    let config = Config::from_env()?;
    let infra = Infra::from_config(&config).await?;
    let events = templates::events(&infra);
    let jobs = templates::jobs(&infra);
    infra_runtime::App::new("templates", templates::app(infra))
        .local_port(8087)
        .on_events(events)
        .on_schedule(jobs)
        .run()
        .await
}
