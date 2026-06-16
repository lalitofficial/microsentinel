package config

import (
	"os"
	"strings"
)

// Config is loaded from environment variables with sensible local defaults.
type Config struct {
	HTTPAddr      string
	IngestorAddr  string
	KafkaBrokers  []string
	AlertsTopic   string
	ClickHouseURL string
	ClickHouseDB  string
	ClickHouseUsr string
	ClickHousePwd string
}

func getenv(key, def string) string {
	if v := os.Getenv(key); v != "" {
		return v
	}
	return def
}

// Load reads configuration from the environment.
func Load() Config {
	return Config{
		HTTPAddr:      getenv("GS_HTTP_ADDR", ":8090"),
		IngestorAddr:  getenv("GS_INGESTOR_ADDR", "localhost:50051"),
		KafkaBrokers:  strings.Split(getenv("GS_KAFKA_BROKERS", "localhost:19092"), ","),
		AlertsTopic:   getenv("GS_ALERTS_TOPIC", "surveillance.alerts"),
		ClickHouseURL: getenv("GS_CLICKHOUSE_NATIVE", "localhost:9000"),
		ClickHouseDB:  getenv("GS_CLICKHOUSE_DB", "surveillance"),
		ClickHouseUsr: getenv("GS_CLICKHOUSE_USER", "surveillance"),
		ClickHousePwd: getenv("GS_CLICKHOUSE_PASSWORD", "surveillance"),
	}
}
