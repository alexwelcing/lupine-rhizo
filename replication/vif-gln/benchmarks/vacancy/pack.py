"""Pack distant forces into one call when finite interaction supports are disjoint."""

from pathlib import Path
import json
from time import perf_counter
import numpy as np
from scipy.spatial import cKDTree
from symmetry import actions, plan


def cartesian(ops, h):
    return [[j // 3, *(np.eye(3)[j % 3] * sign * h)] for j, sign in plan(ops)[0]]


def distance(x, center, L):
    dx = x - center
    return np.linalg.norm(dx - L * np.rint(dx / L), axis=-1)


def packing(x, ops, L, seeds, cutoff):
    """Greedy one-partner search. Never rely on approximate translational symmetry."""
    sites = np.array([int(s[0]) for s in seeds])
    delta = np.array([s[1:] for s in seeds])
    h = np.linalg.norm(delta, axis=1).max()
    radius = 2 * (cutoff + h) + 1e-8
    p, sign = ops
    # For each probe, store the positions of its symmetry images.
    images = (p[:, sites * 3] // 3).T
    xyz = x[images.ravel()] % L
    tree = cKDTree(np.minimum(xyz, np.nextafter(L, 0)), boxsize=L)
    taken = np.zeros(len(sites), bool)
    for i, u in enumerate(sites):
        if taken[i]:
            continue
        taken[i] = True
        batch = [(i, u, delta[i], None)]
        if L * np.sqrt(3) / 2 > 2 * radius:
            _, order = tree.query((x[u] + L / 2) % L, k=min(256, len(xyz)))
            js, gs = np.divmod(np.atleast_1d(order), len(p))
            ds = distance(x[images[js, gs]], x[u], L)
            ok = np.flatnonzero((ds > 2 * radius) & (~taken[js]))
            if len(ok):
                pos = ok[ds[ok].argmax()]
                j, g = js[pos], gs[pos]
                t = slice(3 * sites[j], 3 * sites[j] + 3)
                vec = np.empty(3)
                vec[p[g, t] % 3] = sign[g, t] * delta[j]
                batch.append((j, images[j, g], vec, g))
                taken[j] = True
        yield batch, radius


def execute(x, cell, ops, seeds, cutoff, paired):
    ref = cell.score(x)[1]
    out = np.empty((len(seeds), x.size))
    count = 1
    if not paired:
        for i, (u, *v) in enumerate(seeds):
            z = x.copy()
            z[int(u)] += v
            out[i] = (cell.score(z)[1] - ref).ravel()
        return out, len(seeds) + 1, {}
    p, sign = ops
    smallest = np.inf
    outside = 0.0
    seen = []
    for batch, radius in packing(x, ops, cell.side, seeds, cutoff):
        z = x.copy()
        for i, u, v, g in batch:
            z[u] += v
        change = cell.score(z)[1] - ref
        count += 1
        if len(batch) == 2:
            separation = distance(x[batch[0][1]], x[batch[1][1]], cell.side)
            if separation <= 2 * radius:
                raise ValueError("Support balls could overlap")
            smallest = min(smallest, float(separation))
        touched = np.zeros(len(z), bool)
        for i, u, v, g in batch:
            support = distance(x, x[u], cell.side) <= radius
            if (support & touched).any():
                raise ValueError("Support overlap")
            touched |= support
            vector = np.where(support[:, None], change, 0.0).ravel()
            out[i] = vector if g is None else vector[p[g]] * sign[g]
            seen.append(i)
        outside = max(outside, float(np.max(abs(change[~touched]), initial=0.0)))
    if sorted(seen) != list(range(len(seeds))) or outside > 1e-8:
        raise ValueError("Outside force or coverage")
    return (
        out,
        count,
        dict(
            min_separation_A=smallest if np.isfinite(smallest) else None,
            required_A=2 * radius,
            outside_max=outside,
        ),
    )


def compare(root, states, seeds_dir, case, style, repeat):
    from model import DATA, Cell

    meta = json.loads((states / f"{case}.json").read_text())
    n, el = meta["n"], meta["symbol"]
    a, _, file, _ = DATA[el]
    with (root / file).open() as f:
        cutoff = float([next(f) for _ in range(5)][-1].split()[-1])
    report = {}
    for k in ("x", "y"):
        with np.load(states / f"{case}.npz") as z:
            x = z[k]
        ops = actions(x, n * a, a, k == "y")
        if style == "phonopy":
            seeds = json.loads((seeds_dir / "seeds.json").read_text())[k]
        else:
            seeds = cartesian(ops, 0.001)
        cell = Cell(root, el, n, x)
        cell.score(x)
        times = {"individual": [], "paired": []}
        errors = []
        for run in range(repeat):
            results = {}
            for mode in [True, False] if run % 2 else [False, True]:
                before = cell.calls
                t = perf_counter()
                forces, calls, info = execute(x, cell, ops, seeds, cutoff, mode)
                dt = perf_counter() - t
                if cell.calls - before != calls:
                    raise RuntimeError("Counter mismatch")
                times["paired" if mode else "individual"].append(dt)
                results[mode] = forces
                if mode:
                    audit = dict(info, paired_calls=calls)
            diff = abs(results[True] - results[False])
            errors.append(float(diff.max()))
            if errors[-1] > 1e-8:
                raise ArithmeticError(errors[-1])
            print(
                case, k, style, len(seeds) + 1, audit["paired_calls"], errors[-1], times, flush=True
            )
        report[k] = dict(**audit, single_calls=len(seeds) + 1, errors=errors, seconds=times)
        cell.close()
    return report


if __name__ == "__main__":
    import argparse

    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("root", type=Path)
    cli.add_argument("states", type=Path)
    cli.add_argument("seeds_dir", type=Path)
    cli.add_argument("case")
    cli.add_argument("style", choices=["phonopy", "cartesian"])
    cli.add_argument("out", type=Path)
    cli.add_argument("--repeat", type=int, default=3)
    args = vars(cli.parse_args())
    out = args.pop("out")
    if out.exists():
        raise FileExistsError(str(out))
    out.write_text(json.dumps(compare(**args), indent=2) + "\n")
