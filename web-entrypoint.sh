#!/bin/sh
set -eu

case "${1:-}" in
    /app/ingest|/usr/local/bin/ingest)
        shift
        exec /app/papyrd ingest:watch "$@"
        ;;
    ""|serve)
        /app/papyrd migrate --force
        ;;
esac

exec /app/papyrd "$@"
