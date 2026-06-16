# Multi-stage build for the Rust services. Pick the binary with --build-arg BIN.
#   docker build -f services/Dockerfile --build-arg BIN=ingestor -t gs-ingestor .
#   docker build -f services/Dockerfile --build-arg BIN=detector -t gs-detector .
# Build context must be the repo root (the build needs ./proto and ./services).
FROM rust:1.83-bookworm AS build
ARG BIN=ingestor
RUN apt-get update \
    && apt-get install -y --no-install-recommends cmake protobuf-compiler build-essential zlib1g-dev \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY proto ./proto
COPY services ./services
WORKDIR /app/services
RUN cargo build --release -p "$BIN"
RUN cp "target/release/$BIN" /usr/local/bin/service

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /usr/local/bin/service /usr/local/bin/service
ENTRYPOINT ["/usr/local/bin/service"]
