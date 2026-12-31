"""Replay molecular intervals and check the recorded reference diagnostics.
Use the PySCF scripts to regenerate CI vectors, CC amplitudes and the independent fit.
"""

import json
import os
from itertools import product
from math import comb, isfinite
from pathlib import Path

if __name__ == "__main__":
    for var in ("OMP_NUM_THREADS", "MKL_NUM_THREADS", "OPENBLAS_NUM_THREADS"):
        os.environ[var] = "1"

import numpy as np

if __package__:
    from .partner import EV, evaluate, need
else:
    from partner import EV, evaluate, need

HERE = Path(__file__).resolve().parent
RESULTS = HERE / "results"
BOHR_A = 0.52917721092  # PySCF convention
IMAGES = {0: "endpoint_initial", 3: "saddle", 6: "endpoint_final"}
CONTACTS = [(3, 35), (3, 79), (0, 35), (6, 79), (3, 1), (3, 26)]
ORBITALS = {"sto-3g": 10, "sto-6g": 10, "6-31g": 18, "cc-pvdz": 28}
PILOT = "i3-a35-sto-3g"


def shortest(image, j):
    """Search the skew cell without assuming that rounding gives the nearest image."""
    x = np.array(image["positions_angstrom"])
    cell = np.array(image["cell_angstrom"])
    need(all(image["pbc"]), "Expected three periodic dimensions")
    inv = np.linalg.inv(cell)
    f = (x[j] - x[0]) @ inv
    f -= np.rint(f)
    # For any shorter displacement v, |(v C^-1)_i| <= |f C| |C^-1[:,i]|.
    radius = np.linalg.norm(f @ cell) * np.linalg.norm(inv, axis=0)
    span = np.ceil(radius + abs(f)).astype(int)
    shifts = np.array(list(product(*(range(-n, n + 1) for n in span))))
    return float(np.linalg.norm((f + shifts) @ cell, axis=1).min())


