"""Two predeclared sizes, no force reuse. Write the decision tape before direct scoring."""

import argparse
from hashlib import sha256
from importlib.metadata import version
import json
import os
from pathlib import Path
import sys

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import compute
from compute import need

compute.CASES["Cu7"] = (7, 3.615, 701, 5.506786)
ARMS = ("sequential_dense", "packed_orbit")
CELLS = ("Cu6", "Cu7")
SEED = 719203


def design():
    rng = np.random.default_rng(SEED)
    pairs = []
    for key in CELLS:
        for i, first in enumerate(rng.permutation([0] * 4 + [1] * 4)):
            pairs.append((key, i + 1, list(ARMS[::-1] if first else ARMS)))
    rng.shuffle(pairs)
    return pairs


def positions(key):
    need(key in CELLS, "Unknown cell")
    if key == "Cu6":
        return compute.states(key)
    with np.load(HERE / "Cu7.npz", allow_pickle=False) as z:
        return [z["x"], z["y"]]


def save(p, d):
    with p.open("x") as f:
        json.dump(d, f, indent=2, allow_nan=False)
        f.write("\n")


def hashes(path):
    names = ["trials.json"] + [k + "-" + a + ".npz" for k in CELLS for a in ARMS]
    return {name: sha256((path / name).read_bytes()).hexdigest() for name in names}


def run(root, out):
    sys.path.insert(0, str(HERE.parent))  # Prefer pipeline/measure.py over vacancy/measure.py.
    import measure

    need(
        len(os.sched_getaffinity(0)) == 1
        and all(os.getenv(t + "_NUM_THREADS") == "1" for t in ("OMP", "OPENBLAS", "MKL", "BLIS")),
        "Use a single numerical thread and CPU",
    )
    out.mkdir(parents=True)
    metadata = {k: version(k) for k in ("numpy", "scipy", "lammps")}
    for arm in ARMS:
        measure.once(root, "Cu4", compute.states("Cu4"), arm)
    trials = []
    expected = {}
    for key, i, order in design():
        pair = positions(key)
        results = []
        arrays = []
        for arm in order:
            obs, forces, schedule = measure.once(root, key, pair, arm)
            obs["schedule_sha256"] = sha256(
                json.dumps(schedule, separators=(",", ":")).encode()
            ).hexdigest()
            frame = key + "-" + arm
            if frame not in expected:
                expected[frame] = [obs["digests"], obs["schedule_sha256"]]
                np.savez_compressed(out / (frame + ".npz"), x=forces[0], y=forces[1])
            need(
                expected[frame] == [obs["digests"], obs["schedule_sha256"]],
                "Changed force tape or schedule",
            )
            results.append(obs)
            arrays.append(forces)
            print(key, i, arm, obs["calls"], round(obs["wall"], 3), flush=True)
        errors = [float(np.max(np.abs(x - y))) for x, y in zip(*arrays, strict=True)]
        trials.append(dict(cell=key, round=i, results=results, force_errors=errors))
        temp = out / "progress.json"
        temp.write_text(json.dumps(trials, allow_nan=False))
    save(out / "trials.json", dict(versions=metadata, seed=SEED, rounds=trials))
    save(out / "seal.json", hashes(out))
    temp.unlink()


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("tables", type=Path)
    p.add_argument("output", type=Path)
    args = p.parse_args()
    run(args.tables, args.output)
