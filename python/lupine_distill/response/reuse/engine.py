"""Guarded spectral counts. One session retains one operator and a bounded spectrum LRU."""

from __future__ import annotations

from collections import Counter, OrderedDict
from dataclasses import dataclass
from math import lcm, prod
from time import perf_counter
from typing import NamedTuple

import numpy as np

from .operator import Operator, real_array
from .partition import partition


class Answer(NamedTuple):
    below: int | None
    method: str
    reason: str
    margin: float
    rejected_margin: float | None = None


class Scan(NamedTuple):
    rows: tuple[tuple[Answer, ...], ...]
    report: dict


def _phases(shifts, q, grid):
    # Compute q.R modulo one using integer arithmetic. Multiplying by 2π
    # before range reduction loses the fractional turn for large cell labels.
    if grid is None:
        ratios = [x.as_integer_ratio() for x in q]
    else:
        ratios = [(round(x * n), n) for x, n in zip(q, grid, strict=True)]
    den = lcm(*(d for _, d in ratios))
    a, b, c = (p * (den // d) for p, d in ratios)
    half = den // 2
    turns = np.array([((i * a + j * b + k * c + half) % den - half) / den for i, j, k in shifts])
    result = np.exp((2j * np.pi) * turns)
    # Keep exact roots of unity exact, including at self-inverse mesh points.
    for t, value in ((-0.5, -1), (-0.25, -1j), (0.25, 1j)):
        result[turns == t] = value
    return result


def _hermitian(matrix, guard):
    """Check before projection. Do not hide a phase convention or input error."""
    if not np.isfinite(matrix).all():
        raise ValueError("Non-finite Fourier assembly")
    half = (matrix - matrix.conj().T) * 0.5
    if not np.isfinite(half).all() or (
        np.linalg.norm(half) > guard and np.linalg.norm(half, ord=2) > guard
    ):
        raise ValueError("Nonreciprocal Fourier assembly")
    return matrix - half


def _reciprocal(op):
    # A conservative requirement on raw coefficients for elimination.
    # Numerically asymmetric response data goes through the checked direct route.
    values = dict(zip(op.edges, op.blocks, strict=True))
    for (i, j, x, y, z), block in values.items():
        mate = values.get((j, i, -x, -y, -z))
        if mate is None or not np.array_equal(block.T, mate):
            return False
    return True


@dataclass
class _Basis:
    central: np.ndarray
    levels: np.ndarray
    vectors: np.ndarray


class _Prepared:
    """Numerical work for one immutable snapshot. Never exposed to callers."""

    def __init__(self, op, split, previous, budget):
        self.op = op
        self.split = split
        self.fingerprint = op.fingerprint
        self.starts = np.array(op.edges, dtype=np.int64).reshape(-1, 5)
        self.direct_shifts = None
        # Conservative floating-point scale diagnostic for a dense solve.
        row_sums = np.zeros((op.sites, 3))
        np.add.at(row_sums, self.starts[:, 0], abs(op.blocks).sum(axis=2))
        self.guard = max(op.guard, float(row_sums.max()) * (3 * op.sites * np.finfo(float).eps))
        if not np.isfinite(self.guard):
            raise ValueError("Operator magnitude outside supported numerical range")
        self.basis = None
        self.solves = 0
        self.plan = "direct"
        self.reason = split.reason
        if self.reason:
            return
        if not _reciprocal(op):
            self.reason = "coefficient-asymmetry"
            return

        # Pack interface first. Verify zero shifts again in the actual block order.
        b = len(split.interface)
        n = op.sites
        boundary = np.zeros(n, dtype=bool)
        boundary[list(split.interface)] = True
        order = np.argsort(~boundary, kind="stable").argsort()
        i, j = self.starts[:, :2].T
        u, v = order[i], order[j]
        labels = np.asarray(split.gauge, dtype=np.int64)
        shifts = self.starts[:, 2:] + labels[i] - labels[j]
        inner = (u >= b) & (v >= b)
        if np.any(shifts[inner]):
            raise ArithmeticError("Interior translation survived partition verification")
        front = u < b
        offsets, inverse = np.unique(shifts[front], axis=0, return_inverse=True)
        self.offsets = offsets.tolist()
        # Bound dense projected Fourier storage independently of the direct route.
        if 8 * len(offsets) * (3 * b) * (3 * n) > budget:
            self.reason = "projection-budget"
            return

        center = np.zeros((n - b, n - b, 3, 3))
        np.add.at(center, (u[inner] - b, v[inner] - b), op.blocks[inner])
        center = center.transpose(0, 2, 1, 3).reshape(3 * (n - b), 3 * (n - b))
        if not np.isfinite(center).all() or not np.array_equal(center, center.T):
            self.reason = "interior-asymmetry"
            return

        if previous is not None and np.array_equal(previous.central, center):
            self.basis = previous
        else:
            self.solves = 1
            try:
                levels, vectors = np.linalg.eigh(center)
            except np.linalg.LinAlgError:
                self.reason = "interior-factorization"
                return
            residual = np.linalg.norm(center @ vectors - vectors * levels)
            orthogonality = np.linalg.norm(vectors.T @ vectors - np.eye(len(center)))
            if not (residual <= op.guard and orthogonality <= min(1e-9, op.guard)):
                self.reason = "interior-residual"
                return
            self.basis = _Basis(center, levels, vectors)
        if b == 0:
            self.plan = "interior"
            self.reason = "fixed-spectrum"
            return

        coeff = np.zeros((len(offsets), b, n, 3, 3))
        np.add.at(coeff, (inverse.ravel(), u[front], v[front]), op.blocks[front])
        packed = coeff.transpose(0, 1, 3, 2, 4).reshape(len(offsets), 3 * b, 3 * n)
        self.interface = packed[:, :, : 3 * b].copy()
        self.projection = packed[:, :, 3 * b :] @ self.basis.vectors
        self.plan = "schur"
        self.reason = "verified-gauge"

    def dense_grid(self, misses, budget):
        """Use a Fourier transform only if enough new grid points need matrices."""
        grid = self.op.grid
        if self.plan != "direct" or grid is None or not misses:
            return None
        size = prod(grid)
        n = self.op.sites
        elements = size * (3 * n) ** 2
        # Bound the input, output and a complex temporary. Compare a rough
        # transform work estimate with summing occupied translations at each q.
        if elements * 40 > budget or elements * size.bit_length() > misses * 9 * len(self.starts):
            return None
        a = np.zeros((*grid, n, 3, n, 3))
        i, j = self.starts[:, :2].T
        x, y, z = (-self.starts[:, 2:] % grid).T
        np.add.at(a, (x, y, z, i, slice(None), j, slice(None)), self.op.blocks)
        return np.fft.fftn(a.reshape(*grid, 3 * n, 3 * n), axes=(0, 1, 2))

    def matrix(self, q):
        n = self.op.sites
        i, j = self.starts[:, :2].T
        values = np.zeros((n, n, 3, 3), dtype=np.complex128)
        if self.direct_shifts is None:
            shifts, inv = np.unique(self.starts[:, 2:], axis=0, return_inverse=True)
            self.direct_shifts = shifts.tolist(), inv.ravel()
        shifts, inv = self.direct_shifts
        phases = _phases(shifts, q, self.op.grid)[inv]
        np.add.at(values, (i, j), self.op.blocks * phases[:, None, None])
        return values.transpose(0, 2, 1, 3).reshape(3 * n, 3 * n)

    def direct(self, q, transformed):
        if transformed is None:
            matrix = self.matrix(q)
        else:
            index = tuple(np.rint(np.multiply(q, self.op.grid)).astype(int))
            matrix = transformed[index]
        spectrum = np.linalg.eigvalsh(_hermitian(matrix, self.op.guard))
        if not np.isfinite(spectrum).all():
            raise ArithmeticError("Non-finite direct spectrum")
        return spectrum

    def blocks(self, q):
        phase = _phases(self.offsets, q, self.op.grid)
        return (
            np.einsum("i,ijk->jk", phase, self.interface),
            np.einsum("i,ijk->jk", phase, self.projection),
        )

    def reduce(self, blocks, t):
        levels = self.basis.levels
        guard = self.guard
        delta = levels - t
        gap = float(np.min(abs(delta)))
        if gap <= guard:
            return Answer(None, "retry", "interior-pole", gap)
        if self.plan == "interior":
            return Answer(int(np.sum(delta < 0)), "interior", "", gap)
        a, y = blocks
        solve = y / delta
        s = a - t * np.eye(len(a)) - solve @ y.conj().T
        try:
            eig = np.linalg.eigvalsh(_hermitian(s, guard))
        except (ValueError, np.linalg.LinAlgError):
            return Answer(None, "retry", "schur-residual", 0.0)
        if not np.isfinite(eig).all():
            return Answer(None, "retry", "schur-residual", 0.0)
        # Congruence gives the sum of inertias. The Frobenius norm bounds the
        # inverse triangular factor. This estimate is not interval arithmetic.
        margin = float(min(gap, np.min(abs(eig))) / (1 + np.linalg.norm(solve)) ** 2)
        if not np.isfinite(margin) or margin <= guard:
            return Answer(None, "retry", "small-margin", margin if np.isfinite(margin) else 0.0)
        return Answer(int(np.sum(delta < 0) + np.sum(eig < 0)), "schur", "", margin)


class ReuseEngine:
    """Single-owner session. No material names, stored masks or training labels.

    Pass a new Operator after changing any physical inputs. A numerical snapshot
    never aliases caller memory. A changed support invalidates the site labels.
    """

    def __init__(self, *, spectrum_capacity=256, projection_bytes=128 * 1024**2):
        if any(type(x) is not int or x < 0 for x in (spectrum_capacity, projection_bytes)):
            raise ValueError("Expected nonnegative integer cache limits")
        self._capacity = spectrum_capacity
        self._budget = projection_bytes
        self._state = None
        self._spectra = OrderedDict()

    def _prepare(self, op):
        prev = self._state
        if prev is not None and prev.op == op:
            return True, True, prev.basis is not None
        same = prev is not None and prev.op.support == op.support
        split = prev.split if same else partition(op.sites, op.edges)
        old = (
            prev.basis if same and (prev.op.units, prev.op.guard) == (op.units, op.guard) else None
        )
        fresh = _Prepared(op, split, old, self._budget)
        self._spectra.clear()
        self._state = fresh
        return same, False, old is not None and fresh.basis is old

    def _solve(self, q, thresholds, stats, full, transformed):
        state = self._state
        if full is not None:
            stats["spectrum_hits"] += 1
            reason = "spectrum-cache"
        else:
            reason = state.reason
        row = []
        blocks = state.blocks(q) if full is None and state.plan == "schur" else None
        for t in thresholds:
            rejected = None
            if full is None and state.plan != "direct":
                trial = state.reduce(blocks, t)
                if trial.method != "retry":
                    row.append(trial)
                    continue
                rejected = trial.margin
                reason = trial.reason
                stats["fallback_q"] += 1
            if full is None:
                full = state.direct(q, transformed)
                stats["full_solves"] += 1
            gap = float(np.min(abs(full - t)))
            if gap <= state.guard:
                row.append(Answer(None, "unresolved", "direct-gap", gap, rejected))
            else:
                row.append(Answer(int(np.sum(full < t)), "direct", reason, gap, rejected))
            reason = "shared-spectrum"
        if full is not None and self._capacity:
            self._spectra[q] = full
            self._spectra.move_to_end(q)
            if len(self._spectra) > self._capacity:
                self._spectra.popitem(last=False)
        return tuple(row)

    def scan(self, op: Operator, qs, thresholds) -> Scan:
        """Count levels strictly below each threshold, preserving input order."""
        start = perf_counter()
        points, ts = real_array(qs), real_array(thresholds)
        if points.ndim != 2 or points.shape[1] != 3 or not len(points) or np.any(abs(points) > 1):
            raise ValueError("Expected fractional wavevectors in [-1,1], shape (n,3)")
        if ts.ndim != 1 or not len(ts):
            raise ValueError("Expected a nonempty threshold vector")
        keys = [op.canonical(q) for q in points]
        same, identical, basis_reused = self._prepare(op)
        state = self._state
        ready = perf_counter()
        stats = {"full_solves": 0, "spectrum_hits": 0, "fallback_q": 0}
        # Evaluate one row per conjugate orbit even when it exceeds LRU capacity.
        # The last requested q may be the conjugate of the first. Populate
        # the bounded cache in last-use order, retaining that final spectrum.
        orbits = dict.fromkeys(reversed(keys))
        # Pin hits for the duration of the batch, so earlier misses cannot
        # evict a spectrum that is about to be used.
        prior = {q: self._spectra[q] for q in orbits if q in self._spectra}
        transformed = state.dense_grid(len(orbits) - len(prior), self._budget)
        unique = {q: self._solve(q, ts, stats, prior.get(q), transformed) for q in reversed(orbits)}
        rows = tuple(unique[q] for q in keys)
        report = {
            "schema": "rhizo.spectral-reuse.v1",
            "operator": state.fingerprint,
            "units": op.units,
            "guard": op.guard,
            "effective_guard": state.guard,
            "plan": state.plan,
            "used_grid_fft": transformed is not None,
            "reason": state.reason,
            "interface_sites": list(state.split.interface),
            "forced_sites": list(state.split.forced),
            "partition_reused": same,
            "operator_reused": identical,
            "interior_reused": basis_reused,
            "interior_solves": 0 if identical else state.solves,
            "conjugate_or_repeat_hits": len(keys) - len(unique),
            "methods": dict(Counter(a.method for row in rows for a in row)),
            "setup_s": ready - start,
            "query_s": perf_counter() - ready,
            **stats,
        }
        return Scan(rows, report)
