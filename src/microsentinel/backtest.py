"""Offline detector backtesting.

Replays recorded (or synthetic) market events through the Python
``SurveillanceEngine`` and scores detector quality (precision/recall) against
labelled manipulation. In production the events come from ClickHouse
(``book_deltas``/``trades``); here we also ship a synthetic generator so the
backtest is runnable with no infrastructure.
"""

from __future__ import annotations

import json
from collections import Counter
from dataclasses import dataclass

from .detectors import Alert, DetectorConfig, SurveillanceEngine

NS_PER_MS = 1_000_000


def load_events(path: str) -> list[dict]:
    """Load newline-delimited JSON events."""
    out: list[dict] = []
    with open(path, "r", encoding="utf-8") as fh:
        for line in fh:
            line = line.strip()
            if line:
                out.append(json.loads(line))
    return out


def _xorshift(seed: int):
    state = seed & 0xFFFFFFFFFFFFFFFF
    while True:
        state ^= (state << 13) & 0xFFFFFFFFFFFFFFFF
        state ^= state >> 7
        state ^= (state << 17) & 0xFFFFFFFFFFFFFFFF
        yield (state >> 11) / float(1 << 53)


def generate_synthetic(
    ticks: int = 400,
    seed: int = 0x9E3779B9,
    spoof_every: int = 60,
    exchange: str = "synthetic",
    symbol: str = "BTC-USDT",
) -> tuple[list[dict], list[int]]:
    """Return (events, spoof_label_timestamps). Mirrors the Rust synthetic feed:
    clean top-of-book churn with a large fleeting bid injected periodically."""
    rng = _xorshift(seed)
    events: list[dict] = []
    labels: list[int] = []
    mid = 30_000.0
    ts = 0
    prev_bid = prev_ask = None

    for i in range(ticks):
        ts += 50 * NS_PER_MS
        mid += (next(rng) - 0.5) * mid * 0.0002
        tick = mid * 0.00001
        bid, ask = mid - tick, mid + tick
        bids = [[bid, 0.5 + next(rng)]]
        asks = [[ask, 0.5 + next(rng)]]
        if prev_bid is not None and abs(prev_bid - bid) > 1e-9:
            bids.append([prev_bid, 0.0])
        if prev_ask is not None and abs(prev_ask - ask) > 1e-9:
            asks.append([prev_ask, 0.0])
        prev_bid, prev_ask = bid, ask
        events.append({"kind": "delta", "exchange": exchange, "symbol": symbol, "ts_ns": ts, "bids": bids, "asks": asks})

        if i % 4 == 0:
            events.append({"kind": "trade", "exchange": exchange, "symbol": symbol, "ts_ns": ts, "price": ask, "size": 0.2, "aggressor": "bid"})

        if i > 0 and i % spoof_every == 0:
            spoof = mid * (1 - 0.002)  # 20bps below mid
            t_add = ts + NS_PER_MS
            t_rem = t_add + 150 * NS_PER_MS
            events.append({"kind": "delta", "exchange": exchange, "symbol": symbol, "ts_ns": t_add, "bids": [[spoof, 75.0]], "asks": []})
            events.append({"kind": "delta", "exchange": exchange, "symbol": symbol, "ts_ns": t_rem, "bids": [[spoof, 0.0]], "asks": []})
            labels.append(t_rem)

    return events, labels


def replay(events: list[dict], cfg: DetectorConfig | None = None) -> list[Alert]:
    engine = SurveillanceEngine(cfg)
    alerts: list[Alert] = []
    for ev in events:
        alerts.extend(engine.process(ev))
    return alerts


@dataclass
class BacktestReport:
    total_events: int
    alerts: int
    by_type: dict
    precision: float
    recall: float

    def __str__(self) -> str:
        return (
            f"events={self.total_events} alerts={self.alerts} "
            f"by_type={self.by_type} precision={self.precision:.2f} recall={self.recall:.2f}"
        )


def evaluate(
    events: list[dict],
    labels: list[int],
    cfg: DetectorConfig | None = None,
    match_window_ms: float = 400.0,
) -> BacktestReport:
    """Replay and score spoofing alerts against labelled injection timestamps."""
    alerts = replay(events, cfg)
    spoof_alerts = [a for a in alerts if a.kind == "spoofing"]
    window = match_window_ms * NS_PER_MS

    matched_labels = set()
    true_pos = 0
    for a in spoof_alerts:
        hit = next(
            (lab for lab in labels if abs(a.ts_ns - lab) <= window and lab not in matched_labels),
            None,
        )
        if hit is not None:
            matched_labels.add(hit)
            true_pos += 1

    precision = true_pos / len(spoof_alerts) if spoof_alerts else 0.0
    recall = len(matched_labels) / len(labels) if labels else 0.0
    return BacktestReport(
        total_events=len(events),
        alerts=len(alerts),
        by_type=dict(Counter(a.kind for a in alerts)),
        precision=precision,
        recall=recall,
    )


def main() -> None:  # pragma: no cover
    evs, labs = generate_synthetic()
    print(evaluate(evs, labs))


if __name__ == "__main__":  # pragma: no cover
    main()