def check_reference(row, n, electrons):
    """Check reported diagnostics against the generation criteria."""
    need(isfinite(row["total_ha"]) and isfinite(row["rhf_ha"]), "Energy")
    need(row["orbitals"] == n, "Basis size")
    if row["basis"].startswith("sto"):
        need(
            row["reference"] == "FCI" and row["determinants"] == comb(n, electrons // 2) ** 2,
            "CI space",
        )
        need(
            0 <= row["residual_ha"] <= 1e-6 and abs(row["spin_squared"]) <= 1e-5,
            "CI residual or spin",
        )
        need(row["total_ha"] <= row["rhf_ha"] + 1e-9, "CI exceeds RHF")
    else:
        need(
            row["reference"] == "CCSD(T)"
            and isfinite(row["triples_ha"])
            and 0 <= row["t1_norm"] < np.inf,
            "CC metadata",
        )
    need(
        isfinite(row["fields_ha"]) if row["basis"] == "sto-3g" else row["fields_ha"] is None,
        "Fields coverage",
    )


def replay_point(name, geometry, j, basis, rng):
    row = json.loads((RESULTS / (name + ".json")).read_text())
    species = geometry["symbols"]
    pair, host, electrons, zz = ("LiF", "F", 12, 27) if j in (35, 79) else ("Li2++", "Li", 4, 9)
    need(species[0] == "Li" and species[j] == host, "Contact identity")
    r = shortest(geometry, j)
    need(
        row["pair"] == pair and row["basis"] == basis and abs(row["angstrom"] - r) < 1e-10,
        f"Geometry or label mismatch in {name}",
    )
    n = ORBITALS[basis]
    check_reference(row, n, electrons)
    if basis == "cc-pvdz":
        need("partner" not in row, "cc-pVDZ is reference only")
        return row

    with np.load(RESULTS / (name + ".npz"), allow_pickle=False) as archive:
        w = dict(archive)
    need(
        w["N"].shape == () and w["N"].item() == electrons and w["h"].shape == (n, n),
        "Electron or orbital count",
    )
    need(abs(float(w["enuc"]) - zz * BOHR_A / r) < 1e-10, "Nuclear repulsion")
    saved, audit = row["partner"], evaluate(**w)
    for key in ("lower_ha", "upper_ha", "determinant_ha", "width_mev"):
        tol = 1e-6 if key == "width_mev" else 1e-10
        need(abs(saved[key] - audit[key]) < tol, f"{name} {key}")
    need(
        saved["usable"] is audit["usable"] and 0 <= saved["pair_residual"] < 1e-9,
        "Partner quality flags",
    )
    need(saved["objective_calls"] > 0 and saved["stop"], "Missing optimization diagnostics")
    need(abs(row["rhf_ha"] - audit["determinant_ha"]) < 2e-8, "RHF calibration")
    row["partner"] = audit

    # Mix occupied and virtual orbitals. The prefix determinant need not stay fixed.
    q, _ = np.linalg.qr(rng.standard_normal((n, n)))
    rotated = {k: q.T @ w[k] @ q for k in ("h", "D", "R", "B")}
    eri = np.einsum("pi,qj,rk,sl,pqrs->ijkl", q, q, q, q, w["eri"], optimize=True)
    other = evaluate(**rotated, N=electrons, enuc=w["enuc"], eri=eri)
    drift = max(abs(other[k] - audit[k]) for k in ("lower_ha", "upper_ha"))
    need(drift < 1e-9, "Orbital rotation changes the bound")
    row["rotation_ha"] = drift
    return row


def classify(delta, interval, widths):
    lo, hi = interval
    need(lo <= hi and all(0 <= w < np.inf for w in widths), "Invalid interval or width")
    if max(widths) >= 1 or lo <= 0 <= hi or delta == 0:
        return "unresolved"
    return "agreement" if (lo > 0) == (delta > 0) else "reversal"


def comparison(a, b):
    """Relaxed minus input. Both endpoint allowances are already included."""

    def delta(key):
        return (b[key] - a[key]) * EV if a[key] is not None else None

    row = dict(
        pair=a["pair"],
        basis=a["basis"],
        angstrom=[a["angstrom"], b["angstrom"]],
        reference=a["reference"],
        reference_ev=delta("total_ha"),
        rhf_ev=delta("rhf_ha"),
        fields_ev=delta("fields_ha"),
        mueller_ev=None,
        widths_mev=None,
        label="reference_only",
    )
    if "partner" in a:
        x, y = a["partner"], b["partner"]
        interval = [(y["lower_ha"] - x["upper_ha"]) * EV, (y["upper_ha"] - x["lower_ha"]) * EV]
        widths = [x["width_mev"], y["width_mev"]]
        need(abs((interval[1] - interval[0]) * 1000 - sum(widths)) < 1e-7, "Interval arithmetic")
        row.update(
            mueller_ev=interval,
            widths_mev=widths,
            label=classify(row["reference_ev"], interval, widths),
        )
    return row


def basis_changes(pairs):
    """Signs relative to STO-3G at Li0–F35. The extended reference method also changes."""
    baseline = pairs[PILOT]
    changes = dict(reference=[], mueller=[])
    for basis in ORBITALS:
        point = pairs["i3-a35-" + basis]
        if point["reference_ev"] * baseline["reference_ev"] < 0:
            changes["reference"].append(basis)
        if {point["label"], baseline["label"]} & {"reference_only", "unresolved"}:
            continue
        if point["mueller_ev"][0] * baseline["mueller_ev"][0] < 0:
            changes["mueller"].append(basis)
    return changes


def independent(pilot):
    """Compare two axes, the independent primal and its tangent to the saved endpoints."""
    report = json.loads((HERE.parent / "independent" / "result.json").read_text())
    axes = [[1.0, 0.0, 0.0], [2 / 3, -1 / 3, 2 / 3]]
    rows = report["data"]
    need(len(rows) == 4, "Two geometries on each axis")
    for i, point in enumerate(rows):
        row = pilot[i % 2]
        c, p, m = point["fci"], point["primal"], row["partner"]
        need(
            point["axis"] == axes[i // 2] and abs(point["d_A"] - row["angstrom"]) < 1e-10,
            "Independent geometry",
        )
        need(
            point["rhf_converged"]
            and abs(point["rhf_Ha"] - row["rhf_ha"]) < 1e-9
            and abs(p["hf_det_Ha"] - point["rhf_Ha"]) < 1e-9,
            "Independent RHF",
        )
        need(
            c["converged"]
            and c["ci_dimension"] == row["determinants"]
            and 0 <= c["residual_Ha"] <= 1e-8
            and abs(c["spin_squared"]) <= 1e-8
            and abs(c["energy_Ha"] - row["total_ha"]) < 1e-9,
            "Independent FCI",
        )
        occ = np.array(p["occupations"])
        need(
            occ.shape == (10,)
            and occ.min() > 0
            and occ.max() <= 2 + 1e-12
            and abs(occ.sum() - 12) < 1e-11
            and abs(p["trace_residual"]) < 1e-11,
            "Independent occupations",
        )
        gap = p["tangent_gap_Ha"]
        need(
            p["kkt_success"]
            and 0 <= p["kkt_residual"] <= 1e-8
            and abs(gap) <= 1e-8
            and abs(p["upper_Ha"] - p["tangent_lower_Ha"] - gap) < 1e-12,
            "Independent tangent",
        )
        for key in ("upper_Ha", "tangent_lower_Ha"):
            need(m["lower_ha"] <= p[key] <= m["upper_ha"], "Independent vs partner")

    energies = np.array([[r["primal"]["upper_Ha"], r["fci"]["energy_Ha"]] for r in rows]).reshape(
        2, 2, 2
    )
    diff = energies[:, 1] - energies[:, 0]
    for i, key in enumerate(("mueller", "fci")):
        need(
            np.max(abs(diff[:, i] - report["long_minus_short_Ha"][key])) < 1e-12,
            "Independent differences",
        )
    err = float(np.max(abs(energies[0] - energies[1])))
    need(err < 1e-9 and abs(err - report["max_reorientation_Ha"]) < 1e-12, "Reorientation")
    need(diff[:, 0].max() < 0 < diff[:, 1].min(), "Independent reversal")
    return dict(
        mueller_ev=(diff[:, 0] * EV).tolist(),
        fci_ev=(diff[:, 1] * EV).tolist(),
        max_reorientation_ha=err,
        max_fci_residual_ha=max(r["fci"]["residual_Ha"] for r in rows),
        max_abs_tangent_gap_ha=max(abs(r["primal"]["tangent_gap_Ha"]) for r in rows),
    )


def negative_controls():
    with np.load(RESULTS / (PILOT + "-input.npz"), allow_pickle=False) as archive:
        w = dict(archive)
    eye = np.eye(len(w["D"]))
    cases = {
        "particles": dict(N=11),
        "nonfinite": dict(enuc=np.nan),
        "asymmetry": dict(h=w["h"] + np.eye(len(eye), k=1)),
        "eri_indices": dict(eri=w["eri"].swapaxes(1, 2)),
        "coulomb": dict(eri=-w["eri"]),
        "penalty": dict(B=-eye),
        "trace": dict(D=eye),
        "pauli": dict(D=np.diag([3.0, 1.0] + [1.0] * 8)),  # trace 12
    }
    for name, change in cases.items():
        try:
            evaluate(**(w | change))
        except ValueError:
            continue
        raise ValueError(f"Accepted invalid {name}")
    for interval, widths in [([-1, 0], [0.1, 0.1]), ([-2, -1], [1, 0.1]), ([-2, -1], [0.1, 1])]:
        need(classify(1, interval, widths) == "unresolved", "Resolution gate")
    return list(cases)


def run():
    path = json.loads((HERE.parent / "inputs.json").read_text())["path0"]
    need(path["reference"]["saddle_image_index"] == 3, "Saddle index")
    initial = path["input_images"][3]
    for species, nearest in [("Li", [1, 26]), ("F", [35, 79])]:
        sites = [j for j, s in enumerate(initial["symbols"]) if j and s == species]
        need(sorted(sites, key=lambda j: shortest(initial, j))[:2] == nearest, "Contact selection")
    rng = np.random.default_rng(35)
    records, expected = {}, set()
    for i, j in CONTACTS:
        images = (path["input_images"][i], path["reference"][IMAGES[i]])
        for basis in ORBITALS if (i, j) == (3, 35) else ["sto-3g"]:
            key = f"i{i}-a{j}-{basis}"
            records[key] = []
            for tag, geometry in zip(("input", "relaxed"), images):
                name = key + "-" + tag
                expected.add(name + ".json")
                if basis != "cc-pvdz":
                    expected.add(name + ".npz")
                records[key].append(replay_point(name, geometry, j, basis, rng))
    actual = {p.name for p in RESULTS.iterdir() if p.suffix in (".json", ".npz")}
    need(actual == expected, "Unexpected results inventory")
    pairs = {key: comparison(*rows) for key, rows in records.items()}
    all_rows = [r for rows in records.values() for r in rows]
    audited = [r for r in all_rows if "partner" in r]
    fci = [r for r in all_rows if r["reference"] == "FCI"]
    checks = dict(
        points=len(all_rows),
        replayed=len(audited),
        fci_points=len(fci),
        max_width_mev=max(r["partner"]["width_mev"] for r in audited),
        max_rotation_ha=max(r["rotation_ha"] for r in audited),
        max_pair_residual=max(r["partner"]["pair_residual"] for r in audited),
        max_fci_residual_ha=max(r["residual_ha"] for r in fci),
        max_abs_spin_squared=max(abs(r["spin_squared"]) for r in fci),
        rejected=negative_controls(),
        flips_vs_sto3g=basis_changes(pairs),
        reversals=[k for k, r in pairs.items() if r["label"] == "reversal"],
    )
    return dict(pairs=pairs, checks=checks, independent=independent(records[PILOT]))


if __name__ == "__main__":
    print(json.dumps(run(), indent=2, allow_nan=False))
