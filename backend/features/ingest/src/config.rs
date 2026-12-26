//! Runtime config, read from env in `main.rs` / the seed command.
//! Secrets are not config: they come from `infra-secrets` (see `Infra`).

pub struct Config {
    pub db: DbConfig,
    pub bus: BusConfig,
}

pub enum BusConfig {
    /// In-process bus (default locally): published events stay in memory.
    Memory,
    /// `EVENT_BUS_TOPIC_ARN` set (AWS): the shared SNS topic (ADR-0003).
    Sns { topic_arn: String },
}

pub enum DbConfig {
    /// In-process store (default locally; lost on restart).
    Memory,
    /// `DYNAMODB_ENDPOINT` set (e.g. `make db`): DynamoDB Local.
    DynamoDbLocal { endpoint: String, table: String },
    /// `DYNAMODB_TABLE` set (AWS): the real single table.
    DynamoDb { table: String },
}

const LOCAL_TABLE: &str = "waba-watchdog-local";

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let var = |name| std::env::var(name).ok().filter(|v: &String| !v.is_empty());
        let db = match (var("DYNAMODB_TABLE"), var("DYNAMODB_ENDPOINT")) {
            (table, Some(endpoint)) => DbConfig::DynamoDbLocal {
                endpoint,
                table: table.unwrap_or_else(|| LOCAL_TABLE.to_owned()),
            },
            (Some(table), None) => DbConfig::DynamoDb { table },
            (None, None) => DbConfig::Memory,
        };
        let bus = match var("EVENT_BUS_TOPIC_ARN") {
            Some(topic_arn) => BusConfig::Sns { topic_arn },
            None => BusConfig::Memory,
        };
        Ok(Self { db, bus })
    }
}
