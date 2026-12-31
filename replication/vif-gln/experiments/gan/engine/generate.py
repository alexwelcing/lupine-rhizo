"""Build the GaN validation records in a new directory, using one MPI rank."""

import argparse
import json
import sys
from hashlib import sha256
from pathlib import Path

import numpy as np

from lammps_check import TABLE_SHA256, WHEEL, check, sample

HERE = Path(__file__).resolve().parent
sys.path.insert(1, str(HERE.parent))
from geometry import BOXES, frames

STEP = 1e-5
N_ATOMS = {"W96": 96, "Z64": 64, "W360": 360, "Z512": 512}
LABELS = ["ideal", "nitrogen-6", "gallium-6", "mirrored-6", "random-6"]


def subset():
    check(list(BOXES) == list(N_ATOMS), "Changed material list")
    for key in BOXES:
        selected = {}
        for name, x, side, types in frames(key):
            if name in LABELS:
                check(name not in selected and len(x) == N_ATOMS[key], "Frame mismatch")
                selected[name] = (x, side, types)
        check(set(selected) == set(LABELS), "Missing frame")
        for name in LABELS:
            yield key + "-" + name + ".npz", selected[name]


def generate(target):
    target.mkdir(parents=True)
    hashes = {}
    for name, (x, side, types) in subset():
        columns = np.arange(3 * len(x))
        e, f, h = sample(x, side, types, STEP, columns)
        path = target / name
        np.savez_compressed(
            path,
            x=x,
            side=side,
            types=types,
            columns=columns,
            step=STEP,
            energy=e,
            force=f,
            hessian=h,
        )
        hashes[name] = sha256(path.read_bytes()).hexdigest()
        print(name, len(columns), path.stat().st_size, flush=True)
    meta = {"lammps": WHEEL, "table_sha256": TABLE_SHA256, "sha256": hashes}
    (target / "manifest.json").write_text(json.dumps(meta, sort_keys=True, indent=2) + "\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("directory", type=Path)
    generate(p.parse_args().directory)
