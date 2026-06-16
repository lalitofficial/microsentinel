// Command gateway bridges the surveillance backend to the Next.js desk: it
// serves book snapshots (gRPC -> REST/WS) and the live alert tape (Kafka -> WS).
package main

import (
	"context"
	"log"
	"net/http"
	"os"
	"os/signal"
	"syscall"

	"github.com/lalitofficial/microsentinel/services/gateway/internal/alerts"
	"github.com/lalitofficial/microsentinel/services/gateway/internal/config"
	"github.com/lalitofficial/microsentinel/services/gateway/internal/httpapi"
	"github.com/lalitofficial/microsentinel/services/gateway/internal/hub"
	"github.com/lalitofficial/microsentinel/services/gateway/internal/ingestor"
	"github.com/lalitofficial/microsentinel/services/gateway/internal/store"
	"github.com/prometheus/client_golang/prometheus"
	"github.com/prometheus/client_golang/prometheus/promauto"
)

func main() {
	log.SetFlags(log.LstdFlags | log.Lmsgprefix)
	log.SetPrefix("gateway ")
	cfg := config.Load()

	alertsTotal := promauto.NewCounterVec(
		prometheus.CounterOpts{Name: "gateway_alerts_total", Help: "Alerts fanned out to clients."},
		[]string{"type"},
	)

	h := hub.New()

	ing, err := ingestor.Dial(cfg.IngestorAddr)
	if err != nil {
		log.Printf("ingestor dial failed (book endpoints degraded): %v", err)
		ing = nil
	}

	st, err := store.Open(cfg.ClickHouseURL, cfg.ClickHouseDB, cfg.ClickHouseUsr, cfg.ClickHousePwd)
	if err != nil {
		log.Printf("clickhouse open failed (history degraded): %v", err)
		st = nil
	}

	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()

	go func() {
		err := alerts.Consume(ctx, cfg.KafkaBrokers, cfg.AlertsTopic, h, func(typ string) {
			alertsTotal.WithLabelValues(typ).Inc()
		})
		if err != nil && ctx.Err() == nil {
			log.Printf("alerts consumer stopped: %v", err)
		}
	}()

	srv := &http.Server{Addr: cfg.HTTPAddr, Handler: httpapi.New(cfg, h, ing, st).Router()}
	go func() {
		<-ctx.Done()
		_ = srv.Shutdown(context.Background())
	}()

	log.Printf("listening on %s (ingestor=%s, kafka=%v)", cfg.HTTPAddr, cfg.IngestorAddr, cfg.KafkaBrokers)
	if err := srv.ListenAndServe(); err != nil && err != http.ErrServerClosed {
		log.Fatal(err)
	}
}
