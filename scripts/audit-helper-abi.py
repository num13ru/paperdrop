#!/usr/bin/env python3
"""Compare required KODrop imports to version records in the saved PW6 driver."""

import argparse
import hashlib
from pathlib import Path
import re
import struct
import subprocess
import sys


STOCK_HASH = "bf1fac240009ac90057377642331791079f07dee0ef48844bdae5766cb9044eb"
RX_HASH = "e71373d4270f45b60e172f1bf34d5d486f04c9dafa12e4d8250e7619d3418d3e"
TX_HASH = "fc6c826416386d29ab742babf09b5222452cd19ac779dc0b435923fe101ef458"
VERSION_RECORD = struct.Struct("<I60s")
VERSION_SECTION = re.compile(
    r"__versions\s+PROGBITS\s+[0-9a-f]+\s+([0-9a-f]+)\s+([0-9a-f]+)"
)


def imports(path, expected_hash):
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != expected_hash:
        raise ValueError(f"{path}: unexpected SHA-256")
    if data[:6] != b"\x7fELF\x01\x01" or struct.unpack_from("<HH", data, 16) != (1, 40):
        raise ValueError(f"{path}: expected a little-endian relocatable ARM ELF32")

    sections = subprocess.check_output(["llvm-readelf", "-SW", path], text=True)
    section = VERSION_SECTION.search(sections)
    if section is None:
        raise ValueError(f"{path}: missing __versions section")
    offset, size = (int(value, 16) for value in section.groups())
    if not size or size % VERSION_RECORD.size or offset + size > len(data):
        raise ValueError(f"{path}: invalid __versions section bounds")

    versions = {}
    for crc, field in VERSION_RECORD.iter_unpack(data[offset:offset + size]):
        name, separator, _ = field.partition(b"\0")
        name = name.decode("ascii")
        if not name or not separator or name in versions:
            raise ValueError(f"{path}: invalid or duplicate versioned symbol {name!r}")
        versions[name] = crc

    symbols = subprocess.check_output(
        ["llvm-nm", "--undefined-only", "--format=posix", path], text=True
    )
    undefined = {line.split()[0] for line in symbols.splitlines() if line.strip()}
    # module_layout is checked by the kernel without being an undefined ELF symbol.
    if versions.keys() - undefined - {"module_layout"}:
        raise ValueError(f"{path}: unexpected version records without ELF imports")
    return {name: versions.get(name) for name in undefined | versions.keys()}


def compare(stock, rx, tx, generated=None):
    def show(module, name):
        if name not in module:
            return "—"
        crc = module[name]
        return f"`0x{crc:08x}`" if crc is not None else "unversioned"

    print("| Symbol | RX reference | TX reference | Target stock driver | Status |")
    print("| --- | --- | --- | --- | --- |")
    for name in sorted(rx.keys() | tx.keys()):
        requirements = [module[name] for module in (rx, tx) if name in module]
        target = stock.get(name)
        if target is None or None in requirements:
            status = "Needs target evidence"
        elif any(value != target for value in requirements):
            status = "Version mismatch"
        else:
            status = "Version matches"
        values = (show(module, name) for module in (rx, tx, stock))
        print("| " + " | ".join((f"`{name}`", *values, status)) + " |")
    if generated is None:
        return

    print("\n| Symbol | Generated CRC | Export | Owner | Namespace |")
    print("| --- | --- | --- | --- | --- |")
    for name in sorted(rx.keys() | tx.keys()):
        crc, kind, owner, namespace = generated.get(name, (None, "—", "—", "—"))
        value = f"`0x{crc:08x}`" if crc is not None else "unresolved"
        print(f"| `{name}` | {value} | {kind} | {owner} | {namespace or '—'} |")


def read_symvers(path):
    result = {}
    for line in path.read_text().splitlines():
        crc, name, owner, kind, namespace = line.split("\t")
        row = (int(crc, 16), kind, owner, namespace)
        if name in result and row != result[name]:
            raise ValueError(f"{path}: conflicting export records for {name}")
        result[name] = row
    if not result:
        raise ValueError(f"{path}: empty export table")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stock_driver", type=Path, help="saved PW6 5.17.1.0.4 wlan_drv_gen4m.ko")
    parser.add_argument("kodrop_bin", type=Path, help="bin/ from the pinned KODrop checkout")
    parser.add_argument("--kernel-symvers", type=Path, help="locally generated export table")
    args = parser.parse_args()
    try:
        stock = imports(args.stock_driver, STOCK_HASH)
        rx = imports(args.kodrop_bin / "kodrop_rx_probe.ko", RX_HASH)
        tx = imports(args.kodrop_bin / "kodrop_tx_probe.ko", TX_HASH)
        generated = read_symvers(args.kernel_symvers) if args.kernel_symvers else None
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"ABI audit: {error}", file=sys.stderr)
        return 1
    compare(stock, rx, tx, generated)
    if generated is not None:
        required = rx.keys() | tx.keys()
        absent = sorted(required - generated.keys())
        mismatches = sorted(
            name for name in required & stock.keys() & generated.keys()
            if stock[name] is not None and stock[name] != generated[name][0]
        )
        if absent or mismatches:
            print(f"Missing generated exports: {', '.join(absent) or 'none'}", file=sys.stderr)
            print(f"Generated CRC mismatches against stock: {', '.join(mismatches) or 'none'}",
                  file=sys.stderr)
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
