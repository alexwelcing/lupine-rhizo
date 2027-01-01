"""Cold direct scans that can avoid building a sparse Fourier operator.

Each shortcut must establish its own preconditions. Returning None delegates
to the general path. No data or spectra are retained between calls.
"""

from __future__ import annotations

from collections import Counter
from hashlib import sha256
from math import fsum, prod
from time import perf_counter
from typing import TYPE_CHECKING

import numpy as np

from .cost import search_quote
from .operator import real_array, request_arrays, spring_arrays, spring_blocks, validate_scale

if TYPE_CHECKING:
    from .engine import Scan


def _identity(kind, units, guard, *arrays):
    # Diagnostic only. A raw representation has a different namespace from
    # a sorted, aggregated Operator even for equivalent physical coefficients.
    h = sha256(repr(("rhizo.raw.v1", kind, units, guard)).encode())
    for a in arrays:
        h.update(repr((a.shape, a.dtype.str)).encode())
        h.update(np.ascontiguousarray(a))
    return h.hexdigest()


def _finish(
    levels,
    inverse,
    ts,
    fingerprint,
    units,
    guard,
    effective,
    sites,
    start,
    ready,
    fft_s,
    decision,
    preflight_end,
    hash_s,
):
    from .engine import Answer, Scan

    if not np.isfinite(levels).all():
        raise ArithmeticError("Non-finite direct spectrum")
    direct_s = perf_counter() - ready - fft_s
    grid = sites is not None
    reason = {"structural-direct": "self-image", "cold-single": "single-q"}.get(decision, decision)
    sites = sites or []
    columns = {}
    for t in dict.fromkeys(ts.tolist()):
        gaps = np.min(np.abs(levels - t), axis=1)
        counts = np.sum(levels < t, axis=1)
        why = "shared-spectrum" if columns else reason
        columns[t] = tuple(
            Answer(int(count), "direct", why, float(gap))
            if gap > effective
            else Answer(None, "unresolved", "direct-gap", float(gap))
            for count, gap in zip(counts, gaps, strict=True)
        )
    unique = tuple(zip(*(columns[t] for t in ts), strict=True))
    rows = tuple(unique[i] for i in inverse)
    report = {
        "preflight_end": preflight_end,
        "schema": "rhizo.spectral-reuse.v1",
        "operator": fingerprint,
        "units": units,
        "guard": guard,
        "effective_guard": effective,
        "plan": "direct",
        "used_grid_fft": grid,
        "reason": reason,
        "decision": decision,
        "interface_sites": sites,
        "forced_sites": sites,
        "partition_reused": False,
        "operator_reused": False,
        "interior_reused": False,
        "interior_solves": 0,
        "conjugate_or_repeat_hits": len(rows) - len(unique),
        "unique_thresholds": len(columns),
        "methods": dict(Counter(a.method for row in rows for a in row)),
        "full_solves": len(levels),
        "spectrum_hits": 0,
        "fallback_q": 0,
        "cache_bytes": 0,
        "snapshot_s": 0.0,
        "setup_s": ready - start,
        "elapsed_s": {"fft": fft_s, "direct": direct_s, "fingerprint": hash_s},
    }
    end = perf_counter()
    report.update(query_s=end - ready, total_s=end - start)
    report["elapsed_s"]["other"] = end - start - fft_s - direct_s - hash_s
    return Scan(rows, report)


