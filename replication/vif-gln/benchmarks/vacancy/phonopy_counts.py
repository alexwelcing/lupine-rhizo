"""Count symmetry-reduced Phonopy displacements on the saved minimum and saddle cells.

Run with the directory of matching NAME.json metadata and NAME.npz coordinates.
Phonopy is only required to regenerate counts. The digest helper needs NumPy.
"""

import argparse
import hashlib
import importlib.metadata
import json
from pathlib import Path

import numpy as np

CASES = ("Cu4", "Al4", "Ni4", "Cu5", "Cu6", "Cu8")
SYMPREC = 1e-5
DISTANCE = 0.001


def digest(positions, side, element):
    """Identity of every site, in input order, with full periodic cubic cell in Å."""
    xyz = np.asarray(positions, dtype=float)
    if xyz.ndim != 2 or xyz.shape[1] != 3 or not np.isfinite(xyz).all() or not side > 0:
        raise ValueError("Invalid periodic coordinates")
    structure = dict(
        symbols=[element] * len(xyz),
        positions_angstrom=xyz.tolist(),
        cell_angstrom=(np.eye(3) * float(side)).tolist(),
        pbc=[True] * 3,
    )
    encoded = json.dumps(structure, separators=(",", ":"), sort_keys=True, allow_nan=False)
    return hashlib.sha256(encoded.encode("utf-8")).hexdigest()


def audit_sites(stabilizers, probes=None, distance=DISTANCE):
    """Orbit counts by dimension of the site-fixed vector space.

    A centered single-site scheme spanning the three Cartesian directions
    by site symmetry needs at least max(1, 2*f) actual probes at this site.
    The separate study note gives the projection argument.
    """
    histogram = [0] * 4
    if probes is not None:
        by_site = {i: [] for i in stabilizers}
        for d in probes:
            by_site[int(d["number"])].append(np.array(d["displacement"]) / distance)
    for i, H in stabilizers.items():
        # Cubic cell axes mean fractional rotations act in Cartesian coordinates too.
        S = np.sum(H, axis=0)
        f, remainder = divmod(int(np.trace(S)), len(H))
        if not (
            0 <= f <= 3
            and not remainder
            and np.array_equal(S, S.T)
            and np.array_equal(S @ S, len(H) * S)
        ):
            raise ValueError("Invalid site projection")
        histogram[f] += 1
        if probes is not None:
            vs = np.array(by_site[i])
            cover = np.vstack([H @ v for v in vs])
            if len(vs) < max(1, 2 * f) or np.linalg.matrix_rank(cover, tol=1e-10) != 3:
                raise ValueError("Displacements do not span the site")
            for v in vs:
                if np.min(np.linalg.norm(cover + v, axis=1)) > 1e-10:
                    raise ValueError("Missing minus displacement")
    return {
        "fixed_dimensions": histogram,
        "site_lower_bound": sum(n * max(1, 2 * f) for f, n in enumerate(histogram)),
    }


def from_actions(ops, probes=None):
    """Recompute the lower bound offline from signed Cartesian site actions."""
    p, sign = ops
    site_map = p[:, ::3] // 3
    representatives = np.unique(np.min(site_map, axis=0))
    # Column k is the signed image of axis k at the first atom.
    rotations = (np.eye(3, dtype=int)[p[:, :3] % 3] * sign[:, :3, None]).transpose(0, 2, 1)
    groups = {j: rotations[site_map[:, j] == j] for j in representatives}
    return audit_sites(groups, probes)


def count(positions, side, element="Cu", *, symprec=SYMPREC, distance=DISTANCE, seeds=None):
    """Count generated displaced cells. No undisplaced reference is included."""
    from phonopy import Phonopy
    from phonopy.structure.atoms import PhonopyAtoms

    xyz = np.asarray(positions, dtype=float)
    key = digest(xyz, side, element)
    atoms = PhonopyAtoms(symbols=[element] * len(xyz), positions=xyz, cell=float(side) * np.eye(3))
    ph = Phonopy(
        atoms,
        supercell_matrix=[1, 1, 1],
        primitive_matrix=np.eye(3),
        is_symmetry=True,
        symprec=symprec,
    )
    shifted = (ph.supercell.positions - xyz) / side
    if np.max(abs(shifted - np.rint(shifted))) * side > 1e-9:
        raise ValueError("Phonopy site order changed")
    sym = ph.symmetry
    report = {
        "geometry_sha256": key,
        "atoms": len(xyz),
        "operations": len(sym.symmetry_operations["rotations"]),
        "independent_atoms": len(sym.get_independent_atoms()),
    }
    for name, diagonal in [("cartesian", False), ("diagonal", True)]:
        for tag, pm in [("both", True), ("auto", "auto")]:
            ph.generate_displacements(distance=distance, is_diagonal=diagonal, is_plusminus=pm)
            probes = ph.dataset["first_atoms"]
            if not np.allclose(
                np.linalg.norm([d["displacement"] for d in probes], axis=1),
                distance,
                atol=1e-12,
                rtol=0,
            ):
                raise ValueError("Unexpected displacement magnitude")
            report[name + "_" + tag] = len(probes)
            if diagonal and pm == "auto":
                stabilizers = {
                    int(i): sym.get_site_symmetry(i) for i in sym.get_independent_atoms()
                }
                report.update(audit_sites(stabilizers, probes, distance))
                if seeds is not None:
                    seeds.extend(
                        [[int(d["number"]), *map(float, d["displacement"])] for d in probes]
                    )
    return report


def study(directory, seeds=None):
    cases = {}
    for name in CASES:
        meta = json.loads((directory / f"{name}.json").read_text())
        element, n = meta["symbol"], meta["n"]
        if element + str(n) != name or meta["atoms"] != 4 * n**3 - 1:
            raise ValueError(f"Incorrect metadata for {name}")
        with np.load(directory / f"{name}.npz", allow_pickle=False) as coords:
            data = {}
            for site, label in (("x", "minimum"), ("y", "saddle")):
                x = coords[site]
                if x.shape != (meta["atoms"], 3):
                    raise ValueError(f"Incorrect atom count for {name}")
                save = seeds.setdefault(site, []) if name == "Cu8" and seeds is not None else None
                data[label] = count(x, n * meta["a"], element, seeds=save)
            cases[name] = data
    versions = {
        k: importlib.metadata.version(k) for k in ("numpy", "phonopy", "spglib", "phonors", "symfc")
    }
    return dict(
        versions=versions,
        symprec_angstrom=SYMPREC,
        distance_angstrom=DISTANCE,
        supercell_matrix=[1, 1, 1],
        primitive_matrix=np.eye(3, dtype=int).tolist(),
        cases=cases,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--seeds", type=Path, help="Save Cu8 diagonal-auto probes in Cartesian Å")
    args = parser.parse_args()
    seeds = {}
    result = study(args.directory, seeds)
    if args.seeds:
        with args.seeds.open("x", encoding="utf-8") as out:
            print(json.dumps(seeds, separators=(",", ":"), allow_nan=False), file=out)
    print(json.dumps(result, indent=2, allow_nan=False))
