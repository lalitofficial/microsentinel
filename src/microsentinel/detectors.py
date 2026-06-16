"""Pure-Python port of the streaming spoofing/cross-venue detectors in
``services/md-core``. No third-party deps so it runs anywhere CI does.

Event dicts:
    {"kind": "delta", "exchange", "symbol", "ts_ns", "bids": [[p,s]], "asks": [[p,s]]}
    {"kind": "trade", "exchange", "symbol", "ts_ns", "price", "size", "aggressor"}
"""

from __future__ import annotations

from collections import deque
from dataclasses import dataclass, field
from typing import Deque


class RollingStats:
    """Fixed-window mean/std/z-score in O(1)."""

    def __init__(self, window: int) -> None:
        self.window = max(1, window)
        self.buf: Deque[float] = deque()
        self.sum = 0.0
        self.sumsq = 0.0

    def push(self, x: float) -> None:
        self.buf.append(x)
        self.sum += x
        self.sumsq += x * x
        if len(self.buf) > self.window:
            old = self.buf.popleft()
            self.sum -= old
            self.sumsq -= old * old

    def __len__(self) -> int:
        return len(self.buf)

    def mean(self) -> float:
        return self.sum / len(self.buf) if self.buf else 0.0

    def std(self) -> float:
        n = len(self.buf)
        if n < 2:
            return 0.0
        m = self.mean()
        return max(0.0, self.sumsq / n - m * m) ** 0.5

    def zscore(self, x: float) -> float:
        s = self.std()
        return 0.0 if s <= 1e-12 else (x - self.mean()) / s


@dataclass
class _Level:
    size: float
    added_ns: int
    peak: float


class OrderBook:
    def __init__(self, exchange: str, symbol: str) -> None:
        self.exchange = exchange
        self.symbol = symbol
        self.bids: dict[float, _Level] = {}
        self.asks: dict[float, _Level] = {}

    def best_bid(self) -> float | None:
        return max(self.bids) if self.bids else None

    def best_ask(self) -> float | None:
        return min(self.asks) if self.asks else None

    def mid(self) -> float | None:
        b, a = self.best_bid(), self.best_ask()
        return (a + b) / 2 if b is not None and a is not None else None

    def depth(self, side: str, n: int) -> float:
        book = self.bids if side == "bid" else self.asks
        prices = sorted(book, reverse=(side == "bid"))[:n]
        return sum(book[p].size for p in prices)

    def microprice(self) -> float | None:
        """Stoikov micro-price (P_b·Q_a + P_a·Q_b)/(Q_a+Q_b) = M + (S/2)·I."""
        b, a = self.best_bid(), self.best_ask()
        if b is None or a is None:
            return None
        qb, qa = self.bids[b].size, self.asks[a].size
        return (b * qa + a * qb) / (qa + qb) if qa + qb > 0 else None

    def imbalance(self, n: int) -> float | None:
        """Depth-weighted queue imbalance (Gould & Bonart), in [-1, 1]."""
        qb, qa = self.depth("bid", n), self.depth("ask", n)
        return (qb - qa) / (qb + qa) if qb + qa > 0 else None

    def apply_delta(self, bids, asks, now_ns) -> list[dict]:
        events: list[dict] = []
        for side, levels in (("bid", bids), ("ask", asks)):
            book = self.bids if side == "bid" else self.asks
            for price, size in levels:
                prev = book[price].size if price in book else 0.0
                if size <= 0.0:
                    if price in book:
                        lv = book.pop(price)
                        events.append(_ev(side, price, prev, 0.0, lv.added_ns, lv.peak, now_ns))
                else:
                    if price in book:
                        lv = book[price]
                        lv.size = size
                        lv.peak = max(lv.peak, size)
                        events.append(_ev(side, price, prev, size, lv.added_ns, lv.peak, now_ns))
                    else:
                        book[price] = _Level(size, now_ns, size)
                        events.append(_ev(side, price, prev, size, now_ns, size, now_ns))
        return events


def _ev(side, price, prev, new, added_ns, peak, now_ns) -> dict:
    return {
        "side": side,
        "price": price,
        "prev": prev,
        "new": new,
        "added_ns": added_ns,
        "peak": peak,
        "now_ns": now_ns,
        "is_add": prev == 0.0 and new > 0.0,
        "is_remove": new == 0.0 and prev > 0.0,
        "lifetime_ms": max(0, now_ns - added_ns) / 1e6,
    }


@dataclass
class DetectorConfig:
    max_lifetime_ms: float = 1500.0
    size_depth_ratio: float = 0.8  # order as a fraction of same-side depth
    min_distance_bps: float = 3.0
    max_distance_bps: float = 150.0
    depth_levels: int = 10
    cross_venue_bps: float = 25.0
    cooldown_ms: float = 1000.0
    stats_window: int = 512
    warmup: int = 30


@dataclass
class Alert:
    kind: str
    severity: str
    exchange: str
    symbol: str
    ts_ns: int
    score: float
    explanation: str
    features: dict = field(default_factory=dict)


def _bps(price: float, mid: float) -> float:
    return 0.0 if mid <= 0 else abs(price - mid) / mid * 1e4


