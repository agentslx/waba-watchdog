use workspace::Infra;
use workspace::config::Config;

#[tokio::main]
async fn main() -> Result<(), infra_runtime::Error> {
    let _observability = infra_observability::init();
    let config = Config::from_env()?;
    let infra = Infra::from_config(&config).await?;
    let events = workspace::events(&infra);
    infra_runtime::App::new("workspace", workspace::app(infra))
        .local_port(8082)
        .on_events(events)
        .run()
        .await
}
