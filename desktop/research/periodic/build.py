"""Derive and verify the bundled periodic-mode replay from Rhizo-validation."""

import argparse
from collections import Counter
import csv
import hashlib
import io
import json
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
MANIFEST = "b6d6954bbb4cc46fcb5c338a592800edebcf4a990f1f49c587e5143d6e5b98f1"


def classify(grid, errors):
    """One minimum per displacement step. Compare signed squares in THz²."""
    values = grid.reshape(2, -1).min(axis=1).astype(np.float64)
    a, b = values * np.abs(values)
    if max(abs(a - b), *errors) > max(0.0025, 0.01 * abs(b)):
        return "unresolved"
    if max(a, b) < -0.0025:
        return "negative"
    if min(a, b) > 0.0025:
        return "positive"
    return "unresolved"


def derive(root):
    manifest = (root / "SHA256SUMS").read_bytes()
    if hashlib.sha256(manifest).hexdigest() != MANIFEST:
        raise ValueError("Expected the original Rhizo-validation manifest")
    hashes = {}
    for line in manifest.decode().splitlines():
        digest, name = line.split("  ", 1)
        hashes[name] = digest

    def read(name):
        data = (root / name).read_bytes()
        if hashlib.sha256(data).hexdigest() != hashes[name]:
            raise ValueError(f"Digest mismatch for {name}")
        return data

    index = []
    fields = []
    counts = {m: Counter() for m in (2, 4, 8)}
    for row in csv.DictReader(io.StringIO(read("nesting/results.csv").decode())):
        group, structure = row["group"], row["structure"]
        key = f"{group}-{structure}"
        prefix = "nesting/records/" + key
        items = json.loads(read(prefix + ".json"))["items"]
        atoms = int(row["atoms"])
        sampled = {}
        with np.load(io.BytesIO(read(prefix + ".npz")), allow_pickle=False) as data:
            for m in (4, 8):
                records = items[str(m)]["results"]
                fields_m = []
                for step, record in enumerate(records):
                    a = data[f"g{m}_{step}"]
                    if (
                        a.shape != (m, m, m, 3 * atoms)
                        or not np.isfinite(a).all()
                        or a[0, 0, 0, :3].any()
                        or record["h_A"] != 0.00025 / 2**step
                        or not 0 <= record["peak_force_eV_A"] <= 0.000051
                    ):
                        raise ValueError(f"Bad spectrum or force step for {key}")
                    a[0, 0, 0, :3] = np.inf  # Three translation placeholders only at Γ.
                    fields_m.append(a.min(axis=-1))
                sampled[m] = np.stack(fields_m)
                errors = [r["reciprocity_THz2"] for r in records]
                if classify(sampled[m], errors) != row[f"{m}^3"] or (
                    items[str(m)]["label"] != row[f"{m}^3"]
                ):
                    raise ValueError(f"Decision mismatch at {m} for {key}")
        if np.max(np.abs(sampled[8][:, ::2, ::2, ::2] - sampled[4])) > 2.2e-10:
            raise ValueError(f"Shared wavevectors disagree for {key}")
        records = items["8"]["results"]
        errors = [r["reciprocity_THz2"] for r in records]
        packed = sampled[8].astype("<f4")
        for m in counts:
            k = 8 // m
            decision = classify(packed[:, ::k, ::k, ::k], errors)
            original = classify(sampled[8][:, ::k, ::k, ::k], errors)
            if decision != original or (m != 2 and decision != row[f"{m}^3"]):
                raise ValueError(f"Packed decision mismatch at {m} for {key}")
            counts[m][decision] += 1
        delta = None
        if group in ("first", "second"):
            folder = "relaxations" if group == "first" else "second"
            parent, branch = structure.rsplit("-", 1)
            trials = json.loads(read(f"challenge/{folder}/{parent}.json"))["branches"]
            if trials[branch]["status"] != "stationary":
                raise ValueError(f"Incomplete relaxation for {key}")
            delta = trials[branch]["delta_meV_atom"]
        index.append(
            dict(
                id=key,
                atoms=atoms,
                error=errors,
                four=row["4^3"],
                eight=row["8^3"],
                force=max(r["peak_force_eV_A"] for r in records),
                delta=delta,
            )
        )
        fields.append(packed)
    grid = np.stack(fields)
    if grid.shape != (102, 2, 8, 8, 8) or not np.isfinite(grid).all():
        raise ValueError("Unexpected grid shape or invalid packed values")
    for m, total in counts.items():
        print(f"{m}³", dict(total))
    return {
        "index.json": (json.dumps(index, indent=2, allow_nan=False) + "\n").encode(),
        "minima.bin": grid.astype("<f4", copy=False).tobytes(order="C"),
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, help="Extracted Rhizo-validation directory")
    parser.add_argument(
        "--check", action="store_true", help="Compare existing files without writing"
    )
    args = parser.parse_args()
    for name, blob in derive(args.root).items():
        path = HERE / name
        if args.check:
            if path.read_bytes() != blob:
                raise SystemExit(f"Fixture mismatch for {name}")
        else:
            path.write_bytes(blob)
        print(hashlib.sha256(blob).hexdigest(), name)
