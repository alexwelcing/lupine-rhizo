"""Single-point periodic GFN controls for the pinned Ag–F–Li geometry pairs."""

import argparse
import hashlib
from importlib.metadata import version
import json
import os
from pathlib import Path
import re
import sys

for variable in ("OPENBLAS_NUM_THREADS", "OMP_NUM_THREADS", "MKL_NUM_THREADS"):
    os.environ[variable] = "1"

import numpy as np
from ase import Atoms
from ase.units import Bohr, Hartree
from tblite.exceptions import TBLiteRuntimeError
from tblite.interface import Calculator

HERE = Path(__file__).resolve().parent
KEYS = {0: "endpoint_initial", 3: "saddle", 6: "endpoint_final"}
SCC = {"max-iter": 250, "temperature": 0.00095, "mixer-damping": 0.4, "guess": 0}


def run(method, accuracy, structure):
    atoms = Atoms(
        structure["symbols"],
        positions=structure["positions_angstrom"],
        cell=structure["cell_angstrom"],
        pbc=structure["pbc"],
    )
    if len(atoms) not in (51, 95, 111) or not atoms.pbc.all() or sum(atoms.numbers) % 2 != 1:
        raise ValueError("Expected odd electron count in a study cell")
    cycles = []

    def log(message):
        for line in message.splitlines():
            tokens = line.split()
            if len(tokens) == 4 and re.fullmatch(r"[0-9]+", tokens[0]):
                cycles.append((int(tokens[0]), *map(float, tokens[1:])))

    calc = Calculator(
        method,
        atoms.numbers,
        atoms.positions / Bohr,
        charge=0.0,
        uhf=1,
        lattice=atoms.cell.array / Bohr,
        periodic=atoms.pbc,
        logger=log,
        color=False,
    )
    for k, v in dict(SCC, accuracy=accuracy).items():
        calc.set(k, v)
    try:
        res = calc.singlepoint()
    except TBLiteRuntimeError as exc:
        reason = str(exc).strip()
        if len(cycles) != SCC["max-iter"] or reason != f"SCF not converged in {len(cycles)} cycles":
            raise
        return {"status": "failed", "cycles": len(cycles), "reason": reason}
    if not cycles or cycles[-1][0] != len(cycles):
        raise RuntimeError("Missing or inconsistent iteration record")
    e = float(res.get("energy") * Hartree)
    f = -res.get("gradient") * Hartree / Bohr
    if f.shape != (len(atoms), 3) or not np.all(np.isfinite(f)) or not np.isfinite(e):
        raise RuntimeError("Invalid gradient or energy")
    norm = np.linalg.norm(f, axis=1)
    return {
        "status": "converged",
        "cycles": len(cycles),
        "last_energy_error_hartree": cycles[-1][2],
        "last_density_error": cycles[-1][3],
        "energy_ev": e,
        "max_force_ev_per_A": float(norm.max()),
        "rms_force_ev_per_A": float(np.sqrt(np.mean(norm**2))),
        "max_force_index": int(np.argmax(norm)),
        "forces_ev_per_A": np.round(f, 10).tolist(),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inputs", type=Path, default=HERE.parent / "inputs.json")
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.out.exists():
        parser.error("Choose a new output filename")
    p = json.loads(args.inputs.read_text(encoding="utf-8"))["path0"]
    if p["path_id"] != "mp-761269_2_1_1_-1_0" or p["reference"]["saddle_image_index"] != 3:
        raise ValueError("Wrong path")
    data = {
        "path_id": p["path_id"],
        "version": {k: version(k) for k in ("numpy", "ase", "tblite")},
        "scc_settings": SCC,
        "hartree_ev": Hartree,
        "bohr_A": Bohr,
        "charge": 0,
        "uhf": 1,
        "rows": [],
    }
    for method, accuracy in (("GFN1-xTB", 1.0), ("GFN1-xTB", 0.1), ("GFN2-xTB", 1.0)):
        for i, key in KEYS.items():
            for geometry, image in (
                ("input", p["input_images"][i]),
                ("relaxed", p["reference"][key]),
            ):
                row = {
                    "method": method,
                    "accuracy": accuracy,
                    "index": i,
                    "geometry": geometry,
                    "geometry_sha256": hashlib.sha256(
                        json.dumps(image, sort_keys=True, separators=(",", ":")).encode()
                    ).hexdigest(),
                }
                print(method, accuracy, i, geometry, file=sys.stderr, flush=True)
                row.update(run(method, accuracy, image))
                data["rows"].append(row)
                print(
                    row["status"],
                    row["cycles"],
                    row.get("energy_ev"),
                    row.get("max_force_ev_per_A"),
                    file=sys.stderr,
                    flush=True,
                )
                args.out.write_text(
                    json.dumps(data, indent=2, allow_nan=False) + "\n", encoding="utf-8"
                )


if __name__ == "__main__":
    main()
