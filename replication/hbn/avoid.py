"""Post hoc integer proof of gaps for the mass and bond challenges."""

import numpy as np
from exact import bareiss, count
from lattice import freq, require, save
from paths import broken, stress

DEN = 2**16
TESTS = [(name, kind) for name in ("tersoff", "extep") for kind in ("mass", "bond")]


def inputs(name, kind):
    k, a, b = broken(name, kind)
    z = np.rint(k * 1e6).astype(np.int64)
    require(np.array_equal(z, z.T), "rounded")
    return z, lambda t: a * DEN + (b - a) * t


def propose(name, kind):
    z, at = inputs(name, kind)
    gap, t = stress(name, kind)["coupled_gap_t"]
    low = int(100 * (gap - 0.25))

    def levels(m):
        return freq(z / 1e6, m / DEN)[32:34] * 100

    def segment(i, j):
        a, b = at(i), at(j)
        sep = int(levels(np.minimum(a, b))[0]) + 1
        if sep + low < levels(np.maximum(a, b))[1]:
            return [[i, j, sep]]
        require(j > i + 1, "cannot separate")
        q = (i + j) // 2
        return segment(i, q) + segment(q, j)

    index = round(t * DEN)
    left, right = levels(at(index))
    return {
        "model": name,
        "kind": kind,
        "lower": low,
        "cover": segment(0, DEN),
        "witness": [index, int(left) - 1, int(right) + 2],
    }


def audit(record):
    z, at = inputs(record["model"], record["kind"])

    def below(m, q):
        x = z.astype(object) * (10000 * DEN) - q * q * np.diag(m).astype(object)
        return count(bareiss(x)[1])

    prior = 0
    low = record["lower"]
    require(type(low) is int and low > 0, "lower")
    for i, j, s in record["cover"]:
        require(
            all(type(x) is int for x in [i, j, s]) and prior == i < j <= DEN and s > 0, "partition"
        )
        a, b = at(i), at(j)
        require(below(np.minimum(a, b), s) == 33, "lower level")
        require(below(np.maximum(a, b), s + low) == 33, "upper level")
        prior = j
    require(prior == DEN, "coverage")
    t, left, right = record["witness"]
    require(
        all(type(x) is int for x in [t, left, right]) and 0 <= t <= DEN and 0 < left < right,
        "thresholds",
    )
    require(below(at(t), left) == 32 and below(at(t), right) == 34, "witness")
    return [low / 100, (right - left) / 100]


def verify(records):
    require([(r["model"], r["kind"]) for r in records] == TESTS, "missing control")
    return [audit(r) for r in records]


if __name__ == "__main__":
    data = [propose(*task) for task in TESTS]
    print([len(r["cover"]) for r in data], flush=True)
    print(verify(data))
    save("avoidance.json", data)
