#!/usr/bin/env python3
"""Fails unless each 64-bit Windows file given can be moved in memory safely.

Version 0.6.1 did not start on real Windows: its linker had written 32-bit
relocations (type 3) into a 64-bit program, so the first run at a moved address
broke it. An emulator does not move it, and so did not show this.

So: ASLR must be on (switching it off would only hide such a fault), the
relocation table must be there, and it may hold no type 3 entry.
"""
import struct
import sys

HIGHLOW, DIR64 = 3, 10


def check(path):
    data = open(path, "rb").read()
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    if data[:2] != b"MZ" or data[pe : pe + 4] != b"PE\0\0":
        return ["not a Windows program"]
    machine, sections, _, _, _, optional_size, flags = struct.unpack_from("<HHIIIHH", data, pe + 4)
    optional = pe + 24
    if struct.unpack_from("<H", data, optional)[0] != 0x20B or machine != 0x8664:
        return ["not a 64-bit (x86-64) program"]
    characteristics = struct.unpack_from("<H", data, optional + 70)[0]
    reloc_rva, reloc_size = struct.unpack_from("<II", data, optional + 112 + 5 * 8)

    problems = []
    if not characteristics & 0x40:
        problems.append("ASLR is off (no DYNAMIC_BASE)")
    if not characteristics & 0x20:
        problems.append("64-bit ASLR is off (no HIGH_ENTROPY_VA)")
    if flags & 1:
        problems.append("relocations were stripped")

    at = None
    table = optional + optional_size
    for i in range(sections):
        size, rva, raw_size, raw = struct.unpack_from("<IIII", data, table + i * 40 + 8)
        if rva <= reloc_rva < rva + max(size, raw_size):
            at = raw + reloc_rva - rva
    if at is None or reloc_size == 0:
        return problems + ["no relocation table"]

    kinds = {}
    bad = []
    end = at + reloc_size
    while at + 8 <= end:
        page, block = struct.unpack_from("<II", data, at)
        if block < 8:
            break
        for entry in struct.unpack_from("<%dH" % ((block - 8) // 2), data, at + 8):
            kind = entry >> 12
            kinds[kind] = kinds.get(kind, 0) + 1
            if kind not in (0, DIR64):
                bad.append((page + (entry & 0xFFF), kind))
        at += block
    if bad:
        first = ", ".join("type %d at 0x%x" % (k, a) for a, k in bad[:3])
        problems.append("%d relocations that are not 64-bit (%s)" % (len(bad), first))
    if not kinds.get(DIR64):
        problems.append("no 64-bit relocations at all")
    return problems


def main():
    if len(sys.argv) < 2:
        sys.exit("usage: pe-check.py file.exe ...")
    failed = False
    for path in sys.argv[1:]:
        problems = check(path)
        failed |= bool(problems)
        print(("FAIL " if problems else "ok   ") + path + (": " + "; ".join(problems) if problems else ""))
    sys.exit(failed)


if __name__ == "__main__":
    main()
