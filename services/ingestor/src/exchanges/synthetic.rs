//! Synthetic feed for offline demos, load tests, and CI: a believable book with
//! a random walk plus deliberately injected spoofing so the full pipeline (and
//! the desk) lights up with alerts when real exchanges are unreachable.

use super::now_ns;
use anyhow::Result;
use md_core::{BookDelta, MarketEvent, PriceLevel, Trade};
use std::time::Duration;
use tokio::sync::mpsc::Sender;

/// Tiny xorshift PRNG — deterministic, no dependency, good enough for fixtures.
struct Rng(u64);
impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[allow(clippy::manual_is_multiple_of)]
pub async fn run(symbols: Vec<String>, tx: Sender<MarketEvent>) -> Result<()> {
    let symbol = symbols
        .first()
        .cloned()
        .unwrap_or_else(|| "BTC-USDT".into());
    let mut rng = Rng(0x9E3779B97F4A7C15);
    let mut mid = 30_000.0_f64;
    let mut seq = 0u64;
    let mut tick: u64 = 0;
    tracing::info!(%symbol, "synthetic feed started");

    loop {
        tick += 1;
        seq += 1;
        // Random-walk the mid.
        mid += (rng.unit() - 0.5) * mid * 0.0002;
        let tick_size = mid * 0.00001;

        // Steady top-of-book churn (small sizes establish the baseline).
        let bid = mid - tick_size;
        let ask = mid + tick_size;
        let _ = tx
            .send(MarketEvent::Delta(BookDelta {
                exchange: "synthetic".into(),
                symbol: symbol.clone(),
                ts_exchange_ns: 0,
                ts_local_ns: now_ns(),
                first_seq: seq,
                last_seq: seq,
                bids: vec![PriceLevel {
                    price: bid,
                    size: 0.5 + rng.unit(),
                }],
                asks: vec![PriceLevel {
                    price: ask,
                    size: 0.5 + rng.unit(),
                }],
            }))
            .await;

        // Occasional trade at the touch.
        if tick % 4 == 0 {
            let _ = tx
                .send(MarketEvent::Trade(Trade {
                    exchange: "synthetic".into(),
                    symbol: symbol.clone(),
                    ts_exchange_ns: 0,
                    ts_local_ns: now_ns(),
                    price: if rng.unit() > 0.5 { ask } else { bid },
                    size: 0.1 + rng.unit() * 0.3,
                    aggressor: None,
                    trade_id: tick.to_string(),
                }))
                .await;
        }

        // Inject a spoof every ~3s: a huge bid 20bps below mid, cancelled 150ms
        // later without trading. The detector should flag this.
        if tick % 60 == 0 {
            let spoof_price = mid * (1.0 - 0.002);
            seq += 1;
            let _ = tx
                .send(MarketEvent::Delta(BookDelta {
                    exchange: "synthetic".into(),
                    symbol: symbol.clone(),
                    ts_exchange_ns: 0,
                    ts_local_ns: now_ns(),
                    first_seq: seq,
                    last_seq: seq,
                    bids: vec![PriceLevel {
                        price: spoof_price,
                        size: 75.0,
                    }],
                    asks: vec![],
                }))
                .await;
            tokio::time::sleep(Duration::from_millis(150)).await;
            seq += 1;
            let _ = tx
                .send(MarketEvent::Delta(BookDelta {
                    exchange: "synthetic".into(),
                    symbol: symbol.clone(),
                    ts_exchange_ns: 0,
                    ts_local_ns: now_ns(),
                    first_seq: seq,
                    last_seq: seq,
                    bids: vec![PriceLevel {
                        price: spoof_price,
                        size: 0.0,
                    }],
                    asks: vec![],
                }))
                .await;
        }

        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}