def _grid_guard(a, guard):
    """Match the dense roundoff floor, including the sparse block summation order."""
    grid, d = a.shape[:3], a.shape[-1]
    scale = d * np.finfo(float).eps
    # A cheap upper bound often suffices. Leave ample rounding headroom.
    if np.max(abs(a)) * (prod(grid) * d * scale) < guard / 2:
        return guard
    sums = abs(a.reshape(*grid, d, d // 3, 3)).sum(axis=-1)
    # Operator.from_grid stores the negative image, centered at zero.
    order = np.ix_(*[(k // 2 - np.arange(k)) % k for k in grid])
    rows = sums[order].transpose(3, 4, 0, 1, 2).reshape(d, -1)
    np.cumsum(rows, axis=1, out=rows)
    effective = max(guard, float(rows[:, -1].max() * scale))
    if not np.isfinite(effective):
        raise ValueError("Operator magnitude outside supported numerical range")
    return effective


def _grid_levels(matrices, guard):
    """Batched counterpart of _hermitian, with the same spectral-norm check."""
    if not np.isfinite(matrices).all():
        raise ValueError("Non-finite Fourier assembly")
    half = matrices.conj().swapaxes(-1, -2)
    np.subtract(matrices, half, out=half)
    half *= 0.5
    if not np.isfinite(half).all():
        raise ValueError("Nonreciprocal Fourier assembly")
    for i in np.flatnonzero(np.linalg.norm(half, axis=(1, 2)) > guard):
        if np.linalg.norm(half[i], ord=2) > guard:
            raise ValueError("Nonreciprocal Fourier assembly")
    matrices -= half
    return np.linalg.eigvalsh(matrices)


def _axis_witnesses(a):
    """One nonzero translated self-block per site rules out this entire gauge.

    Inspect at most six adjacent images. Missing a witness means unknown.
    Slicing one image at a time avoids a copy of a strided response tensor.
    """
    sites = a.shape[-1] // 3
    ids = np.arange(sites)
    found = np.zeros(sites, dtype=bool)
    checked = 0
    for axis, size in enumerate(a.shape[:3]):
        if size == 1:
            continue
        for offset in (1, -1) if size > 2 else (1,):
            index = [0, 0, 0]
            index[axis] = offset
            blocks = a[tuple(index)].reshape(sites, 3, sites, 3)
            found |= np.any(blocks[ids, :, ids, :], axis=(1, 2))
            checked += 1
            if found.all():
                break
        if found.all():
            break
    return {
        "kind": "self-blocks",
        "images_checked": checked,
        "forced_count": int(found.sum()),
        "action": "direct" if found.all() else "search",
    }


def grid_scan(phi, qs, thresholds, units, guard, *, screen, projection_bytes) -> Scan | None:
    """Direct full mesh, either requested or justified by exact witnesses."""
    start = perf_counter()
    a = np.asarray(phi)
    if a.ndim != 5 or min(a.shape) < 1 or a.shape[-1] != a.shape[-2] or a.shape[-1] % 3:
        return None
    grid, d = a.shape[:3], a.shape[-1]
    size = prod(grid)
    # Budget for conversion, FFT workspace, copies of representative matrices,
    # residual checks and orbit indices. User inputs and output rows are separate.
    if (80 * d * d + 96) * size > projection_bytes or np.shape(qs) != (size, 3):
        return None
    validate_scale(units, guard)
    points, ts = request_arrays(qs, thresholds)
    mesh = points.reshape(*grid, 3)
    for axis, k in enumerate(grid):
        if not np.all(mesh[..., axis] == (np.arange(k) / k).reshape((-1,) + (1,) * (2 - axis))):
            return None
    a = real_array(a)
    sites = []
    decision = "forced-direct"
    if screen is not None:
        tick = perf_counter()
        screen.update(_axis_witnesses(a))
        screen["decision_s"] = perf_counter() - tick
        if screen["action"] == "search":
            return None
        sites = list(range(d // 3))
        decision = "structural-direct"

    preflight_end = perf_counter()
    effective = _grid_guard(a, guard)
    hash_start = perf_counter()
    fingerprint = _identity("grid", units, guard, a)
    hash_s = perf_counter() - hash_start
    labels = np.arange(size)
    opposite = labels.reshape(grid)[np.ix_(*[(-np.arange(k)) % k for k in grid])]
    reps, inverse = np.unique(np.minimum(labels, opposite.ravel()), return_inverse=True)
    ready = perf_counter()
    # Lexicographically first member of each inversion pair has
    # x <= nx//2. A real transform compressed on x stores that exact prefix.
    matrices = np.fft.rfftn(a, axes=(2, 1, 0)).reshape(-1, d, d)[reps]
    fft_s = perf_counter() - ready
    levels = _grid_levels(matrices, guard)
    return _finish(
        levels,
        inverse,
        ts,
        fingerprint,
        units,
        guard,
        effective,
        sites,
        start,
        ready,
        fft_s,
        decision,
        preflight_end,
        hash_s,
    )


def spring_scan(model, qs, thresholds, units, guard, *, screen, timing) -> Scan | None:
    """Guarded direct batch on a simple spring graph with one edge per pair."""
    from .engine import _hermitian, _phases

    start = perf_counter()
    validate_scale(units, guard)
    points, ts = request_arrays(qs, thresholds)
    m, i, j, r, k = spring_arrays(model)
    tick = perf_counter()
    keys = {}
    inverse = []
    for q in points:
        key = min(tuple(q.tolist()), tuple((-q).tolist()))
        inverse.append(keys.setdefault(key, len(keys)))
    decision = "forced-direct"
    fingerprint = None
    hash_s = 0.0
    if screen is not None:
        if timing.samples and len(keys) > 1:
            # Digest cost belongs to screening if needed before the verdict.
            fingerprint = _identity("spring", units, guard, m, i, j, r, k)
        screen.update(
            search_quote(
                len(m),
                2 * len(i) + len(m),
                len(keys),
                tuple(dict.fromkeys(ts.tolist())),
                needs_snapshot=True,
                timing=timing,
                fingerprint=fingerprint,
            )
        )
        screen["kind"] = "springs"
        screen["decision_s"] = perf_counter() - tick
        if screen["action"] == "search":
            return None
        decision = "cold-single" if len(keys) == 1 else "screened-direct"
    n = len(m)
    if (
        not 1 <= n <= 512
        or not len(i)
        or np.any(i >= j)
        or len(np.unique(i * n + j)) != len(i)
        or np.max(abs(r)) > (2**52 - 1) // (2 * n + 1)
    ):
        return None
    preflight_end = perf_counter()
    # Match the exact summation of all repeated on-site blocks in from_blocks.
    # Parallel off-site contacts, self-loops and reversed edges took the general path.
    ends = np.concatenate((i, j))
    left, right, cross = spring_blocks(m, i, j, k)
    diagonal = np.concatenate((left, right))
    cuts = np.cumsum(np.bincount(ends, minlength=n))[:-1]
    groups = np.split(diagonal.reshape(-1, 9)[np.argsort(ends, kind="stable")], cuts)
    center = np.array([[fsum(col) for col in group.T] for group in groups]).reshape(n, 3, 3)
    blocks = np.zeros((n, n, 3, 3), dtype=complex)
    ids = np.arange(n)
    blocks[ids, ids] = center
    blocks[i, j] = blocks[j, i] = cross
    sums = abs(blocks.real).sum(axis=3).cumsum(axis=1)
    effective = max(guard, float(sums[:, -1].max() * (3 * n * np.finfo(float).eps)))
    if not np.isfinite(effective):
        raise ValueError("Operator magnitude outside supported numerical range")
    if fingerprint is None:
        hash_start = perf_counter()
        fingerprint = _identity("spring", units, guard, m, i, j, r, k)
        hash_s = perf_counter() - hash_start
    ready = perf_counter()
    offsets, inverse_edges = np.unique(r, axis=0, return_inverse=True)
    levels = []
    for q in keys:
        phases = _phases(offsets.tolist(), q, None)[inverse_edges.ravel()]
        blocks[i, j] = cross * phases[:, None, None]
        blocks[j, i] = blocks[i, j].conj()
        matrix = blocks.transpose(0, 2, 1, 3).reshape(3 * n, 3 * n)
        levels.append(np.linalg.eigvalsh(_hermitian(matrix, guard)))
    return _finish(
        np.stack(levels),
        inverse,
        ts,
        fingerprint,
        units,
        guard,
        effective,
        None,
        start,
        ready,
        0.0,
        decision,
        preflight_end,
        hash_s,
    )
