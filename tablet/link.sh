#!/bin/sh
# The tablet link's dispatcher, on the reMarkable: /home/root/.homecloud/link.sh. The server's key for this tablet is
# in /home/root/.ssh/authorized_keys with this as its forced command, so that key runs nothing but the actions named
# here, whatever command the server sends:
#
#   no-port-forwarding,no-agent-forwarding,no-X11-forwarding,no-pty,command="/home/root/.homecloud/link.sh TAG" KEY TAG
#
# TAG names the server's key (rmfakecloud-link-<id>); the action is the command the server sent
# ($SSH_ORIGINAL_COMMAND). It never touches the bootloader, the partitions, the A/B slots, the update mechanism or
# the firmware.

tag=$1
keys=/home/root/.ssh/authorized_keys
xovi=/home/root/xovi/exthome/qt-resource-rebuilder
pair=/home/root/.config/homecloud/pair-code
proxy=/home/root/rmfakecloud/install.sh
restore=/home/root/.vellum/bin/mount-restore
mods=/home/root/xovi/start
conf=/home/root/.config/remarkable/xochitl.conf
# the dispatcher's own version: the server asks a tablet with an older one to be linked again
dispatcher=9

# how often the interface started in the last 10 minutes
starts() { journalctl -u xochitl --since -10min --no-pager -o cat 2>/dev/null | grep -c '^Started' || true; }
# how long ago each of those starts was, in seconds, oldest first
ages() {
    now=$(date +%s)
    journalctl -u xochitl --since -10min --no-pager -o short-unix 2>/dev/null | sed -n 's/^\([0-9]*\)\..*: Started .*/\1/p' |
        while read -r t; do printf ' %s' $((now - t)); done
}
# an action that starts the interface N times runs only when the last 10 minutes then hold at most 3 starts: the
# interface's service reboots the tablet after more than 4
room() {
    n=$(starts)
    [ $((n + $1)) -le 3 ] || { echo "homecloud-link: the interface started $n times in the last 10 minutes" >&2; exit 3; }
}
# the input, at most $2 bytes, into $1.homecloud, then moved over $1 only when its sha256 is $3: an input that did
# not arrive whole leaves the old file in place. BusyBox's head has no -c, so dd reads it, in whole blocks.
receive() {
    rm -f "$1.homecloud"
    dd bs=65536 count=$(($2 / 65536)) iflag=fullblock of="$1.homecloud" 2>/dev/null
    got=$(sha256sum "$1.homecloud" 2>/dev/null | cut -d' ' -f1)
    if [ ! -s "$1.homecloud" ] || [ "$got" != "$3" ]; then
        rm -f "$1.homecloud"
        echo "homecloud-link: $1 did not arrive whole; the old file stays" >&2
        exit 4
    fi
}
# whether the tablet has xovi, whose start loads the mods
xovi() { [ -x "$mods" ]; }
# starts the interface: through xovi's start, which loads the mods, or else plainly
start_ui() {
    if xovi; then "$mods" >/dev/null 2>&1; else systemctl restart xochitl; fi
}
# whether the running interface has loaded xovi: yes, no, or none when the tablet has no xovi
loaded() {
    xovi || { echo none; return; }
    i=0
    while [ $i -lt 20 ]; do
        p=$(pidof xochitl) && grep -q xovi "/proc/$p/maps" 2>/dev/null && { echo yes; return; }
        sleep 1
        i=$((i + 1))
    done
    echo no
}

case $tag in
    rmfakecloud-link-*) ;;
    *) echo "homecloud-link: no key tag" >&2; exit 2 ;;
esac

