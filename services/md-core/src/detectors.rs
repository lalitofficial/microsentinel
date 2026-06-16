//! Streaming manipulation detectors, grounded in market-microstructure research
//! (see `docs/MICROSTRUCTURE.md`). Each detector sits on the order-flow substrate
//! — queue imbalance (Gould & Bonart), micro-price (Stoikov), and order-flow
//! imbalance (Cont, Kukanov & Stoikov) — rather than raw size heuristics.
//!
//! [`SurveillanceEngine`] keeps per-(exchange, symbol) state, ingests a
//! [`MarketEvent`] stream, and returns [`Alert`]s. Everything is online and
//! allocation-light; every alert carries the feature vector that triggered it.

use crate::alert::{Alert, AlertType, Severity};
use crate::book::{LevelEvent, OrderBook};
use crate::event::{MarketEvent, Nanos, Side, Trade};
use crate::stats::{benford_chi_square, round_fraction, RateCounter, RollingStats};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, VecDeque};

#[derive(Debug, Clone)]
pub struct DetectorConfig {
    /// Cancel within this many ms of placement = "fleeting".
    pub max_lifetime_ms: f64,
    /// Order size as a fraction of same-side depth above which it's "unbalanced"
    /// (Do & Putniņš): `size/(size+depth) >= this`.
    pub size_depth_ratio: f64,
    /// Manipulation distance band from the micro-price, in bps.
    pub min_distance_bps: f64,
    pub max_distance_bps: f64,
    /// Levels per side used for depth-weighted imbalance.
    pub depth_levels: usize,
    /// Micro-price drift (bps) toward the order's side that counts as full intent.
    pub intent_drift_bps: f64,
    /// Window to cluster fleeting cancels into a layering event.
    pub layering_window_ms: f64,
    pub layering_count: usize,
    /// Quote-stuffing: message-rate window, floor, order-to-trade ratio, z-score.
    pub stuffing_window_ms: i64,
    pub stuffing_min_rate: usize,
    pub otr_threshold: f64,
    pub stuffing_zscore: f64,
    /// Wash/ignition trade-clustering window and counts/thresholds.
    pub wash_window_ms: i64,
    pub wash_count: usize,
    pub wash_round_fraction: f64,
    pub benford_chi2: f64,
    /// Cross-venue micro-price divergence (bps).
    pub cross_venue_bps: f64,
    /// Per-(symbol, alert-type) cooldown.
    pub cooldown_ms: f64,
    /// Rolling-stats window and warmup; OFI decay per event.
    pub stats_window: usize,
    pub warmup: usize,
    pub ofi_decay: f64,
}

impl Default for DetectorConfig {
    fn default() -> Self {
        Self {
            max_lifetime_ms: 1500.0,
            size_depth_ratio: 0.8,
            min_distance_bps: 3.0,
            max_distance_bps: 150.0,
            depth_levels: 10,
            intent_drift_bps: 5.0,
            layering_window_ms: 2000.0,
            layering_count: 3,
            stuffing_window_ms: 1000,
            stuffing_min_rate: 200,
            otr_threshold: 50.0,
            stuffing_zscore: 3.0,
            wash_window_ms: 1500,
            wash_count: 6,
            wash_round_fraction: 0.8,
            benford_chi2: 26.0,
            cross_venue_bps: 25.0,
            cooldown_ms: 1000.0,
            stats_window: 512,
            warmup: 30,
            ofi_decay: 0.99,
        }
    }
}

fn distance_bps(price: f64, reference: f64) -> f64 {
    if reference <= 0.0 {
        0.0
    } else {
        (price - reference).abs() / reference * 10_000.0
    }
}

/// One side's contribution to order-flow imbalance (Cont, Kukanov & Stoikov),
/// comparing the previous and current best level. 0 if either is absent.
fn ofi_term(prev: Option<(f64, f64)>, curr: Option<(f64, f64)>, is_bid: bool) -> f64 {
    let (Some((pp, pq)), Some((cp, cq))) = (prev, curr) else {
        return 0.0;
    };
    match cp.partial_cmp(&pp) {
        Some(Ordering::Greater) => {
            if is_bid {
                cq
            } else {
                -pq
            }
        }
        Some(Ordering::Less) => {
            if is_bid {
                -pq
            } else {
                cq
            }
        }
        _ => cq - pq, // unchanged price (or NaN): net size change
    }
}

