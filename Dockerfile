FROM rust:1-bookworm AS builder

WORKDIR /app

COPY Cargo.toml Cargo.lock build.rs ./
COPY src ./src
COPY database/migrations ./database/migrations

RUN cargo build --release --locked --bins

FROM debian:bookworm-slim

WORKDIR /app

ENV PAPYRD_BIND_ADDRESS=0.0.0.0:3000
ENV PAPYRD_STORAGE_ROOT=/app/storage

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --gid 65532 nonroot \
    && useradd --uid 65532 --gid 65532 --no-create-home nonroot \
    && install -d -o nonroot -g nonroot /app/storage /app/ingest

COPY --from=builder /app/target/release/papyrd /app/papyrd
COPY --from=builder /app/target/release/ingest /usr/local/bin/ingest
COPY public ./public
COPY resources/views ./resources/views
COPY --chmod=755 web-entrypoint.sh /usr/local/bin/web-entrypoint.sh

USER nonroot:nonroot
EXPOSE 3000

ENTRYPOINT ["/usr/local/bin/web-entrypoint.sh"]
