"""Finite-molecule electronic fields from one converged all-electron SCF.

Inputs, returned vertices and sample coordinates are in Å. PySCF integrals and
the density matrices use atomic units. The grid contains the electrostatic
potential for a positive test charge, and the electron *number* density minus
the superposed, spherically averaged neutral atoms in the same orbital basis.

The deliberately small STO-3G basis makes this a visualization method. It lacks
polarization and diffuse functions. In particular, convergence does not certify
binding, a ground spin state, or accuracy for anions and stretched bonds.
"""

from __future__ import annotations

import math

import numpy as np

_BASIS = "sto-3g"
_AUXILIARY = "def2-universal-jkfit"
_MAX_VOXELS = 250_000
_SAMPLES = 60_000
_BLOCK = 4096


def orbital_count(numbers: list[int]) -> int:
    """Spherical STO-3G orbital count through iodine, for validated elements."""
    return sum(
        next(
            n
            for limit, n in ((2, 1), (10, 5), (18, 9), (20, 13), (36, 18), (38, 22), (53, 27))
            if z <= limit
        )
        for z in numbers
    )


def _validate_xyz(points: list[list[float]]) -> None:
    for xyz in points:
        if (
            type(xyz) is not list
            or len(xyz) != 3
            or any(type(x) not in (int, float) or not -10_000 <= x <= 10_000 for x in xyz)
        ):
            raise ValueError("Use three finite coordinates within ±10000 Å per point.")


def validate(
    numbers: list[int], positions: list[list[float]], charge: int, multiplicity: int
) -> None:
    """Reject unbounded or unsupported requests before loading the SCF engine."""
    if type(numbers) is not list or not 1 <= len(numbers) <= 96:
        raise ValueError("Supply 1–96 atomic numbers.")
    if any(type(z) is not int or not 1 <= z <= 53 for z in numbers):
        raise ValueError("Only atomic numbers 1–53 are supported.")
    if type(positions) is not list or len(positions) != len(numbers):
        raise ValueError("Each nucleus needs one position.")
    _validate_xyz(positions)
    coords = np.asarray(positions, dtype=float)
    if np.ptp(coords, axis=0).max() > 24:
        raise ValueError("The molecular extent must be at most 24 Å on each axis.")
    i, j = np.triu_indices(len(numbers), 1)
    if np.any(np.linalg.norm(coords[i] - coords[j], axis=1) < 0.25):
        raise ValueError("Nuclei must be separated by at least 0.25 Å.")

    if type(charge) is not int or abs(charge) > 8:
        raise ValueError("Charge must be an integer between −8 and +8.")
    if type(multiplicity) is not int or not 1 <= multiplicity <= 17:
        raise ValueError("Spin multiplicity must be an integer between 1 and 17.")
    nao = orbital_count(numbers)
    if nao > 300:
        raise ValueError("This structure exceeds the limit of 300 STO-3G orbitals.")
    ne = sum(numbers) - charge
    spin = multiplicity - 1
    if ne <= 0 or spin > ne or (ne + spin) % 2 or (ne + spin) // 2 > nao:
        raise ValueError("Electron count and multiplicity must fit the orbital basis.")


def _density_matrix(solver):
    if not solver.converged or not np.isfinite(solver.e_tot):
        raise RuntimeError("Hartree–Fock did not converge.")
    dm = np.asarray(solver.make_rdm1())
    # UHF stores separate alpha and beta blocks. Check both populations
    # against the requested multiplicity before summing their densities.
    expected = solver.mol.nelec if dm.ndim == 3 else solver.mol.nelectron
    counts = np.einsum("...ij,ji->...", dm, solver.get_ovlp())
    if not np.allclose(counts, expected, atol=1e-6, rtol=0):
        raise RuntimeError("SCF orbital populations disagree with the electron count.")
    return dm.sum(axis=0) if dm.ndim == 3 else dm


def _neutral_atoms(numbers):
    """Equivalent to init_guess_by_atom, with explicit per-atom convergence checks."""
    from pyscf import gto
    from pyscf.scf import atom_hf
    from scipy.linalg import block_diag

    atoms = {}
    for z in set(numbers):
        atom = gto.M(atom=[(z, (0, 0, 0))], spin=z % 2, basis=_BASIS, verbose=0)
        solver = (atom_hf.AtomHF1e if z == 1 else atom_hf.AtomSphAverageRHF)(atom)
        solver.chkfile = None
        solver.kernel()
        atoms[z] = _density_matrix(solver)
    return block_diag(*(atoms[z] for z in numbers))


