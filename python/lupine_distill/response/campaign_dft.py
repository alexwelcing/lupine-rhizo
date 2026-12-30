"""Reference calculations: every crystal, functional and convergence setting through one path.

    python -m response.campaign_dft --home STAGE --out RESULTS --cores 44 plan.json

A plan is a list of jobs. Each job settles a crystal, bends it at one or more settings and writes
one JSON record per setting. Settings are never averaged: the record says what was used.
"""
from __future__ import annotations

import argparse
import json
import sys
import time
import traceback
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np

from . import measure, symmetry
from .crystals import crystal
from .espresso import Cores, EspressoSurface, grid_for, grid_step, real_space_grid


def record(job, setting, settled, curve, surface) -> dict:
    atoms = settled.atoms
    c = curve.stiffness()
    diag = np.array([curve.hessian[a, a] for a in curve.axes])
    with np.errstate(divide="ignore", invalid="ignore"):
        route = np.array(curve.energy_route) / diag
    return dict(
        material=job["material"], magnetic=job.get("magnetic", "none"), code="espresso", setting=setting,
        config=surface.cfg, cell=np.asarray(atoms.cell).tolist(), scaled=atoms.get_scaled_positions().tolist(),
        symbols=atoms.get_chemical_symbols(), volume=atoms.get_volume(), energy=settled.energy,
        pressure_gpa=settled.pressure_gpa, state=settled.extra, independent=curve.independent,
        stiffness_gpa=c.tolist(), clamped_gpa=curve.stiffness(False).tolist(),
        step_error_gpa=np.abs(c - curve.stiffness(h=curve.hessian - curve.step_error)).tolist(),
        frequencies_thz=curve.frequencies_thz().tolist() if len(atoms) > 1 else [],
        hessian=curve.hessian.tolist(), energy_over_stress_route=route.tolist(),
        symmetry_error=curve.symmetry_error, evaluations=curve.evaluations)


def _from_record(atoms, old):
    atoms = atoms.copy()
    atoms.set_cell(old["cell"], scale_atoms=True)
    atoms.set_scaled_positions(old["scaled"])
    h = np.array(old.get("hessian") or np.zeros((6, 6)))
    return atoms, h if np.abs(h[:6, :6]).max() > 0 else None


def _from_small_cell(atoms, old):
    """A doubled cell rests at the volume of the small one, and answers pressure just as it does."""
    atoms = atoms.copy()
    n = len(atoms)
    atoms.set_cell(np.asarray(atoms.cell) * (old["volume"] / len(old["symbols"]) * n / atoms.get_volume()) ** (1 / 3), scale_atoms=True)
    w = symmetry.KELVIN_WEIGHT
    h = np.zeros((6 + 3 * n,) * 2)
    h[:6, :6] = np.array(old["stiffness_gpa"]) * np.outer(w, w) * atoms.get_volume() / measure.EV_A3_TO_GPA
    return atoms, h


def energies(job, home, out, cores):
    """Both packings once more at their rest shapes, on a finer real-space grid: r2SCAN energies move by meV with it."""
    s, state = job["settings"][0], job.get("magnetic", "none")
    path = out / f"{job['material']}-{state}-pair-{s['xc']}-{s['name']}.json"
    if path.is_file():
        return
    row = dict(material=job["material"], setting=s)
    for shape, file in job["pair"].items():
        old = json.loads((out / file).read_text())
        atoms, _ = _from_record(crystal(job["material"], state, "rival" if shape == "rival" else "primitive"), old)
        c = old["config"]
        c = dict(c, **{k: s[k] for k in ("pseudo", "ecut") if k in s})
        surf = EspressoSurface(home, out / "points", cores, xc=c["xc"], pseudo=c["pseudo"], ecut=c["ecut"], grid=c["grid"],
                               degauss=c["degauss"], fft=real_space_grid(atoms, c["ecut"], s["finer"]), procs=s.get("procs", 4))
        p = surf.one(atoms)
        row[shape] = dict(energy=p.energy, config=surf.cfg, state=p.extra, before=old["energy"], volume=old["volume"])
    path.write_text(json.dumps(row))
    print(f"DONE {job['material']} pair {1000 * (row['rival']['energy'] - row['own']['energy']):.1f} meV, "
          f"was {1000 * (row['rival']['before'] - row['own']['before']):.1f}", flush=True)


