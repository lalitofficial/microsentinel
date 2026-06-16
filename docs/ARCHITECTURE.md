# Market Manipulation Surveillance Engine — Architecture

## The problem

Market manipulation — **spoofing** (placing large orders you intend to cancel),
**layering** (stacking fake liquidity on one side), **quote stuffing** (flooding
the book with add/cancel churn), **wash trading** and **momentum ignition** — is
a real, hard, adversarial problem. Exchanges and regulators (SEBI, SEC) staff
whole teams and buy expensive vendor systems to catch it. The signal lives in the
*microstructure*: the lifecycle of individual order-book levels at sub-millisecond
resolution, across many venues at once.

This project is a real-time surveillance engine that ingests **live public L2
order books and trade prints** from multiple crypto exchanges (free websocket
feeds, no paid API key), reconstructs each book, and runs streaming detectors that
flag manipulation-like patterns as they happen — with full audit trails for replay.

> Crypto venues are used because they expose free, high-volume, 24/7 L2 feeds, so
> the system genuinely runs on real data and is demoable on day one. The contracts
> and detectors are venue-agnostic and map directly onto equity microstructure.

## Why this architecture is *required*, not decorative

- **Throughput**: aggregate L2 depth + trades across venues is hundreds of
  thousands of messages/second. The hot path must be allocation-light → **Rust**.
- **Decoupling + replay**: detection, storage, and serving must scale and fail
  independently, and we must replay history to tune detectors → **Kafka/Redpanda**.
- **Time-series at scale**: store every tick/delta/alert and answer OLAP questions
  fast → **ClickHouse**.
- **Low-latency internal RPC**: the desk needs live book snapshots → **gRPC**.
- **Operate it**: many services, live 24/7 → **Kubernetes/Helm + Terraform** with
  **Prometheus/Grafana/OpenTelemetry** and **k6** load tests.

## Component map

| Service | Language | Responsibility |
|---|---|---|
| `services/ingestor` | Rust | Per-exchange WS clients, L2 book reconstruction, normalize → protobuf, produce to Kafka, gRPC book snapshots |
| `services/detector` | Rust | Consume market events, run streaming detectors, emit `Alert`s to Kafka + ClickHouse |
| `services/gateway` | Go | gRPC client to ingestor, consume alerts, read ClickHouse, serve REST + WebSocket to the desk |
| `app/` + `components/` | TypeScript / Next.js | Live order-book heatmap, alert tape, per-symbol surveillance panels |
| `src/microsentinel` | Python | Offline detector backtests on ClickHouse history, Azure-OpenAI alert explanations |

## Data flow

```
exchanges ──ws──▶ [ingestor:Rust] ──proto──▶ Kafka(md.book, md.trades, md.snapshots)
                       │ gRPC                      │
                       ▼                           ▼
                  [Next.js desk]            [detector:Rust] ──▶ Kafka(surveillance.alerts)
                       ▲                           │                    │
                       │ WS/REST                   ▼                    ▼
                  [gateway:Go] ◀───────────── ClickHouse ◀──────────────┘
                                              (trades, book_deltas, alerts, candles_1s)
```

## Topics & schemas

- Kafka topics: `md.book`, `md.trades`, `md.snapshots`, `surveillance.alerts`
- Wire format: protobuf (`proto/market_data.proto`, `proto/surveillance.proto`)
- ClickHouse: `surveillance.{trades, book_deltas, alerts, candles_1s}`

## Detectors (Phase 2)

| Detector | Signal |
|---|---|
| Spoofing | Large resting level (≫ median depth) cancelled within `T` ms without a trade crossing it |
| Layering | ≥ N fleeting levels stacked one-sided, imbalance spike then collapse |
| Quote stuffing | Add/cancel message rate per symbol exceeds rolling z-score threshold |
| Wash / ignition | Rapid alternating aggressive prints that move mid then revert within `T` |
| Cross-venue dislocation | Same asset's mid diverges across venues beyond fee band for `T` |

Each alert carries the feature vector that triggered it, so it is fully
auditable and replayable from `book_deltas` / `trades` in ClickHouse.

## Build phases

0. Contracts + data plane (this commit)
1. Rust ingestor (live feeds, book reconstruction, Kafka, gRPC, benches)
2. Rust detector (streaming detectors → alerts)
3. Go gateway + Next.js surveillance desk
4. Kubernetes/Helm + Terraform
5. Observability (OTel traces, Grafana dashboards) + k6 load tests
6. Python backtests + AI explanations, CI for all languages, docs
