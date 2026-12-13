#!/usr/bin/env bash
# Checks the server's LiveSync vault code against LiveSync's own (livesync-commonlib), both ways, on a CouchDB:
#
#   tests/livesync/xcheck.sh http://127.0.0.1:5984
#
# It also runs the Obsidian integration's flows end to end against that CouchDB.
# The CouchDB's admin is COUCHDB_USER and COUCHDB_PASSWORD (admin and admin when not set), and it has no database
# called "vault" yet. LiveSync's library writes
# a note, a binary file and a deletion; the server's test reads them and writes its own; the library reads those.
set -euo pipefail
COUCH=${1:?the CouchDB address}
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
LIB_REV=72ecf19e753a79bb92f839e99eb1843a1351a496
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
export RM_TEST_COUCHDB_USER=${COUCHDB_USER:-admin} RM_TEST_COUCHDB_PASSWORD=${COUCHDB_PASSWORD:-admin}

git -C "$WORK" init -q lib
git -C "$WORK/lib" fetch -q --depth 1 https://github.com/vrtmrz/livesync-commonlib "$LIB_REV"
git -C "$WORK/lib" checkout -q FETCH_HEAD
(cd "$WORK/lib" && npm ci --ignore-scripts --no-audit --no-fund >/dev/null)
mkdir -p "$WORK/lib/src/xcheck"
cp "$HERE/xcheck.unit.spec.ts" "$HERE/setupuri.unit.spec.ts" "$WORK/lib/src/xcheck/"

# both kinds of setup URI, made by LiveSync's encoder, open on the server
(cd "$WORK/lib" && XC_OUT="$WORK/uris.json" npx vitest run src/xcheck/setupuri.unit.spec.ts >/dev/null)
(cd "$ROOT" && RM_TEST_SETUP_URIS="$WORK/uris.json" cargo test --quiet setup_uris_from_livesync_now -- --ignored)
echo "ok   the server opens LiveSync's setup URIs, time-limited and compatible"

curl -fsS -u "$RM_TEST_COUCHDB_USER:$RM_TEST_COUCHDB_PASSWORD" -X PUT "$COUCH/vault" >/dev/null
lib() {
  (cd "$WORK/lib" && XC_URL="$COUCH" XC_USER="$RM_TEST_COUCHDB_USER" XC_PASS="$RM_TEST_COUCHDB_PASSWORD" XC_PASSPHRASE=vault-pass XC_OBFUSCATE=vault-pass XC_MODE="$1" XC_IN="$2" XC_OUT="${3:-}" \
    npx vitest run src/xcheck/xcheck.unit.spec.ts >/dev/null)
}
echo '{"Notes/Hello.md":"# Hi\nfrom LiveSync ✔","img.bin":"AAECAwQF","Gone.md":"bye"}' >"$WORK/in.json"
lib write "$WORK/in.json"
echo '["Gone.md"]' >"$WORK/gone.json"
lib delete "$WORK/gone.json"

(cd "$ROOT" && RM_TEST_COUCHDB="$COUCH" cargo test --quiet vault_against_couchdb -- --ignored)
# the integration's flows end to end, in a database of their own
(cd "$ROOT" && RM_TEST_COUCHDB="$COUCH" cargo test --quiet the_flows_against_couchdb -- --ignored)

echo '["From rmfakecloud/Note.md","From rmfakecloud/pic.bin","From rmfakecloud/Later.md"]' >"$WORK/paths.json"
lib read "$WORK/paths.json" "$WORK/out.json"
python3 - "$WORK/out.json" <<'PY'
import json, sys
got = json.load(open(sys.argv[1]))
want = {"From rmfakecloud/Note.md": "# From the server ✔\n", "From rmfakecloud/pic.bin": None, "From rmfakecloud/Later.md": "later"}
bad = [k for k, v in want.items() if got.get(k) != v]
if bad:
    sys.exit(f"LiveSync reads the server's vault differently: {bad} {got}")
print("ok   LiveSync and the server read each other's vault")
PY
