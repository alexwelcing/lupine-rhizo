"""Evaluate PBE analytic nuclear gradients on the archived molecular poses."""

import argparse
import json
import platform
import sys
from pathlib import Path

import h5py
import numpy as np
import pyscf
import scipy
from archived import HERE, METHOD, POSES, read_pose
from pyscf import dft, gto
from pyscf.lib.parameters import BOHR


def solve(path, pose, output, gradients=True):
    z, xyz, fingerprint = read_pose(path, pose)
    atoms = [(int(i), tuple(r)) for i, r in zip(z, xyz, strict=False)]
    mol = gto.M(
        atom=atoms,
        unit="Angstrom",
        max_memory=3400,
        verbose=0,
        **{k: METHOD[k] for k in ("charge", "spin", "basis", "cart", "symmetry")},
    )
    mf = dft.RKS(mol, xc=METHOD["xc"]).density_fit(auxbasis=METHOD["auxbasis"])
    mf.chkfile = None
    for key in ("conv_tol", "conv_tol_grad", "small_rho_cutoff", "max_cycle"):
        setattr(mf, key, METHOD[key])
    mf.with_df.build()
    record = {
        "pose": pose,
        "geometry_sha256": fingerprint,
        "method": METHOD,
        "versions": {
            "python": platform.python_version(),
            "pyscf": pyscf.__version__,
            "libxc": dft.libxc.libxc_version(),
            "numpy": np.__version__,
            "scipy": scipy.__version__,
            "h5py": h5py.__version__,
        },
        "nao": int(mol.nao),
        "naux": int(mf.with_df.get_naoaux()),
        "bohr_angstrom": BOHR,
        "nelectrons": int(mol.nelectron),
        "runs": [],
    }
    dm = None
    for level in (1, 2):
        mf.grids = dft.gen_grid.Grids(mol)
        mf.grids.level = level
        stats = {}

        def observe(state, stats=stats, level=level):
            stats.update(
                energy_change_hartree=float(state["e_tot"] - state["last_hf_e"]),
                orbital_gradient_norm=float(state["norm_gorb"]),
            )
            print(pose, level, state["cycle"] + 1, state["e_tot"], file=sys.stderr, flush=True)

        mf.callback = observe
        energy = mf.kernel(dm0=dm)
        if not mf.converged:
            raise RuntimeError(f"SCF failed for {pose} level {level}")
        dm = mf.make_rdm1()
        pieces = {k: float(mf.scf_summary[k]) for k in ("nuc", "e1", "coul", "exc")}
        record["runs"].append(
            {
                "level": level,
                "npts": len(mf.grids.weights),
                "cycles": int(mf.cycles),
                "converged": bool(mf.converged),
                "last_regular_cycle": dict(stats),
                "total_hartree": float(energy),
                "components_hartree": pieces,
                "trace_dm_s": float(np.einsum("ij,ji", dm, mf.get_ovlp())),
            }
        )
        if gradients:
            grad = mf.nuc_grad_method()
            grad.grid_response = True
            grad.auxbasis_response = True
            nuclear_gradient = grad.kernel()
            record["runs"][-1].update(
                grid_response=bool(grad.grid_response),
                auxbasis_response=bool(grad.auxbasis_response),
                gradient_hartree_bohr=nuclear_gradient.tolist(),
            )
            print(pose, level, energy, "gradient ready", file=sys.stderr, flush=True)
    output.mkdir(parents=True, exist_ok=True)
    with (output / f"{pose}.json").open("x") as f:
        f.write(json.dumps(record, indent=2, allow_nan=False) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=HERE / "rerun")
    parser.add_argument("--pose", choices=(*POSES, "alternate"), required=True)
    args = parser.parse_args()
    name = "alternate.npz" if args.pose == "alternate" else "structures.npz"
    solve(HERE / "inputs" / name, args.pose, args.output)


if __name__ == "__main__":
    main()
