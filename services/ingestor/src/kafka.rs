//! Kafka producer. Market events are protobuf-encoded and routed by type:
//! deltas -> md.book, snapshots -> md.snapshots, trades -> md.trades.

use anyhow::Result;
use md_core::MarketEvent;
use prost::Message;
use rdkafka::config::ClientConfig;
use rdkafka::producer::{FutureProducer, FutureRecord};

pub const TOPIC_BOOK: &str = "md.book";
pub const TOPIC_SNAPSHOTS: &str = "md.snapshots";
pub const TOPIC_TRADES: &str = "md.trades";

pub struct Publisher {
    producer: Option<FutureProducer>,
}

impl Publisher {
    pub fn new(brokers: &str, enabled: bool) -> Result<Self> {
        let producer = if enabled {
            let p: FutureProducer = ClientConfig::new()
                .set("bootstrap.servers", brokers)
                .set("queue.buffering.max.ms", "5")
                .set("compression.type", "lz4")
                .set("linger.ms", "5")
                .create()?;
            Some(p)
        } else {
            None
        };
        Ok(Self { producer })
    }

    /// Fire-and-forget publish (we drop the delivery future for throughput;
    /// at-least-once durability is a deliberate non-goal for market data).
    pub fn publish(&self, ev: &MarketEvent) {
        let Some(producer) = &self.producer else {
            return;
        };
        let (topic, key) = match ev {
            MarketEvent::Delta(d) => (TOPIC_BOOK, d.symbol.as_str()),
            MarketEvent::Snapshot(s) => (TOPIC_SNAPSHOTS, s.symbol.as_str()),
            MarketEvent::Trade(t) => (TOPIC_TRADES, t.symbol.as_str()),
        };
        let payload = md_proto::convert::event_to_pb(ev).encode_to_vec();
        let key = key.to_string();
        let record = FutureRecord::to(topic).key(&key).payload(&payload);
        if let Err((e, _)) = producer.send_result(record) {
            metrics::counter!("ingestor_kafka_errors_total").increment(1);
            tracing::debug!(error = %e, topic, "kafka enqueue failed");
        } else {
            metrics::counter!("ingestor_kafka_published_total", "topic" => topic).increment(1);
        }
    }
}
