"""Run all or one Rhizo experiment offline. Integrity and decision are separate."""

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
SECTIONS = ("pipeline", "coded", "spectral", "ionic", "nickel", "lithium", "gan")


def require(ok, why):
    if not ok:
        raise ValueError(why)


def finite(obj):
    if isinstance(obj, dict):
        for value in obj.values():
            finite(value)
    elif isinstance(obj, list):
        for item in obj:
            finite(item)
    elif isinstance(obj, float):
        require(math.isfinite(obj), "Nonfinite result")


def checksums(name, item):
    result = {}
    folder = HERE / name
    for path, digest in item["locks"].items():
        source = folder / path
        require(source.resolve().is_relative_to(folder), "Invalid protocol path")
        value = hashlib.sha256(source.read_bytes()).hexdigest()
        require(value == digest, "Changed design or ledger " + str(source.relative_to(HERE)))
        result[path] = value
    require("PROTOCOL.md" in result, "Missing design")
    return result


def run(name, *args):
    completed = subprocess.run(
        [sys.executable, "-B", "verify.py", *args],
        cwd=HERE / name,
        env=dict(
            os.environ,
            OMP_NUM_THREADS="1",
            OPENBLAS_NUM_THREADS="1",
            MKL_NUM_THREADS="1",
            BLIS_NUM_THREADS="1",
            PYTHONUTF8="1",
        ),
        stdout=subprocess.PIPE,
        text=True,
        encoding="utf-8",
    )
    if completed.returncode:
        print(completed.stdout[-1000:], file=sys.stderr)
        raise RuntimeError("Unsuccessful replay for " + name)
    result = json.loads(completed.stdout)
    finite(result)
    require(result.get("passed") is True, "Missing integrity result for " + name)
    return result


