//! Surveillance alerts. Mirror of `proto/surveillance.proto`.

use crate::event::Nanos;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AlertType {
    Spoofing,
    Layering,
    QuoteStuffing,
    WashTrade,
    MomentumIgnition,
    CrossVenueDislocation,
}

impl AlertType {
    pub fn as_str(&self) -> &'static str {
        match self {
            AlertType::Spoofing => "spoofing",
            AlertType::Layering => "layering",
            AlertType::QuoteStuffing => "quote_stuffing",
            AlertType::WashTrade => "wash_trade",
            AlertType::MomentumIgnition => "momentum_ignition",
            AlertType::CrossVenueDislocation => "cross_venue",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Severity {
    Low,
    Medium,
    High,
    Critical,
}

impl Severity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Severity::Low => "low",
            Severity::Medium => "medium",
            Severity::High => "high",
            Severity::Critical => "critical",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Alert {
    pub id: String,
    pub kind: AlertType,
    pub severity: Severity,
    pub exchange: String,
    pub symbol: String,
    pub ts_ns: Nanos,
    /// Detector confidence in `[0, 1]`.
    pub score: f64,
    pub explanation: String,
    /// The feature vector that triggered the alert — kept for audit/replay.
    pub features: BTreeMap<String, String>,
}
