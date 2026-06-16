//! Exchange feed adapters. Each `run` connects, normalizes its venue's payloads
//! into [`MarketEvent`]s, and self-reconnects with backoff on disconnect.

pub mod binance;
pub mod coinbase;
pub mod synthetic;

use anyhow::Result;
use md_core::MarketEvent;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc::Sender;

pub async fn run(exchange: &str, symbols: Vec<String>, tx: Sender<MarketEvent>) -> Result<()> {
    match exchange {
        "binance" => binance::run(symbols, tx).await,
        "coinbase" => coinbase::run(symbols, tx).await,
        "synthetic" => synthetic::run(symbols, tx).await,
        other => anyhow::bail!("unknown exchange: {other}"),
    }
}

/// Local receive time in nanoseconds.
pub fn now_ns() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0)
}
