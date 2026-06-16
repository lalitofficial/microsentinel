//! `md-core` — the venue-agnostic heart of the surveillance engine.
//!
//! Pure Rust, no I/O and no async: exchange websocket payloads are normalized
//! into [`event`] types at the edge, fed through [`book::OrderBook`]
//! reconstruction, and analyzed by the streaming [`detectors`]. Keeping this
//! crate dependency-light makes it fast to compile, trivial to property-test,
//! and reusable from the ingestor, the detector service, and offline backtests.

pub mod alert;
pub mod book;
pub mod detectors;
pub mod event;
pub mod stats;

pub use alert::{Alert, AlertType, Severity};
pub use book::{LevelEvent, OrderBook};
pub use detectors::{DetectorConfig, SurveillanceEngine};
pub use event::{BookDelta, BookSnapshot, MarketEvent, PriceLevel, Side, Trade};
