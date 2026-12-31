"""First-order splitting of an isolated opposite-parity doublet."""

import numpy as np
from pencil import ROOT, SIGNS, full, mass, require, save, split
from scipy.linalg import eigh
from scipy.optimize import brentq

DM = 1.003355


def forecast():
    blocks = split("primary")[0]
    m0, m1 = [mass([j]) / 1e6 for j in [6, 7]]

    def pair(t):
        metric = np.diag(m0 + t * (m1 - m0))
        return [eigh(k, metric, subset_by_index=[14, 14]) for k in blocks]

    def difference(t):
        p, q = pair(t)
        return float(p[0][0] - q[0][0])

    center = brentq(difference, 0, 1, xtol=1e-14)
    even, odd = pair(center)
    nu = float(np.sqrt(even[0][0]))
    m = np.tile(m0 + center * (m1 - m0), 2)
    modes = np.vstack(
        [np.column_stack([even[1], odd[1]]), SIGNS[:, None] * np.column_stack([even[1], -odd[1]])]
    ) / np.sqrt(2)
    np.testing.assert_allclose(modes.T @ (m[:, None] * modes), np.eye(2), atol=1e-12)
    k = full(blocks)
    values = np.sqrt(eigh(k, np.diag(m), eigvals_only=True, subset_by_index=[27, 30]))
    np.testing.assert_allclose(values[1:3], nu, atol=1e-8, rtol=0)
    isolation = float(min(nu - values[0], values[3] - nu))
    slope = -nu / 2 * modes.T @ (np.tile(m1 - m0, 2)[:, None] * modes)
    ds = slope[0, 0] - slope[1, 1]
    require(
        abs(slope[0, 1]) < 1e-10 and abs(ds) > 1e-6 and isolation > 1e-3,
        "not isolated and transverse",
    )
    sites = []
    for i in range(6):
        a, b = modes[3 * i : 3 * i + 3].T
        baseline = np.linalg.norm(a) * np.linalg.norm(b)
        sites.append(
            {
                "site": i,
                "gap": nu * DM * abs(a @ b),
                "motion": nu * DM * baseline,
                "abs_cosine": abs(a @ b) / baseline,
                "t": center + nu * DM / 2 * (a @ a - b @ b) / ds,
            }
        )
    return {
        "t": center,
        "frequency": nu,
        "clearance": isolation,
        "slopes": slope.diagonal().tolist(),
        "sites": sites,
    }


if __name__ == "__main__":
    save(ROOT / "prediction.json", forecast())
