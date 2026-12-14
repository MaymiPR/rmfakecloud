#!/bin/sh
# Sets up a reMarkable for this server, on the reMarkable, over SSH. The web ui's Devices page, "Add a tablet", shows
# the commands that copy it over and run it:
#
#   sh homecloud-setup.sh [--upstream URL] [CODE]     set up: patches, the cloud proxy, the pairing code
#   sh homecloud-setup.sh --repair [--upstream URL]   after a software update: the cloud proxy only
#
# Every write is printed first and done only after "y". It writes under /home/root, and runs the cloud proxy's own
# installer (/home/root/rmfakecloud/install.sh), which writes /etc/hosts and the system's certificate store. It never
# touches the bootloader, the partitions, the A/B slots, the update mechanism or the firmware.
#
# The server appends the patches it serves after the "exit" at the end, each under a line "#==> <name>".
set -eu

SERVER='@SERVER@'
# HOMECLOUD_ROOT and HOMECLOUD_TTY are for the server's own test, which runs this in a folder with answers from a file
ROOT=${HOMECLOUD_ROOT:-}
TTY=${HOMECLOUD_TTY:-/dev/tty}
XOVI=$ROOT/home/root/xovi/exthome/qt-resource-rebuilder
PROXY=$ROOT/home/root/rmfakecloud
PAIR=$ROOT/home/root/.config/homecloud/pair-code
SELF=$0

repair=no
upstream=''
code=''
while [ $# -gt 0 ]; do
    case $1 in
        --repair) repair=yes ;;
        --upstream) upstream=${2:?--upstream needs an address}; shift ;;
        -h | --help) sed -n '2,12p' "$SELF"; exit 0 ;;
        *) code=$1 ;;
    esac
    shift
done

say() { printf '%s\n' "$*"; }
# asks on the terminal
ask() {
    printf '\n%s\nDo it? [y/N] ' "$*"
    answer=''
    read -r answer <&3 || true
    case $answer in y | Y | yes | YES) return 0 ;; *) say "Skipped."; return 1 ;; esac
}
# a file appended by the server
part() { awk -v f="$1" '/^#==> /{p = ($2 == f); next} p' "$SELF"; }

# the answers are read from the terminal, so they also come when the script itself was piped in
exec 3<"$TTY"
[ -e "$ROOT/usr/bin/xochitl" ] || { say "This is not a reMarkable (no /usr/bin/xochitl). Nothing was changed."; exit 1; }
# os-release names the software as IMG_VERSION or VERSION_ID; either is enough to warn about another version
version=$(sed -n -e 's/^IMG_VERSION=//p' -e 's/^VERSION_ID=//p' "$ROOT/etc/os-release" 2>/dev/null | tr -d '"' | head -n 1)
say "reMarkable software ${version:-of an unknown version}; server ${SERVER}"

if [ "$repair" = no ]; then
    say ""
    say "1. Patches for the reMarkable's interface (software 3.29.1 with xovi)"
    case $version in 3.29.1.*) ;; *) say "   These patches are made for 3.29.1; this reMarkable runs ${version:-another version}." ;; esac
    if [ ! -d "$XOVI" ]; then
        say "   $XOVI is not there: xovi with qt-resource-rebuilder is not installed. Patches skipped."
    else
        for f in homecloud-3.29.qmd pairing-3.29.qmd; do
            if [ -z "$(part "$f")" ]; then
                say "   $f is not in this script. Skipped."
            elif ask "Write $XOVI/$f ($(part "$f" | wc -l) lines)."; then
                part "$f" >"$XOVI/$f.new" && mv "$XOVI/$f.new" "$XOVI/$f"
                say "Written."
            fi
        done
    fi
fi

say ""
say "2. The cloud proxy: reMarkable's cloud names in /etc/hosts and its certificate authority in the trust store"
if [ ! -x "$PROXY/install.sh" ]; then
    say "   $PROXY/install.sh is not there. Install rmfakecloud-proxy first, as docs/remarkable/setup.md says, then run"
    say "   this again."
else
    if [ -z "$upstream" ]; then
        printf 'The address the proxy passes everything on to [%s]: ' "$SERVER"
        read -r upstream <&3 || true
        upstream=${upstream:-$SERVER}
    fi
    if ask "Run $PROXY/install.sh install $upstream (it writes /etc/hosts, the trust store and the proxy's service)."; then
        "$PROXY/install.sh" install "$upstream"
        say "Done."
    fi
fi

if [ "$repair" = no ] && [ -n "$code" ]; then
    say ""
    say "3. The pairing code"
    case $code in
        [a-z][a-z][a-z][a-z][a-z][a-z][a-z][a-z]) ;;
        *) say "   \"$code\" is not a pairing code of eight letters. Skipped."; code='' ;;
    esac
    if [ -n "$code" ] && ask "Write the code to $PAIR (the pairing patch reads it once and empties it)."; then
        mkdir -p "$(dirname "$PAIR")"
        umask 077
        printf '%s\n' "$code" >"$PAIR"
        say "Written. It works once and for a few minutes."
    fi
fi

say ""
say "Restart xovi, as after any patch, to load the patches."
say "Then, if it is not paired yet, open Settings, Account: with the pairing patch it pairs by itself."
exit 0
