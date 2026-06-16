//! Coinbase Exchange adapter. The `level2_batch` channel delivers an initial
//! snapshot in-stream followed by `l2update` diffs, and `matches` delivers
//! trades — so no REST snapshot sync is needed. Product ids match our
//! normalized symbols (e.g. `BTC-USDT`).

use super::now_ns;
use anyhow::{Context, Result};
use futures_util::{SinkExt, StreamExt};
use md_core::{BookDelta, BookSnapshot, MarketEvent, PriceLevel, Side, Trade};
use std::time::Duration;
use tokio::sync::mpsc::Sender;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

const WS_URL: &str = "wss://ws-feed.exchange.coinbase.com";

pub async fn run(symbols: Vec<String>, tx: Sender<MarketEvent>) -> Result<()> {
    let mut backoff = Duration::from_millis(500);
    loop {
        match connect_and_pump(&symbols, &tx).await {
            Ok(()) => backoff = Duration::from_millis(500),
            Err(e) => {
                tracing::warn!(error = %e, "coinbase disconnected; reconnecting");
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(Duration::from_secs(30));
            }
        }
    }
}

async fn connect_and_pump(symbols: &[String], tx: &Sender<MarketEvent>) -> Result<()> {
    let (mut ws, _) = connect_async(WS_URL).await.context("coinbase connect")?;
    let sub = serde_json::json!({
        "type": "subscribe",
        "product_ids": symbols,
        "channels": ["level2_batch", "matches"],
    });
    ws.send(Message::Text(sub.to_string())).await?;
    tracing::info!("coinbase connected");
    let (_write, mut read) = ws.split();

    while let Some(msg) = read.next().await {
        let Message::Text(txt) = msg.context("coinbase read")? else {
            continue;
        };
        let v: serde_json::Value = match serde_json::from_str(&txt) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let symbol = v["product_id"].as_str().unwrap_or_default().to_string();
        match v["type"].as_str() {
            Some("snapshot") => {
                let _ = tx
                    .send(MarketEvent::Snapshot(BookSnapshot {
                        exchange: "coinbase".into(),
                        symbol,
                        ts_local_ns: now_ns(),
                        seq: 0,
                        bids: pairs(&v["bids"]),
                        asks: pairs(&v["asks"]),
                    }))
                    .await;
            }
            Some("l2update") => {
                let (mut bids, mut asks) = (Vec::new(), Vec::new());
                if let Some(changes) = v["changes"].as_array() {
                    for c in changes {
                        let side = c.get(0).and_then(|x| x.as_str()).unwrap_or("");
                        let price = c
                            .get(1)
                            .and_then(|x| x.as_str())
                            .and_then(|s| s.parse().ok());
                        let size = c
                            .get(2)
                            .and_then(|x| x.as_str())
                            .and_then(|s| s.parse().ok());
                        if let (Some(price), Some(size)) = (price, size) {
                            let lvl = PriceLevel { price, size };
                            match side {
                                "buy" => bids.push(lvl),
                                "sell" => asks.push(lvl),
                                _ => {}
                            }
                        }
                    }
                }
                let _ = tx
                    .send(MarketEvent::Delta(BookDelta {
                        exchange: "coinbase".into(),
                        symbol,
                        ts_exchange_ns: 0,
                        ts_local_ns: now_ns(),
                        first_seq: 0,
                        last_seq: 0,
                        bids,
                        asks,
                    }))
                    .await;
            }
            Some("match") | Some("last_match") => {
                let aggressor = match v["side"].as_str() {
                    Some("buy") => Some(Side::Ask),  // resting bid hit by a seller
                    Some("sell") => Some(Side::Bid), // resting ask hit by a buyer
                    _ => None,
                };
                if let (Some(price), Some(size)) = (
                    v["price"].as_str().and_then(|s| s.parse().ok()),
                    v["size"].as_str().and_then(|s| s.parse().ok()),
                ) {
                    let _ = tx
                        .send(MarketEvent::Trade(Trade {
                            exchange: "coinbase".into(),
                            symbol,
                            ts_exchange_ns: 0,
                            ts_local_ns: now_ns(),
                            price,
                            size,
                            aggressor,
                            trade_id: v["trade_id"]
                                .as_i64()
                                .map(|t| t.to_string())
                                .unwrap_or_default(),
                        }))
                        .await;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn pairs(v: &serde_json::Value) -> Vec<PriceLevel> {
    v.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|p| {
                    Some(PriceLevel {
                        price: p.get(0)?.as_str()?.parse().ok()?,
                        size: p.get(1)?.as_str()?.parse().ok()?,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}
