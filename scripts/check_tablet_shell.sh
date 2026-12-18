#!/usr/bin/env bash
# Looks through the scripts that run on the tablet (tablet/*.sh) for what its BusyBox does not have, so that fails here
# and not on a tablet: head with a byte or line count as an option, od with -A, -N or -j, mktemp and readlink -f.
# flock is allowed: the tablet's BusyBox has it. Comment lines are left out. Also fails on a "# shellcheck disable" line that gives no reason: the reason is
# the comment line above it, or text after it on the same line. Prints the file and line of each, and exits 1 when
# there is one.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1
found=0
report() { # what, then "file:line" lines on standard input
    while IFS= read -r hit; do
        [ -n "$hit" ] || continue
        found=1
        echo "check_tablet_shell: $1 at $hit"
    done
}
spelling() { # name, extended regular expression
    report "$1" < <(git grep -n -I -E -e "$2" -- 'tablet/*.sh' | grep -v -E '^[^:]+:[0-9]+:[[:space:]]*#' | cut -d: -f1,2)
}
spelling "head -c (use dd)" '(^|[^A-Za-z0-9_-])head[[:space:]]+(-[a-z]*c|--bytes)'
spelling "head -N (use sed -n or head -n N)" '(^|[^A-Za-z0-9_-])head[[:space:]]+-[0-9]'
spelling "od -A, -N or -j (use hexdump or dd)" '(^|[^A-Za-z0-9_-])od[[:space:]]+(-[a-zA-Z]*[ANj]|.*[[:space:]]-[a-zA-Z]*[ANj])'
spelling "mktemp (name the file)" '(^|[^A-Za-z0-9_-])mktemp([^A-Za-z0-9_-]|$)'
spelling "readlink -f (use realpath or cd and pwd)" '(^|[^A-Za-z0-9_-])readlink[[:space:]]+-[a-z]*f'

# a shellcheck rule is switched off only with its reason beside it
reasons() {
    local file
    while IFS= read -r file; do
        awk -v file="$file" '
            /^[[:space:]]*# shellcheck disable=[A-Z0-9,]+[[:space:]]*$/ && previous !~ /^[[:space:]]*#/ { print file ":" NR }
            { if ($0 !~ /^[[:space:]]*# shellcheck /) previous = $0 }
        ' "$file"
    done < <(git ls-files 'tablet/*.sh')
}
report "a shellcheck rule switched off without a reason" < <(reasons)

if [ "$found" = 0 ]; then echo "check_tablet_shell: nothing found"; fi
exit "$found"
