"""Recreate the numerical inputs for the Rhizo video from the Git checkout.

Use Python 3.12 and the dependencies from replication/vif-gln/requirements.txt.
Pass this research directory, or its pinned numerical source at commit
253a461e39fb82b5a3191298799ef0fd2ddc25b2 as the only argument.
The IRMOF-1 geometry comes from RASPA2. See framework/LICENSE-RASPA2.
"""

import argparse
import hashlib
import json
import sys
from collections import Counter
from itertools import product
from pathlib import Path

import numpy as np


def pore():
    """A single IRMOF-1 cage cut out of an infinite periodic crystal, in Å."""
    from model import CELL, CUTOFF, irmof, sites

    model = irmof()
    symbols, fractional = sites()
    # The six square windows are in planes normal to the cubic axes.
    # Each of the eight corner oxygens is 25.832/4 Å from each midplane.
    shifts = list(product(range(-2, 3), repeat=3))
    atom = {}
    xyz, species = [], []
    for shift in shifts:
        for i, pos in enumerate((fractional + shift) @ CELL):
            if np.max(abs(pos)) <= 7.9:
                atom[i, shift] = len(xyz)
                xyz.append(pos)
                species.append(symbols[i])
    edges = []
    for shift in shifts:
        for i, j, image in zip(model.i, model.j, model.image, strict=True):
            a = atom.get((i, shift))
            b = atom.get((j, tuple(shift + image)))
            if a is not None and b is not None:
                assert 0.9 < np.linalg.norm(xyz[a] - xyz[b]) < CUTOFF[species[a] + "-" + species[b]]
                edges.append([a, b])

    assert len(set(map(tuple, edges))) == len(edges) == 272
    assert Counter(species) == {"Zn": 32, "O": 56, "C": 96, "H": 48}
    # Only Zn sites on the boundary can lose bonds to adjacent cages.
    degree = Counter(k for edge in edges for k in edge)
    assert Counter((z, degree[k]) for k, z in enumerate(species)) == {
        ("Zn", 1): 8,
        ("Zn", 3): 24,
        ("O", 4): 8,
        ("O", 2): 48,
        ("C", 3): 96,
        ("H", 1): 48,
    }
    return {"xyz": np.round(xyz, 8).tolist(), "symbols": species, "edges": edges}


def silver_nickel(periodic):
    """Two lowest signed squared frequencies (THz²) along q = (t, 1/4, 3/4)."""
    from spectral import TAU, FourierPath, hermitian, project

    records = periodic / "records"
    name = "first-B1-AgNi-random"
    with np.load(records / f"{name}_16_1.npz", allow_pickle=False) as data:
        assert float(data["step"]) == 0.000125
        path = FourierPath(np.fft.fftn(data["phi"], axes=(1, 2))[:, 4, 12])
    t = np.linspace(0.25, 0.5, 5001)
    levels = np.array([np.linalg.eigvalsh(path.matrix(x))[:2] for x in t])
    # Direct 64 × 4 × 4 data. These are observations, not interpolated values.
    with np.load(records / "line64-1.npz", allow_pickle=False) as data:
        line, _ = hermitian(np.fft.fftn(data["phi"], axes=(0, 1, 2))[16:33, 1, 3])
    uniform = np.column_stack((np.arange(16, 33) / 64, np.linalg.eigvalsh(line)[:, :2]))
    targets = []
    for n in (19, 32):
        with np.load(records / f"target-{n}-1.npz", allow_pickle=False) as data:
            d, _ = project(data["phi"], data["tr"], data["B"], (n, 17, 51), 68)
        targets.append([n / 68, *np.linalg.eigvalsh(d)[:2]])
    targets = np.array(targets)
    for x, a, b in np.vstack((uniform, targets)):
        ref = np.linalg.eigvalsh(path.matrix(x))[:2]
        np.testing.assert_allclose([a, b], ref, rtol=0, atol=1e-7)
    assert all(sum(row[1:] < TAU) == 1 for row in targets)
    assert all(sum(row[1:] < TAU) != 1 for row in uniform)
    counts = np.sum(levels < TAU, axis=1)
    assert counts[np.r_[True, np.diff(counts) != 0]].tolist() == [0, 1, 2, 1, 0]
    boxes = []

    def visit(a, b, d):
        mid = (a + b) / 2
        n = path.test_interval(mid, (b - a) / 2, TAU)
        boxes.append([a, b, d, n])
        if n is None and d < 16:
            visit(a, mid, d + 1)
            visit(mid, b, d + 1)

    visit(0.25, 0.5, 0)
    assert len(boxes) == 93
    return {
        "boxes": boxes,
        "t": np.round(t, 8).tolist(),
        "levels": np.round(levels, 12).tolist(),
        "uniform": uniform.tolist(),
        "targets": targets.tolist(),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("research_folder", type=Path)
    root = parser.parse_args().research_folder.resolve()
    for line in (root / "SHA256SUMS").read_text(encoding="utf-8").splitlines():
        digest, filename = line.split("  ", 1)
        if hashlib.sha256((root / filename).read_bytes()).hexdigest() != digest:
            raise ValueError(f"Altered input {filename}")
    sys.path[:0] = [str(root / name) for name in ["framework", "periodic"]]
    data = {"mof": pore(), "alloy": silver_nickel(root / "periodic")}
    Path(__file__).with_name("models.json").write_text(
        json.dumps(data, separators=(",", ":"), allow_nan=False) + "\n", encoding="utf-8"
    )


if __name__ == "__main__":
    main()
