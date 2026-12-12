#!/usr/bin/env python3
"""Verify an offline TX module build; never loads it or connects to a Kindle."""
import argparse
import hashlib
import json
import re
import struct
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from inspect_driver import ELF32


def digest(data):
    return hashlib.sha256(data).hexdigest()


def guarded_code(elf, offset, expected, description):
    text = elf.by_section[".text"]
    code = elf.content(text)
    if code[offset:offset + len(expected)] != expected:
        raise ValueError(f"Target opcode mismatch at {description} 0x{offset:x}")
    if any((text["index"], address) in elf.relocations
           for address in range(offset, offset + len(expected), 4)):
        raise ValueError(f"Load-time relocation inside guard at 0x{offset:x}")


def require_call(elf, offset, name):
    relocation = elf.relocations.get((elf.by_section[".text"]["index"], offset))
    if not relocation or relocation["type"] != 28 or relocation["symbol"]["name"] != name:
        raise ValueError(f"Expected R_ARM_CALL to {name} at 0x{offset:x}")


def verify(driver, artifact, kernel):
    source = Path(__file__).with_name("kodrop_tx_probe.c")
    guards_source = Path(__file__).with_name("vendor_guards.h")
    source_bytes = source.read_bytes()
    source_text = source_bytes.decode()
    guards_text = guards_source.read_text()
    if artifact.with_suffix(".c").read_bytes() != source_bytes:
        raise ValueError("Build-directory source differs from the reviewed repository source")
    if artifact.with_name("vendor_guards.h").read_bytes() != guards_source.read_bytes():
        raise ValueError("Build-directory guards differ from the reviewed repository guards")

    stock = ELF32(driver)
    built = ELF32(artifact)
    target = re.search(r'#define TARGET_SHA256 "([a-f0-9]{64})"', source_text).group(1)
    if digest(stock.data) != target:
        raise ValueError("Copied driver hash does not match the guarded build")

    names = [
        "cnmPktAllocWrapper", "cnmPktFree", "nicTxSetMngPacket",
        "nicTxConfigPktOption", "nicTxConfigPktControlFlag", "nicTxEnqueueMsdu",
        "wlanGetBssIdx", "nicTxDummyTxDone", "nicTxSetPktFixedRateOption",
        "nicTxDummyTxDone", "nicTxDummyTxDone", "cnmPktAlloc",
    ]
    pattern = r'\{(0x[0-9a-f]+),\s*(\d+),\s*(\d+),\s*\{([^}]+)\}\}'
    regions = re.findall(pattern, guards_text)
    if len(regions) != len(names):
        raise ValueError(f"Expected {len(names)} TX instruction guards")
    for index, (offset, check, length, values) in enumerate(regions):
        base, check, length = int(offset, 16), int(check), int(length)
        raw = bytes(int(value.strip(), 16) for value in values.split(","))
        if len(raw) > 20 or length > len(raw):
            raise ValueError("Invalid TX guard byte array")
        guarded_code(stock, base + check, raw[:length], names[index])
        symbol = stock.by_symbol[names[index]]
        if symbol["section_index"] != stock.by_section[".text"]["index"]:
            raise ValueError(f"{names[index]} is outside .text")
        if index < 9 and symbol["value"] != base:
            raise ValueError(f"TX entry offset differs from {names[index]}")
        if not symbol["value"] <= base + check < symbol["value"] + symbol["size"]:
            raise ValueError(f"TX guard is outside {names[index]}")

    mgmt_offset = int(re.search(r"#define MGMT_TX_OFFSET (0x[0-9a-f]+)", source_text).group(1), 16)
    if stock.by_symbol["mtk_cfg80211_mgmt_tx"]["value"] != mgmt_offset:
        raise ValueError("Management-TX entry differs from the target ELF symbol")
    block = re.search(r"static const u8 expected_code\[\] = \{([^}]+)\}", source_text).group(1)
    expected = bytes(int(value.strip(), 16) for value in block.split(",") if value.strip())
    guarded_code(stock, mgmt_offset, expected, "mtk_cfg80211_mgmt_tx")
    require_call(stock, mgmt_offset + 0x40, "_mtk_cfg80211_mgmt_tx")
    for name, offset, callee in [
        ("cnmPktAllocWrapper", 0x0c, "cnmPktAlloc"),
        ("cnmPktFree", 0x3c, "cnmMemFree"),
        ("cnmPktFree", 0x58, "kalAcquireSpinLock"),
        ("cnmPktFree", 0x9c, "kalReleaseSpinLock"),
        ("nicTxSetMngPacket", 0x50, "nicIncreaseTxSeqNum"),
        ("nicTxEnqueueMsdu", 0xb0, "nicTxProcessMngPacket"),
        ("nicTxEnqueueMsdu", 0x280, "cnmPktFreeWrapper"),
    ]:
        require_call(stock, stock.by_symbol[name]["value"] + offset, callee)
    rate_table = stock.by_symbol["au2RateOFDM"]
    if rate_table["value"] != 0x21f4 or rate_table["size"] != 16:
        raise ValueError("OFDM rate table layout differs")
    if struct.unpack_from("<H", stock.content(stock.sections[rate_table["section_index"]]),
                          rate_table["value"] + 4)[0] != 0x4a:
        raise ValueError("OFDM 12 Mbps rate code differs")

    stock_versions = {}
    for line in (kernel / "Module.symvers").read_text().splitlines():
        fields = line.split()
        if len(fields) >= 2:
            stock_versions[fields[1]] = int(fields[0], 16)
    versions = built.versions()
    if not versions or "module_layout" not in versions:
        raise ValueError("Built module lacks normal symbol-version checking")
    for name, crc in versions.items():
        if stock_versions.get(name) != crc:
            raise ValueError("Imported symbol version mismatch: " + name)
    imports = {symbol["name"] for symbol in built.symbols
               if symbol["name"] and symbol["section_index"] == 0}
    if not imports.issubset(versions):
        raise ValueError("Unversioned imported symbols: " + ", ".join(sorted(imports - versions.keys())))
    metadata = built.content(built.by_section[".modinfo"]).split(b"\0")
    vermagic = next(value.decode() for value in metadata if value.startswith(b"vermagic="))
    expected_magic = "vermagic=5.15.41-lab126 SMP preempt mod_unload modversions ARMv7 p2v8 "
    if vermagic != expected_magic or built.by_symbol["__this_module"]["size"] != 640:
        raise ValueError("Module structure or vermagic differs from the target")
    if ("kodrop_driver_sha256=" + target).encode() not in metadata:
        raise ValueError("Built module has a different guarded driver fingerprint")
    return {
        "artifact": str(artifact), "sha256": digest(built.data),
        "source_sha256": digest(source_bytes), "guards_sha256": digest(guards_source.read_bytes()),
        "vermagic": vermagic, "module_struct_bytes": 640,
        "stock_kernel_matched_imports": len(versions),
        "code_guard_regions": len(regions) + 1,
        "code_guards_match_driver": True, "code_guards_relocation_free": True,
        "tx_entry_offsets_match_elf_symbols": True,
        "allocator_and_completion_calls_verified": True,
        "target_driver_sha256": target, "default_enabled": False,
        "direct_msdu_default_enabled": False, "maximum_frame_bytes": 2304,
        "default_tx_budget": 1, "maximum_tx_budget": 65536,
        "renewal_enabled_by_default": False, "live_tested": False,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("driver", type=Path)
    parser.add_argument("artifact", type=Path)
    parser.add_argument("kernel", type=Path)
    args = parser.parse_args()
    try:
        result = verify(args.driver, args.artifact, args.kernel)
    except (ValueError, OSError, subprocess.SubprocessError, KeyError) as error:
        parser.error(str(error))
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
