#!/usr/bin/env python3
"""Locate compiled-in helper instruction guards in a copied ARM driver ELF."""
import argparse
import json
import re
import struct
from pathlib import Path

from inspect_driver import ELF32


def occurrences(haystack, needle):
    start = 0
    while True:
        offset = haystack.find(needle, start)
        if offset < 0:
            return
        yield offset
        start = offset + 4


def owner(elf, section_index, offset):
    containing = []
    for symbol in elf.symbols:
        if (symbol["section_index"] == section_index and symbol["size"] and
                symbol["value"] <= offset < symbol["value"] + symbol["size"]):
            containing.append(symbol["name"])
    return sorted(containing)


def rx_guards(source):
    pattern = r'\{(0x[0-9a-f]+),\s*([1-4]),\s*\{([^}]+)\}\}'
    for offset, words, values in re.findall(pattern, source):
        count = int(words)
        yield (int(offset, 16), struct.pack(
            "<" + "I" * count, *[int(value.strip(), 16) for value in values.split(",")]))


def tx_guards(source):
    pattern = r'\{(0x[0-9a-f]+),\s*(\d+),\s*(\d+),\s*\{([^}]+)\}\}'
    for offset, check, length, values in re.findall(pattern, source):
        count = int(length)
        raw = bytes(int(value.strip(), 16) for value in values.split(","))
        yield int(offset, 16) + int(check), raw[:count]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("driver", type=Path)
    parser.add_argument("source", type=Path, help="RX C source or TX vendor_guards.h")
    args = parser.parse_args()
    elf = ELF32(args.driver)
    text = elf.by_section[".text"]
    code = elf.content(text)
    guards = tx_guards(args.source.read_text()) if args.source.suffix == ".h" else rx_guards(args.source.read_text())
    result = []
    for original, expected in guards:
        matches = list(occurrences(code, expected))
        result.append({
            "reference_offset": hex(original),
            "target_matches": [hex(offset) for offset in matches],
            "owners": [owner(elf, text["index"], offset) for offset in matches],
            "relocation_free": [not any(
                (text["index"], address) in elf.relocations
                for address in range(offset, offset + len(expected), 4)
            ) for offset in matches],
        })
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
