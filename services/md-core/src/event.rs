//! Normalized market-data domain types. Mirror of `proto/market_data.proto`
//! but plain Rust so the core has no protobuf/codegen dependency.

use serde::{Deserialize, Serialize};

/// Nanosecond Unix timestamp.
pub type Nanos = i64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    Bid,
    Ask,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PriceLevel {
    pub price: f64,
    /// Resting quantity. `0.0` in a delta means "remove this level".
    pub size: f64,
}

/// Incremental L2 update. Levels are absolute set/remove (Binance/OKX style).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BookDelta {
    pub exchange: String,
    pub symbol: String,
    pub ts_exchange_ns: Nanos,
    pub ts_local_ns: Nanos,
    pub first_seq: u64,
    pub last_seq: u64,
    pub bids: Vec<PriceLevel>,
    pub asks: Vec<PriceLevel>,
}

/// Full L2 snapshot used as a recovery anchor for delta consumers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BookSnapshot {
    pub exchange: String,
    pub symbol: String,
    pub ts_local_ns: Nanos,
    pub seq: u64,
    pub bids: Vec<PriceLevel>,
    pub asks: Vec<PriceLevel>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trade {
    pub exchange: String,
    pub symbol: String,
    pub ts_exchange_ns: Nanos,
    pub ts_local_ns: Nanos,
    pub price: f64,
    pub size: f64,
    pub aggressor: Option<Side>,
    pub trade_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum MarketEvent {
    Delta(BookDelta),
    Snapshot(BookSnapshot),
    Trade(Trade),
}

impl MarketEvent {
    pub fn exchange(&self) -> &str {
        match self {
            MarketEvent::Delta(d) => &d.exchange,
            MarketEvent::Snapshot(s) => &s.exchange,
            MarketEvent::Trade(t) => &t.exchange,
        }
    }

    pub fn symbol(&self) -> &str {
        match self {
            MarketEvent::Delta(d) => &d.symbol,
            MarketEvent::Snapshot(s) => &s.symbol,
            MarketEvent::Trade(t) => &t.symbol,
        }
    }

    pub fn ts_local_ns(&self) -> Nanos {
        match self {
            MarketEvent::Delta(d) => d.ts_local_ns,
            MarketEvent::Snapshot(s) => s.ts_local_ns,
            MarketEvent::Trade(t) => t.ts_local_ns,
        }
    }
}
