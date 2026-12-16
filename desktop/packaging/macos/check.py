"""Structural checks for Lupine's experimental universal ZIP, independent of rcodesign."""
import hashlib
import plistlib
import stat
import struct
import zipfile

from build import APP, plist, require

CPU = {0x01000007: "x86_64", 0x0100000C: "arm64"}
RESOURCES = {"GUIDE.txt", "RESEARCH.md", "halides.csv", "NOTICES.txt", "lupine.icns"}
ROOT = "Lupine.app/Contents/"


def digest(data):
    return hashlib.sha256(data).digest()


def read(fmt, data, offset=0):
    try:
        return struct.unpack_from(fmt, data, offset)
    except struct.error as error:
        raise ValueError("Truncated Mach-O or code signature") from error


def verify_seal(binary, offset, length, info, resources):
    # Apple TN3126. Ad hoc signing has no signing identity or CMS certificate.
    require(offset + length == len(binary), "Unexpected signature range")
    blob = binary[offset:]
    magic, size, count = read(">III", blob)
    require(magic == 0xFADE0CC0 and size <= length and count == 3, "Bad signature superblob")
    entries = {}
    for i in range(count):
        key, start = read(">II", blob, 12 + i * 8)
        _, entry_size = read(">II", blob, start)
        require(start + entry_size <= size and key not in entries, "Invalid code signature slot")
        entries[key] = blob[start:start + entry_size]
    require(set(entries) == {0, 2, 65536} and len(entries[65536]) == 8, "Expected an ad hoc seal")
    cd = entries[0]
    (magic, _, _, flags, start, name, special, pages, limit, width, kind, _, log_size) = read(
        ">9I4B", cd)
    require(magic == 0xFADE0C02 and flags & 2 and limit == offset, "Invalid ad hoc CodeDirectory")
    require(cd[name:].split(b"\0", 1)[0] == APP.encode(), "Bundle and code identity differ")
    require(special == 3 and kind == 2 and width == 32 and log_size in (12, 14),
            "Expected SHA-256 page hashes and three special slots")
    page = 1 << log_size
    require(pages == (limit + page - 1) // page and start + pages * width <= len(cd),
            "Invalid page count")
    for i, data in enumerate((info, entries[2], resources), 1):
        require(cd[start - i * width:start - (i - 1) * width] == digest(data),
                f"Invalid bundle slot {-i}")
    for index in range(pages):
        begin = index * page
        actual = digest(binary[begin:min(limit, begin + page)])
        slot = start + index * width
        require(cd[slot:slot + width] == actual, f"Code hash mismatch on page {index}")
    return pages


def inspect_slice(binary, cpu, info, resources):
    magic, machine, _, kind, count, length, flags = read("<7I", binary)
    require((magic, machine, kind) == (0xFEEDFACF, cpu, 2) and flags & 0x200081 == 0x200081,
            "Expected a two-level position-independent Mach-O executable with no undefined references")
    pos, version, seal, imports = 32, None, None, set()
    for _ in range(count):
        cmd, size = read("<II", binary, pos)
        require(size >= 8 and pos + size <= 32 + length, "Malformed load command")
        if cmd == 0x32:  # LC_BUILD_VERSION
            version = read("<II", binary, pos + 8)
        if cmd == 0x1D:  # LC_CODE_SIGNATURE
            seal = read("<II", binary, pos + 8)
        if cmd == 0xC:  # LC_LOAD_DYLIB
            (name,) = read("<I", binary, pos + 8)
            path = binary[pos + name:pos + size].split(b"\0", 1)[0].decode()
            require(path.startswith(("/usr/lib/", "/System/Library/Frameworks/")),
                    f"Unexpected dynamic library {path}")
            imports.add(path.rsplit("/", 1)[-1])
        pos += size
    require(pos == 32 + length and seal and version == (1, 14 << 16),
            "Expected macOS 14 deployment and a signature")
    require({"AppKit", "Foundation", "libSystem.B.dylib", "libobjc.A.dylib"} <= imports,
            "Incomplete macOS application linkage")
    pages = verify_seal(binary, *seal, info, resources)
    print(f"{CPU[cpu]} verified {pages} code pages, {len(imports)} system libraries and bundle hashes.")


def verify_experimental(archive, version, build):
    resources = {"Resources/" + name for name in RESOURCES}
    names = resources | {"Info.plist", "_CodeSignature/CodeResources", "MacOS/Lupine"}
    expected = {ROOT + name for name in names} | {"Read me first.txt"}
    with zipfile.ZipFile(archive) as z:
        require(set(z.namelist()) == expected and len(z.namelist()) == len(expected),
                "Unexpected Mac archive layout")
        for item in z.infolist():
            mode = item.external_attr >> 16
            require(stat.S_ISREG(mode), "Expected regular files")
            if item.filename.endswith("MacOS/Lupine"):
                require(mode & 0o111 == 0o111, "Lost executable permission")
        info = z.read(ROOT + "Info.plist")
        require(plistlib.loads(info) == plist(version, build), "Incorrect Info.plist")
        seal = z.read(ROOT + "_CodeSignature/CodeResources")
        table = plistlib.loads(seal).get("files2", {})
        require(set(table) == resources, "Resource seal has unexpected entries")
        for path in resources:
            require(digest(z.read(ROOT + path)) == table[path].get("hash2"), f"Invalid hash for {path}")
        require(b"experimental" in z.read("Read me first.txt").lower(), "Missing test status")
        binary = z.read(ROOT + "MacOS/Lupine")
    require(read(">II", binary) == (0xCAFEBABE, 2), "Expected a universal executable")
    seen = set()
    for n in range(2):
        cpu, _, start, size, align = read(">5I", binary, 8 + n * 20)
        require(cpu in CPU and cpu not in seen and start + size <= len(binary)
                and align <= 30 and start % (1 << align) == 0, "Unexpected architecture or alignment")
        seen.add(cpu)
        inspect_slice(binary[start:start + size], cpu, info, seal)
    print("Experimental macOS ZIP checked offline. Native codesign and runtime tests are still required.")
