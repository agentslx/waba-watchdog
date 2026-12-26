use workspace::config::Config;

#[tokio::main]
async fn main() -> Result<(), infra_runtime::Error> {
    let _observability = infra_observability::init();
    let config = Config::from_env().await?;
    infra_runtime::App::new("workspace", workspace::app(config))
        .local_port(8082)
        .run()
        .await
}
