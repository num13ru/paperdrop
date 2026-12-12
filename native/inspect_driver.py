#!/usr/bin/env python3
"""Read-only ELF32 inspection of a copied Kindle WLAN module (no dependencies).

This deliberately never loads a module or connects to a device. It reports
vendor commands and pointer relocations, without treating global symbols as
exported kernel APIs.
"""
import argparse
import hashlib
import json
import struct
from pathlib import Path


class ELF32:
    def __init__(self, path):
        self.data = Path(path).read_bytes()
        if self.data[:6] != b"\x7fELF\x01\x01":
            raise ValueError("Expected a little-endian ELF32 module")
        header = struct.unpack_from("<16sHHIIIIIHHHHHH", self.data)
        if header[2] != 40:
            raise ValueError("Expected an ARM module")
        shoff, shentsize, shnum, shstrndx = header[6], header[11], header[12], header[13]
        raw = [struct.unpack_from("<IIIIIIIIII", self.data, shoff + i * shentsize)
               for i in range(shnum)]
        names = self.data[raw[shstrndx][4]:raw[shstrndx][4] + raw[shstrndx][5]]
        self.sections = []
        for i, section in enumerate(raw):
            self.sections.append(dict(index=i, name=self.string(names, section[0]),
                                      type=section[1], offset=section[4], size=section[5],
                                      link=section[6], info=section[7], entsize=section[9]))
        self.by_section = {s["name"]: s for s in self.sections}
        self.symbols = []
        symtab = self.by_section[".symtab"]
        strings = self.content(self.sections[symtab["link"]])
        for off in range(symtab["offset"], symtab["offset"] + symtab["size"], symtab["entsize"]):
            name, value, size, info, other, section_index = struct.unpack_from("<IIIBBH", self.data, off)
            self.symbols.append(dict(name=self.string(strings, name), value=value,
                                     size=size, info=info, section_index=section_index))
        self.by_symbol = {s["name"]: s for s in self.symbols if s["name"]}
        self.relocations = {}
        for section in self.sections:
            if section["type"] != 9:
                continue
            target = self.sections[section["info"]]
            for off in range(section["offset"], section["offset"] + section["size"], 8):
                address, info = struct.unpack_from("<II", self.data, off)
                self.relocations[(target["index"], address)] = dict(
                    symbol=self.symbols[info >> 8], type=info & 0xff)

    @staticmethod
    def string(data, offset):
        return data[offset:].split(b"\0", 1)[0].decode("utf-8", "replace")

    def content(self, section):
        return self.data[section["offset"]:section["offset"] + section["size"]]

    def pointer(self, section_index, offset):
        section = self.sections[section_index]
        addend = struct.unpack_from("<I", self.data, section["offset"] + offset)[0]
        reloc = self.relocations.get((section_index, offset))
        if not reloc:
            return dict(raw=addend)
        symbol = reloc["symbol"]
        result = dict(symbol=symbol["name"], relocation=reloc["type"])
        if 0 < symbol["section_index"] < len(self.sections):
            target = self.sections[symbol["section_index"]]
            result["section"] = target["name"]
            result["offset"] = symbol["value"] + addend
            if "str" in target["name"]:
                result["text"] = self.string(self.content(target), result["offset"])
        return result

    def versions(self):
        section = self.by_section.get("__versions")
        if not section:
            return {}
        content = self.content(section)
        if len(content) % 64:
            raise ValueError("Unexpected ARM32 __versions entry size")
        return {self.string(content, off + 4): struct.unpack_from("<I", content, off)[0]
                for off in range(0, len(content), 64)}

    def inspect(self):
        result = dict(sha256=hashlib.sha256(self.data).hexdigest(),
                      export_sections=[s["name"] for s in self.sections if "ksymtab" in s["name"]],
                      commands=[], netdev_ops={}, candidate_functions={})
        table = self.by_symbol.get("priv_cmd_handlers")
        if table:
            for off in range(table["value"], table["value"] + table["size"], 8):
                command = self.pointer(table["section_index"], off)
                handler = self.pointer(table["section_index"], off + 4)
                result["commands"].append(dict(command=command.get("text"), handler=handler.get("symbol")))
        for name in ("wlan_mon_netdev_ops", "wlan_netdev_ops"):
            symbol = self.by_symbol.get(name)
            if symbol:
                result["netdev_ops"][name] = {
                    "offset": hex(symbol["value"]),
                    "first_eight_pointers": [self.pointer(symbol["section_index"], symbol["value"] + i * 4)
                                             for i in range(8)]}
        for name in ("priv_driver_set_monitor", "wlanoidSetMonitor", "wlanMonWorkHandler",
                     "nicRxProcessMonitorPacket", "nicTxEnqueueMsdu", "nicTxSetMngPacket",
                     "cnmPktAllocWrapper", "cnmPktFree", "_mtk_cfg80211_mgmt_tx", "mboxSendMsg"):
            symbol = self.by_symbol.get(name)
            if symbol:
                result["candidate_functions"][name] = dict(offset=hex(symbol["value"]), size=symbol["size"],
                                                          binding=symbol["info"] >> 4)
        return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("module", type=Path)
    parser.add_argument("--symvers", type=Path,
                        help="Write CRCs from this module's __versions for external module builds")
    args = parser.parse_args()
    elf = ELF32(args.module)
    if args.symvers:
        versions = elf.versions()
        args.symvers.write_text("".join(
            "0x%08x\t%s\tvmlinux\tEXPORT_SYMBOL_GPL\t\n" % (crc, name)
            for name, crc in sorted(versions.items())))
        print(json.dumps(dict(symvers=str(args.symvers), symbols=len(versions)), indent=2))
    else:
        print(json.dumps(elf.inspect(), indent=2))


if __name__ == "__main__":
    main()
