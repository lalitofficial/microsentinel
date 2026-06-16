// Package alerts consumes the surveillance.alerts Kafka topic, decodes the
// protobuf payloads, and broadcasts JSON to websocket clients via the hub.
package alerts

import (
	"context"
	"encoding/json"
	"strings"

	surveillancev1 "github.com/lalitofficial/microsentinel/services/gateway/gen/surveillance/v1"
	"github.com/lalitofficial/microsentinel/services/gateway/internal/hub"
	"github.com/twmb/franz-go/pkg/kgo"
	"google.golang.org/protobuf/proto"
)

// AlertJSON is the wire shape sent to the desk.
type AlertJSON struct {
	ID          string            `json:"id"`
	Type        string            `json:"type"`
	Severity    string            `json:"severity"`
	Exchange    string            `json:"exchange"`
	Symbol      string            `json:"symbol"`
	TsNs        int64             `json:"ts_ns"`
	Score       float64           `json:"score"`
	Explanation string            `json:"explanation"`
	Features    map[string]string `json:"features"`
}

func enumName(s string) string {
	// "CROSS_VENUE_DISLOCATION" -> "cross venue dislocation"
	return strings.ToLower(strings.ReplaceAll(s, "_", " "))
}

func toJSON(a *surveillancev1.Alert) AlertJSON {
	return AlertJSON{
		ID:          a.GetId(),
		Type:        enumName(a.GetType().String()),
		Severity:    enumName(a.GetSeverity().String()),
		Exchange:    a.GetExchange(),
		Symbol:      a.GetSymbol(),
		TsNs:        a.GetTsNs(),
		Score:       a.GetScore(),
		Explanation: a.GetExplanation(),
		Features:    a.GetFeatures(),
	}
}

// Consume blocks until ctx is cancelled, broadcasting every decoded alert.
func Consume(ctx context.Context, brokers []string, topic string, h *hub.Hub, onAlert func(typ string)) error {
	cl, err := kgo.NewClient(
		kgo.SeedBrokers(brokers...),
		kgo.ConsumeTopics(topic),
		kgo.ConsumerGroup("gateway"),
		kgo.ConsumeResetOffset(kgo.NewOffset().AtEnd()),
	)
	if err != nil {
		return err
	}
	defer cl.Close()

	for {
		fetches := cl.PollFetches(ctx)
		if ctx.Err() != nil {
			return ctx.Err()
		}
		fetches.EachRecord(func(r *kgo.Record) {
			var a surveillancev1.Alert
			if err := proto.Unmarshal(r.Value, &a); err != nil {
				return
			}
			aj := toJSON(&a)
			if b, err := json.Marshal(aj); err == nil {
				h.Broadcast(b)
			}
			if onAlert != nil {
				onAlert(aj.Type)
			}
		})
	}
}
