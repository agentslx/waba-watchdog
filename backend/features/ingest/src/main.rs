use ingest::config::Config;

#[tokio::main]
async fn main() -> Result<(), infra_runtime::Error> {
    infra_observability::init();
    let config = Config::from_env()?;
    infra_runtime::App::new("ingest", ingest::app(config))
        .local_port(8081)
        .run()
        .await
}
