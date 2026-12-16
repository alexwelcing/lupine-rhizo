"""Produce temporary text-based link inputs from pinned public Rust bindings."""
from pathlib import Path
import os
import re
import shutil
import tarfile
import tomllib

from build import ROOT, require, sha

# Zig 0.16.0, lib/libc/darwin/libSystem.tbd.
LIBSYSTEM = "751d8c480f42e3bdba59b7d279fb6c8e812367de366d426b117a01ab55be2284"
BINDINGS = {
    "libc": ("iconv", "iconv"),
    "objc2-app-kit": ("AppKit", "NS"),
    "objc2-foundation": ("Foundation", "NS"),
    "objc2-core-foundation": ("CoreFoundation", "k?CF"),
    "objc2-core-graphics": ("CoreGraphics", "k?CG"),
    "objc2-core-text": ("CoreText", "k?CT"),
    "objc2-io-kit": ("IOKit", "k?IO"),
    "objc2-io-surface": ("IOSurface", "k?IOSurface"),
    "objc2-image-io": ("ImageIO", "k?CG"),
    "objc2-quartz-core": ("QuartzCore", "k?CA"),
    "objc2": ("objc", "objc_|class_|sel_|method_|object_|protocol_|property_|ivar_|imp_|_objc_"),
    "nsh-platform-macos": ("Carbon", "GetApplication|GetEvent|InstallEvent|UnregisterEvent|RegisterEvent|TIS|LMGetKbd|UCKey|kTIS"),
    "nsh-platform-apple": ("Network", "nw_path_"),
}


def bindings():
    home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    packages = tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8"))["package"]
    exports = {name: set() for name, _ in BINDINGS.values()}
    for package in packages:
        name = package["name"]
        if name not in BINDINGS:
            continue
        framework, prefix = BINDINGS[name]
        glob = f"registry/cache/index.crates.io-*/{name}-{package['version']}.crate"
        source = next((p for p in home.glob(glob) if sha(p) == package["checksum"]), None)
        require(source, f"Missing locked source for {name}. Run cargo fetch --locked first.")
        symbols = exports[framework]
        function = re.compile(r"^\s*(?:pub\s+)?(?:fn|static)\s+((?:" + prefix + r")\w*)[(:]", re.M)
        with tarfile.open(source) as archive:
            for item in archive:
                path = item.name.partition("/")[2]
                if not item.isfile() or not path.endswith(".rs") or not path.startswith("src/"):
                    continue
                if name == "libc" and path != "src/unix/bsd/apple/mod.rs":
                    continue
                if name == "objc2" and not path.startswith("src/ffi/"):
                    continue
                if name == "nsh-platform-macos" and path != "src/global_shortcut.rs":
                    continue
                if name == "nsh-platform-apple" and path != "src/network.rs":
                    continue
                text = archive.extractfile(item).read().decode()
                symbols.update("_" + f for f in function.findall(text))
                classes = re.findall(r"^\s+pub struct ((?:NS|CA)[A-Z]\w+)\s*;", text, re.M)
                symbols.update("_OBJC_CLASS_$_" + c for c in classes)
                if "pub static __CFConstantStringClassReference:" in text:
                    exports["CoreFoundation"].add("___CFConstantStringClassReference")
    return exports


def create(sdk, libsystem):
    require(sha(libsystem) == LIBSYSTEM, "Expected Zig 0.16.0's original libSystem.tbd")
    include, lib = sdk / "usr/include/os", sdk / "usr/lib"
    include.mkdir(parents=True)
    lib.mkdir(parents=True)
    shutil.copyfile(Path(__file__).with_name("os-log.h"), include / "log.h")
    shutil.copyfile(libsystem, lib / "libSystem.tbd")
    for alias in ("libc.tbd", "libm.tbd"):
        (lib / alias).symlink_to("libSystem.tbd")
    for framework, symbols in bindings().items():
        require(symbols, f"No public declarations for {framework}")
        if framework == "iconv":
            install = "/usr/lib/libiconv.2.dylib"
            out = lib / "libiconv.tbd"
        elif framework == "objc":
            install = "/usr/lib/libobjc.A.dylib"
            out = lib / "libobjc.tbd"
        else:
            version = "C" if framework in ("AppKit", "Foundation") else "A"
            base = f"System/Library/Frameworks/{framework}.framework"
            install = f"/{base}/Versions/{version}/{framework}"
            out = sdk / base / (framework + ".tbd")
        out.parent.mkdir(exist_ok=True, parents=True)
        out.write_text(f"""--- !tapi-tbd
tbd-version: 4
targets: [ x86_64-macos, arm64-macos ]
install-name: '{install}'
current-version: 1
compatibility-version: 1
exports:
  - targets: [ x86_64-macos, arm64-macos ]
    symbols: [ {', '.join(sorted(symbols))} ]
...
""", encoding="ascii")
