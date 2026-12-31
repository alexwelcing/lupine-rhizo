"""Scientific and resource checks for the isolated molecular field solver."""

from __future__ import annotations

from types import SimpleNamespace

import numpy as np
import pytest
from lupine_distill import fields


@pytest.mark.unit
@pytest.mark.parametrize(
    "numbers,positions,charge,multiplicity",
    [
        ([], [], 0, 1),
        ([True], [[0, 0, 0]], 0, 2),
        ([54], [[0, 0, 0]], 0, 1),
        ([1], [[0, 0, False]], 0, 2),
        ([1], [[0, 0, float("nan")]], 0, 2),
        ([1], [[float("inf"), 0, 0]], 0, 2),
        ([1], [[10**500, 0, 0]], 0, 2),
        ([1], [[0, 0]], 0, 2),
        ([1], [[0, 0, 0]], 0, 1),  # one electron cannot form a singlet
        ([1], [[0, 0, 0]], 1, 1),  # no electrons
        ([2], [[0, 0, 0]], -1, 2),  # insufficient basis capacity
        ([1], [[0, 0, 0]], False, 2),
        ([1], [[0, 0, 0]], 0, 2.0),
        ([1, 1], [[0, 0, 0]], 0, 1),
        ([1, 1], [[0, 0, 0], [0, 0, 0.1]], 0, 1),
        ([1, 1], [[0, 0, 0], [25, 0, 0]], 0, 1),
        ([36] * 17, [[n, 0, 0] for n in range(17)], 0, 1),
        ([1] * 97, [[n // 10, n % 10, 0] for n in range(97)], 0, 2),
    ],
)
def test_unsupported_input_rejected_before_scf(numbers, positions, charge, multiplicity):
    with pytest.raises(ValueError):
        fields.calculate(numbers, positions, charge, multiplicity)


@pytest.mark.unit
def test_lattice_order_padding_and_budget():
    positions = np.array([[0, 0, 0], [24, 24, 24], [12, 12, 12]])
    origin, shape, step, coords = fields._lattice(positions)
    assert len(coords) == np.prod(shape) <= 250_000
    assert np.all(coords.min(axis=0) <= -3)
    assert np.all(coords.max(axis=0) >= 27)
    np.testing.assert_allclose(coords[0], origin)
    np.testing.assert_allclose(coords[1], np.add(origin, [0, 0, step]))
    np.testing.assert_allclose(coords[shape[2]], np.add(origin, [0, step, 0]))
    for site in positions:
        assert np.linalg.norm(coords - site, axis=1).min() > 0


@pytest.mark.unit
def test_failed_scf_or_wrong_population_is_never_published():
    with pytest.raises(RuntimeError, match="converge"):
        fields._density_matrix(SimpleNamespace(converged=False))
    fake = SimpleNamespace(
        converged=True,
        e_tot=-1.0,
        mol=SimpleNamespace(nelec=(1, 0)),
        make_rdm1=lambda: np.array([[[0]], [[1]]]),
        get_ovlp=lambda: np.eye(1),
    )
    with pytest.raises(RuntimeError, match="populations"):
        fields._density_matrix(fake)


@pytest.fixture
def qm():
    pyscf = pytest.importorskip("pyscf")
    with pyscf.lib.with_omp_threads(2):
        yield pyscf


@pytest.mark.integration
def test_water_fields_against_direct_coulomb_integrals(qm):
    numbers = [8, 1, 1]
    positions = [[0, 0, 0], [0.757, 0, 0.586], [-0.757, 0, 0.586]]
    result = fields.calculate(numbers, positions, 0, 1)
    assert "RHF" in result["method"]
    for name in ("potential", "deformation"):
        array = result[name]
        assert array.shape == tuple(result["shape"])
        assert array.flags.c_contiguous
        assert np.isfinite(array).all()

    # Independent conventional (four-centre) RHF. Evaluate the electrostatic
    # potential directly at grid sites using the nuclear attraction operator.
    mol = qm.gto.M(atom=list(zip(numbers, positions, strict=True)), basis="sto-3g", verbose=0)
    direct = qm.scf.RHF(mol)
    direct.chkfile = None
    direct.kernel()
    assert direct.converged
    assert result["energyHartree"] == pytest.approx(direct.e_tot, abs=2e-4)
    dm = direct.make_rdm1()
    delta = dm - qm.scf.hf.init_guess_by_atom(mol)
    bohr = qm.data.nist.BOHR
    step = result["step"]
    origin = np.asarray(result["origin"])
    for site in ([0, 0, -1.5], [0, 0, 2], [0.38, 0, 0.293], [2, 2, 2]):
        index = np.rint((site - origin) / step).astype(int)
        r = (origin + index * step) / bohr
        nuclear = sum(mol.atom_charges() / np.linalg.norm(mol.atom_coords() - r, axis=1))
        with mol.with_rinv_origin(r):
            electronic = np.sum(dm * mol.intor("int1e_rinv"))
        volts = (nuclear - electronic) * qm.data.nist.HARTREE2EV
        assert result["potential"][tuple(index)] == pytest.approx(volts, abs=0.06)
        ao = mol.eval_gto("GTOval_sph", r[None])[0]
        deformation = ao @ delta @ ao / bohr**3
        assert result["deformation"][tuple(index)] == pytest.approx(deformation, abs=2e-4)

    # The Monte Carlo cloud estimates the electron centroid from the full
    # molecular density. Compare with the analytic first moment in Å.
    points = result["points"]
    assert points.shape == (60_000, 3)
    centroid = np.einsum("pij,ij->p", mol.intor("int1e_r"), dm) * bohr / mol.nelectron
    np.testing.assert_allclose(points.mean(axis=0), centroid, atol=0.01)


@pytest.mark.integration
def test_direct_probes_reuse_state_and_match_coulomb_integrals(qm, monkeypatch):
    numbers = [8, 1, 1]
    positions = [[0, 0, 0], [0.757, 0, 0.586], [-0.757, 0, 0.586]]
    args = numbers, positions, 0, 1
    _, state = fields.calculate_with_state(*args)
    mol = qm.gto.M(atom=list(zip(numbers, positions, strict=True)), basis="sto-3g", verbose=0)
    assert len(state) == 2 * mol.nao**2 * 8
    dm = np.frombuffer(state, dtype=np.float64, count=mol.nao**2).reshape(mol.nao, mol.nao)
    delta = dm - qm.scf.hf.init_guess_by_atom(mol)
    probes = [[0, 0, -1.5123], [0.32, 0, 0.5], [1.00003, 0, 0.803], [2, 3, 4]]
    bohr = qm.data.nist.BOHR
    coords = np.array(probes) / bohr
    # Independent batched integrals on the orbital basis of the same DF-HF
    # state. The display grid uses an auxiliary fit for the electronic term.
    radii = np.linalg.norm(coords[:, None] - mol.atom_coords(), axis=2)
    nuclear = (1 / radii) @ mol.atom_charges()
    electronic = np.einsum("kij,ij->k", mol.intor("int1e_grids", grids=coords), dm)
    potential = (nuclear - electronic) * qm.data.nist.HARTREE2EV
    ao = mol.eval_gto("GTOval_sph", coords)
    deformation = np.einsum("ki,ij,kj->k", ao, delta, ao) / bohr**3

    def forbidden(*args, **kwargs):
        pytest.fail("direct probes may not rerun HF or resample the field")

    for name in ("_solve", "_neutral_atoms", "_lattice", "_fields", "_samples"):
        monkeypatch.setattr(fields, name, forbidden)
    result = fields.probe_fields(*args, state, probes)
    np.testing.assert_allclose(result["potential"], potential, atol=1e-10, rtol=0)
    np.testing.assert_allclose(result["deformation"], deformation, atol=1e-10, rtol=0)

    near = [[0, 0, 0], [0, 5e-7, 0], [0, 0, 1e-6], [0.757001, 0, 0.586], [0, 2e-6, 0]]
    result = fields.probe_fields(*args, state, near)
    assert result["potential"][:-1] == [None] * 4
    assert result["potential"][-1] > 1e6
    assert np.isfinite(result["deformation"]).all()


@pytest.mark.integration
def test_direct_water_profile_separates_rotation_from_stretch(qm):
    from scipy.spatial.transform import Rotation

    half = np.deg2rad(104.5 / 2)
    s, c = np.sin(half), np.cos(half)
    directions = np.array([[0, 0, 0], [s, c, 0], [-s, c, 0]])
    rotate = Rotation.from_euler("xyz", [23, 48, 73], degrees=True).as_matrix()

    def profile(stretch, rotation):
        lengths = np.array([0, 0.9584 + stretch, 0.9584])
        positions = (lengths[:, None] * directions) @ rotation
        args = [8, 1, 1], positions.tolist(), 0, 1
        _, state = fields.calculate_with_state(*args)
        # Probe 70% along each O–H. Interpolation on the coarse display grid
        # can reverse the sign here when the molecule rotates.
        probes = np.vstack((positions[1:] * 0.7, positions[1:] * 0.5))
        return fields.probe_fields(*args, state, probes.tolist())

    symmetric = profile(0, np.eye(3))
    rotated = profile(0, rotate)
    stretched = profile(0.02, rotate)
    for key in ("potential", "deformation"):
        np.testing.assert_allclose(symmetric[key][::2], symmetric[key][1::2], atol=1e-8, rtol=0)
        np.testing.assert_allclose(rotated[key], symmetric[key], atol=1e-8, rtol=0)
    assert symmetric["deformation"][0] == pytest.approx(0.10076, abs=1e-4)
    assert stretched["deformation"][0] - stretched["deformation"][1] > 0.015
    assert stretched["potential"][1] - stretched["potential"][0] > 1.5
    # At this orientation the 0.18 Å display grid actually ranked the two
    # midpoints backwards. Check the original counterexample in input space.
    adverse = Rotation.from_euler("z", 140, degrees=True).as_matrix().T
    midpoint = profile(0.02, adverse)["deformation"][2:]
    assert midpoint[0] - midpoint[1] == pytest.approx(0.03894145, abs=1e-6)


@pytest.mark.integration
@pytest.mark.parametrize(
    "numbers,positions,charge",
    [
        ([36], [[0, 0, 0]], 0),
        ([1, 1], [[-0.37, 0, 0], [0.37, 0, 0]], 0),
        ([17], [[0, 0, 0]], -1),
    ],
)
def test_fitted_potential_conserves_charge(qm, numbers, positions, charge):
    from pyscf.gto.ft_ao import ft_ao

    mol = qm.gto.M(
        atom=list(zip(numbers, positions, strict=True)), basis="sto-3g", charge=charge, verbose=0
    )
    reference = fields._neutral_atoms(numbers)
    _, dm, aux, fit, _ = fields._solve(mol, reference)
    integrated = ft_ao(aux, np.zeros((1, 3))).real[0] @ fit
    assert integrated == pytest.approx(mol.nelectron, abs=1e-9)

    # Compare with direct AO Coulomb integrals. Even a few thousandths of an
    # electron in the fit produce a false monopole that dominates the true
    # quadrupole of H₂ in the far field.
    grid = np.array([[0, 0, 4.0], [0, 0, 100.0]])
    potential, _ = fields._fields(mol, aux, fit, dm - reference, grid)
    for point, fitted, tolerance in zip(grid, potential, (1e-3, 1e-7), strict=True):
        r = point / qm.data.nist.BOHR
        nuclear = sum(mol.atom_charges() / np.linalg.norm(mol.atom_coords() - r, axis=1))
        with mol.with_rinv_origin(r):
            electronic = np.sum(dm * mol.intor("int1e_rinv"))
        direct = (nuclear - electronic) * qm.data.nist.HARTREE2EV
        assert fitted == pytest.approx(direct, abs=tolerance)


@pytest.mark.integration
def test_open_shell_ion_and_seeded_samples(qm):
    args = ([1, 1], [[0, 0, -0.5], [0, 0, 0.5]], 1, 2)
    ion = fields.calculate(*args)
    assert "UHF" in ion["method"]
    assert ion["deformation"].sum() * ion["step"] ** 3 == pytest.approx(-1, abs=0.01)
    assert ion["potential"].min() > 0
    np.testing.assert_array_equal(ion["points"], fields.calculate(*args)["points"])


@pytest.mark.integration
def test_extra_electron_reverses_deformation_and_far_field_sign(qm):
    result = fields.calculate([17], [[0, 0, 0]], -1, 1)
    assert result["deformation"].sum() * result["step"] ** 3 == pytest.approx(1, abs=0.01)
    # Far outside chloride the leading potential is -e / (4π ε0 r).
    assert result["potential"][0, 0, 0] == pytest.approx(
        -14.399645 / np.linalg.norm(result["origin"]), abs=0.02
    )


@pytest.mark.integration
def test_triplet_oxygen_converges(qm):
    triplet = fields.calculate([8, 8], [[0, 0, 0], [1.21, 0, 0]], 0, 3)
    assert "UHF" in triplet["method"]
    assert triplet["energyHartree"] == pytest.approx(-147.6341, abs=0.001)


@pytest.mark.integration
def test_heavy_atom_auxiliary_resolves_the_core(qm):
    # Def2-JKFIT alone assumes an ECP on iodine. Compare the all-electron
    # mixed basis with direct STO-3G RHF for hydrogen iodide.
    mol = qm.gto.M(atom="I 0 0 0; H 0 0 1.609", basis="sto-3g", verbose=0)
    reference = fields._neutral_atoms([53, 1])
    energy, _, aux, fit, method = fields._solve(mol, reference)
    assert "ETB" in method
    direct = qm.scf.RHF(mol)
    direct.chkfile = None
    direct.kernel(dm0=reference)
    assert direct.converged
    assert energy == pytest.approx(direct.e_tot, abs=0.002, rel=0)
    coords = np.array([[0, 0, -4], [2, 0, 0], [4, 0, 3], [0, 0, 8]])
    expected = np.einsum("kij,ij->k", mol.intor("int1e_grids", grids=coords), direct.make_rdm1())
    actual = fields._potential_basis(aux)(coords, fit)
    np.testing.assert_allclose((actual - expected) * qm.data.nist.HARTREE2EV, 0, atol=0.06)


@pytest.mark.integration
def test_large_orbital_space_selects_compact_auxiliary(qm):
    atoms = [(6, (i % 10, i // 10, 0)) for i in range(60)]
    fields.validate([6] * 60, [list(at) for _, at in atoms], 0, 1)
    mol = qm.gto.M(atom=atoms, basis="sto-3g", verbose=0)
    basis, name = fields._auxiliary(mol)
    assert mol.nao == 300 and "ETB" in name
    aux = qm.df.make_auxmol(mol, basis)
    assert aux.nao * mol.nao * (mol.nao + 1) * 4 < 1100 * 1024**2
