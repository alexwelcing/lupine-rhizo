"""Certify the number of disjoint-mask evaluations using Cu coordinates only."""

import argparse
import json
import sys
from hashlib import sha256
from itertools import permutations, product
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
A = 3.615
STEP = 0.001
CUTOFF = 5.506786
RADIUS = CUTOFF + 2 * STEP + 1e-8


def check(condition, reason):
    if not condition:
        raise ValueError(reason)


def masks(x, side):
    """All minimum-image distances, then two graph hops via Python bit sets."""
    n = len(x)
    check(RADIUS < side / 2 and np.isfinite(x).all(), "Unsupported box")
    close = np.empty((n, n), dtype=bool)
    margin = np.inf
    for lo in range(0, n, 96):
        d = x[lo : lo + 96, None, :] - x[None, :, :]
        d -= side * np.rint(d / side)
        r = np.linalg.norm(d, axis=2)
        margin = min(margin, float(np.min(np.abs(r - RADIUS))))
        close[lo : lo + 96] = r < RADIUS
    check(
        margin > 1e-10 and np.array_equal(close, close.T) and close.diagonal().all(),
        "Ambiguous neighbor",
    )
    one = [
        int.from_bytes(row, "little")
        for row in np.packbits(close, axis=1, bitorder="little")
    ]
    two = []
    for row in close:
        value = 0
        for j in np.flatnonzero(row):
            value |= one[j]
        two.append(value)
    compatible = []
    for i, support in enumerate(two):
        bits = 0
        for j, other in enumerate(two):
            if not (support & other):
                bits |= 1 << j
        compatible.append(bits)
    return two, compatible, margin


def rotations(saddle):
    # Labels are in the order used by the candidate schedules.
    if saddle:
        # Reverse [110], [1,-1,0], z respectively.
        for k in range(8):
            r = np.eye(3, dtype=int)
            if k & 1:
                r[:2, :2] = [[0, -1], [-1, 0]]
            if k & 2:
                r = r[[1, 0, 2]]
            if k & 4:
                r[2, 2] = -1
            yield r
    else:
        for axes in permutations(range(3)):
            for signs in product((-1, 1), repeat=3):
                yield np.eye(3, dtype=int)[list(axes)] @ np.diag(signs)


