//! Shared, reconstructed book state served over gRPC.

use md_core::{MarketEvent, OrderBook, PriceLevel, Side};
use std::collections::HashMap;
use std::sync::RwLock;

#[derive(Default)]
pub struct BookStore {
    books: RwLock<HashMap<(String, String), OrderBook>>,
}

impl BookStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Fold an event into the relevant book. Trades don't mutate the book but
    /// are ignored here (they flow straight to Kafka/detector).
    pub fn apply(&self, ev: &MarketEvent) {
        let mut books = self.books.write().unwrap();
        let key = (ev.exchange().to_string(), ev.symbol().to_string());
        let book = books
            .entry(key)
            .or_insert_with(|| OrderBook::new(ev.exchange(), ev.symbol()));
        match ev {
            MarketEvent::Snapshot(s) => book.apply_snapshot(s),
            MarketEvent::Delta(d) => {
                book.apply_delta(d);
            }
            MarketEvent::Trade(_) => {}
        }
    }

    /// Top-`depth` levels per side for a symbol on a venue (0 = full).
    pub fn snapshot(
        &self,
        exchange: &str,
        symbol: &str,
        depth: usize,
    ) -> Option<(Vec<PriceLevel>, Vec<PriceLevel>, u64, i64)> {
        let books = self.books.read().unwrap();
        let book = books.get(&(exchange.to_string(), symbol.to_string()))?;
        let n = if depth == 0 { usize::MAX } else { depth };
        Some((
            book.top_levels(Side::Bid, n),
            book.top_levels(Side::Ask, n),
            book.last_seq,
            book.last_update_ns,
        ))
    }
}
