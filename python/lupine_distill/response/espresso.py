"""Quantum ESPRESSO and Elk as energy surfaces.

Every finished calculation is kept as one JSON file named by the hash of its input, so a stopped
run picks up where it left off and any number in the matrix can be traced to the inputs behind it.
"""
from __future__ import annotations

import hashlib
import json
import math
import os
import re
import shutil
import subprocess
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from fractions import Fraction
from pathlib import Path

import numpy as np

from .surface import Point

RY = 13.605693122994
BOHR = 0.529177210903
RY_BOHR3_GPA = RY * 160.21766208 / BOHR**3
XC = {"PBE": "PBE", "r2SCAN": "XC-000I-000I-000I-000I-497L-498L"}


class Cores:
    """Hands out CPU cores so independent crystals can share one machine."""

    def __init__(self, total: int):
        self.free = total
        self.total = total
        self.lock = threading.Condition()

    def take(self, n: int):
        with self.lock:
            self.lock.wait_for(lambda: self.free >= n)
            self.free -= n

    def give(self, n: int):
        with self.lock:
            self.free += n
            self.lock.notify_all()


def grid_for(atoms, spacing: float, even: bool = True) -> tuple[int, int, int]:
    """Gamma-centred mesh with at most ``spacing`` (1/A, with 2 pi) between k-points."""
    recip = 2 * np.pi * np.linalg.norm(np.asarray(atoms.cell.reciprocal()), axis=1)
    n = [max(1, math.ceil(r / spacing)) for r in recip]
    return tuple(v + v % 2 if even and v > 1 else v for v in n)


def real_space_grid(atoms, ecut: float, finer: float = 1.0) -> list[int]:
    """One real-space grid for a crystal and every small distortion of it, with each atom at rest on a grid point.

    r2SCAN feels the grid. Left to choose, the code gave the doubled lead cell 45 points, so the second atom
    sat between two of them and the crystal looked unstable. It may also pick another grid for a strained cell.
    """
    grid = []
    for axis, length in enumerate(np.linalg.norm(np.asarray(atoms.cell), axis=1)):
        least = finer * 1.03 * (2 * math.sqrt(4 * ecut) * round(length, 3) / BOHR / (2 * math.pi) + 1)
        step = math.lcm(2, *(Fraction(p).limit_denominator(12).denominator for p in atoms.get_scaled_positions()[:, axis]))
        n = math.ceil(least / step) * step
        while _largest_prime(n) > 5:
            n += step
        grid.append(n)
    return grid


def grid_step(atoms, grid) -> list[float]:
    """The shortest move along x, y and z that takes an atom from one grid point to another.

    Off its grid point an atom feels a false r2SCAN force that outweighs the real one in soft crystals.
    """
    steps = []
    for axis in np.eye(3):
        points = np.linalg.solve(np.asarray(atoms.cell).T, axis) * np.asarray(grid)  # grid steps per angstrom
        moving = np.abs(points)[np.abs(points) > 1e-6 * np.abs(points).max()]
        whole = points / moving.min()
        steps.append(next(k / moving.min() for k in range(1, 13) if np.abs(k * whole - np.round(k * whole)).max() < 1e-4))
    return steps


def _largest_prime(n: int) -> int:
    p = 2
    while p * p <= n:
        if n % p:
            p += 1
        else:
            n //= p
    return n


