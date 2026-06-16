//! Live multi-exchange market-data ingestor.
//!
//! Per-exchange websocket tasks normalize their feeds into [`md_core::MarketEvent`]s
//! and push them through a central hub that (1) folds them into the shared book
//! state, (2) publishes them to Kafka, and (3) fans them out to gRPC subscribers.

mod config;
mod exchanges;
mod grpc;
mod kafka;
mod state;

use crate::config::Config;
use crate::grpc::IngestorGrpc;
use crate::kafka::Publisher;
use crate::state::BookStore;
use clap::Parser;
use md_core::MarketEvent;
use md_proto::surveillance::v1::surveillance_service_server::SurveillanceServiceServer;
use metrics_exporter_prometheus::PrometheusBuilder;
use std::sync::Arc;
use tokio::sync::{broadcast, mpsc};
use tonic::transport::Server;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "ingestor=info,info".into()),
        )
        .init();

    let cfg = Config::parse();
    tracing::info!(?cfg, "starting ingestor");

    let metrics_addr: std::net::SocketAddr = cfg.metrics_addr.parse()?;
    PrometheusBuilder::new()
        .with_http_listener(metrics_addr)
        .install()?;

    let books = Arc::new(BookStore::new());
    let publisher = Arc::new(Publisher::new(&cfg.kafka_brokers, !cfg.kafka_disabled)?);
    let (bcast_tx, _bcast_rx) = broadcast::channel::<Arc<MarketEvent>>(16_384);
    let (mpsc_tx, mut mpsc_rx) = mpsc::channel::<MarketEvent>(32_768);

    // Hub: single consumer folding events into book state + Kafka + fan-out.
    {
        let books = books.clone();
        let publisher = publisher.clone();
        let bcast = bcast_tx.clone();
        tokio::spawn(async move {
            while let Some(ev) = mpsc_rx.recv().await {
                books.apply(&ev);
                publisher.publish(&ev);
                metrics::counter!("ingestor_events_total", "exchange" => ev.exchange().to_string())
                    .increment(1);
                let _ = bcast.send(Arc::new(ev));
            }
        });
    }

    // One task per exchange, each self-reconnecting.
    for exchange in &cfg.exchanges {
        let tx = mpsc_tx.clone();
        let symbols = cfg.symbols.clone();
        let exchange = exchange.clone();
        tokio::spawn(async move {
            if let Err(e) = exchanges::run(&exchange, symbols, tx).await {
                tracing::error!(%exchange, error = %e, "exchange task exited");
            }
        });
    }
    drop(mpsc_tx);

    let svc = IngestorGrpc {
        books: books.clone(),
        events: bcast_tx.clone(),
    };
    let addr: std::net::SocketAddr = cfg.grpc_addr.parse()?;
    tracing::info!(%addr, "ingestor gRPC listening");
    Server::builder()
        .add_service(SurveillanceServiceServer::new(svc))
        .serve(addr)
        .await?;

    Ok(())
}
