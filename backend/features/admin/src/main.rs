use admin::Infra;
use admin::config::Config;

#[tokio::main]
async fn main() -> Result<(), infra_runtime::Error> {
    let _observability = infra_observability::init();
    let config = Config::from_env()?;
    let infra = Infra::from_config(&config).await?;
    let events = admin::events(&infra);
    infra_runtime::App::new("admin", admin::app(infra))
        .local_port(8084)
        .on_events(events)
        .run()
        .await
}
