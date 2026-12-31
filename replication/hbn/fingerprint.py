"""A complete rotation- and translation-invariant key on the binary 4x4 B torus.

The key is exact only for the stated ideal decoration problem. It cannot
encode geometry, relaxation, charge, strain, N substitutions or force law.
"""

from functools import lru_cache

import numpy as np
from lattice import mask, ops, require, save

STENCILS = (3, 5, 18, 7, 19, 21, 22, 25, 49, 52, 81, 261, 266, 296, 23, 85)
POPCOUNT = np.array([i.bit_count() for i in range(65536)], dtype=np.uint8)


@lru_cache
def placements():
    return [
        np.unique((mask(i)[ops(4)] @ (1 << np.arange(16))).astype(np.uint16), return_counts=True)
        for i in STENCILS
    ]


def keys(codes):
    v = np.asarray(codes)
    require(
        v.ndim == 1 and v.dtype.kind in "iu" and v.size and v.min() >= 0 and v.max() <= 65535,
        "expected 16-bit B isotope masks",
    )
    v = v.astype(np.uint16)
    out = [POPCOUNT[v]]
    for p, multiplicity in placements():
        out.append(((v[:, None] & p) == p) @ multiplicity.astype(np.uint8))
    return np.column_stack(out)


def key(code):
    return tuple(int(x) for x in keys([code])[0])


def validate():
    # Verify every mask by exact equality of blocks with the canonical orbits.
    codes = np.arange(65536, dtype=np.uint32)
    vectors = keys(codes)
    canonical = np.full(len(codes), -1, dtype=int)
    for code in range(len(codes)):
        if canonical[code] < 0:
            orbit = mask(code)[ops(4)] @ (1 << np.arange(16))
            require((vectors[orbit] == vectors[code]).all(), "orbit split")
            canonical[orbit] = code
    selected = np.unique(canonical)
    require(selected[0] >= 0 and len(selected) == 845, "orbits")
    counts = [len(np.unique(vectors[selected, :i], axis=0)) for i in [1, 4, 15, 16, 17]]
    require(counts == [17, 206, 836, 841, 845], "collision")
    return {
        "masks": 65536,
        "keys_by_stage": counts,
        "examples": {str(i): list(key(i)) for i in [507, 2034, 5100, 37230]},
    }


if __name__ == "__main__":
    save("fingerprint.json", validate())
