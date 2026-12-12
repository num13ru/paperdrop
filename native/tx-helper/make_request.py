#!/usr/bin/env python3
"""Wrap an existing raw 802.11 frame for the one-frame probe; never sends it."""
import argparse
import struct
from pathlib import Path


def wrap(frame):
    if not 32 <= len(frame) <= 2304:
        raise ValueError("Frame must contain 32 through 2304 bytes, without radiotap or FCS")
    fc, = struct.unpack_from("<H", frame)
    if fc & (0x0300 | 0x4000 | 0x8000):
        raise ValueError("ToDS, FromDS, protected, and ordered frames are unsupported")
    kind = fc & 0xFC
    if kind == 0xD0:
        if frame[24:29] != bytes.fromhex("7f0017f208"):
            raise ValueError("Only AWDL vendor action frames are accepted")
    elif kind == 0x08:
        if frame[24:32] != bytes.fromhex("aaaa030017f20800"):
            raise ValueError("Only non-QoS AWDL data frames are accepted")
    else:
        raise ValueError("Only vendor actions and non-QoS data are supported by this probe")
    return b"KTX1" + struct.pack("<HH", len(frame), 0) + frame


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("frame", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        result = wrap(args.frame.read_bytes())
    except (OSError, ValueError) as error:
        parser.error(str(error))
    with args.output.open("xb") as target:
        target.write(result)
    print("Prepared %d-byte request; nothing transmitted" % len(result))


if __name__ == "__main__":
    main()
