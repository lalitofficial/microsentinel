use criterion::{black_box, criterion_group, criterion_main, Criterion};
use md_core::{BookDelta, MarketEvent, PriceLevel, SurveillanceEngine};

fn make_delta(i: u64) -> MarketEvent {
    let base = 100.0 + (i % 7) as f64 * 0.01;
    MarketEvent::Delta(BookDelta {
        exchange: "binance".into(),
        symbol: "BTC-USDT".into(),
        ts_exchange_ns: i as i64,
        ts_local_ns: i as i64,
        first_seq: i,
        last_seq: i,
        bids: vec![
            PriceLevel {
                price: base - 0.01,
                size: (i % 5) as f64,
            },
            PriceLevel {
                price: base - 0.02,
                size: 2.0,
            },
        ],
        asks: vec![
            PriceLevel {
                price: base + 0.01,
                size: (i % 3) as f64,
            },
            PriceLevel {
                price: base + 0.02,
                size: 1.5,
            },
        ],
    })
}

fn bench_engine(c: &mut Criterion) {
    c.bench_function("engine_process_delta", |b| {
        let mut e = SurveillanceEngine::with_defaults();
        let mut i = 0u64;
        b.iter(|| {
            e.process(black_box(&make_delta(i)));
            i += 1;
        });
    });
}

criterion_group!(benches, bench_engine);
criterion_main!(benches);