def _auxiliary(mol):
    """Keep the core resolved and the in-memory three-centre tensor bounded."""
    from pyscf import df, gto

    if mol.nao > 224:
        # An even-tempered expansion cuts tensor size for large orbital spaces.
        # A denser exponent sequence is needed for the heavier all-electron cores.
        basis = df.aug_etb(mol, beta=2.0)
        if mol.atom_charges().max() > 36:
            basis.update({k: v for k, v in df.aug_etb(mol, beta=1.6).items() if gto.charge(k) > 36})
            return basis, "ETB β2.0 / Rb–I β1.6"
        return basis, "ETB β2.0"
    if mol.atom_charges().max() > 36:
        # def2 fitting sets assume effective core potentials beyond krypton,
        # whereas STO-3G here includes the core electrons explicitly.
        basis = df.addons.aug_etb_for_dfbasis(mol, dfbasis=_AUXILIARY, beta=1.6, start_at=37)
        return basis, "def2-universal-JKFIT / Rb–I ETB β1.6"
    return _AUXILIARY, _AUXILIARY


def _solve(mol, reference):
    """Reuse the in-memory Coulomb fit for the electrostatic potential."""
    from pyscf import df, lib, scf
    from pyscf.gto.ft_ao import ft_ao
    from scipy.linalg import cho_solve, cholesky, solve_triangular

    basis, aux_name = _auxiliary(mol)
    solver = (scf.UHF(mol) if mol.spin else scf.RHF(mol)).density_fit(auxbasis=basis)
    solver.chkfile = None
    solver.conv_tol = 1e-8
    solver.max_cycle = 50
    aux = df.make_auxmol(mol, basis)
    if aux.nao * mol.nao * (mol.nao + 1) * 4 > 1100 * 1024**2:
        raise ValueError("The auxiliary integral tensor exceeds the memory budget.")
    # No disk-backed tensor. PySCF's in-core default uses the lower Cholesky
    # factor L of the Coulomb metric to store L^-1 (P|ij) as packed AO pairs.
    tensor = df.incore.cholesky_eri(mol, auxmol=aux, max_memory=1400)
    solver.with_df._cderi = tensor
    guess = reference / mol.atom_charges().sum()
    guess = np.array([guess * n for n in mol.nelec]) if mol.spin else guess * mol.nelectron
    solver.kernel(dm0=guess)
    if not solver.converged:
        # Near-degenerate occupations can cycle under DIIS. Optimize the
        # orbitals directly at the same level of theory before failing closed.
        solver = solver.newton()
        solver.max_cycle = 20
        solver.kernel(solver.mo_coeff, solver.mo_occ)
    dm = _density_matrix(solver)
    # Solve L^T c = L^-1 (P|ij) D_ij, restoring both off-diagonal entries.
    # Reject ill-conditioned cases that used rank reduction in PySCF.
    if tensor.shape[0] != aux.nao:
        raise RuntimeError("The auxiliary Coulomb metric is rank deficient.")
    packed = lib.pack_tril(2 * dm - np.diag(np.diag(dm)))
    metric = aux.intor("int2c2e", hermi=1)
    lower = cholesky(metric, lower=True, overwrite_a=True)
    fit = solve_triangular(lower.T, tensor @ packed)

    # An unconstrained Coulomb fit can leave a spurious 1/r tail even for a
    # neutral molecule. The zero-wavevector Fourier transform gives each
    # auxiliary function's integral s. Project onto sᵀc = N in the Coulomb
    # metric J, along J⁻¹s. This changes only the fitted potential, leaving
    # the converged orbitals, density matrix and energy intact.
    integrals = ft_ao(aux, np.zeros((1, 3))).real[0]
    direction = cho_solve((lower, True), integrals)
    norm = integrals @ direction
    if not math.isfinite(norm) or norm <= 0:
        raise RuntimeError("Invalid auxiliary charge constraint.")
    fit += direction * ((mol.nelectron - integrals @ fit) / norm)
    if not math.isclose(integrals @ fit, mol.nelectron, rel_tol=0, abs_tol=1e-8):
        raise RuntimeError("Fitted potential has the wrong total charge.")
    return float(solver.e_tot), dm, aux, fit, aux_name


