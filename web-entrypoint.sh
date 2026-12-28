#!/bin/sh
set -eu

case "${1:-}" in
    ""|serve)
        /app/papyrd migrate --force
        ;;
esac

exec /app/papyrd "$@"
