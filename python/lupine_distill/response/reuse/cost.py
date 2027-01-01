"""Session-local estimates of the cost of a guarded count, in seconds.

Cold priors describe dense CPU kernels, not speed guarantees. Replace them
with observations of actual work, without timing an unused competing solve.
Only economics uses timings. The numerical acceptance tests stay independent.
"""

from __future__ import annotations

from dataclasses import dataclass
from math import floor


@dataclass
class History:
    """Measurements for one operator layout. No timing-dependent result enters the cache."""

    direct: float | None = None
    blocks: float | None = None
    shift: float | None = None
    setup: float | None = None
    attempts: float | None = None
    thresholds: tuple = ()
    fallback_rate: float | None = None

    def for_new_values(self):
        """Transfer kernel timings on identical support, never the acceptance history."""
        return History(direct=self.direct, blocks=self.blocks, shift=self.shift, setup=self.setup)

    def observe(self, elapsed, stats, thresholds):
        # Use a short moving average. Count a failed Schur attempt AND its dense solve.
        def update(old, measurement):
            return measurement if old is None else 0.5 * (old + measurement)

        if stats["full_solves"]:
            self.direct = update(
                self.direct, (elapsed["direct"] + elapsed["fft"]) / stats["full_solves"]
            )
        if stats["reduction_rows"]:
            self.blocks = update(self.blocks, elapsed["blocks"] / stats["reduction_rows"])
            self.shift = update(self.shift, elapsed["reduction"] / stats["attempts"])
            if self.thresholds != thresholds:
                self.attempts = self.fallback_rate = None
                self.thresholds = thresholds
            self.attempts = update(self.attempts, stats["attempts"] / stats["reduction_rows"])
            self.fallback_rate = update(
                self.fallback_rate, stats["fallback_q"] / stats["reduction_rows"]
            )
        if stats["interior_solves"] and stats["reduction_rows"]:
            self.setup = update(self.setup, elapsed["prepare"])

    def forecast(
        self,
        *,
        n,
        b,
        edges,
        offsets,
        misses,
        thresholds,
        ready,
        basis_available,
        common_s,
        discovery_s,
    ):
        """Compare a fresh solve per missing orbit against preparation plus shifts.

        Inputs n and b are coordinate dimensions. Work scales as n³ for a full
        spectrum, c³ for interior eigenvectors, b*c² per projected coefficient,
        b²*c and b³ per shifted Schur test. Include allocation and Python costs
        on small problems. Cold coefficients below are approximate nanoseconds.
        """
        c = n - b
        k = len(thresholds)
        dense = (
            self.direct
            if self.direct is not None
            else (55_000 + 220 * edges + 9 * n * n + 0.5 * n**3) * 1e-9
        )
        project = (120_000 + 5_000 * edges + 0.12 * offsets * b * c * c) * 1e-9
        setup = self.setup if self.setup is not None else project + 0.55e-9 * c**3
        if ready:
            setup = 0.0
        elif basis_available:
            setup = project

        blocks = (
            self.blocks
            if self.blocks is not None
            else ((40_000 + 4 * offsets * b * n) * 1e-9 if b else 0.0)
        )
        shift = (
            self.shift
            if self.shift is not None
            else ((65_000 + 12 * b * c + 0.35 * b * b * c + 0.5 * b**3) * 1e-9 if b else 8e-6)
        )
        observed = self.thresholds == thresholds and self.fallback_rate is not None
        # Cold risk reserve: 1% per shift, capped at one dense solve per q.
        risk = self.fallback_rate if observed else min(1.0, 0.01 * k)
        tries = self.attempts if observed else k
        # A failed attempt still pays a dense solve. Only its remaining
        # thresholds need dense gap/count tests. Cold pricing reserves a whole row.
        count = 8e-6
        remainder = (k - tries + risk) if observed else k * risk
        reduced = blocks + tries * shift
        fallback = risk * dense + remainder * count
        direct = dense + k * count
        delta = direct - (reduced + fallback)
        paid = common_s + discovery_s
        return {
            "common_s": common_s,
            "discovery_s": discovery_s,
            "direct_s": paid + misses * direct,
            "reuse_s": paid + setup + misses * (reduced + fallback),
            "direct_without_discovery_s": common_s + misses * direct,
            "setup_s": setup,
            "direct_per_q_s": direct,
            "reduced_per_q_s": reduced,
            "attempts_per_q": tries,
            "fallback_fraction": risk,
            "expected_fallback_s": misses * fallback,
            # A fresh session would have to justify discovery too. The
            # current one has already spent it, so only setup remains avoidable.
            "break_even_misses": floor((discovery_s + setup) / delta) + 1 if delta > 0 else None,
            "remaining_break_even_misses": floor(setup / delta) + 1 if delta > 0 else None,
            "learned_direct": self.direct is not None,
            "learned_reduction": self.shift is not None,
            "learned_setup": self.setup is not None and not ready and not basis_available,
            "learned_fallback": observed,
        }


