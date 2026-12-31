"""Predict and test the PBE conformer ordering under changes to NH2 hydrogens."""

import argparse
import hashlib
import json
from pathlib import Path

import numpy as np
from archived import HERE, KCAL_PER_HARTREE, read_energies, read_pose, require
from verify import EV_KCAL_MOL, HYDROGEN, check_pose, design, twist

SIGNS = {"minimum": -1.0, "alternate": 1.0}
CAP = 0.003


def flattening(x):
    displacement = np.zeros_like(x)
    for j in (0, 13):
        ring = x[j : j + 6]
        normal = np.linalg.svd(ring - ring.mean(0), full_matrices=False)[2][-1]
        pair = slice(j + 11, j + 13)
        height = (x[pair].mean(0) - x[j + 10]) @ normal
        displacement[pair] = -np.sign(height) * normal
    return displacement


def direction(g, sign):
    result = np.zeros_like(g)
    terminal = g[HYDROGEN]
    norms = np.linalg.norm(terminal, axis=1, keepdims=True)
    result[HYDROGEN] = np.divide(
        sign * terminal, norms, out=np.zeros_like(terminal), where=norms > 0
    )
    return result


def forecast(records):
    design("SENSITIVITY")
    z = read_pose(HERE / "inputs" / "structures.npz", "minimum")[0]
    probes = {"numbers": z}
    data = {k: check_pose(records, k)[:3] for k in SIGNS}
    slope = {}
    matched = {}
    gaps = sum(sign * data[k][1] for k, sign in SIGNS.items()) * KCAL_PER_HARTREE
    for k in SIGNS:
        x, _, g = data[k]
        slope[k] = np.linalg.norm(g[:, HYDROGEN], axis=2).sum(axis=1) * EV_KCAL_MOL
        matched[k] = (g * flattening(x)).sum(axis=(1, 2)) * EV_KCAL_MOL
    total = sum(slope.values())
    require(np.all(total > 0) and np.all(gaps < 0), "negative initial signed gaps required")
    radius = np.abs(gaps) / total
    step = float(min(CAP, 2 * radius[1]))
    shifts = {}
    for k, sign in SIGNS.items():
        x, _, g = data[k]
        dx = step * direction(g[1], sign)
        y = x + dx
        probes[k] = y
        observed = np.ones(26, dtype=bool)
        observed[HYDROGEN] = False
        require(np.array_equal(x[observed], y[observed]), "nonterminal change")
        require(twist(x) == twist(y), "twist change")
        shift = (g * dx).sum(axis=(1, 2)) * EV_KCAL_MOL
        require(abs(shift[1] * sign - step * slope[k][1]) < 1e-12, "sharp linear sensitivity")
        shifts[k] = shift
    prediction = {
        "cap_A": CAP,
        "probe_radius_A": step,
        "cap_active": bool(step == CAP),
        "grids": [],
    }
    for level in (0, 1):
        new = float(gaps[level] + sum(SIGNS[k] * shifts[k][level] for k in SIGNS))
        prediction["grids"].append(
            {
                "level": level + 1,
                "gap_kcal_mol": float(gaps[level]),
                "linear_max_kcal_mol_A": float(total[level]),
                "linear_tie_radius_A": float(radius[level]),
                "linear_probe_change_kcal_mol": {k: float(shifts[k][level]) for k in SIGNS},
                "linear_probe_gap_kcal_mol": new,
                "predict_sign_change": bool(new > 0),
                "matched_flattening_dgap_kcal_mol_A": float(
                    matched["alternate"][level] - matched["minimum"][level]
                ),
                "matched_flattening_dE_kcal_mol_A": {k: float(matched[k][level]) for k in SIGNS},
            }
        )
    return probes, prediction


def digest(folder):
    lines = []
    for name in ("probe.npz", "forecast.json"):
        h = hashlib.sha256((folder / name).read_bytes()).hexdigest()
        lines.append(f"{h}  {name}\n")
    return "".join(lines)


def prepare(records, folder):
    arrays, info = forecast(records)
    folder.mkdir(parents=True, exist_ok=False)
    np.savez_compressed(folder / "probe.npz", **arrays)
    (folder / "forecast.json").write_text(json.dumps(info, indent=2, allow_nan=False) + "\n")
    (folder / "LOCK.sha256").write_text(digest(folder))
    return info


