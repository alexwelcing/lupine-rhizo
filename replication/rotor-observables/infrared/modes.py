"""Mass-normalized harmonic vectors in both C2 sectors. Poses from the parent study."""

import numpy as np
from scipy.linalg import eigh

TARGET = 14  # zero-based, rigid modes included
CASES = {"initial": 6, "final": 7}
SCALES = {"primary": 0.001, "half": 0.0005}


def vectors(study, pose, j):
    blocks, clean, _ = study.split(pose)
    mass = study.mass([j]) / 1e6
    metric = np.diag(mass)
    identity = np.eye(39)
    sector = {}
    for i, (name, sign, rigid) in enumerate((("even", 1, 2), ("odd", -1, 4))):
        vals, u = eigh(blocks[i], metric, driver="gvd")
        u *= np.where(u[np.argmax(abs(u), axis=0), np.arange(39)] >= 0, 1, -1)
        lift = np.vstack([identity, sign * np.diag(study.SIGNS)]) / np.sqrt(2.0)
        cart = lift @ u
        study.require(
            np.max(abs(cart.T @ (np.tile(mass, 2)[:, None] * cart) - identity)) < 1e-9,
            "mass normalization",
        )
        sector[name] = (
            np.sqrt(np.maximum(vals[rigid:], 0)),
            cart[:, rigid:],
            TARGET - rigid,
        )
    # The independent reference retains the small raw symmetry defect.
    vals, full = eigh(clean, np.diag(np.tile(mass, 2)), driver="gvd")
    study.require(np.max(abs(vals[:6])) < 1e-4 and vals[6] > 0, "rigid modes")
    return sector, np.sqrt(vals[6:]), full[:, 6:]
