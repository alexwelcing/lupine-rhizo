"""Basis sensitivity of direct RHF probes on frozen neutral singlets.

These sign reversals demonstrate model dependence, not a preferred basis or
a prediction of reactivity. Set LUPI_ROOT to opt into the gallery comparison.
"""

import os
from pathlib import Path

import numpy as np
import pytest
from lupine_distill import fields

pytestmark = pytest.mark.integration
BASES = ("STO-3G", "cc-pVDZ")


@pytest.fixture
def qm():
    pyscf = pytest.importorskip("pyscf")
    with pyscf.lib.with_omp_threads(1):
        yield pyscf


def _rhf(qm, symbols, xyz, basis):
    mol = qm.gto.M(
        atom=list(zip(symbols, xyz, strict=True)),
        unit="Angstrom",
        charge=0,
        spin=0,
        basis=basis,
        max_memory=1000,
        verbose=0,
    )
    solver = qm.scf.RHF(mol)  # Conventional four-centre integrals in both bases.
    solver.chkfile = None
    solver.conv_tol = 1e-10
    solver.kernel()
    return mol, fields._density_matrix(solver)


def test_water_midpoint_deformation_changes_sign(qm):
    # PubChem CID 962, Lupi curated/popular/water.xyz at viewer precision.
    xyz = np.array(
        [[0, 0, 0], [0.2774, 0.8929, 0.2544], [0.6068, -0.2383, -0.7169]], dtype=np.float32
    ).astype(float)
    bohr = qm.data.nist.BOHR
    midpoint = xyz[:2].mean(axis=0, keepdims=True) / bohr
    changes = []
    for basis in BASES:
        mol, dm = _rhf(qm, "OHH", xyz, basis)
        ref = qm.scf.hf.init_guess_by_atom(mol)  # Neutral spherical atoms in this basis.
        delta = fields._rho(mol, dm - ref, midpoint)[0] / bohr**3
        print(f"CID 962, first O–H midpoint, RHF/{basis} Δρ = {delta:+.8f} e/Å³")
        changes.append(delta)
    assert changes[0] < 0 < changes[1]


def _nitrile_potentials(qm, path, carbon_row):
    rows = np.loadtxt(path, dtype=str, skiprows=2)
    symbols = rows[:, 0].tolist()
    xyz = rows[:, 1:].astype(np.float32).astype(float)
    assert symbols[0] == "N" and symbols[carbon_row - 1] == "C"
    # Extend the C→N axis by 1.8 Å beyond N, using one-based gallery rows.
    axis = xyz[0] - xyz[carbon_row - 1]
    point = (xyz[0] + 1.8 * axis / np.linalg.norm(axis)) / qm.data.nist.BOHR
    volts = []
    for basis in BASES:
        mol, dm = _rhf(qm, symbols, xyz, basis)
        nuclear = np.sum(mol.atom_charges() / np.linalg.norm(mol.atom_coords() - point, axis=1))
        with mol.with_rinv_origin(point):
            electronic = np.einsum("ij,ji", dm, mol.intor("int1e_rinv"))
        volts.append((nuclear - electronic) * qm.data.nist.HARTREE2EV)
    return np.array(volts)


def test_gallery_nitrile_axial_potential_order_depends_on_basis(qm):
    root = os.environ.get("LUPI_ROOT")
    if not root:
        pytest.skip("Set LUPI_ROOT to compare Lupi gallery nitriles.")
    gallery = Path(root) / "apps/web/public/gallery/curated/organic"
    aceto, benzo = gallery / "acetonitrile.xyz", gallery / "benzonitrile.xyz"
    if not aceto.is_file() or not benzo.is_file():
        pytest.skip("Both gallery nitrile XYZ files are required under LUPI_ROOT.")
    a = _nitrile_potentials(qm, aceto, 3)
    b = _nitrile_potentials(qm, benzo, 8)
    for basis, x, y in zip(BASES, a, b, strict=True):
        print(
            f"RHF/{basis}, 1.8 Å beyond N, benzonitrile − acetonitrile = "
            f"{y:+.8f} − ({x:+.8f}) = {y - x:+.8f} V"
        )
    assert (b - a)[0] < 0 < (b - a)[1]
