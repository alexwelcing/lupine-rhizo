"""Audit the saved evidence and exercise the derivative code without LAMMPS."""

import argparse
import hashlib
import json
from pathlib import Path

import numpy as np
from analytic import Model, hessian, table
from experiment import OTHER, WINDOWS, perturbation
from scipy.constants import atomic_mass, elementary_charge

HERE = Path(__file__).resolve().parent


def require(condition, message):
    if not condition:
        raise ValueError(message)


def integrity(root, manifest, expected):
    rows = (root / manifest).read_text().strip().splitlines()
    require(len(rows) == len(expected), "Manifest length")
    for row, expected_name in zip(rows, expected):
        digest, name = row.split()
        require(
            name == expected_name
            and hashlib.sha256((root / name).read_bytes()).hexdigest() == digest,
            f"Digest mismatch for {expected_name}",
        )


def manufactured():
    """An exact low-degree EAM, translated through a periodic boundary."""
    h = 0.01
    grid = h * np.arange(2001)
    x = np.array([[0.1, 0.2, 0.3], [10.07, 0.1, 0.4], [1.29, 1.8, 0.4], [0.3, 0.41, 2.51]])
    L = 12.0
    results = []
    for gauge in [0.0, 0.75]:
        # Add c rho to each embedding and remove 2 c f from each pair.
        m = Model.__new__(Model)
        m.rc = 5.0
        m.f = table(0.2 * grid**2, h, False)
        m.F = table(0.5 * grid**2 + gauge * grid, h, False)
        m.z = table((1 - 0.4 * gauge) * grid**3, h, False)
        a = m.evaluate(x, L)
        H = hessian(a)
        dr = x[:, None, :] - x[None, :, :]
        dr -= L * np.rint(dr / L)
        r2 = (dr**2).sum(axis=-1)
        rho = 0.2 * r2.sum(axis=1)
        expected_energy = r2.sum() / 2 + rho @ rho / 2
        np.testing.assert_allclose(a["energy"], expected_energy, atol=1.0e-11, rtol=0)

        # Differentiate the polynomial energy at every coordinate using complex steps.
        def gradient(z, dr=dr):
            d = dr.astype(complex) + (z - x)[:, None, :] - (z - x)[None, :, :]
            p = 0.2 * np.sum(d * d, axis=(1, 2))
            return np.sum(d * (2 + 0.4 * (p[:, None] + p[None, :]))[:, :, None], axis=1)

        np.testing.assert_allclose(-a["force"], gradient(x), atol=1.0e-10, rtol=0)
        ref = np.zeros_like(H)
        for i in range(x.size):
            z = x.astype(complex)
            z.flat[i] += 1.0e-20j
            ref[:, i] = gradient(z).imag.ravel() / 1.0e-20
        np.testing.assert_allclose(H, ref, atol=1.0e-8, rtol=0)
        delta = perturbation(m, a, 2.2)
        require(np.max(abs(a["r"] - 2.2) < 0.08), "Empty gauge control")
        np.testing.assert_allclose(delta, 0, atol=1.0e-8, rtol=0)
        results.append(H)
    np.testing.assert_allclose(*results, atol=1.0e-8, rtol=0)