def run(job, home, out, cores):
    if job.get("pair"):
        return energies(job, home, out, cores)
    name = "-".join(str(job[k]) for k in ("material", "magnetic", "tag") if job.get(k))
    atoms = crystal(job["material"], job.get("magnetic", "none"), job.get("cell", "primitive"))
    guess = None
    start = out / f"{name}-PBE-coarse.json"
    if start.is_file():  # any other setting is a small correction to this one
        atoms, guess = _from_record(atoms, json.loads(start.read_text()))
    for s in job["settings"]:
        path = out / f"{name}-{s['name']}.json"
        if path.is_file():
            atoms, guess = _from_record(atoms, json.loads(path.read_text()))
            continue
        small = out / f"{job['material']}-{job.get('magnetic', 'none')}-{s['name']}.json"
        if job.get("cell") == "zone-boundary" and small.is_file():
            atoms, guess = _from_small_cell(atoms, json.loads(small.read_text()))
        t = time.time()
        surf = EspressoSurface(home, out / "points", cores, xc=s["xc"], pseudo=s["pseudo"], ecut=s["ecut"],
                               grid=s.get("grid") or grid_for(atoms, s["spacing"]), degauss=s["degauss"],
                               fft=real_space_grid(atoms, s["ecut"], s["finer"]) if s.get("finer") else None,
                               procs=s.get("procs", 4), beta=s.get("beta", 0.4))
        settled = measure.settle(atoms, surf, pressure_tol=s.get("pressure_tol", 0.1), hessian=guess)
        atoms, guess = settled.atoms, settled.hessian
        if job.get("rest_only"):
            row = dict(material=job["material"], magnetic=job.get("magnetic", "none"), code="espresso", setting=s,
                       config=surf.cfg, cell=np.asarray(atoms.cell).tolist(), scaled=atoms.get_scaled_positions().tolist(),
                       symbols=atoms.get_chemical_symbols(), volume=atoms.get_volume(), energy=settled.energy,
                       pressure_gpa=settled.pressure_gpa, state=settled.extra, hessian=settled.hessian.tolist())
            path.write_text(json.dumps(row))
            print(f"DONE {name} {s['name']} V={atoms.get_volume():.3f} E={settled.energy:.5f} m={settled.extra.get('absolute_moment')}", flush=True)
            continue
        on_grid = s.get("finer") and len(atoms) > 1  # moves of whole grid steps are long, so a second length is needed
        curve = measure.bend(atoms, surf, strain=job.get("strain", True), displacement=job.get("displacement", True),
                             strain_step=s.get("step", 0.005), two_steps=s.get("two_steps", bool(on_grid)),
                             **(dict(move_step=grid_step(atoms, surf.cfg["fft"])) if on_grid else {}))
        row = record(job, s["name"], settled, curve, surf)
        row["wall"] = round(time.time() - t, 1)
        path.write_text(json.dumps(row))
        c = np.array(row["stiffness_gpa"])
        parts = symmetry.independent_components([d for d in symmetry.representation(atoms, displacement=False)])
        text = " ".join(f"C{a + 1}{b + 1}={c[a, b]:.1f}" for a, b in parts)
        print(f"DONE {name} {s['name']} grid={surf.cfg['grid']} V={atoms.get_volume():.3f} {text} "
              f"P={settled.pressure_gpa:.3f} m={settled.extra.get('absolute_moment')} f={row['frequencies_thz'][-1:]} "
              f"{row['wall']}s", flush=True)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("plan")
    p.add_argument("--home", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--cores", type=int, required=True)
    p.add_argument("--at-once", type=int, default=12)
    a = p.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    cores, failed = Cores(a.cores), []

    def guarded(job):
        try:
            run(job, a.home, a.out, cores)
        except Exception as ex:  # one crystal failing must not stop the others, but it must be seen
            traceback.print_exc()
            failed.append((job["material"], str(ex)[:300]))
            print("FAILED", job["material"], job.get("tag"), str(ex)[:300], flush=True)

    with ThreadPoolExecutor(a.at_once) as pool:
        list(pool.map(guarded, json.loads(Path(a.plan).read_text())))
    print("FINISHED failed=", failed, flush=True)
    sys.exit(bool(failed))


if __name__ == "__main__":
    main()
