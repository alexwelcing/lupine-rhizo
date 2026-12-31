"""Immutable real Fourier coefficients in mass-weighted Cartesian coordinates."""

from __future__ import annotations

from dataclasses import dataclass
from hashlib import sha256
from math import fsum
from typing import NamedTuple

import numpy as np

Edge = tuple[int, int, int, int, int]


def real_array(values):
    a = np.asarray(values)
    if a.dtype.kind not in "iuf" or not np.isfinite(a).all():
        raise ValueError("Expected finite real data")
    a = a.astype(np.float64, copy=False)
    if not np.isfinite(a).all():
        raise ValueError("Data outside float64 range")
    return a


def request_arrays(qs, thresholds):
    """Use the same finite, fractional query domain for every execution route."""
    points, ts = real_array(qs), real_array(thresholds)
    if points.ndim != 2 or points.shape[1] != 3 or not len(points) or np.any(abs(points) > 1):
        raise ValueError("Expected fractional wavevectors in [-1,1], shape (n,3)")
    if ts.ndim != 1 or not len(ts):
        raise ValueError("Expected a nonempty threshold vector")
    return points, ts


def validate_scale(units, guard):
    if not isinstance(units, str) or not units.strip():
        raise ValueError("Spectral units required")
    if type(guard) not in (int, float) or not 0 < guard < float("inf"):
        raise ValueError("Expected a positive, finite spectral guard")


class Springs(NamedTuple):
    """One record per undirected contact. The image applies to the j endpoint."""

    symbols: tuple[str, ...]
    masses: np.ndarray
    i: np.ndarray
    j: np.ndarray
    image: np.ndarray
    stiffness: np.ndarray


def spring_arrays(model: Springs):
    """Validate undirected contacts before expanding them into coefficient blocks."""
    symbols, masses, i, j, image, stiffness = model
    n = len(symbols)
    m, k = real_array(masses), real_array(stiffness)
    i, j, r = map(np.asarray, (i, j, image))
    if m.shape != (n,) or np.any(m <= 0):
        raise ValueError("Invalid masses")
    if (
        i.ndim != 1
        or j.shape != i.shape
        or any(a.dtype.kind not in "iu" or np.any(a < 0) or np.any(a >= n) for a in (i, j))
    ):
        raise ValueError("Invalid spring endpoints")
    if r.dtype.kind != "i" or r.shape != (len(i), 3) or np.any(r == np.iinfo(r.dtype).min):
        raise ValueError("Expected signed cell shifts")
    if k.shape != (len(i), 3, 3) or not np.array_equal(k, k.transpose(0, 2, 1)):
        raise ValueError("Expected symmetric spring tensors")
    i, j, r = (v.astype(np.int64, copy=False) for v in (i, j, r))
    return m, i, j, r, k


def spring_blocks(m, i, j, k):
    """Mass-normalized on-site terms and the symmetric cross term per spring."""
    with np.errstate(over="raise", divide="raise", invalid="raise"):
        cross = -k / np.sqrt(m[i] * m[j])[:, None, None]
        return k / m[i, None, None], k / m[j, None, None], cross


