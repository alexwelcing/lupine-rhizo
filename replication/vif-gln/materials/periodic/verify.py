"""Replay the Ag–F–Li energy contrasts, force diagnostics and SCF outcomes."""

import argparse
import hashlib
import json
from itertools import product
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
KEYS = {0: "endpoint_initial", 3: "saddle", 6: "endpoint_final"}
PANEL = (("GFN1-xTB", 1.0), ("GFN1-xTB", 0.1), ("GFN2-xTB", 1.0))
GEOMETRIES = ("input", "relaxed")
PARTNERS = [1, 26, 35, 79]


def require(condition, message):
    if not condition:
        raise ValueError(message)


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def validate(data, path):
    require(data["path_id"] == path["path_id"] == "mp-761269_2_1_1_-1_0", "Path mismatch")
    require(data["charge"] == 0 and data["uhf"] == 1, "Electronic state mismatch")
    require(
        data["scc_settings"]
        == {
            "max-iter": 250,
            "temperature": 0.00095,
            "mixer-damping": 0.4,
            "guess": 0,
        },
        "SCC settings mismatch",
    )
    require(
        data["version"]["tblite"] == "0.8.0" and data["version"]["ase"] == "3.30.0",
        "Calculator version mismatch",
    )
    require(
        abs(data["hartree_ev"] - 27.211386024367243) < 1e-12
        and abs(data["bohr_A"] - 0.5291772105638411) < 1e-12,
        "Unit conversion mismatch",
    )
    require(path["reference"]["saddle_image_index"] == 3, "Unexpected central index")
    expected = {(*spec, i, g) for spec, i, g in product(PANEL, KEYS, GEOMETRIES)}
    rows = {}
    for row in data["rows"]:
        method, accuracy, i, g = key = tuple(
            row[name] for name in ("method", "accuracy", "index", "geometry")
        )
        require(key in expected and key not in rows, f"Duplicate or unexpected {key}")
        image = path["input_images"][i] if g == "input" else path["reference"][KEYS[i]]
        digest = hashlib.sha256(
            json.dumps(image, sort_keys=True, separators=(",", ":")).encode()
        ).hexdigest()
        require(row["geometry_sha256"] == digest, f"Geometry mismatch {key}")
        rows[key] = row
        if row["status"] == "failed":
            require(
                method == "GFN2-xTB"
                and row["cycles"] == 250
                and row["reason"] == "SCF not converged in 250 cycles"
                and set(row)
                == {
                    "method",
                    "accuracy",
                    "index",
                    "geometry",
                    "geometry_sha256",
                    "status",
                    "cycles",
                    "reason",
                },
                f"Unexpected failure or energy from unresolved point {key}",
            )
            continue
        require(row["status"] == "converged", f"Unknown status {key}")
        require(0 < row["cycles"] <= 250, f"Invalid SCC count {key}")
        require(
            np.isfinite(
                [row["energy_ev"], row["last_energy_error_hartree"], row["last_density_error"]]
            ).all(),
            f"Nonfinite result {key}",
        )
        f = np.asarray(row["forces_ev_per_A"], dtype=float)
        require(f.shape == (111, 3) and np.isfinite(f).all(), f"Force array {key}")
        require(np.linalg.norm(f.sum(axis=0)) < 1e-5, f"Residual net force {key}")
        norms = np.linalg.norm(f, axis=1)
        require(np.argmax(norms) == row["max_force_index"], f"Force index {key}")
        require(abs(np.max(norms) - row["max_force_ev_per_A"]) < 1e-8, f"Max force {key}")
        require(
            abs(np.sqrt(np.mean(norms**2)) - row["rms_force_ev_per_A"]) < 1e-8, f"RMS force {key}"
        )
    require(set(rows) == expected, "Incomplete panel")
    return rows


def force_diagnostics(points, path):
    """Relate forces to the four contact partners tracked in the molecular tests."""
    diagnostics = []
    for (i, g), r in points.items():
        if r["status"] != "converged":
            continue
        f = np.asarray(r["forces_ev_per_A"])
        weights = np.sum(f**2, axis=1)
        j = r["max_force_index"]
        entry = {
            "index": i,
            "geometry": g,
            "max_force_index": j,
            "max_force_ev_per_A": r["max_force_ev_per_A"],
            "mobile_li_force_ev_per_A": float(np.linalg.norm(f[0])),
            "rms_force_ev_per_A": r["rms_force_ev_per_A"],
            "partner_fraction_of_squared_force": float(weights[PARTNERS].sum() / weights.sum()),
            "mobile_fraction_of_squared_force": float(weights[0] / weights.sum()),
        }
        if i == 3 and g == "input":
            a = path["input_images"][i]
            b = path["reference"]["saddle"]
            dr = np.asarray(b["positions_angstrom"]) - np.asarray(a["positions_angstrom"])
            # Each displacement is below half the shortest possible lattice shift.
            bound = np.linalg.svd(a["cell_angstrom"], compute_uv=False).min()
            require(np.linalg.norm(dr, axis=1).max() < bound / 2, "Check periodic images")
            indices = [0, *PARTNERS]
            entry["four_highest_force_indices"] = np.argsort(-weights)[:4].tolist()
            entry["sites"] = [
                {
                    "index": k,
                    "element": a["symbols"][k],
                    "force_ev_per_A": float(np.linalg.norm(f[k])),
                    "displacement_A": float(np.linalg.norm(dr[k])),
                    "force_displacement_cosine": float(
                        f[k] @ dr[k] / (np.linalg.norm(f[k]) * np.linalg.norm(dr[k]))
                    ),
                }
                for k in indices
            ]
        diagnostics.append(entry)
    return diagnostics


