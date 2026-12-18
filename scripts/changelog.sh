#!/usr/bin/env bash
# The CHANGELOG entries in changelog.d/: one file per pull request, gathered under "## Unreleased" before a release
# (changelog.d/README.md has the format). Temporary until after release 1.2.0 (CONTRIBUTING.md, Deviations).
#
#   scripts/changelog.sh check              every file in changelog.d/ has a good name and format
#   scripts/changelog.sh gather [--dry-run] appends the entries to their sections under "## Unreleased" and deletes
#                                           the files; --dry-run prints what it would add and changes nothing
#   scripts/changelog.sh self-test          runs check and gather on sample files in a temporary folder
#
# CHANGELOG_DIR and CHANGELOG_FILE point it at another folder and file (the self-test uses them). Entries already in
# CHANGELOG.md are never moved or rewritten, and an entry whose first line is already under "## Unreleased" is not
# added again, so a second run changes nothing.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1
self="$PWD/scripts/changelog.sh"
dir="${CHANGELOG_DIR:-changelog.d}"
changelog="${CHANGELOG_FILE:-CHANGELOG.md}"
# the sections an entry may go under, in the order CHANGELOG.md keeps them
SECTIONS="New|Improved|Removed|Fixed|Known issues"

entry_files() { # the entry files, sorted the same way everywhere
    local f
    for f in "$dir"/*; do
        [ -e "$f" ] || continue
        [ "$(basename "$f")" = README.md ] && continue
        printf '%s\n' "$f"
    done | LC_ALL=C sort
}

check_file() { # prints one line per problem; exits 1 when there is one
    local f="$1" name
    name=$(basename "$f")
    if ! [[ $name =~ ^[a-z0-9][a-z0-9._-]*\.md$ ]]; then
        echo "$f: the name is the branch name in lower case, with - for /, ending in .md"
        return 1
    fi
    if [ ! -s "$f" ]; then echo "$f: empty"; return 1; fi
    if [ -n "$(tail -c 1 "$f")" ]; then echo "$f: the last line has no line ending"; return 1; fi
    awk -v sections="$SECTIONS" -v f="$f" '
        BEGIN { n = split(sections, s, "|"); for (i = 1; i <= n; i++) ok[s[i]] = 1; bad = 0; prev = "" }
        function fail(msg) { print f ":" FNR ": " msg; bad = 1 }
        { sub(/\r$/, "") }
        /^### / {
            name = substr($0, 5)
            if (!(name in ok)) fail("the section is one of: " sections)
            else if (name in seen) fail("the section " name " comes twice")
            if (prev != "" && items == 0) fail("the section before has no entry")
            seen[name] = 1; items = 0; prev = "heading"; next
        }
        FNR == 1 { fail("the file starts with a section heading such as ### Fixed"); prev = "x"; next }
        /^$/ { if (prev == "blank") fail("two blank lines"); prev = (prev == "heading") ? "afterheading" : "blank"; next }
        prev == "heading" { fail("a blank line follows the section heading") }
        /^- [^ ]/ { items++; prev = "item"; next }
        /^  [^ ]/ { if (prev != "item") fail("a continuation line follows an entry"); next }
        { fail("an entry starts with \"- \", and its next lines with two spaces"); prev = "x" }
        END {
            if (FNR > 0 && prev == "blank") fail("the file ends with a blank line")
            if (prev != "" && items == 0) fail("the section has no entry")
            exit bad
        }
    ' "$f"
}

check() {
    local f bad=0
    while IFS= read -r f; do check_file "$f" || bad=1; done < <(entry_files)
    [ "$bad" = 0 ] && echo "changelog.d: $(entry_files | wc -l | tr -d ' ') entry files, all well formed"
    return "$bad"
}

# Reads the entry files, then CHANGELOG.md (the last argument). Prints the new CHANGELOG.md, or with dry=1 only what
# it adds, section by section.
merge() {
    local dry="$1"
    shift
    awk -v sections="$SECTIONS" -v dry="$dry" '
        BEGIN { ns = split(sections, order, "|"); nfiles = ARGC - 1 }
        { sub(/\r$/, "") }
        FILENAME != ARGV[nfiles] {
            if (/^### /) { sec = substr($0, 5); next }
            if (/^- /) { cnt[sec]++; item[sec, cnt[sec]] = $0; first[sec, cnt[sec]] = $0; next }
            if (/^  /) { item[sec, cnt[sec]] = item[sec, cnt[sec]] "\n" $0 }
            next
        }
        { L[++N] = $0 }
        END {
            for (i = 1; i <= N; i++) if (L[i] ~ /^## \[?Unreleased\]?$/) { u = i; break }
            if (!u) { print "CHANGELOG.md has no \"## Unreleased\" heading" > "/dev/stderr"; exit 2 }
            e = N + 1
            for (i = u + 1; i <= N; i++) if (L[i] ~ /^## /) { e = i; break }
            for (i = u + 1; i < e; i++) present[L[i]] = 1
            # the heading line and last non-blank line of each section in the block, and of the block itself
            last = u
            for (i = u + 1; i < e; i++) {
                if (L[i] ~ /^### /) { cur = substr(L[i], 5); head[cur] = i }
                if (L[i] != "") { last = i; if (cur != "") tail[cur] = i }
            }
            for (k = 1; k <= ns; k++) {
                s = order[k]; text = ""
                for (j = 1; j <= cnt[s]; j++) {
                    if (first[s, j] in present) continue
                    present[first[s, j]] = 1
                    text = text item[s, j] "\n"
                }
                if (text == "") continue
                added = 1
                if (dry) { printf "### %s\n\n%s\n", s, text; continue }
                if (s in head) { after[tail[s]] = after[tail[s]] text; continue }
                # a new section goes before the first later section there is, or at the end of the block
                at = 0
                for (m = k + 1; m <= ns && !at; m++) if (order[m] in head) at = head[order[m]]
                if (at) before[at] = before[at] "### " s "\n\n" text "\n"
                else after[last] = after[last] "\n### " s "\n\n" text
            }
            if (dry) { if (!added) print "nothing to add"; exit 0 }
            for (i = 1; i <= N; i++) { printf "%s", before[i]; print L[i]; printf "%s", after[i] }
        }
    ' "$@"
}

gather() {
    local dry=0 files tmp
    [ "${1:-}" = "--dry-run" ] && dry=1
    mapfile -t files < <(entry_files)
    if [ "${#files[@]}" = 0 ]; then echo "changelog.d: nothing to gather"; return 0; fi
    check || { echo "changelog.d: fix the files above first; nothing was changed"; return 1; }
    if [ "$dry" = 1 ]; then
        merge 1 "${files[@]}" "$changelog" || return 1
        printf 'would delete %s\n' "${files[@]}"
        return 0
    fi
    tmp=$(mktemp) || return 1
    if ! merge 0 "${files[@]}" "$changelog" > "$tmp"; then rm -f "$tmp"; return 1; fi
    cat "$tmp" > "$changelog" && rm -f "$tmp" "${files[@]}" || return 1
    echo "changelog.d: gathered ${#files[@]} files into $changelog"
}

self_test() {
    local t fail=0
    t=$(mktemp -d) || return 1
    # shellcheck disable=SC2064 # the folder is known now
    trap "rm -rf '$t'" RETURN
    expect() { # name, then a command that must succeed
        local name="$1"; shift
        if "$@" > "$t/out" 2>&1; then echo "ok   $name"; else echo "FAIL $name"; cat "$t/out"; fail=1; fi
    }
    refuse() { # name, then a command that must fail
        local name="$1"; shift
        if "$@" > "$t/out" 2>&1; then echo "FAIL $name"; cat "$t/out"; fail=1; else echo "ok   $name"; fi
    }
    here() { CHANGELOG_DIR="$t/d" CHANGELOG_FILE="$t/CHANGELOG.md" bash "$self" "$@"; }
    same() { cmp -s "$t/CHANGELOG.md" "$t/$1"; }
    mkdir "$t/d"
    printf '# Readme\n' > "$t/d/README.md"
    cat > "$t/CHANGELOG.md" <<'EOF'
# Changelog

## Unreleased

### Highlights

Prose stays as it is.

### New

- **Old new** entry.
  Its second line.

### Fixed

- **Old fix** entry.

## 1.1.0 (2026-12-12)

### Fixed

- **Released fix**.
EOF
    cp "$t/CHANGELOG.md" "$t/before.md"

    expect "an empty folder: check passes" here check
    expect "an empty folder: gather passes" here gather
    expect "an empty folder leaves CHANGELOG.md as it was" same before.md

    printf '### Fixed\n\n- **B fix** one.\n' > "$t/d/fix-b.md"
    printf '### Known issues\n\n- **A issue**.\n\n### New\n\n- **A new** one,\n  wrapped.\n' > "$t/d/feature-a.md"
    printf '### Improved\n\n- **C better**.\n- **C better again**.\n' > "$t/d/chore-c.md"
    cat > "$t/want.md" <<'EOF'
# Changelog

## Unreleased

### Highlights

Prose stays as it is.

### New

- **Old new** entry.
  Its second line.
- **A new** one,
  wrapped.

### Improved

- **C better**.
- **C better again**.

### Fixed

- **Old fix** entry.
- **B fix** one.

### Known issues

- **A issue**.

## 1.1.0 (2026-12-12)

### Fixed

- **Released fix**.
EOF
    expect "several sections: check passes" here check
    here gather --dry-run > "$t/dry" 2>&1
    expect "the dry run prints the entries" grep -qx -- '- \*\*C better again\*\*\.' "$t/dry"
    expect "the dry run changes nothing" same before.md
    expect "the dry run keeps the files" test -e "$t/d/fix-b.md"
    expect "several sections: gather" here gather
    expect "several sections land in order, old entries untouched" cmp "$t/CHANGELOG.md" "$t/want.md"
    expect "the gathered files are deleted" test ! -e "$t/d/feature-a.md"
    expect "the README stays" test -e "$t/d/README.md"
    expect "a second run passes" here gather
    expect "a second run changes nothing" same want.md
    printf '### Fixed\n\n- **B fix** one.\n' > "$t/d/fix-b.md"
    expect "an entry already gathered: gather passes" here gather
    expect "an entry already gathered is not added again" same want.md

    local bad
    for bad in '### Added\n\n- **X**.\n' '- **X** with no section.\n' '### Fixed\n- **X**.\n' '### Fixed\n\n' \
        '### Fixed\n\nplain text\n' '### Fixed\n\n- **X**.\n\n### Fixed\n\n- **Y**.\n' '### Fixed\n\n- **X**.'; do
        printf '%b' "$bad" > "$t/d/fix-x.md"
        refuse "malformed refused by check: $bad" here check
        refuse "malformed refused by gather: $bad" here gather
        expect "a refused gather changes nothing: $bad" same want.md
        expect "a refused gather keeps the file: $bad" test -e "$t/d/fix-x.md"
    done
    rm -f "$t/d/fix-x.md"
    printf '### Fixed\n\n- **X**.\n' > "$t/d/Fix X.md"
    refuse "a name that is not a branch slug is refused" here check
    [ "$fail" = 0 ] && echo "changelog self-test: all passed"
    return "$fail"
}

case "${1:-}" in
    check) check ;;
    gather) shift; gather "$@" ;;
    self-test) self_test ;;
    *) sed -n '5,8p' "$0" | sed 's/^# //'; exit 2 ;;
esac
