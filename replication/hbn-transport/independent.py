"""Recompute primary heat-flow statistics from raw block records without the original analysis."""

import gzip
import json
import sys
from math import sqrt
from pathlib import Path

import numpy as np
from scipy.stats import binomtest, t

ARMS = ("507", "2034", "5100", "37230", "random", "damaged")
WIDTH = 8 * 2.504e-10 * sqrt(3) / 2
THICKNESS = 3.335e-10
# Every subset of twelve independent random-number blocks.
SUBSETS = ((np.arange(1 << 12)[:, None] >> np.arange(12)) & 1).astype(float)


def read(root, panel, nx, seed, arm):
    name = f"{panel}-{seed:02d}-{arm}"
    ident = 3160000 + 100 * nx + seed
    wanted = f"# {name} parameters {nx} 8 2.504 4 0.75 60 350 250 {ident} 4000 26 0 masses "
    with gzip.open(root / (name + ".txt.gz"), "rt") as f:
        if not f.readline().startswith(wanted):
            raise ValueError(name)
        raw = np.loadtxt(f)
    if (
        raw.shape != (26, nx + 7)
        or not np.array_equal(raw[:, 0], np.arange(26))
        or not np.isfinite(raw).all()
    ):
        raise ValueError("invalid time trace")
    kept = raw[6:]
    hot, cold = kept[:, 1:3].sum(axis=0)
    power = (hot - cold) * 1.602176634e-19 / (4 * 60e-12)
    temp = kept[:, 7:]
    kinetic = temp[:, :4].mean() - temp[:, nx // 2 : nx // 2 + 4].mean()
    if not hot > 0 > cold or kinetic <= 0:
        raise ValueError("heat or strip temperature sign")
    return power, kinetic


def ci(x):
    """Two-sided paired 95% interval in [estimate, lower, upper] order."""
    d = t.ppf(0.975, len(x) - 1) * x.std(ddof=1) / sqrt(len(x))
    return np.array([x.mean(), x.mean() - d, x.mean() + d])


def ordered_random(x):
    # Last arm is damaged and is retained only for ancillary checks.
    return x[:, :4].mean(axis=1), x[:, 4]


def compare(kappa):
    a, b = ordered_random(kappa)
    v = a - b
    changes = (2 * SUBSETS - 1) @ v
    return {
        "ordered": float(a.mean()),
        "random": float(b.mean()),
        "delta": ci(v).tolist(),
        "percent_log": (100 * np.expm1(ci(np.log(a / b)))).tolist(),
        "positive": int((v > 0).sum()),
        "sign_p": float(binomtest(int((v > 0).sum()), int((v != 0).sum())).pvalue),
        "flip_p": float(np.mean(abs(changes) >= abs(v.sum()) - 1e-11)),
        "omit_one_mean_range": [
            float((v.sum() - v.max()) / 11),
            float((v.sum() - v.min()) / 11),
        ],
    }


def resistance_difference(g):
    a, b = ordered_random(1.0 / g)
    return a - b


def two_lengths(short, long):
    # Pair first at each length. The two lengths use independent seed blocks.
    x, y = (a.var(ddof=1) / 12 for a in (short, long))
    df = 11 * (x + y) ** 2 / (x * x + y * y)
    d = t.ppf(0.975, df) * sqrt(x + y)
    delta = long.mean() - short.mean()
    # Enumerate all 24-choose-12 splits under an exchangeable-distribution null.
    # Swapping the same number of observations out of both groups preserves size.
    subsets = SUBSETS.sum(axis=1)
    total, extreme = 0, 0
    for n in range(13):
        m = SUBSETS[subsets == n]
        perm = delta + ((m @ short)[:, None] - (m @ long)[None, :]) / 6
        total += perm.size
        extreme += int((abs(perm) >= abs(delta) - 1.0e-14).sum())
    if total != 2704156:
        raise ValueError("permutations")
    return {
        "short": ci(short).tolist(),
        "long": ci(long).tolist(),
        "long_minus_short": [float(delta), float(delta - d), float(delta + d)],
        "welch_df": float(df),
        "label_permutation_p": extreme / total,
    }


def audit(root):
    result = {"raw_runs": 144}
    for label in ["setpoint", "kinetic"]:
        result[label] = {}
    by_length = {"setpoint": [], "kinetic": []}
    for name, nx in [("short", 32), ("long", 64)]:
        raw = np.array([[read(root, name, nx, s, a) for a in ARMS] for s in range(12)])
        watts, kinetic = raw[:, :, 0], raw[:, :, 1]
        length = 0.5 * nx * 2.504e-10
        for label, temp in [("setpoint", 100.0), ("kinetic", kinetic)]:
            g = watts / (WIDTH * temp)
            kappa = g * length / THICKNESS
            row = compare(kappa)
            row["damaged_minus_parent"] = ci(
                kappa[:, 5] - kappa[np.arange(12), np.arange(12) % 4]
            ).tolist()
            result[label][name] = row
            by_length[label].append(resistance_difference(g))
        a, b = ordered_random(kinetic)
        result["kinetic"][name]["ordered_strip_delta_K"] = float(a.mean())
        result["kinetic"][name]["random_strip_delta_K"] = float(b.mean())
    for label, pair in by_length.items():
        result[label]["resistance_m_K_per_W"] = two_lengths(*pair)
    return result


if __name__ == "__main__":
    path = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parent / "traces"
    print(json.dumps(audit(path), indent=2, allow_nan=False))
