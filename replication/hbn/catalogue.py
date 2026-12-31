"""Translation correlation hierarchy on the 16-site triangular B torus.

Quotient by exactly the point group of a species-preserving sheet. Test next
degree only on previously unresolved orbits. No force-field input.
"""

from collections import defaultdict
from itertools import combinations_with_replacement
from math import comb

import numpy as np
from lattice import D3, mask, ops, perm, require, save
from moments import SHIFTS

ROTATE = np.array([perm(4, r) for r in D3])
POW = 1 << np.arange(16)


def orbits():
    pending = np.ones(65536, dtype=bool)
    reps = []
    for i in range(len(pending)):
        if pending[i]:
            equivalent = mask(i)[ops(4)] @ POW
            require(equivalent.min() == i and pending[equivalent].all(), "group partition")
            pending[equivalent] = False
            reps.append(i)
    require(not pending.any(), "incomplete")
    return reps


def descriptor(code, degree):
    a = mask(code)
    if degree == 1:
        return code.bit_count()
    # Repeated arguments recover lower moments, including at nonprimitive masks.
    t = a[SHIFTS]
    if degree == 2:
        return min(row.tobytes() for row in (t @ a)[ROTATE].astype("u1"))
    if degree == 3:
        v = ((t * a) @ t.T).astype("u1")
        return min(v[r[:, None], r].tobytes() for r in ROTATE)
    # For higher degrees store independent displacements only, modulo permutation.
    ids = np.array(list(combinations_with_replacement(range(16), degree - 1)))
    return min((t[r[ids]].prod(axis=1) @ a).astype("u1").tobytes() for r in ROTATE)


def hierarchy(reps):
    groups = [reps]
    history = []
    for degree in range(1, 6):
        unresolved = []
        for g in groups:
            buckets = defaultdict(list)
            for code in g:
                buckets[descriptor(code, degree)].append(code)
            unresolved.extend(sorted(v) for v in buckets.values() if len(v) > 1)
        history.append(
            {
                "order": degree,
                "ambiguous_groups": len(unresolved),
                "ambiguous_orbits": sum(len(g) for g in unresolved),
                "unseparated_pairs": sum(comb(len(g), 2) for g in unresolved),
                "max_multiplicity": max((len(g) for g in unresolved), default=1),
                "example": min(unresolved)[:2] if unresolved else None,
            }
        )
        groups = unresolved
        if not groups:
            break
    return {"orbits": len(reps), "history": history}


def survey():
    reps = orbits()
    return {"all": hierarchy(reps), "half": hierarchy([i for i in reps if i.bit_count() == 8])}


if __name__ == "__main__":
    result = survey()
    print(result)
    save("catalogue.json", result)