class _SymbolState:
    def __init__(self, exchange, symbol, cfg: DetectorConfig):
        self.book = OrderBook(exchange, symbol)
        self.add_sizes = RollingStats(cfg.stats_window)
        self.recent_trades: Deque[dict] = deque()
        self.cooldowns: dict[str, int] = {}

    def cooled(self, kind: str, now: int, cfg: DetectorConfig) -> bool:
        cd = int(cfg.cooldown_ms * 1e6)
        last = self.cooldowns.get(kind)
        if last is not None and now - last < cd:
            return False
        self.cooldowns[kind] = now
        return True

    def traded_through(self, le: dict) -> bool:
        for t in self.recent_trades:
            if le["added_ns"] <= t["ts_ns"] <= le["now_ns"]:
                if (le["side"] == "bid" and t["price"] <= le["price"]) or (
                    le["side"] == "ask" and t["price"] >= le["price"]
                ):
                    return True
        return False


class SurveillanceEngine:
    def __init__(self, cfg: DetectorConfig | None = None) -> None:
        self.cfg = cfg or DetectorConfig()
        self.states: dict[tuple[str, str], _SymbolState] = {}
        self.venue_mids: dict[str, dict[str, tuple[float, int]]] = {}
        self.cross_cd: dict[str, int] = {}

    def process(self, ev: dict) -> list[Alert]:
        cfg = self.cfg
        key = (ev["exchange"], ev["symbol"])
        st = self.states.get(key)
        if st is None:
            st = _SymbolState(ev["exchange"], ev["symbol"], cfg)
            self.states[key] = st

        alerts: list[Alert] = []
        if ev["kind"] == "trade":
            st.recent_trades.append(ev)
            while st.recent_trades and ev["ts_ns"] - st.recent_trades[0]["ts_ns"] > 5_000_000_000:
                st.recent_trades.popleft()
            return alerts

        if ev["kind"] != "delta":
            return alerts

        for le in st.book.apply_delta(ev.get("bids", []), ev.get("asks", []), ev["ts_ns"]):
            a = self._fleeting(st, le)
            if a:
                alerts.append(a)

        alerts.extend(self._cross_venue(ev))
        return alerts

    def _fleeting(self, st: _SymbolState, le: dict) -> Alert | None:
        cfg = self.cfg
        if le["is_add"]:
            st.add_sizes.push(le["new"])
            return None
        if not le["is_remove"] or len(st.add_sizes) < cfg.warmup:
            return None
        reference = st.book.microprice() or st.book.mid()
        if reference is None:
            return None
        depth = st.book.depth(le["side"], cfg.depth_levels)
        ratio = le["peak"] / (le["peak"] + max(0.0, depth))
        if ratio < cfg.size_depth_ratio:
            return None
        dist = _bps(le["price"], reference)
        if not (cfg.min_distance_bps <= dist <= cfg.max_distance_bps):
            return None
        if le["lifetime_ms"] > cfg.max_lifetime_ms or st.traded_through(le):
            return None
        if not st.cooled("spoofing", le["now_ns"], cfg):
            return None
        z = max(0.0, st.add_sizes.zscore(le["peak"]))
        size_extremity = min(1.0, z / (z + 4.0))
        score = min(1.0, (size_extremity + ratio) / 2.0)
        imbalance = st.book.imbalance(cfg.depth_levels) or 0.0
        return Alert(
            kind="spoofing",
            severity="high" if score >= 0.66 else "medium",
            exchange=st.book.exchange,
            symbol=st.book.symbol,
            ts_ns=le["now_ns"],
            score=score,
            explanation=(
                f"Oversized {le['side']} order ({le['peak']:.4f}, {ratio * 100:.0f}% of side) "
                f"cancelled in {le['lifetime_ms']:.0f}ms, {dist:.0f}bps off micro-price, never traded"
            ),
            features={
                "peak_size": f"{le['peak']:.4f}",
                "size_depth_ratio": f"{ratio:.3f}",
                "distance_bps": f"{dist:.1f}",
                "lifetime_ms": f"{le['lifetime_ms']:.1f}",
                "queue_imbalance": f"{imbalance:.3f}",
            },
        )

    def _cross_venue(self, ev: dict) -> list[Alert]:
        key = (ev["exchange"], ev["symbol"])
        mp = self.states[key].book.microprice()
        if mp is None:
            return []
        now = ev["ts_ns"]
        per = self.venue_mids.setdefault(ev["symbol"], {})
        per[ev["exchange"]] = (mp, now)
        fresh = [m for (m, ts) in per.values() if now - ts < 2_000_000_000]
        if len(fresh) < 2:
            return []
        lo, hi = min(fresh), max(fresh)
        div = (hi - lo) / lo * 1e4
        if div <= self.cfg.cross_venue_bps:
            return []
        cd = int(self.cfg.cooldown_ms * 1e6)
        last = self.cross_cd.get(ev["symbol"])
        if last is not None and now - last < cd:
            return []
        self.cross_cd[ev["symbol"]] = now
        return [
            Alert(
                kind="cross_venue",
                severity="high",
                exchange="multi",
                symbol=ev["symbol"],
                ts_ns=now,
                score=min(1.0, div / (div + 50.0)),
                explanation=f"Micro-price diverges {div:.1f}bps across {len(fresh)} venues",
                features={"divergence_bps": f"{div:.1f}", "venues": str(len(fresh))},
            )
        ]
