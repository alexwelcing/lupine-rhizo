"""Audit all records, replay small cells and exercise symmetry failure cases."""

import argparse
import json
from pathlib import Path
from statistics import median

import benchmark as bench
import ablation
import fast
import numpy as np
from scipy import linalg
from spectrum import all_modes, check, decompose, prefactor

BUNDLED = bench.HERE / "records"


def log_bound(gap, residual, unstable=None):
    """Exact-arithmetic perturbation bound evaluated in ordinary floating point."""
    check(0 <= residual < gap, "Unresolved gap")
    t = residual / gap
    value = t**2 / (2 * (1 - t))
    if unstable is not None:
        check(unstable >= gap, "Unstable eigenvalue")
        value += np.log1p(residual**2 / (unstable * (gap - residual + unstable)))
    return float(value)


def pair_bound(ref, norm):
    x, y = (ref["diagnostics"][k] for k in "xy")
    return 0.5 * (log_bound(x["nearest"], norm) + log_bound(y["nearest"], norm, -y["lowest"]))


def failure(fn, match):
    try:
        fn()
    except ValueError as exc:
        check(match in str(exc), f"Unexpected failure {exc}")
        return True
    raise ValueError(f"Missed failure {match}")


def controls(data):
    H, x, side, a, saddle = data[:5]
    displaced = x.copy()
    displaced[0, 0] += 0.001
    faulty = H.copy()
    faulty[0, 0] += 0.01
    checks = {
        "geometry": failure(
            lambda: fast.projected_blocks(H, displaced, side, a, saddle), "Broken symmetry"
        ),
        "commutation": failure(
            lambda: fast.projected_blocks(faulty, x, side, a, saddle), "Lost commutation"
        ),
        "stable_as_saddle": failure(
            lambda: fast.pivot(H, np.eye(1, len(H))[0]), "Unresolved determinant sign"
        ),
        "closed_gap": failure(lambda: log_bound(0.1, 0.1), "Unresolved gap"),
    }
    try:
        fast.pivot(np.diag([-2.0, -1.0, 2.0]), np.array([1.0, 0.0, 0.0]))
    except np.linalg.LinAlgError:
        checks["two_unstable"] = True
    else:
        raise ValueError("Second negative direction missed")

    # Deliberately mix two different characters just inside the acceptance region.
    _, bases, _ = decompose(H, x, side, a, saddle)
    u, v = (q[:, 0].toarray().ravel() for q in bases[:2])
    mixed = H + 3e-5 * (np.outer(u, v) + np.outer(v, u))
    _, _, measured = fast.projected_blocks(mixed, x, side, a, saddle)
    Q = np.column_stack([q.toarray() for q in bases])
    rotated = Q.T @ mixed @ Q
    cursor = 0
    for q in bases:
        end = cursor + q.shape[1]
        rotated[cursor:end, cursor:end] = 0
        cursor = end
    mismatch = abs(float(np.linalg.norm(rotated)) - measured)
    check(mismatch < 1e-12 and measured > 4e-5, "Off-block variance")
    checks["offblock_norm_difference"] = mismatch
    return checks


def perturbation_examples():
    """Two off-block couplings, once on a minimum and once on an index-one saddle."""
    E = np.zeros((4, 4))
    E[:2, 2:] = [[0.04, -0.02], [0.01, 0.03]]
    E += E.T
    out = []
    for first in [0.25, -0.25]:
        M = np.diag([first, 0.3, 0.2, 1.0])
        vals = np.linalg.eigvalsh(M + E)
        pos = int(first < 0)
        check(int((vals < 0).sum()) == pos, "Example inertia")
        diff = abs(float(np.log(vals[pos:]).sum() - np.log(np.diag(M)[pos:]).sum()))
        bound = log_bound(0.2, np.linalg.norm(E), 0.25 if pos else None)
        check(1e-6 < diff <= bound, "Example perturbation")
        out.append(dict(negative=pos, absolute_log_change=diff, bound=bound))
    return out


def replay(case):
    pair = bench.inputs(case)
    block_error = eig_error = log_error = 0.0
    logs = []
    bounds = []
    for data in pair:
        H, x, side, a, saddle = data[:5]
        eigs = all_modes(H, saddle)
        exact = float(np.log(eigs[int(saddle) :]).sum())
        logs.append(exact)
        blocks, _, norm = fast.projected_blocks(H, x, side, a, saddle)
        original, _, guard = decompose(H, x, side, a, saddle)
        check(norm - 1e-11 <= guard <= np.sqrt(3) * norm + 1e-11, "Commutator bound")
        spectra = []
        for b, ref in zip(blocks, original, strict=True):
            block_error = max(block_error, float(np.max(abs(b - ref))))
            spectra.append(linalg.eigvalsh(b))
        negative = [int((w < 0).sum()) for w in spectra]
        check(negative == [0, int(saddle)] + [0] * 6, "Projected inertia")
        merged = np.sort(np.concatenate(spectra))
        bounds.append(log_bound(min(abs(merged)), norm, -merged[0] if saddle else None))
        eig_error = max(eig_error, float(np.max(abs(merged - eigs))))
        for method in ("dense_iter", "orbit_iter"):
            result, _, _ = fast.evaluate(data, method)
            log_error = max(log_error, abs(result - exact))
    frequency = prefactor(*logs, pair[0][5])
    check(abs(frequency / bench.reference(case)["frequency_thz"] - 1) < 1e-7, "Replay prefactor")
    check(block_error < 1e-9 and eig_error < 1e-6 and log_error < 1e-6, "Replay accuracy")
    result = dict(
        block_max_abs=block_error,
        eigenvalue_max_abs=eig_error,
        log_max_abs=log_error,
        full_frequency_thz=frequency,
        log_prefactor_projection_bound=sum(bounds) / 2,
    )
    if case == "Cu4":
        result["controls"] = controls(pair[0])
    return result