#[allow(clippy::too_many_arguments)]
fn mk_alert(
    next_id: &mut u64,
    kind: AlertType,
    severity: Severity,
    exchange: &str,
    symbol: &str,
    ts: Nanos,
    score: f64,
    explanation: String,
    features: BTreeMap<String, String>,
) -> Alert {
    let id = format!("{}:{}:{}", symbol, kind.as_str(), *next_id);
    *next_id += 1;
    Alert {
        id,
        kind,
        severity,
        exchange: exchange.to_string(),
        symbol: symbol.to_string(),
        ts_ns: ts,
        score: score.clamp(0.0, 1.0),
        explanation,
        features,
    }
}

struct SymbolState {
    book: OrderBook,
    add_sizes: RollingStats,
    recent_trades: VecDeque<Trade>,
    micro_hist: VecDeque<(Nanos, f64)>,
    fleeting_bid: VecDeque<Nanos>,
    fleeting_ask: VecDeque<Nanos>,
    msg_rate: RateCounter,
    trade_rate: RateCounter,
    rate_stats: RollingStats,
    wash_window: VecDeque<Trade>,
    ofi: f64,
    prev_bid: Option<(f64, f64)>,
    prev_ask: Option<(f64, f64)>,
    cooldowns: HashMap<AlertType, Nanos>,
}

impl SymbolState {
    fn new(exchange: &str, symbol: &str, cfg: &DetectorConfig) -> Self {
        Self {
            book: OrderBook::new(exchange, symbol),
            add_sizes: RollingStats::new(cfg.stats_window),
            recent_trades: VecDeque::new(),
            micro_hist: VecDeque::new(),
            fleeting_bid: VecDeque::new(),
            fleeting_ask: VecDeque::new(),
            msg_rate: RateCounter::new(cfg.stuffing_window_ms * 1_000_000),
            trade_rate: RateCounter::new(cfg.stuffing_window_ms * 1_000_000),
            rate_stats: RollingStats::new(cfg.stats_window),
            wash_window: VecDeque::new(),
            ofi: 0.0,
            prev_bid: None,
            prev_ask: None,
            cooldowns: HashMap::new(),
        }
    }

    fn cooled_down(&mut self, kind: AlertType, now: Nanos, cfg: &DetectorConfig) -> bool {
        let cd = (cfg.cooldown_ms * 1_000_000.0) as Nanos;
        match self.cooldowns.get(&kind) {
            Some(&last) if now - last < cd => false,
            _ => {
                self.cooldowns.insert(kind, now);
                true
            }
        }
    }

    fn traded_through(&self, le: &LevelEvent) -> bool {
        self.recent_trades.iter().any(|t| {
            t.ts_local_ns >= le.added_ns
                && t.ts_local_ns <= le.now_ns
                && match le.side {
                    Side::Bid => t.price <= le.price,
                    Side::Ask => t.price >= le.price,
                }
        })
    }

    fn push_micro(&mut self, now: Nanos) {
        if let Some(mp) = self.book.microprice() {
            self.micro_hist.push_back((now, mp));
            while self
                .micro_hist
                .front()
                .is_some_and(|(t, _)| now - t > 5_000_000_000)
            {
                self.micro_hist.pop_front();
            }
        }
    }

    fn micro_at(&self, ts: Nanos) -> Option<f64> {
        self.micro_hist
            .iter()
            .rev()
            .find(|(t, _)| *t <= ts)
            .map(|(_, m)| *m)
    }

    fn micro_extent(&self, from: Nanos, to: Nanos) -> Option<(f64, f64)> {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        let mut seen = false;
        for (t, m) in &self.micro_hist {
            if *t >= from && *t <= to {
                lo = lo.min(*m);
                hi = hi.max(*m);
                seen = true;
            }
        }
        seen.then_some((lo, hi))
    }

    /// Micro-price drift toward the order's side during its life — the abandoned
    /// price-move that signals spoofing intent (Fabre & Challet; Stoikov).
    fn intent_score(&self, le: &LevelEvent, cfg: &DetectorConfig) -> f64 {
        let Some(mp_add) = self.micro_at(le.added_ns) else {
            return 0.0;
        };
        let Some((lo, hi)) = self.micro_extent(le.added_ns, le.now_ns) else {
            return 0.0;
        };
        if mp_add <= 0.0 {
            return 0.0;
        }
        let drift_bps = match le.side {
            Side::Bid => (hi - mp_add) / mp_add * 10_000.0,
            Side::Ask => (mp_add - lo) / mp_add * 10_000.0,
        };
        (drift_bps / cfg.intent_drift_bps).clamp(0.0, 1.0)
    }

