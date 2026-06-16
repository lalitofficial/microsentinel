//! L2 order-book reconstruction with per-level lifecycle tracking.
//!
//! Beyond a normal price→size book, every level remembers when it first
//! appeared and its peak resting size. That lifecycle is exactly what the
//! spoofing/layering detectors need: a large level that appears and is
//! cancelled milliseconds later without trading is the core spoof signature.

use crate::event::{BookDelta, BookSnapshot, Nanos, PriceLevel, Side};
use ordered_float::OrderedFloat;
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
struct LevelMeta {
    size: f64,
    added_ns: Nanos,
    peak_size: f64,
}

/// Emitted for every level mutation so detectors can observe adds/cancels
/// without re-scanning the whole book.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelEvent {
    pub side: Side,
    pub price: f64,
    pub prev_size: f64,
    pub new_size: f64,
    pub added_ns: Nanos,
    pub peak_size: f64,
    pub now_ns: Nanos,
}

impl LevelEvent {
    pub fn is_add(&self) -> bool {
        self.prev_size == 0.0 && self.new_size > 0.0
    }
    pub fn is_remove(&self) -> bool {
        self.new_size == 0.0 && self.prev_size > 0.0
    }
    pub fn lifetime_ns(&self) -> Nanos {
        (self.now_ns - self.added_ns).max(0)
    }
    pub fn lifetime_ms(&self) -> f64 {
        self.lifetime_ns() as f64 / 1_000_000.0
    }
}

#[derive(Debug, Clone, Default)]
pub struct OrderBook {
    pub exchange: String,
    pub symbol: String,
    bids: BTreeMap<OrderedFloat<f64>, LevelMeta>,
    asks: BTreeMap<OrderedFloat<f64>, LevelMeta>,
    pub last_seq: u64,
    pub last_update_ns: Nanos,
}

impl OrderBook {
    pub fn new(exchange: impl Into<String>, symbol: impl Into<String>) -> Self {
        Self {
            exchange: exchange.into(),
            symbol: symbol.into(),
            ..Default::default()
        }
    }

    /// Reset the book from a full snapshot (re)subscribe anchor.
    pub fn apply_snapshot(&mut self, snap: &BookSnapshot) {
        self.bids.clear();
        self.asks.clear();
        for lvl in &snap.bids {
            if lvl.size > 0.0 {
                self.bids.insert(
                    OrderedFloat(lvl.price),
                    LevelMeta {
                        size: lvl.size,
                        added_ns: snap.ts_local_ns,
                        peak_size: lvl.size,
                    },
                );
            }
        }
        for lvl in &snap.asks {
            if lvl.size > 0.0 {
                self.asks.insert(
                    OrderedFloat(lvl.price),
                    LevelMeta {
                        size: lvl.size,
                        added_ns: snap.ts_local_ns,
                        peak_size: lvl.size,
                    },
                );
            }
        }
        self.last_seq = snap.seq;
        self.last_update_ns = snap.ts_local_ns;
    }

    /// Apply an incremental update, returning one [`LevelEvent`] per changed level.
    pub fn apply_delta(&mut self, d: &BookDelta) -> Vec<LevelEvent> {
        let now = d.ts_local_ns;
        let mut events = Vec::with_capacity(d.bids.len() + d.asks.len());
        for lvl in &d.bids {
            self.apply_level(Side::Bid, lvl, now, &mut events);
        }
        for lvl in &d.asks {
            self.apply_level(Side::Ask, lvl, now, &mut events);
        }
        self.last_seq = d.last_seq;
        self.last_update_ns = now;
        events
    }

    fn apply_level(&mut self, side: Side, lvl: &PriceLevel, now: Nanos, out: &mut Vec<LevelEvent>) {
        let map = match side {
            Side::Bid => &mut self.bids,
            Side::Ask => &mut self.asks,
        };
        let key = OrderedFloat(lvl.price);
        let prev = map.get(&key).map(|m| m.size).unwrap_or(0.0);

        if lvl.size <= 0.0 {
            if let Some(meta) = map.remove(&key) {
                out.push(LevelEvent {
                    side,
                    price: lvl.price,
                    prev_size: prev,
                    new_size: 0.0,
                    added_ns: meta.added_ns,
                    peak_size: meta.peak_size,
                    now_ns: now,
                });
            }
            return;
        }

        let (added_ns, peak_size) = match map.get_mut(&key) {
            Some(meta) => {
                meta.size = lvl.size;
                meta.peak_size = meta.peak_size.max(lvl.size);
                (meta.added_ns, meta.peak_size)
            }
            None => {
                map.insert(
                    key,
                    LevelMeta {
                        size: lvl.size,
                        added_ns: now,
                        peak_size: lvl.size,
                    },
                );
                (now, lvl.size)
            }
        };
        out.push(LevelEvent {
            side,
            price: lvl.price,
            prev_size: prev,
            new_size: lvl.size,
            added_ns,
            peak_size,
            now_ns: now,
        });
    }

    pub fn best_bid(&self) -> Option<(f64, f64)> {
        self.bids.iter().next_back().map(|(k, m)| (k.0, m.size))
    }

    pub fn best_ask(&self) -> Option<(f64, f64)> {
        self.asks.iter().next().map(|(k, m)| (k.0, m.size))
    }

    pub fn mid(&self) -> Option<f64> {
        match (self.best_bid(), self.best_ask()) {
            (Some((b, _)), Some((a, _))) => Some((b + a) / 2.0),
            _ => None,
        }
    }

