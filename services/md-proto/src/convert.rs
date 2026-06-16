//! Conversions between `md-core` domain types and generated protobuf types.

use crate::marketdata::v1 as pb;
use crate::surveillance::v1 as sv;
use md_core::{alert as ca, event as core};

fn side_to_pb(s: core::Side) -> i32 {
    match s {
        core::Side::Bid => pb::Side::Bid as i32,
        core::Side::Ask => pb::Side::Ask as i32,
    }
}

fn aggressor_to_pb(s: Option<core::Side>) -> i32 {
    s.map(side_to_pb).unwrap_or(pb::Side::Unspecified as i32)
}

fn aggressor_from_pb(v: i32) -> Option<core::Side> {
    match pb::Side::try_from(v) {
        Ok(pb::Side::Bid) => Some(core::Side::Bid),
        Ok(pb::Side::Ask) => Some(core::Side::Ask),
        _ => None,
    }
}

fn pl_to_pb(p: &core::PriceLevel) -> pb::PriceLevel {
    pb::PriceLevel {
        price: p.price,
        size: p.size,
    }
}

fn pl_from_pb(p: &pb::PriceLevel) -> core::PriceLevel {
    core::PriceLevel {
        price: p.price,
        size: p.size,
    }
}

pub fn delta_to_pb(d: &core::BookDelta) -> pb::BookDelta {
    pb::BookDelta {
        exchange: d.exchange.clone(),
        symbol: d.symbol.clone(),
        ts_exchange_ns: d.ts_exchange_ns,
        ts_local_ns: d.ts_local_ns,
        first_seq: d.first_seq,
        last_seq: d.last_seq,
        bids: d.bids.iter().map(pl_to_pb).collect(),
        asks: d.asks.iter().map(pl_to_pb).collect(),
    }
}

pub fn delta_from_pb(d: pb::BookDelta) -> core::BookDelta {
    core::BookDelta {
        exchange: d.exchange,
        symbol: d.symbol,
        ts_exchange_ns: d.ts_exchange_ns,
        ts_local_ns: d.ts_local_ns,
        first_seq: d.first_seq,
        last_seq: d.last_seq,
        bids: d.bids.iter().map(pl_from_pb).collect(),
        asks: d.asks.iter().map(pl_from_pb).collect(),
    }
}

pub fn snap_to_pb(s: &core::BookSnapshot) -> pb::BookSnapshot {
    pb::BookSnapshot {
        exchange: s.exchange.clone(),
        symbol: s.symbol.clone(),
        ts_local_ns: s.ts_local_ns,
        seq: s.seq,
        bids: s.bids.iter().map(pl_to_pb).collect(),
        asks: s.asks.iter().map(pl_to_pb).collect(),
    }
}

pub fn snap_from_pb(s: pb::BookSnapshot) -> core::BookSnapshot {
    core::BookSnapshot {
        exchange: s.exchange,
        symbol: s.symbol,
        ts_local_ns: s.ts_local_ns,
        seq: s.seq,
        bids: s.bids.iter().map(pl_from_pb).collect(),
        asks: s.asks.iter().map(pl_from_pb).collect(),
    }
}

pub fn trade_to_pb(t: &core::Trade) -> pb::Trade {
    pb::Trade {
        exchange: t.exchange.clone(),
        symbol: t.symbol.clone(),
        ts_exchange_ns: t.ts_exchange_ns,
        ts_local_ns: t.ts_local_ns,
        price: t.price,
        size: t.size,
        aggressor: aggressor_to_pb(t.aggressor),
        trade_id: t.trade_id.clone(),
    }
}

pub fn trade_from_pb(t: pb::Trade) -> core::Trade {
    core::Trade {
        exchange: t.exchange,
        symbol: t.symbol,
        ts_exchange_ns: t.ts_exchange_ns,
        ts_local_ns: t.ts_local_ns,
        price: t.price,
        size: t.size,
        aggressor: aggressor_from_pb(t.aggressor),
        trade_id: t.trade_id,
    }
}

pub fn event_to_pb(ev: &core::MarketEvent) -> pb::MarketEvent {
    use pb::market_event::Event;
    let event = match ev {
        core::MarketEvent::Delta(d) => Event::Delta(delta_to_pb(d)),
        core::MarketEvent::Snapshot(s) => Event::Snapshot(snap_to_pb(s)),
        core::MarketEvent::Trade(t) => Event::Trade(trade_to_pb(t)),
    };
    pb::MarketEvent { event: Some(event) }
}

pub fn event_from_pb(ev: pb::MarketEvent) -> Option<core::MarketEvent> {
    use pb::market_event::Event;
    Some(match ev.event? {
        Event::Delta(d) => core::MarketEvent::Delta(delta_from_pb(d)),
        Event::Snapshot(s) => core::MarketEvent::Snapshot(snap_from_pb(s)),
        Event::Trade(t) => core::MarketEvent::Trade(trade_from_pb(t)),
    })
}

fn alert_type_to_pb(t: ca::AlertType) -> i32 {
    let v = match t {
        ca::AlertType::Spoofing => sv::AlertType::Spoofing,
        ca::AlertType::Layering => sv::AlertType::Layering,
        ca::AlertType::QuoteStuffing => sv::AlertType::QuoteStuffing,
        ca::AlertType::WashTrade => sv::AlertType::WashTrade,
        ca::AlertType::MomentumIgnition => sv::AlertType::MomentumIgnition,
        ca::AlertType::CrossVenueDislocation => sv::AlertType::CrossVenueDislocation,
    };
    v as i32
}

fn severity_to_pb(s: ca::Severity) -> i32 {
    let v = match s {
        ca::Severity::Low => sv::Severity::Low,
        ca::Severity::Medium => sv::Severity::Medium,
        ca::Severity::High => sv::Severity::High,
        ca::Severity::Critical => sv::Severity::Critical,
    };
    v as i32
}

pub fn alert_to_pb(a: &ca::Alert) -> sv::Alert {
    sv::Alert {
        id: a.id.clone(),
        r#type: alert_type_to_pb(a.kind),
        severity: severity_to_pb(a.severity),
        exchange: a.exchange.clone(),
        symbol: a.symbol.clone(),
        ts_ns: a.ts_ns,
        score: a.score,
        explanation: a.explanation.clone(),
        features: a.features.clone().into_iter().collect(),
    }
}
