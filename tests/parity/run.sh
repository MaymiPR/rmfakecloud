#!/bin/sh
# Starts a reference server and the Rust server on fresh data directories and runs parity.py against both.
#
#   tests/parity/run.sh /path/to/rmfakecloud-go [path/to/rust/binary]
#
# The Go reference binary is built from this repository's Go sources (go build ./cmd/rmfakecloud).
set -eu
GO_BIN=${1:?usage: run.sh <go reference binary> [rust binary]}
RS_BIN=${2:-target/debug/rmfakecloud}
HERE=$(cd "$(dirname "$0")" && pwd)
WORK=$(mktemp -d)
trap 'kill $GO_PID $RS_PID 2>/dev/null || true; [ -n "${KEEP:-}" ] && echo "kept $WORK" || rm -rf "$WORK"' EXIT

start() { # binary port mqttport datadir logfile
    export JWT_SECRET_KEY=parity-only-key-of-at-least-thirty-two-bytes LISTEN_ADDRESS=127.0.0.1 DATADIR="$4" PORT="$2" MQTT_PORT="$3" STORAGE_URL="http://localhost:$2"
    "$1" setuser -u test -p testpass -a >/dev/null 2>&1
    "$1" setuser -u old -p oldpass -s=false >/dev/null 2>&1
    "$1" >"$5" 2>&1 &
}

start "$GO_BIN" 3911 18911 "$WORK/go" "$WORK/go.log"; GO_PID=$!
start "$RS_BIN" 3912 18912 "$WORK/rs" "$WORK/rs.log"; RS_PID=$!
for port in 3911 3912; do
    i=0
    until curl -fs -m 2 "http://localhost:$port/health" >/dev/null 2>&1; do
        i=$((i + 1)); [ $i -lt 50 ] || { echo "server on $port did not start"; cat "$WORK"/*.log; exit 1; }
        sleep 0.2
    done
done
python3 "$HERE/parity.py" http://localhost:3911 http://localhost:3912 "${3:-}"

# Second phase: each server must read the data directory the other one wrote.
python3 "$HERE/parity.py" --snapshot http://localhost:3911 >"$WORK/go.before"
python3 "$HERE/parity.py" --snapshot http://localhost:3912 >"$WORK/rs.before"
kill $GO_PID $RS_PID; wait $GO_PID $RS_PID 2>/dev/null || true
DATADIR="$WORK/rs" PORT=3911 MQTT_PORT=18911 STORAGE_URL=http://localhost:3911 "$GO_BIN" >"$WORK/go2.log" 2>&1 & GO_PID=$!
LISTEN_ADDRESS=127.0.0.1 DATADIR="$WORK/go" PORT=3912 MQTT_PORT=18912 STORAGE_URL=http://localhost:3912 "$RS_BIN" >"$WORK/rs2.log" 2>&1 & RS_PID=$!
for port in 3911 3912; do
    i=0
    until curl -fs -m 2 "http://localhost:$port/health" >/dev/null 2>&1; do
        i=$((i + 1)); [ $i -lt 50 ] || { echo "server on $port did not restart"; cat "$WORK"/*2.log; exit 1; }
        sleep 0.2
    done
done
python3 "$HERE/parity.py" --snapshot http://localhost:3911 >"$WORK/go.on-rs-data"
python3 "$HERE/parity.py" --snapshot http://localhost:3912 >"$WORK/rs.on-go-data"
rc=0
# the document type of ui uploads is a known difference (see KNOWN in parity.py), compare without it
# so is the generation (the Rust server starts new accounts with an empty root, one generation ahead)
strip() { sed -E 's/"(Uploaded|From Extension|From Extension v1|pdf|epub)",$/"<type>",/; s/"generation": [0-9]+/"generation": N/' "$1"; }
strip "$WORK/go.before" >"$WORK/go.before.s"
strip "$WORK/rs.on-go-data" | diff "$WORK/go.before.s" - || { echo "FAIL: Rust reads the Go data directory differently"; rc=1; }
strip "$WORK/rs.before" >"$WORK/rs.before.s"
strip "$WORK/go.on-rs-data" | diff "$WORK/rs.before.s" - || { echo "FAIL: Go reads the Rust data directory differently"; rc=1; }
[ $rc -eq 0 ] && echo "data directories are interchangeable"
exit $rc