    pub fn spread(&self) -> Option<f64> {
        match (self.best_bid(), self.best_ask()) {
            (Some((b, _)), Some((a, _))) => Some(a - b),
            _ => None,
        }
    }

    /// Best-level queue imbalance `I = (Q_b - Q_a)/(Q_b + Q_a)` in `[-1, 1]`.
    /// Gould & Bonart (2016): predicts the next mid move; `> 0` ⇒ buy pressure.
    pub fn best_imbalance(&self) -> Option<f64> {
        match (self.best_bid(), self.best_ask()) {
            (Some((_, qb)), Some((_, qa))) if qb + qa > 0.0 => Some((qb - qa) / (qb + qa)),
            _ => None,
        }
    }

    /// Depth-weighted queue imbalance over the top `n` levels per side. Captures
    /// pressure from large orders sitting behind the touch (spoof/layering).
    pub fn imbalance(&self, n: usize) -> Option<f64> {
        let qb = self.depth(Side::Bid, n);
        let qa = self.depth(Side::Ask, n);
        if qb + qa > 0.0 {
            Some((qb - qa) / (qb + qa))
        } else {
            None
        }
    }

    /// Micro-price (Stoikov 2018): the imbalance/spread-adjusted fair price
    /// `(P_b·Q_a + P_a·Q_b)/(Q_a + Q_b) = M + (S/2)·I`. A better short-horizon
    /// reference than the mid; used for spoof intent and cross-venue checks.
    pub fn microprice(&self) -> Option<f64> {
        match (self.best_bid(), self.best_ask()) {
            (Some((pb, qb)), Some((pa, qa))) if qa + qb > 0.0 => {
                Some((pb * qa + pa * qb) / (qa + qb))
            }
            _ => None,
        }
    }

    /// True if the book is crossed (bid >= ask) — should never happen on a
    /// correctly reconstructed book; used as a property-test invariant.
    pub fn is_crossed(&self) -> bool {
        matches!((self.best_bid(), self.best_ask()), (Some((b, _)), Some((a, _))) if b >= a)
    }

    /// Summed resting size of the top `n` levels on a side.
    pub fn depth(&self, side: Side, n: usize) -> f64 {
        match side {
            Side::Bid => self.bids.iter().rev().take(n).map(|(_, m)| m.size).sum(),
            Side::Ask => self.asks.iter().take(n).map(|(_, m)| m.size).sum(),
        }
    }

    pub fn level_count(&self, side: Side) -> usize {
        match side {
            Side::Bid => self.bids.len(),
            Side::Ask => self.asks.len(),
        }
    }

    /// Top `n` levels of a side, best price first.
    pub fn top_levels(&self, side: Side, n: usize) -> Vec<PriceLevel> {
        match side {
            Side::Bid => self
                .bids
                .iter()
                .rev()
                .take(n)
                .map(|(k, m)| PriceLevel {
                    price: k.0,
                    size: m.size,
                })
                .collect(),
            Side::Ask => self
                .asks
                .iter()
                .take(n)
                .map(|(k, m)| PriceLevel {
                    price: k.0,
                    size: m.size,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delta(bids: Vec<(f64, f64)>, asks: Vec<(f64, f64)>, seq: u64, ts: Nanos) -> BookDelta {
        BookDelta {
            exchange: "test".into(),
            symbol: "BTC-USDT".into(),
            ts_exchange_ns: ts,
            ts_local_ns: ts,
            first_seq: seq,
            last_seq: seq,
            bids: bids
                .into_iter()
                .map(|(p, s)| PriceLevel { price: p, size: s })
                .collect(),
            asks: asks
                .into_iter()
                .map(|(p, s)| PriceLevel { price: p, size: s })
                .collect(),
        }
    }

    #[test]
    fn best_and_mid() {
        let mut b = OrderBook::new("test", "BTC-USDT");
        b.apply_delta(&delta(
            vec![(100.0, 1.0), (99.0, 2.0)],
            vec![(101.0, 1.0), (102.0, 3.0)],
            1,
            0,
        ));
        assert_eq!(b.best_bid(), Some((100.0, 1.0)));
        assert_eq!(b.best_ask(), Some((101.0, 1.0)));
        assert_eq!(b.mid(), Some(100.5));
        assert_eq!(b.depth(Side::Bid, 2), 3.0);
        assert!(!b.is_crossed());
    }

    #[test]
    fn remove_level_and_lifecycle() {
        let mut b = OrderBook::new("test", "BTC-USDT");
        b.apply_delta(&delta(vec![(99.0, 5.0)], vec![], 1, 1_000_000));
        let ev = b.apply_delta(&delta(vec![(99.0, 0.0)], vec![], 2, 6_000_000));
        assert_eq!(ev.len(), 1);
        let e = ev[0];
        assert!(e.is_remove());
        assert_eq!(e.peak_size, 5.0);
        assert_eq!(e.lifetime_ms(), 5.0);
        assert_eq!(b.best_bid(), None);
    }

    #[test]
    fn peak_size_tracks_max() {
        let mut b = OrderBook::new("test", "BTC-USDT");
        b.apply_delta(&delta(vec![(99.0, 5.0)], vec![], 1, 0));
        b.apply_delta(&delta(vec![(99.0, 9.0)], vec![], 2, 10));
        let ev = b.apply_delta(&delta(vec![(99.0, 1.0)], vec![], 3, 20));
        assert_eq!(ev[0].peak_size, 9.0);
    }
}
