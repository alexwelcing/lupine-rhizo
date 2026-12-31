"""Compare Cartesian matrices before projection and store every nontranslation eigenvalue."""

import sys

from hashlib import sha256
import argparse
import io
import lzma
from pathlib import Path
import json

import numpy as np
from trial import HERE, CELLS, ARMS, positions, save, compute, need
import audit


def read(file):
    obj = json.loads(file.read_text())
    json.dumps(obj, allow_nan=False)
    return obj


def inputs(tape, key, arm):
    p = tape / (key + "-" + arm + ".npz")
    if key == "Cu6" and not p.exists():
        p = HERE.parent / "data" / (arm.split("_")[0] + ".npz")
    return p


def authenticate(tape):
    sealed = read(tape / "seal.json")
    sources = [inputs(tape, k, a) for k in CELLS for a in ARMS]
    names = [k + "-" + a + ".npz" for k in CELLS for a in ARMS]
    found = {n: sha256(p.read_bytes()).hexdigest() for n, p in zip(names, sources, strict=True)}
    found["trials.json"] = sha256((tape / "trials.json").read_bytes()).hexdigest()
    need(found == sealed, "Changed prediction record")
    return read(tape / "trials.json")


def geometry(key, i, x):
    n, a, _, rc = compute.CASES[key]
    ops = compute.actions(x, n * a, a, bool(i))
    route = compute.plan(ops)
    _, two, four = compute.graph(x, n * a, rc)
    groups = compute.packing(route[0], ops, two, four)
    seen = []
    for batch in groups:
        union = np.zeros(len(x), dtype=bool)
        for k, g in batch:
            site = ops[0][g, route[0][k][0]] // 3
            need(not (union & two[site]).any(), "Shared support")
            union |= two[site]
            seen.append(k)
    need(sorted(seen) == list(range(len(route[0]))), "Missing signed probes")
    return ops, route, groups


def original(raw, ops, route):
    return compute.expand(raw, ops, route, compute.STEP)


def direct_matrix(root, key, t):
    file = root / f"{key}-{t}.npy.xz"
    if file.exists():
        with lzma.open(file, "rb") as f:
            H = np.load(io.BytesIO(f.read()), allow_pickle=False)
    else:
        with np.load(root / (key + ".npz"), allow_pickle=False) as f:
            H = f[t]
    return H


def extract(tape, root, save_raw=None):
    authenticate(tape)
    index = read(root / "direct.json")
    empty = {}
    if save_raw is not None:
        save_raw.mkdir(parents=True)
        save(save_raw / "direct.json", index)
    for k in CELLS:
        for i, x in enumerate(positions(k)):
            tag = "xy"[i]
            base = k + "-" + tag
            H = direct_matrix(root, k, tag)
            info = index[base]
            need(
                H.shape == (x.size, x.size)
                and H.dtype == np.float64
                and info
                == dict(calls=2 * x.size, coordinates=compute.digest(x), raw=compute.digest(H)),
                "Unverified full Cartesian record",
            )
            if save_raw is not None:
                with lzma.open(save_raw / (base + ".npy.xz"), "xb", preset=2) as output:
                    np.save(output, H, allow_pickle=False)
            ops, route, _ = geometry(k, i, x)
            vals = np.empty(x.size - 3)
            audit.spectrum(H, bool(i), save_values=vals)
            empty[base + "-eigenvalues"] = vals
            for a in ARMS:
                with np.load(inputs(tape, k, a), allow_pickle=False) as f:
                    rows = f[tag]
                recon = original(rows, ops, route)
                empty[base + "-" + a] = np.max(abs(recon - H), axis=0)
            with np.load(inputs(tape, k, ARMS[0]), allow_pickle=False) as f:
                seq = f[tag]
                rounded = np.rint(seq * 1e11) / 1e11
            record = compute.analyze(k, x, bool(i), rounded, ops, route, "dense")
            empty[base + "-rounded"] = np.array([record["log_positive"]])
            print(base, "checked", flush=True, file=sys.stderr)
    return index, empty


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("trials", type=Path)
    p.add_argument("direct", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--archive", type=Path)
    a = p.parse_args()
    a.output.mkdir(parents=True)
    index, arrays = extract(a.trials, a.direct, a.archive)
    save(a.output / "direct.json", index)
    np.savez_compressed(a.output / "reference.npz", **arrays)
