#!/usr/bin/env bash
# The local check: what CI and Lint run, on this machine. Prints one CHECK line and exits 0 only when no step failed
# and none is incomplete. It installs nothing: a missing tool makes its step incomplete.
#
#   scripts/check.sh            lint, clippy, unit tests, the web ui build
#   scripts/check.sh --e2e RMAPI also the end-to-end run with the rmapi binary at RMAPI (needs Chrome and playwright)
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1
results=()
run() { # name, tool that must exist, command...
    local name="$1" tool="$2"
    shift 2
    if ! command -v "$tool" >/dev/null 2>&1; then
        results+=("$name=incomplete")
        echo "== $name: $tool is not installed"
        return
    fi
    echo "== $name"
    if "$@"; then results+=("$name=ok"); else results+=("$name=fail"); fi
}
run markdown npx npx --yes markdownlint-cli2@0.24.1
run yaml yamllint yamllint --strict -c .yamllint.yaml .
run workflows actionlint actionlint
run shell shellcheck shellcheck scripts/*.sh tests/e2e/run.sh tests/parity/run.sh dev.sh tablet/*.sh
run ui pnpm sh -c 'cd ui && pnpm install --frozen-lockfile && pnpm build'
run clippy cargo cargo clippy --locked --all-targets -- -D warnings
run tests cargo cargo test --locked
run image cargo scripts/check_image_inputs.sh
if [ "${1:-}" = "--e2e" ]; then
    run e2e cargo sh -c "cargo build --release --locked && tests/e2e/run.sh '${2:?--e2e needs the rmapi binary}'"
else
    results+=("e2e=skipped")
fi
line="CHECK ${results[*]}"
echo "$line"
case "$line" in *=fail*|*=incomplete*) exit 1 ;; esac