@dataclass(frozen=True, slots=True)
class Operator:
    """D_ij(q) = sum_R K_ij(R) exp(+2 pi i q.R), with real 3 x 3 K.

    Construct with from_blocks, from_springs or from_grid. A snapshot owns its
    coefficients as bytes. Neither edits to source arrays nor NumPy view
    metadata can change a prepared calculation.
    """

    sites: int
    edges: tuple[Edge, ...]
    _data: bytes
    units: str
    guard: float
    grid: tuple[int, int, int] | None = None

    def __post_init__(self):
        if type(self.sites) is not int or self.sites < 1:
            raise ValueError("Invalid site count")
        validate_scale(self.units, self.guard)
        if self.grid is not None and (
            not isinstance(self.grid, tuple)
            or len(self.grid) != 3
            or any(type(k) is not int or k < 1 for k in self.grid)
        ):
            raise ValueError("Expected three positive grid dimensions")
        if not isinstance(self.edges, tuple) or not isinstance(self._data, bytes):
            raise ValueError("Expected immutable coefficient storage")
        if len(self._data) != 72 * len(self.edges) or not np.isfinite(self.blocks).all():
            raise ValueError("Invalid block data")
        for edge in self.edges:
            if (
                not isinstance(edge, tuple)
                or len(edge) != 5
                or any(type(v) is not int for v in edge)
            ):
                raise ValueError("Expected integer (i,j,Rx,Ry,Rz)")
            i, j, *r = edge
            if not (0 <= i < self.sites and 0 <= j < self.sites):
                raise ValueError("Index outside site list")
            if max(map(abs, r)) > (2**52 - 1) // (2 * self.sites + 1):
                raise ValueError("Cell shift exceeds exact integer range")
        if len(set(self.edges)) != len(self.edges):
            raise ValueError("Use from_blocks to combine repeated translations")

    @property
    def blocks(self):
        return np.frombuffer(self._data, dtype="<f8").reshape(-1, 3, 3)

    @property
    def support(self):
        return self.sites, self.grid, self.edges

    @property
    def fingerprint(self):
        h = sha256(repr(("rhizo.periodic.v1", self.support, self.units, self.guard)).encode())
        h.update(self._data)
        return h.hexdigest()

    @classmethod
    def from_blocks(cls, sites, edges, blocks, *, units, guard, grid=None):
        """Supply both directions, including self terms, already mass-normalized."""
        keys = np.asarray(edges)
        values = real_array(blocks)
        if keys.ndim != 2 or keys.shape[1] != 5 or keys.dtype.kind not in "iu":
            raise ValueError("Expected an integer edge table with five columns")
        if values.shape != (len(keys), 3, 3):
            raise ValueError("Expected a Cartesian block for each translation")
        grouped = {}
        for key, value in zip(keys.tolist(), values, strict=True):
            grouped.setdefault(tuple(key), []).append(value)
        # Cancellation can change even the graph. Sum repeated contributions
        # accurately before deciding whether a coefficient is exactly zero.
        combined = {}
        for edge, group in grouped.items():
            if len(group) == 1:
                combined[edge] = group[0]
            else:
                combined[edge] = np.array(
                    [fsum(column) for column in np.reshape(group, (-1, 9)).T]
                ).reshape(3, 3)
        # Never prune a small interaction to get a more convenient graph.
        support = tuple(sorted(e for e, v in combined.items() if np.any(v)))
        data = np.asarray([combined[e] for e in support], dtype="<f8").tobytes()
        return cls(sites, support, data, units, guard, grid)

    @classmethod
    def from_springs(cls, model: Springs, *, units="dimensionless", guard=1e-9):
        m, i, j, r, k = spring_arrays(model)
        zero = np.zeros_like(r)
        keys = np.vstack(
            [
                np.column_stack(group)
                for group in [(i, i, zero), (j, j, zero), (i, j, r), (j, i, -r)]
            ]
        )
        left, right, cross = spring_blocks(m, i, j, k)
        values = np.concatenate((left, right, cross, cross))
        return cls.from_blocks(len(m), keys, values, units=units, guard=guard)

    @classmethod
    def from_grid(cls, phi, *, units, guard):
        """Rectangular image response from source at index zero (negative FFT sign).

        Only commensurate q are defined. No interpolation, folding of new
        off-mesh samples, or extra mass normalization.
        """
        a = real_array(phi)
        if a.ndim != 5 or a.shape[-1] != a.shape[-2] or a.shape[-1] % 3 or min(a.shape) < 1:
            raise ValueError("Expected (nx,ny,nz,3N,3N) force blocks")
        grid = a.shape[:3]
        n = a.shape[-1] // 3
        blocks = a.reshape(*grid, n, 3, n, 3)
        x, y, z, i, j = np.nonzero(np.any(blocks, axis=(4, 6)))
        shifts = np.column_stack((x, y, z))
        shifts = np.where(2 * shifts > grid, np.array(grid) - shifts, -shifts)
        return cls.from_blocks(
            n,
            np.column_stack((i, j, shifts)),
            blocks[x, y, z, i, :, j, :],
            units=units,
            guard=guard,
            grid=grid,
        )

    def canonical(self, q):
        """Real coefficients imply conjugacy at opposite q, hence identical spectra."""
        if self.grid is not None:
            index = np.rint(q * self.grid)
            if not np.array_equal(index / self.grid, q):
                raise ValueError("Off-grid q for a finite response")
            positive = (index % self.grid) / self.grid
            negative = ((-index) % self.grid) / self.grid
        else:
            positive, negative = q, -q
        return min(tuple(positive.tolist()), tuple(negative.tolist()))
