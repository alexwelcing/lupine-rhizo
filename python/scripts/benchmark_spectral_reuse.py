"""Offline, paired spectral counts benchmark. Run from python/ with

    python -B scripts/benchmark_spectral_reuse.py --runs 4 > costs.json
    python -B scripts/benchmark_spectral_reuse.py --resources > resources.json

A trial owns a new engine. Its outer clock covers source loading, any operator
construction, planning, learning, guard failures, recovery and returning counts.
Imports, archive verification, query specification, independent oracles, comparison
and JSON formatting are outside. File and library caches are warm.
"""

import argparse
import importlib.util
import json
import os
import sys
from hashlib import sha256
from pathlib import Path
from statistics import median
from time import perf_counter
from typing import NamedTuple

PYTHON = Path(__file__).resolve().parents[1]
ARCHIVE = PYTHON.parent / "replication" / "vif-gln"
MANIFEST = "e21d13da0336e3581bf6cb8eaada815d93d1ed3dd1ab2f400a4400a4b046bd26"
POLICIES = ("raw", "direct", "reuse", "auto")
SEED = 32120261230
GRID_GUARD = 1e-5
BASELINE = "3f2cd6fe909addecfad5aa72f14cf67d9fd51d0f"
BASELINE_HASH = "918db402672a1f9fd48725e0af340f575a836e7a88dd13328673e80df6dcb42c"


def load_baseline(folder):
    """Load the frozen engine under a separate package name outside the clock."""
    modules = ("__init__", "cost", "engine", "operator", "partition", "raw")
    contents = b"".join((folder / (m + ".py")).read_bytes() for m in modules)
    if sha256(contents).hexdigest() != BASELINE_HASH:
        raise ValueError(f"Expected the unmodified reuse package at {BASELINE}")
    spec = importlib.util.spec_from_file_location("_prior_reuse", folder / "__init__.py")
    package = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = package
    spec.loader.exec_module(package)


def verify_archive():
    manifest = (ARCHIVE / "SHA256SUMS").read_bytes()
    if sha256(manifest).hexdigest() != MANIFEST:
        raise ValueError("Unexpected VIF/GLN manifest")
    for line in manifest.decode().splitlines():
        digest, name = line.split(maxsplit=1)
        if sha256((ARCHIVE / name).read_bytes()).hexdigest() != digest:
            raise ValueError(f"Changed archive file {name}")


# Configure native libraries before NumPy loads. Keep the archive read-only.
for variable in (
    "BLIS_NUM_THREADS",
    "OPENBLAS_NUM_THREADS",
    "MKL_NUM_THREADS",
    "OMP_NUM_THREADS",
    "VECLIB_MAXIMUM_THREADS",
):
    os.environ[variable] = "1"
verify_archive()
sys.dont_write_bytecode = True
sys.path[:0] = [str(PYTHON), str(ARCHIVE / "framework")]

import numpy as np  # noqa: E402
import stress  # noqa: E402
from lupine_distill.response.reuse import Operator, ReuseEngine  # noqa: E402


class Job(NamedTuple):
    """Load one source and submit these ordered batches to the same session."""

    path: Path | None
    batches: tuple[np.ndarray, ...]
    thresholds: tuple
    selection: str | None = None
    raw_batches: bool = False


def workloads():
    qs = np.array(stress.NUMERATORS) / 17
    extra = np.random.default_rng(SEED).integers(1, 997, (32, 3)) / 997
    ts = stress.THRESHOLDS
    extended = (*ts, 0.0049, 0.0051, 0.0196, 0.0204, 0.075, 0.15, 0.30, 0.75)
    dense = tuple(np.linspace(0.001, 0.55, 48))
    feedback = Job(
        None,
        (qs, extra[:8]),
        (dense[5],),
        "Post-hoc diagnostic. Dense threshold index 5 failed the estimated Schur margin "
        "at all eight archived q. The second batch uses the first eight disjoint seeded q.",
    )
    periodic = ARCHIVE / "periodic"
    grids = []
    for name in json.loads((periodic / "structures.json").read_text())["structures"]:
        for path in sorted((periodic / "records").glob(f"{name}_*_*.npz")):
            with np.load(path, allow_pickle=False) as data:
                shape = data["phi"].shape[:3]
            mesh = np.indices(shape).reshape(3, -1).T / shape
            grids.append(Job(path, (mesh,), (-0.0025,)))
    if (len(grids), sum(len(job.batches[0]) for job in grids)) != (12, 20480):
        raise ValueError("Expected all twelve alloy grids")
    return {
        "irmof_single": [Job(None, (qs[:1],), ts)],
        "irmof_pair": [Job(None, (qs[:2],), ts)],
        "irmof_pair_stream": [
            Job(
                None,
                tuple(np.split(qs, 4)),
                ts,
                "Four disjoint pairs submitted from the same raw model. Every conversion is charged.",
                raw_batches=True,
            )
        ],
        "irmof_three": [Job(None, (qs[:3],), ts)],
        "irmof_pair_one_shift": [Job(None, (qs[:2],), (ts[0],))],
        "irmof_archive": [Job(None, (qs,), ts)],
        "irmof_extended": [Job(None, (np.vstack((qs, extra)),), extended)],
        "irmof_dense": [Job(None, (qs,), dense)],
        "irmof_repeat": [Job(None, (qs,) * 3, ts)],
        "irmof_feedback": [feedback],
        "alloys": grids,
    }


