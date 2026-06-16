//! gRPC surface exposed by the ingestor: live book snapshots and a raw
//! market-event stream. (Alert streaming lives in the detector/gateway.)

use crate::state::BookStore;
use futures_util::Stream;
use md_proto::convert;
use md_proto::marketdata::v1 as pb;
use md_proto::surveillance::v1 as sv;
use md_proto::surveillance::v1::surveillance_service_server::SurveillanceService;
use std::pin::Pin;
use std::sync::Arc;
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;
use tonic::{Request, Response, Status};

pub struct IngestorGrpc {
    pub books: Arc<BookStore>,
    pub events: broadcast::Sender<Arc<md_core::MarketEvent>>,
}

type EventStream = Pin<Box<dyn Stream<Item = Result<pb::MarketEvent, Status>> + Send>>;
type AlertStream = Pin<Box<dyn Stream<Item = Result<sv::Alert, Status>> + Send>>;

#[tonic::async_trait]
impl SurveillanceService for IngestorGrpc {
    type StreamMarketEventsStream = EventStream;
    type StreamAlertsStream = AlertStream;

    async fn get_book_snapshot(
        &self,
        request: Request<sv::BookRequest>,
    ) -> Result<Response<pb::BookSnapshot>, Status> {
        let r = request.into_inner();
        let (bids, asks, seq, ts) = self
            .books
            .snapshot(&r.exchange, &r.symbol, r.depth as usize)
            .ok_or_else(|| Status::not_found("no book for that exchange/symbol yet"))?;
        Ok(Response::new(pb::BookSnapshot {
            exchange: r.exchange,
            symbol: r.symbol,
            ts_local_ns: ts,
            seq,
            bids: bids
                .iter()
                .map(|l| pb::PriceLevel {
                    price: l.price,
                    size: l.size,
                })
                .collect(),
            asks: asks
                .iter()
                .map(|l| pb::PriceLevel {
                    price: l.price,
                    size: l.size,
                })
                .collect(),
        }))
    }

    async fn stream_market_events(
        &self,
        request: Request<sv::MarketStreamRequest>,
    ) -> Result<Response<Self::StreamMarketEventsStream>, Status> {
        let r = request.into_inner();
        let want_sym = r.symbols;
        let want_exch = r.exchanges;
        let rx = self.events.subscribe();
        let stream = BroadcastStream::new(rx).filter_map(move |item| {
            let ev = item.ok()?;
            if !want_exch.is_empty() && !want_exch.iter().any(|e| e == ev.exchange()) {
                return None;
            }
            if !want_sym.is_empty() && !want_sym.iter().any(|s| s == ev.symbol()) {
                return None;
            }
            Some(Ok(convert::event_to_pb(&ev)))
        });
        Ok(Response::new(Box::pin(stream)))
    }

    async fn stream_alerts(
        &self,
        _request: Request<sv::StreamAlertsRequest>,
    ) -> Result<Response<Self::StreamAlertsStream>, Status> {
        Err(Status::unimplemented(
            "alerts are served by the detector/gateway, not the ingestor",
        ))
    }
}
