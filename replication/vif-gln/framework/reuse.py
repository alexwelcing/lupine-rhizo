"""Reuse the interior eigenspace of an image-labeled contact model across q."""

from collections import defaultdict
from typing import NamedTuple

import numpy as np
from model import full_matrix

GUARD = 1e-9


class WindingError(ValueError):
    """The interior contains a cycle with a nonzero lattice translation."""


class Count(NamedTuple):
    below: int | None
    method: str
    margin: float


def image_gauge(n, edges, interior):
    """Find integer site labels satisfying g[j] = g[i] + R on every interior edge."""
    adj = defaultdict(list)
    for i, j, r in edges:
        if interior[i] and interior[j]:
            adj[i].append((j, r))
            adj[j].append((i, -r))
    g = np.zeros((n, 3), dtype=np.int64)
    seen = set()
    for start in np.flatnonzero(interior):
        if start in seen:
            continue
        seen.add(start)
        stack = [start]
        while stack:
            i = stack.pop()
            for j, r in adj[i]:
                proposed = g[i] + r
                if j not in seen:
                    g[j] = proposed
                    seen.add(j)
                    stack.append(j)
                elif not np.array_equal(g[j], proposed):
                    raise WindingError(f"Cycle shift {tuple(map(int, proposed - g[j]))}")
    return g


def check_hermitian(matrix):
    if not np.isfinite(matrix).all() or np.max(np.abs(matrix - matrix.conj().T)) > GUARD:
        raise ValueError("Non-finite or non-Hermitian matrix")


class InteriorCounter:
    """Fixed model and site partition. Rebuild after any change to either."""

    def __init__(self, model, interface):
        self.model = model
        _, mass, i, j, image, k = model
        n = len(mass)
        if not (
            mass.ndim == 1 and np.isrealobj(mass) and np.isfinite(mass).all() and np.all(mass > 0)
        ):
            raise ValueError("Masses must be finite and positive")
        if not (
            k.shape == (len(i), 3, 3)
            and np.isrealobj(k)
            and np.isfinite(k).all()
            and np.array_equal(k, k.transpose(0, 2, 1))
        ):
            raise ValueError("Expected real symmetric spring blocks")
        if (
            i.shape != j.shape
            or i.ndim != 1
            or any(
                not np.issubdtype(x.dtype, np.integer) or np.any(x < 0) or np.any(x >= n)
                for x in (i, j)
            )
        ):
            raise ValueError("Invalid contact site labels")
        if image.shape != (len(i), 3) or not np.issubdtype(image.dtype, np.signedinteger):
            raise ValueError("Expected signed integer triples for lattice shifts")
        # Traverse sums may involve n edges and their reversals. Reject values
        # that can overflow the signed label arithmetic.
        limit = np.iinfo(np.int64).max // (2 * n + 1)
        if np.any(image < -limit) or np.any(image > limit):
            raise ValueError("Image outside safe integer range")
        image = image.astype(np.int64, copy=False)
        if (
            interface.dtype != bool
            or interface.shape != (n,)
            or interface.all()
            or not interface.any()
        ):
            raise ValueError("Expected a nonempty proper set of interface sites")
        self.fallback = None
        try:
            g = image_gauge(n, zip(i, j, image, strict=True), ~interface)
        except WindingError:
            self.fallback = "winding"
            return
        self.gauge = g
        # The interface has gauge zero. Slice its self block and the whole
        # interior at Gamma. The off-site contributions vary with phase.
        gamma = full_matrix(model, np.zeros(3)).real
        a = np.flatnonzero(np.repeat(interface, 3))
        c = np.flatnonzero(np.repeat(~interface, 3))
        self.central = gamma[np.ix_(c, c)]
        self.levels, v = np.linalg.eigh(self.central)
        residual = self.central @ v - v * self.levels
        if np.linalg.norm(residual) > GUARD or np.linalg.norm(v.T @ v - np.eye(len(c))) > GUARD:
            self.fallback = "interior-residual"
            return

        # Assemble the A and B Laurent coefficients from image-labeled edges.
        # Unlike extracting all of A at Gamma this retains interface winding.
        na, nc = len(a), len(c)
        ai = np.cumsum(interface) - 1
        ci = np.cumsum(~interface) - 1
        coeff = defaultdict(lambda: np.zeros((na, na + nc)))
        origin = coeff[(0, 0, 0)]

        def sl(index):
            return slice(3 * index, 3 * index + 3)

        def add(u, w, offset, spring):
            if not interface[u]:
                return
            rows = sl(ai[u])
            cols = sl(ai[w] if interface[w] else na // 3 + ci[w])
            origin[rows, rows] += spring / mass[u]
            coeff[tuple(offset)][rows, cols] -= spring / np.sqrt(mass[u] * mass[w])

        for u, w, offset, spring in zip(i, j, image + g[i] - g[j], k, strict=True):
            add(u, w, offset, spring)
            add(w, u, -offset, spring)
        self.offsets = np.array(list(coeff))
        values = np.stack(list(coeff.values()))
        self.A = values[:, :, :na]
        # Store B(q)V, so all shifts use this same basis.
        self.Y = values[:, :, na:] @ v

    def blocks(self, q):
        phase = np.exp(2j * np.pi * (self.offsets @ q))
        return (
            np.einsum("i,ijk->jk", phase, self.A),
            np.einsum("i,ijk->jk", phase, self.Y),
        )

    def evaluate(self, q, thresholds):
        """Count below each threshold. Use at most one full eigensolve per q."""
        q = np.asarray(q, dtype=float)
        if q.shape != (3,) or not np.isfinite(q).all():
            raise ValueError("Expected three finite reciprocal coordinates")
        full = None

        def direct(t, reason):
            nonlocal full
            if full is None:
                d = full_matrix(self.model, q)
                check_hermitian(d)
                full = np.linalg.eigvalsh(d)
            gap = float(np.min(abs(full - t)))
            if gap <= GUARD:
                return Count(None, "unresolved", gap)
            return Count(int(np.sum(full < t)), "full-" + reason, gap)

        if not self.fallback:
            a, y = self.blocks(q)
        counts = []
        for t in thresholds:
            if not np.isfinite(t):
                raise ValueError("Expected finite thresholds")
            if self.fallback:
                counts.append(direct(t, self.fallback))
                continue
            delta = self.levels - t
            gap = np.min(abs(delta))
            if gap <= GUARD:
                counts.append(direct(t, "interior-pole"))
                continue
            solve = y / delta
            s = a - t * np.eye(len(a)) - solve @ y.conj().T
            if not np.isfinite(s).all() or np.max(np.abs(s - s.conj().T)) > GUARD:
                counts.append(direct(t, "schur-residual"))
                continue
            levels = np.linalg.eigvalsh((s + s.conj().T) / 2)
            # In exact arithmetic this bounds the full shifted spectral gap
            # from below using the norm of the inverse congruence factor.
            margin = min(gap, np.min(abs(levels))) / (1 + np.linalg.norm(solve)) ** 2
            if margin <= GUARD:
                counts.append(direct(t, "small-margin"))
                continue
            below = int(np.sum(delta < 0) + np.sum(levels < 0))
            counts.append(Count(below, "schur", float(margin)))
        return counts