def load_source(job):
    if job.path:
        with np.load(job.path, allow_pickle=False) as data:
            return data["phi"]
    model = stress.extend(stress.irmof(), 3.1)
    if (len(model.symbols), len(model.i)) != (106, 422):
        raise ValueError("Unexpected IRMOF-1 graph")
    return model


def checked_levels(matrices, guard):
    """Check before projection. The Frobenius norm bounds the spectral norm."""
    half = (matrices - matrices.conj().swapaxes(-2, -1)) * 0.5
    if not np.isfinite(half).all():
        raise ValueError("Nonfinite assembly")
    check = np.linalg.norm(half, axis=(-2, -1)) > guard
    if check.any() and np.any(np.linalg.norm(half[check], ord=2, axis=(-2, -1)) > guard):
        raise ValueError("Nonreciprocal assembly")
    return np.linalg.eigvalsh(matrices - half)


def direct(source, job, qs, *, oracle=False):
    """Raw baseline uses real-grid inversion. The oracle solves every q separately."""
    guard = GRID_GUARD if job.path else stress.GUARD
    inverse = None
    if job.path:
        if not np.isrealobj(source):
            raise ValueError("Expected real response")
        fft = np.fft.fftn(source, axes=(0, 1, 2)).reshape(-1, *source.shape[-2:])
        if not oracle:
            shape = source.shape[:3]
            indices = np.indices(shape).reshape(3, -1)
            mate = np.ravel_multi_index(-indices, shape, mode="wrap")
            reps, inverse = np.unique(np.minimum(np.arange(len(mate)), mate), return_inverse=True)
            fft = fft[reps]
        levels = checked_levels(fft, guard)
    elif oracle:
        # Independent weighted incidence assembly F†F.
        levels = np.stack([stress.full_reference(source, q)[0] for q in qs])
    else:
        levels = np.vstack([checked_levels(stress.full_matrix(source, q)[None], guard) for q in qs])
    if not np.isfinite(levels).all() or np.min(abs(levels[..., None] - job.thresholds)) <= guard:
        raise ValueError("Unresolved direct reference")
    below = np.sum(levels[..., None] < job.thresholds, axis=1)
    if inverse is not None:
        below = below[inverse.ravel()]
    return below.tolist(), {"full_solves": len(levels)}


def session(policy, jobs):
    factory = Operator
    if policy == "previous":
        prior = sys.modules["_prior_reuse"]
        factory = prior.Operator
        engine = prior.ReuseEngine()
    else:
        engine = None if policy == "raw" else ReuseEngine(policy=policy)
    input_s = snapshot_s = 0.0
    results, reports = [], []
    for job in jobs:
        start = perf_counter()
        source = load_source(job)
        input_s += perf_counter() - start
        if engine is not None and len(job.batches) > 1 and not job.raw_batches:
            start = perf_counter()
            op = factory.from_springs(source)
            snapshot_s += perf_counter() - start
        for qs in job.batches:
            scan_start = perf_counter()
            if engine is None:
                counts, report = direct(source, job, qs)
            else:
                if job.path:
                    scan = engine.scan_grid(
                        source, qs, job.thresholds, units="THz²", guard=GRID_GUARD
                    )
                elif len(job.batches) > 1 and not job.raw_batches:
                    scan = engine.scan(op, qs, job.thresholds)
                else:
                    scan = engine.scan_springs(source, qs, job.thresholds)
                counts = [[answer.below for answer in row] for row in scan.rows]
                report = scan.report
            results.append(counts)
            reports.append((perf_counter() - scan_start, report))
    return results, reports, input_s, snapshot_s


def trial(policy, jobs, expected):
    start = perf_counter()
    counts, reports, input_s, snapshot_s = session(policy, jobs)
    wall_s = perf_counter() - start
    for i, (actual, reference) in enumerate(zip(counts, expected, strict=True)):
        if actual != reference:
            raise ArithmeticError(f"{policy} disagreed with independent counts on scan {i}")
    omit = {"operator", "interface_sites", "forced_sites", "schema", "units", "guard"}
    return {
        "policy": policy,
        "wall_s": wall_s,
        "input_s": input_s,
        "explicit_snapshot_s": snapshot_s,
        "scans": [
            {"scan_wall_s": dt, **{k: v for k, v in r.items() if k not in omit}}
            for dt, r in reports
        ],
    }


def count_digest(rows):
    return sha256(b"".join(np.asarray(a, dtype="<i8").tobytes() for a in rows)).hexdigest()


def reference_counts(jobs):
    expected = []
    for job in jobs:
        source = load_source(job)
        expected.extend(direct(source, job, qs, oracle=True)[0] for qs in job.batches)
    return expected


