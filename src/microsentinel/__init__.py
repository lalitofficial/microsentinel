"""Offline surveillance analysis: a pure-Python port of the Rust detectors for
backtesting against recorded ClickHouse history, plus an LLM alert explainer.

The detector logic mirrors `services/md-core` so historical replays and CI cross-
check the same behaviour in a second language.
"""

from .detectors import (
    Alert,
    DetectorConfig,
    OrderBook,
    SurveillanceEngine,
)

__all__ = ["Alert", "DetectorConfig", "OrderBook", "SurveillanceEngine"]
