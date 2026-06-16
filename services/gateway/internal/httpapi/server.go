// Package httpapi exposes the desk-facing surface: REST for book snapshots and
// history, and websockets for the live alert tape and order-book stream.
package httpapi

import (
	"context"
	"encoding/json"
	"net/http"
	"strconv"
	"time"

	marketdatav1 "github.com/lalitofficial/microsentinel/services/gateway/gen/marketdata/v1"
	"github.com/lalitofficial/microsentinel/services/gateway/internal/config"
	"github.com/lalitofficial/microsentinel/services/gateway/internal/hub"
	"github.com/lalitofficial/microsentinel/services/gateway/internal/ingestor"
	"github.com/lalitofficial/microsentinel/services/gateway/internal/store"
	"github.com/gorilla/websocket"
	"github.com/prometheus/client_golang/prometheus/promhttp"
)

type Server struct {
	cfg config.Config
	hub *hub.Hub
	ing *ingestor.Client
	st  *store.Store
}

func New(cfg config.Config, h *hub.Hub, ing *ingestor.Client, st *store.Store) *Server {
	return &Server{cfg: cfg, hub: h, ing: ing, st: st}
}

var upgrader = websocket.Upgrader{
	CheckOrigin: func(r *http.Request) bool { return true },
}

func (s *Server) Router() http.Handler {
	mux := http.NewServeMux()
	mux.HandleFunc("GET /healthz", func(w http.ResponseWriter, _ *http.Request) {
		_, _ = w.Write([]byte("ok"))
	})
	mux.Handle("GET /metrics", promhttp.Handler())
	mux.HandleFunc("GET /api/book", s.handleBook)
	mux.HandleFunc("GET /api/candles", s.handleCandles)
	mux.HandleFunc("GET /api/alerts/recent", s.handleRecentAlerts)
	mux.HandleFunc("GET /ws/alerts", s.handleAlertsWS)
	mux.HandleFunc("GET /ws/book", s.handleBookWS)
	return withCORS(mux)
}

func withCORS(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Access-Control-Allow-Origin", "*")
		w.Header().Set("Access-Control-Allow-Headers", "*")
		if r.Method == http.MethodOptions {
			return
		}
		next.ServeHTTP(w, r)
	})
}

type bookJSON struct {
	Exchange string       `json:"exchange"`
	Symbol   string       `json:"symbol"`
	Seq      uint64       `json:"seq"`
	TsNs     int64        `json:"ts_ns"`
	Bids     [][2]float64 `json:"bids"`
	Asks     [][2]float64 `json:"asks"`
}

func toBookJSON(b *marketdatav1.BookSnapshot) bookJSON {
	bj := bookJSON{Exchange: b.GetExchange(), Symbol: b.GetSymbol(), Seq: b.GetSeq(), TsNs: b.GetTsLocalNs()}
	for _, l := range b.GetBids() {
		bj.Bids = append(bj.Bids, [2]float64{l.GetPrice(), l.GetSize()})
	}
	for _, l := range b.GetAsks() {
		bj.Asks = append(bj.Asks, [2]float64{l.GetPrice(), l.GetSize()})
	}
	return bj
}

func writeJSON(w http.ResponseWriter, v any) {
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(v)
}

func (s *Server) handleBook(w http.ResponseWriter, r *http.Request) {
	if s.ing == nil {
		http.Error(w, "ingestor unavailable", http.StatusServiceUnavailable)
		return
	}
	q := r.URL.Query()
	depth, _ := strconv.Atoi(q.Get("depth"))
	ctx, cancel := context.WithTimeout(r.Context(), 2*time.Second)
	defer cancel()
	snap, err := s.ing.Book(ctx, def(q.Get("exchange"), "binance"), def(q.Get("symbol"), "BTC-USDT"), uint32(depth))
	if err != nil {
		http.Error(w, err.Error(), http.StatusBadGateway)
		return
	}
	writeJSON(w, toBookJSON(snap))
}

func (s *Server) handleCandles(w http.ResponseWriter, r *http.Request) {
	if s.st == nil {
		writeJSON(w, []any{})
		return
	}
	q := r.URL.Query()
	limit, _ := strconv.Atoi(q.Get("limit"))
	if limit <= 0 || limit > 5000 {
		limit = 300
	}
	ctx, cancel := context.WithTimeout(r.Context(), 3*time.Second)
	defer cancel()
	candles, err := s.st.Candles(ctx, def(q.Get("exchange"), "binance"), def(q.Get("symbol"), "BTC-USDT"), limit)
	if err != nil {
		http.Error(w, err.Error(), http.StatusBadGateway)
		return
	}
	writeJSON(w, candles)
}

func (s *Server) handleRecentAlerts(w http.ResponseWriter, _ *http.Request) {
	recent := s.hub.Recent()
	out := make([]json.RawMessage, 0, len(recent))
	for _, b := range recent {
		out = append(out, json.RawMessage(b))
	}
	writeJSON(w, out)
}

func (s *Server) handleAlertsWS(w http.ResponseWriter, r *http.Request) {
	conn, err := upgrader.Upgrade(w, r, nil)
	if err != nil {
		return
	}
	defer conn.Close()
	ch := s.hub.Subscribe()
	defer s.hub.Unsubscribe(ch)

	// Replay recent alerts so a new client isn't staring at a blank tape.
	for _, b := range s.hub.Recent() {
		_ = conn.WriteMessage(websocket.TextMessage, b)
	}

	go drain(conn) // detect client close
	for msg := range ch {
		if err := conn.WriteMessage(websocket.TextMessage, msg); err != nil {
			return
		}
	}
}

func (s *Server) handleBookWS(w http.ResponseWriter, r *http.Request) {
	if s.ing == nil {
		http.Error(w, "ingestor unavailable", http.StatusServiceUnavailable)
		return
	}
	conn, err := upgrader.Upgrade(w, r, nil)
	if err != nil {
		return
	}
	defer conn.Close()

	q := r.URL.Query()
	exchange := def(q.Get("exchange"), "binance")
	symbol := def(q.Get("symbol"), "BTC-USDT")
	depth, _ := strconv.Atoi(q.Get("depth"))
	if depth == 0 {
		depth = 25
	}

	go drain(conn)
	ticker := time.NewTicker(200 * time.Millisecond)
	defer ticker.Stop()
	for range ticker.C {
		ctx, cancel := context.WithTimeout(r.Context(), 1*time.Second)
		snap, err := s.ing.Book(ctx, exchange, symbol, uint32(depth))
		cancel()
		if err != nil {
			continue
		}
		b, _ := json.Marshal(toBookJSON(snap))
		if err := conn.WriteMessage(websocket.TextMessage, b); err != nil {
			return
		}
	}
}

// drain consumes client->server frames so we notice disconnects/pongs.
func drain(conn *websocket.Conn) {
	for {
		if _, _, err := conn.ReadMessage(); err != nil {
			return
		}
	}
}

func def(v, d string) string {
	if v == "" {
		return d
	}
	return v
}
