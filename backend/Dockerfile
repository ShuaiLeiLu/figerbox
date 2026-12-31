# ==============================================================================
# FingerBox - 100% Pure-Rust Backend (Linux Docker Container, rustls, zero OpenSSL)
# ==============================================================================
FROM rust:1-slim-bookworm AS builder

WORKDIR /app

# Cache dependency builds first (standalone build context: ./backend)
COPY Cargo.toml ./
RUN mkdir -p src && echo "fn main() {}" > src/main.rs \
    && cargo build --release \
    && rm -rf src

# Build the real Rust backend binary
COPY src ./src
RUN touch src/main.rs && cargo build --release

# ------------------------------------------------------------------------------
# Runtime Stage
# ------------------------------------------------------------------------------
FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl tzdata \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
RUN mkdir -p /data

COPY --from=builder /app/target/release/bitbrowser-backend /usr/local/bin/bitbrowser-backend

ENV BIT_BIND_HOST=0.0.0.0 \
    BIT_BACKEND_PORT=54545 \
    BIT_DATA_DIR=/data \
    RUST_LOG=info

EXPOSE 54545

HEALTHCHECK --interval=5s --timeout=3s --start-period=5s --retries=6 \
    CMD curl -sf http://127.0.0.1:54545/health || exit 1

ENTRYPOINT ["/usr/local/bin/bitbrowser-backend"]
CMD ["--port", "54545", "--data-dir", "/data", "--app-root", "/app"]
