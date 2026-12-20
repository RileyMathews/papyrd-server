#!/bin/sh
set -eu

case "${1:-}" in
    /app/ingest|/usr/local/bin/ingest)
        # /app/ingest is also the documented inbox mount.
        shift
        exec /usr/local/bin/ingest "$@"
        ;;
    migrate|migrate:status)
        exec /app/papyrd "$@"
        ;;
esac

/app/papyrd db:wait
/app/papyrd migrate --force
exec /app/papyrd "$@"
