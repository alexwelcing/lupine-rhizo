"""Cross-check a complex Bloch Hessian and cubic vertex against the real MD kernel."""

import io
import json
import subprocess
import sys
from pathlib import Path

import numpy as np
from cubic import A, derivatives, jac, masses, solve


def verify(executable):
    """Return numerical residuals. The executable must be built from sheet.cpp."""
    cmd = [
        str(Path(executable).resolve()),
        "8",
        "8",
        str(A),
        "2",
        "0.75",
        "60",
        "350",
        "250",
        "123",
        "1",
        "0",
    ]

    def forces(x, linear=False):
        raw = subprocess.check_output(
            [*cmd, str(int(linear))], input=" ".join(map(str, x.ravel())), text=True
        )
        out = np.loadtxt(io.StringIO(raw), skiprows=1)
        if out.shape != (128, 3) or not np.isfinite(out).all():
            raise ValueError("invalid force output")
        return out

    q = np.array([0.5, 0.25])
    mu = masses(507)[::2] / 1e6
    # The rectangular periods in units of the oblique 4 × 4 supercell are
    # (2,0) and (1,2). On both periods the selected phase factor is one.
    if not np.array_equal(np.array([[2, 0], [1, 2]]) @ q, np.ones(2)):
        raise ValueError("incommensurate wavevector")
    k, _, vq = solve(q, mu)
    v0 = jac((0.0, 0.0), mu)
    s, j, i = np.indices((2, 8, 8)).reshape(3, -1)
    ids = s * 16 + (i % 4) * 4 + j % 4
    root = np.sqrt(mu[ids])[:, None]
    phase = np.exp(2j * np.pi * (q[0] * (i // 4) + q[1] * (j // 4)))[:, None]
    if abs(phase.imag).max() < 0.99:
        raise ValueError("phase must exercise imaginary components")

    reference = forces(np.zeros((128, 3)))
    rng = np.random.default_rng(41238)
    out = []
    for _ in range(3):
        x = rng.normal(size=96) + 1j * rng.normal(size=96)
        y = rng.normal(size=96)
        wave = x.reshape(-1, 3)[ids] * phase / root
        probe = y.reshape(-1, 3)[ids] / root
        direct = -forces(wave.real, True) - 1j * forces(wave.imag, True)
        expected = (k @ x).reshape(-1, 3)[ids] * phase * root
        mismatch = float(abs(direct - expected).max())
        wrong = (k.conj() @ x).reshape(-1, 3)[ids] * phase * root
        wrong_sign = float(abs(direct - wrong).max())
        if not (mismatch < 1e-6 and wrong_sign > 0.1):
            raise ValueError("Bloch Hessian phase check failed")
        z = vq @ x
        cubic = np.einsum("abc,ia,ib,ic->", derivatives()[1], v0 @ y, z.conj(), z)
        if not (abs(cubic.imag) < 1e-8 and abs(cubic.real) > 1):
            raise ValueError("unreliable cubic test direction")
        checks = []
        for h in (1e-3, 1e-4):
            # The quadratic form on a conjugate pair is the sum of the real
            # and imaginary quadratic forms. Divide out the four repeated cells.
            measured = sum(
                -float((probe * (forces(h * t) + forces(-h * t) - 2 * reference)).sum())
                / (4 * h * h)
                for t in (wave.real, wave.imag)
            )
            relative = float(abs(measured - cubic.real) / abs(cubic.real))
            if not relative < (1e-4 if h == 1e-3 else 2e-6):
                raise ValueError("cubic force curvature mismatch")
            checks.append({"step": h, "finite_difference": measured, "relative_error": relative})
        out.append(
            {
                "max_force_error_eV_per_A": mismatch,
                "wrong_q_max_error_eV_per_A": wrong_sign,
                "vertex": float(cubic.real),
                "checks": checks,
            }
        )
    return {"code": 507, "seed": 41238, "q": q.tolist(), "directions": out}


if __name__ == "__main__":
    print(json.dumps(verify(sys.argv[1]), indent=2, allow_nan=False))
