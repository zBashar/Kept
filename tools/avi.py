"""Writes a small video without sound for the test: plain pictures in an AVI, which Windows plays without any add-on."""
import struct, sys

W, H, FPS, N = 160, 120, 10, 40


def chunk(name, data):
    return name + struct.pack("<I", len(data)) + data + (b"\0" if len(data) % 2 else b"")


def lst(kind, data):
    return chunk(b"LIST", kind + data)


size = W * H * 3
frames, index = b"", b""
for n in range(N):
    row = bytearray()
    for x in range(W):
        on = (x + n * 4) % 40 < 20
        row += bytes((60, 120, 230) if on else (30, 30, 30))
    picture = bytes(row) * H
    index += b"00db" + struct.pack("<III", 0x10, 4 + len(frames), size)
    frames += chunk(b"00db", picture)
avih = struct.pack("<14I", 1000000 // FPS, size * FPS, 0, 0x10, N, 0, 1, size, W, H, 0, 0, 0, 0)
strh = b"vids" + b"DIB " + struct.pack("<IHHIIIIIIII4h", 0, 0, 0, 0, 1, FPS, 0, N, size, 0xFFFFFFFF, 0, 0, 0, W, H)
strf = struct.pack("<IiiHHIIiiII", 40, W, H, 1, 24, 0, size, 0, 0, 0, 0)
head = lst(b"hdrl", chunk(b"avih", avih) + lst(b"strl", chunk(b"strh", strh) + chunk(b"strf", strf)))
body = b"AVI " + head + lst(b"movi", frames) + chunk(b"idx1", index)
open(sys.argv[1], "wb").write(b"RIFF" + struct.pack("<I", len(body)) + body)
