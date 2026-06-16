use clap::Parser;

#[derive(Parser, Debug, Clone)]
#[command(
    name = "ingestor",
    about = "Live multi-exchange L2 market-data ingestor"
)]
pub struct Config {
    /// Exchanges to connect to (comma-separated): binance, coinbase, synthetic.
    #[arg(
        long,
        env = "GS_EXCHANGES",
        value_delimiter = ',',
        default_value = "binance,coinbase"
    )]
    pub exchanges: Vec<String>,

    /// Normalized symbols (comma-separated), e.g. BTC-USDT,ETH-USDT.
    #[arg(
        long,
        env = "GS_SYMBOLS",
        value_delimiter = ',',
        default_value = "BTC-USDT,ETH-USDT"
    )]
    pub symbols: Vec<String>,

    /// Kafka bootstrap servers.
    #[arg(long, env = "GS_KAFKA_BROKERS", default_value = "localhost:19092")]
    pub kafka_brokers: String,

    /// Disable Kafka production (book/gRPC still work) — handy for local demos.
    #[arg(long, env = "GS_KAFKA_DISABLED", default_value_t = false)]
    pub kafka_disabled: bool,

    /// gRPC listen address.
    #[arg(long, env = "GS_GRPC_ADDR", default_value = "0.0.0.0:50051")]
    pub grpc_addr: String,

    /// Prometheus metrics listen address.
    #[arg(long, env = "GS_METRICS_ADDR", default_value = "0.0.0.0:9100")]
    pub metrics_addr: String,
}
