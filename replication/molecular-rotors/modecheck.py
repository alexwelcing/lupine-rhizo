"""Independent vibrational spectrum by Cartesian momentum elimination."""

import math

import numpy as np
from scipy import linalg

MASS = {1: 1.008, 6: 12.011, 7: 14.007}
THZ = math.sqrt(1.602176634e-19 / (1e-20 * 1.66053906660e-27)) / (math.tau * 1e12)
CM_PER_THZ = 1e10 / 299792458.0


def _real_array(z):
    if np.iscomplexobj(z):
        raise ValueError("Complex input")
    out = np.asarray(z, dtype=np.float64)
    if not np.isfinite(out).all():
        raise ValueError("Nonfinite input")
    return out


def _eliminate(x, mass):
    # C u = 0 means zero total linear and angular momentum for velocities u.
    d = x.size
    r = x - np.average(x, axis=0, weights=mass)
    inertia = np.eye(3) * (mass @ (r * r).sum(axis=1)) - (r.T * mass) @ r
    moments = linalg.eigvalsh(inertia)
    if moments[0] <= 1e-12 * moments[-1]:
        raise ValueError("Expected a nonlinear molecule with six rigid motions")
    constraints = np.zeros((6, d))
    for i, (m, (a, b, c)) in enumerate(zip(mass, r, strict=True)):
        sl = slice(3 * i, 3 * i + 3)
        constraints[:3, sl] = np.eye(3) * m
        constraints[3:, sl] = m * np.array([[0, -c, b], [c, 0, -a], [-b, a, 0]])
    constraints /= np.linalg.norm(constraints, axis=1, keepdims=True)
    # Pivot on individual Cartesian coordinates, then solve for six of them.
    perm = linalg.qr(constraints, pivoting=True, mode="economic")[2]
    dependent, free = perm[:6], perm[6:]
    basis = np.zeros((d, d - 6))
    basis[free] = np.eye(d - 6)
    basis[dependent] = linalg.solve(constraints[:, dependent], -constraints[:, free])
    residual = float(np.max(np.abs(constraints @ basis)))
    if residual > 1e-10:
        raise ArithmeticError("Unresolved momentum constraints")
    return basis, residual


def inspect_state(x, numbers, hessian):
    """Return the vibrational spectrum of one isolated nonlinear H/C/N geometry.

    Input uses Å, integer atomic numbers and eV/Å² in site-major Cartesian order.
    Report literal signs and the log product of positive cycle frequencies in THz.
    No assumption about minimum versus saddle enters the projection.
    """
    x = _real_array(x)
    z = np.asarray(numbers)
    hessian = _real_array(hessian)
    if z.ndim != 1 or z.dtype.kind not in "iu" or len(z) < 3:
        raise ValueError("Expected integer atomic numbers")
    if not np.isin(z, tuple(MASS)).all():
        raise ValueError("Only H, C and N masses are specified")
    if x.shape != (len(z), 3) or hessian.shape != (x.size, x.size):
        raise ValueError("Inconsistent coordinates, species or Cartesian stiffness")
    mass = np.array([MASS[int(a)] for a in z])
    basis, residual = _eliminate(x, mass)
    reduced = basis.T @ (0.5 * hessian + 0.5 * hessian.T) @ basis
    metric = basis.T @ (np.repeat(mass, 3)[:, None] * basis)
    w = linalg.eigvalsh((reduced + reduced.T) / 2, (metric + metric.T) / 2, driver="gvd")
    if not np.isfinite(w).all():
        raise ArithmeticError("Nonfinite spectrum")
    pos = w[w > 0]
    lowest = math.copysign(math.sqrt(abs(w[0])) * THZ * CM_PER_THZ, w[0])
    return {
        "values": w.tolist(),
        "negative": int(np.count_nonzero(w < 0)),
        "positive": len(pos),
        "log_product": math.fsum(math.log(math.sqrt(v) * THZ) for v in pos),
        "lowest_cm": lowest,
        "min_abs": float(np.min(np.abs(w))),
        "constraint_residual": residual,
    }
