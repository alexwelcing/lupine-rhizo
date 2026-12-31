"""Replay the unconstrained releases, saddle refinements and two orientation scans."""

import argparse
import json
from pathlib import Path

import numpy as np
from modecheck import inspect_state
from molecule import KCAL, LABELS, NUMBERS, ROOT, check, twist
from release import direction
from stationary import corrected
from verify import explicit, force, geometry, load, near


def characterize(x, g, tape):
    spec = inspect_state(x, NUMBERS, explicit(tape))
    return {
        "angle": twist(x),
        "residual": force(g),
        "negative": spec["negative"],
        "low_cm": spec["lowest_cm"],
    }


def endpoints(x, g, tape, key, r, e, base):
    info = characterize(x, g, tape)
    check(info["residual"] < 1e-4 and info["negative"] == 1, "saddle candidate")
    u, _ = direction(x, explicit(tape))
    changes = []
    for label, sign in (("plus", 1), ("minus", -1)):
        name = key + "_" + label
        start = r[name + "_start"]
        near(start, x + sign * u)
        end = r[name + "_end"]
        parent, initial, final = r[name + "_energies"]
        near(e, parent)
        check(final < initial < parent, "descent required")
        change = twist(start) - twist(x)
        changes.append(change)
        finish = characterize(end, r[name + "_gradient"], r[name + "_tape"])
        check(finish["negative"] == 0 and finish["residual"] < 1e-4, "end minimum")
        info[label] = dict(
            **finish,
            start_angle=twist(start),
            start_change_kcal=float((initial - parent) * KCAL),
            end_relative_kcal=float((final - base) * KCAL),
            drop_kcal=float((parent - final) * KCAL),
            termination=str(r[name + "_termination"]),
        )
    check(
        changes[0] * changes[1] < 0
        and (info["plus"]["angle"] - twist(x)) * (info["minus"]["angle"] - twist(x)) < 0,
        "opposite directions",
    )
    info["relative_kcal"] = float((e - base) * KCAL)
    return info


def thermal(deg, e):
    # Uniform quadrature in the acute angle. This explicitly omits all other
    # sources of entropy and any coupling to external contacts.
    w = np.exp(-e / (0.00198720425864083 * 298.15))
    w[:, [0, -1]] *= 0.5
    w = w.sum(axis=0) / w.sum()
    cos2 = float(w @ np.cos(np.deg2rad(deg)) ** 2)
    return {
        "mean": float(w @ deg),
        "cos2": cos2,
        "effective": float(np.rad2deg(np.arccos(np.sqrt(cos2)))),
    }


def profile(folder, c):
    d = load(folder / "profile.npz")
    report = json.loads((folder / "profile.json").read_text())
    energy = c["minimum_E"]
    a = np.arange(0, 91, 5)
    branches = {}
    residual = 0.0
    for name, offset in (("cis", 0), ("trans", 180)):
        series = []
        for theta in [None, *a]:
            k = f"{name}_{theta}"
            x = d[k]
            r = report[k]
            check(r["constraint"] == (None if theta is None else theta + offset), "scan point")
            free = geometry(r, x, d[k + "_E"], d[k + "_g"])
            residual = max(residual, free)
            if theta is None:
                branches[name] = {
                    "angle": float(abs((twist(x) + 90) % 180 - 90)),
                    "relative_kcal": float((d[k + "_E"] - energy) * KCAL),
                    "relative_profile": series,
                }
            else:
                series.append(float((d[k + "_E"] - energy) * KCAL))
    near(branches["cis"]["relative_kcal"], 0, 1e-5)
    near(branches["cis"]["relative_profile"][0], (c["planar_E"] - energy) * KCAL, 1e-5)
    near(branches["cis"]["relative_profile"][-1], (c["perpendicular_E"] - energy) * KCAL, 1e-5)
    check(residual < 1e-4, "relaxation of unconstrained scan coordinates")
    alt = characterize(d["independent"], d["independent_g"], d["independent_tape"])
    alt["relative_kcal"] = float((d["independent_E"] - energy) * KCAL)
    check(alt["negative"] == 0 and alt["residual"] < 1e-4, "independent alternative minimum")
    near(alt["relative_kcal"], branches["trans"]["relative_kcal"], 1e-5)
    near(abs(alt["angle"]), branches["trans"]["angle"], 1e-3)
    e = np.array([v["relative_profile"] for v in branches.values()])
    return dict(
        degrees=a.tolist(),
        **branches,
        independent=alt,
        peak_free_gradient=residual,
        thermal_5=thermal(a, e),
        thermal_10=thermal(a[::2], e[:, ::2]),
    )


def audit(folder):
    data = load(folder / "structures.npz")
    c = load(folder / "controls.npz")
    r = load(folder / "releases.npz")
    s = load(folder / "stationary.npz")
    results = {"scan": profile(folder, c), "original": {}, "refined": {}}
    for k in LABELS[1:]:
        x = data[k]
        g = c[k + "_g"]
        near(corrected(x, g, explicit(r[k + "_direct"])), s[k])
        results["original"][k] = endpoints(
            x, g, r[k + "_direct"], k, r, c[k + "_E"], c["minimum_E"]
        )
        results["refined"][k] = endpoints(
            s[k], s[k + "_g"], s[k + "_direct"], k, s, s[k + "_E"], c["minimum_E"]
        )
        check(force(s[k + "_g"]) < force(g), "Newton step did not improve residual")
    return results


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", nargs="?", type=Path, default=ROOT)
    print(json.dumps(audit(p.parse_args().folder), indent=2, allow_nan=False))
