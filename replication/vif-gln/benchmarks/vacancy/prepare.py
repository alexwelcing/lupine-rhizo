"""Fixed-volume vacancy and midpoint states. Record the raw forces after projection."""

from pathlib import Path
import argparse, json
from model import DATA, Cell, lattice, relax
from symmetry import actions
import numpy as np

SET = [
    ("Cu", 4),
    ("Al", 4),
    ("Ni", 4),
    ("Cu", 5),
    ("Cu", 6),
    ("Cu", 8),
    ("Cu", 12),
    ("Al", 12),
    ("Ni", 12),
]


def prepare(root, element, n):
    a, mass, _, _ = DATA[element]
    bulk = lattice(n, a)
    cell = Cell(root, element, n, bulk)
    e0 = cell.score(bulk)[0] / len(bulk)
    cell.close()
    sites = bulk[1:].copy()
    c = Cell(root, element, n, sites)
    report = dict(symbol=element, n=n, a=a, mass=mass, atoms=len(sites), cohesive_ev=e0)
    states = {}
    for key, saddle in (("x", False), ("y", True)):
        ref = sites.copy()
        if saddle:
            ref[0] *= 0.5
        ops = actions(ref, n * a, a, saddle)
        x, r = relax(c, ref, ops=ops)
        if r["force_max"] > 5e-5:
            raise RuntimeError(r)
        actions(x, n * a, a, saddle)
        report[key] = r
        states[key] = x
    report["formation_ev"] = report["x"]["energy_ev"] - e0 * len(sites)
    report["migration_ev"] = report["y"]["energy_ev"] - report["x"]["energy_ev"]
    c.close()
    return report, states


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    args = p.parse_args()
    args.out.mkdir(exist_ok=True, parents=True)
    for el, n in SET:
        target = args.out / f"{el}{n}"
        if target.with_suffix(".json").exists():
            raise FileExistsError(str(target))
        result, states = prepare(args.root, el, n)
        print(
            el,
            n,
            result["formation_ev"],
            result["migration_ev"],
            result["y"]["force_max"],
            flush=True,
        )
        np.savez_compressed(target.with_suffix(".npz"), **states)
        target.with_suffix(".json").write_text(json.dumps(result, indent=2) + "\n")
