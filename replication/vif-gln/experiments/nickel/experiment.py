"""Regenerate the independent Ni study from checksum-verified potential tables."""

import argparse
import hashlib
import json
import sys
from pathlib import Path
from urllib.request import urlopen

import numpy as np
from analytic import Model, hessian, rate, spectrum

HERE = Path(__file__).resolve().parent
OTHER = {
    "a": 3.518121,
    "mass": 58.71,
    "file": "Ni_Mendelev-2012/Ni1_Mendelev_2012.eam.fs",
    "sha256": "acc8bd87f61dd67ecd8f72a6f181d6aafe52ca45b29fe6c15cec7c39c0bf76df",
}
WINDOWS = [0.005, 0.01, 0.02, 0.04, 0.08]
STEP = 2.0e-6


def column_errors(cell, x, H, columns):
    result = []
    for j in columns:
        z = x.copy()
        z.flat[j] += STEP
        plus = cell.score(z)[1]
        z.flat[j] = x.flat[j] - STEP
        minus = cell.score(z)[1]
        result.append(float(abs((minus - plus).ravel() / (2 * STEP) - H[:, j]).max()))
    return np.array(result)


def radial(m, r, s):
    phi = m.z(r) / r
    dphi = (m.z(r, 1) - phi) / r
    return (m.z(r, 2) - 2 * dphi) / r + s * m.f(r, 2)


def perturbation(m, a, r0):
    # Hold the local embedding slopes fixed on each bond. Only the radial term changes.
    r = a["r"]
    selected = abs(r - r0) < max(WINDOWS)
    s = (a["F1"][a["i"]] + a["F1"][a["j"]])[selected]
    change = np.zeros_like(r)
    change[selected] = radial(m, r0, s) - 0.5 * (
        a["radial"][selected] + radial(m, 2 * r0 - r[selected], s)
    )
    return np.einsum("i,ij,ik->ijk", change, a["u"], a["u"])


def shell_slopes(m, a):
    nmax = int(np.ceil(2 * m.rc / a))
    lattice = np.indices((2 * nmax + 1,) * 3).reshape(3, -1).T - nmax
    d = np.linalg.norm(lattice[lattice.sum(axis=1) % 2 == 0], axis=1) * a / 2
    rho = m.f(d[(d > 0) & (d < m.rc)]).sum()
    curvature = radial(m, a / np.sqrt(2) + np.array([-0.01, 0, 0.01]), 2 * m.F(rho, 1))
    return (np.diff(curvature) / 0.01).tolist()


def capture(key, state, arr, report, H):
    g = spectrum(H, state == "y", detail=True)
    arr[key + state + "_w"] = g.pop("w")
    arr[key + state + "_site"] = g.pop("site")
    report[state] = g


