"""Write fresh GFN2-xTB dipoles for every Cartesian probe and selected directions."""

import argparse
import sys
from pathlib import Path

import numpy as np
from modes import CASES, SCALES, vectors

HERE = Path(__file__).resolve().parent


class Dipole:
    """Keep the parent's exact calculator settings and record the resulting dipole."""

    def __init__(self, model):
        self.model = model
        factory = model.calculator

        def retain(*args, **kwargs):
            self.calculator = factory(*args, **kwargs)
            return self

        model.calculator = retain

    def set(self, name, value):
        return self.calculator.set(name, value)

    def singlepoint(self):
        result = self.calculator.singlepoint()
        self.dipole = result.get("dipole").copy()
        return result

    def __call__(self, x):
        energy, g = self.model(x)
        return self.dipole, g.ravel(), energy


def collect(study, model, out):
    out.mkdir(exist_ok=True, parents=True)
    for name, h in SCALES.items():
        x, _, step = study.read(name)
        study.require(step == h, "step mismatch")
        probes = []
        for axis in range(x.size):
            for sign in (1, -1):
                y = x.copy()
                y.flat[axis] += sign * h
                probes.append(model(y))
        mu, grad, energy = map(np.asarray, zip(*probes, strict=True))
        payload = {"x": x, "h": h, "dipole": mu, "gradient": grad, "energy": energy}
        if name == "primary":
            for endpoint, site in CASES.items():
                sector, _, _ = vectors(study, name, site)
                for key, (_, cart, target) in sector.items():
                    v = cart[:, target].reshape(x.shape)
                    dq = h / np.linalg.norm(v, axis=1).max()
                    prefix = endpoint + "_" + key
                    payload[prefix + "_direction"] = v
                    payload[prefix + "_dq"] = dq
                    payload[prefix + "_dipole"] = np.stack(
                        [model(x + s * dq * v)[0] for s in (1, -1)]
                    )
        with (out / (name + ".npz")).open("xb") as f:
            np.savez_compressed(f, **payload)
        print(name, model.model.calls, flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    p.add_argument("--study", type=Path, default=HERE.parent)
    args = p.parse_args()
    sys.path[:0] = [str(args.study), str(args.study / "rotor_source")]
    import pencil
    from molecule import Model

    collect(pencil, Dipole(Model()), args.out)
