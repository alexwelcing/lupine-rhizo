"""Analyze finite-length, two-reservoir heat flow. Seed blocks are statistical units."""

import csv
import gzip
import hashlib
import json
import sys
from pathlib import Path

import numpy as np
from protocol import CODES, PANELS, arms, mass, settings
from scipy.stats import binomtest, t

ROOT = Path(__file__).resolve().parent
E = 1.602176634e-19
THICK = 3.335e-10


def require(ok, msg):
    if not ok:
        raise ValueError(msg)


def interval(values, confidence=0.95):
    x = np.asarray(values)
    require(len(x) > 1 and x.ndim == 1 and np.isfinite(x).all(), "sample")
    mu = float(x.mean())
    d = float(t.ppf((1 + confidence) / 2, len(x) - 1) * x.std(ddof=1) / np.sqrt(len(x)))
    return [mu, mu - d, mu + d]


def contrast(left, right, confidence=0.95):
    a, b = map(np.asarray, (left, right))
    require(a.shape == b.shape and a.min() > 0 and b.min() > 0, "invalid pair")
    x = interval(a - b, confidence)
    y = 100 * np.expm1(interval(np.log(a / b), confidence))
    return {
        "n": len(a),
        "confidence": confidence,
        "delta": x,
        "pct": y.tolist(),
        "wins": int((a > b).sum()),
        "sign_test_two_sided": float(binomtest(int((a > b).sum()), int((a != b).sum())).pvalue)
        if (a != b).any()
        else 1.0,
    }


def load(table, panel, r, arm):
    name = f"{panel}-{r:02d}-{arm}"
    param = settings(panel, r)
    nx, ny, a, width, dt, damping, hot, cold, seed, steps, blocks, harmonic = param
    vals = mass(panel, r, arm)
    digest = hashlib.sha256(vals.astype("<f8").tobytes()).hexdigest()
    with gzip.open(table / (name + ".txt.gz"), "rt") as f:
        require(
            f.readline().strip()
            == f"# {name} parameters {' '.join(map(str, param))} masses {digest}",
            "header " + name,
        )
        x = np.loadtxt(f)
    require(
        x.shape == (blocks, 7 + nx)
        and np.array_equal(x[:, 0], np.arange(blocks))
        and np.isfinite(x).all(),
        "bad trace " + name,
    )
    require(dt * steps == 3000 and damping == 60 and hot + cold == 600, "drive")
    if not harmonic:
        require(x[:, 5].max() < 1.9 and x[:, 6].min() > 2.1, "bond topology")
    return x