def compute(root, key, element, n, d, states, controls, arr):
    from model import Cell

    path = root / d["file"]
    m = Model(path, d["sha256"])
    smooth = Model(path, d["sha256"], smooth=True)
    L = d["a"] * n
    r0 = d["a"] / np.sqrt(2)
    row = {"n": n, "model": d, "slopes_ev_per_A3": shell_slopes(m, d["a"])}
    variants = ["raw"]
    if controls:
        variants += ["smooth"] + [f"width{w}" for w in WINDOWS]
    out = row["variants"] = {v: {} for v in variants}
    for state in "xy":
        x = states[state]
        arr[key + state + "_coords"] = x
        a = m.evaluate(x, L)
        H = hessian(a)
        capture(key + "_raw", state, arr, out["raw"], H)
        c = Cell(root, element, n, x)
        try:
            if path.suffix == ".fs":
                c.lmp.command("pair_style eam/fs")
                c.lmp.command(f'pair_coeff * * "{path.resolve()}" Ni')
            e, f = c.score(x)
            cols = (
                np.arange(x.size)
                if key == "Ni4"
                else np.array([0, 1, 2, 12, 13, 14, x.size // 2, -2, -1])
            )
            errors = column_errors(c, x, H, cols)
        finally:
            c.close()
        arr[key + state + "_errors"] = errors
        first_shell = a["r"][np.rint(2 * (a["r"] / d["a"]) ** 2) == 1]
        row[state] = {
            "energy_ev": a["energy"],
            "force_inf": float(abs(a["force"]).max()),
            "energy_error": abs(a["energy"] - e),
            "force_error": float(abs(f - a["force"]).max()),
            "hessian_error": float(max(errors)),
            "first_shell_count": len(first_shell),
            "first_shell_rms": float(np.mean((first_shell - r0) ** 2) ** 0.5),
            "rho_range": [float(a["rho"].min()), float(a["rho"].max())],
        }
        if not controls:
            continue
        b = smooth.evaluate(x, L)
        capture(key + "_smooth", state, arr, out["smooth"], hessian(b))
        row[state]["smooth_force_inf"] = float(abs(b["force"]).max())
        change = perturbation(m, a, r0)
        for w in WINDOWS:
            h = a["h"].copy()
            sel = abs(a["r"] - r0) < w
            h[sel] += change[sel]
            name = f"width{w}"
            capture(key + "_" + name, state, arr, out[name], hessian(a, h))
    for v in out.values():
        v["thz"] = rate(v["x"], v["y"], d["mass"])
    row["barrier_ev"] = row["y"]["energy_ev"] - row["x"]["energy_ev"]
    print(key, row["barrier_ev"], [v["thz"] for v in out.values()], flush=True)
    return row


def run(args):
    sys.path.insert(0, str(args.baseline.resolve()))
    import model
    import prepare

    if args.fetch:
        import fetch

        fetch.get(args.root)
        path = args.root / OTHER["file"]
        if not path.exists():
            with urlopen(fetch.ROOT + OTHER["file"], timeout=60) as f:
                body = f.read(2000000)
            if hashlib.sha256(body).hexdigest() != OTHER["sha256"]:
                raise ValueError("Unexpected secondary nickel potential")
            path.parent.mkdir(exist_ok=True, parents=True)
            with path.open("xb") as f:
                f.write(body)
    models = json.loads((args.baseline / "models.json").read_text())
    reference = json.loads((args.baseline / "sensitivity.json").read_text())
    output = {"step": STEP, "cases": {}}
    arr = {}
    for source, el in [("Ni", "Ni"), ("Cu", "Cu"), ("Al", "Al"), ("Mendelev", "Ni")]:
        orig = OTHER if source == "Mendelev" else models[source]
        settings = [(4, 0)]
        if source == "Ni":
            settings.extend([(5, 0), (6, 0)])
        if el == "Ni":
            settings += [(4, p) for p in (-10, -5, 5, 10)] + [(4, "swap")]
        for n, strain in settings:
            key = (
                source
                + str(n)
                + ("_swap" if strain == "swap" else f"_{strain:+}" if strain else "")
            )
            if strain == "swap":
                d = dict(orig, a=(OTHER if source == "Ni" else models["Ni"])["a"])
            else:
                d = dict(orig, a=orig["a"] * (1 + strain / 1000))
            model.DATA[el] = tuple(d[k] for k in ["a", "mass", "file", "sha256"])
            if key in reference:
                with np.load(args.baseline / f"states/{key}.npz") as z:
                    states = dict(z)
            else:
                _, states = prepare.prepare(args.root, el, n)
            row = compute(args.root, key, el, n, d, states, n == 4 and not strain, arr)
            if key in reference:
                row["stencil"] = reference[key][0]
            output["cases"][key] = row
    args.out.mkdir(exist_ok=False, parents=True)
    (args.out / "observations.json").write_text(
        json.dumps(output, indent=2, allow_nan=False) + "\n"
    )
    np.savez_compressed(args.out / "records.npz", **arr)
    (args.out / "SHA256SUMS").write_text(
        "".join(
            hashlib.sha256((args.out / name).read_bytes()).hexdigest() + "  " + name + "\n"
            for name in ["observations.json", "records.npz"]
        )
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, help="Potential table root")
    parser.add_argument("out", type=Path, help="New output directory")
    parser.add_argument("--baseline", type=Path, default=HERE.parents[1] / "benchmarks/vacancy")
    parser.add_argument(
        "--fetch", action="store_true", help="Fetch missing tables at the pinned commit"
    )
    run(parser.parse_args())
