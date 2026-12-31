"""Separate evidence run for the Cu8 paired-force comparison, without timings."""

import argparse, json
from pathlib import Path
import numpy as np
from symmetry import actions
from pack import packing, distance

HERE = Path(__file__).resolve().parent
STEP = 1e-10
RC = 5.506786


def check(ok, message):
    if not ok:
        raise ValueError(message)


def inputs(states, key):
    with np.load(states / "Cu8.npz") as f:
        x = f[key]
    seeds = json.loads((HERE / "seeds.json").read_text())[key]
    return x, seeds, actions(x, 28.92, 3.615, key == "y")


def generate(root, states, key, target):
    from model import Cell

    x, seeds, ops = inputs(states, key)
    engine = Cell(root, "Cu", 8, x)
    f0 = engine.score(x)[1]

    def read(z):
        q = np.rint((engine.score(z)[1] - f0) / STEP)
        check(np.max(abs(q)) < 2**31, "Force precision")
        return q.astype(np.int32)

    singles = []
    for u, *v in seeds:
        z = x.copy()
        z[int(u)] += v
        singles.append(read(z))
    combos, route = [], []
    for batch, radius in packing(x, ops, 28.92, seeds, RC):
        z = x.copy()
        recipe = [-1, -1, -1]
        for i, u, v, g in batch:
            z[u] += v
            if g is None:
                recipe[0] = i
            else:
                recipe[1:] = [int(i), int(g)]
        combos.append(read(z))
        route.append(recipe)
    engine.close()
    np.savez_compressed(target, individual=np.array(singles), paired=np.array(combos), route=route)


def replay(states, key, path):
    x, seeds, (p, s) = inputs(states, key)
    L = 28.92
    R = 2 * (RC + 0.001) + 1e-8
    with np.load(path, allow_pickle=False) as f:
        singles, batches, rows = f["individual"], f["paired"], f["route"]
    check(
        singles.shape == (len(seeds), len(x), 3) and batches.shape == (len(rows), len(x), 3),
        "Wrong witness dimension",
    )
    check(len(rows) == (len(seeds) + 1) // 2 and L / np.sqrt(2) < 2 * R, "Batch bound")
    maximum = 0
    observed = []
    for row, combined in zip(rows, batches, strict=True):
        i, j, g = map(int, row)
        u = int(seeds[i][0])
        a = distance(x, x[u], L) <= R
        expected = np.where(a[:, None], singles[i], 0)
        check(not np.any(singles[i][~a]), "Outside first support")
        observed.append(i)
        if j >= 0:
            check(0 <= g < len(p), "Invalid symmetry operation")
            v = int(seeds[j][0])
            w = p[g, 3 * v] // 3
            check(distance(x[u], x[w], L) > 2 * R, "Separation")
            b = distance(x, x[w], L) <= R
            check(not np.any(a & b), "Two undecodable forces")
            partner = np.empty(x.size, dtype=np.int32)
            partner[p[g]] = s[g] * singles[j].ravel()
            check(not np.any(partner.reshape(x.shape)[~b]), "Outside second support")
            expected += partner.reshape(x.shape)
            observed.append(j)
        maximum = max(maximum, int(np.max(np.abs(combined.astype(np.int64) - expected))))
    check(
        sorted(observed) == list(range(len(seeds))) and maximum <= 1, "Response error or coverage"
    )
    return dict(
        single=len(seeds), batches=len(rows), max_integer_difference=maximum, rounding_step=STEP
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("states", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    args.out.mkdir(exist_ok=True, parents=True)
    for k in "xy":
        target = args.out / f"{k}.npz"
        if target.exists():
            raise FileExistsError(str(target))
        generate(args.root, args.states, k, target)
        print(k, replay(args.states, k, target), flush=True)