    fn on_level_event(
        &mut self,
        cfg: &DetectorConfig,
        le: LevelEvent,
        next_id: &mut u64,
    ) -> Option<Alert> {
        if le.is_add() {
            self.add_sizes.push(le.new_size);
            return None;
        }
        if !le.is_remove() || self.add_sizes.len() < cfg.warmup {
            return None;
        }

        let reference = self.book.microprice().or_else(|| self.book.mid())?;
        let depth = self.book.depth(le.side, cfg.depth_levels);
        // How much the order skewed its side of the book.
        let ratio = le.peak_size / (le.peak_size + depth.max(0.0));
        if ratio < cfg.size_depth_ratio {
            return None;
        }
        let dist = distance_bps(le.price, reference);
        if !(cfg.min_distance_bps..=cfg.max_distance_bps).contains(&dist) {
            return None;
        }
        if le.lifetime_ms() > cfg.max_lifetime_ms || self.traded_through(&le) {
            return None;
        }

        // Soft confidence: size extremity + imbalance contribution + intent.
        let z = self.add_sizes.zscore(le.peak_size).max(0.0);
        let size_extremity = (z / (z + 4.0)).clamp(0.0, 1.0);
        let intent = self.intent_score(&le, cfg);
        let score = ((size_extremity + ratio + intent) / 3.0).clamp(0.0, 1.0);

        let window = (cfg.layering_window_ms * 1_000_000.0) as Nanos;
        let dq = match le.side {
            Side::Bid => &mut self.fleeting_bid,
            Side::Ask => &mut self.fleeting_ask,
        };
        dq.push_back(le.now_ns);
        while dq.front().is_some_and(|&t| le.now_ns - t > window) {
            dq.pop_front();
        }
        let cluster = dq.len();

        let imbalance = self.book.imbalance(cfg.depth_levels).unwrap_or(0.0);
        let mut features = BTreeMap::new();
        features.insert("peak_size".into(), format!("{:.4}", le.peak_size));
        features.insert("size_depth_ratio".into(), format!("{ratio:.3}"));
        features.insert("distance_bps".into(), format!("{dist:.1}"));
        features.insert("lifetime_ms".into(), format!("{:.1}", le.lifetime_ms()));
        features.insert("queue_imbalance".into(), format!("{imbalance:.3}"));
        features.insert("ofi".into(), format!("{:.2}", self.ofi));
        features.insert("intent".into(), format!("{intent:.2}"));
        features.insert("side".into(), format!("{:?}", le.side));

        if cluster >= cfg.layering_count {
            if !self.cooled_down(AlertType::Layering, le.now_ns, cfg) {
                return None;
            }
            Some(mk_alert(
                next_id,
                AlertType::Layering,
                Severity::High,
                &self.book.exchange,
                &self.book.symbol,
                le.now_ns,
                (score + 0.1).min(1.0),
                format!(
                    "{} fleeting oversized cancels on the {:?} side within {:.0}ms (layering)",
                    cluster, le.side, cfg.layering_window_ms
                ),
                features,
            ))
        } else {
            if !self.cooled_down(AlertType::Spoofing, le.now_ns, cfg) {
                return None;
            }
            let severity = if score >= 0.66 {
                Severity::High
            } else {
                Severity::Medium
            };
            Some(mk_alert(
                next_id,
                AlertType::Spoofing,
                severity,
                &self.book.exchange,
                &self.book.symbol,
                le.now_ns,
                score,
                format!(
                    "Oversized {:?} order ({:.4}, {:.0}% of side) cancelled in {:.0}ms, {:.0}bps off micro-price, never traded",
                    le.side, le.peak_size, ratio * 100.0, le.lifetime_ms(), dist
                ),
                features,
            ))
        }
    }

