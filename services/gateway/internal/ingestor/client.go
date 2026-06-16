// Package ingestor is a thin gRPC client to the Rust ingestor's
// SurveillanceService (book snapshots + raw market-event stream).
package ingestor

import (
	"context"

	marketdatav1 "github.com/lalitofficial/microsentinel/services/gateway/gen/marketdata/v1"
	surveillancev1 "github.com/lalitofficial/microsentinel/services/gateway/gen/surveillance/v1"
	"google.golang.org/grpc"
	"google.golang.org/grpc/credentials/insecure"
)

type Client struct {
	conn *grpc.ClientConn
	svc  surveillancev1.SurveillanceServiceClient
}

func Dial(addr string) (*Client, error) {
	conn, err := grpc.NewClient(addr, grpc.WithTransportCredentials(insecure.NewCredentials()))
	if err != nil {
		return nil, err
	}
	return &Client{conn: conn, svc: surveillancev1.NewSurveillanceServiceClient(conn)}, nil
}

func (c *Client) Close() error { return c.conn.Close() }

func (c *Client) Book(ctx context.Context, exchange, symbol string, depth uint32) (*marketdatav1.BookSnapshot, error) {
	return c.svc.GetBookSnapshot(ctx, &surveillancev1.BookRequest{
		Exchange: exchange,
		Symbol:   symbol,
		Depth:    depth,
	})
}