# the action and its one argument; no word of it is ever run or expanded
set -f
# shellcheck disable=SC2086
set -- ${SSH_ORIGINAL_COMMAND:-}
action=${1:-}
arg=${2:-}
want=${3:-}
[ $# -le 3 ] || { echo "homecloud-link: an action takes two arguments at most" >&2; exit 2; }

case $action in
    status)
        # the link works: the software version, for the server to check its actions against, this file's, and the
        # board ("reMarkable Chiappa"), for the server to name the model
        version=$(sed -n 's/^IMG_VERSION="\{0,1\}\([^"]*\)"\{0,1\}$/\1/p' /etc/os-release)
        board=$(tr -d '\000' < /proc/device-tree/model 2>/dev/null)
        echo "homecloud-link ok $version $dispatcher $board"
        ;;
    templates)
        # the page templates, as a tar stream of the .template files; nothing is written
        cd /usr/share/remarkable/templates || exit 1
        tar -cf - -- *.template
        ;;
    program)
        # the interface's program, whose resources hold its fonts; nothing is written
        cat /usr/bin/xochitl
        ;;
    patch)
        # one of the Home cloud patches, from the input, into xovi's qt-resource-rebuilder; at most 1 MB
        case $arg in
            homecloud-3.29.qmd | pairing-3.29.qmd) ;;
            *) echo "homecloud-link: not a patch of the link" >&2; exit 2 ;;
        esac
        [ -d "$xovi" ] || { echo "homecloud-link: xovi with qt-resource-rebuilder is not installed" >&2; exit 1; }
        receive "$xovi/$arg" 1048576 "$want"
        mv "$xovi/$arg.homecloud" "$xovi/$arg"
        echo "homecloud-link written $xovi/$arg"
        ;;
    code)
        # a pairing code of eight letters, which the pairing patch reads once and empties
        case $arg in
            [a-z][a-z][a-z][a-z][a-z][a-z][a-z][a-z]) ;;
            *) echo "homecloud-link: not a pairing code" >&2; exit 2 ;;
        esac
        mkdir -p "${pair%/*}"
        (umask 077 && printf '%s\n' "$arg" >"$pair")
        [ "$(cat "$pair" 2>/dev/null)" = "$arg" ] || { echo "homecloud-link: the pairing code was not written" >&2; exit 4; }
        echo "homecloud-link written $pair"
        ;;
    installer)
        # ddvk's rmfakecloud-proxy installer, from the input, into /home/root/rmfakecloud; only a release this link
        # pins (v0.0.11: installer-rmpro.sh for the Paper Pro family, installer-rm12.sh for reMarkable 1 and 2)
        case $arg in
            837fef38dacebf196b0ff012b59c10440f3ff23a2270d7c70b4f01aa6a608535 | \
                aefa10e7c9924f8157bac899bb92173f916f842b6b5e830303adce2204afb227) ;;
            *) echo "homecloud-link: not a pinned release of the proxy's installer" >&2; exit 2 ;;
        esac
        mkdir -p "${proxy%/*}"
        receive "$proxy" 8388608 "$arg"
        chmod 755 "$proxy.homecloud"
        mv "$proxy.homecloud" "$proxy"
        echo "homecloud-link written $proxy"
        ;;
    token)
        # whether the interface still holds a device token, so it thinks it is paired; never the token itself
        if grep -q '^devicetoken=..*' "$conf" 2>/dev/null; then
            echo "homecloud-link token yes"
        else
            echo "homecloud-link token no"
        fi
        ;;
    installed)
        # the sha256 of the proxy's installer on the tablet, or none
        if [ -f "$proxy" ]; then
            echo "homecloud-link installed $(sha256sum "$proxy" | cut -d' ' -f1)"
        else
            echo "homecloud-link installed none"
        fi
        ;;
    proxy)
        # the cloud proxy, by its own installer, passing everything on to the address given: it writes /etc/hosts,
        # the proxy's service, its certificate authority into the trust store, and restarts the interface;
        # Vellum's mount-restore then makes the system partition read-only again
        case $arg in
            http://?* | https://?*) ;;
            *) echo "homecloud-link: not an address" >&2; exit 2 ;;
        esac
        case $arg in
            *[!A-Za-z0-9.:/_-]*) echo "homecloud-link: not an address" >&2; exit 2 ;;
        esac
        host=${arg#*://}
        host=${host%%[:/]*}
        case $host in
            localhost | *.localhost | 127.* | appspot.com | *.appspot.com | remarkable.com | *.remarkable.com | \
                remarkable.engineering | *.remarkable.engineering)
                echo "homecloud-link: the proxy answers for $host itself" >&2; exit 2 ;;
        esac
        [ -x "$proxy" ] || { echo "homecloud-link: the cloud proxy's installer is not on the tablet" >&2; exit 1; }
        # the installer starts the interface once without xovi (it unmounts /etc, which holds xovi's drop-in), and
        # xovi's start once more to load the mods
        if xovi; then room 2; else room 1; fi
        if ! said=$("$proxy" install "$arg" </dev/null 2>&1); then
            printf '%s\n' "$said" | tail -n 5 >&2
            if [ -x "$restore" ]; then "$restore" >/dev/null 2>&1; fi
            if xovi; then "$mods" >/dev/null 2>&1; fi
            exit 1
        fi
        if [ -x "$restore" ]; then "$restore" >/dev/null 2>&1; fi
        if xovi; then "$mods" >/dev/null 2>&1; fi
        echo "homecloud-link proxy installed $(loaded)"
        ;;
    starts)
        echo "homecloud-link starts $(starts)$(ages)"
        ;;
    restart)
        # the interface restarts, through xovi's start when xovi is there, so the mods load
        room 1
        start_ui
        echo "homecloud-link restarted $(loaded)"
        ;;
    unlink)
        # takes this key off the tablet; the dispatcher goes too when no other server's key uses it
        if [ -f "$keys" ]; then
            grep -v " $tag\$" "$keys" > "$keys.homecloud" || true
            chmod 600 "$keys.homecloud"
            mv "$keys.homecloud" "$keys"
        fi
        grep -q 'command="/home/root/.homecloud/link.sh ' "$keys" 2>/dev/null || rm -f /home/root/.homecloud/link.sh
        echo "homecloud-link unlinked"
        ;;
    *)
        echo "homecloud-link: not an action of the link" >&2
        exit 2
        ;;
esac
