# MicroSentinel surveillance platform — developer entrypoints.
# Polyglot monorepo: Rust services, Go gateway, Python batch/AI, Next.js desk.

COMPOSE := docker compose -f deploy/docker-compose.yml

.PHONY: help
help: ## Show this help
	@grep -E '^[a-zA-Z_-]+:.*?## .*$$' $(MAKEFILE_LIST) \
		| awk 'BEGIN {FS = ":.*?## "}; {printf "  \033[36m%-22s\033[0m %s\n", $$1, $$2}'

## ---- data plane -----------------------------------------------------------
.PHONY: data-plane-up data-plane-down data-plane-logs
data-plane-up: ## Start Redpanda + ClickHouse + Prometheus + Grafana
	$(COMPOSE) up -d redpanda redpanda-init console clickhouse prometheus grafana
	@echo "Redpanda console  http://localhost:8080"
	@echo "ClickHouse HTTP   http://localhost:8123"
	@echo "Prometheus        http://localhost:9090"
	@echo "Grafana           http://localhost:3001 (admin/admin)"

data-plane-down: ## Stop the data plane (keep volumes)
	$(COMPOSE) down

data-plane-nuke: ## Stop the data plane and delete volumes
	$(COMPOSE) down -v

data-plane-logs: ## Tail data-plane logs
	$(COMPOSE) logs -f

## ---- rust services --------------------------------------------------------
.PHONY: rust-build rust-test rust-bench rust-fmt rust-clippy
rust-build: ## Build the Rust workspace (ingestor + detector + core)
	cargo build --manifest-path services/Cargo.toml --release

rust-test: ## Run Rust unit + property tests
	cargo test --manifest-path services/Cargo.toml

rust-bench: ## Run criterion benchmarks (book + detectors)
	cargo bench --manifest-path services/Cargo.toml

rust-fmt: ## Format Rust
	cargo fmt --manifest-path services/Cargo.toml

rust-clippy: ## Lint Rust
	cargo clippy --manifest-path services/Cargo.toml --all-targets -- -D warnings

## ---- go gateway -----------------------------------------------------------
.PHONY: go-build go-test
go-build: ## Build the Go gateway
	cd services/gateway && go build ./...

go-test: ## Test the Go gateway
	cd services/gateway && go test ./...

## ---- python batch/ai ------------------------------------------------------
.PHONY: py-test
py-test: ## Run Python backtest + analytics tests
	pytest

## ---- web desk -------------------------------------------------------------
.PHONY: web-dev web-test
web-dev: ## Run the Next.js surveillance desk
	npm run dev
web-test: ## Run web client tests
	npm test

## ---- full stack -----------------------------------------------------------
.PHONY: up
up: data-plane-up ## Bring up data plane (then run services via cargo/go run)
	@echo "Now run:  make run-ingestor  |  make run-detector  |  make run-gateway"

.PHONY: run-ingestor run-detector run-gateway
run-ingestor: ## Run the ingestor against live exchanges
	cargo run --manifest-path services/Cargo.toml --release --bin ingestor
run-detector: ## Run the detector
	cargo run --manifest-path services/Cargo.toml --release --bin detector
run-gateway: ## Run the Go gateway
	cd services/gateway && go run ./cmd/gateway