def _lattice(positions):
    """Isotropic grid with at least 3 Å padding and no nuclear singularities."""
    span = np.ptp(positions, axis=0) + 6
    step = 0.18
    # Extra plane allows the lattice to move up to half a cell off a nucleus.
    shape = np.ceil(span / step).astype(int) + 2
    while shape.prod() > _MAX_VOXELS:
        step *= max(1.005, (shape.prod() / _MAX_VOXELS) ** (1 / 3))
        shape = np.ceil(span / step).astype(int) + 2
    origin = positions.min(axis=0) - 3 - ((shape - 1) * step - span) / 2
    # Choose the grid offset furthest from any point charge. Keep the Cartesian
    # coordinates of the molecule and the analytic Z/r potential unchanged.
    shifts = np.random.default_rng(0).uniform(-0.5, 0.5, (64, 3))
    offsets = (positions - origin) / step - shifts[:, None, :]
    nearest = np.linalg.norm(offsets - np.rint(offsets), axis=2).min(axis=1)
    origin += step * shifts[nearest.argmax()]
    grid = np.indices(shape, dtype=float).reshape(3, -1).T * step + origin
    return origin.tolist(), shape.tolist(), float(step), grid


def _potential_basis(aux):
    """Vectorized (P|point) via libcint's int1e_grids over P × constant.

    A very broad normalized s Gaussian divided by its value at the origin
    is unity to machine precision over the allowed coordinate range. This
    evaluates the same integrals as int2c2e against fakemol_for_charges, with
    many grid sites per shell call. There is no interpolation of the potential.
    """
    from pyscf import gto

    exponent = 1e-28
    unit = gto.M(atom="ghost-H 0 0 0", basis={"H": [[0, [exponent, 1]]]}, verbose=0)
    norm = gto.gto_norm(0, exponent) / math.sqrt(4 * math.pi)
    combined = gto.conc_mol(aux, unit)
    shells = (0, aux.nbas, aux.nbas, aux.nbas + 1)

    def evaluate(coords, fit):
        values = combined.intor("int1e_grids", shls_slice=shells, grids=coords)
        return values[:, :, 0] @ (fit / norm)

    return evaluate


def _rho(mol, dm, coords):
    ao = mol.eval_gto("GTOval_sph", coords)
    return np.einsum("ij,ij->i", ao, ao @ dm)


def _fields(mol, aux, fit, difference, grid):
    from pyscf.data import nist
    from scipy.spatial.distance import cdist

    potential = np.empty(len(grid))
    deformation = np.empty(len(grid))
    electronic = _potential_basis(aux)
    nuclei = mol.atom_coords()
    charges = mol.atom_charges()
    for start in range(0, len(grid), _BLOCK):
        block = slice(start, start + _BLOCK)
        coords = np.ascontiguousarray(grid[block] / nist.BOHR)
        nuclear = (1 / cdist(coords, nuclei)) @ charges
        potential[block] = (nuclear - electronic(coords, fit)) * nist.HARTREE2EV
        deformation[block] = _rho(mol, difference, coords) / nist.BOHR**3
    return potential, deformation


def _samples(mol, dm):
    """Seeded importance sampling and systematic resampling of the full SCF density.

    The proposal includes compact core and extended valence radii in bohr.
    A gamma(3, b) radius with uniform direction has 3D density exp(-r/b)/(8πb³).
    Reweight by the molecular density divided by the entire proposal mixture,
    including all overlapping atoms. The output is an equal-weight point cloud.
    """
    from pyscf.data import nist
    from scipy.spatial.distance import cdist

    rng = np.random.default_rng(2026)
    centers = mol.atom_coords()
    z = mol.atom_charges().astype(float)
    core = np.minimum(z, 2)
    inner = np.clip(z - 10, 0, 8)
    masses = np.array([core, inner, z - core - inner]) / z.sum()
    scales = np.array(
        [
            0.5 / np.maximum(z - 0.3, 1),
            2 / np.maximum(z - 4, 1),
            np.clip(2 / np.maximum(z - 3, 1), 0.35, 0.9),
        ]
    )
    choices = rng.choice(masses.size, size=4 * _SAMPLES, p=masses.ravel())
    radii = rng.gamma(3, scales.ravel()[choices])
    directions = rng.normal(size=(len(choices), 3))
    directions *= (radii / np.linalg.norm(directions, axis=1))[:, None]
    proposed = centers[choices % len(z)] + directions
    weights = np.empty(len(proposed))
    coefficients = masses / (8 * math.pi * scales**3)
    for start in range(0, len(proposed), _BLOCK):
        block = slice(start, start + _BLOCK)
        coords = proposed[block]
        distances = cdist(coords, centers)
        proposal = sum(
            np.exp(-distances / b) @ c for b, c in zip(scales, coefficients, strict=True)
        )
        weights[block] = _rho(mol, dm, coords) / proposal
    if not np.isclose(weights.mean(), mol.nelectron, rtol=0.03) or np.any(weights < 0):
        raise RuntimeError("Electron density sampling failed its normalization check.")
    cdf = np.cumsum(weights)
    targets = (np.arange(_SAMPLES) + rng.random()) * (cdf[-1] / _SAMPLES)
    return proposed[np.searchsorted(cdf, targets)] * nist.BOHR


