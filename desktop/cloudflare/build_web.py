#!/usr/bin/env python3
"""Build Lupine Desktop for Cloudflare Workers Static Assets (nsh-platform-web WASM + lupi-stage WebGL2 + LPT2 BYOE)."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
DESKTOP_ROOT = HERE.parent
DEFAULT_OUT = HERE / "dist"
VERSION = json.loads((DESKTOP_ROOT / "nsh.json").read_text(encoding="utf-8"))["version"]

INDEX_HTML = """<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<title>Lupine Desktop %%VERSION%% · Periodic Modes and the Atomistic Observatory</title>
<link rel="icon" type="image/svg+xml" href="./lupine.svg">
<style>
  html, body {
    margin: 0;
    height: 100%;
    background: #F3F0E8;
    overflow: hidden;
    font-family: system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
  }
  #app { position: fixed; inset: 0; }
  #boot-banner {
    position: fixed;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    color: #12171E;
    background: #F3F0E8;
    z-index: 10;
    transition: opacity 160ms ease;
  }
  #boot-banner strong { font-size: 16px; letter-spacing: -0.02em; }
  #boot-banner span { font-size: 13px; color: #525B66; }
</style>
</head>
<body>
<div id="app"></div>
<div id="boot-banner">
  <strong>Lupine Desktop %%VERSION%%</strong>
  <span id="boot-detail">Initializing Native Shell WebAssembly &amp; Lupi 3D Impostor engine…</span>
</div>
<script type="module">
  import { createPlayer } from "./nsh.js";
  import { registerLupiStage, installLupineGlobalFileDrop } from "./lupi-stage.js";

  window.__lupineErrors = [];
  window.__lupineLogs = [];
  window.__lupineReady = false;

  const banner = document.getElementById("boot-banner");
  const detail = document.getElementById("boot-detail");

  try {
    const player = await createPlayer(document.getElementById("app"), {
      dialogs: "viewport",
      wasm: "./lupine.wasm",
      idiom: "desktop",
      dark: false,
      onError: (message) => {
        window.__lupineErrors.push(String(message));
        console.error("[lupine-wasm]", message);
      },
      onLog: (level, message) => {
        window.__lupineLogs.push({ level, message: String(message) });
      },
    });
    window.__lupinePlayer = player;
    registerLupiStage(player);
    installLupineGlobalFileDrop(player);
    player.runRust();
    window.__lupineReady = true;
    banner.style.opacity = "0";
    setTimeout(() => { banner.style.display = "none"; }, 180);
  } catch (err) {
    const msg = String(err && err.message ? err.message : err);
    window.__lupineErrors.push(msg);
    detail.textContent = "Failed to initialize WebAssembly runtime: " + msg;
    console.error("[lupine-boot-error]", err);
  }
</script>
</body>
</html>
""".replace("%%VERSION%%", VERSION)


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def pick_rust_env() -> dict[str, str]:
    env = os.environ.copy()
    env.setdefault("CARGO_BUILD_JOBS", "2")
    out = subprocess.check_output(["rustc", "--version"], text=True, env=env).strip()
    m = re.match(r"rustc (\d+)\.(\d+)", out)
    if not (m and (int(m.group(1)), int(m.group(2))) >= (1, 97)):
        if shutil.which("rustup") and "RUSTUP_TOOLCHAIN" not in env:
            env["RUSTUP_TOOLCHAIN"] = "1.98.1"
    return env


def locate_nsh_web_js(env: dict[str, str]) -> Path:
    raw = subprocess.check_output(
        [
            "cargo",
            "metadata",
            "--locked",
            "--format-version",
            "1",
            "--filter-platform",
            "wasm32-unknown-unknown",
        ],
        cwd=DESKTOP_ROOT,
        text=True,
        env=env,
    )
    meta = json.loads(raw)
    pkg = next((p for p in meta["packages"] if p["name"] == "nsh-platform-web"), None)
    if not pkg:
        raise RuntimeError("nsh-platform-web not found in desktop Cargo metadata")
    nsh_js = Path(pkg["manifest_path"]).resolve().parent / "web" / "nsh.js"
    if not nsh_js.is_file():
        raise RuntimeError(f"Missing web runtime at {nsh_js}")
    return nsh_js


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT)
    args = parser.parse_args()

    env = pick_rust_env()
    nsh_js = locate_nsh_web_js(env)

    subprocess.run(
        [
            "cargo",
            "rustc",
            "--locked",
            "--profile",
            "wasm-release",
            "--target",
            "wasm32-unknown-unknown",
            "--lib",
            "--crate-type",
            "cdylib",
        ],
        cwd=DESKTOP_ROOT,
        env=env,
        check=True,
    )

    cargo_meta = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"],
            cwd=DESKTOP_ROOT,
            text=True,
            env=env,
        )
    )
    wasm_src = (
        Path(cargo_meta["target_directory"])
        / "wasm32-unknown-unknown"
        / "wasm-release"
        / "lupine.wasm"
    )
    if not wasm_src.is_file():
        raise RuntimeError(f"Expected compiled WebAssembly binary at {wasm_src}")

    if shutil.which("node") and (HERE / "build_lupi_stage.mjs").is_file():
        subprocess.run(
            ["node", str(HERE / "build_lupi_stage.mjs")],
            cwd=DESKTOP_ROOT.parent,
            check=True,
        )
    lupi_stage_js = HERE / "assets" / "lupi-stage.js"
    if not lupi_stage_js.is_file():
        raise RuntimeError(f"Expected compiled Lupi 3D stage bundle at {lupi_stage_js}")

    out_dir = args.out.resolve()
    if out_dir.exists():
        shutil.rmtree(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)

    (out_dir / "index.html").write_text(INDEX_HTML, encoding="utf-8", newline="\n")
    shutil.copyfile(nsh_js, out_dir / "nsh.js")
    shutil.copyfile(lupi_stage_js, out_dir / "lupi-stage.js")
    shutil.copyfile(wasm_src, out_dir / "lupine.wasm")
    shutil.copyfile(DESKTOP_ROOT / "assets" / "lupine.svg", out_dir / "lupine.svg")

    traj_src_dir = DESKTOP_ROOT / "research" / "trajectories"
    if traj_src_dir.is_dir():
        traj_out_dir = out_dir / "trajectories"
        traj_out_dir.mkdir(parents=True, exist_ok=True)
        for lpt in sorted(traj_src_dir.glob("*.lptraj")):
            shutil.copyfile(lpt, traj_out_dir / lpt.name)

    manifest_lines = []
    for item in sorted(out_dir.rglob("*")):
        if item.is_file() and item.name != "SHA256SUMS":
            rel = item.relative_to(out_dir).as_posix()
            manifest_lines.append(f"{sha256(item)}  {rel}\n")
    (out_dir / "SHA256SUMS").write_text("".join(manifest_lines), encoding="utf-8", newline="\n")

    print(f"Built Cloudflare WebAssembly bundle in {out_dir}:")
    for line in manifest_lines:
        rel = line.strip().split()[-1]
        size_kib = (out_dir / rel).stat().st_size / 1024.0
        print(f"  {line.strip()} ({size_kib:.1f} KiB)")


if __name__ == "__main__":
    try:
        main()
    except Exception as exc:
        sys.exit(f"Cloudflare WebAssembly build failed: {exc}")
