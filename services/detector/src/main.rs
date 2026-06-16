//! Streaming manipulation detector.
//!
//! Consumes normalized market events from Kafka, persists the raw firehose to
//! ClickHouse, runs the [`SurveillanceEngine`], and publishes any alerts to the
//! `surveillance.alerts` topic and ClickHouse.

mod clickhouse;
mod config;

use crate::clickhouse::Writer;
use crate::config::Config;
use clap::Parser;
use md_core::{MarketEvent, SurveillanceEngine};
use prost::Message as _;
use rdkafka::config::ClientConfig;
use rdkafka::consumer::{Consumer, StreamConsumer};
use rdkafka::message::Message as _;
use rdkafka::producer::{FutureProducer, FutureRecord};
use std::sync::Arc;
use std::time::Duration;

const TOPIC_ALERTS: &str = "surveillance.alerts";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "detector=info,info".into()),
        )
        .init();

    let cfg = Config::parse();
    tracing::info!(?cfg, "starting detector");

    let metrics_addr: std::net::SocketAddr = cfg.metrics_addr.parse()?;
    metrics_exporter_prometheus::PrometheusBuilder::new()
        .with_http_listener(metrics_addr)
        .install()?;

    let writer = Arc::new(Writer::new(
        &cfg.clickhouse_url,
        &cfg.clickhouse_user,
        &cfg.clickhouse_password,
        &cfg.clickhouse_db,
        !cfg.clickhouse_disabled,
    ));
    {
        let w = writer.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(500)).await;
                w.flush().await;
            }
        });
    }

    let consumer: StreamConsumer = ClientConfig::new()
        .set("bootstrap.servers", &cfg.kafka_brokers)
        .set("group.id", &cfg.group_id)
        .set("enable.auto.commit", "true")
        .set("auto.offset.reset", "latest")
        .create()?;
    consumer.subscribe(&["md.book", "md.snapshots", "md.trades"])?;

    let producer: FutureProducer = ClientConfig::new()
        .set("bootstrap.servers", &cfg.kafka_brokers)
        .set("queue.buffering.max.ms", "10")
        .create()?;

    let mut engine = SurveillanceEngine::with_defaults();
    tracing::info!("detector consuming md.* topics");

    loop {
        let msg = match consumer.recv().await {
            Ok(m) => m,
            Err(e) => {
                tracing::warn!(error = %e, "kafka recv error");
                continue;
            }
        };
        let Some(payload) = msg.payload() else {
            continue;
        };
        let pbev = match md_proto::marketdata::v1::MarketEvent::decode(payload) {
            Ok(v) => v,
            Err(e) => {
                tracing::debug!(error = %e, "proto decode failed");
                continue;
            }
        };
        let Some(ev) = md_proto::convert::event_from_pb(pbev) else {
            continue;
        };

        match &ev {
            MarketEvent::Trade(t) => writer.push_trade(t).await,
            MarketEvent::Delta(d) => writer.push_delta(d).await,
            MarketEvent::Snapshot(_) => {}
        }
        metrics::counter!("detector_events_total").increment(1);

        for alert in engine.process(&ev) {
            metrics::counter!("detector_alerts_total", "type" => alert.kind.as_str()).increment(1);
            tracing::info!(
                kind = alert.kind.as_str(),
                symbol = %alert.symbol,
                score = alert.score,
                "ALERT {}",
                alert.explanation
            );
            let payload = md_proto::convert::alert_to_pb(&alert).encode_to_vec();
            let key = alert.symbol.clone();
            let _ =
                producer.send_result(FutureRecord::to(TOPIC_ALERTS).key(&key).payload(&payload));
            if let Err(e) = writer.insert_alert(&alert).await {
                tracing::warn!(error = %e, "clickhouse alert insert failed");
            }
        }
    }
}
