# Résumé bullets

**Real-Time Market Manipulation Surveillance Engine** — *Rust, Go, Kafka (Redpanda), ClickHouse, gRPC, Kubernetes/Helm, Terraform, Prometheus/Grafana/OpenTelemetry, Next.js*

Pick 3–4 lines depending on the role.

### Default (full-stack / systems)
- Built a low-latency, event-driven engine that ingests **live multi-exchange L2 order books** and detects **spoofing, layering, quote-stuffing, wash-trading, and cross-venue dislocations** in real time on a **Rust → Kafka → ClickHouse** pipeline.
- Wrote the hot path in **Rust**: streaming order-book reconstruction with per-level lifecycle tracking and online detectors processing an order-book update in **~0.6 µs (≈1.6M updates/sec/core)**, verified with Criterion benchmarks and `proptest` invariants.
- Designed the system around **Kafka (Redpanda)** for decoupled replay, **ClickHouse** (DateTime64 ns, MergeTree + TTL, aggregating MVs) for the tick/alert store, and **gRPC/protobuf** contracts shared across Rust and a **Go** WebSocket gateway feeding a **Next.js** live desk.
- Made it cloud-native: containerized every service, packaged a **Helm** chart (validated with `kubeconform`), provisioned **GKE + Artifact Registry** with **Terraform**, and instrumented **Prometheus/Grafana + OpenTelemetry** with **k6** load tests.
- Hardened detector quality with an offline backtester achieving **1.00 precision / 1.00 recall** on labelled synthetic manipulation, plus a cross-language Python detector port and CI across **Rust, Go, Python, and TypeScript**.

### Quant / fintech emphasis
- Engineered a real-time market-microstructure surveillance system detecting order-book manipulation across venues, quoting alerts with the exact feature vector (size z-score, level lifetime, distance-from-mid) for full auditability and replay from ClickHouse.
- Achieved **sub-microsecond per-event** detection in Rust (Criterion-measured ~0.6 µs), property-tested book reconstruction, and **1.00/1.00** precision-recall on labelled synthetic spoofing.

### Platform / infra emphasis
- Shipped a polyglot (Rust/Go/Python/TS) streaming platform on **Kubernetes** with **Helm + Terraform (GKE)**, **Kafka/Redpanda**, **ClickHouse**, **Prometheus/Grafana/OpenTelemetry**, and **k6** load testing — CI builds and tests all four languages plus the rendered manifests on every push.

---

### Verified facts behind the numbers
| Claim | How it's backed |
|---|---|
| ~0.6 µs/event, ~1.6M updates/sec/core | `cargo bench -p md-core` (Criterion): `engine_process_delta` ≈ 614 ns |
| Book never crosses | `proptest` over random delta sequences (`services/md-core/tests`) |
| 1.00 precision / 1.00 recall | `python -m microsentinel.backtest` on labelled synthetic |
| Builds + tests in 4 languages | `.github/workflows/ci.yml` (rust / go / python / frontend / deploy-validate) |
| Manifests valid | `helm lint` + `kubeconform` on rendered chart + data-plane |

> Be ready to whiteboard any of these: how the spoof detector avoids false positives
> (traded-through check + rolling z-score + cooldown), why Kafka sits between detect and store,
> and how ClickHouse aggregating MVs build the 1s candles.
