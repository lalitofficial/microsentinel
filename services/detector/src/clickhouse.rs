//! ClickHouse writer. Raw trades and book deltas are batched (high volume);
//! alerts are written individually (low volume). Timestamps map to DateTime64(9).

use anyhow::Result;
use clickhouse::{Client, Row};
use md_core::{Alert, BookDelta, Side, Trade};
use serde::Serialize;
use std::collections::HashMap;
use tokio::sync::Mutex;

fn odt(ns: i64) -> time::OffsetDateTime {
    time::OffsetDateTime::from_unix_timestamp_nanos(ns as i128)
        .unwrap_or(time::OffsetDateTime::UNIX_EPOCH)
}

fn side_code(s: Side) -> i8 {
    match s {
        Side::Bid => 1,
        Side::Ask => 2,
    }
}

#[derive(Row, Serialize)]
struct TradeRow {
    #[serde(with = "clickhouse::serde::time::datetime64::nanos")]
    ts: time::OffsetDateTime,
    #[serde(with = "clickhouse::serde::time::datetime64::nanos")]
    ts_local: time::OffsetDateTime,
    exchange: String,
    symbol: String,
    price: f64,
    size: f64,
    aggressor: i8,
    trade_id: String,
}

#[derive(Row, Serialize)]
struct BookDeltaRow {
    #[serde(with = "clickhouse::serde::time::datetime64::nanos")]
    ts: time::OffsetDateTime,
    exchange: String,
    symbol: String,
    side: i8,
    price: f64,
    size: f64,
    seq: u64,
}

#[derive(Row, Serialize)]
struct AlertRow {
    id: String,
    #[serde(with = "clickhouse::serde::time::datetime64::nanos")]
    ts: time::OffsetDateTime,
    #[serde(rename = "type")]
    kind: String,
    severity: String,
    exchange: String,
    symbol: String,
    score: f64,
    explanation: String,
    features: HashMap<String, String>,
}

pub struct Writer {
    client: Option<Client>,
    trades: Mutex<Vec<TradeRow>>,
    deltas: Mutex<Vec<BookDeltaRow>>,
}

const FLUSH_AT: usize = 2_000;

impl Writer {
    pub fn new(url: &str, user: &str, password: &str, db: &str, enabled: bool) -> Self {
        let client = enabled.then(|| {
            Client::default()
                .with_url(url)
                .with_user(user)
                .with_password(password)
                .with_database(db)
        });
        Self {
            client,
            trades: Mutex::new(Vec::new()),
            deltas: Mutex::new(Vec::new()),
        }
    }

    pub async fn push_trade(&self, t: &Trade) {
        if self.client.is_none() {
            return;
        }
        let mut buf = self.trades.lock().await;
        buf.push(TradeRow {
            ts: odt(t.ts_exchange_ns.max(t.ts_local_ns)),
            ts_local: odt(t.ts_local_ns),
            exchange: t.exchange.clone(),
            symbol: t.symbol.clone(),
            price: t.price,
            size: t.size,
            aggressor: t.aggressor.map(side_code).unwrap_or(0),
            trade_id: t.trade_id.clone(),
        });
        let full = buf.len() >= FLUSH_AT;
        drop(buf);
        if full {
            let _ = self.flush_trades().await;
        }
    }

    pub async fn push_delta(&self, d: &BookDelta) {
        if self.client.is_none() {
            return;
        }
        let mut buf = self.deltas.lock().await;
        for lvl in &d.bids {
            buf.push(BookDeltaRow {
                ts: odt(d.ts_local_ns),
                exchange: d.exchange.clone(),
                symbol: d.symbol.clone(),
                side: 1,
                price: lvl.price,
                size: lvl.size,
                seq: d.last_seq,
            });
        }
        for lvl in &d.asks {
            buf.push(BookDeltaRow {
                ts: odt(d.ts_local_ns),
                exchange: d.exchange.clone(),
                symbol: d.symbol.clone(),
                side: 2,
                price: lvl.price,
                size: lvl.size,
                seq: d.last_seq,
            });
        }
        let full = buf.len() >= FLUSH_AT;
        drop(buf);
        if full {
            let _ = self.flush_deltas().await;
        }
    }

    pub async fn insert_alert(&self, a: &Alert) -> Result<()> {
        let Some(client) = &self.client else {
            return Ok(());
        };
        let mut insert = client.insert("alerts")?;
        insert
            .write(&AlertRow {
                id: a.id.clone(),
                ts: odt(a.ts_ns),
                kind: a.kind.as_str().to_string(),
                severity: a.severity.as_str().to_string(),
                exchange: a.exchange.clone(),
                symbol: a.symbol.clone(),
                score: a.score,
                explanation: a.explanation.clone(),
                features: a.features.clone().into_iter().collect(),
            })
            .await?;
        insert.end().await?;
        Ok(())
    }

    async fn flush_trades(&self) -> Result<()> {
        let Some(client) = &self.client else {
            return Ok(());
        };
        let batch: Vec<TradeRow> = std::mem::take(&mut *self.trades.lock().await);
        if batch.is_empty() {
            return Ok(());
        }
        let mut insert = client.insert("trades")?;
        for row in &batch {
            insert.write(row).await?;
        }
        insert.end().await?;
        metrics::counter!("detector_clickhouse_trades_total").increment(batch.len() as u64);
        Ok(())
    }

    async fn flush_deltas(&self) -> Result<()> {
        let Some(client) = &self.client else {
            return Ok(());
        };
        let batch: Vec<BookDeltaRow> = std::mem::take(&mut *self.deltas.lock().await);
        if batch.is_empty() {
            return Ok(());
        }
        let mut insert = client.insert("book_deltas")?;
        for row in &batch {
            insert.write(row).await?;
        }
        insert.end().await?;
        metrics::counter!("detector_clickhouse_deltas_total").increment(batch.len() as u64);
        Ok(())
    }

    pub async fn flush(&self) {
        if let Err(e) = self.flush_trades().await {
            tracing::warn!(error = %e, "flush trades failed");
        }
        if let Err(e) = self.flush_deltas().await {
            tracing::warn!(error = %e, "flush deltas failed");
        }
    }
}
