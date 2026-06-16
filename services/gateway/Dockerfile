# Multi-stage build for the Go gateway. Generates protobuf stubs in-build so a
# clean checkout (where services/gateway/gen is gitignored) still builds.
# Build context must be the repo root.
FROM golang:1.23-bookworm AS build
RUN apt-get update \
    && apt-get install -y --no-install-recommends protobuf-compiler \
    && rm -rf /var/lib/apt/lists/*
RUN go install google.golang.org/protobuf/cmd/protoc-gen-go@latest \
    && go install google.golang.org/grpc/cmd/protoc-gen-go-grpc@latest

WORKDIR /app
COPY proto ./proto
COPY services/gateway ./services/gateway
WORKDIR /app/services/gateway

ARG MOD=github.com/lalitofficial/microsentinel/services/gateway/gen
RUN mkdir -p gen && protoc -I ../../proto \
    --go_out=gen --go_opt=module=$MOD \
    --go-grpc_out=gen --go-grpc_opt=module=$MOD \
    ../../proto/market_data.proto ../../proto/surveillance.proto
RUN go mod download && go build -o /usr/local/bin/gateway ./cmd/gateway

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /usr/local/bin/gateway /usr/local/bin/gateway
ENTRYPOINT ["/usr/local/bin/gateway"]
