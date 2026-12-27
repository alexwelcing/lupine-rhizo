"""Run models over crystals: at each model's own rest shape, and at the reference rest shapes.

    python -m response.campaign_models KEY [KEY...] --out RESULTS [--bits 32 64] [--references DFT_RECORDS]

The second measurement is what separates "the model has the wrong lattice" from "the model has the
wrong stiffness at the right lattice".
"""
from __future__ import annotations

import argparse
import json
import time
import traceback
from pathlib import Path

import numpy as np

from . import measure
from .crystals import METALS, crystal
from .models import MODELS, check_dtype, load
from .surface import AseSurface


def summary(atoms, curve, settled=None) -> dict:
    c = curve.stiffness()
    row = dict(cell=np.asarray(atoms.cell).tolist(), scaled=atoms.get_scaled_positions().tolist(),
               symbols=atoms.get_chemical_symbols(), volume=atoms.get_volume(), stiffness_gpa=c.tolist(),
               clamped_gpa=curve.stiffness(False).tolist(),
               step_error_gpa=np.abs(c - curve.stiffness(h=curve.hessian - curve.step_error)).tolist(),
               energy_over_stress_route=[float(e / curve.hessian[a, a]) if curve.hessian[a, a] else None
                                         for a, e in zip(curve.axes, curve.energy_route)],
               frequencies_thz=curve.frequencies_thz().tolist() if len(atoms) > 1 else [],
               symmetry_error=curve.symmetry_error, independent=curve.independent)
    if settled:
        row.update(energy=settled.energy, pressure_gpa=settled.pressure_gpa, steps=settled.steps, extra=settled.extra)
    return row


def shapes(folder: Path, materials) -> dict:
    """The rest shape of each crystal in each functional, from the best reference calculation so far."""
    from .compile import measured

    out = {}
    for m in materials:
        out[m] = {xc: dict(cell=rows[0][1]["cell"], scaled=rows[0][1]["scaled"], same_cell=m == "Ti")
                  for xc, rows in measured(folder, m, "cell").items()}
    return out


def main():
    p = argparse.ArgumentParser()
    p.add_argument("keys", nargs="+")
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--bits", type=int, nargs="+", default=[64, 32])
    p.add_argument("--materials", nargs="+", default=METALS + ["Ti", "Si", "MgO"])
    p.add_argument("--references", type=Path)
    a = p.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    refs = shapes(a.references, a.materials) if a.references else {}
    for key in a.keys:
        best = MODELS[key].bits
        for bits in a.bits:
            t = time.time()
            path = a.out / f"{key}-fp{bits}.json"
            try:
                if bits == 32 and 64 in a.bits and MODELS[key].kind in ("sevennet", "equiformer"):
                    raise ValueError("run --bits 32 on its own: the FP64 run has changed what these codes mean by float")
                calc = load(key, bits)
            except Exception as ex:
                print("CANNOT LOAD", key, bits, repr(ex)[:300], flush=True)
                if not isinstance(ex, ValueError):
                    traceback.print_exc()
                continue
            surf = AseSurface(calc)
            rows = json.loads(path.read_text()) if path.is_file() else {}
            for name in a.materials:
                rival = rows.setdefault(f"{name}@rival", {})
                if name not in ("Si", "MgO") and "own" not in rival:
                    try:
                        rest = measure.settle(crystal(name, cell="rival"), surf, pressure_tol=0.02 if bits == 64 else 0.2)
                        rival.clear()
                        rival["own"] = dict(symbols=rest.atoms.get_chemical_symbols(), volume=rest.atoms.get_volume(), energy=rest.energy)
                    except Exception as ex:
                        rival["error"] = repr(ex)[:300]
                        print("FAILED", key, bits, name, "rival", repr(ex)[:200], flush=True)
                for kind in ("primitive", "zone-boundary"):
                    if kind == "zone-boundary" and name not in METALS:
                        continue
                    tag = name if kind == "primitive" else f"{name}@zb"
                    strain = kind == "primitive"
                    row = rows.setdefault(tag, {})
                    try:
                        if "own" not in row:
                            atoms = crystal(name, cell=kind)
                            loose = 0.02 if bits == 64 else 0.2
                            s = measure.settle(atoms, surf, pressure_tol=loose, force_tol=1e-3 if bits == 64 else 5e-3)
                            row["own"] = summary(s.atoms, measure.bend(s.atoms, surf, strain=strain), s)
                        for level, cell in refs.get(name, {}).items():
                            if bits < best:
                                continue
                            atoms = _onto(crystal(name, cell=kind), cell)
                            if level in row and abs(row[level]["volume"] / atoms.get_volume() - 1) < 3e-4:
                                continue  # the reference has not moved since
                            row[level] = summary(atoms, measure.bend(atoms, surf, strain=strain))
                    except Exception as ex:
                        row["error"] = repr(ex)[:300]
                        print("FAILED", key, bits, tag, repr(ex)[:200], flush=True)
            path.write_text(json.dumps(dict(rows, _model=dict(vars(MODELS[key]), bits=bits, dtype=check_dtype(calc)))))
            cu = rows.get("Cu", {}).get("own")
            print("DONE", key, bits, check_dtype(calc), "Cu", cu and np.round([cu["stiffness_gpa"][0][0],
                  cu["stiffness_gpa"][0][1], cu["stiffness_gpa"][3][3]], 2), round(time.time() - t, 1), "s", flush=True)


def _onto(atoms, ref):
    """Put a crystal at a reference rest shape: scale to its volume, or take its cell when it is the same cell."""
    cell = np.array(ref["cell"])
    if len(ref["scaled"]) == len(atoms) and len(atoms) > 1 and np.allclose(
            np.abs(np.linalg.det(cell)) / len(atoms), atoms.get_volume() / len(atoms), rtol=0.3) and ref.get("same_cell"):
        atoms.set_cell(cell, scale_atoms=True)
        atoms.set_scaled_positions(ref["scaled"])
        return atoms
    per = np.abs(np.linalg.det(cell)) / len(ref["scaled"])
    atoms.set_cell(np.asarray(atoms.cell) * (per * len(atoms) / atoms.get_volume()) ** (1 / 3), scale_atoms=True)
    return atoms


if __name__ == "__main__":
    main()
