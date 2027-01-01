"""Guarded spectral counts. One session retains one operator and a bounded spectrum LRU."""

from __future__ import annotations

from collections import Counter, OrderedDict
from dataclasses import dataclass
from math import lcm, prod
from time import perf_counter
from typing import NamedTuple

import numpy as np

from .cost import DirectTiming, History, search_quote
from .operator import Operator, request_arrays
from .partition import forced_partition, partition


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

    def __init__(self, op, split=None):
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
        self.reason = ""
        self.history = History()
        self.offset_count = None

    def estimate_shape(self, previous):
        """Count active interface Fourier modes without forming any dense factors."""
        if self.offset_count is None or previous is not None:
            front = np.zeros(self.op.sites, dtype=bool)
            front[list(self.split.interface)] = True
            i, j = self.starts[:, :2].T
            labels = np.array(self.split.gauge, dtype=np.int64)
            shifts = self.starts[:, 2:] + labels[i] - labels[j]
            self.offset_count = len(np.unique(shifts[front[i]], axis=0))
            if previous is not None:
                inner = ~(front[i] | front[j])
                if not np.array_equal(previous.op.blocks[inner], self.op.blocks[inner]):
                    previous = None
        return previous.basis if previous is not None else None

    def prepare(self, previous, budget):
        op, split = self.op, self.split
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
        if grid is None or not misses:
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
    """Single-owner session. Safety checks apply to every policy.

    auto compares expected work on the current batch. direct disables interior
    discovery. reuse tries every eligible reduction regardless of price.
    """

    def __init__(
        self,
        *,
        policy="auto",
        spectrum_capacity=256,
        answer_capacity=4096,
        projection_bytes=128 * 1024**2,
    ):
        if policy not in ("auto", "direct", "reuse"):
            raise ValueError("Expected auto, direct or reuse")
        if any(
            type(x) is not int or x < 0
            for x in (spectrum_capacity, answer_capacity, projection_bytes)
        ):
            raise ValueError("Expected nonnegative integer cache limits")
        self._policy = policy
        self._capacity = spectrum_capacity
        self._budget = projection_bytes
        self._state = None
        self._cold_timing = DirectTiming()
        self._spectra = OrderedDict()
        self._answer_capacity = answer_capacity
        self._answer_thresholds = ()
        self._answers = OrderedDict()

    def _select(self, misses, thresholds, previous, start, stats, elapsed, paid):
        state = self._state
        op = state.op
        auto = self._policy == "auto"
        if not misses:
            return "cache-only", None
        if self._policy == "direct":
            return "forced-direct", None
        if auto and misses == 1 and state.split is None:
            return "cold-single", None
        if state.split is None:
            # A supplied snapshot has already paid conversion. Preserve warm
            # measurements and any screen performed at the source boundary.
            if auto and op.grid is not None:
                tick = perf_counter()
                state.split = forced_partition(op.sites, op.edges, op.blocks)
                extra = perf_counter() - tick
                elapsed["screen"] += extra
                stats["screen"] = {
                    **(stats["screen"] or {}),
                    "lookup_s": extra,
                    "lookup_forced": state.split is not None,
                }
                if state.split is not None:
                    return "structural-direct", None
            if auto and stats["screen"] and stats["screen"].get("action") == "direct":
                return "screened-direct", None
            if (
                auto
                and op.grid is None
                and stats["screen"] is None
                and state.history.direct is None
            ):
                tick = perf_counter()
                quote = search_quote(
                    op.sites, len(op.edges), misses, thresholds, needs_snapshot=False
                )
                elapsed["screen"] = perf_counter() - tick
                stats["screen"] = {**quote, "kind": "snapshot", "decision_s": elapsed["screen"]}
                if quote["action"] == "direct":
                    return "screened-direct", None
            stats["partition_searches"] = 1
            state.split = partition(op.sites, op.edges)
        split = state.split
        if split.reason or (state.plan == "direct" and state.reason):
            return "structural-direct", None

        ready = state.plan != "direct"
        basis = state.estimate_shape(previous)
        n, b = 3 * op.sites, 3 * len(split.interface)
        if not ready and 8 * state.offset_count * b * n > self._budget:
            state.reason = "projection-budget"
            return "structural-direct", None

        elapsed["discovery"] = perf_counter() - start
        estimate = state.history.forecast(
            n=n,
            b=b,
            edges=len(op.edges),
            offsets=state.offset_count,
            misses=misses,
            thresholds=thresholds,
            ready=ready,
            basis_available=basis is not None,
            common_s=paid,
            discovery_s=elapsed["discovery"],
        )
        if auto and estimate["reuse_s"] >= estimate["direct_s"]:
            return "estimated-direct", estimate

        if not ready:
            tick = perf_counter()
            state.prepare(basis, self._budget)
            elapsed["prepare"] = perf_counter() - tick
            stats["interior_solves"] = state.solves
            if state.plan == "direct":
                return "preparation-failed", estimate
        if auto and any(np.min(abs(state.basis.levels - t)) <= state.guard for t in thresholds):
            # One known pole forces a full solve for every row, even if the
            # other thresholds are individually easy.
            return "known-pole", estimate
        stats["interior_reused"] = ready or basis is state.basis
        return "estimated-reuse" if auto else "forced-reuse", estimate

    def _solve(self, q, thresholds, stats, elapsed, full, transformed, reduce, reason):
        state = self._state
        if full is not None:
            stats["spectrum_hits"] += 1
            reason = "spectrum-cache"
        row = []
        if full is None and reduce:
            tick = perf_counter()
            blocks = state.blocks(q) if state.plan == "schur" else None
            elapsed["blocks"] += perf_counter() - tick
            stats["reduction_rows"] += 1
        for t in thresholds:
            rejected = None
            if full is None and reduce:
                tick = perf_counter()
                trial = state.reduce(blocks, t)
                elapsed["reduction"] += perf_counter() - tick
                stats["attempts"] += 1
                if trial.method != "retry":
                    row.append(trial)
                    continue
                rejected = trial.margin
                reason = trial.reason
                stats["fallback_q"] += 1
            if full is None:
                tick = perf_counter()
                full = state.direct(q, transformed)
                elapsed["direct"] += perf_counter() - tick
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
                stats["evictions"] += 1
        return tuple(row)

    def _cache_bytes(self):
        """Numerical payload only. Excludes Python objects and transient workspace."""
        s = self._state
        count = s.op.blocks.nbytes + s.starts.nbytes
        if s.direct_shifts is not None:
            count += s.direct_shifts[1].nbytes
        if s.basis is not None:
            count += sum(a.nbytes for a in vars(s.basis).values())
        if s.plan == "schur":
            count += s.interface.nbytes + s.projection.nbytes
        return count + sum(v.nbytes for v in self._spectra.values())

    def scan_springs(self, model, qs, thresholds, *, units="dimensionless", guard=1e-9):
        """Time a scan from contact springs, including any conversion."""
        return self._from_source(model, qs, thresholds, units, guard, grid=False)

    def scan_grid(self, phi, qs, thresholds, *, units, guard):
        """Time a scan from raw image responses, including any conversion."""
        return self._from_source(phi, qs, thresholds, units, guard, grid=True)

    def _from_source(self, source, qs, thresholds, units, guard, *, grid):
        start = perf_counter()
        screen = None
        preflight = 0.0
        if self._policy != "reuse" and self._state is None:
            from .raw import grid_scan, spring_scan

            screen = {} if self._policy == "auto" else None

            if grid:
                self._cold_timing = DirectTiming()
                scan = grid_scan(
                    source,
                    qs,
                    thresholds,
                    units,
                    guard,
                    screen=screen,
                    projection_bytes=self._budget,
                )
            else:
                scan = spring_scan(
                    source, qs, thresholds, units, guard, screen=screen, timing=self._cold_timing
                )
            if scan is not None:
                # Stateless shortcuts never evict an existing prepared session.
                report = scan.report
                report.update(
                    policy=self._policy,
                    screen=screen,
                    partition_searches=0,
                    preflight_s=report.pop("preflight_end") - start,
                    cost=None,
                    misses=report["full_solves"],
                    reduction_rows=0,
                    attempts=0,
                    evictions=0,
                    answer_hits=0,
                    cached_answers=0,
                )
                decision_s = screen["decision_s"] if screen else 0.0
                report["elapsed_s"]["screen"] = decision_s
                if not grid and screen is not None:
                    report["total_s"] = perf_counter() - start
                    self._cold_timing.observe(report)
                total = perf_counter() - start
                report["elapsed_s"]["other"] = total - sum(
                    v for k, v in report["elapsed_s"].items() if k != "other"
                )
                report["total_s"] = total
                report["setup_s"] = report["total_s"] - report["query_s"]
                return scan
            preflight = perf_counter() - start
            if screen is not None and screen.get("action") != "search":
                # The simple solver declined, e.g. parallel spring images.
                screen = {**screen, "route": "general"}
        factory = Operator.from_grid if grid else Operator.from_springs
        op = factory(source, units=units, guard=guard)
        return self._scan(
            op, qs, thresholds, start, perf_counter() - start - preflight, screen, preflight
        )

    def scan(self, op: Operator, qs, thresholds) -> Scan:
        """Scan an existing snapshot. Its original construction is outside this clock."""
        return self._scan(op, qs, thresholds, perf_counter(), 0.0)

    def _scan(self, op, qs, thresholds, start, snapshot, screen=None, preflight=0.0):
        points, ts = request_arrays(qs, thresholds)
        keys = [op.canonical(q) for q in points]
        unique_ts = tuple(dict.fromkeys(ts.tolist()))
        prev = self._state
        identical = prev is not None and prev.op == op
        shared = prev is not None and prev.split is not None and prev.op.support == op.support
        previous = None
        if not identical:
            self._state = _Prepared(op, prev.split if shared else None)
            self._spectra.clear()
            if shared:
                self._state.history = prev.history.for_new_values()
            if (
                shared
                and prev.basis is not None
                and (prev.op.units, prev.op.guard) == (op.units, op.guard)
            ):
                previous = prev
        state = self._state
        # Pin hits before pricing the batch. Process orbits in last-use order.
        orbits = dict.fromkeys(reversed(keys))
        prior = {q: self._spectra[q] for q in orbits if q in self._spectra}
        # Full spectra can price new thresholds. A successful reduced row
        # can only answer the same thresholds on exactly the same operator.
        if not identical or self._answer_thresholds != unique_ts:
            self._answers.clear()
        row_capacity = self._answer_capacity // len(unique_ts)
        self._answer_thresholds = unique_ts if row_capacity else ()
        hits = {q: self._answers[q] for q in orbits if q in self._answers and q not in prior}
        misses = len(orbits) - len(prior) - len(hits)
        stats = {
            "screen": screen,
            "preflight_s": preflight,
            "partition_searches": 0,
            "full_solves": 0,
            "spectrum_hits": 0,
            "fallback_q": 0,
            "attempts": 0,
            "reduction_rows": 0,
            "interior_solves": 0,
            "interior_reused": False,
            "evictions": 0,
        }
        elapsed = {
            "screen": screen.get("decision_s", 0.0) if screen else 0.0,
            "snapshot": snapshot,
            "discovery": 0.0,
            "prepare": 0.0,
            "blocks": 0.0,
            "reduction": 0.0,
            "direct": 0.0,
            "fft": 0.0,
        }
        planning = perf_counter()
        source_screen = elapsed["screen"]
        elapsed["validation"] = planning - start - snapshot - source_screen
        decision, estimate = self._select(
            misses, unique_ts, previous, planning, stats, elapsed, planning - start
        )
        reduce = decision in ("estimated-reuse", "forced-reuse")
        split = state.split
        reason = (
            (split.reason if split else "") or state.reason
            if reduce or decision in ("structural-direct", "preparation-failed")
            else decision
        )
        ready = perf_counter()
        elapsed["discovery"] = ready - planning - elapsed["prepare"]
        elapsed["discovery"] -= elapsed["screen"] - source_screen
        transformed = None
        if not reduce and misses and op.grid is not None:
            tick = perf_counter()
            transformed = state.dense_grid(misses, self._budget)
            elapsed["fft"] = perf_counter() - tick
        unique = {}
        for q in reversed(orbits):
            row = hits.get(q)
            if row is None:
                row = self._solve(
                    q, unique_ts, stats, elapsed, prior.get(q), transformed, reduce, reason
                )
            if row_capacity and row[-1].method in ("schur", "interior"):
                # A rejected row ends with a dense answer or an abstention.
                self._answers[q] = row
                self._answers.move_to_end(q)
                if len(self._answers) > row_capacity:
                    self._answers.popitem(last=False)
                    stats["evictions"] += 1
            if len(unique_ts) != len(ts):
                by_threshold = dict(zip(unique_ts, row, strict=True))
                row = tuple(by_threshold[t] for t in ts)
            unique[q] = row
        rows = tuple(unique[q] for q in keys)
        state.history.observe(elapsed, stats, unique_ts)
        report = {
            "schema": "rhizo.spectral-reuse.v1",
            "operator": state.fingerprint,
            "units": op.units,
            "guard": op.guard,
            "effective_guard": state.guard,
            "policy": self._policy,
            "decision": decision,
            "cost": estimate,
            "plan": "cache" if not misses else (state.plan if reduce else "direct"),
            "used_grid_fft": transformed is not None,
            "reason": reason,
            "interface_sites": list(split.interface) if split else [],
            "forced_sites": list(split.forced) if split else [],
            "partition_reused": shared,
            "operator_reused": identical,
            "conjugate_or_repeat_hits": len(keys) - len(unique),
            "methods": dict(Counter(a.method for row in rows for a in row)),
            "misses": misses,
            "answer_hits": len(hits),
            "cached_answers": len(self._answers) * len(unique_ts),
            "unique_thresholds": len(unique_ts),
            "cache_bytes": self._cache_bytes(),
            "elapsed_s": elapsed,
            "snapshot_s": snapshot,
            "setup_s": ready - start,
            **stats,
        }
        end = perf_counter()
        report.update(query_s=end - ready, total_s=end - start)
        elapsed["other"] = end - start - sum(elapsed.values())
        return Scan(rows, report)
