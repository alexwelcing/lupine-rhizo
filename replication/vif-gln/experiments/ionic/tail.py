"""Prospective reciprocal tail cap for a second fixed-charge geometry."""

from math import pi, sqrt, erfc, fsum, exp
import numpy as np
from split import KE, FLUORITE, fluorite, plan, cost, real_coded, reciprocal, need


def bound(q, box, radius):
    # Bound the Gaussian sum beyond a sphere by summing a finite cube,
    # then use a union bound over the three uncovered coordinate tails.
    m = 22
    need(0 < radius <= m and q.sum() == 0 and np.isfinite(q).all(), "Unsupported tail input")
    b = (pi / (box.alpha * box.side)) ** 2
    a = np.arange(-m, m + 1) ** 2
    norms = a[:, None, None] + a[None, :, None] + a[None, None, :]
    shells = np.bincount(norms.ravel())
    finite = fsum(int(count) * exp(-b * j) for j, count in enumerate(shells) if j > radius**2)
    exterior = 3 * sqrt(pi / b) * erfc(m * sqrt(b)) * (1 + sqrt(pi / b)) ** 2
    charge = max(abs(q) * (sum(abs(q)) - abs(q)))
    return float(4 * pi * KE / box.side**3 * charge * (finite + exterior))


def choose(q, box, tolerance=1e-8):
    return next((r for r in range(1, 17) if bound(q, box, r) < tolerance), None)


def transfer(folder):
    def peak(z):
        need(np.isfinite(z).all(), "Nonfinite fluorite response")
        return float(np.abs(z).max())

    x, q = fluorite()
    box = FLUORITE
    need(len(x) == 93 and q.sum() == 0, "Test cell changed")
    radius = choose(q, box)
    need(choose(q, box, 1e-100) is None, "Refusal control failed")
    if radius is None:
        return dict(transfer_met=False, reason="No certified radius")
    local = real_coded(x, q, True, box)
    k = reciprocal(x, q, radius, box)
    remainder = peak(k - reciprocal(x, q, 16, box))
    cap = bound(q, box, radius)

    def read(name):
        with np.load(folder / name, allow_pickle=False) as z:
            h = z["reference"]
            need(h.shape == (x.size, x.size), "Reference size")
            return h

    full = read("transfer.npz")
    short = read("transfer-local.npz")
    errors = dict(
        real=peak(local - short), reciprocal=peak(k - (full - short)), total=peak(local + k - full)
    )
    coarse = peak(local + reciprocal(x, q, 4, box) - full)
    return dict(
        transfer_met=bool(max(errors.values()) <= 1e-8 and remainder <= cap + 1e-11),
        radius=radius,
        bound=cap,
        previous_bound=bound(q, box, radius - 1),
        residual_to_16=remainder,
        max_abs=errors,
        coarse=coarse,
        scipy=peak(real_coded(x, q, False, box) + k - full),
        real_column_calls=cost(plan(x, box)[1]),
        entries=x.size**2,
        abstention_checked=True,
    )
