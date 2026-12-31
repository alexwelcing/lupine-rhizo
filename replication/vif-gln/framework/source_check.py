"""Optional independent reconstruction using the upstream IRMOF-1 CIF and ASE."""

import hashlib
import sys
from collections import Counter
from pathlib import Path

import numpy as np
from ase.io import read
from ase.neighborlist import neighbor_list
from model import CELL, CUTOFF, irmof, sites

SHA = "e5d0b3d72445c15cd2ed02a36fa2fdf3d5d13f6c21441984475449d48d3f0ad2"


def check_file(path):
    if hashlib.sha256(path.read_bytes()).hexdigest() != SHA:
        raise ValueError("Expected the pinned RASPA2 IRMOF-1 CIF")
    atoms = read(path, format="cif")
    axes = np.ones((3, 3), dtype=int) - 2 * np.eye(3, dtype=int)
    if len(atoms) != 424 or not np.allclose(atoms.cell, axes @ CELL, rtol=0, atol=1e-9):
        raise ValueError("Unexpected coordinates or cell")
    z, f = sites()
    index = {
        (symbol, *v): i
        for i, (symbol, v) in enumerate(zip(z, np.rint(f * 10000).astype(int), strict=True))
    }
    p = atoms.get_scaled_positions() @ axes
    ticks = np.rint(10000 * p).astype(int)
    if np.max(abs(ticks / 10000 - p)) > 1e-9:
        raise ValueError("Unexpected coordinate precision")
    primitive = np.array(
        [index[(s, *v)] for s, v in zip(atoms.get_chemical_symbols(), ticks % 10000, strict=True)]
    )
    if not np.array_equal(np.bincount(primitive), np.full(len(z), 4)):
        raise ValueError("The primitive and conventional site multiplicities differ")
    images = ticks // 10000
    cut = {tuple(k.split("-")): v for k, v in CUTOFF.items()}
    i, j, r = neighbor_list("ijS", atoms, cut)
    actual = Counter()
    for a, b, t in zip(i, j, r, strict=True):
        if primitive[a] < primitive[b]:
            actual[(primitive[a], primitive[b], *(images[b] + t @ axes - images[a]))] += 1
    m = irmof()
    expected = Counter((a, b, *t) for a, b, t in zip(m.i, m.j, m.image, strict=True))
    if actual != {k: 4 * v for k, v in expected.items()} or len(i) != 8 * sum(expected.values()):
        raise ValueError("Upstream CIF image contacts differ")
    print(f"PASS {len(atoms)} sites and {len(i) // 2} contacts in conventional cell")


if __name__ == "__main__":
    check_file(Path(sys.argv[1]))
