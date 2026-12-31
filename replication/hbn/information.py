"""Sharp finite-table prediction limits and new cells from the two ambiguous triples."""

from collections import defaultdict
from functools import lru_cache

import numpy as np
from catalogue import ROTATE, descriptor, orbits
from exact import bareiss, count
from lattice import canonical, encode, freq, mask, masses, matrices, perm, require, save
from moments import SHIFTS, integer_model, triple

TWINS = [(507, 2034), (5100, 37230)]


def fourth(code):
    return int(mask(code)[SHIFTS[ROTATE[:, [0, 1, 2, 4]]]].prod(axis=1).sum())


@lru_cache
def bins():
    reps = [i for i in orbits() if i.bit_count() == 8]
    fields = [defaultdict(list) for _ in range(4)]
    for code in reps:
        two = descriptor(code, 2)
        three = descriptor(code, 3)
        for box, key in zip(fields, [8, two, three, (three, fourth(code))], strict=True):
            box[key].append(code)
    residual = [g for g in fields[2].values() if len(g) > 1]
    require(sorted(residual) == [[507, 2034], [5100, 5562]], "residual pairs")
    require(len(fields[3]) == len(reps), "fourth feature")
    return reps, fields


def collision_error(groups, rows):
    # The optimal deterministic estimate at each shared input is the midrange
    # of each sorted coordinate when the loss is the max absolute deviation.
    worst = 0.0
    case = None
    for group in groups.values():
        v = np.array([rows[c] for c in group])
        width = np.ptp(v, axis=0)
        j = int(np.argmax(width))
        if width[j] > worst:
            worst = float(width[j])
            case = [group[int(v[:, j].argmin())], group[int(v[:, j].argmax())], j + 1]
    return {"keys": len(groups), "minimax": worst / 2, "witness_low_high_rank": case}


def distance(va, vb):
    j = int(np.argmax(abs(va - vb)))
    return {"rank": j + 1, "gap": float(abs(va[j] - vb[j])), "values": [float(va[j]), float(vb[j])]}


def certify(z, cases, bounds):
    # For each witness prove both frequencies in separate intervals using
    # shifted inertia at two rational separators for each mass pattern.
    j = bounds["rank"]
    brackets = []
    for c, x in zip(cases, bounds["values"], strict=True):
        v = int(x * 1000)
        left, right = v - 1, v + 2
        checks = []
        for q in [left, right]:
            y = z.astype(object) * 1000000 - q * q * np.diag(masses(c)).astype(object)
            checks.append(count(bareiss(y)[1]))
        require(checks[0] < j <= checks[1], "bracket")
        brackets.append([left, right])
    low, high = sorted(brackets)
    return {"intervals_milli_cm": brackets, "difference_lower_cm": (high[0] - low[1]) / 1000}


def compute(model):
    k, meta = matrices(model)
    z, _ = integer_model(model)
    reps, groups = bins()
    rows = {i: freq(k, masses(i)) for i in reps}
    errors = [collision_error(g, rows) for g in groups]
    # Covariance test on alternate representatives. Use a dummy cell-index
    # inversion solely as a null operation, with no BN space-group claim.
    inversion = perm(4, -np.eye(2, dtype=int))
    indices = np.r_[inversion, inversion + 16]
    p = (2 * indices[:, None] + np.arange(2)).ravel()
    null = (k + k[p[:, None], p]) / 2
    diffs = []
    for a, b in TWINS:
        require(
            canonical(a) != canonical(b) and canonical(encode(mask(a)[inversion])) == canonical(b),
            "inversion",
        )
        require(np.array_equal(triple(a), triple(b)) and fourth(a) != fourth(b), "triple")
        q = [freq(k, masses(c)) for c in (a, b)]
        result = distance(*q)
        result["codes"] = [a, b]
        result["feature"] = [fourth(a), fourth(b)]
        result["certificate"] = certify(z, [a, b], result)
        result["over_two"] = bool(result["certificate"]["difference_lower_cm"] > 2)
        result["null_internal_max"] = float(
            abs(freq(null, masses(a))[2:] - freq(null, masses(b))[2:]).max()
        )
        result["orbit_internal_max"] = float(
            max(
                abs(freq(k, masses(encode(mask(i)[r])))[2:] - rows[canonical(i)][2:]).max()
                for i in (a, b)
                for r in ROTATE
            )
        )
        require(result["null_internal_max"] < 1e-6, "inversion average")
        diffs.append(result)
    return {"meta": meta, "limits": errors, "triples": diffs}


def lifted(code, m):
    n = 4 * m
    i, j = np.indices((n, n))
    a = mask(code).reshape(4, 4)[i % 4, j % 4]
    return np.where((i % m == 0) & (j % m == 0), 1 - a, a)


def verify_lift(m=3):
    from lattice import D3

    n = m * 4
    ix = np.array([perm(n, np.eye(2, dtype=int), t) for t in np.ndindex(n, n)])
    tensors = {}
    for a, b in TWINS:
        heavy = []
        three = []
        four = []
        for code in [a, b]:
            v = lifted(code, m).ravel()
            require(int(v.sum()) * 2 == n * n, "composition")
            t = v[ix]
            three.append((t * v) @ t.T)
            require(int(((t @ v) == v.sum()).sum()) == 1, "period")
            heavy.append(encode(v))
            four.append(sum(int(t[perm(n, r)[[0, 1, 2, n]]].prod(0).sum()) for r in D3))
        require(np.array_equal(*three), "higher triple")
        require(four[1] - four[0] == (m * m - 8) * (fourth(b) - fourth(a)), "lift")
        tensors[str(a)] = {"feature": four, "models": {}}
        if m == 3:
            for model in ("tersoff", "extep"):
                k = matrices(model + "_12")[0]
                result = distance(*[freq(k, masses(c, n)) for c in heavy])
                result["pass"] = result["gap"] > 0.1
                tensors[str(a)]["models"][model] = result
    return tensors


if __name__ == "__main__":
    save("information.json", {m: compute(m) for m in ["tersoff", "extep", "pbe", "coarse", "fine"]})
    save("lifted.json", {str(m): verify_lift(m) for m in [3, 5]})
