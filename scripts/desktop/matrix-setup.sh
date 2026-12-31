#!/bin/sh
# Prepares this machine for the compositor matrix (docs/desktop.md), for USER: a vkms DRM
# device "bentwire" with two outputs (KWin and Hyprland render on it without a GPU), access
# to it and to its connectors' hot-plug switch, and a udev rule that hands the matrix's
# uinput mouse and keyboard (scripts/desktop/uinput.py) to USER's group. Run as root:
#
#   sudo scripts/desktop/matrix-setup.sh [USER]        (default: $SUDO_USER)
#   sudo scripts/desktop/matrix-setup.sh --remove
#
# Connector status (hot-plug): echo 2 > /sys/kernel/config/vkms/bentwire/connectors/n1/status
# unplugs the second output, echo 1 plugs it back.
set -eu
D=/sys/kernel/config/vkms/bentwire
RULE=/etc/udev/rules.d/70-bentwire-matrix.rules
modprobe vkms
[ -d /sys/kernel/config/vkms ] || { echo "vkms has no configfs here (kernel too old)" >&2; exit 1; }
if [ "${1:-}" = --remove ]; then
    rm -f "$RULE"
    [ -d "$D" ] || exit 0
    echo 0 >"$D/enabled"
    for i in 0 1; do
        rm -f "$D/planes/p$i/possible_crtcs/c$i" "$D/encoders/e$i/possible_crtcs/c$i" \
            "$D/connectors/n$i/possible_encoders/e$i"
        rmdir "$D/planes/p$i" "$D/crtcs/c$i" "$D/encoders/e$i" "$D/connectors/n$i"
    done
    rmdir "$D"
    exit 0
fi
user=${1:-${SUDO_USER:?give the user}}
# Set when the device appears: libinput opens it at once and gives up on a node it cannot open.
printf 'SUBSYSTEM=="input", KERNEL=="event*", ATTRS{name}=="bentwire test *", GROUP="%s", MODE="0660"\n' \
    "$(id -gn "$user")" >"$RULE"
udevadm control --reload
if [ ! -d "$D" ]; then
    mkdir "$D"
    for i in 0 1; do
        mkdir "$D/planes/p$i" "$D/crtcs/c$i" "$D/encoders/e$i" "$D/connectors/n$i"
        echo 1 >"$D/planes/p$i/type" # primary
        ln -s "$D/crtcs/c$i" "$D/planes/p$i/possible_crtcs/"
        ln -s "$D/crtcs/c$i" "$D/encoders/e$i/possible_crtcs/"
        ln -s "$D/encoders/e$i" "$D/connectors/n$i/possible_encoders/"
    done
    echo 1 >"$D/enabled"
    udevadm settle
fi
for i in 0 1; do chown "$user" "$D/connectors/n$i/status"; done
# Also the module's own device (one output; Hyprland runs there).
is_vkms() { case "$(readlink -f "$1/device")" in /sys/devices/faux/bentwire | /sys/devices/faux/vkms) ;; *) false ;; esac; }
for c in /sys/class/drm/card[0-9]*; do
    case "$c" in *-*) continue ;; esac
    n=$(find /sys/class/drm -maxdepth 1 -name "${c##*/}-Virtual-*" | wc -l)
    if is_vkms "$c"; then
        # The user's own group, not an ACL: rootless podman (Hyprland) does not see ACLs.
        chgrp "$(id -gn "$user")" "/dev/dri/${c##*/}"
        chmod 660 "/dev/dri/${c##*/}"
        echo "/dev/dri/${c##*/}"
    fi
done
