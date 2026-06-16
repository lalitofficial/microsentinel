use clap::Parser;

#[derive(Parser, Debug, Clone)]
#[command(name = "detector", about = "Streaming market-manipulation detector")]
pub struct Config {
    #[arg(long, env = "GS_KAFKA_BROKERS", default_value = "localhost:19092")]
    pub kafka_brokers: String,

    #[arg(long, env = "GS_KAFKA_GROUP", default_value = "surveillance-detector")]
    pub group_id: String,

    #[arg(
        long,
        env = "GS_CLICKHOUSE_URL",
        default_value = "http://localhost:8123"
    )]
    pub clickhouse_url: String,

    #[arg(long, env = "GS_CLICKHOUSE_USER", default_value = "surveillance")]
    pub clickhouse_user: String,

    #[arg(long, env = "GS_CLICKHOUSE_PASSWORD", default_value = "surveillance")]
    pub clickhouse_password: String,

    #[arg(long, env = "GS_CLICKHOUSE_DB", default_value = "surveillance")]
    pub clickhouse_db: String,

    /// Disable ClickHouse writes (alerts still go to Kafka) — for local runs.
    #[arg(long, env = "GS_CLICKHOUSE_DISABLED", default_value_t = false)]
    pub clickhouse_disabled: bool,

    #[arg(long, env = "GS_METRICS_ADDR", default_value = "0.0.0.0:9101")]
    pub metrics_addr: String,
}
