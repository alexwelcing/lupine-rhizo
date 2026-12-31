"""Run the vacancy benchmark from archived forces using only NumPy and SciPy."""

import argparse
import hashlib
import json
from pathlib import Path
import numpy as np
import downhill
from pack import packing
from transfer import validate
from phonopy_counts import digest, from_actions, CASES
from spectrum import check, hessian, diagnostics, evaluate, prefactor
from symmetry import actions, plan
from witness import replay
from timings import CASES as SERIES, METHODS
from response.verify import run as response

HERE = Path(__file__).resolve().parent
RC = {"Cu": 5.506786, "Al": 6.287210, "Ni": 5.804750}


def read(file):
    return json.loads((HERE / file).read_text())


def states():
    results = {}
    dirs = HERE / "states"
    for file in sorted(dirs.glob("*.json")):
        r = read(file)
        x, y, k = r["x"], r["y"], r["atoms"]
        check(file.stem == r["symbol"] + str(r["n"]) and k == 4 * r["n"] ** 3 - 1, "Size")
        check(max(x["force_max"], y["force_max"]) < 5e-5, "Stationarity")
        ef = x["energy_ev"] - r["cohesive_ev"] * k
        em = y["energy_ev"] - x["energy_ev"]
        check(abs(ef - r["formation_ev"]) < 1e-9 and abs(em - r["migration_ev"]) < 1e-9, "Energy")
        results[file.stem] = dict(formation_ev=ef, migration_ev=em)
    for name, value in [("Cu12", 1.272), ("Al12", 0.675), ("Ni12", 1.600), ("Cu8", 1.272)]:
        check(abs(results[name]["formation_ev"] - value) < 0.0005, f"NIST or MIT {name}")
    check(abs(results["Cu8"]["migration_ev"] - 0.689) < 0.0005, "MIT barrier")
    path = read("band.json")
    check(set(path) == {"Cu8", "Cu4", "Ni4", "Al4"}, "Band coverage")
    for name, v in path.items():
        e = v["relative_ev"]
        err = abs(max(e) - min(e) - results[name]["migration_ev"])
        check(
            v["converged"]
            and len(e) == 7
            and abs(e[0] - e[-1]) < 1e-7
            and e.index(max(e)) == 3
            and v["band_force"] < 0.0005
            and v["raw_peak_force"] < 0.0005
            and err < 1e-6
            and v["max_site_shift_A"] < 0.001,
            "Climbing image",
        )
        results[name]["band_error_ev"] = err
    trial = read("downhill.json")
    for name in CASES:
        downhill.check_case(trial["cases"][name])
        downhill.check_case(trial["initial_trial"]["cases"][name], require_stop=False)
        v = trial["cases"][name]
        check(
            abs(v["saddle_ev"] - v["minimum_ev"] - results[name]["migration_ev"]) < 1e-7, "Branches"
        )
    return results


