#!/usr/bin/env python3
"""A kernel mouse and keyboard (uinput) for the matrix: their events take the path of real
hardware (udev, libinput, pointer acceleration) into the compositor. Run as root; the udev
rule of scripts/desktop/matrix-setup.sh hands the event nodes to the user's group, so a
compositor running as the user (libseat noop) opens them.

    sudo uinput.py < commands

Commands, one per line: "rel DX DY", "burst N DX DY US" (N relative steps US microseconds
apart, a 1000 Hz mouse at 1000), "press B" / "release B" (B: 1 left, 2 middle, 3 right),
"wheel N", "key esc|tab|enter", "sleep MS". Prints "ready" once both devices exist.
"""

import fcntl
import os
import struct
import subprocess
import sys
import time

UI_SET_EVBIT, UI_SET_KEYBIT, UI_SET_RELBIT = 0x40045564, 0x40045565, 0x40045566
UI_DEV_SETUP, UI_DEV_CREATE, UI_DEV_DESTROY = 0x405C5503, 0x5501, 0x5502
EV_SYN, EV_KEY, EV_REL = 0, 1, 2
REL_X, REL_Y, REL_WHEEL = 0, 1, 8
BUTTONS = {"1": 0x110, "2": 0x112, "3": 0x111}
KEYS = {"esc": 1, "tab": 15, "enter": 28}


def create(name, evbits, keys=(), rels=()):
    fd = os.open("/dev/uinput", os.O_WRONLY | os.O_NONBLOCK)
    for ev in evbits:
        fcntl.ioctl(fd, UI_SET_EVBIT, ev)
    for k in keys:
        fcntl.ioctl(fd, UI_SET_KEYBIT, k)
    for r in rels:
        fcntl.ioctl(fd, UI_SET_RELBIT, r)
    # struct uinput_setup: input_id (bustype USB, vendor, product, version), name, ff max
    fcntl.ioctl(fd, UI_DEV_SETUP, struct.pack("4H80sI", 3, 0x1209, 0xB017, 1, name.encode(), 0))
    fcntl.ioctl(fd, UI_DEV_CREATE)
    return fd


def emit(fd, events):
    for t, c, v in events + [(EV_SYN, 0, 0)]:
        os.write(fd, struct.pack("llHHi", 0, 0, t, c, v))


mouse = create("bentwire test mouse", (EV_KEY, EV_REL), BUTTONS.values(), (REL_X, REL_Y, REL_WHEEL))
kbd = create("bentwire test keyboard", (EV_KEY,), KEYS.values())
subprocess.run(["udevadm", "settle"], check=False)
print("ready", flush=True)
try:
    for line in sys.stdin:
        w = line.split()
        if not w:
            continue
        if w[0] == "rel":
            emit(mouse, [(EV_REL, REL_X, int(w[1])), (EV_REL, REL_Y, int(w[2]))])
        elif w[0] == "burst":
            for _ in range(int(w[1])):
                emit(mouse, [(EV_REL, REL_X, int(w[2])), (EV_REL, REL_Y, int(w[3]))])
                time.sleep(int(w[4]) / 1e6)
        elif w[0] in ("press", "release"):
            emit(mouse, [(EV_KEY, BUTTONS[w[1]], int(w[0] == "press"))])
        elif w[0] == "wheel":
            emit(mouse, [(EV_REL, REL_WHEEL, int(w[1]))])
        elif w[0] == "key":
            emit(kbd, [(EV_KEY, KEYS[w[1]], 1)])
            emit(kbd, [(EV_KEY, KEYS[w[1]], 0)])
        elif w[0] == "sleep":
            time.sleep(int(w[1]) / 1000)
finally:
    for fd in (mouse, kbd):
        fcntl.ioctl(fd, UI_DEV_DESTROY)