    /// Quote stuffing: order-to-trade ratio spike with a message-rate z-score
    /// (Egginton, Van Ness & Van Ness 2016).
    fn on_rate(
        &mut self,
        cfg: &DetectorConfig,
        n_events: usize,
        now: Nanos,
        next_id: &mut u64,
    ) -> Option<Alert> {
        let mut msgs = 0;
        for _ in 0..n_events {
            msgs = self.msg_rate.observe(now);
        }
        if msgs < cfg.stuffing_min_rate || self.rate_stats.len() < cfg.warmup {
            self.rate_stats.push(msgs as f64);
            return None;
        }
        let trades = self.trade_rate.count().max(1);
        let otr = msgs as f64 / trades as f64;
        let z = self.rate_stats.zscore(msgs as f64);
        self.rate_stats.push(msgs as f64);

        if z < cfg.stuffing_zscore
            || otr < cfg.otr_threshold
            || !self.cooled_down(AlertType::QuoteStuffing, now, cfg)
        {
            return None;
        }
        let mut features = BTreeMap::new();
        features.insert("msgs_per_window".into(), msgs.to_string());
        features.insert("order_to_trade_ratio".into(), format!("{otr:.1}"));
        features.insert("rate_zscore".into(), format!("{z:.2}"));
        Some(mk_alert(
            next_id,
            AlertType::QuoteStuffing,
            Severity::Medium,
            &self.book.exchange,
            &self.book.symbol,
            now,
            (z / (z + 4.0)).clamp(0.0, 1.0),
            format!("Order-to-trade ratio {otr:.0} with rate z={z:.1} ({msgs} msgs/window)"),
            features,
        ))
    }

    /// Wash / momentum-ignition from the trade tape (Cong et al. 2021):
    /// distributional (Benford + round-number clustering) plus structural tests.
    fn on_trade(&mut self, cfg: &DetectorConfig, trade: Trade, next_id: &mut u64) -> Vec<Alert> {
        let now = trade.ts_local_ns;
        self.trade_rate.observe(now);
        self.recent_trades.push_back(trade.clone());
        while self
            .recent_trades
            .front()
            .is_some_and(|t| now - t.ts_local_ns > 5_000_000_000)
        {
            self.recent_trades.pop_front();
        }

        let window = cfg.wash_window_ms * 1_000_000;
        self.wash_window.push_back(trade);
        while self
            .wash_window
            .front()
            .is_some_and(|t| now - t.ts_local_ns > window)
        {
            self.wash_window.pop_front();
        }
        if self.wash_window.len() < cfg.wash_count {
            return Vec::new();
        }

        let sizes: Vec<f64> = self.wash_window.iter().map(|t| t.size).collect();
        let prices: Vec<f64> = self.wash_window.iter().map(|t| t.price).collect();
        let pmin = prices.iter().cloned().fold(f64::INFINITY, f64::min);
        let pmax = prices.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let mid = ((pmin + pmax) / 2.0).max(f64::EPSILON);
        let band_bps = (pmax - pmin) / mid * 10_000.0;

        let round_frac = round_fraction(&sizes);
        let benford = benford_chi_square(&sizes, cfg.wash_count).unwrap_or(0.0);
        let aggressors: Vec<Option<Side>> = self.wash_window.iter().map(|t| t.aggressor).collect();
        let alternations = aggressors
            .windows(2)
            .filter(|w| matches!((w[0], w[1]), (Some(a), Some(b)) if a != b))
            .count();

        let distributional = round_frac >= cfg.wash_round_fraction || benford >= cfg.benford_chi2;
        let mut out = Vec::new();

        if band_bps <= 2.0 && (alternations >= cfg.wash_count - 1 || distributional) {
            if self.cooled_down(AlertType::WashTrade, now, cfg) {
                let mut features = BTreeMap::new();
                features.insert("trades".into(), self.wash_window.len().to_string());
                features.insert("band_bps".into(), format!("{band_bps:.2}"));
                features.insert("round_fraction".into(), format!("{round_frac:.2}"));
                features.insert("benford_chi2".into(), format!("{benford:.1}"));
                features.insert("alternations".into(), alternations.to_string());
                out.push(mk_alert(
                    next_id,
                    AlertType::WashTrade,
                    Severity::High,
                    &self.book.exchange,
                    &self.book.symbol,
                    now,
                    0.7,
                    format!(
                        "{} prints in a {:.1}bps band — round-size {:.0}%, Benford χ²={:.0} (wash-like)",
                        self.wash_window.len(), band_bps, round_frac * 100.0, benford
                    ),
                    features,
                ));
            }
        } else if aggressors
            .iter()
            .all(|a| a.is_some() && *a == aggressors[0])
            && band_bps > cfg.min_distance_bps
            && self.cooled_down(AlertType::MomentumIgnition, now, cfg)
        {
            let mut features = BTreeMap::new();
            features.insert("trades".into(), self.wash_window.len().to_string());
            features.insert("move_bps".into(), format!("{band_bps:.1}"));
            out.push(mk_alert(
                next_id,
                AlertType::MomentumIgnition,
                Severity::Medium,
                &self.book.exchange,
                &self.book.symbol,
                now,
                0.6,
                format!(
                    "{} one-sided aggressive prints moved price {band_bps:.1}bps (ignition)",
                    self.wash_window.len()
                ),
                features,
            ));
        }
        out
    }
}

