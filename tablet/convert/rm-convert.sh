#!/bin/sh
# rM Convert's start hook: xovi's start runs every script in /home/root/xovi/scripts/post-start/, so the converter
# runs whenever the patched interface does. It is started as a transient unit, which leaves nothing on the system
# partition and is gone at the next boot until xovi starts again.
systemctl stop rm-convert 2>/dev/null
systemctl reset-failed rm-convert 2>/dev/null
[ -x /home/root/rm-convert/rm-convert ] || exit 0
exec systemd-run --quiet --unit rm-convert --description "rM Convert" -p Restart=on-failure -p RestartSec=5 \
    /home/root/rm-convert/rm-convert serve
