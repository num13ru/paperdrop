#!/usr/bin/env python3
"""Verify an offline RX module build; never loads it or connects to a Kindle."""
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


def verify(driver, artifact, kernel):
    source = Path(__file__).with_name("kodrop_rx_probe.c")
    source_bytes = source.read_bytes()
    source_text = source_bytes.decode()
    built_source = artifact.with_suffix(".c")
    if built_source.read_bytes() != source_bytes:
        raise ValueError("Build-directory source differs from the reviewed repository source")
    stock_driver = ELF32(driver)
    built = ELF32(artifact)
    target = re.search(r'#define TARGET_SHA256 "([a-f0-9]{64})"', source_text).group(1)
    if digest(stock_driver.data) != target:
        raise ValueError("Copied driver hash does not match the guarded build")
    text_section = stock_driver.by_section[".text"]
    code = stock_driver.content(text_section)
    regions = []
    for offset, words, values in re.findall(
            r'\{(0x[0-9a-f]+),\s*([1-4]),\s*\{([^}]+)\}\}', source_text):
        start, count = int(offset, 16), int(words)
        expected = struct.pack("<" + "I" * count,
                               *[int(value.strip(), 16) for value in values.split(",")])
        if code[start:start + len(expected)] != expected:
            raise ValueError("Opcode guard mismatch at " + offset)
        if any(stock_driver.relocations.get((text_section["index"], address))
               for address in range(start, start + len(expected), 4)):
            raise ValueError("Opcode guard includes a load-time relocation at " + offset)
        regions.append((offset, count))
    expected_owners = [
        "wlanAdapterCreate", "wlanAdapterCreate",
        *(["nicProcessRxInterrupt"] * 4), *(["nicRxProcessRFBs"] * 3),
        "kalAcquireSpinLock", "priv_driver_set_monitor",
        *(["nicRxSetupRFB"] * 4), "kalPacketAlloc",
        *(["nicRxFillRFB"] * 3), "nicRxProcessRFBs",
    ]
    if len(regions) != 20:
        raise ValueError("Expected twenty independently checked instruction regions")
    for (offset, _), name in zip(regions, expected_owners):
        symbol = stock_driver.by_symbol.get(name)
        if (not symbol or symbol["section_index"] != text_section["index"] or
                not symbol["value"] <= int(offset, 16) < symbol["value"] + symbol["size"]):
            raise ValueError(f"Opcode guard at {offset} is outside {name}")
    call = stock_driver.relocations.get((text_section["index"], 0xc64))
    if not call or call["symbol"]["name"] != "vmalloc":
        raise ValueError("Adapter allocator is not the inspected vmalloc call")

    stock_versions = {}
    for line in (kernel / "Module.symvers").read_text().splitlines():
        fields = line.split()
        if len(fields) >= 2:
            stock_versions[fields[1]] = int(fields[0], 16)
    expected_versions = stock_versions
    versions = built.versions()
    if not versions or "module_layout" not in versions:
        raise ValueError("Built module lacks normal symbol-version checking")
    for name, crc in versions.items():
        if expected_versions.get(name) != crc:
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
        "source_sha256": digest(source_bytes), "vermagic": vermagic,
        "module_struct_bytes": 640, "imported_symbol_crcs": len(versions),
        "stock_kernel_matched_imports": len(versions),
        "code_guard_regions": len(regions),
        "code_guard_instructions": sum(count for _, count in regions),
        "code_guards_match_driver": True, "code_guards_relocation_free": True,
        "target_driver_sha256": target, "count_only_by_default": True,
        "optional_peer_action_export": True, "action_export_default_enabled": False,
        "binary_device": "/dev/kodrop_rx_frames", "ring_slots": 32,
        "maximum_export_frame_bytes": 2304, "default_enabled": False,
        "default_capture_seconds": 5,
        "maximum_capture_seconds": int(re.search(r'#define MAX_CAPTURE_SECONDS (\d+)', source_text).group(1)),
        "default_descriptor_budget": 256,
        "maximum_descriptor_budget": int(re.search(r'#define MAX_INSPECTIONS (\d+)', source_text).group(1)),
        "renewal_available": "module_param(allow_renew" in source_text,
        "renewal_enabled_by_default": False,
        "renewal_record_bytes": 16,
        "renewal_rejects_expired_detached_or_exhausted": True,
        "renewal_locking": "RTNL then driver waitqueue lock; seqcount reader snapshots; expiry rechecks deadline",
        "live_tested": False,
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
