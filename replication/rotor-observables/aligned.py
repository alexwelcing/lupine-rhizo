"""Post hoc zero-point comparison of all indexed H/D patterns in a carbon-matched frame."""

from itertools import product

import numpy as np
from pencil import BASE, DEUTERIUM, PROTIUM, ROOT, full, require, save, split
from transfer import HALF_HC, matches


def enumerate_patterns():
    import json

    energies = json.loads((ROOT / "inputs" / "electronic.json").read_text())
    electronic = (energies["trans"]["energy_eV"] - energies["cis"]["energy_eV"]) * 23.060547830619
    order = np.array(matches()["permutation"])
    p = (3 * order[:, None] + np.arange(3)).ravel()
    a = full(split("primary")[0])
    b = full(split("alternate")[0])[np.ix_(p, p)]
    sites = np.flatnonzero(np.tile(BASE, 2) == PROTIUM)
    base = np.tile(BASE, 2)
    require(np.array_equal(base[order], base), "species relabelling")
    profiles = []
    for pattern in product((0, 1), repeat=len(sites)):
        ids = sites[np.array(pattern, dtype=bool)]
        m = base.copy()
        m[ids] = DEUTERIUM
        scale = 1 / np.sqrt(np.repeat(m, 3) / 1e6)

        def modes(k, scale=scale):
            vals = np.linalg.eigvalsh((k * scale) * scale[:, None])
            require(abs(vals[:6]).max() < 1e-3 and vals[6] > 0.001, "mode count")
            return np.sqrt(vals[6:])

        delta = electronic + HALF_HC * float((modes(b) - modes(a)).sum())
        profiles.append((delta, ids.tolist()))
    return {
        "patterns": len(profiles),
        "negative": sum(d < 0 for d, _ in profiles),
        "min": list(min(profiles, key=lambda row: (round(row[0], 9), row[1]))),
        "max": list(max(profiles, key=lambda row: (round(row[0], 9), row[1]))),
        "all_light": profiles[0][0],
        "all_heavy": profiles[-1][0],
    }


if __name__ == "__main__":
    result = enumerate_patterns()
    print(result)
    save(ROOT / "aligned.json", result)
