#!/usr/bin/env bash
# Looks through the tracked files for text that must not be committed: private keys, tokens, and details that name
# the maintainer's own machines (tailnet names, private addresses, home folders). Prints the file and line of each
# match, never the text, and exits 1 when there is one. GitHub's push protection is the second net, not the first.
# A file that must hold such text as a test value is named in ALLOW with the reason, and an invented value that tests
# and documents may use is named in its rule: use one of those, or add a new one there with the reason.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1

# path patterns (git pathspecs) left out of every rule
ALLOW=(
    ':!scripts/check_secrets.sh'             # the rules themselves
    ':!tests/fixtures/go_device_token.txt'   # a token the Go server signed with the test key, for the parity test
    ':!internal' ':!cmd' ':!go.sum'          # the Go reference, frozen
)

found=0
rule() { # name, extended regular expression, and optionally one for the invented values that are fine
    local hits
    # a line is fine only when the match is gone once the invented values are taken out of it, so a real value on
    # the same line as an invented one is still found
    if [ -z "${3:-}" ]; then
        hits=$(git grep -n -I -E -e "$2" -- . "${ALLOW[@]}" | cut -d: -f1,2)
    else
        hits=$(git grep -n -I -E -e "$2" -- . "${ALLOW[@]}" | while IFS= read -r line; do
            local text="${line#*:*:}"
            if grep -q -E -e "$2" <<< "$(sed -E "s#$3##g" <<< "$text")"; then cut -d: -f1,2 <<< "$line"; fi
        done)
    fi
    if [ -n "$hits" ]; then
        found=1
        while IFS= read -r hit; do echo "check_secrets: $1 at $hit"; done <<< "$hits"
    fi
}

rule "a private key" '-----BEGIN [A-Z ]*PRIVATE KEY-----'
rule "a signed token" 'eyJ[A-Za-z0-9_-]{16,}\.eyJ[A-Za-z0-9_-]{16,}\.[A-Za-z0-9_-]{16,}'
rule "a GitHub token" '(gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,})'
# the key id of AWS's own documentation
rule "an AWS key id" '(AKIA|ASIA)[0-9A-Z]{16}' 'AKIAIOSFODNN7EXAMPLE'
rule "a tailnet name" '[A-Za-z0-9-]+\.ts\.net' '(^|[^A-Za-z0-9-])example\.ts\.net' # an invented tailnet, as example.com
rule "a tailnet address" '(^|[^0-9.])100\.(6[4-9]|[7-9][0-9]|1[01][0-9]|12[0-7])\.[0-9]{1,3}\.[0-9]{1,3}([^0-9]|$)' \
    '100\.(64\.0\.[01]|100\.1\.2|100\.100\.100|101\.102\.103|127\.255\.254)([^0-9]|$)' # the range's ends, Tailscale's own resolver and invented ones
rule "a home network address" '(^|[^0-9.])192\.168\.[0-9]{1,3}\.[0-9]{1,3}([^0-9]|$)' \
    '192\.168\.(0\.0/16|1\.0/24|1\.(1|2|10|20|100)([^0-9]|$))' # the range itself, the usual home network and invented ones
# the tablet's only account is root, and a runner's is runner: neither names a person
rule "a home folder" '(/home/[a-z][a-z0-9_-]*/|/Users/[A-Za-z][A-Za-z0-9 ._-]*/|[A-Za-z]:\\+Users\\+[A-Za-z])' '/home/(root|runner)/'

if [ "$found" = 0 ]; then echo "check_secrets: nothing found"; fi
exit "$found"
