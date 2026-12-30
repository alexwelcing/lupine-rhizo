#!/usr/bin/env python3
"""Stage the reviewed playback bundle against the deployed desktop, or verify it live.

DESKTOP_ORIGIN must be the approved HTTPS origin without a trailing slash.
The deployed WASM differs from the downloadable release. Preserve every live
asset except lupi-stage.js and the corresponding line in SHA256SUMS.
"""
from __future__ import annotations

import argparse
from hashlib import sha256
import os
from pathlib import Path
import subprocess
import sys

# Pin the deployment target separately from the contents. Never accept a URL
# or path supplied by the remote manifest.
ORIGIN_SHA = "28edc13f64fbd9a0723e2e3aaff5ba098c5c3b0279eef2deaf6f65ded7e7909c"
BEFORE_SHA = "c6a6e39a560decb0bf20df56ce360a85df4c25a388b8a0d9271634ef9e96eeb1"
AFTER_SHA = "4fffb2db37ec39d7933285069e4c14a8120a06f274aed388d94499029c6a2313"
STAGE_SHA = "41494ccfea5f1bb903473e0b3d00056ff4fec049beec8852fa48be0680404395"
STAGE = "lupi-stage.js"
LOCAL_STAGE = Path(__file__).resolve().parent / "assets" / STAGE
BASELINE = {
    "index.html": "2ca6044361998dd235039bde62ddba27b760e6cea5712086eb9b9e2a29b9c6f8",
    STAGE: "0811f63f27269333477714593cca78b5acbf5701e5b66bb9d628d98a2f8c8d4d",
    "lupine.svg": "aa8d50acbb9bb7192a1a6cf471ff8b8f8ad003c1fd8c7e62f902b60502bd9b02",
    "lupine.wasm": "cf33860329632ed432f748afc433eeabfcdc9f5211247ac38db1f5173d55d981",
    "nsh.js": "a122fbd27531044ce91722187527219182510d2291cf19355202d1ac5734e95d",
    "trajectories/lammps-cu-pka-cascade-nve.lptraj": "14ac65b28c4c3ccb32437a21601f32c42d2265aed1e4eba591c67bd014b6fd09",
    "trajectories/lammps-fe-dumbbell-zbl-relax.lptraj": "2859ade0281f2eece8056c4043d002ce44cff6148181239a2a23788205c2316d",
    "trajectories/lammps-si-sw-divacancy-relax.lptraj": "3b606636e21f9aafe164529ba9fd8af4ec6a6ade1c20cb56ff04c46461c47827",
    "trajectories/lammps-sic-tersoff-zbl-cascade.lptraj": "876b8304c016422541f585f415e04ca628c630e099443f9f55c25fcded8b9a3f",
    "trajectories/torchsim-argyrodite-neb-barrier.lptraj": "65f33569c32b75d1640a7786407a624863bcdeabd3af6f31911e3ce20324225e",
    "trajectories/torchsim-bcc-v-born-elastic.lptraj": "6c0c87e68eaf781756940762ab7f0c79bd7f657443c0d8e04d7159d42b1619a7",
    "trajectories/torchsim-cantor-hea-relax.lptraj": "18617a05a7dbeed4207cab07e80c5d50a835eaff1ead6dd58fcdd6666423d33e",
    "trajectories/torchsim-water-symplectic-nve.lptraj": "788c210ea4e4be67facef2d53c8667f2d8b1a95834dc0c67d9b42bf6bbbae4e5",
}


def checked(name: str, data: bytes, digest: str) -> bytes:
    if sha256(data).hexdigest() != digest:
        raise ValueError(f"Unexpected SHA-256 for {name}")
    return data


def fetch(origin: str, name: str) -> bytes:
    # Disable curlrc, never follow redirects, and reject non-200 responses.
    path = "" if name == "index.html" else name
    response = subprocess.check_output([
        "curl", "--disable", "--silent", "--show-error", "--fail",
        "--proto", "=https", "--max-time", "30", "--max-filesize", "20971520",
        "--write-out", "%{http_code}", f"{origin}/{path}",
    ])
    if response[-3:] != b"200":
        raise ValueError(f"Expected HTTP 200 for {name}")
    return response[:-3]


def release(out: Path | None) -> None:
    if out is not None and (out.exists() or out.is_symlink()):
        raise ValueError("Output directory must not already exist")
    origin = os.environ.get("DESKTOP_ORIGIN", "")
    checked("DESKTOP_ORIGIN", origin.encode(), ORIGIN_SHA)

    target = {**BASELINE, STAGE: STAGE_SHA}
    manifest = "".join(f"{target[name]}  {name}\n" for name in sorted(target)).encode()
    checked("target SHA256SUMS", manifest, AFTER_SHA)
    expected = target if out is None else BASELINE
    live_sha = AFTER_SHA if out is None else BEFORE_SHA
    checked("live SHA256SUMS", fetch(origin, "SHA256SUMS"), live_sha)
    files = {name: checked(name, fetch(origin, name), digest) for name, digest in expected.items()}
    checked("live SHA256SUMS", fetch(origin, "SHA256SUMS"), live_sha)

    if out is None:
        print(f"Verified {len(files)} live assets and SHA256SUMS {AFTER_SHA}")
        return
    files[STAGE] = checked("local playback bundle", LOCAL_STAGE.read_bytes(), STAGE_SHA)
    files["SHA256SUMS"] = manifest
    out.mkdir()
    (out / "trajectories").mkdir()
    for name, data in files.items():
        with (out / name).open("xb") as handle:
            handle.write(data)
    print(f"Staged {len(target)} assets and SHA256SUMS {AFTER_SHA}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--out", type=Path, help="Create a fresh Workers static assets directory")
    mode.add_argument("--verify-live", action="store_true", help="Verify the published asset set in memory")
    try:
        release(parser.parse_args().out)
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        sys.exit(f"Desktop release check failed: {exc}")