def resource_trial(policy, jobs):
    """A fresh process per policy. Record high water before hashing or comparing answers."""
    from resource import RUSAGE_SELF, getrusage
    from time import process_time

    def peak_bytes():
        if sys.platform == "darwin":
            return getrusage(RUSAGE_SELF).ru_maxrss
        # ru_maxrss may still reflect the parent's resident set at fork.
        # Read the high-water mark of the worker's own post-exec address space.
        for line in Path("/proc/self/status").read_text().splitlines():
            if line.startswith("VmHWM:") and line.endswith(" kB"):
                return int(line.split()[1]) * 1024
        raise RuntimeError("Linux resource profiling requires VmHWM in /proc/self/status")

    before = peak_bytes()
    cpu = process_time()
    start = perf_counter()
    counts, _, _, _ = session(policy, jobs)
    wall = perf_counter() - start
    cpu = process_time() - cpu
    peak = peak_bytes()
    return {
        "policy": policy,
        "cpu_s": cpu,
        "wall_s": wall,
        "pretrial_high_water_bytes": before,
        "process_peak_rss_bytes": peak,
        "counts_sha256_i64le": count_digest(counts),
    }


def resources(cases):
    from multiprocessing import get_context

    result = {}
    # Never reuse a worker's RSS high-water mark for the next measurement.
    with get_context("spawn").Pool(1, maxtasksperchild=1) as pool:
        for name, jobs in cases.items():
            digest = count_digest(reference_counts(jobs))
            trials = [pool.apply(resource_trial, (policy, jobs)) for policy in POLICIES]
            if any(row["counts_sha256_i64le"] != digest for row in trials):
                raise ArithmeticError(f"Unexpected counts while profiling {name}")
            result[name] = trials
    return result


def benchmark(jobs, runs, policies):
    expected = reference_counts(jobs)
    for policy in policies:
        trial(policy, jobs, expected)
    # Every block of four pairs each policy with every position and predecessor.
    trials = [
        trial(policies[(r + k) % 4], jobs, expected) for r in range(runs) for k in (0, 1, 3, 2)
    ]
    times = {p: [t["wall_s"] for t in trials if t["policy"] == p] for p in policies}
    return {
        "inputs": [j.path.name if j.path else "IRMOF-1/3.1" for j in jobs],
        "selection": jobs[0].selection,
        "q_per_scan": [len(row) for row in expected],
        "thresholds": list(jobs[0].thresholds),
        "units": "THz²" if jobs[0].path else "dimensionless",
        "guard": GRID_GUARD if jobs[0].path else stress.GUARD,
        "checked_counts_per_trial": sum(len(row) for scan in expected for row in scan),
        "counts_sha256_i64le": count_digest(expected),
        "min_s": {p: min(v) for p, v in times.items()},
        "median_s": {p: median(v) for p, v in times.items()},
        "max_s": {p: max(v) for p, v in times.items()},
        "trials": trials,
    }


def main():
    cases = workloads()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs", type=int, default=4, help="Measured passes per policy")
    parser.add_argument("--case", choices=cases, help="Default runs all cases")
    parser.add_argument(
        "--resources",
        action="store_true",
        help="Profile CPU time and whole-process peak RSS once per case and policy (Linux or macOS)",
    )
    parser.add_argument(
        "--screen-baseline",
        type=Path,
        help="Path to the pinned prior reuse package. Compare old auto in place of forced reuse.",
    )
    args = parser.parse_args()
    policies = POLICIES
    if args.screen_baseline:
        if args.resources:
            parser.error("Profile resources separately from the baseline comparison")
        load_baseline(args.screen_baseline)
        policies = ("raw", "direct", "previous", "auto")
    if args.case:
        cases = {args.case: cases[args.case]}
    if args.resources and sys.platform not in ("linux", "darwin"):
        parser.error("--resources requires Linux or macOS")
    if args.runs < 1:
        parser.error("--runs must be positive")
    blas = getattr(np.__config__, "CONFIG", {}).get("Build Dependencies", {}).get("blas", {})
    result = {
        "schema": "rhizo.spectral-reuse-benchmark.v1",
        "archive_manifest_sha256": MANIFEST,
        "python": sys.version.split()[0],
        "numpy": np.__version__,
        "blas": blas.get("name"),
        "blas_threads_requested": 1,
        "seed": SEED,
    }
    if args.screen_baseline:
        result.update(previous_auto_commit=BASELINE, previous_modules_sha256=BASELINE_HASH)
    if args.resources:
        result.update(
            schema="rhizo.spectral-reuse-resources.v1",
            platform=sys.platform,
            rss_source="VmHWM" if sys.platform == "linux" else "ru_maxrss",
            warmups_per_policy=0,
            runs_per_policy=1,
            cases=resources(cases),
        )
    else:
        result.update(
            warmups_per_policy=1,
            runs_per_policy=args.runs,
            cases={key: benchmark(value, args.runs, policies) for key, value in cases.items()},
        )
    print(json.dumps(result, allow_nan=False, ensure_ascii=False))


if __name__ == "__main__":
    main()