def summary(rows, path):
    canonical = path["input_images"][0]
    for i, key in KEYS.items():
        for image in (path["input_images"][i], path["reference"][key]):
            require(
                image["pbc"] == [True] * 3
                and image["cell_angstrom"] == canonical["cell_angstrom"]
                and image["symbols"] == canonical["symbols"],
                "Cell or site order mismatch",
            )
    require(
        [canonical["symbols"][k] for k in [0, *PARTNERS]] == ["Li", "Li", "Li", "F", "F"],
        "Contact identities mismatch",
    )
    profiles = []
    failed = 0
    for method, accuracy in PANEL:
        points = {(i, g): rows[method, accuracy, i, g] for i, g in product(KEYS, GEOMETRIES)}
        unresolved = [key for key, r in points.items() if r["status"] != "converged"]
        failed += len(unresolved)
        differences = []
        for endpoint in (0, 6):
            if any((i, g) in unresolved for i, g in product([3, endpoint], GEOMETRIES)):
                continue
            contrasts = {
                g: points[3, g]["energy_ev"] - points[endpoint, g]["energy_ev"] for g in GEOMETRIES
            }
            differences.append(
                {
                    "endpoint": endpoint,
                    "input_ev": contrasts["input"],
                    "relaxed_ev": contrasts["relaxed"],
                    "input_minus_relaxed_ev": contrasts["input"] - contrasts["relaxed"],
                }
            )
        profiles.append(
            {
                "method": method,
                "accuracy": accuracy,
                "unresolved": unresolved,
                "contrasts": differences,
                "forces": force_diagnostics(points, path),
            }
        )
    coarse, fine = profiles[:2]
    force_shifts = []
    for i, g in product(KEYS, GEOMETRIES):
        a, b = [
            np.asarray(rows["GFN1-xTB", level, i, g]["forces_ev_per_A"]) for level in (1.0, 0.1)
        ]
        force_shifts.append(float(np.linalg.norm(a - b, axis=1).max()))
    contrast_shifts = [
        abs(x[col] - y[col])
        for x, y in zip(coarse["contrasts"], fine["contrasts"], strict=True)
        for col in ("input_ev", "relaxed_ev", "input_minus_relaxed_ev")
    ]
    return {
        "path": path["path_id"],
        "converged": len(rows) - failed,
        "failed": failed,
        "profiles": profiles,
        "gfn1_sensitivity": {
            "max_force_vector_shift_ev_per_A": max(force_shifts),
            "max_contrast_shift_ev": max(contrast_shifts),
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inputs", type=Path, default=HERE.parent / "inputs.json")
    parser.add_argument("--results", type=Path, default=HERE / "results.json")
    parser.add_argument("--compare", type=Path, help="Compare a fresh set of single points")
    args = parser.parse_args()
    path = read(args.inputs)["path0"]
    rows = validate(read(args.results), path)
    result = summary(rows, path)
    if args.compare:
        other = validate(read(args.compare), path)
        energy_diffs = []
        force_diffs = []
        for key, r in rows.items():
            s = other[key]
            require(r["status"] == s["status"], f"SCF outcome differs {key}")
            if r["status"] == "failed":
                continue
            energy_diffs.append(abs(r["energy_ev"] - s["energy_ev"]))
            delta = np.asarray(r["forces_ev_per_A"]) - np.asarray(s["forces_ev_per_A"])
            force_diffs.append(float(np.linalg.norm(delta, axis=1).max()))
        result["fresh_comparison"] = {
            "max_energy_shift_ev": max(energy_diffs),
            "max_force_shift_ev_per_A": max(force_diffs),
        }
        require(
            max(energy_diffs) < 1e-4 and max(force_diffs) < 1e-3,
            "Fresh calculation exceeds the reproducibility tolerances",
        )
    result["replay_passed"] = True
    print(json.dumps(result, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
