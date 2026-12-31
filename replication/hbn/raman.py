"""Experimental references vs independent Γ calculations and an anchored mass-only law."""

import csv
import hashlib

import numpy as np
from dispersion import BOHR, RY
from lattice import B10, B11, CONV, ROOT, N, matrices, read, require, save
from qe.probes import cases, setup


def records(sample):
    columns = []
    for j, case in enumerate(cases(sample)):
        r = read(f"qe/{sample}/point{j}.json")
        require(
            r["args"] == case
            and r["input_hash"] == hashlib.sha256(setup(*case).encode()).hexdigest(),
            "input",
        )
        f = np.array(r["force_Ry_bohr"])
        require(np.isfinite(f).all() and abs(f.sum(0)).max() < 3e-7, "net force")
        xi = -f[:, 0] * RY / (BOHR * case[2])
        if sample == "sheet":
            v = (xi[0] - xi[1]) / 2
            columns.append(v * np.array([[1, -1], [-1, 1]]))
        else:
            columns.append((xi[::2] - xi[1::2]) / 2)
    if sample == "bulk":
        columns = [np.column_stack(columns[i : i + 2]) for i in range(0, len(columns), 2)]
    return columns


def gamma(mat, fraction):
    m = np.array([(1 - fraction) * B10 + fraction * B11, N]) / 1e6
    v = m ** (-0.5)
    ev = np.linalg.eigvalsh((mat + mat.T) / 2 * v[:, None] * v * CONV)
    return float(np.sqrt(ev[-1]))


def folded(model):
    k = matrices(model)[0] / CONV
    v = np.zeros((64, 2))
    v[:32:2, 0] = v[32::2, 1] = 0.25
    return v.T @ k @ v


def fit(series, values):
    residual = np.subtract(values, series)
    return {
        "cm": values,
        "errors": residual.tolist(),
        "mae": float(abs(residual).mean()),
        "endpoint_error": float(residual[0] - residual[-1]),
    }


def replay():
    bulk = records("bulk")
    sheet = records("sheet")
    res = {
        name: [
            {
                "matrix": a.tolist(),
                "raw_skew": float(abs(a - a.T).max()),
                "natural": gamma(a, 0.801),
            }
            for a in mats
        ]
        for name, mats in [("bulk", bulk), ("sheet", sheet)]
    }
    with (ROOT / "yuan" / "paper.csv").open() as f:
        paper = list(csv.DictReader(f))
    cai = read("cai/results.json")
    cols = ["10", "nat", "11"]
    heavy = [1 - cai["boron_10_fractions"][k] for k in cols]
    datasets = [
        (
            "Yuan",
            [float(r["boron11_percent"]) / 100 for r in paper],
            [float(r["raman_cm1"]) for r in paper],
            2,
        ),
        ("Cai_bulk", heavy, [cai["Raman"][k]["bulk_reference_cm"][0] for k in cols], 1),
        ("Cai_1L", heavy, [cai["Raman"][k]["center_cm"][-1] for k in cols], 1),
    ]
    for label, frac, obs, j in datasets:
        mat = sheet[1] if label == "Cai_1L" else bulk[1]
        simple = np.array([[1, -1], [-1, 1]])
        anchored = [obs[j] * gamma(simple, x) / gamma(simple, frac[j]) for x in frac]
        row = {
            "fractions_B11": frac,
            "observed": obs,
            "reference": j,
            "anchored": fit(obs, anchored),
            "pw": fit(obs, [gamma(mat, x) for x in frac]),
        }
        if label == "Cai_1L":
            for model in ["tersoff", "extep", "pbe", "coarse", "fine"]:
                h = folded(model)
                row[model] = fit(obs, [gamma(h, x) for x in frac])
        res[label] = row
    return res


if __name__ == "__main__":
    save("raman.json", replay())
