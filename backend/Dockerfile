# ==============================================================================
# BitBrowser Lite - Rust Backend (Linux Docker Container)
# ==============================================================================
FROM public.ecr.aws/docker/library/rust:1-slim-bookworm AS builder

WORKDIR /app

# Configure China-friendly mirrors with fallback if needed & install OpenSSL build deps
RUN sed -i 's|deb.debian.org|mirrors.tuna.tsinghua.edu.cn|g' /etc/apt/sources.list.d/debian.sources 2>/dev/null || true \
    && apt-get update \
    && apt-get install -y --no-install-recommends pkg-config libssl-dev ca-certificates \
    && rm -rf /var/lib/apt/lists/*

# Configure rsproxy sparse index for fast crate downloads
RUN mkdir -p /usr/local/cargo && printf '[source.crates-io]\nreplace-with = "rsproxy-sparse"\n[source.rsproxy-sparse]\nregistry = "sparse+https://rsproxy.cn/index/"\n[net]\ngit-fetch-with-cli = true\n' > /usr/local/cargo/config.toml

# Cache dependencies first
COPY Cargo.toml Cargo.lock ./
RUN mkdir -p src && echo "fn main() {}" > src/main.rs \
    && cargo build --release \
    && rm -rf src

# Build the real Rust backend binary
COPY src ./src
RUN touch src/main.rs && cargo build --release

# ------------------------------------------------------------------------------
# Runtime Stage (minimal Debian slim with libsqlite3 + libssl3 + curl)
# ------------------------------------------------------------------------------
FROM docker.m.daocloud.io/library/debian:bookworm-slim AS runtime

RUN sed -i 's|deb.debian.org|mirrors.tuna.tsinghua.edu.cn|g' /etc/apt/sources.list.d/debian.sources 2>/dev/null || true \
    && apt-get update \
    && apt-get install -y --no-install-recommends libsqlite3-0 libssl3 ca-certificates curl tzdata \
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
