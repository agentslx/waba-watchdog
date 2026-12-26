use billing::config::Config;

#[tokio::main]
async fn main() -> Result<(), infra_runtime::Error> {
    infra_observability::init();
    let config = Config::from_env().await?;
    billing::app(config).lambda().run().await
}