def measure(param, x):
    nx, ny, a, width, dt, damping, hot, cold, seed, steps, blocks, harmonic = param
    line = x.mean(0)
    ps = dt * steps / 1000
    ph, pc, de = line[1:4] / ps
    p = (ph - pc) / 2
    length_m = nx * a / 2 * 1e-10
    width_m = ny * a * np.sqrt(3) / 2 * 1e-10
    gw = p * E * 1e12 / (2 * width_m * (hot - cold))
    cond = gw * length_m / THICK
    profile = line[7:]
    return {
        "k": float(cond),
        "power": float(p),
        "hot": float(ph),
        "cold": float(pc),
        "drift": float(de),
        "integration": float((de - ph - pc) / p),
        "imbalance": float((ph + pc) / p),
        "gw": float(gw),
        "temp": float(profile.mean()),
        "th": float(profile[:width].mean()),
        "tc": float(profile[nx // 2 : nx // 2 + width].mean()),
    }


def analyze(table, panel):
    main = panel in ("short", "long")
    shared = main or panel.startswith("linear")
    n = PANELS[panel][-1]
    order = list(map(str, CODES))
    data = []
    prof = {}
    for r in range(n):
        trial = {}
        for arm in arms(panel, r) + (["matched", "tile", "mosaic"] if main else []):
            x = load(table, panel, r, arm)
            param = settings(panel, r)
            m = measure(param, x[6:])
            m["first"] = measure(param, x[6:16])["k"]
            m["last"] = measure(param, x[16:])["k"]
            m["peak_balance_residual"] = float(abs(x[:, 3] - x[:, 1] - x[:, 2]).max())
            require(m["hot"] > 0 and m["cold"] < 0, "heat direction")
            key = arm if shared or arm == "random" else "cycled"
            prof.setdefault(key, []).append(x[6:, 7:].mean(0))
            trial[arm] = m
        data.append(trial)

    def stack(key):
        x = {a: np.array([trial[a][key] for trial in data]) for a in prof if a != "cycled"}
        x["cycled"] = np.array([trial[order[r % 4]][key] for r, trial in enumerate(data)])
        x["ordered"] = np.mean([x[c] for c in order], 0) if shared else x["cycled"]
        return x

    y = stack("k")
    out = {
        "apparent": {k: interval(v) for k, v in y.items()},
        "vs_random": contrast(y["ordered"], y["random"]),
        "profiles": {k: np.mean(v, axis=0).tolist() for k, v in prof.items()},
    }
    for subset in ["first", "last"]:
        u = stack(subset)
        out[subset] = contrast(u["ordered"], u["random"])
    if shared:
        out["pair_A"] = contrast(y["507"], y["2034"], 0.975)
        out["pair_B"] = contrast(y["5100"], y["37230"], 0.975)
    if main:
        out["damaged_vs_parent"] = contrast(y["damaged"], y["cycled"])
        out["damaged_vs_random"] = contrast(y["damaged"], y["random"])
        out["exploratory"] = {
            "cycled_vs_bath_matched": contrast(y["cycled"], y["matched"]),
            "matched_vs_random": contrast(y["matched"], y["random"]),
            "ordered_vs_tile": contrast(y["ordered"], y["tile"]),
            "tile_vs_random": contrast(y["tile"], y["random"]),
            "mosaic_vs_random": contrast(y["mosaic"], y["random"]),
            "mosaic_vs_parent": contrast(y["mosaic"], y["cycled"]),
        }
        # Leave one seed out. This is a stability check, not an extra sample.
        z = y["ordered"] - y["random"]
        out["loo_delta"] = ((z.sum() - z) / (len(z) - 1)).tolist()
        out["ordered_per_width"] = interval(stack("gw")["ordered"])
        out["random_per_width"] = interval(stack("gw")["random"])
    stats = {key: stack(key) for key in next(iter(data[0].values()))}
    diagnostics = {}
    for arm in prof:
        avg = {k: float(v[arm].mean()) for k, v in stats.items()}
        avg["imbalance_of_means"] = (avg["hot"] + avg["cold"]) / avg["power"]
        diagnostics[arm] = avg
    out["checks"] = {
        "arm_means": diagnostics,
        "max_abs_run_imbalance": max(float(abs(stats["imbalance"][key]).max()) for key in prof),
        "max_abs_run_numerical_drift": max(
            float(abs(stats["integration"][key]).max()) for key in prof
        ),
        "min_run_strip_delta": min(
            float((stats["th"][key] - stats["tc"][key]).min()) for key in prof
        ),
        "primary_gate": all(
            abs(arm["imbalance_of_means"]) < 0.05 and arm["th"] > arm["tc"]
            for label, arm in diagnostics.items()
            if label not in ("matched", "tile", "mosaic")
        ),
    }
    return out, data, y


def replay(table):
    groups, per, ys = {}, {}, {}
    for panel in PANELS:
        groups[panel], per[panel], ys[panel] = analyze(table, panel)
    paired = {}
    for k, h in [("short", "linear32"), ("long", "linear64")]:
        v, w = ys[k], ys[h]
        n = len(w["ordered"])
        paired[k] = {key: contrast(v[key][:n], w[key]) for key in ["ordered", "random"]}
        delta = (v["ordered"] - v["random"])[:n] - (w["ordered"] - w["random"])
        paired[k]["interaction"] = interval(delta)
        # Exploratory paired ratio of improvements on the same seeds.
        r_full = v["ordered"][:n] / v["random"][:n]
        r_linear = w["ordered"] / w["random"]
        paired[k]["full_pct_matched"] = contrast(v["ordered"][:n], v["random"][:n])["pct"]
        paired[k]["ratio_of_ratios_pct"] = contrast(r_full, r_linear)["pct"]
    positive = all(
        groups[p]["checks"]["primary_gate"] and groups[p]["vs_random"]["delta"][1] > 0
        for p in ["short", "long"]
    ) and all(groups[p]["vs_random"]["delta"][0] > 0 for p in ["weak", "wide"])
    return {
        "runs": sum(len(row) for group in per.values() for row in group),
        "positive_gate": positive,
        "panels": groups,
        "full_minus_linear": paired,
    }, per


def export(per, file):
    with file.open("w", newline="") as f:
        writer = csv.writer(f, lineterminator="\n")
        keys = list(next(iter(per["short"][0].values())))
        writer.writerow(["panel", "run", "arm", *keys])
        for panel, group in per.items():
            for r, trial in enumerate(group):
                for arm, m in trial.items():
                    writer.writerow([panel, r, arm, *[f"{m[key]:.9g}" for key in keys]])


if __name__ == "__main__":
    results, per = replay(Path(sys.argv[1]))
    print(json.dumps(results, indent=2, allow_nan=False))
    if len(sys.argv) > 2:
        export(per, Path(sys.argv[2]))
