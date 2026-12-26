"""Measure a surface: settle it, bend it, or compare two places on it."""
from __future__ import annotations

from dataclasses import dataclass, field

import numpy as np

from . import symmetry as sym

EV_A3_TO_GPA = 160.21766208


def perturb(atoms, x: np.ndarray):
    """Apply x = (six Kelvin strains, 3N displacements in A)."""
    out = atoms.copy()
    stretch = np.eye(3) + sym.strain_matrix(x[:6])
    out.set_cell(np.asarray(atoms.cell) @ stretch.T, scale_atoms=True)
    out.positions += np.asarray(x[6:]).reshape(-1, 3) @ stretch.T
    return out


def gradient(atoms, point) -> np.ndarray:
    """dE/dx in eV per unit strain and eV/A."""
    volume = atoms.get_volume()
    strain = sym.kelvin_vector((point.stress + point.stress.T) / 2) * volume / EV_A3_TO_GPA
    return np.concatenate([strain, -(point.forces - point.forces.mean(axis=0)).ravel()])


@dataclass
class Settled:
    atoms: object
    energy: float
    pressure_gpa: float
    max_force: float
    steps: int
    extra: dict = field(default_factory=dict)
    hessian: np.ndarray | None = None  # along the free directions only, in eV


def settle(atoms, surface, pressure_tol=0.02, force_tol=1e-3, max_steps=12, delta=0.006, hessian=None) -> Settled:
    """Find the stationary point without lowering the crystal's symmetry.

    Newton steps in the symmetry-invariant subspace only: one number for a cubic metal, two for hcp.
    ``hessian`` from a cheaper setting saves the side steps: it only steers the search, and the
    crystal is still judged at rest by its own stress and forces.
    """
    for step in range(max_steps):
        reps = sym.representation(atoms)
        free = sym.invariant_directions(reps)
        n = len(atoms)
        rigid = np.zeros((6 + 3 * n, 3))
        for a in range(3):
            rigid[6 + a::3, a] = 1 / np.sqrt(n)
        free = free - rigid @ (rigid.T @ free)
        u, s, _ = np.linalg.svd(free, full_matrices=False)
        free = u[:, s > 1e-6]
        # Strain and displacement have different units; keep basis vectors pure where possible.
        free = _separate(free)
        k = free.shape[1]
        moves = [np.zeros(6 + 3 * n)]
        scale = [delta if np.abs(v[:6]).max() > 1e-8 else 0.01 for v in free.T]
        if hessian is None:
            for i in range(k):
                moves += [free[:, i] * scale[i], -free[:, i] * scale[i]]
        structures = [perturb(atoms, m) for m in moves]
        points = surface.evaluate_many(structures)
        grads = np.array([free.T @ gradient(s, p) for s, p in zip(structures, points)])
        # Bring strain gradients of stretched cells back to the reference strain measure.
        for j, m in enumerate(moves):
            stretch = np.eye(3) + sym.strain_matrix(m[:6])
            g = gradient(structures[j], points[j])
            tau = sym.strain_matrix(g[:6])
            back = np.linalg.solve(stretch, tau)
            g = np.concatenate([sym.kelvin_vector((back + back.T) / 2), g[6:]])
            grads[j] = free.T @ g
        if hessian is None:
            curve = np.array([(grads[1 + 2 * i] - grads[2 + 2 * i]) / (2 * scale[i]) for i in range(k)]).T
        pressure = float(np.trace(points[0].stress) / 3)
        # Judge rest only along directions symmetry leaves free. What a symmetric crystal should not
        # show at all (a model that is not rotation-exact does) is reported, not chased.
        pull = free @ grads[0]
        stress_left = float(np.abs(pull[:6]).max() / atoms.get_volume() * EV_A3_TO_GPA)
        force_left = float(np.abs(pull[6:]).max())
        if stress_left < pressure_tol and force_left < force_tol:
            rest = gradient(atoms, points[0]) - pull
            extra = dict(points[0].extra, forbidden_stress_gpa=float(np.abs(rest[:6]).max() / atoms.get_volume() * EV_A3_TO_GPA))
            return Settled(atoms, points[0].energy, pressure, force_left, step, extra,
                           hessian if hessian is not None else free @ curve @ free.T)
        known = curve if hessian is None else free.T @ hessian @ free
        values, vectors = np.linalg.eigh((known + known.T) / 2)
        values = np.maximum(np.abs(values), 1e-3 * np.abs(values).max())
        move = -vectors @ ((vectors.T @ grads[0]) / values)
        full = free @ move
        limit = max(np.abs(full[:6]).max() / 0.03, np.abs(full[6:]).max() / 0.15 if n > 1 else 0, 1.0)
        atoms = perturb(atoms, full / limit)
    raise RuntimeError(f"no stationary point after {max_steps} steps (pressure {pressure:.3f} GPa)")


def _separate(free: np.ndarray) -> np.ndarray:
    strain = free.copy()
    strain[6:] = 0
    disp = free.copy()
    disp[:6] = 0
    cols = []
    for block in (strain, disp):
        u, s, _ = np.linalg.svd(block, full_matrices=False)
        cols.append(u[:, s > 1e-6])
    return np.hstack(cols)


