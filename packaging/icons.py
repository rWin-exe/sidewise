#!/usr/bin/env python3
"""Makes the files for icons and the installer from the drawings.

Needs rsvg-convert and ImageMagick.
"""
import struct
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent


def png(size, share=1.0):
    """The icon as a picture. `share` leaves an empty edge around it."""
    drawing = HERE / ("icon-16.svg" if size == 16 else "icon.svg")
    inner = round(size * share)
    edge = (size - inner) / 2
    args = ["-w", inner, "-h", inner, "--page-width", size, "--page-height", size, "--left", edge, "--top", edge]
    return subprocess.run(["rsvg-convert", *map(str, args), drawing], stdout=subprocess.PIPE, check=True).stdout


def ico(sizes):
    pictures = [png(s) for s in sizes]
    head, at = struct.pack("<HHH", 0, 1, len(sizes)), 6 + 16 * len(sizes)
    for size, data in zip(sizes, pictures):
        # A size of 256 is written as 0.
        head += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), at)
        at += len(data)
    return head + b"".join(pictures)


def icns():
    # On a Mac icons have more room around them than elsewhere.
    kinds = [("icp4", 16), ("icp5", 32), ("ic11", 32), ("ic12", 64), ("ic07", 128), ("ic13", 256), ("ic08", 256), ("ic14", 512), ("ic09", 512), ("ic10", 1024)]
    body = b""
    for kind, size in kinds:
        data = png(size, 1.0 if size == 16 else 0.86)
        body += kind.encode() + struct.pack(">I", len(data) + 8) + data
    return b"icns" + struct.pack(">I", len(body) + 8) + body


(HERE / "icon.png").write_bytes(png(256))
(HERE / "icon.ico").write_bytes(ico([16, 20, 24, 32, 40, 48, 64, 128, 256]))
(HERE / "icon.icns").write_bytes(icns())
side = subprocess.run(["rsvg-convert", HERE / "windows/side.svg"], stdout=subprocess.PIPE, check=True).stdout
subprocess.run(["convert", "png:-", "-alpha", "off", "-colors", "64", "-type", "Palette", f"BMP3:{HERE}/windows/side.bmp"], input=side, check=True)
