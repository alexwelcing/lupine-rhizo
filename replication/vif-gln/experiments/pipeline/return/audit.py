"""Audit copper force transport and harmonic products without using the timed implementation."""

import json
import math
from argparse import ArgumentParser
from itertools import permutations, product
from pathlib import Path

import numpy as np
from scipy import linalg


def require(ok, message):
    if not ok:
        raise ValueError(message)


def peak(x):
    return float(np.max(np.abs(x), initial=0))


def actions(x, side, a, saddle):
    """Enumerate signed coordinate isometries preserving the vacancy or hop line."""
    origin = np.asarray([a / 4, a / 4, 0]) if saddle else np.zeros(3)
    # Keys only propose correspondences. Check actual distances in the unrounded box.
    scale = 10**8
    q = np.rint((x - origin) * (scale / side)).astype(np.int64) % scale
    lookup = {tuple(row): i for i, row in enumerate(q)}
    require(len(lookup) == len(x), "Coincident coordinates")
    direction = np.array([1, 1, 0])
    for axes in permutations(range(3)):
        R = np.eye(3, dtype=int)[:, axes]
        for signs in product((1, -1), repeat=3):
            # A row vector transforms on the right. The signs refer to output axes.
            M = R * signs
            if saddle and abs((direction @ M) @ direction) != 2:
                continue
            sites = np.array([lookup.get(tuple(row), -1) for row in (q @ M) % scale])
            require(
                np.min(sites) >= 0 and len(np.unique(sites)) == len(x),
                "Broken site symmetry",
            )
            dx = (x - origin) @ M + origin - x[sites]
            dx -= side * np.rint(dx / side)
            require(np.max(np.linalg.norm(dx, axis=1)) < 1e-8, "Broken coordinate symmetry")
            axis = np.argmax(abs(M), axis=1)
            idx = (3 * sites[:, None] + axis).ravel()
            sign = np.tile(M.sum(axis=1), len(x))
            yield idx, sign