def timings(rows, timer):
    vals = {m: [r[timer] for r in rows if r["method"] == m] for m in bench.METHODS}
    med = {m: median(v) for m, v in vals.items()}
    paired = [d / o for d, o in zip(vals["dense_iter"], vals["orbit_iter"], strict=True)]
    return dict(
        medians_s=med,
        dense_over_legacy=med["dense_iter"] / med["sectors"],
        dense_over_orbit=med["dense_iter"] / med["orbit_iter"],
        orbit_wins=sum(v > 1 for v in paired),
        paired_dense_over_orbit=paired,
    )


def records(directory, case, order):
    ref = bench.reference(case)
    for k in "xy":
        d = ref["diagnostics"][k]
        check(d["negative"] == [0, int(k == "y")] + [0] * 6, "Reference inertia")
        check(d["nearest"] > d["offblock_bound"] + 1e-5, "Reference stability")
    with np.load(bench.REFERENCE / f"responses/{case}-1000-x.npz", allow_pickle=False) as inp:
        mass = float(inp["mass"])
    rows = [json.loads(r) for r in (directory / f"{case}.jsonl").read_text().splitlines()]
    expected = [(i, method) for i, methods in enumerate(order) for method in methods]
    check([(r["round"], r["method"]) for r in rows] == expected, "Record order")
    for r in rows:
        bench.validate(r, ref)
        check(np.isfinite([r["cpu_s"], r["wall_s"]]).all(), "Invalid timer")
        check(
            abs(prefactor(*r["logs"], mass) / r["frequency_thz"] - 1) < 1e-12,
            "Reconstructed product",
        )
        if r["method"] == "dense_iter":
            check(r["discarded_norm"] == 0, "Unexpected dense projection")
        if r["method"] == "sectors":
            check(r["discarded_norm"] is None, "Unmeasured norm")
    relative = max(
        abs(r["frequency_thz"] / v["frequency_thz"] - 1) for v in ref["spectrum"] for r in rows
    )
    check(relative < 1e-7, "Full-spectrum product")
    diff = max(
        abs(v - ref["diagnostics"][k]["log_positive"])
        for r in rows
        for k, v in zip("xy", r["logs"], strict=True)
    )
    maximum = max(r["discarded_norm"] for r in rows if r["method"] == "orbit_iter")
    return dict(
        wall=timings(rows, "wall_s"),
        cpu=timings(rows, "cpu_s"),
        log_max_abs_vs_archived_blocks=diff,
        frequency_max_rel_vs_full=relative,
        eigen_residual_max=max(r["eigen_residual"] or 0 for r in rows),
        discarded_norm_max=maximum,
        log_prefactor_projection_bound=pair_bound(ref, maximum),
    )


def verify(directory, deep):
    setup = json.loads((directory / "setup.json").read_text())
    check(setup["inputs_sha256"] == bench.provenance(), "Source or input changed")
    recorded = (bench.HERE / "PROTOCOL.sha256").read_text().split()
    check(recorded == [bench.checksum(bench.HERE / "PROTOCOL.md"), "PROTOCOL.md"], "Protocol")
    check(setup["seed"] == bench.SEED and setup["threads_requested"] == 1, "Seed or thread count")
    secondary = directory / "ablation.jsonl"
    if secondary.exists():
        hashes = (bench.HERE / "ABLATION.sha256").read_text().splitlines()
        check(
            hashes
            == [
                f"{bench.checksum(bench.HERE / name)}  {name}"
                for name in ("ABLATION.md", "ablation.py")
            ],
            "Ablation plan or code",
        )
    if directory.resolve() == BUNDLED.resolve():
        check(secondary.exists(), "Missing secondary comparison")
        check(setup["affinity_count"] == 1, "Affinity")
        manifest = json.loads((bench.HERE / "records.sha256.json").read_text())
        check(
            manifest == {p.name: bench.checksum(p) for p in directory.iterdir()},
            "Bundled records changed",
        )
        stored_replay = json.loads((directory / "replay.json").read_text())
        check(set(stored_replay) == set(bench.CASES), "Stored replay cases")
        for case, row in stored_replay.items():
            check(
                0 <= row["block_max_abs"] < 1e-9 and 0 <= row["eigenvalue_max_abs"] < 1e-6,
                "Stored matrices",
            )
            check(0 <= row["log_max_abs"] < 1e-6, "Stored log sums")
            check(
                abs(row["full_frequency_thz"] / bench.reference(case)["frequency_thz"] - 1) < 1e-7,
                "Stored product",
            )
    results = {case: records(directory, case, order) for case, order in bench.orders().items()}
    primary = results["Cu8"]["wall"]
    threshold = primary["dense_over_orbit"] >= 1.20 and primary["orbit_wins"] >= 4
    cases = bench.CASES if deep else bench.CASES[:3]
    return dict(
        passed=True,
        affinity_count=setup["affinity_count"],
        cu8_timing_target_met=threshold,
        timings=results,
        replay={case: replay(case) for case in cases},
        perturbation_examples=perturbation_examples(),
        exploratory_ablation=ablation.audit(secondary) if secondary.exists() else None,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--records", type=Path, default=BUNDLED)
    parser.add_argument(
        "--deep", action="store_true", help="Also recompute all larger dense eigenspectra"
    )
    args = parser.parse_args()
    try:
        print(json.dumps(verify(args.records, args.deep), allow_nan=False, indent=2))
    except Exception as exc:
        print(json.dumps(dict(passed=False, error=f"{type(exc).__name__} {exc}")))
        raise SystemExit(1)