def orbits(x, n, saddle):
    """Reconstruct the signed action via quarter-lattice keys and check actual positions."""

    def keys(v):
        return [tuple(idx) for idx in np.rint(4 * v / A).astype(int) % (4 * n)]

    center = (A / 4) * np.array([1, 1, 0]) * int(saddle)
    index = {k: i for i, k in enumerate(keys(x))}
    check(len(index) == len(x), "Ambiguous lattice index")
    images = []
    label = np.arange(2 * x.size)
    for r in rotations(saddle):
        moved = (x - center) @ r.T + center
        dest = np.array([index[k] for k in keys(moved)])
        dif = moved - x[dest]
        dif -= A * n * np.rint(dif / (A * n))
        check(
            np.linalg.norm(dif, axis=1).max() < 1e-8 and len(np.unique(dest)) == len(x),
            "Lost symmetry",
        )
        axes = np.argmax(np.abs(r), axis=0)
        sign = (r[axes, np.arange(3)] < 0).astype(int)
        images.append(
            dest[label // 6] * 6
            + axes[(label // 2) % 3] * 2
            + ((label % 2) ^ sign[(label // 2) % 3])
        )
    images = np.array(images)
    roots = images.min(axis=0)
    check(np.all(roots[images] == roots[None, :]), "Invalid orbit partition")
    unique = np.flatnonzero(roots == label)
    check(
        np.array_equal(np.unique(images[:, unique]), label),
        "Incomplete signed Cartesian coverage",
    )
    return unique, images[:, unique]


def lower_bound(two, neighbors, sites):
    """Exclude three-way groups, then count seeds that have no allowed partner."""
    # If i,j are adjacent, no third site may be adjacent to them both.
    directed = 0
    for i, bits in enumerate(neighbors):
        for j in members(bits):
            check(
                ((neighbors[j] >> i) & 1) and not (bits & neighbors[j]),
                "Triangle or asymmetric graph",
            )
            directed += 1
    isolated = sum(all(neighbors[j] == 0 for j in loc) for loc in sites.T)
    m = sites.shape[1]
    return {
        "signed_seeds": m,
        "min_mask_sites": min(map(int.bit_count, two)),
        "compatible_site_pairs": directed // 2,
        "isolated_seeds": isolated,
        "lower": isolated + (m - isolated + 1) // 2,
    }


def members(bits):
    while bits:
        low = bits & -bits
        yield low.bit_length() - 1
        bits -= low


def certify(groups, two, sites):
    """Each group entry is a signed seed ID and an operation ID."""
    seen = set()
    for group in groups:
        check(len(group) in (1, 2), "Invalid group size")
        occupied = 0
        for i, g in group:
            check(
                type(i) is int and 0 <= i < sites.shape[1] and i not in seen,
                "Seed missing or duplicated",
            )
            check(type(g) is int and 0 <= g < sites.shape[0], "Invalid operation")
            mask = two[sites[g, i]]
            check((occupied & mask) == 0, "Overlapping force supports")
            occupied |= mask
            seen.add(i)
    check(len(seen) == sites.shape[1], "Incomplete witness")
    return len(groups)


def current(compute, x, n, saddle, seeds, images):
    # The candidate algorithm supplies a feasible schedule only. None of its
    # geometry or spectral outputs are used in proving the bound.
    ops = compute.actions(x, n * A, A, saddle)
    seq = compute.plan(ops)[0]
    check(
        np.array_equal([2 * j + int(sign < 0) for j, sign in seq], seeds),
        "Candidate label mismatch",
    )
    p, s = ops
    idx = seeds // 2
    check(
        np.array_equal(2 * p[:, idx] + ((seeds % 2) ^ (s[:, idx] < 0)), images),
        "Candidate action mismatch",
    )
    _, two, four = compute.graph(x, n * A, CUTOFF)
    return compute.packing(seq, ops, two, four)


def find_pairs(sites, neighbors):
    """Find a witness for Cu7. The lower bound and audit do not rely on this search."""
    from scipy.sparse import csr_matrix
    from scipy.sparse.csgraph import maximum_bipartite_matching

    m = sites.shape[1]
    access = [{} for _ in neighbors]
    for i, col in enumerate(sites.T):
        for g, j in enumerate(col):
            access[j].setdefault(i, g)
    choices = [{} for _ in range(m)]
    # Fix the first member at operation zero (identity at the saddle,
    # inversion at the minimum). Try all partner images.
    for i, j in enumerate(sites[0]):
        for k in members(neighbors[j]):
            for other, g in access[k].items():
                if other != i:
                    choices[i].setdefault(other, g)
    graph = np.zeros((m, m), dtype=bool)
    for i, adj in enumerate(choices):
        graph[i, list(adj)] = True
    rng = np.random.default_rng(93217)
    for _ in range(500):
        order = rng.permutation(m)
        left, right = order[: m // 2], order[m // 2 :]
        adj = csr_matrix(graph[np.ix_(left, right)])
        match = maximum_bipartite_matching(adj, perm_type="column")
        if np.all(match >= 0):
            partners = right[match]
            groups = [
                [[int(i), 0], [int(j), choices[i][j]]]
                for i, j in zip(left, partners, strict=True)
            ]
            groups.extend([[[int(j), 0]] for j in np.setdiff1d(right, partners)])
            return groups
    raise ValueError("No matching witness found")


def verify(pipeline, output):
    sys.path.insert(0, str(pipeline))
    import compute

    check(compute.STEP == STEP and compute.CASES["Cu6"][-1] == CUTOFF, "Model mismatch")
    fresh = output is not None
    alternate = {} if fresh else json.loads((HERE / "alternate.json").read_text())
    records = {}
    for n in [6, 7]:
        case = f"Cu{n}"
        path = (
            pipeline.parents[1] / "benchmarks/vacancy/states/Cu6.npz"
            if n == 6
            else pipeline / "return/Cu7.npz"
        )
        record = {}
        with np.load(path, allow_pickle=False) as z:
            for label in "xy":
                saddle = label == "y"
                x = z[label]
                check(x.shape == (4 * n**3 - 1, 3), "Unexpected site count")
                two, neighbors, margin = masks(x, n * A)
                seeds, images = orbits(x, n, saddle)
                sites = images // 6
                row = lower_bound(two, neighbors, sites)
                groups = current(compute, x, n, saddle, seeds, images)
                row["candidate"] = certify(groups, two, sites)
                row["singles"] = sum(len(g) == 1 for g in groups)
                row["clearance_angstrom"] = margin
                row["coordinates_sha256"] = sha256(
                    np.ascontiguousarray(x, dtype="<f8").tobytes()
                ).hexdigest()
                if n == 7:
                    if fresh:
                        alternate[label] = find_pairs(sites, neighbors)
                    proof = alternate[label]
                else:
                    proof = groups
                row["witness"] = certify(proof, two, sites)
                check(
                    row["candidate"] >= row["lower"] == row["witness"],
                    "Optimality not established",
                )
                record[label] = row
        summary = {
            field: 2 + sum(r[field] for r in record.values())
            for field in ("signed_seeds", "candidate", "lower", "witness")
        }
        records[case] = {"states": record, "calls_including_references": summary}
    check(set(alternate) == {"x", "y"}, "Unexpected witness inventory")
    if fresh:
        with output.open("x") as f:
            f.write(json.dumps(alternate, separators=(",", ":")) + "\n")
    return {"passed": True, "cases": records}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pipeline", type=Path, default=HERE.parent.parent)
    parser.add_argument(
        "--generate", type=Path, help="Create a new Cu7 matching witness"
    )
    args = parser.parse_args()
    print(
        json.dumps(
            verify(args.pipeline.resolve(), args.generate), indent=2, allow_nan=False
        )
    )
