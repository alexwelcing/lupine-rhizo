"""Post hoc, look for the two missing paired 13C crossings beyond t = 0.30."""

import numpy as np
from pencil import ROOT, mass, save, split
from predict import DM
from scipy.linalg import eigvalsh
from scipy.optimize import brentq


def outside():
    blocks = split("primary")[0]
    a, b = [mass([j]) / 1e6 for j in [6, 7]]

    def crossing(index):
        def difference(t):
            m = a + t * (b - a)
            m[3 * index : 3 * index + 3] += DM
            freq = [np.sqrt(eigvalsh(k, np.diag(m), subset_by_index=[14, 14])[0]) for k in blocks]
            return freq[0] - freq[1]

        return brentq(difference, 0.30, 1.0)

    return {str(i): crossing(i) for i in [0, 3]}


if __name__ == "__main__":
    save(ROOT / "paired.json", outside())
