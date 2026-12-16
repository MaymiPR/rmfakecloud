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
# the dispatcher's own version: the server asks a tablet with an older one to be linked again
dispatcher=2

case $tag in
    rmfakecloud-link-*) ;;
    *) echo "homecloud-link: no key tag" >&2; exit 2 ;;
esac

case ${SSH_ORIGINAL_COMMAND:-} in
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
