"""Read-only replay of the three fixed-geometry PBE records. Requires NumPy."""

import argparse
import hashlib
import json
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
POSES = ("minimum", "planar", "perpendicular")
KCAL_PER_HARTREE = 627.509474
BOHR_ANGSTROM = 0.52917721092  # PySCF 2.15.1
PUBLISHED = {"planar": 1.6, "perpendicular": 2.6}
GRID_THRESHOLD = 0.05
METHOD = {
    "model": "RKS",
    "xc": "PBE",
    "basis": "6-311g**",
    "cart": False,
    "auxbasis": "def2-universal-jfit",
    "charge": 0,
    "spin": 0,
    "symmetry": False,
    "conv_tol": 1e-9,
    "conv_tol_grad": 1e-5,
    "small_rho_cutoff": 0.0,
    "max_cycle": 100,
}


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def read_pose(path, pose):
    with np.load(path, allow_pickle=False) as data:
        numbers = data["numbers"]
        xyz = np.asarray(data[pose], dtype="<f8")
    require(
        numbers.shape == (26,)
        and np.issubdtype(numbers.dtype, np.integer)
        and sorted(numbers) == [1] * 12 + [6] * 12 + [7] * 2,
        "expected C12H12N2",
    )
    require(xyz.shape == (26, 3) and np.isfinite(xyz).all(), f"{pose} coordinates")
    z = np.asarray(numbers, dtype="<i8")
    digest = hashlib.sha256(z.tobytes() + xyz.tobytes()).hexdigest()
    return z, xyz, digest


def read_energies(path, records, pose):
    z, xyz, fingerprint = read_pose(path, pose)
    row = json.loads((records / f"{pose}.json").read_text())
    require(row["pose"] == pose and row["geometry_sha256"] == fingerprint, f"{pose} input")
    require(row["method"] == METHOD and row["bohr_angstrom"] == BOHR_ANGSTROM, f"{pose} method")
    require(
        (row["nao"], row["naux"], row["nelectrons"]) == (324, 818, int(z.sum())),
        f"{pose} orbital, fit or electron counts",
    )
    i, j = np.triu_indices(len(z), k=1)
    r = np.linalg.norm(xyz[i] - xyz[j], axis=1)
    require(np.all(r > 0), f"{pose} duplicate coordinates")
    nuclear = BOHR_ANGSTROM * np.sum(z[i] * z[j] / r)
    coarse, fine = row["runs"]
    require(0 < coarse["npts"] < fine["npts"], f"{pose} grid order")
    energies = []
    for level, step in enumerate((coarse, fine), start=1):
        label = f"{pose} grid {level}"
        require(
            step["level"] == level
            and step["converged"] is True
            and 0 < step["cycles"] <= METHOD["max_cycle"],
            f"{label} convergence",
        )
        last = step["last_regular_cycle"]
        require(
            abs(last["energy_change_hartree"]) < METHOD["conv_tol"]
            and 0 <= last["orbital_gradient_norm"] < METHOD["conv_tol_grad"],
            f"{label} convergence criteria",
        )
        require(abs(step["trace_dm_s"] - z.sum()) < 1e-7, f"{label} electron trace")
        parts = step["components_hartree"]
        require(abs(parts["nuc"] - nuclear) < 1e-8, f"{label} nuclear repulsion")
        total = step["total_hartree"]
        require(
            abs(sum(parts[k] for k in ("nuc", "e1", "coul", "exc")) - total) < 1e-9,
            f"{label} total energy",
        )
        energies.append(total)
    return np.array(energies)


def replay(path, records, compare=None):
    energies = {p: read_energies(path, records, p) for p in POSES}
    values = {}
    for pose, published in PUBLISHED.items():
        coarse, fine = (energies[pose] - energies["minimum"]) * KCAL_PER_HARTREE
        values[pose] = {
            "grid_1": float(coarse),
            "grid_2": float(fine),
            "grid_2_minus_grid_1": float(fine - coarse),
            "published_rounded": published,
            "grid_2_minus_published": float(fine - published),
            "within_grid_threshold": bool(abs(fine - coarse) < GRID_THRESHOLD),
        }
    result = {
        "passed": True,
        "verified_scf_records": 6,
        "reference_pose": "minimum",
        "unit": "kcal/mol",
        "fixed_geometry_differences": values,
        "grid_threshold": GRID_THRESHOLD,
        "grid_met": all(v["within_grid_threshold"] for v in values.values()),
    }
    if compare is not None:
        delta = max(
            float(np.max(np.abs(energies[p] - read_energies(path, compare, p)))) for p in POSES
        )
        require(delta <= 1e-7, f"max total-energy discrepancy {delta:.3g} hartree")
        result["max_total_energy_discrepancy_hartree"] = delta
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path, default=HERE.parent / "structures.npz")
    parser.add_argument("--records", type=Path, default=HERE / "records")
    parser.add_argument(
        "--compare", type=Path, help="also compare against another records directory"
    )
    args = parser.parse_args()
    try:
        result = replay(args.input, args.records, args.compare)
    except (OSError, ValueError, KeyError, TypeError) as err:
        print(json.dumps({"passed": False, "reason": str(err)}))
        raise SystemExit(1) from err
    print(json.dumps(result, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
