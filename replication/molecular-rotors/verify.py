"""Replay the molecular measurements without invoking any electronic calculator."""

import argparse
import hashlib
import json
from pathlib import Path

import numpy as np
from measure import orders
from modecheck import inspect_state
from molecule import KCAL, LABELS, NUMBERS, ROOT, check, frame, twist
from routes import ARMS, STEP, broken, recover, schedule, spectrum, wavenumber


def load(path):
    with np.load(path, allow_pickle=False) as f:
        return dict(f)


def near(a, b, atol=1e-8):
    check(
        np.shape(a) == np.shape(b) and np.allclose(a, b, rtol=0, atol=atol, equal_nan=False),
        "values differ",
    )


def peak(v):
    return float(np.max(abs(v)))


def force(g):
    return float(np.linalg.norm(g, axis=1).max())


def explicit(t, h=STEP):
    check(t.shape == (156, 78) and np.isfinite(t).all(), "missing direct gradients")
    return (t[::2] - t[1::2]).T / (2 * h)


def expand(t):
    # Independent of group enumeration. Swapping halves and flipping x and y
    # maps the representative gradients to the remaining 78 signed probes.
    check(t.shape == (78, 78), "expected exactly one ring's probes")
    other = np.roll(t.reshape(78, 26, 3), 13, axis=1) * [-1, -1, 1]
    return np.vstack((t, other.reshape(13, 6, 78)[:, [1, 0, 3, 2, 4, 5]].reshape(78, 78)))


def compare(x, hessian, trial):
    ref = inspect_state(x, NUMBERS, hessian)
    v = np.array(ref["values"])
    w, log = spectrum(x, NUMBERS, trial)
    return {
        "raw": peak(hessian - trial),
        "cm": peak(wavenumber(v) - wavenumber(w)),
        "log": abs(ref["log_product"] - log),
        "signs": bool(np.array_equal(np.sign(v), np.sign(w))),
    }


def acceptable(delta):
    return delta["signs"] and delta["raw"] <= 1e-5 and delta["cm"] <= 0.01 and delta["log"] <= 1e-5


def timing(report):
    rows = report["trials"]
    check(len(rows) == 12 and all(t == "1" for t in report["threads"].values()), "trial protocol")
    samples = {arm: [] for arm in ARMS}
    for i, order in enumerate(orders()):
        for j, arm in enumerate(order):
            r = rows[i * 2 + j]
            check(
                r["pair"] == i
                and r["arm"] == arm
                and r["calls"] == {"orbit": 234, "direct": 468}[arm],
                "trial order/count",
            )
            check(all(0 < r[name] < np.inf for name in ("wall", "cpu")), "invalid time")
            samples[arm].append(r["wall"])
    a, b = (np.array(samples[k]) for k in ARMS)
    return {
        "direct": float(np.median(a)),
        "orbit": float(np.median(b)),
        "ratio": float(np.median(a) / np.median(b)),
        "wins": int((b < a).sum()),
        "paired": (a / b).tolist(),
    }


def geometry(record, x, e, g):
    near(twist(x), record["angle"])
    near(e, record["energy_eV"])
    near(force(g), record["max_force"])
    near(x[:13] * [-1, -1, 1], x[13:], 1e-12)
    q = frame(record["constraint"])
    free = peak(q.T @ (g[:13] + g[13:] * [-1, -1, 1]).ravel())
    near(record["free_gradient"], free)
    if record["constraint"] is not None:
        near((twist(x) - record["constraint"] + 180) % 360 - 180, 0)
    return free


