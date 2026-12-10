FROM rust:1-alpine3.23 AS builder

WORKDIR /app

COPY Cargo.toml Cargo.lock build.rs ./
COPY src ./src
COPY templates ./templates
COPY static ./static
COPY migrations ./migrations

RUN cargo build --release --locked --bins

FROM alpine:3.23

WORKDIR /app

ENV PAPYRD_BIND_ADDRESS=0.0.0.0:3000
ENV PAPYRD_STORAGE_ROOT=/app/storage

RUN addgroup -S -g 65532 nonroot \
    && adduser -S -D -H -u 65532 -G nonroot nonroot \
    && mkdir -p /app/storage /app/ingest \
    && chown nonroot:nonroot /app/storage /app/ingest

COPY --from=builder /app/target/release/papyrd /app/papyrd
COPY --from=builder /app/target/release/ingest /app/bin/ingest
COPY --from=builder /app/static /app/static
COPY bin/startup /app/startup

USER nonroot:nonroot
EXPOSE 3000

ENTRYPOINT ["/bin/sh", "/app/startup"]
CMD ["/app/papyrd"]