def audit(root, baseline):
    integrity(HERE, "PROTOCOL.sha256", ["PROTOCOL.md"])
    integrity(HERE, "FOLLOWUP.sha256", ["FOLLOWUP.md"])
    integrity(root, "SHA256SUMS", ["observations.json", "records.npz"])
    integrity(HERE, "VOLUME.sha256", ["VOLUME.md"])
    manufactured()
    obs = json.loads((root / "observations.json").read_text())
    rows = obs["cases"]
    strains = ["_-10", "_-5", "", "_+5", "_+10"]
    cases = {m + s for m in ("Ni4", "Mendelev4") for s in strains} | {
        "Cu4",
        "Al4",
        "Ni5",
        "Ni6",
        "Ni4_swap",
        "Mendelev4_swap",
    }
    require(set(rows) == cases and obs["step"] == 2.0e-6, "Unexpected design")
    expected_names = set()
    maxerr = 0.0
    counts = 0
    cols = 0
    matched = {}
    with np.load(root / "records.npz", allow_pickle=False) as a:

        def get(label, shape):
            data = a[label]
            expected_names.add(label)
            require(data.shape == shape and np.isfinite(data).all(), label)
            return data

        for key, row in rows.items():
            n = {"Ni5": 5, "Ni6": 6}.get(key, 4)
            N = 4 * n**3 - 1
            d = row["model"]
            base = key.split("_")[0]
            nominal = rows[base]["model"]
            p = key.split("_")[1] if "_" in key else None
            if p == "swap":
                other = "Ni4" if base == "Mendelev4" else "Mendelev4"
                expected = rows[other]["model"]["a"]
            else:
                expected = nominal["a"] * (1 + int(p or 0) / 1000)
            require(row["n"] == n and d == dict(nominal, a=expected), key)
            if base == "Mendelev4":
                require(nominal == OTHER, "Secondary potential")
            if key in ("Ni5", "Ni6"):
                require(d == rows["Ni4"]["model"], "Size control")
            err_count = 3 * N if key == "Ni4" else 9
            for state in "xy":
                x = get(key + state + "_coords", (N, 3))
                if baseline and key in ("Cu4", "Al4", "Ni4"):
                    with np.load(baseline / f"states/{key}.npz") as z:
                        np.testing.assert_array_equal(x, z[state])
                errs = get(key + state + "_errors", (err_count,))
                stats = row[state]
                L = n * d["a"]
                i, j = np.triu_indices(N, k=1)
                dr = x[i] - x[j]
                r = np.linalg.norm(dr - L * np.rint(dr / L), axis=1)
                bonds = r[np.rint(2 * (r / d["a"]) ** 2) == 1]
                require(len(bonds) == stats["first_shell_count"], key + " shell")
                np.testing.assert_allclose(
                    np.sqrt(np.mean((bonds - d["a"] / np.sqrt(2)) ** 2)),
                    stats["first_shell_rms"],
                    rtol=1.0e-9,
                )
                require(
                    errs.min() >= 0
                    and errs.max() == stats["hessian_error"]
                    and errs.max() < 5.0e-5,
                    key + " columns",
                )
                require(
                    stats["energy_error"] < 1.0e-8
                    and stats["force_error"] < 1.0e-9
                    and stats["force_inf"] < 5.0e-5,
                    key + " stationary check",
                )
                maxerr = max(maxerr, float(errs.max()))
                cols += err_count
            np.testing.assert_allclose(
                row["barrier_ev"], row["y"]["energy_ev"] - row["x"]["energy_ev"], rtol=1.0e-12
            )
            names = {"raw"}
            if not p and n == 4:
                names |= {"smooth"} | {f"width{w}" for w in WINDOWS}
            require(set(row["variants"]) == names, key + " controls")
            for name, r in row["variants"].items():
                counts += 1
                # Independent SI conversion per positive mode. No cancellation by assumed mass count.
                log_frequency = []
                w = []
                for saddle, state in enumerate("xy"):
                    prefix = key + "_" + name + state
                    modes = get(prefix + "_w", (3 * N - 3,))
                    site = get(prefix + "_site", (N,))
                    require(
                        np.all(np.diff(modes) >= 0)
                        and sum(modes < 0) == saddle
                        and min(abs(modes)) > 1.0e-6,
                        prefix + " inertia",
                    )
                    np.testing.assert_allclose(
                        [modes[0], modes[-1]], [r[state]["lo"], r[state]["hi"]], rtol=1.0e-11
                    )
                    positive = modes[saddle:]
                    np.testing.assert_allclose(
                        [site.sum(), np.log(positive).sum() / 2], r[state]["log_root"], rtol=1.0e-11
                    )
                    hz = np.sqrt(
                        positive * elementary_charge * 1.0e20 / (d["mass"] * atomic_mass)
                    ) / (2 * np.pi)
                    log_frequency.append(np.log(hz * 1.0e-12).sum())
                    w.append(modes)
                np.testing.assert_allclose(
                    np.exp(log_frequency[0] - log_frequency[1]), r["thz"], rtol=1.0e-8, atol=0
                )
                if name == "raw":
                    deltas = np.log(w[0][1:] / w[1][1:]) / 2
                    logs = [float(block.sum()) for block in np.array_split(deltas, 3)]
                    extra = float(np.log(w[0][0]) / 2)
                    np.testing.assert_allclose(
                        sum(logs) + extra,
                        r["x"]["log_root"] - r["y"]["log_root"],
                        atol=1.0e-10,
                        rtol=0,
                    )
                    if key in ("Ni4", "Cu4", "Al4", "Mendelev4", "Ni5", "Ni6"):
                        matched[key] = {
                            "saddle_stiffer": int(sum(deltas < 0)),
                            "paired": len(deltas),
                            "tercile_log_contributions": logs,
                            "extra_minimum_log": extra,
                        }
            if key in ("Ni4", "Cu4", "Al4"):
                prior = row["stencil"]
                if baseline:
                    require(
                        prior == json.loads((baseline / "sensitivity.json").read_text())[key][0],
                        key + " reference",
                    )
                    require(
                        d == json.loads((baseline / "models.json").read_text())[key[:2]],
                        key + " model",
                    )
                raw = row["variants"]["raw"]
                require(
                    prior["step"] == 0.00025
                    and abs(prior["frequency_thz"] / raw["thz"] - 1) < 0.01,
                    key + " finite step",
                )
                for state in "xy":
                    require(
                        abs(prior[state]["log_positive"] / 2 - raw[state]["log_root"]) < 0.01,
                        key + " finite log",
                    )
        require(set(a.files) == expected_names, "Unexpected records")

    def nu(key, name="raw"):
        return rows[key]["variants"][name]["thz"]

    sweep = {m: [nu(m + s) for s in strains] for m in ["Ni4", "Mendelev4"]}
    shifts = {m: nu(m, "width0.04") / nu(m) for m in ("Ni4", "Mendelev4", "Al4", "Cu4")}
    return {
        "passed": True,
        "cases": len(rows),
        "spectrum_pairs": counts,
        "columns": cols,
        "max_column_error": maxerr,
        "original_inputs_cross_checked": bool(baseline),
        "rank_check": matched,
        "strain_sweep_thz": sweep,
        "width_0_04_ratio": shifts,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--data", type=Path, default=HERE / "data")
    parser.add_argument(
        "--baseline", type=Path, help="Also match archived coordinates, models and stencil results"
    )
    args = parser.parse_args()
    try:
        result = audit(args.data, args.baseline)
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        IndexError,
        AssertionError,
        ArithmeticError,
    ) as error:
        print(json.dumps({"passed": False, "error": str(error)}))
        raise SystemExit(1)
    print(json.dumps(result, indent=2, allow_nan=False))
