FROM rust:1-alpine3.23 AS builder

WORKDIR /app

RUN apk add --no-cache cmake make perl g++

COPY Cargo.toml Cargo.lock build.rs ./
COPY src ./src
COPY templates ./templates
COPY migrations ./migrations
COPY database ./database

RUN cargo build --release --locked --bins

FROM alpine:3.23

WORKDIR /app

ENV PAPYRD_BIND_ADDRESS=0.0.0.0:3000
ENV PAPYRD_STORAGE_ROOT=/app/storage

RUN apk add --no-cache ca-certificates \
    && addgroup -S -g 65532 nonroot \
    && adduser -S -D -H -u 65532 -G nonroot nonroot \
    && mkdir -p /app/storage /app/ingest \
    && chown nonroot:nonroot /app/storage /app/ingest \
    && ln -s /usr/local/bin/papyrd /app/papyrd

COPY --from=builder /app/target/release/papyrd /usr/local/bin/papyrd
COPY --from=builder /app/target/release/ingest /usr/local/bin/ingest
COPY public ./public
COPY --chmod=755 web-entrypoint.sh /usr/local/bin/web-entrypoint.sh

USER nonroot:nonroot
EXPOSE 3000

ENTRYPOINT ["/usr/local/bin/web-entrypoint.sh"]