@dataclass
class Curvature:
    """Second derivatives of the energy at a stationary point, in eV, on (strain, displacement)."""

    hessian: np.ndarray
    volume: float
    step_error: np.ndarray
    symmetry_error: float
    axes: list
    energy_route: np.ndarray
    independent: int
    evaluations: int
    masses: np.ndarray

    def stiffness(self, relaxed: bool = True, h: np.ndarray | None = None) -> np.ndarray:
        """6x6 stiffness in GPa (Voigt). Relaxed means the atoms are allowed to answer the strain."""
        h = self.hessian if h is None else h
        c = h[:6, :6].copy()
        if relaxed and len(h) > 9:
            uu, eu = h[6:, 6:], h[:6, 6:]
            c -= eu @ np.linalg.pinv(uu, rcond=1e-6, hermitian=True) @ eu.T
        w = sym.KELVIN_WEIGHT
        return c / np.outer(w, w) / self.volume * EV_A3_TO_GPA

    def frequencies_thz(self, h: np.ndarray | None = None) -> np.ndarray:
        """Frequencies commensurate with this cell; imaginary ones come back negative."""
        h = self.hessian if h is None else h
        m = np.repeat(self.masses, 3)
        values = np.linalg.eigvalsh(h[6:, 6:] / np.sqrt(np.outer(m, m)))
        # sqrt(eV / (A^2 amu)) -> THz
        return np.sign(values) * np.sqrt(np.abs(values)) * 15.633302


def bend(atoms, surface, strain=True, displacement=True, strain_step=0.005, move_step=0.01, two_steps=True) -> Curvature:
    """Curvature from central differences of stress and force along the axes symmetry leaves over.

    Two step lengths give the truncation error; the second difference of the energy is a separate
    route to the same diagonal numbers. ``two_steps=False`` measures only the short step.
    ``move_step`` is one length for every atom, or one for each of x, y and z.
    """
    n = len(atoms)
    displacement = displacement and n > 1
    size = 6 + 3 * n
    reps = sym.representation(atoms)
    blocks = []
    if strain:
        blocks.append(np.arange(6))
    if displacement:
        blocks.append(np.arange(6, size))
    axes = []
    for block in blocks:
        local = [d[np.ix_(block, block)] for d in reps]
        axes += [int(block[a]) for a in sym.needed_perturbations(local, len(block))]
    steps = {a: (strain_step if a < 6 else np.broadcast_to(move_step, 3)[a % 3]) for a in axes}
    moves = [np.zeros(size)]
    for a in axes:
        for factor in ((1, 2) if two_steps else (1,)):
            for sign in (1, -1):
                v = np.zeros(size)
                v[a] = sign * factor * steps[a]
                moves.append(v)
    # Where the crystal's own symmetry turns +shear into -shear, one calculation answers for both.
    image = {}
    for i, v in enumerate(moves):
        for j in range(i):
            if j not in image and np.abs(v + moves[j]).max() < 1e-12 and np.abs(v).max() > 0:
                turn = next((d for d in reps if np.abs(d @ moves[j] - v).max() < 1e-9), None)
                if turn is not None:
                    image[i] = (j, turn)
    todo = [i for i in range(len(moves)) if i not in image]
    structures = [perturb(atoms, moves[i]) for i in todo]
    points = dict(zip(todo, surface.evaluate_many(structures)))
    pulls = {i: gradient(s, points[i]) for i, s in zip(todo, structures)}
    grads = [pulls[i] if i in pulls else image[i][1] @ pulls[image[i][0]] for i in range(len(moves))]
    energies = [points[i if i in points else image[i][0]].energy for i in range(len(moves))]
    near, far, second = [], [], []
    per = 4 if two_steps else 2
    for i, a in enumerate(axes):
        g = grads[1 + per * i:1 + per * (i + 1)]
        h = steps[a]
        near.append((g[0] - g[1]) / (2 * h))
        far.append((g[2] - g[3]) / (4 * h) if two_steps else near[-1])
        e = energies[1 + per * i:3 + per * i]
        second.append((e[0] + e[1] - 2 * energies[0]) / h**2)
    near, far = np.array(near).T, np.array(far).T
    best = (4 * near - far) / 3
    # Different blocks (strain, displacement) only span their own part of the space, so the
    # symmetry images are rebuilt block by block.
    hessian, broken = _assemble(reps, axes, best, blocks, size)
    alt, _ = _assemble(reps, axes, near, blocks, size)
    return Curvature(hessian, atoms.get_volume(), np.abs(hessian - alt), broken, axes,
                     np.array(second), sym.independent_count([d[:6, :6] for d in reps]),
                     len(structures), atoms.get_masses())


def _assemble(reps, axes, columns, blocks, size):
    x = np.hstack([d[:, axes] for d in reps])
    y = np.hstack([d @ columns for d in reps])
    keep = np.concatenate(blocks)
    h = np.zeros((size, size))
    part = y[keep] @ np.linalg.pinv(x[keep])
    h[np.ix_(keep, keep)] = part
    h = (h + h.T) / 2
    h = np.mean([d @ h @ d.T for d in reps], axis=0)
    return h, float(np.abs(h[np.ix_(keep, axes)] - columns[keep]).max())


def difference(states: list, weights: list[float], surface, scale: float = 1.0) -> tuple[float, list[float]]:
    """Weighted sum of state energies: surfaces, vacancies, barriers."""
    energies = [p.energy for p in surface.evaluate_many(states)]
    return float(np.dot(weights, energies) * scale), energies
