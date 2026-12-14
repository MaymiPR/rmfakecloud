#!/usr/bin/env bash
# Checks that the two client files the web ui offers (ui/src/ui/clientFiles.js) can be fetched at their pins: rMObsidian's
# menu entry at its commit, and rMPaprika's release zip. A pin that names a commit or a release that does not exist
# would leave the integration's guide with a broken download. Needs curl and the network.
set -euo pipefail
cd "$(dirname "$0")/.."
js=ui/src/ui/clientFiles.js
value() { # object, key
    sed -n "/^export const $1 = {/,/^};/s/^ *$2: \"\\([^\"]*\\)\",\$/\\1/p" "$js"
}
ref=$(value RMOBSIDIAN ref)
file=$(value RMOBSIDIAN file)
version=$(value RMPAPRIKA version)
if [ -z "$ref" ] || [ -z "$file" ] || [ -z "$version" ]; then
    echo "FAIL: could not read the pins from $js"
    exit 1
fi
urls=(
    "https://raw.githubusercontent.com/MaymiPR/rMObsidian/$ref/remarkable/$file"
    "https://github.com/MaymiPR/rMPaprika/releases/download/$version/rmpaprika-$version-remarkable.zip"
)
rc=0
for url in "${urls[@]}"; do
    if curl -fsSL --retry 3 --retry-all-errors -o /dev/null "$url"; then echo "ok   $url"; else echo "FAIL $url"; rc=1; fi
done
exit $rc
