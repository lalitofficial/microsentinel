// Package store reads OLAP history from ClickHouse for the desk's charts.
package store

import (
	"context"
	"time"

	"github.com/ClickHouse/clickhouse-go/v2"
	"github.com/ClickHouse/clickhouse-go/v2/lib/driver"
)

type Store struct {
	conn driver.Conn
}

func Open(addr, db, user, pwd string) (*Store, error) {
	conn, err := clickhouse.Open(&clickhouse.Options{
		Addr: []string{addr},
		Auth: clickhouse.Auth{Database: db, Username: user, Password: pwd},
	})
	if err != nil {
		return nil, err
	}
	return &Store{conn: conn}, nil
}

type Candle struct {
	T time.Time `json:"t"`
	O float64   `json:"o"`
	H float64   `json:"h"`
	L float64   `json:"l"`
	C float64   `json:"c"`
	V float64   `json:"v"`
}

// Candles returns the most recent 1s OHLCV buckets for a symbol, oldest first.
func (s *Store) Candles(ctx context.Context, exchange, symbol string, limit int) ([]Candle, error) {
	const q = `
        SELECT bucket,
               argMinMerge(open)  AS o,
               max(high)          AS h,
               min(low)           AS l,
               argMaxMerge(close) AS c,
               sum(volume)        AS v
        FROM candles_1s
        WHERE exchange = ? AND symbol = ?
        GROUP BY bucket
        ORDER BY bucket DESC
        LIMIT ?`
	rows, err := s.conn.Query(ctx, q, exchange, symbol, limit)
	if err != nil {
		return nil, err
	}
	defer rows.Close()

	var out []Candle
	for rows.Next() {
		var c Candle
		if err := rows.Scan(&c.T, &c.O, &c.H, &c.L, &c.C, &c.V); err != nil {
			return nil, err
		}
		out = append(out, c)
	}
	// reverse to oldest-first for charting
	for i, j := 0, len(out)-1; i < j; i, j = i+1, j-1 {
		out[i], out[j] = out[j], out[i]
	}
	return out, rows.Err()
}

// AlertCount returns the number of alerts in the last `since` duration by type.
func (s *Store) AlertCount(ctx context.Context, since time.Duration) (map[string]uint64, error) {
	const q = `
        SELECT type, count() AS n
        FROM alerts
        WHERE ts >= now() - INTERVAL ? SECOND
        GROUP BY type`
	rows, err := s.conn.Query(ctx, q, int64(since.Seconds()))
	if err != nil {
		return nil, err
	}
	defer rows.Close()

	out := make(map[string]uint64)
	for rows.Next() {
		var typ string
		var n uint64
		if err := rows.Scan(&typ, &n); err != nil {
			return nil, err
		}
		out[typ] = n
	}
	return out, rows.Err()
}