def calculate(
    numbers: list[int], positions: list[list[float]], charge: int, multiplicity: int
) -> dict:
    """Calculate isolated molecular fields at the supplied frozen geometry."""
    result, _ = calculate_with_state(numbers, positions, charge, multiplicity)
    return result


def _molecule(numbers, positions, charge, multiplicity):
    validate(numbers, positions, charge, multiplicity)
    from pyscf import gto

    return gto.M(
        atom=list(zip(numbers, positions, strict=True)),
        unit="Angstrom",
        charge=charge,
        spin=multiplicity - 1,
        basis=_BASIS,
        verbose=0,
        max_memory=1400,
    )


def calculate_with_state(
    numbers: list[int], positions: list[list[float]], charge: int, multiplicity: int
) -> tuple[dict, bytes]:
    """Retain only the two AO matrices required for later direct probes."""
    mol = _molecule(numbers, positions, charge, multiplicity)
    reference = _neutral_atoms(numbers)
    energy, dm, aux, fit, aux_name = _solve(mol, reference)
    origin, shape, step, grid = _lattice(np.asarray(positions, dtype=float))
    difference = dm - reference
    potential, deformation = _fields(mol, aux, fit, difference, grid)
    points = _samples(mol, dm)
    if not all(np.isfinite(a).all() for a in (potential, deformation, points)):
        raise RuntimeError("The computed fields contain nonfinite values.")
    result = {
        "method": f"DF-{'UHF' if mol.spin else 'RHF'}/STO-3G ({aux_name})",
        "energyHartree": energy,
        "origin": origin,
        "shape": shape,
        "step": step,
        "potential": potential.reshape(shape),
        "deformation": deformation.reshape(shape),
        "points": points,
    }
    # Native float64 inside the local process boundary only. No orbital
    # metadata, SCF object, auxiliary tensor or pointer into solver memory.
    state = np.asarray([dm, difference], dtype=np.float64).tobytes()
    return result, state


def validate_probes(probes: list[list[float]]) -> None:
    if type(probes) is not list or not 1 <= len(probes) <= 64:
        raise ValueError("Supply 1–64 probe points.")
    _validate_xyz(probes)


def probe_fields(
    numbers: list[int],
    positions: list[list[float]],
    charge: int,
    multiplicity: int,
    state: bytes,
    probes: list[list[float]],
) -> dict:
    """Evaluate the cached SCF state at arbitrary points, without the display grid.

    The density matrix is the original DF-HF solution. The Coulomb operator
    here is evaluated directly in the orbital basis without an auxiliary fit.
    """
    from pyscf.data import nist

    validate_probes(probes)
    mol = _molecule(numbers, positions, charge, multiplicity)
    dm, difference = np.frombuffer(state, dtype=np.float64).reshape(2, mol.nao, mol.nao)
    coords = np.asarray(probes, dtype=float) / nist.BOHR
    deformation = _rho(mol, difference, coords) / nist.BOHR**3
    charges = mol.atom_charges()
    nuclei = np.asarray(positions, dtype=float)
    potential = []
    for point, r in zip(probes, coords, strict=True):
        distances = np.linalg.norm(nuclei - point, axis=1)
        # Allow roundoff when subtracting translated coordinates on the boundary.
        if distances.min() <= 1e-6 + 2 * np.spacing(np.abs(point).max()):
            # The point-nucleus potential diverges. The AO density is finite.
            potential.append(None)
            continue
        nuclear = (charges / distances).sum() * nist.BOHR
        with mol.with_rinv_origin(r):
            electronic = np.einsum("ij,ji->", dm, mol.intor("int1e_rinv", hermi=1))
        potential.append(float((nuclear - electronic) * nist.HARTREE2EV))
    if not np.isfinite(deformation).all() or any(
        v is not None and not math.isfinite(v) for v in potential
    ):
        raise RuntimeError("Invalid direct field value.")
    return {"potential": potential, "deformation": deformation.tolist()}
