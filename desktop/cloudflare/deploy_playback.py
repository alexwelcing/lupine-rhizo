#!/usr/bin/env python3
"""One-time deployment of the reviewed desktop stage. Dry run unless --publish."""
import argparse
import json
from email import policy
from email.parser import BytesParser
import os
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryDirectory
import time
from urllib import request, error

import stage_playback_release as stage

ROOT = Path(__file__).resolve().parent
WORKER = "lupine-desktop"
WRANGLER = ROOT.parents[1] / "glim-think/node_modules/.bin/wrangler"
CONFIG = "9bddee1e9f87d1d907b3f1c9ee540599d329ab2bbcadaf24203d134314a5b083"
SOURCE = "39e5fe28ec8705877217642c1d078377dac4bf8c960cc6cbb2e4c6786e62e195"


def health(origin):
    info = json.loads(stage.fetch(origin, "health"))
    if (info.get("service") != WORKER or info.get("ok") is not True or
            info.get("cloud_bridge_configured") is not True or
            info.get("transport") != "service-binding"):
        raise ValueError("Desktop health or control-plane binding failed")
    return info


class NoRedirect(request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


def modules(response):
    entry = response.headers.get("cf-entrypoint")
    media_type = response.headers.get("content-type", "")
    if not entry or not media_type.startswith("multipart/form-data"):
        raise ValueError("Expected a module Worker")
    body = response.read(2_000_001)
    if len(body) > 2_000_000:
        raise ValueError("Unexpected Worker code size")
    message = BytesParser(policy=policy.default).parsebytes(
        f"Content-Type: {media_type}\r\n\r\n".encode() + body
    )
    parts = {}
    for part in message.iter_parts():
        if part.get_content_type() == "application/source-map":
            continue
        name = part.get_param("name", header="content-disposition")
        if not name or name in parts or part.defects:
            raise ValueError("Invalid Worker module")
        parts[name] = (part.get_content_type(), stage.sha256(part.get_payload(decode=True)).digest())
    if message.defects or entry not in parts:
        raise ValueError("Invalid Worker entrypoint")
    return entry, parts


def api(path, payload=None):
    account = os.environ.get("CLOUDFLARE_ACCOUNT_ID", "")
    token = os.environ.get("CLOUDFLARE_API_TOKEN")
    if not re.fullmatch(r"[0-9a-f]{32}", account) or not token:
        raise ValueError("Cloudflare Worker deployment credentials unavailable")
    scope = "subdomain" if path == "subdomain" else f"scripts/{WORKER}/{path}"
    url = f"https://api.cloudflare.com/client/v4/accounts/{account}/workers/{scope}"
    body = None if payload is None else json.dumps(payload).encode()
    req = request.Request(url, data=body, headers={
        "Authorization": f"Bearer {token}", "Content-Type": "application/json",
    })
    try:
        with request.build_opener(NoRedirect()).open(req, timeout=30) as response:
            if path.startswith("content/v2?"):
                return modules(response)
            result = json.load(response)
    except error.HTTPError as exc:
        raise RuntimeError(f"Cloudflare {path} returned HTTP {exc.code}") from None
    if result.get("success") is not True:
        raise RuntimeError(f"Cloudflare {path} failed")
    return result["result"]


def version_id(value):
    if not re.fullmatch(r"[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}", value or ""):
        raise ValueError("Expected a Worker version identifier")
    return value


def active():
    for attempt in range(3):
        try:
            latest = api("deployments")["deployments"][0]
            break
        except (OSError, RuntimeError):
            if attempt == 2:
                raise
            time.sleep(2)
    versions = latest["versions"]
    if len(versions) != 1 or versions[0]["percentage"] != 100:
        raise ValueError("Refusing to replace an in-progress rollout")
    return version_id(versions[0]["version_id"])


def bindings(version):
    # Never log binding contents or forward them to the desktop endpoint.
    resources = api(f"versions/{version}")["resources"]
    data = resources["bindings"]
    by_name = {item["name"]: item for item in data}
    if (len(by_name) != len(data) or
            by_name.get("CONTROL_PLANE", {}).get("type") != "service" or
            by_name.get("CONTROL_PLANE", {}).get("service") != "glim-think-v1" or
            by_name.get("DURABLE_TENANT_BEARER_TOKEN", {}).get("type") != "secret_text" or
            by_name.get("ASSETS", {}).get("type") != "assets"):
        raise ValueError("Unexpected desktop bindings")
    return by_name, resources["script_runtime"]


class ChangedDeployment(RuntimeError):
    pass


def switch(expected, target, message="Desktop playback release #209"):
    if active() != expected:
        raise ChangedDeployment("Deployment changed concurrently, leaving traffic untouched")
    api("deployments", {"strategy": "percentage",
                        "versions": [{"version_id": target, "percentage": 100}],
                        "annotations": {"workers/message": message}})


def verify(origin, original, deployed, *, rollback=False):
    for attempt in range(6):
        try:
            expected = stage.BEFORE_SHA if rollback else stage.AFTER_SHA
            stage.checked("published manifest", stage.fetch(origin, "SHA256SUMS"), expected)
            if rollback:
                stage.checked(stage.STAGE, stage.fetch(origin, stage.STAGE), stage.BASELINE[stage.STAGE])
            else:
                stage.release(None)
            if health(origin) != original or active() != deployed:
                raise ValueError("Unexpected health response or deployment")
            return
        except (OSError, ValueError, subprocess.CalledProcessError):
            if attempt == 5:
                raise
            time.sleep(5)


def activate(origin, original, prior, candidate):
    if prior == candidate or bindings(prior) != bindings(candidate):
        raise RuntimeError("Refusing to switch traffic with different bindings or no new version")
    if api(f"content/v2?version={prior}") != api(f"content/v2?version={candidate}"):
        raise ValueError("Worker module drift, leaving the active version untouched")
    stage.checked("live manifest", stage.fetch(origin, "SHA256SUMS"), stage.BEFORE_SHA)
    try:
        switch(prior, candidate)
        verify(origin, original, candidate)
    except ChangedDeployment:
        raise
    except Exception:
        if active() == candidate:
            print("Verification failed. Restoring the previous version.", flush=True)
            switch(candidate, prior)
            verify(origin, original, prior, rollback=True)
        raise


def run(publish):
    origin = os.environ.get("DESKTOP_ORIGIN", "")
    stage.checked("DESKTOP_ORIGIN", origin.encode(), stage.ORIGIN_SHA)
    original = health(origin)
    if publish:
        if origin != f"https://{WORKER}.{api('subdomain')['subdomain']}.workers.dev":
            raise ValueError("Unexpected Cloudflare account for desktop origin")
        prior = active()
        print(f"Previous desktop version {prior}", flush=True)
        bindings(prior)
    with TemporaryDirectory() as tmp:
        work = Path(tmp)
        stage.release(work / "dist")
        config = stage.checked("wrangler.toml", (ROOT / "wrangler.toml").read_bytes(), CONFIG)
        (work / "wrangler.toml").write_bytes(b"keep_vars = true\n" + config)
        (work / "src").mkdir()
        source = stage.checked("worker.mjs", (ROOT / "src/worker.mjs").read_bytes(), SOURCE)
        (work / "src/worker.mjs").write_bytes(source)
        out = work / "upload.jsonl"
        cmd = [str(WRANGLER), "versions", "upload", "--message", "Desktop playback #209"]
        if not publish:
            cmd.append("--dry-run")
        subprocess.run(cmd, cwd=work, check=True, env={
            **os.environ, "WRANGLER_OUTPUT_FILE_PATH": str(out), "WRANGLER_SEND_METRICS": "false",
        })
        if publish:
            entries = [json.loads(line) for line in out.read_text().splitlines()]
            upload, = [entry for entry in entries if entry["type"] == "version-upload"]
            if upload["worker_name"] != WORKER or upload.get("worker_name_overridden"):
                raise ValueError("Unexpected upload target")
            candidate = version_id(upload["version_id"])
            activate(origin, original, prior, candidate)
            print(f"Verified desktop version {candidate} with unchanged bridge health")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--publish", action="store_true")
    try:
        run(parser.parse_args().publish)
    except (OSError, ValueError, RuntimeError, subprocess.CalledProcessError) as exc:
        sys.exit(f"Desktop rollout stopped: {exc}")