class EspressoSurface:
    noise_gpa = 0.05

    def __init__(self, home, store, cores, *, xc, pseudo, ecut, grid, degauss=0.01, smearing="mv",
                 procs=4, beta=0.4, bands=None, conv=1e-10, forces=True, stress=True, fft=None):
        self.home, self.store, self.cores = Path(home).resolve(), Path(store).resolve(), cores
        self.cfg = dict(xc=xc, pseudo=pseudo, ecut=ecut, grid=list(grid), degauss=degauss,
                        smearing=smearing, conv=conv)
        if fft:
            self.cfg["fft"] = list(fft)
        self.procs, self.beta, self.bands = procs, beta, bands
        self.forces, self.stress = forces, stress

    def deck(self, atoms, beta) -> str:
        c = self.cfg
        moments = atoms.get_initial_magnetic_moments()
        spin = np.abs(moments).max() > 0
        symbols = atoms.get_chemical_symbols()
        kinds = sorted({(s, round(float(m), 4)) for s, m in zip(symbols, moments)})
        label = {k: f"{k[0]}{i + 1}" if spin else k[0] for i, k in enumerate(kinds)}
        valence = 0.0
        species, start = [], []
        for i, k in enumerate(kinds):
            text = (self.home / c["pseudo"] / f"{k[0]}.upf").read_text(errors="replace")
            z = float(re.search(r'z_valence\s*=\s*"\s*([-.0-9EeDd+]+)"', text).group(1).replace("D", "E"))
            valence += z * sum((s, round(float(m), 4)) == k for s, m in zip(symbols, moments))
            species.append(f"{label[k]} 1.0 {k[0]}.upf")
            if spin:
                start.append(f"  starting_magnetization({i + 1})={k[1] / z:.6f},")
        metal = c["degauss"] > 0
        nb = self.bands or (math.ceil(valence / 2) + max(4, math.ceil(valence * (0.15 if spin else 0.12))))
        occ = (f"occupations='smearing', smearing='{c['smearing']}', degauss={c['degauss']}, nbnd={nb},"
               if metal else "occupations='fixed',")
        fft = "".join(f" nr{i + 1}={n}," for i, n in enumerate(c.get("fft", [])))
        fmt = lambda v: " ".join(f"{t:.12f}" for t in v)  # noqa: E731
        sites = "\n".join(f"{label[(s, round(float(m), 4))]} {fmt(p)}"
                          for s, m, p in zip(symbols, moments, atoms.get_scaled_positions(wrap=False)))
        return "\n".join([
            "&CONTROL", " calculation='scf', prefix='x', outdir='./tmp', disk_io='none',",
            f" pseudo_dir='{self.home / c['pseudo']}', tstress={_f(self.stress)}, tprnfor={_f(self.forces)},", "/",
            "&SYSTEM", f" ibrav=0, nat={len(atoms)}, ntyp={len(kinds)}, ecutwfc={c['ecut']}, ecutrho={4 * c['ecut']},{fft}",
            f" nspin={2 if spin else 1}, input_dft='{XC[c['xc']]}', {occ}", *start, "/",
            "&ELECTRONS", f" conv_thr={c['conv'] * len(atoms):.1e}, electron_maxstep=150, mixing_beta={beta},",
            " mixing_ndim=8, diagonalization='david',", "/",
            "ATOMIC_SPECIES", *species, "ATOMIC_POSITIONS crystal", sites,
            "K_POINTS automatic", " ".join(map(str, c["grid"])) + " 0 0 0",
            "CELL_PARAMETERS angstrom", *[fmt(v) for v in np.asarray(atoms.cell)], ""])

    def one(self, atoms) -> Point:
        base = self.deck(atoms, "BETA").replace(str(self.home), "HOME")
        key = hashlib.sha256(base.encode()).hexdigest()[:20]
        self.store.mkdir(parents=True, exist_ok=True)
        saved = self.store / f"{key}.json"
        if saved.is_file():
            return _point(json.loads(saved.read_text()))
        last = ""
        for beta in (self.beta, self.beta / 3, self.beta / 8):
            work = self.store / "work" / key
            shutil.rmtree(work, ignore_errors=True)
            work.mkdir(parents=True)
            (work / "in").write_text(self.deck(atoms, beta))
            env = dict(os.environ, OMP_NUM_THREADS="1", OPENBLAS_NUM_THREADS="1",
                       LD_LIBRARY_PATH=str(self.home), OMPI_ALLOW_RUN_AS_ROOT="1",
                       OMPI_ALLOW_RUN_AS_ROOT_CONFIRM="1")
            cmd = ["mpirun", "--oversubscribe", "--bind-to", "none", "-np", str(self.procs),
                   str(self.home / "pw.x"), "-npool", str(self.procs), "-in", "in"]
            self.cores.take(self.procs)
            t = time.time()
            try:
                with (work / "out").open("w") as fh:
                    subprocess.run(cmd, cwd=work, env=env, stdout=fh, stderr=subprocess.STDOUT, timeout=14400)
            finally:
                self.cores.give(self.procs)
            text = (work / "out").read_text(errors="replace")
            if "convergence has been achieved" in text and "JOB DONE" in text:
                row = parse(text, len(atoms), self.stress)
                row.update(cfg=self.cfg, beta=beta, wall=round(time.time() - t, 1), procs=self.procs,
                           symbols=atoms.get_chemical_symbols(), cell=np.asarray(atoms.cell).tolist(),
                           scaled=atoms.get_scaled_positions(wrap=False).tolist(),
                           start_moments=atoms.get_initial_magnetic_moments().tolist())
                saved.write_text(json.dumps(row))
                shutil.rmtree(work, ignore_errors=True)
                return _point(row)
            last = text[-600:]
        raise RuntimeError(f"SCF failed for {atoms.get_chemical_formula()} {self.cfg}: {last}")

    def evaluate_many(self, structures) -> list[Point]:
        with ThreadPoolExecutor(max_workers=max(1, len(structures))) as pool:
            return list(pool.map(self.one, structures))


def _f(flag: bool) -> str:
    return ".true." if flag else ".false."


def parse(text: str, n: int, stress: bool) -> dict:
    grab = lambda p: re.findall(p, text, re.M)  # noqa: E731
    row = {"energy": float(grab(r"^!\s+total energy\s+=\s+([-.0-9]+)")[-1]) * RY,
           "kpoints": int(grab(r"number of k points=\s+(\d+)")[0]),
           "iterations": int(grab(r"achieved in\s+(\d+) iter")[-1])}
    f = grab(r"atom\s+\d+ type\s+\d+\s+force =\s+([-.0-9E+]+)\s+([-.0-9E+]+)\s+([-.0-9E+]+)")[:n]
    row["forces"] = (np.array(f, float) * RY / BOHR).tolist() if f else [[0.0] * 3] * n
    if stress:
        lines = text.split("total   stress")[-1].splitlines()[1:4]
        row["stress"] = (-np.array([[float(v) for v in ln.split()[:3]] for ln in lines]) * RY_BOHR3_GPA).tolist()
    for kind in ("total", "absolute"):
        m = grab(kind + r" magnetization\s+=\s+([-.0-9]+)")
        if m:
            row[kind + "_moment"] = float(m[-1])
    m = grab(r"smearing contrib\. \(-TS\)\s+=\s+([-.0-9]+)")
    if m:
        row["minus_ts"] = float(m[-1]) * RY
    m = grab(r"PWSCF v\.([\d.]+)")
    row["version"] = m[0] if m else ""
    return row


def _point(row) -> Point:
    return Point(row["energy"], np.array(row["forces"]), np.array(row.get("stress", np.zeros((3, 3)))),
                 {k: row[k] for k in ("total_moment", "absolute_moment", "kpoints", "wall") if k in row})