def check_inputs(records, folder):
    require(digest(folder) == (folder / "LOCK.sha256").read_text(), "forecast digest")
    arrays, prediction = forecast(records)
    path = folder / "probe.npz"
    with np.load(path, allow_pickle=False) as ar:
        for k in arrays:
            require(np.allclose(arrays[k], ar[k], rtol=0, atol=1e-13), "probe mismatch")
    archived = json.loads((folder / "forecast.json").read_text())
    for key in ("cap_A", "probe_radius_A", "cap_active"):
        require(np.isclose(archived[key], prediction[key], atol=1e-14, rtol=1e-12), "cap mismatch")
    for old, new in zip(archived["grids"], prediction["grids"], strict=True):
        for field in new:
            for key in new[field] if isinstance(new[field], dict) else [None]:
                a, b = (row[field][key] if key else row[field] for row in (old, new))
                require(np.isclose(a, b, atol=1e-11, rtol=1e-10), "forecast mismatch")
    return path, prediction


def test_probe(records, folder):
    path, prediction = check_inputs(records, folder)
    tested = {}
    old = {}
    bonds = {}
    for k in SIGNS:
        tested[k] = read_energies(path, folder, k)
        old[k] = check_pose(records, k)[1]
        z, y, _ = read_pose(path, k)
        origin = HERE / "inputs" / ("alternate.npz" if k == "alternate" else "structures.npz")
        z0, x, _ = read_pose(origin, k)
        require(np.array_equal(z, z0), "species changed")
        keep = np.ones(len(z), dtype=bool)
        keep[HYDROGEN] = False
        require(np.array_equal(x[keep], y[keep]), "changed visible coordinates")
        nitrogens = np.array([10, 10, 23, 23])
        require(np.all(z[nitrogens] == 7) and np.all(z[HYDROGEN] == 1), "N-H labels")
        initial_lengths = np.linalg.norm(x[HYDROGEN] - x[nitrogens], axis=1)
        new_lengths = np.linalg.norm(y[HYDROGEN] - y[nitrogens], axis=1)
        bonds[k] = (new_lengths - initial_lengths).tolist()
        motion = np.linalg.norm(x - y, axis=1)
        require(np.array_equal(np.flatnonzero(motion), HYDROGEN), "movement outside hidden atoms")
        require(
            np.max(abs(motion[HYDROGEN] - prediction["probe_radius_A"])) < 1e-13, "motion mismatch"
        )
    summary = []
    for j, forecast_row in enumerate(prediction["grids"]):
        shift = {k: float((tested[k][j] - old[k][j]) * KCAL_PER_HARTREE) for k in SIGNS}
        gap = float((tested["alternate"][j] - tested["minimum"][j]) * KCAL_PER_HARTREE)
        delta = {k: shift[k] * sign for k, sign in SIGNS.items()}
        require(
            abs(sum(delta.values()) + forecast_row["gap_kcal_mol"] - gap) < 1e-10,
            "endpoint accounting",
        )
        summary.append(
            {
                **forecast_row,
                "nonlinear_change_kcal_mol": shift,
                "contribution_to_gap_kcal_mol": delta,
                "observed_probe_gap_kcal_mol": gap,
                "two_case_minimax_error_kcal_mol": 0.5 * abs(gap - forecast_row["gap_kcal_mol"]),
                "gap_error_actual_minus_linear_kcal_mol": gap
                - forecast_row["linear_probe_gap_kcal_mol"],
                "observed_sign_change": bool(gap > 0),
                "prediction_correct": bool((gap > 0) == forecast_row["predict_sign_change"]),
            }
        )
    return {**prediction, "NH_length_changes_A": bonds, "grids": summary}


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--records", type=Path, default=HERE / "records")
    p.add_argument("--challenge", type=Path, default=HERE / "challenge")
    actions = p.add_mutually_exclusive_group()
    actions.add_argument("--prepare", action="store_true")
    actions.add_argument("--pose", choices=list(SIGNS))
    args = p.parse_args()
    if args.prepare:
        report = prepare(args.records, args.challenge)
    elif args.pose:
        from calculate import solve

        path, _ = check_inputs(args.records, args.challenge)
        solve(path, args.pose, args.challenge, gradients=False)
        return
    else:
        report = test_probe(args.records, args.challenge)
    print(json.dumps(report, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
