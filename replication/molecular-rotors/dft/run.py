"""Single points on three supplied GFN2-xTB poses. See README.md for reruns."""

import argparse
import json
import platform
import sys
from pathlib import Path

import h5py
import numpy as np
import pyscf
import scipy
from pyscf import dft, gto
from pyscf.lib.parameters import BOHR
from verify import HERE, METHOD, POSES, read_pose


def solve(path, pose, output):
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
        print(pose, level, energy, file=sys.stderr, flush=True)
    output.mkdir(parents=True, exist_ok=True)
    (output / f"{pose}.json").write_text(json.dumps(record, indent=2, allow_nan=False) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path, default=HERE.parent / "structures.npz")
    parser.add_argument("--output", type=Path, default=HERE / "rerun")
    parser.add_argument("--pose", choices=POSES)
    args = parser.parse_args()
    for pose in (args.pose,) if args.pose else POSES:
        solve(args.input, pose, args.output)


if __name__ == "__main__":
    main()
