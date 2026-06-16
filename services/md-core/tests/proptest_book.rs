//! Property tests: a reconstructed book must never cross and must keep its
//! sides correctly ordered, for any sequence of add/remove deltas.

use md_core::{BookDelta, OrderBook, PriceLevel, Side};
use proptest::prelude::*;

fn one_sided_delta(is_bid: bool, price: f64, size: f64, ts: i64) -> BookDelta {
    let (bids, asks) = if is_bid {
        (vec![PriceLevel { price, size }], vec![])
    } else {
        (vec![], vec![PriceLevel { price, size }])
    };
    BookDelta {
        exchange: "t".into(),
        symbol: "S".into(),
        ts_exchange_ns: ts,
        ts_local_ns: ts,
        first_seq: ts as u64,
        last_seq: ts as u64,
        bids,
        asks,
    }
}

proptest! {
    #[test]
    fn book_never_crosses_and_stays_ordered(
        ops in prop::collection::vec((any::<bool>(), 1u32..200, 0u32..50), 1..300)
    ) {
        let mut b = OrderBook::new("t", "S");
        let mut ts = 0i64;
        for (is_bid, price_raw, size_raw) in ops {
            ts += 1;
            // Bids live in (1, 2); asks live in (100, 102). Disjoint ⇒ a valid
            // book can never cross regardless of operation order.
            let price = if is_bid {
                1.0 + price_raw as f64 / 200.0
            } else {
                100.0 + price_raw as f64 / 100.0
            };
            b.apply_delta(&one_sided_delta(is_bid, price, size_raw as f64, ts));

            prop_assert!(!b.is_crossed());

            let bids = b.top_levels(Side::Bid, 8);
            for w in bids.windows(2) {
                prop_assert!(w[0].price > w[1].price, "bids must be strictly descending");
                prop_assert!(w[0].size > 0.0);
            }
            let asks = b.top_levels(Side::Ask, 8);
            for w in asks.windows(2) {
                prop_assert!(w[0].price < w[1].price, "asks must be strictly ascending");
                prop_assert!(w[0].size > 0.0);
            }
        }
    }
}
