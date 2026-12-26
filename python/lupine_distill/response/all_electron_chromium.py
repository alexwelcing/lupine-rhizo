"""Antiferromagnetic chromium in PBE, all-electron, start to finish.

    python -m response.all_electron_chromium --out DIR --cores 8

Chromium's moment, size and stiffness all lean on each other, and pseudopotentials disagree about
the moment. So here the whole set comes from Elk: energy against volume, then the two shears.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np

BOHR, HARTREE = 0.529177210903, 27.211386245988


def run(a_lattice, f, work: Path, mesh, threads, species, moment=1.0):
    saved = work.with_name(work.name + ".json")
    if saved.is_file():
        return json.loads(saved.read_text())
    done = work / "INFO.OUT"
    if done.is_file() and "Elk version" in done.read_text()[-200:]:
        return finish(done.read_text(), a_lattice, work, saved)
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)
    cell = "\n".join("  " + " ".join(f"{v:.12f}" for v in row) for row in a_lattice / BOHR * np.asarray(f))
    blocks = [("tasks", "0"), ("xctype", "20"), ("spinpol", ".true."), ("avec", cell), ("sppath", f"'{species}/'"),
              ("atoms", f"1\n  'Cr.in'\n  2\n  0.0 0.0 0.0  0.0 0.0 {moment}\n  0.5 0.5 0.5  0.0 0.0 {-moment}"),
              ("reducebf", "0.6"), ("ngridk", f"{mesh} {mesh} {mesh}"), ("rmtall", "2.2"), ("rgkmax", "8.5"),
              ("gmaxvr", "18.0"), ("lmaxapw", "10"), ("lmaxo", "8"), ("nempty", "10"), ("stype", "1"),
              ("swidth", "0.0037"), ("epspot", "1.e-6"), ("epsengy", "1.e-7"), ("maxscl", "150")]
    (work / "elk.in").write_text("".join(f"{k}\n{v if k == 'avec' else '  ' + v}\n\n" for k, v in blocks))
    with (work / "out").open("w") as fh:
        subprocess.run(["elk-lapw"], cwd=work, stdout=fh, stderr=subprocess.STDOUT, timeout=14400,
                       env=dict(os.environ, OMP_NUM_THREADS=str(threads), OPENBLAS_NUM_THREADS="1"))
    return finish((work / "INFO.OUT").read_text(), a_lattice, work, saved)


def finish(info, a_lattice, work, saved):
    # The potential must have converged. The energy can still wobble by up to a meV; that is kept as its error.
    last = [float(re.findall(k + r".*?:\s*([-.0-9E+]+)", info)[-1]) for k in ("RMS change in Kohn-Sham potential", "Absolute change in total energy")]
    if last[0] > 1e-6:
        raise RuntimeError(f"no convergence in {work.name}: {last}")
    row = dict(a=a_lattice, energy=float(re.findall(r"total energy\s*:\s*([-.0-9]+)", info)[-1]) * HARTREE,
               wobble=last[1] * HARTREE, moment=max(abs(float(v)) for v in re.findall(r"atom\s+\d+\s*:\s+([-.0-9E+]+)", info.split("Moments")[-1])))
    saved.write_text(json.dumps(row))
    return row


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--cores", type=int, default=8)
    p.add_argument("--mesh", type=int, default=16)
    p.add_argument("--sizes", type=float, nargs="+", default=[2.82, 2.84, 2.86, 2.88, 2.90])
    p.add_argument("--species", default="/usr/share/elk-lapw/species")
    a = p.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    at = lambda tag, x, f: run(x, f, a.out / f"{tag}-{a.mesh}", a.mesh, 4, a.species)  # noqa: E731
    pool = ThreadPoolExecutor(max(1, a.cores // 4))

    def size(x):
        try:
            return at(f"a{x}", x, np.eye(3))
        except RuntimeError as e:
            print("FAILED size left out:", e, flush=True)

    rows = [r for r in pool.map(size, a.sizes) if r]
    if len(rows) < 5:
        raise SystemExit("too few converged sizes for a curve")
    v = np.array([r["a"] ** 3 for r in rows])
    weight = 1 / np.array([max(r.get("wobble", 0.0), 2e-4) for r in rows])
    fit = np.polynomial.Polynomial.fit(v, [r["energy"] for r in rows], 3, w=weight)
    roots = [float(r.real) for r in fit.deriv().roots() if abs(r.imag) < 1e-9 and v[0] < r.real < v[-1]]
    v0 = min(roots, key=fit)
    bulk = v0 * float(fit.deriv(2)(v0)) * 160.21766208
    x, d = v0 ** (1 / 3), 0.03
    z = 1 / (1 - d * d)
    rest, tet, she = pool.map(lambda j: at(j[0], round(x, 4), j[1]), [
        ("rest", np.eye(3)), ("tet", np.diag([1 + d, 1 - d, z])), ("she", np.array([[1, d, 0], [d, 1, 0], [0, 0, z]]))])
    cp, c44 = ((s["energy"] - rest["energy"]) / (2 * d * d * v0) * 160.21766208 for s in (tet, she))
    error = [np.hypot(s["wobble"], rest["wobble"]) / (2 * d * d * v0) * 160.21766208 for s in (tet, she)]
    out = dict(material="Cr", state="antiferromagnetic", mesh=a.mesh, a=x, volume=v0 / 2, moment=rest["moment"],
               sizes=rows, C11=bulk + 4 * cp / 3, C12=bulk - 2 * cp / 3, C44=c44, B=bulk, shear_error=error)
    (a.out / f"chromium-{a.mesh}.json").write_text(json.dumps(out))
    print("DONE Cr elk", {k: round(float(out[k]), 3) for k in ("a", "volume", "moment", "B", "C11", "C12", "C44")}, "shear error", np.round(error, 1), flush=True)


if __name__ == "__main__":
    main()
