"""Check sensitivity of harmonic prefactors to the displacement after the first Ni result."""

import argparse, json
from pathlib import Path
import numpy as np
from symmetry import actions, plan, expand
from spectrum import prefactor, all_modes

STEPS = [0.00025, 0.0005, 0.001, 0.002, 0.005, 0.01]


def evaluate(root, states, name):
    from model import Cell

    meta = json.loads((states / f"{name}.json").read_text())
    el, n, a = meta["symbol"], meta["n"], meta["a"]
    out = []
    for step in STEPS:
        values = {}
        for k in "xy":
            with np.load(states / f"{name}.npz") as files:
                x = files[k]
            c = Cell(root, el, n, x)
            ops = actions(x, n * a, a, k == "y")
            route = plan(ops)
            rows = []
            for j, s in route[0]:
                z = x.copy()
                z.flat[j] += s * step
                rows.append(c.score(z)[1].ravel())
            c.close()
            H = expand(np.array(rows), ops, route, step)
            asymmetry = float(abs(H - H.T).max())
            S = (H + H.T) / 2
            M = S.reshape(len(x), 3, -1).mean(axis=0)
            both = M.reshape(3, len(x), 3).mean(axis=1)
            S.reshape(len(x), 3, len(x), 3)[:] += (np.eye(3) / len(x) + both)[None, :, None, :]
            S.reshape(len(x), 3, -1)[:] -= M
            S.reshape(-1, len(x), 3)[:] -= M.T[:, None, :]
            w = all_modes(S, k == "y")
            values[k] = dict(
                log_positive=float(np.log(w[w > 0]).sum()), asymmetry=asymmetry, lowest=float(w[0])
            )
        thz = prefactor(values["x"]["log_positive"], values["y"]["log_positive"], meta["mass"])
        out.append(dict(step=step, frequency_thz=thz, **values))
        print(name, step, thz, values["x"]["asymmetry"], values["y"]["asymmetry"], flush=True)
    return out


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("states", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if args.output.exists():
        raise FileExistsError(str(args.output))
    report = {name: evaluate(args.root, args.states, name) for name in ("Ni4", "Cu4", "Al4")}
    args.output.write_text(json.dumps(report, indent=2) + "\n")
