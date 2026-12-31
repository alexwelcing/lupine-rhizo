"""Replay the signed dipole derivatives, symmetry checks and reference spectra."""

import argparse
import csv
import hashlib
import json
import sys
from pathlib import Path

import numpy as np
from modes import CASES, SCALES, vectors

HERE = Path(__file__).resolve().parent


def arrmax(a):
    return float(np.max(np.abs(a)))


def norm(v):
    return float(np.linalg.norm(v))


def pose_report(study, record, pose, h, bohr, sticks):
    x, grad, step = study.read(pose)
    with np.load(record, allow_pickle=False) as raw:
        r = dict(raw)
    study.require(
        np.array_equal(x, r["x"]) and step == h == float(r["h"]),
        "parent geometry or step",
    )
    study.require(all(np.isfinite(a).all() for a in r.values()), "nonfinite data")
    study.require(
        r["gradient"].shape == (156, 78) and r["dipole"].shape == (156, 3),
        "stencil shape",
    )
    diff = arrmax(grad - r["gradient"])
    d = bohr * (r["dipole"][::2] - r["dipole"][1::2]).T / (2 * h)
    action = np.diag([-1.0, -1.0, 1.0])
    result = {
        "gradient_max_eV_A": diff,
        "gradient_ok": diff <= 1e-8,
        "covariance_max_e": arrmax(d @ study.EXCHANGE - action @ d),
        "neutral_translation_max_e": arrmax(d @ np.tile(np.eye(3), (26, 1))),
    }
    for endpoint, site in CASES.items():
        sectors, ref_w, ref_cart = vectors(study, pose, site)
        freqs = []
        strengths = []
        labels = []
        info = {}
        for label, (w, cart, i) in sectors.items():
            mu = d @ cart
            u = mu[:, i]
            strength = np.sum(mu**2, axis=0)
            freqs.extend(w.tolist())
            labels.extend((label, rank + 1, rank == i) for rank in range(len(w)))
            strengths.extend(strength.tolist())
            forbidden = u[:2] if label == "even" else u[2:]
            allowed = u[2:] if label == "even" else u[:2]
            obs = {
                "cm": float(w[i]),
                "vector_e_per_sqrt_u": u.tolist(),
                "strength_e2_u": float(strength[i]),
                "forbidden_norm": norm(forbidden),
                "allowed_fraction_squared": norm(allowed) ** 2 / norm(u) ** 2 if norm(u) else None,
                "selection_ok": norm(forbidden) <= 1e-6,
            }
            if pose == "primary":
                prefix = endpoint + "_" + label
                v = r[prefix + "_direction"].ravel()
                dq = float(r[prefix + "_dq"])
                p, m = r[prefix + "_dipole"]
                study.require(
                    arrmax(v - cart[:, i]) <= 1e-8
                    and abs(np.linalg.norm(v.reshape(-1, 3), axis=1).max() * dq - h) < 1e-10,
                    "direction check",
                )
                independent = (p - m) * bohr / (2 * dq)
                obs["direction_vector"] = independent.tolist()
                obs["direction_error"] = norm(u - independent)
                obs["direction_ok"] = obs["direction_error"] <= 1e-4
            info[label] = obs
        reference = np.sum((d @ ref_cart) ** 2, axis=0)
        if pose == "primary":
            for rank, j in enumerate(np.argsort(freqs)):
                kind, number, selected = labels[j]
                sticks.append(
                    [
                        endpoint,
                        rank + 1,
                        kind,
                        number,
                        int(selected),
                        float(ref_w[rank]),
                        float(reference[rank]),
                        float(strengths[j]),
                    ]
                )
        for label in sectors:
            strength = info[label]["strength_e2_u"]
            info[label]["strength_relative_to_peak"] = (
                strength / max(strengths) if max(strengths) else None
            )
            info[label]["brightness_rank"] = 1 + sum(s > strength for s in strengths)
        info["full_max_error_cm"] = arrmax(np.sort(freqs) - ref_w)
        info["full_sum_strength_e2_u"] = float(reference.sum())
        info["sector_sum_strength_e2_u"] = float(sum(strengths))
        info["sum_strength_disagreement"] = abs(
            info["full_sum_strength_e2_u"] - info["sector_sum_strength_e2_u"]
        )
        info["full_frequency_ok"] = info["full_max_error_cm"] <= 0.001
        result[endpoint] = info
    return result


def replay(study, folder, bohr, sticks):
    reports = {
        k: pose_report(study, folder / (k + ".npz"), k, h, bohr, sticks) for k, h in SCALES.items()
    }
    checks = [r["gradient_ok"] for r in reports.values()]
    for endpoint in CASES:
        both = [reports[p][endpoint] for p in SCALES]
        checks.extend(r["full_frequency_ok"] for r in both)
        for label in ("even", "odd"):
            a, b = [r[label] for r in both]
            lo, hi = sorted((a["strength_e2_u"], b["strength_e2_u"]))
            change = (hi - lo) / hi if hi else None
            a["relative_strength_change"] = change
            a["resolved_ok"] = bool(lo > 1e-10 and change is not None and change <= 0.01)
            checks.extend(
                [
                    a["selection_ok"],
                    b["selection_ok"],
                    a["direction_ok"],
                    a["resolved_ok"],
                ]
            )
    return {"numerical_criteria_met": all(checks), **reports}


def verify_csv(study, sticks, out):
    header = [
        "endpoint",
        "internal_rank",
        "parity",
        "sector_internal_rank",
        "selected",
        "full_cm_minus_1",
        "full_strength_e2_u",
        "sector_strength_e2_u",
    ]
    study.require(len(sticks) == 144, "expected both internal spectra")
    if out:
        with out.open("x", newline="") as f:
            writer = csv.writer(f, lineterminator="\n")
            writer.writerow(header)
            writer.writerows(sticks)
        return
    with (HERE / "sticks.csv").open(newline="") as f:
        rows = csv.reader(f)
        study.require(next(rows) == header, "stick header")
        for given, row in zip(rows, sticks, strict=True):
            study.require(given[:5] == list(map(str, row[:5])), "stick labels")
            values = np.array(given[5:], dtype=float)
            study.require(
                values.shape == (3,) and np.allclose(values, row[5:], rtol=0, atol=1e-7),
                "stick values",
            )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--records", type=Path, default=HERE / "records")
    p.add_argument("--study", type=Path, default=HERE.parent)
    p.add_argument("--write-sticks", type=Path)
    args = p.parse_args()
    sys.path[:0] = [str(args.study), str(args.study / "rotor_source")]
    import pencil
    from molecule import BOHR

    digest = (HERE / "PLAN.sha256").read_text().split()[0]
    pencil.require(
        hashlib.sha256((HERE / "PLAN.md").read_bytes()).hexdigest() == digest,
        "plan digest",
    )
    lines = []
    results = replay(pencil, args.records, BOHR, lines)
    verify_csv(pencil, lines, args.write_sticks)
    print(json.dumps(results, indent=2, allow_nan=False))