def expand(x, rows, saddle, side, a=3.615, step=0.001):
    """Reconstruct each signed displacement by averaging all available transports."""
    d = x.size
    require(x.ndim == 2 and x.shape[1] == 3 and np.isfinite(x).all(), "Bad coordinates")
    require(side > 0 and step > 0 and a > 0, "Geometry and displacement")
    indices, signs = map(np.stack, zip(*actions(x, side, a, saddle), strict=True))
    require(len(indices) == (8 if saddle else 48), "Unexpected group size")
    # Signed Cartesian index = 2*coordinate + (0 for plus, 1 for minus).
    orbit = np.stack([2 * indices + (signs < 0), 2 * indices + (signs > 0)], axis=-1).reshape(
        len(indices), -1
    )
    seeds = np.flatnonzero(orbit.min(axis=0) == np.arange(2 * d))
    images = orbit[:, seeds]
    multiplicity = np.bincount(images.ravel(), minlength=2 * d)
    require(multiplicity.min() > 0, "Missing signed probe")
    require(
        rows.shape == (len(seeds), d) and np.isfinite(rows).all(),
        "Invalid force records",
    )
    raw = np.zeros((d, d))
    for perm, sign, image in zip(indices, signs, images, strict=True):
        transported = np.empty_like(rows, dtype=float)
        transported[:, perm] = rows * sign
        transported /= multiplicity[image, None]
        # A seed and its opposite may be distinct members of the stored list.
        for parity in (0, 1):
            mask = (image % 2) == parity
            raw[image[mask] // 2] += (2 * parity - 1) * transported[mask]
    return raw.T / (2 * step)


def contrasts(H):
    """Apply orthonormal Helmert site contrasts to the rows, leaving axes distinct."""
    n = H.shape[0] // 3
    rows = H.reshape(n, 3, -1)
    i = np.arange(1, n, dtype=float)[:, None, None]
    z = np.cumsum(rows[:-1], axis=0)
    z -= i * rows[1:]
    z /= np.sqrt(i * (i + 1))
    return z.reshape(3 * (n - 1), -1)


def spectrum(H, saddle, mass=63.546, save_values=None):
    """Full nontranslation eigenspectrum of a monoatomic Cartesian stiffness."""
    require(
        H.ndim == 2 and H.shape[0] == H.shape[1] >= 6 and H.shape[0] % 3 == 0,
        "Cartesian shape",
    )
    require(
        H.dtype.kind == "f" and H.dtype.itemsize == 8 and np.isfinite(H).all(),
        "Expected finite binary64",
    )
    require(math.isfinite(mass) and mass > 0, "Invalid atomic mass")
    asymmetry = peak(H - H.T)
    A = (H + H.T) * 0.5
    acoustic = peak(A.reshape(-1, H.shape[0] // 3, 3).sum(axis=1))
    # Compute Q A Q^T on the nontranslation subspace, dimension 3N−3.
    K = contrasts(contrasts(A).T)
    projected = (K + K.T) * 0.5
    require(np.isfinite(projected).all(), "Bad projected stiffness")
    vals = linalg.eigvalsh(projected, driver="evr", overwrite_a=True, check_finite=False)
    if save_values is not None:
        save_values[:] = vals
    negative = int(np.count_nonzero(vals < 0))
    positive = int(np.count_nonzero(vals > 0))
    gap = float(np.min(abs(vals)))
    require(negative == int(saddle) and gap > 1e-8, "Unexpected inertia or unresolved mode")
    # Frequencies in cycles per picosecond for Cu. Use the study's atomic mass
    # unit to separate a change of numerical constants from a solver error.
    omega = math.sqrt(1.602176634e-19 / (1e-20 * mass * 1.66053906660e-27))
    frequencies = np.sqrt(vals[vals > 0]) * (omega / (math.tau * 1e12))
    return {
        "log_positive": math.fsum(map(math.log, vals[vals > 0])),
        "positive": positive,
        "negative": negative,
        "gap": gap,
        "lowest": float(vals[0]),
        "log_frequency_thz": math.fsum(map(math.log, frequencies)),
        "asymmetry": asymmetry,
        "acoustic": acoustic,
    }


def prefactor(x, y):
    """Ratio of all positive cycle-frequency products for a single saddle."""
    require(
        x["negative"] == 0 and y["negative"] == 1 and x["positive"] == y["positive"] + 1,
        "Invalid pair",
    )
    return math.exp(x["log_frequency_thz"] - y["log_frequency_thz"])


def compare(source, reference):
    return {
        "relative": abs(source["frequency_thz"] / reference["frequency_thz"] - 1),
        "max_log_abs": max(
            abs(source[k]["log_positive"] - reference[k]["log_positive"]) for k in "xy"
        ),
    }


def audit(pipeline, direct=None):
    """Compare original Cu6 probes, their archive and optionally a fresh direct stencil."""
    folder = pipeline / "data"
    source = pipeline.parents[1] / "benchmarks/vacancy"
    original = json.loads((source / "timings/Cu6-1000.json").read_text())
    prior = json.loads((folder / "storage.json").read_text())
    archive = {"frequency_thz": original["frequency_thz"], **original["diagnostics"]}
    names = ("archive", "sequential", "packed")
    ref = "direct" if direct is not None else "sequential"
    records = {k: {} for k in {*names, ref}}
    differences = {}
    for key in "xy":
        saddle = key == "y"
        with np.load(source / "responses" / f"Cu6-1000-{key}.npz", allow_pickle=False) as old:
            xyz = old["xyz"]
            require(
                str(old["state"]) == key and str(old["element"]) == "Cu" and xyz.shape == (863, 3),
                "Bad state",
            )
            require(
                float(old["mass"]) == 63.546 and float(old["step"]) == 0.001,
                "Wrong mass or step",
            )
            require(
                float(old["a"]) == 3.615 and abs(float(old["side"]) - 6 * 3.615) < 1e-12,
                "Wrong cell",
            )
            rows = {"archive": old["delta"] / 1e11}
        with np.load(source / "states/Cu6.npz", allow_pickle=False) as states:
            require(np.array_equal(xyz, states[key]), "Inconsistent geometry")
        for name in ("sequential", "packed"):
            with np.load(folder / (name + ".npz"), allow_pickle=False) as z:
                rows[name] = z[key]
        H = {name: expand(xyz, raw, saddle, 6 * 3.615) for name, raw in rows.items()}
        if direct is not None:
            with np.load(direct, allow_pickle=False) as fresh:
                H[ref] = fresh[key]
            require(H[ref].shape == (2589, 2589), "Bad Cu6 direct shape")
        for name, A in H.items():
            records[name][key] = spectrum(A, saddle)
        differences[key] = {name: peak(A - H[ref]) for name, A in H.items()}
    for r in records.values():
        r["frequency_thz"] = prefactor(r["x"], r["y"])
    original_check = compare(records["archive"], archive)
    checks = {"archive": original_check}
    for name in ("sequential", "packed"):
        pred = prior["cases"][name]["source"]
        checks[name] = compare(
            records[name],
            {
                "frequency_thz": pred["frequency_thz"],
                "x": {"log_positive": pred["logs"][0]},
                "y": {"log_positive": pred["logs"][1]},
            },
        )
    require(
        all(m["relative"] < 1e-9 and m["max_log_abs"] < 1e-9 for m in checks.values()),
        "Cannot recover the saved product or logs",
    )
    return {
        "passed": True,
        "source": ref,
        "states": records,
        "vs_saved": checks,
        "vs_source": {name: compare(r, records[ref]) for name, r in records.items()},
        "vs_archived": {name: compare(r, archive) for name, r in records.items()},
        "raw_hessian_max_abs": differences,
    }


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--pipeline", type=Path, default=Path(__file__).resolve().parent.parent)
    parser.add_argument("--direct", type=Path, help="Optional Cu6 NPZ of raw full x and y Hessians")
    opt = parser.parse_args()
    print(
        json.dumps(
            audit(opt.pipeline.resolve(), opt.direct),
            allow_nan=False,
            indent=2,
            sort_keys=True,
        )
    )
