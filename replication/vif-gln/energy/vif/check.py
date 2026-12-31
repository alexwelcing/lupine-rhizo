"""Replay against a clean, pinned vif-lean checkout and emit a deterministic audit."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

HERE = Path(__file__).resolve().parent
VIF = "7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd"
MATHLIB = "56a005855ea17e0b0958f73ec801ae140b0a1679"
ALLOWED = {"propext", "Classical.choice", "Quot.sound"}
STAGES = (
    ("PartnerFloor", "Pencil", "Repulsion", "Witness", "FockBasis"),
    ("Pair", "Cube"),
    ("Minimum", "Characterization"),
    ("Dimensions", "Equality", "Ordering", "Fock"),
    ("Fixed",),
    ("AuditRhizo",),
)


def command(folder, *args, env=None):
    proc = subprocess.run(
        list(args), cwd=folder, env=env, text=True, encoding="utf-8",
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
    )
    if proc.returncode:
        print(proc.stdout, file=sys.stderr)
        raise RuntimeError(f"Command failed in {folder}: {args!r}")
    return proc.stdout.strip()


def checkout(root, revision):
    if command(root, "git", "rev-parse", "HEAD") != revision:
        raise ValueError(f"Expected {revision} in {root}")
    if command(root, "git", "diff", "--name-only", "HEAD", "--", "."):
        raise ValueError(f"Changed tracked files in {root}")
    extra = command(root, "git", "ls-files", "--others", "--exclude-standard", "--", ".")
    if any(f.endswith((".lean", ".olean", ".toml", ".json")) for f in extra.splitlines()):
        raise ValueError(f"Untracked sources in {root}")


def axioms(output):
    required = re.findall(r"^#print axioms ([\w.]+)$", (HERE / "AuditRhizo.lean").read_text(
        encoding="utf-8"), flags=re.MULTILINE)
    found = {}
    for name, deps in re.findall(r"'([\w.]+)' depends on axioms:\s*\[([^\]]*)\]", output):
        names = sorted(x.strip() for x in deps.split(",") if x.strip())
        if name in found or not set(names) <= ALLOWED:
            raise ValueError(f"Unexpected declaration or dependency for {name}: {names}")
        found[name] = names
    if (set(required) != found.keys() or len(required) != len(found)
            or not {"Rhizo.TwoRows." + x for x in
                    ("minimum", "minimizer_iff", "fixed_violation_hi", "Fock.ordering")} <= found.keys()):
        raise ValueError("Incomplete axiom report")
    return found


def check(root, jobs):
    upstream = root.resolve() / "lean"
    checkout(upstream, VIF)
    print("Building VifGeneral.TwoRows at the pinned revision", file=sys.stderr)
    command(upstream, "lake", "build", "VifGeneral.TwoRows")
    checkout(upstream, VIF)
    checkout(upstream / ".lake/packages/mathlib", MATHLIB)
    lean, search = json.loads(command(
        upstream, "lake", "env", sys.executable, "-c",
        'import json,os,shutil; print(json.dumps([shutil.which("lean"), os.environ["LEAN_PATH"]]))',
    ).splitlines()[-1])
    if "version 4.35.0," not in command(upstream, lean, "--version"):
        raise RuntimeError("Use Lean 4.35.0")
    files = {p.stem: p for p in HERE.glob("*.lean")}
    files["PartnerFloor"] = HERE.parent / "PartnerFloor.lean"
    if set(files) != {name for stage in STAGES for name in stage}:
        raise ValueError("Review the proof module list")
    with tempfile.TemporaryDirectory(prefix="rhizo-vif-") as temporary:
        tmp = Path(temporary)
        paths = [str((upstream / p).resolve()) for p in search.split(os.pathsep) if p]
        env = dict(os.environ, LEAN_PATH=os.pathsep.join([str(tmp), *paths]))
        digests = {}
        for path in files.values():
            data = path.read_bytes()
            digests[path.name] = hashlib.sha256(data).hexdigest()
            (tmp / path.name).write_bytes(data)

        def compile_module(name):
            print(f"Checking {name}.lean", file=sys.stderr, flush=True)
            text = command(tmp, lean, "-j2", "-DwarningAsError=true",
                           "-o", name + ".olean", name + ".lean", env=env)
            if "sorryAx" in text or "declaration uses 'sorry'" in text:
                raise ValueError(f"Incomplete proof in {name}")
            return text

        with ThreadPoolExecutor(max_workers=jobs) as pool:
            for stage in STAGES:
                results = list(pool.map(compile_module, stage))
        audit = axioms(results[0])
    return {
        "schema": "rhizo.vif.matrix.v1", "passed": True, "vif": VIF,
        "lean": "4.35.0", "mathlib": MATHLIB, "sources_sha256": digests,
        "axioms": audit,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("vif", type=Path, help="Root of the vif-lean checkout")
    parser.add_argument("--jobs", type=int, choices=(1, 2), default=2)
    args = parser.parse_args()
    print(json.dumps(check(args.vif, args.jobs), indent=2, sort_keys=True))