def measure_state(k, x, a):
    group, keys = schedule(x, NUMBERS, "orbit")
    near(keys, np.arange(78), 0)
    check(len(group) == 2 and len(keys) <= 0.60 * 156, "symmetry change")
    errors = []
    for i in range(6):
        d = f"{i}_direct_{k}"
        o = f"{i}_orbit_{k}"
        hessian = explicit(a[d])
        orbital_hessian = recover(group, keys, a[o])
        full = expand(a[o])
        near(explicit(full), orbital_hessian, 1e-11)
        for arg, raw in ((d, hessian), (o, orbital_hessian)):
            val, log = spectrum(x, NUMBERS, raw)
            near(a[arg + "_values"], val, 1e-9)
            near(a[arg + "_log"], log, 1e-8)
            oracle = inspect_state(x, NUMBERS, raw)
            near(val, np.array(oracle["values"]), 1e-9)
            near(log, oracle["log_product"], 1e-8)
        errors.append(
            dict(**compare(x, hessian, orbital_hessian), signed_gradient=peak(full - a[d]))
        )
    worst = {name: max(q[name] for q in errors) for name in ("raw", "cm", "log", "signed_gradient")}
    worst["signs"] = all(q["signs"] for q in errors)
    hessian = explicit(a["0_direct_" + k])
    w, log = spectrum(x, NUMBERS, hessian)
    info = {
        "direct": 156,
        "orbit": len(keys),
        "worst": worst,
        "negative": int((w < 0).sum()),
        "sorted_cm": wavenumber(w).tolist(),
        "positive_log": log,
        "skew": peak(hessian - hessian.T),
        "N_to_N_distance": float(np.linalg.norm(x[10] - x[23])),
        "N_to_N_max": peak(hessian[30:33, 69:72]),
    }
    return info, hessian


def perturbation(x, c):
    group, keys = schedule(x, NUMBERS, "orbit")
    y = broken(x)
    actual, probes = schedule(y, NUMBERS, "orbit")
    check(len(probes) == 156 and len(actual) == 1, "unexpected reduction on perturbed molecule")
    raw = explicit(c["direct"])
    fallback = compare(y, raw, recover(actual, probes, c["orbit"]))
    forced = compare(y, raw, recover(group, keys, c["direct"][keys]))
    return {
        "shift": float(np.linalg.norm(y - x)),
        "calls": len(probes),
        "fallback": fallback,
        "forced": forced,
    }


def audit(folder):
    data = load(folder / "structures.npz")
    near(data["numbers"], NUMBERS, 0)
    a = load(folder / "trials.npz")
    c = load(folder / "controls.npz")
    poses = json.loads((folder / "states.json").read_text())
    speed = timing(json.loads((folder / "timing.json").read_text()))
    info = {}
    raw = {}
    for k, constraint in zip(LABELS, (None, 0.0, 90.0), strict=True):
        x = data[k]
        check(poses[k]["constraint"] == constraint, "pose")
        geometry(poses[k], x, c[k + "_E"], c[k + "_g"])
        near(poses[k]["delta_kcal"], (c[k + "_E"] - c["minimum_E"]) * KCAL)
        info[k], raw[k] = measure_state(k, x, a)
    ref = data["minimum"]
    steps = {
        k: compare(ref, raw["minimum"], explicit(c[k], STEP * factor))
        for k, factor in (("half", 0.5), ("double", 2.0))
    }
    displaced = perturbation(ref, c)
    passes = (
        all(acceptable(v["worst"]) for v in info.values())
        and acceptable(displaced["fallback"])
        and speed["ratio"] >= 1.2
        and speed["wins"] >= 5
    )
    return {
        "protocol_pass": passes,
        "states": info,
        "perturbed": displaced,
        "step": steps,
        "timing": speed,
    }


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path, nargs="?", default=ROOT)
    folder = p.parse_args().folder
    h = (ROOT / "PROTOCOL.sha256").read_text().split()[0]
    check(hashlib.sha256((ROOT / "PROTOCOL.md").read_bytes()).hexdigest() == h, "protocol digest")
    result = audit(folder)
    print(json.dumps(result, indent=2, allow_nan=False))
    check(result["protocol_pass"], "numerical or timing decision failed")


if __name__ == "__main__":
    main()