def probes():
    recorded = read("phonopy_counts.json")
    seeds = read("seeds.json")
    out = {}
    for name in (*CASES, "Al8", "Ni8"):
        rec = read(f"states/{name}.json")
        n, a = rec["n"], rec["a"]
        reduced = diag = 0
        for key, label in [("x", "minimum"), ("y", "saddle")]:
            with np.load(HERE / f"states/{name}.npz", allow_pickle=False) as f:
                x = f[key]
            ops = actions(x, n * a, a, key == "y")
            planned = plan(ops)[0]
            lower = from_actions(ops)
            if name in CASES:
                r = recorded["cases"][name][label]
                check(digest(x, n * a, rec["symbol"]) == r["geometry_sha256"], "Phonopy input")
                check(
                    len(planned) == r["cartesian_auto"]
                    and len(ops[0]) == r["operations"]
                    and lower["site_lower_bound"] == r["diagonal_auto"]
                    and lower["fixed_dimensions"] == r["fixed_dimensions"],
                    "Phonopy reduction",
                )
            reduced += len(planned)
            diag += lower["site_lower_bound"]
            cutoff = RC[rec["symbol"]]
            if n == 8:
                validate(x, n * a, a, key, seeds[key])
                check(
                    abs(np.linalg.norm(np.array(seeds[key])[:, 1:], axis=1) - 0.001).max() < 1e-12,
                    "Probe size",
                )
                batches = list(packing(x, ops, n * a, seeds[key], cutoff))
                check(len(batches) == (len(seeds[key]) + 1) // 2, "Packing count")
                check(n * a / np.sqrt(2) < 4 * (cutoff + 0.001), "No triples")
            else:
                check(n * a * np.sqrt(3) / 2 < 4 * (cutoff + 0.001), "Small box exclusion")
        out[name] = dict(cartesian_auto=reduced, diagonal_auto=diag)
    xyz = np.load(HERE / "states/Cu4.npz")["y"]
    xyz[15, 1] += 0.001
    try:
        actions(xyz, 4 * 3.615, 3.615, True)
    except ValueError:
        pass
    else:
        raise ValueError("Broken symmetry should be rejected")
    return out


def performance(file):
    records = read(file)
    paired = sum(v["paired_calls"] for v in records.values())
    single = sum(v["single_calls"] for v in records.values())
    goal = (2088, 1046) if file == "cartesian.json" else (1970, 987)
    check((single, paired) == goal and set(records) == {"x", "y"}, "Counts")
    err = max(max(r["errors"]) for r in records.values())
    check(
        err < 1e-8
        and all(
            r["outside_max"] < 1e-8 and r["min_separation_A"] > r["required_A"]
            for r in records.values()
        ),
        "Responses",
    )

    def totals(label):
        t = np.array([r["seconds"][label] for r in records.values()])
        check(np.all(t > 0) and t.shape == (2, 3 if file == "diagonal.json" else 1), "Clock")
        return t.sum(axis=0)

    old, new = totals("individual"), totals("paired")
    return dict(
        single=single,
        paired=paired,
        fraction_saved=1 - paired / single,
        max_abs_error=err,
        single_seconds=old.tolist(),
        paired_seconds=new.tolist(),
        median_ratio=float(np.median(old) / np.median(new)),
    )


def spectra(deep):
    output = {}
    for case in SERIES:
        result = read(f"timings/{case}.json")
        target = result["frequency_thz"]
        observed = read(f"responses/{case}.json")
        logs = []
        replayed = deep or case.startswith(("Cu4", "Ni4", "Al4"))
        for k in "xy":
            control = observed[k]
            check(
                control["max_column_error"] < 2e-6 and control["raw_asymmetry"] < 0.001,
                "Direct stencil comparison",
            )
            diag = result["diagnostics"][k]
            check(
                sum(diag["negative"]) == int(k == "y")
                and diag["nearest"] > diag["offblock_bound"] + 1e-5,
                "Mode count",
            )
            name = case.split("-")[0]
            mass = read(f"states/{name}.json")["mass"]
            path = HERE / f"responses/{case}-{k}.npz"
            with np.load(path, allow_pickle=False) as z, np.load(HERE / f"states/{name}.npz") as f:
                check(
                    np.array_equal(z["xyz"], f[k])
                    and str(z["state"]) == k
                    and z["mass"] == mass
                    and int(round(float(z["step"]) * 1e6)) == int(case.split("-")[1])
                    and control["full_calls"] == 2 * f[k].size
                    and control["orbit_calls"] == len(z["delta"]),
                    "Matrix provenance",
                )
            if replayed:
                data = hessian(path)
                fresh = diagnostics(data)
                check(abs(fresh["log_positive"] - diag["log_positive"]) < 1e-6, "Sector spectrum")
                check(abs(evaluate(data, "sectors") - fresh["log_positive"]) < 1e-6, "Sector pivot")
                if name.endswith("4"):
                    check(
                        abs(evaluate(data, "spectrum") - fresh["log_positive"]) < 1e-6,
                        "Full spectrum",
                    )
                del data
            logs.append(diag["log_positive"])
        check(abs(prefactor(*logs, mass) / target - 1) < 1e-7, "Frequency")
        medians = {}
        for method in METHODS:
            trials = result[method]
            check(
                len(trials) == 3
                and all(
                    abs(v["frequency_thz"] / target - 1) < 1e-7 and v["seconds"] > 0 for v in trials
                ),
                "Reference disagreement",
            )
            medians[method] = float(np.median([t["seconds"] for t in trials]))
        output[case] = dict(thz=target, median_s=medians, rebuilt=replayed)
    spread = {}
    for case, sweep in read("sensitivity.json").items():
        vals = []
        mass = read(f"states/{case}.json")["mass"]
        check(
            [r["step"] for r in sweep] == [0.00025, 0.0005, 0.001, 0.002, 0.005, 0.01],
            "Displacements",
        )
        for row in sweep:
            v = prefactor(row["x"]["log_positive"], row["y"]["log_positive"], mass)
            check(abs(v / row["frequency_thz"] - 1) < 1e-8, "Step sweep")
            vals.append(v)
        check(
            abs(vals[2] / output[case + "-1000"]["thz"] - 1) < 1e-6,
            "Unrounded and rounded stencils",
        )
        spread[case] = max(vals) / min(vals)
    check(spread["Ni4"] > 100 and spread["Cu4"] < 1.001, "Step warning")
    return output, spread


def run(deep=False):
    check(
        hashlib.sha256((HERE / "PROTOCOL.md").read_bytes()).hexdigest()
        == (HERE / "PROTOCOL.sha256").read_text().split()[0],
        "Protocol",
    )
    evidence = {k: replay(HERE / "states", k, HERE / f"witness/{k}.npz") for k in "xy"}
    stats = {
        k: performance(f)
        for k, f in [
            ("Cu", "diagonal.json"),
            ("Al", "Al8.json"),
            ("Ni", "Ni8.json"),
            ("Cu_cartesian", "cartesian.json"),
        ]
    }
    values, spread = spectra(deep)
    return dict(
        passed=True,
        states=states(),
        counts=probes(),
        witness=evidence,
        force_test=stats,
        curvature=values,
        step_factor=spread,
        stress=response(),
    )


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--deep", action="store_true")
    print(json.dumps(run(cli.parse_args().deep), indent=2, allow_nan=False))
