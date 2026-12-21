#!/bin/sh
set -eu

case "${1:-}" in
    /app/ingest|/usr/local/bin/ingest)
        shift
        exec /usr/local/bin/ingest "$@"
        ;;
    ""|serve)
        /app/papyrd migrate --force
        ;;
esac

exec /app/papyrd "$@"
