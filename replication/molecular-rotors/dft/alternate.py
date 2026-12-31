"""Compare the lower perpendicular release endpoint with the primary reference."""

import argparse
import json
from pathlib import Path

import numpy as np
from verify import HERE, KCAL_PER_HARTREE, read_energies, require


def aligned(folder):
    with np.load(folder / "structures.npz") as ref, np.load(folder / "releases.npz") as ends:
        z = ref["numbers"]
        x = ref["minimum"]
        key = min(
            ("perpendicular_plus", "perpendicular_minus"), key=lambda k: ends[k + "_energies"][-1]
        )
        # Reversing site order on ring 2 maps its ~141 degree torsion to ~-39.
        order = np.r_[np.arange(13), 13 + np.array([0, 5, 4, 3, 2, 1, 9, 8, 7, 6, 10, 12, 11])]
        require(np.array_equal(z[order], z), "atom order")
        y = ends[key + "_end"][order]
    carbons = z == 6
    a = x[carbons].mean(0)
    b = y[carbons].mean(0)
    # Best orthogonal fit on carbons. Mirror images have equal energy in vacuum.
    u, _, vt = np.linalg.svd((y[carbons] - b).T @ (x[carbons] - a))
    fit = (y - b) @ (u @ vt) + a
    rms = float(np.sqrt(np.mean(np.sum((x[carbons] - fit[carbons]) ** 2, axis=1))))
    require(rms < 0.05, "unexpected endpoint")
    return z, fit, rms


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--run", action="store_true")
    p.add_argument("--folder", type=Path, default=HERE.parent)
    p.add_argument("--records", type=Path, default=HERE / "records")
    args = p.parse_args()
    z, y, rms = aligned(args.folder)
    if args.run:
        from run import solve

        args.records.mkdir(parents=True, exist_ok=True)
        path = args.records / "alternate.npz"
        with path.open("xb") as f:
            np.savez_compressed(f, numbers=z, alternate=y)
        solve(path, "alternate", args.records)
    path = args.records / "alternate.npz"
    with np.load(path) as data:
        require(
            np.array_equal(z, data["numbers"])
            and np.allclose(data["alternate"], y, rtol=0, atol=1e-10),
            "endpoint fit",
        )
    energy = read_energies(path, args.records, "alternate")
    base = read_energies(args.folder / "structures.npz", args.records, "minimum")
    gap = (energy - base) * KCAL_PER_HARTREE
    print(
        json.dumps(
            {
                "carbon_rms_A": rms,
                "alternate_minus_reference_kcal": gap.tolist(),
                "grid_change_kcal": float(gap[1] - gap[0]),
            },
            indent=2,
            allow_nan=False,
        )
    )


if __name__ == "__main__":
    main()
