"""Deploy the published desktop archive, retaining the existing service bindings."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import re
import subprocess
import tarfile
from tempfile import TemporaryDirectory
import time

import deploy_playback as cf
import stage_playback_release as pins

VERSION = json.loads((cf.ROOT.parent / "nsh.json").read_text())["version"]
STAGE_SHA = "a64bb8c18cdc59ff9eaabf7a64897fa899fdbc55b4f83b2633367015402602d0"
SOURCE_SHA = "bbef104e48aeb5beec35725074c6d5948f7a9c78fd95f441f04326bc19ecad30"
# The verified desktop-v1.1.0 deployment. All other bytes match the earlier asset set.
BASELINE_VERSION = "1.1.0"
BASELINE = {
    **pins.BASELINE,
    "index.html": "c52abb112f6864cc538c5b5896af0b1a308d37cbbc0fe58964085966d6623689",
    pins.STAGE: "3041f845d6a583e454359210684635d9d0006a83fb25d45057bc1f59ed6dd047",
    "lupine.wasm": "4a855307a34cb394673f1ab6419a58392fc5788c71b5ccb43998ccb723ba0384",
}
ASSETS = sorted(BASELINE)


def manifest(hashes):
    return "".join(f"{hashes[k]}  {k}\n" for k in sorted(hashes)).encode()


def prepare(archive, digest, root):
    """Extract only the allowed files, checking the external and internal digests."""
    if not re.fullmatch("[a-f0-9]{64}", digest):
        raise ValueError("Expected the published archive SHA-256")
    pins.checked("archive", archive.read_bytes(), digest)
    expected = {"src/worker.mjs", "wrangler.toml", "dist/SHA256SUMS", *("dist/" + k for k in ASSETS)}
    with tarfile.open(archive, "r:gz") as tar:
        for m in tar:
            if m.isdir():
                continue
            path = m.name.removeprefix("Lupine-cloudflare-wasm/")
            if not m.isfile() or path not in expected or not 0 < m.size <= 20971520:
                raise ValueError("Unexpected release archive member")
            expected.remove(path)
            dest = root / path
            dest.parent.mkdir(exist_ok=True, parents=True)
            dest.write_bytes(tar.extractfile(m).read())
    if expected:
        raise ValueError("Incomplete archive")
    config = root / "wrangler.toml"
    config.write_bytes(b"keep_vars = true\n" + pins.checked("config", config.read_bytes(), cf.CONFIG))
    pins.checked("worker", (root / "src/worker.mjs").read_bytes(), SOURCE_SHA)
    dist = root / "dist"
    hashes = {n: pins.sha256((dist / n).read_bytes()).hexdigest() for n in ASSETS}
    if (dist / "SHA256SUMS").read_bytes() != manifest(hashes):
        raise ValueError("Published assets disagree with manifest")
    pins.checked(pins.STAGE, (dist / pins.STAGE).read_bytes(), STAGE_SHA)
    for name in (pins.STAGE, "lupine.svg"):
        pins.checked(name, (cf.ROOT / "assets" / name).read_bytes() if name == pins.STAGE
                     else (cf.ROOT.parent / "assets" / name).read_bytes(), hashes[name])
    return hashes


def check_live(origin, expected, info):
    target = manifest(expected)
    if pins.fetch(origin, "SHA256SUMS") != target:
        raise ValueError("Live asset manifest mismatch")
    def check(name):
        pins.checked(name, pins.fetch(origin, name), expected[name])
    with ThreadPoolExecutor(max_workers=4) as pool:
        list(pool.map(check, expected))
    if pins.fetch(origin, "SHA256SUMS") != target or cf.health(origin) != info:
        raise ValueError("Manifest or bridge health changed during verification")


def confirm(origin, version, hashes, info):
    for attempt in range(6):
        if cf.active() != version:
            raise cf.ChangedDeployment("Concurrent deployment")
        try:
            check_live(origin, hashes, info)
            if cf.active() != version:
                raise cf.ChangedDeployment("Concurrent deployment")
            return
        except (OSError, ValueError, subprocess.CalledProcessError):
            if attempt == 5:
                raise
            time.sleep(5)


def activate(origin, prior, candidate, hashes, original):
    if prior == candidate or cf.bindings(prior) != cf.bindings(candidate):
        raise ValueError("Worker bindings or runtime changed")
    check_live(origin, BASELINE, original)
    try:
        cf.switch(prior, candidate, f"Desktop {VERSION}")
        confirm(origin, candidate, hashes, {**original, "version": VERSION})
    except cf.ChangedDeployment:
        raise
    except Exception:
        if cf.active() == candidate:
            print("Restoring the verified baseline", flush=True)
            cf.switch(candidate, prior, f"Rollback desktop {VERSION}")
            confirm(origin, prior, BASELINE, original)
        raise


def run(archive, digest, publish):
    with TemporaryDirectory() as tmp:
        root = Path(tmp)
        hashes = prepare(archive, digest, root)
        if publish:
            origin = f"https://{cf.WORKER}.{cf.api('subdomain')['subdomain']}.workers.dev"
            pins.checked("desktop origin", origin.encode(), pins.ORIGIN_SHA)
            original = cf.health(origin)
            if original.get("version") != BASELINE_VERSION:
                raise ValueError("Unexpected baseline version")
            prior = cf.active()
            cf.bindings(prior)
            print(f"Prior version {prior}", flush=True)
            check_live(origin, BASELINE, original)
        out = root / "upload.jsonl"
        cmd = [str(cf.WRANGLER), "versions", "upload", "--message", f"Desktop {VERSION}"]
        if not publish:
            cmd.append("--dry-run")
        subprocess.run(cmd, cwd=root, check=True, env={
            **os.environ, "WRANGLER_OUTPUT_FILE_PATH": str(out), "WRANGLER_SEND_METRICS": "false",
        })
        if publish:
            entries = [json.loads(line) for line in out.read_text().splitlines()]
            upload, = [entry for entry in entries if entry["type"] == "version-upload"]
            if upload["worker_name"] != cf.WORKER or upload.get("worker_name_overridden"):
                raise ValueError("Unexpected Worker target")
            candidate = cf.version_id(upload["version_id"])
            activate(origin, prior, candidate, hashes, original)
            print(f"Verified {VERSION}, {candidate}, {len(hashes)} live files and bridge health")
            print(f"Live manifest SHA-256 {pins.sha256(manifest(hashes)).hexdigest()}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("sha256")
    parser.add_argument("--publish", action="store_true")
    args = parser.parse_args()
    run(args.archive, args.sha256, args.publish)
