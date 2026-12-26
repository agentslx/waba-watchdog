use admin::config::Config;

#[tokio::main]
async fn main() -> Result<(), infra_runtime::Error> {
    infra_observability::init();
    let config = Config::from_env().await?;
    infra_runtime::App::new("admin", admin::app(config))
        .local_port(8084)
        .run()
        .await
}
