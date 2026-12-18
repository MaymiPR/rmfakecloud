#!/bin/sh
# Development: the server on port 3000 with debug logging, and the web ui's development server on port 3001, which
# reloads on every save and sends /ui/api to the server. Open http://localhost:3001.
set -eu
cd "$(dirname "$0")"
export JWT_SECRET_KEY="${JWT_SECRET_KEY:-dev-only-key-of-at-least-thirty-two-bytes}" DATADIR="${DATADIR:-./data}" LOGLEVEL="${LOGLEVEL:-debug}"
(cd ui && pnpm install && pnpm dev) &
UI=$!
trap 'kill "$UI" 2>/dev/null || true' EXIT INT TERM
cargo run
