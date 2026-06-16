"""Tests for the Python surveillance layer. Cross-checks the same detector
behaviour the Rust md-core tests assert, in a second language."""

from microsentinel.backtest import evaluate, generate_synthetic, replay
from microsentinel.detectors import (
    Alert,
    DetectorConfig,
    RollingStats,
    SurveillanceEngine,
)
from microsentinel.explain import explain_alert


def test_rolling_stats_zscore():
    rs = RollingStats(64)
    for _ in range(50):
        rs.push(1.0)
    rs.push(1.0)
    assert rs.zscore(1.0) == 0.0  # no dispersion
    rs2 = RollingStats(64)
    for i in range(50):
        rs2.push(float(i % 3))
    assert rs2.zscore(100.0) > 5.0  # far outlier


def test_synthetic_spoof_is_detected():
    events, labels = generate_synthetic(ticks=300, spoof_every=60)
    report = evaluate(events, labels)
    assert report.by_type.get("spoofing", 0) >= 1
    assert report.recall > 0.0
    assert report.precision > 0.0


def test_quiet_book_has_no_spoof_alerts():
    # spoof_every huge => no injection; steady churn must stay silent.
    events, _ = generate_synthetic(ticks=150, spoof_every=10_000)
    alerts = replay(events)
    assert all(a.kind != "spoofing" for a in alerts)


def test_cross_venue_dislocation():
    eng = SurveillanceEngine()
    eng.process({"kind": "delta", "exchange": "binance", "symbol": "BTC-USDT", "ts_ns": 0, "bids": [[100.0, 1.0]], "asks": [[100.02, 1.0]]})
    alerts = eng.process({"kind": "delta", "exchange": "okx", "symbol": "BTC-USDT", "ts_ns": 1000, "bids": [[101.0, 1.0]], "asks": [[101.02, 1.0]]})
    assert any(a.kind == "cross_venue" for a in alerts)


def test_explain_fallback_offline(monkeypatch):
    monkeypatch.delenv("AZURE_OPENAI_API_KEY", raising=False)
    monkeypatch.delenv("AZURE_OPENAI_ENDPOINT", raising=False)
    alert = Alert(
        kind="spoofing",
        severity="high",
        exchange="binance",
        symbol="BTC-USDT",
        ts_ns=0,
        score=0.8,
        explanation="Large bid cancelled in 150ms",
        features={"size_zscore": "7.2"},
    )
    text = explain_alert(alert)
    assert "spoofing" in text.lower()
    assert "BTC-USDT" in text