@dataclass
class DirectTiming:
    """One bounded timing record. It never authorizes numerical reuse."""

    shape: tuple = ()
    seconds: float = 0.0
    per_solve: float = 0.0
    samples: int = 0
    fingerprint: str = ""

    def observe(self, report):
        quote = report["screen"]
        shape = tuple(quote["shape"])
        total = report["total_s"] - report["preflight_s"]
        solve = report["elapsed_s"]["direct"] / report["full_solves"]
        if self.shape == shape:
            total = (total + self.seconds) / 2
            solve = (solve + self.per_solve) / 2
        else:
            self.shape, self.samples = shape, 0
        self.seconds, self.per_solve = total, solve
        self.samples += 1
        self.fingerprint = report["operator"]


def search_quote(
    sites, edges, misses, thresholds, *, needs_snapshot, timing=None, fingerprint=None
):
    """Cheap cold-start screen. No graph, gauge, matrix or training labels.

    Sample plausible interface sizes under a favorable single Fourier mode.
    The cheapest sample is a heuristic, not a mathematical lower bound.
    Compare against direct from the same input boundary. Require headroom
    because there is no verified separator or measured fallback rate yet.
    """
    shape = (sites, edges, misses, len(thresholds))
    measured = timing is not None and timing.shape == shape and needs_snapshot
    prior = History(direct=timing.per_solve if measured else None)
    conversion = (7.5e-6 * edges) if needs_snapshot else 0.0
    discovery = 1.5e-6 * edges
    sizes = {0, sites // 8, sites // 4, sites // 2, 3 * sites // 4}
    quotes = (
        prior.forecast(
            n=3 * sites,
            b=3 * width,
            edges=edges,
            offsets=1,
            misses=misses,
            thresholds=thresholds,
            ready=False,
            basis_available=False,
            common_s=0.0,
            discovery_s=0.0,
        )
        for width in sizes
    )
    best = min(quotes, key=lambda item: item["reuse_s"])
    search = conversion + discovery + best["reuse_s"]
    direct = timing.seconds if measured else best["direct_s"]
    # Recurrence only affects permission to investigate. Test sensitivity
    # to one more similar batch, including another snapshot. The subsequent
    # factorization decision must still pay for itself on current misses.
    repeated = measured and fingerprint is not None and fingerprint == timing.fingerprint
    horizon = 2 if repeated else 1
    search_budget = search + (horizon - 1) * (conversion + best["reuse_s"] - best["setup_s"])
    direct_budget = direct * horizon
    reserve = 0.20 * direct_budget
    return {
        "shape": list(shape),
        "timing_samples": timing.samples if measured else 0,
        "priced_batches": horizon,
        "search_budget_s": search_budget,
        "direct_budget_s": direct_budget,
        "action": "search" if misses > 1 and search_budget + reserve < direct_budget else "direct",
        "misses": misses,
        "thresholds": len(thresholds),
        "edges": edges,
        "conversion_s": conversion,
        "partition_s": discovery,
        "best_sample_s": best["reuse_s"],
        "search_s": search,
        "direct_s": direct,
        "reserve_s": reserve,
    }
