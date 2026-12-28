"""Writes a short voice message of the kind chat programs save: Opus in an Ogg file, two seconds of silence.
No program for sound is needed for it: the file is put together byte by byte."""
import struct, sys


def crc(data):
    c = 0
    for b in data:
        c ^= b << 24
        for _ in range(8):
            c = ((c << 1) ^ 0x04C11DB7) & 0xFFFFFFFF if c & 0x80000000 else (c << 1) & 0xFFFFFFFF
    return c


def page(kind, granule, number, packets):
    lacing = b"".join(bytes([255] * (len(p) // 255) + [len(p) % 255]) for p in packets)
    head = b"OggS" + struct.pack("<BBqIII", 0, kind, granule, 0x4B657074, number, 0) + bytes([len(lacing)]) + lacing
    whole = head + b"".join(packets)
    return whole[:22] + struct.pack("<I", crc(whole)) + whole[26:]


head = b"OpusHead" + struct.pack("<BBHIHB", 1, 1, 312, 48000, 0, 0)
tags = b"OpusTags" + struct.pack("<I", 4) + b"Kept" + struct.pack("<I", 0)
quiet = bytes([0xF8, 0xFF, 0xFE])  # 20 ms of nothing
out = page(2, 0, 0, [head]) + page(0, 0, 1, [tags])
for i in range(2):
    out += page(4 if i == 1 else 0, (i + 1) * 50 * 960, 2 + i, [quiet] * 50)
open(sys.argv[1], "wb").write(out)