def evaluate(name, d):
    """Recompute the human-facing decisions from the measurements."""
    finite(d)
    require(d.get("passed") is True, "Missing verification")
    if name == "pipeline":
        timing = d["wall"]["sequential_dense"]
        cost = (
            timing["ratio"] >= 1.2
            and timing["wins"] >= 4
            and 5 * d["calls"]["packed"] <= 4 * d["calls"]["sequential"]
        )
        precise = (
            d["archived_max_relative"] <= 1e-7
            and d["archive_log_max"] <= 1e-6
            and d["force_max"] <= 1e-8
        )
        require(
            d["decision"]
            == dict(accuracy_met=precise, cost_met=cost, primary_met=cost and precise),
            "Pipeline decision mismatch",
        )
        return dict(
            **d["decision"],
            fresh_reference_agrees=d["fresh_full_max_relative"] <= 1e-7,
            exploratory_binary_within_estimate=d["binary_storage_max_relative"]
            <= d["binary_estimate"] + 1e-11,
        )
    if name == "coded":
        case = d["cases"]["Cu5"]
        accuracy = all(
            max(row["max_abs"], row["witness"]["least_squares_max"]) <= 1e-7
            for row in d["cases"].values()
        )
        saving = all(
            5 * case["calls"]["coded"] <= 4 * case["calls"][m] for m in ("direct", "graph")
        )
        timing = all(
            case["wall"][m]["wins"] >= 4 and case["wall"][m]["ratio"] >= 1.2
            for m in ("direct", "graph")
        )
        success = accuracy and saving and timing
        require(
            d["decision"] == dict(accuracy=accuracy, saving=saving, timing=timing, advance=success),
            "Local decision mismatch",
        )
        flip = d["flip"]["cases"]
        require(set(flip) == set(d["cases"]), "Missing decoder comparison")
        for key, row in flip.items():
            ref = d["cases"][key]
            require(
                row["walsh"] == ref["calls"]["coded"]
                and row["direct"] == ref["calls"]["direct"]
                and row["entries"] == ref["entries"],
                "Different targets in exploratory comparison",
            )
        return dict(
            primary_met=success,
            flip_fewer_calls_on_Cu5=flip["Cu5"]["flip"] < case["calls"]["coded"],
        )
    if name == "spectral":
        wall = d["timings"]["Cu8"]["wall"]
        success = wall["dense_over_orbit"] >= 1.2 and wall["orbit_wins"] >= 4
        require(d["cu8_timing_target_met"] is success, "Analysis decision mismatch")
        return dict(
            primary_met=success,
            small_cell_wins=sum(
                d["timings"][k]["wall"]["orbit_wins"] for k in ("Cu4", "Al4", "Ni4")
            ),
        )
    if name == "ionic":
        original = (
            d["max_abs_by_radius"]["15"] <= 1e-6
            and d["omitted_max"] > 1e-4
            and d["wrong_sign_max"] > 1e-6
            and max(d["complex_force_max"], d["translation_rewrap_max"]) <= 1e-8
        )
        revised = max(d["followup"].values()) <= 1e-8
        holdout = d["transfer"]
        check = (
            "radius" in holdout
            and holdout["bound"] < 1e-8 <= holdout["previous_bound"]
            and max(holdout["max_abs"].values()) <= 1e-8
            and holdout["residual_to_16"] <= holdout["bound"] + 1e-11
        )
        require(
            original is d["phase_test_met"]
            and revised is d["engine_match_met"]
            and check is holdout["transfer_met"],
            "Ionic decision mismatch",
        )
        return dict(primary_met=original, matched_kernel_met=revised, transfer_met=check)
    if name == "nickel":
        require(
            d["original_inputs_cross_checked"] and d["columns"] == 1800 and d["cases"] == 16,
            "Incomplete nickel evidence",
        )
        return dict(primary_met=None, study="diagnostic", physical_rate_validation="withheld")
    if name == "lithium":
        deltas = d["primary"]["augmented_minus"]
        require(
            set(deltas) == {"base", "bvse"} and d["primary"]["n_test"] == 76,
            "Incomplete comparison",
        )
        success = not d["discrepancies"] and all(
            row["observed_ev"] < 0 and row["ci_ev"][1] < 0 for row in deltas.values()
        )
        require(d["advance"] is success, "Lithium decision mismatch")
        return dict(primary_met=success, advance=success)
    if name == "gan":
        p, t, a = (d[k] for k in ("primary", "transfer", "artificial_springs"))
        for part, n in ((p, 116), (t, 128), (a, 8)):
            require(
                part["n"] == sum(part["routes"].values()) == sum(part["mirror"].values()) == n,
                "Incomplete GaN cohort",
            )
        near = d["near_mirror"]
        first, second = near["take"], near["take_either"]
        require(sum(first.values()) == sum(second.values()) == 64, "Missing mirror cases")
        e = d["engine"]
        require(
            (e["frames"], e["columns"], e["entries"], e["force_evaluations"])
            == (20, 15480, 18227520, 30980),
            "Incomplete force comparison",
        )
        engine = all(
            e["maxima"][k] < lim
            for k, lim in (("energy", 1e-7), ("force", 1e-8), ("curvature", 1e-5))
        )
        require(e["criteria_met"] is engine, "Inconsistent force checks")

        def correct(part):
            return (
                not any(
                    part[k]
                    for k in ("failed_sparse", "failed_adaptive", "wrong_inertia", "failed_reduced")
                )
                and not part["mirror"]["accepted_unsafe"]
                and max(part["worst_log"], part["worst_compliance"]) <= 1e-6
            )

        def fast(backend, method):
            def met(record):
                return record["ratio"] >= 1.2 and record["wins"] >= 4

            return all(
                met(d["clocks"][key + "_local"][backend]["wall"][method])
                for key in ("W360", "Z512")
            )

        numerical = (
            correct(p)
            and correct(a)
            and engine
            and max(d["complement_max"]) <= 1e-6
            and 28 <= d["local_reduced"] <= 56
            and d["compressed_refusals"] == 4
        )
        local = fast("original", "sparse")
        decision = dict(
            numerical=numerical,
            local_speed=local,
            primary_met=numerical and local,
            transfer_met=correct(t),
            alternate_backend_met=d["cholesky_failures"] == 0,
            new_mirror_met=not second["accepted_unsafe"]
            and second["accepted_safe"] > first["accepted_safe"],
        )
        require(d["decision"] == decision, "GaN decision mismatch")
        return dict(
            **decision,
            cholmod_local_speed=fast("cholesky", "cholmod"),
            mirror_over_local_only=d["ablation"]["mirror_speed_met"],
            near_singular_refusals=d["limit"]["summary"]["methods"]["stream"]["counts"].get(
                "refusal", 0
            ),
            screen_met=d["screen"]["screen_met"],
            screened_speed_met=d["cost"]["speed_met"],
            stationary_ratios_met=d["equilibrium"]["stream_met"],
            original_errors_in_stress_tests={
                case: len(d["screen"]["groups"][case]["methods"]["stream"]["failures"])
                for case in ("toy", "hidden", "rotated")
            },
        )
    raise ValueError("Unknown experiment")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--only", choices=SECTIONS)
    parser.add_argument(
        "--deep",
        action="store_true",
        help="Repeat large spectra, GaN routing, and high-precision stress tests",
    )
    args = parser.parse_args()
    if not __debug__ or os.getenv("PYTHONOPTIMIZE"):
        parser.error("Use unoptimized Python")
    ledger = json.loads((HERE / "ledger.json").read_text())
    require(set(ledger) == set(SECTIONS), "Experiment ledger mismatch")
    decisions = {}
    evidence = {}
    locks = {}
    for name in SECTIONS:
        if args.only and name != args.only:
            continue
        print("Replaying " + name, file=sys.stderr, flush=True)
        locks[name] = checksums(name, ledger[name])
        flags = []
        if name in ("spectral", "pipeline", "gan") and args.deep:
            flags = ["--deep"]
        if name == "nickel":
            flags = ["--baseline", "../../benchmarks/vacancy"]
        obs = run(name, *flags)
        if name == "coded":
            obs["flip"] = run("coded/flip")
        decisions[name] = evaluate(name, obs)
        if name == "pipeline":
            followup = run("pipeline/return", *flags)
            require(
                set(followup["cases"]) == {"Cu6", "Cu7"} and followup["direct_calls"] == 26808,
                "Incomplete direct comparison",
            )
            verdict = True
            for case in followup["cases"].values():
                accuracy = (
                    case["physical_checks"]
                    and case["max_force"] <= 1e-8
                    and case["max_raw"] <= 1e-5
                    and case["max_log"] <= 1e-6
                    and case["max_relative"] <= 1e-7
                )
                cost = (
                    5 * case["calls"][1] <= 4 * case["calls"][0]
                    and case["wall"]["ratio"] >= 1.2
                    and case["wall"]["wins"] >= 6
                )
                require(
                    case["decision"] == dict(accuracy=accuracy, cost=cost, met=accuracy and cost),
                    "Disagreement on direct comparison",
                )
                verdict = verdict and accuracy and cost
            require(followup["primary_met"] is verdict, "Transfer decision mismatch")
            decisions[name]["direct_followup_met"] = verdict
            decisions[name]["untimed_matching_met"] = followup["matching"]["met"]
            obs["direct_followup"] = followup
        evidence[name] = obs
    print(
        json.dumps(
            dict(
                schema="rhizo.experiments.v1",
                passed=True,
                decisions=decisions,
                locks=locks,
                evidence=evidence,
            ),
            indent=2,
            sort_keys=True,
            allow_nan=False,
        )
    )


if __name__ == "__main__":
    main()
