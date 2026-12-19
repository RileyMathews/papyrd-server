#!/bin/sh
set -eu

case "${1:-}" in
    /app/ingest|/usr/local/bin/ingest)
        # /app/ingest is also the documented inbox mount.
        shift
        exec /usr/local/bin/ingest "$@"
        ;;
    migrate|migrate:status)
        exec /usr/local/bin/papyrd "$@"
        ;;
esac

/usr/local/bin/papyrd db:wait
/usr/local/bin/papyrd migrate --force
exec /usr/local/bin/papyrd "$@"
