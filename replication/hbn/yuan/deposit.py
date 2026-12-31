"""Optional local audit of the Bristol deposit. See README on upstream licence."""

import argparse
import hashlib
import json
from pathlib import Path

import numpy as np
from heat import first_sustained, fit, require, rms
from replay import paper, transient

FILES = {
    "Figure2b.csv": "540cefd28f88d3306757c232f81bab7a755b83a73b1753d5c9a485afc82625fd",
    "Figure2d.csv": "06d313ea68406988de15e4b0eb069e96aec4004aeb93650564ec618f9f19a58e",
    "Figure3a.csv": "646997c83effafa5a8c40a8c889a36ca99a049e4f5ae29c3acc8b48775a79b8a",
    "Figure3b.csv": "9dda8657f0f2c78dade4b68d8718bf780feafc31e9894371cc238e56ed66464d",
    "Figure3c.csv": "9ab836a800cd22a384e3aef7c260b45a4f9ebcc270320a4e4b7b874b6bbb0f16",
}


def audit(folder):
    for name, digest in FILES.items():
        require(
            hashlib.sha256((folder / name).read_bytes()).hexdigest() == digest,
            "different source " + name,
        )

    def read(name):
        return np.genfromtxt(folder / name, delimiter=",", skip_header=1, encoding="utf-8-sig")

    table = np.array([read("Figure3" + k + ".csv") for k in "abc"])
    tab = paper()
    ratios = {}
    for label, block, cols in [
        ("measurement", slice(21, 30), [1, 3, 5, 7]),
        ("simulation", slice(2, 13), [1, 3, 4, 5]),
    ]:
        temps = table[:, block, 0]
        v = table[:, block][:, :, cols]
        require(
            np.all(np.isfinite(v)) and np.all(v > 0) and (temps == temps[0]).all(),
            "physical arrays",
        )
        kr, kz, ratio = v
        discrepancy = abs(kr / kz - ratio)
        ratios[label] = {
            "points": discrepancy.size,
            "max_abs": float(discrepancy.max()),
        }
    # Measurement columns in the deposit follow 1,99,78,48 percent 11B.
    last = np.column_stack([table[i, -1, 1:].reshape(4, 2)[[0, 3, 2, 1]] for i in [0, 1]])
    ds = read("Figure2d.csv")
    ds = ds[np.isfinite(ds).all(axis=1)]
    t, y = transient()
    x = read("Figure2b.csv")
    x = x[np.isfinite(x[:, :2]).all(axis=1)]
    ids = abs(t[:, None] - x[None, :, 0]).argmin(axis=1)
    require(len(np.unique(ids)) == len(ids), "ambiguous match")
    err = x[ids, 1] - y
    main = x[:, 0] >= 20
    return {
        "ratio_audit": ratios,
        "final_minus_300_K": float(table[0, -1, 0] - 300),
        "final_minus_text_kr_bar_kz_bar": (last - tab[:, 3:]).tolist(),
        "sensitivity_dominance_ns": first_sustained(ds[:, 0], ds[:, 1:]),
        "trace_pairs": len(ids),
        "max_ns_difference": float(abs(t - x[ids, 0]).max()),
        "normalized_signal_rms_difference": rms(err),
        "refit": fit(x[main, 0], x[main, 1]),
    }


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    print(json.dumps(audit(p.parse_args().folder), allow_nan=False, indent=2))
