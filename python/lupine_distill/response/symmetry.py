"""How crystal symmetry acts on strains and displacements.

Every perturbation lives in one vector x = (six Kelvin strains, 3N displacements). A symmetry
operation of the crystal is an orthogonal matrix on that space, and any curvature H of the energy
satisfies D H D^T = H. Nothing below knows the name of a crystal system: cubic metals having three
elastic constants and hcp metals five are results, not inputs.
"""
from __future__ import annotations

import numpy as np

ROOT2 = np.sqrt(2.0)
VOIGT = ((0, 0), (1, 1), (2, 2), (1, 2), (0, 2), (0, 1))
KELVIN_WEIGHT = np.array([1, 1, 1, ROOT2, ROOT2, ROOT2])


def strain_matrix(kelvin: np.ndarray) -> np.ndarray:
    """Symmetric 3x3 strain from six Kelvin components (orthonormal, so rotations stay orthogonal)."""
    eps = np.zeros((3, 3))
    for value, (i, j) in zip(kelvin, VOIGT):
        eps[i, j] = eps[j, i] = value if i == j else value / ROOT2
    return eps


def kelvin_vector(sym: np.ndarray) -> np.ndarray:
    return np.array([sym[i, j] * (1.0 if i == j else ROOT2) for i, j in VOIGT])


def strain_rep(rotation: np.ndarray) -> np.ndarray:
    """6x6 orthogonal matrix by which a Cartesian rotation acts on Kelvin strains."""
    columns = []
    for k in range(6):
        columns.append(kelvin_vector(rotation @ strain_matrix(np.eye(6)[k]) @ rotation.T))
    return np.array(columns).T


def crystal_operations(atoms, tolerance: float = 1e-4) -> list[tuple[np.ndarray, np.ndarray]]:
    """(Cartesian rotation, permutation) for every space-group operation of the given cell.

    ``permutation[i]`` is the site that atom i lands on.
    """
    import spglib

    cell = (np.asarray(atoms.cell), atoms.get_scaled_positions(), atoms.numbers)
    data = spglib.get_symmetry(cell, symprec=tolerance)
    lattice = np.asarray(atoms.cell).T
    inverse = np.linalg.inv(lattice)
    scaled = atoms.get_scaled_positions()
    out = []
    for rot, shift in zip(data["rotations"], data["translations"]):
        cart = lattice @ rot @ inverse
        moved = scaled @ rot.T + shift
        delta = moved[:, None, :] - scaled[None, :, :]
        delta -= np.round(delta)
        perm = np.argmin(np.linalg.norm(delta @ np.asarray(atoms.cell), axis=2), axis=1)
        if len(set(perm)) != len(perm):
            raise ValueError("symmetry operation does not permute the atoms")
        out.append((cart, perm))
    return out


def representation(atoms, strain: bool = True, displacement: bool = True) -> list[np.ndarray]:
    """Orthogonal matrices of the crystal's symmetry on the chosen perturbation space."""
    n = len(atoms)
    reps = []
    for cart, perm in crystal_operations(atoms):
        blocks = []
        if strain:
            blocks.append(strain_rep(cart))
        if displacement:
            block = np.zeros((3 * n, 3 * n))
            for i, j in enumerate(perm):
                block[3 * j:3 * j + 3, 3 * i:3 * i + 3] = cart
            blocks.append(block)
        size = sum(len(b) for b in blocks)
        full = np.zeros((size, size))
        at = 0
        for b in blocks:
            full[at:at + len(b), at:at + len(b)] = b
            at += len(b)
        reps.append(full)
    return reps


def independent_count(reps: list[np.ndarray]) -> int:
    """Number of independent entries of a symmetric curvature, from group characters alone."""
    return int(round(np.mean([(np.trace(d) ** 2 + np.trace(d @ d)) / 2 for d in reps])))


def invariant_directions(reps: list[np.ndarray]) -> np.ndarray:
    """Columns spanning the perturbations that keep the full symmetry (what may relax freely)."""
    projector = np.mean(reps, axis=0)
    values, vectors = np.linalg.eigh((projector + projector.T) / 2)
    return vectors[:, values > 0.5]


def needed_perturbations(reps: list[np.ndarray], size: int) -> list[int]:
    """Fewest coordinate axes whose symmetry images span the space."""
    chosen: list[int] = []
    span = np.zeros((size, 0))
    rank = 0
    for axis in range(size):
        images = np.array([d[:, axis] for d in reps]).T
        trial = np.hstack([span, images])
        new_rank = np.linalg.matrix_rank(trial, tol=1e-6)
        if new_rank > rank:
            chosen.append(axis)
            u, s, _ = np.linalg.svd(trial, full_matrices=False)
            span, rank = u[:, s > 1e-6], new_rank
        if rank == size:
            break
    return chosen


def full_curvature(reps: list[np.ndarray], axes: list[int], columns: np.ndarray) -> tuple[np.ndarray, float]:
    """Rebuild the whole matrix from the measured columns, and report how far symmetry was violated."""
    x = np.hstack([d[:, axes] for d in reps])
    y = np.hstack([d @ columns for d in reps])
    h = y @ np.linalg.pinv(x)
    h = (h + h.T) / 2
    h = np.mean([d @ h @ d.T for d in reps], axis=0)
    return h, float(np.abs(h[:, axes] - columns).max())


def independent_components(reps6: list[np.ndarray]) -> list[tuple[int, int]]:
    """Conventional independent stiffness entries: walk C11, C12, ... and keep each new one."""
    pairs = [(i, j) for i in range(6) for j in range(i, 6)]
    order = [(0, 0), (0, 1), (0, 2), (1, 1), (1, 2), (2, 2), (3, 3), (4, 4), (5, 5)]
    order += [p for p in pairs if p not in order]
    basis = []
    for i, j in pairs:
        e = np.zeros((6, 6))
        e[i, j] = e[j, i] = 1
        basis.append(np.mean([d @ e @ d.T for d in reps6], axis=0).ravel())
    u, s, _ = np.linalg.svd(np.array(basis).T, full_matrices=False)
    space = u[:, s > 1e-8]
    picked: list[tuple[int, int]] = []
    rows = np.zeros((0, space.shape[1]))
    for i, j in order:
        trial = np.vstack([rows, space[6 * i + j]])
        if np.linalg.matrix_rank(trial, tol=1e-6) > len(rows):
            picked.append((i, j))
            rows = trial
    return picked
