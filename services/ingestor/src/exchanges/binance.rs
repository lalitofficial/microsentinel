//! Binance spot adapter. Uses the 100ms diff-depth stream (so per-level
//! adds/cancels — and their timing — are preserved for spoof detection) plus
//! the raw trade stream. Normalized symbol `BTC-USDT` maps to stream `btcusdt`.

use super::now_ns;
use anyhow::{Context, Result};
use futures_util::StreamExt;
use md_core::{BookDelta, MarketEvent, PriceLevel, Side, Trade};
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::mpsc::Sender;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

const WS_BASE: &str = "wss://stream.binance.com:9443/stream?streams=";

fn stream_symbol(normalized: &str) -> String {
    normalized.replace('-', "").to_lowercase()
}

pub async fn run(symbols: Vec<String>, tx: Sender<MarketEvent>) -> Result<()> {
    // stream name (e.g. "btcusdt") -> normalized ("BTC-USDT")
    let mut lookup = HashMap::new();
    let mut streams = Vec::new();
    for s in &symbols {
        let ss = stream_symbol(s);
        streams.push(format!("{ss}@depth@100ms"));
        streams.push(format!("{ss}@trade"));
        lookup.insert(ss, s.clone());
    }
    let url = format!("{WS_BASE}{}", streams.join("/"));

    let mut backoff = Duration::from_millis(500);
    loop {
        match connect_and_pump(&url, &lookup, &tx).await {
            Ok(()) => backoff = Duration::from_millis(500),
            Err(e) => {
                tracing::warn!(error = %e, "binance disconnected; reconnecting");
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(Duration::from_secs(30));
            }
        }
    }
}

async fn connect_and_pump(
    url: &str,
    lookup: &HashMap<String, String>,
    tx: &Sender<MarketEvent>,
) -> Result<()> {
    let (ws, _) = connect_async(url).await.context("binance connect")?;
    let (_write, mut read) = ws.split();
    tracing::info!("binance connected");

    while let Some(msg) = read.next().await {
        let msg = msg.context("binance read")?;
        let Message::Text(txt) = msg else { continue };
        let outer: serde_json::Value = match serde_json::from_str(&txt) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let data = &outer["data"];
        match data["e"].as_str() {
            Some("depthUpdate") => {
                if let Some(ev) = parse_depth(data, lookup) {
                    let _ = tx.send(ev).await;
                }
            }
            Some("trade") => {
                if let Some(ev) = parse_trade(data, lookup) {
                    let _ = tx.send(ev).await;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn levels(v: &serde_json::Value) -> Vec<PriceLevel> {
    v.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|pair| {
                    let p = pair.get(0)?.as_str()?.parse().ok()?;
                    let s = pair.get(1)?.as_str()?.parse().ok()?;
                    Some(PriceLevel { price: p, size: s })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn normalized<'a>(
    data: &serde_json::Value,
    lookup: &'a HashMap<String, String>,
) -> Option<&'a str> {
    let s = data["s"].as_str()?.to_lowercase();
    lookup.get(&s).map(|x| x.as_str())
}

fn parse_depth(data: &serde_json::Value, lookup: &HashMap<String, String>) -> Option<MarketEvent> {
    let symbol = normalized(data, lookup)?.to_string();
    Some(MarketEvent::Delta(BookDelta {
        exchange: "binance".into(),
        symbol,
        ts_exchange_ns: data["E"].as_i64().unwrap_or(0) * 1_000_000,
        ts_local_ns: now_ns(),
        first_seq: data["U"].as_u64().unwrap_or(0),
        last_seq: data["u"].as_u64().unwrap_or(0),
        bids: levels(&data["b"]),
        asks: levels(&data["a"]),
    }))
}

fn parse_trade(data: &serde_json::Value, lookup: &HashMap<String, String>) -> Option<MarketEvent> {
    let symbol = normalized(data, lookup)?.to_string();
    // m == buyer is maker  =>  taker (aggressor) is the seller (Ask side).
    let aggressor = match data["m"].as_bool() {
        Some(true) => Some(Side::Ask),
        Some(false) => Some(Side::Bid),
        None => None,
    };
    Some(MarketEvent::Trade(Trade {
        exchange: "binance".into(),
        symbol,
        ts_exchange_ns: data["T"].as_i64().unwrap_or(0) * 1_000_000,
        ts_local_ns: now_ns(),
        price: data["p"].as_str()?.parse().ok()?,
        size: data["q"].as_str()?.parse().ok()?,
        aggressor,
        trade_id: data["t"]
            .as_u64()
            .map(|t| t.to_string())
            .unwrap_or_default(),
    }))
}
