-- ClickHouse schema for the surveillance platform.
-- Hot path writes here from the detector/gateway; the desk reads OLAP queries.
-- DateTime64(9) gives nanosecond timestamps; LowCardinality + ZSTD keep the
-- tick firehose cheap on disk. Partition by day, TTL raw data after 7 days.

CREATE DATABASE IF NOT EXISTS surveillance;

-- Public trade prints, one row per trade.
CREATE TABLE IF NOT EXISTS surveillance.trades
(
    ts            DateTime64(9, 'UTC') CODEC(Delta, ZSTD(1)),
    ts_local      DateTime64(9, 'UTC') CODEC(Delta, ZSTD(1)),
    exchange      LowCardinality(String),
    symbol        LowCardinality(String),
    price         Float64 CODEC(ZSTD(1)),
    size          Float64 CODEC(ZSTD(1)),
    aggressor     Enum8('unknown' = 0, 'bid' = 1, 'ask' = 2),
    trade_id      String
)
ENGINE = MergeTree
PARTITION BY toYYYYMMDD(ts)
ORDER BY (symbol, exchange, ts)
TTL toDateTime(ts) + INTERVAL 7 DAY;

-- Flattened L2 deltas, one row per (level) change. Used to replay book
-- evolution and to audit spoofing/layering alerts after the fact.
CREATE TABLE IF NOT EXISTS surveillance.book_deltas
(
    ts            DateTime64(9, 'UTC') CODEC(Delta, ZSTD(1)),
    exchange      LowCardinality(String),
    symbol        LowCardinality(String),
    side          Enum8('bid' = 1, 'ask' = 2),
    price         Float64 CODEC(ZSTD(1)),
    size          Float64 CODEC(ZSTD(1)), -- 0 == level removed
    seq           UInt64 CODEC(Delta, ZSTD(1))
)
ENGINE = MergeTree
PARTITION BY toYYYYMMDD(ts)
ORDER BY (symbol, exchange, ts)
TTL toDateTime(ts) + INTERVAL 7 DAY;

-- Surveillance alerts. Kept 90 days for audit / model evaluation.
CREATE TABLE IF NOT EXISTS surveillance.alerts
(
    id            String,
    ts            DateTime64(9, 'UTC') CODEC(Delta, ZSTD(1)),
    type          Enum8('unknown'=0,'spoofing'=1,'layering'=2,'quote_stuffing'=3,
                        'wash_trade'=4,'momentum_ignition'=5,'cross_venue'=6),
    severity      Enum8('unknown'=0,'low'=1,'medium'=2,'high'=3,'critical'=4),
    exchange      LowCardinality(String),
    symbol        LowCardinality(String),
    score         Float64,
    explanation   String,
    features      Map(String, String)
)
ENGINE = MergeTree
PARTITION BY toYYYYMMDD(ts)
ORDER BY (symbol, type, ts)
TTL toDateTime(ts) + INTERVAL 90 DAY;

-- 1-second OHLCV rollup maintained incrementally from the trade firehose,
-- so the desk can chart history without scanning raw trades.
CREATE TABLE IF NOT EXISTS surveillance.candles_1s
(
    bucket        DateTime64(0, 'UTC'),
    exchange      LowCardinality(String),
    symbol        LowCardinality(String),
    open          AggregateFunction(argMin, Float64, DateTime64(9, 'UTC')),
    high          SimpleAggregateFunction(max, Float64),
    low           SimpleAggregateFunction(min, Float64),
    close         AggregateFunction(argMax, Float64, DateTime64(9, 'UTC')),
    volume        SimpleAggregateFunction(sum, Float64),
    trade_count   SimpleAggregateFunction(sum, UInt64)
)
ENGINE = AggregatingMergeTree
PARTITION BY toYYYYMMDD(bucket)
ORDER BY (symbol, exchange, bucket);

CREATE MATERIALIZED VIEW IF NOT EXISTS surveillance.candles_1s_mv
TO surveillance.candles_1s AS
SELECT
    toStartOfSecond(ts)                 AS bucket,
    exchange,
    symbol,
    argMinState(price, ts)              AS open,
    max(price)                          AS high,
    min(price)                          AS low,
    argMaxState(price, ts)              AS close,
    sum(size)                           AS volume,
    count()                             AS trade_count
FROM surveillance.trades
GROUP BY bucket, exchange, symbol;