pub struct SurveillanceEngine {
    cfg: DetectorConfig,
    states: HashMap<(String, String), SymbolState>,
    venue_mids: HashMap<String, HashMap<String, (f64, Nanos)>>,
    cross_cooldown: HashMap<String, Nanos>,
    next_id: u64,
}

impl SurveillanceEngine {
    pub fn new(cfg: DetectorConfig) -> Self {
        Self {
            cfg,
            states: HashMap::new(),
            venue_mids: HashMap::new(),
            cross_cooldown: HashMap::new(),
            next_id: 0,
        }
    }

    pub fn with_defaults() -> Self {
        Self::new(DetectorConfig::default())
    }

    pub fn process(&mut self, ev: &MarketEvent) -> Vec<Alert> {
        let SurveillanceEngine {
            cfg,
            states,
            venue_mids,
            cross_cooldown,
            next_id,
        } = self;

        let key = (ev.exchange().to_string(), ev.symbol().to_string());
        let state = states
            .entry(key)
            .or_insert_with(|| SymbolState::new(ev.exchange(), ev.symbol(), cfg));

        let mut alerts = Vec::new();
        match ev {
            MarketEvent::Snapshot(s) => {
                state.book.apply_snapshot(s);
                state.push_micro(s.ts_local_ns);
            }
            MarketEvent::Delta(d) => {
                let events = state.book.apply_delta(d);
                // Update order-flow imbalance from the best-level transition.
                let cb = state.book.best_bid();
                let ca = state.book.best_ask();
                let term = ofi_term(state.prev_bid, cb, true) - ofi_term(state.prev_ask, ca, false);
                state.ofi = state.ofi * cfg.ofi_decay + term;
                state.prev_bid = cb;
                state.prev_ask = ca;
                state.push_micro(d.ts_local_ns);

                let n = events.len();
                for le in events {
                    if let Some(a) = state.on_level_event(cfg, le, next_id) {
                        alerts.push(a);
                    }
                }
                if let Some(a) = state.on_rate(cfg, n, d.ts_local_ns, next_id) {
                    alerts.push(a);
                }
            }
            MarketEvent::Trade(t) => {
                alerts.extend(state.on_trade(cfg, t.clone(), next_id));
            }
        }

        // Cross-venue micro-price dislocation.
        if let Some(micro) = state.book.microprice() {
            let sym = ev.symbol().to_string();
            let now = ev.ts_local_ns();
            let per_venue = venue_mids.entry(sym.clone()).or_default();
            per_venue.insert(ev.exchange().to_string(), (micro, now));
            let fresh: Vec<f64> = per_venue
                .values()
                .filter(|(_, ts)| now - ts < 2_000_000_000)
                .map(|(m, _)| *m)
                .collect();
            if fresh.len() >= 2 {
                let lo = fresh.iter().cloned().fold(f64::INFINITY, f64::min);
                let hi = fresh.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                let div_bps = (hi - lo) / lo * 10_000.0;
                let cd = (cfg.cooldown_ms * 1_000_000.0) as Nanos;
                let fire = cross_cooldown
                    .get(&sym)
                    .map(|&l| now - l >= cd)
                    .unwrap_or(true);
                if div_bps > cfg.cross_venue_bps && fire {
                    cross_cooldown.insert(sym.clone(), now);
                    let mut features = BTreeMap::new();
                    features.insert("divergence_bps".into(), format!("{div_bps:.1}"));
                    features.insert("venues".into(), fresh.len().to_string());
                    alerts.push(mk_alert(
                        next_id,
                        AlertType::CrossVenueDislocation,
                        Severity::High,
                        "multi",
                        &sym,
                        now,
                        (div_bps / (div_bps + 50.0)).clamp(0.0, 1.0),
                        format!(
                            "Micro-price diverges {div_bps:.1}bps across {} venues",
                            fresh.len()
                        ),
                        features,
                    ));
                }
            }
        }

        alerts
    }

