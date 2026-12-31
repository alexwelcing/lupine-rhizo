"""Offline, paired spectral counts benchmark. Run from python/ with

    python -B scripts/benchmark_spectral_reuse.py --runs 4 > costs.json

A trial owns a new engine. Its outer clock covers source loading, any operator
construction, planning, learning, guard failures, recovery and returning counts.
Imports, archive verification, query specification, independent oracles, comparison
and JSON formatting are outside. File and library caches are warm.
"""

import argparse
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
    engine = None if policy == "raw" else ReuseEngine(policy=policy)
    input_s = snapshot_s = 0.0
    results, reports = [], []
    for job in jobs:
        start = perf_counter()
        source = load_source(job)
        input_s += perf_counter() - start
        if engine is not None and len(job.batches) > 1:
            start = perf_counter()
            op = Operator.from_springs(source)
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
                elif len(job.batches) > 1:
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


def benchmark(jobs, runs):
    expected = []
    for job in jobs:
        source = load_source(job)
        expected.extend(direct(source, job, qs, oracle=True)[0] for qs in job.batches)
    for policy in POLICIES:
        trial(policy, jobs, expected)
    # Every block of four pairs each policy with every position and predecessor.
    trials = [
        trial(POLICIES[(r + k) % 4], jobs, expected) for r in range(runs) for k in (0, 1, 3, 2)
    ]
    times = {p: [t["wall_s"] for t in trials if t["policy"] == p] for p in POLICIES}
    return {
        "inputs": [j.path.name if j.path else "IRMOF-1/3.1" for j in jobs],
        "selection": jobs[0].selection,
        "q_per_scan": [len(row) for row in expected],
        "thresholds": list(jobs[0].thresholds),
        "units": "THz²" if jobs[0].path else "dimensionless",
        "guard": GRID_GUARD if jobs[0].path else stress.GUARD,
        "checked_counts_per_trial": sum(len(row) for scan in expected for row in scan),
        "counts_sha256_i64le": sha256(
            b"".join(np.asarray(a, dtype="<i8").tobytes() for a in expected)
        ).hexdigest(),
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
    args = parser.parse_args()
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
        "warmups_per_policy": 1,
        "runs_per_policy": args.runs,
        "cases": {
            key: benchmark(value, args.runs)
            for key, value in cases.items()
            if args.case in (None, key)
        },
    }
    print(json.dumps(result, allow_nan=False, ensure_ascii=False))


if __name__ == "__main__":
    main()
