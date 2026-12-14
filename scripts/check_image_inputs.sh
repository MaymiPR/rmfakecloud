#!/usr/bin/env bash
# Checks that the server compiles from what the Dockerfile's build stage copies, and nothing else: a file the code
# takes in at compile time (include_str!, include_bytes!) from a folder the image build does not copy breaks only the
# image build, which runs after a merge. Copies those paths into a temporary folder, as the Dockerfile's COPY lines
# lay them out, and runs `cargo check` there with this checkout's target folder. Needs cargo.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# the COPY lines of the stage that runs cargo build, without those that copy from another stage
copies=$(awk '/^FROM /{stage=($0 ~ / AS builder$/)} stage && /^COPY / && !/--from=/' Dockerfile)
if [ -z "$copies" ]; then
    echo "FAIL: no COPY lines found in the Dockerfile's builder stage"
    exit 1
fi
while read -r _ args; do
    read -r -a parts <<<"$args"
    dest=${parts[${#parts[@]}-1]}
    unset 'parts[${#parts[@]}-1]'
    for src in "${parts[@]}"; do
        if [ "${dest%/}" = "." ]; then
            target="$tmp/$(basename "$src")"
        else
            target="$tmp/${dest#./}"
        fi
        mkdir -p "$(dirname "$target")"
        cp -R "$src" "$target"
    done
done <<<"$copies"
echo "copied: $(find "$tmp" -mindepth 1 -maxdepth 1 -printf '%f ')"
if CARGO_TARGET_DIR="$root/target" cargo check --locked --quiet --manifest-path "$tmp/Cargo.toml"; then
    echo "ok: the server compiles from what the Dockerfile copies"
else
    echo "FAIL: the server does not compile from what the Dockerfile copies; add the missing folder to its builder stage"
    exit 1
fi