    pub fn book(&self, exchange: &str, symbol: &str) -> Option<&OrderBook> {
        self.states
            .get(&(exchange.to_string(), symbol.to_string()))
            .map(|s| &s.book)
    }

    /// Current rolling order-flow imbalance for a symbol on a venue.
    pub fn ofi(&self, exchange: &str, symbol: &str) -> Option<f64> {
        self.states
            .get(&(exchange.to_string(), symbol.to_string()))
            .map(|s| s.ofi)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{BookDelta, PriceLevel};

    fn d(bids: Vec<(f64, f64)>, asks: Vec<(f64, f64)>, seq: u64, ts: Nanos) -> MarketEvent {
        MarketEvent::Delta(BookDelta {
            exchange: "binance".into(),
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
        })
    }

    #[test]
    fn spoof_fires_on_oversized_fleeting_cancel() {
        let mut e = SurveillanceEngine::with_defaults();
        e.process(&d(vec![(99.99, 1.0)], vec![(100.01, 1.0)], 1, 0));
        let mut ts = 1_000_000;
        for i in 0..60 {
            e.process(&d(
                vec![(99.5, 1.0 + (i % 3) as f64 * 0.1)],
                vec![],
                10 + i,
                ts,
            ));
            e.process(&d(vec![(99.5, 0.0)], vec![], 10 + i, ts + 100_000));
            ts += 1_000_000;
        }
        let add_ts = ts;
        e.process(&d(vec![(99.0, 500.0)], vec![], 9000, add_ts));
        let alerts = e.process(&d(vec![(99.0, 0.0)], vec![], 9001, add_ts + 200_000));
        assert!(
            alerts
                .iter()
                .any(|a| a.kind == AlertType::Spoofing || a.kind == AlertType::Layering),
            "expected spoofing/layering, got {alerts:?}"
        );
    }

    #[test]
    fn steady_book_is_quiet() {
        let mut e = SurveillanceEngine::with_defaults();
        let mut ts = 0;
        let mut any = false;
        for i in 0..200 {
            let a = e.process(&d(vec![(99.99, 1.0)], vec![(100.01, 1.0)], i, ts));
            any |= !a.is_empty();
            ts += 1_000_000;
        }
        assert!(!any, "steady book should not raise alerts");
    }

    #[test]
    fn microprice_tracks_imbalance() {
        let mut e = SurveillanceEngine::with_defaults();
        e.process(&d(vec![(100.0, 9.0)], vec![(100.10, 1.0)], 1, 0));
        let book = e.book("binance", "BTC-USDT").unwrap();
        let mp = book.microprice().unwrap();
        // Heavy bid ⇒ micro-price pulled toward the ask (up from mid 100.05).
        assert!(mp > 100.05, "microprice {mp} should exceed mid 100.05");
        assert!(book.best_imbalance().unwrap() > 0.0);
    }

    #[test]
    fn cross_venue_dislocation_fires() {
        let mut e = SurveillanceEngine::with_defaults();
        e.process(&MarketEvent::Delta(BookDelta {
            exchange: "binance".into(),
            symbol: "BTC-USDT".into(),
            ts_exchange_ns: 0,
            ts_local_ns: 0,
            first_seq: 1,
            last_seq: 1,
            bids: vec![PriceLevel {
                price: 100.0,
                size: 1.0,
            }],
            asks: vec![PriceLevel {
                price: 100.02,
                size: 1.0,
            }],
        }));
        let alerts = e.process(&MarketEvent::Delta(BookDelta {
            exchange: "okx".into(),
            symbol: "BTC-USDT".into(),
            ts_exchange_ns: 1000,
            ts_local_ns: 1000,
            first_seq: 1,
            last_seq: 1,
            bids: vec![PriceLevel {
                price: 101.0,
                size: 1.0,
            }],
            asks: vec![PriceLevel {
                price: 101.02,
                size: 1.0,
            }],
        }));
        assert!(alerts
            .iter()
            .any(|a| a.kind == AlertType::CrossVenueDislocation));
    }
}
