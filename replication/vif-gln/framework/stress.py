"""How changing the contact radius affects counts and safe reuse. See stress.md."""

import json
from collections import Counter
from itertools import pairwise, product

import numpy as np
from model import CELL, full_matrix, irmof, sites
from reuse import GUARD, InteriorCounter, check_hermitian

THRESHOLDS = (0.005, 0.02, 0.1, 0.5)
NUMERATORS = [(k, (k**2 + 1) % 17, (k**3 + 2) % 17) for k in range(1, 9)]
WALK = (3, 44, 94, 89, 24, 16, 80, 75, 3)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def extend(base, radius):
    """Retain the original stiffnesses. Add one weak spring per missing contact."""
    z, frac = sites()
    require(z == base.symbols, "Site order changed")
    require(0 < radius < np.linalg.svd(CELL, compute_uv=False).min(), "Image range insufficient")
    existing = {(i, j, tuple(r)) for i, j, r in zip(base.i, base.j, base.image, strict=True)}
    i, j = np.triu_indices(len(z), 1)
    extra = []
    for image in product((-1, 0, 1), repeat=3):
        xyz = (frac[j] - frac[i] + image) @ CELL
        distance = np.linalg.norm(xyz, axis=1)
        for k in np.flatnonzero(distance <= radius):
            edge = i[k], j[k], image
            if edge not in existing:
                axis = xyz[k] / distance[k]
                spring = 0.05 * (0.2 * np.eye(3) + 0.8 * np.outer(axis, axis))
                extra.append((*edge, spring))
    u, v, offsets, springs = zip(*extra, strict=True)
    return base._replace(
        i=np.concatenate((base.i, u)),
        j=np.concatenate((base.j, v)),
        image=np.concatenate((base.image, offsets)),
        stiffness=np.concatenate((base.stiffness, springs)),
    )


def directed_edges(model):
    """Store both traversal directions. These radii allow one image per site pair."""
    edges = {}
    for i, j, r in zip(model.i, model.j, model.image, strict=True):
        require((i, j) not in edges, "Ambiguous image on path")
        edges[i, j] = tuple(r)
        edges[j, i] = tuple(-r)
    return edges


def check_cycle(short, long, zinc):
    small, large = directed_edges(short), directed_edges(long)
    require(small.items() <= large.items(), "Contact sets are not nested")
    shell = large.keys() - small.keys()
    require(len(shell) == 48, "Expected 24 new undirected contacts")
    for i, j in shell:
        require(long.symbols[i] == long.symbols[j] == "O", "Expected O-O shell")
        require(large[i, j] == (0, 0, 0), "Expected same-cell contacts")
    require(WALK[0] == WALK[-1] and not zinc[list(WALK)].any(), "Invalid interior walk")
    added = {edge for edge in pairwise(WALK) if edge in shell}
    require(added == {(94, 89), (80, 75)}, "Expected two new contacts")
    shift = np.sum([large[edge] for edge in pairwise(WALK)], axis=0)
    require(shift.tolist() == [-1, 0, 0], "Lost winding witness")
    return shift.tolist()


def full_reference(model, q):
    """Factor each spring separately to build the weighted incidence matrix F."""
    _, mass, i, j, image, k = model
    blocks = np.zeros((len(i), 3, len(mass), 3), dtype=complex)
    row = np.arange(len(i))
    # For K = L L^T, the energy of a contact is ||L^T Delta||^2.
    root = np.linalg.cholesky(k).transpose(0, 2, 1)
    phase = np.exp(2j * np.pi * (image @ q))
    blocks[row, :, i, :] = root / np.sqrt(mass[i, None, None])
    blocks[row, :, j, :] = -root * (phase / np.sqrt(mass[j]))[:, None, None]
    incidence = blocks.reshape(3 * len(i), 3 * len(mass))
    matrix = incidence.conj().T @ incidence
    check_hermitian(matrix)
    require(np.max(abs(matrix - full_matrix(model, q))) < 1e-12, "Incidence mismatch")
    levels = np.linalg.eigvalsh(matrix)
    gap = np.min(abs(levels[:, None] - THRESHOLDS))
    require(gap > GUARD, "Unresolved direct comparison")
    return levels, np.sum(levels[:, None] < THRESHOLDS, axis=0)


def stress():
    base = irmof()
    short, long = extend(base, 3.0), extend(base, 3.1)
    require((len(short.i), len(long.i)) == (398, 422), "Unexpected contact totals")
    zinc = np.array(base.symbols) == "Zn"
    expanded = zinc | (np.array(base.symbols) == "O")
    shift = check_cycle(short, long, zinc)
    widest = expanded | (np.array(base.symbols) == "H")
    solvers = {
        "short_zinc": InteriorCounter(short, zinc),
        "long_zinc": InteriorCounter(long, zinc),
        "long_zinc_oxygen": InteriorCounter(long, expanded),
        "long_zinc_oxygen_hydrogen": InteriorCounter(long, widest),
    }
    methods = {name: Counter() for name in solvers}
    full_solves = dict.fromkeys(solvers, 0)
    rows = []
    for numerator in NUMERATORS:
        q = np.array(numerator) / 17
        previous, low = full_reference(short, q)
        current, high = full_reference(long, q)
        # The additional springs are positive semidefinite, so every ordered
        # eigenvalue can only increase and every strict count can only decrease.
        require(np.all(current >= previous - GUARD), "Lost spectral monotonicity")
        require(np.all(high <= low), "Adding positive springs increased a count")
        rows.append({"q_numerator": numerator, "short": low.tolist(), "long": high.tolist()})
        for name, solver in solvers.items():
            expected = low if name == "short_zinc" else high
            actual = solver.evaluate(q, THRESHOLDS)
            full_solves[name] += int(any(answer.method.startswith("full-") for answer in actual))
            for t, count, answer in zip(THRESHOLDS, expected, actual, strict=True):
                require(answer.below == count, f"{name} disagreed at q={q}, threshold={t}")
                methods[name][answer.method] += 1
                if name == "long_zinc_oxygen":
                    method = "full-small-margin" if t == 0.005 else "schur"
                    require(answer.method == method, "Unexpected guard response")
    changes = np.sum(
        np.array([r["short"] for r in rows]) != np.array([r["long"] for r in rows]), axis=0
    ).tolist()
    require(changes == [6, 8, 0, 0], "Radius sensitivity changed")
    require(rows[0]["short"][1] == 56 and rows[0]["long"][1] == 53, "First example changed")
    expected_methods = {
        "short_zinc": {"schur": 32},
        "long_zinc": {"full-winding": 32},
        "long_zinc_oxygen": {"schur": 24, "full-small-margin": 8},
        "long_zinc_oxygen_hydrogen": {"schur": 32},
    }
    require(methods == expected_methods, "Unexpected reuse or fallback history")
    return {
        "new_oxygen_pairs": len(long.i) - len(short.i),
        "cycle_shift": shift,
        "changed": sum(changes),
        "comparisons_per_partition": len(rows) * len(THRESHOLDS),
        "changed_by_threshold": changes,
        "full_solves": full_solves,
        "methods": methods,
    }, rows


if __name__ == "__main__":
    summary, rows = stress()
    output = {**summary, "thresholds": THRESHOLDS, "q_denominator": 17, "rows": rows}
    print(json.dumps(output, indent=2))
