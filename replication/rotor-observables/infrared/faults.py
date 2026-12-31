"""Tamper with temporary dipole records to ensure the numerical checks catch errors."""

import argparse
import json
import sys
import tempfile
from pathlib import Path

import numpy as np
from check_ir import HERE, replay


def exercise(study, bohr):
    results = []
    with np.load(HERE / "records" / "primary.npz") as raw:
        pristine = dict(raw)
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder)
        (path / "half.npz").write_bytes((HERE / "records" / "half.npz").read_bytes())
        for kind in ["gradient", "flip", "rescale", "direct", "dark"]:
            r = {k: a.copy() for k, a in pristine.items()}
            if kind == "gradient":
                r["gradient"][0, 0] += 1e-6
            if kind == "flip":
                r["dipole"] = r["dipole"][:, [2, 1, 0]]
            if kind == "rescale":
                r["dipole"] *= 1.05
            if kind == "direct":
                r["initial_even_dipole"][0, 2] += 0.0001
            if kind == "dark":
                r["dipole"] *= 0
            np.savez(path / "primary.npz", **r)
            rep = replay(study, path, bohr, [])
            obs = rep["primary"]["initial"]["even"]
            flag = {
                "gradient": rep["primary"]["gradient_ok"],
                "flip": obs["selection_ok"],
                "rescale": obs["resolved_ok"],
                "dark": obs["resolved_ok"],
                "direct": obs["direction_ok"],
            }[kind]
            study.require(not rep["numerical_criteria_met"] and not flag, "missed " + kind)
            results.append(kind)
    return {"detected": results}


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--study", type=Path, default=HERE.parent)
    args = p.parse_args()
    sys.path[:0] = [str(args.study), str(args.study / "rotor_source")]
    import pencil
    from molecule import BOHR

    print(json.dumps(exercise(pencil, BOHR)))
