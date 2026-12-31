#!/usr/bin/env python3
"""Screenshot of a KWin output through org.kde.KWin.ScreenShot2, as a PPM (the matrix's grim
for KWin; needs KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1 in KWin's environment).

    kwin-shot.py OUT.ppm [OUTPUT NAME]   (without a name: the whole workspace)
"""

import os
import sys

from gi.repository import Gio, GLib

out = sys.argv[1]
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
r, w = os.pipe()
fds = Gio.UnixFDList.new()
idx = fds.append(w)
os.close(w)  # the fd list holds its own copy
opts = {"native-resolution": GLib.Variant("b", True)}
if len(sys.argv) > 2:
    method, args = "CaptureScreen", GLib.Variant("(sa{sv}h)", (sys.argv[2], opts, idx))
else:
    method, args = "CaptureWorkspace", GLib.Variant("(a{sv}h)", (opts, idx))
res, _ = bus.call_with_unix_fd_list_sync(
    "org.kde.KWin", "/org/kde/KWin/ScreenShot2", "org.kde.KWin.ScreenShot2", method, args,
    GLib.VariantType("(a{sv})"), Gio.DBusCallFlags.NONE, 10000, fds, None)
for fd in fds.steal_fds():  # our copy of the write end: EOF once KWin closes its own
    os.close(fd)
meta = res.unpack()[0]
width, height, stride = meta["width"], meta["height"], meta["stride"]
data = bytearray()
while len(data) < stride * height:
    b = os.read(r, 1 << 20)
    if not b:
        sys.exit("kwin-shot: short read")
    data.extend(b)
# QImage ARGB32 formats in memory on little endian: B, G, R, A.
px = bytearray(width * height * 3)
for y in range(height):
    row = data[y * stride:y * stride + width * 4]
    px[y * width * 3:(y + 1) * width * 3:3] = row[2::4]
    px[y * width * 3 + 1:(y + 1) * width * 3:3] = row[1::4]
    px[y * width * 3 + 2:(y + 1) * width * 3:3] = row[0::4]
with open(out, "wb") as f:
    f.write(b"P6\n%d %d\n255\n" % (width, height) + bytes(px))
