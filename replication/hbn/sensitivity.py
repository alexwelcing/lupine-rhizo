"""Vary how the acoustic sum rule is restored, keeping the electronic records fixed."""

import numpy as np
from dispersion import cartesian, stars, symmetry_residual
from information import TWINS
from lattice import CONV, ROOT, freq, masses, matrices, require, save, split
from raman import gamma


def audit(name):
    raw = cartesian(stars(ROOT / "qe" / name))
    # Subtract the sum over all partners as a block onsite correction.
    blocks = raw.reshape(32, 2, 32, 2).sum(2)
    symmetric = (blocks + blocks.transpose(0, 2, 1)) / 2
    onsite = raw.copy()
    for i, d in enumerate(symmetric):
        onsite[2 * i : 2 * i + 2, 2 * i : 2 * i + 2] -= d
    x = np.tile(np.eye(2), (32, 1))
    require(abs(onsite @ x).max() < 1e-6 and symmetry_residual(onsite) < 1e-4, "onsite")
    # Restore the mirror after numerical print precision, as in the primary route.
    from lattice import clean

    tests = {"projected": matrices(name)[0], "onsite": clean(onsite, 4, {})[0]}
    output = {}
    for kind, k in tests.items():
        u = np.zeros((64, 2))
        u[:32:2, 0] = u[32::2, 1] = 0.25
        fields = []
        for (a, b), j in zip(TWINS, [52, 45], strict=True):
            fields.append(abs(float(freq(k, masses(a))[j] - freq(k, masses(b))[j])))

        def counts(a, b, q, k=k):
            return [(split(k, masses(c)) < q).sum(1).tolist() for c in [a, b]]

        natural = gamma(u.T @ k @ u / CONV, 0.801)
        # Post hoc stability interval. Below the first upper neighbor and
        # above the last lower neighbor, all four prescribed counts hold.
        endpoints = np.array([split(k, masses(c)) for c in (17767, 19909)])
        ix = np.array([[22, 24], [23, 23]])

        def limits(w, indices):
            return [
                float(np.take_along_axis(w, (indices - 1)[..., None], axis=2).max()),
                float(np.take_along_axis(w, indices[..., None], axis=2).min()),
            ]

        span = limits(endpoints, ix)
        output[kind] = {
            "threshold_interval": span,
            "relative_interval": [v / natural for v in span],
            "gamma_natural": natural,
            "gaps": fields,
            "primary": counts(7573, 15026, 1351),
            "secondary": counts(17767, 19909, 1325),
        }
    return output


if __name__ == "__main__":
    save("sensitivity.json", {m: audit(m) for m in ["pbe", "coarse", "fine"]})
