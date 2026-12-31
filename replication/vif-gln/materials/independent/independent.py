"""LiF point-pair check. Independent AO primal, convex tangent, rotated-orbital FCI."""

import os

for k in ("MKL_NUM_THREADS", "OMP_NUM_THREADS", "OPENBLAS_NUM_THREADS", "NUMEXPR_NUM_THREADS"):
    os.environ[k] = "1"
import json
import numpy as np
import scipy
from scipy.linalg import expm, expm_frechet
from scipy.optimize import minimize, least_squares
import pyscf
from pyscf import ao2mo, fci, gto, scf

DIST = (1.4779224708347154, 1.8386018578608003)
AXES = ((1.0, 0.0, 0.0), (2 / 3, -1 / 3, 2 / 3))


def primal(mol, h, eri, C):
    """Minimize over real orbitals and root occupations with fixed total N."""
    m = C.shape[1]
    left, right = np.triu_indices(m, 1)

    def evaluate(y, audit=False):
        x = y[:m]
        A = np.zeros((m, m))
        A[left, right] = y[m:]
        A -= A.T.copy()
        V = expm(A)
        U = C @ V
        X, D = (U * x) @ U.T, (U * x**2) @ U.T
        # X is the kernel of sqrt(gamma_up + gamma_down) in a nonorthogonal AO basis.
        J = scf.hf.dot_eri_dm(eri, D, hermi=1, with_k=False)[0]
        K = scf.hf.dot_eri_dm(eri, X, hermi=1, with_j=False)[1]
        F = h + J
        value = np.sum((h + J / 2) * D) - np.sum(K * X) / 2 + mol.energy_nuc()
        Fu, Ku = U.T @ F @ U, U.T @ K @ U
        if audit:
            G = Fu - Ku / (x[:, None] + x[None, :])
            g = np.linalg.eigvalsh(G)
            # Minimizing the affine tangent over all admissible spin densities.
            gap = np.diag(G) @ (x * x) - np.repeat(g, 2)[: mol.nelectron].sum()
            return value, gap
        gx = 2 * x * np.diag(Fu) - np.diag(Ku)
        gV = C.T @ (2 * (F @ U) * x**2 - 2 * (K @ U) * x)
        gA = expm_frechet(A.T, gV, compute_expm=False)
        return value, np.r_[gx, (gA - gA.T)[left, right]]

    z = np.r_[np.full(6, np.sqrt(2)), np.zeros(4), np.zeros(len(left))]
    hf = evaluate(z)[0]
    # Exploratory LiF solutions suggested three saturated spatial occupations.
    # Hold those occupations at 2 for the starting search and KKT refinement.
    # The tangent test then checks optimality on the full Pauli domain.
    z[6:m] = 0.02
    z[3:m] *= np.sqrt(mol.nelectron - 6) / (np.linalg.norm(z[3:m]))
    result = minimize(
        evaluate,
        z,
        jac=True,
        method="SLSQP",
        bounds=[(np.sqrt(2), np.sqrt(2))] * 3
        + [(1e-8, np.sqrt(2))] * (m - 3)
        + [(None, None)] * len(left),
        constraints=dict(
            type="eq",
            fun=lambda y: y[:m] @ y[:m] - mol.nelectron,
            jac=lambda y: np.r_[2 * y[:m], np.zeros(len(left))],
        ),
        options={"maxiter": 400, "ftol": 1e-8},
    )
    y = result.x.copy()

    def kkt(z):
        q = np.r_[np.full(3, np.sqrt(2)), z[:-1]]
        g = evaluate(q)[1]
        g[3:m] -= 2 * q[3:m] * z[-1]
        return np.r_[g[3:], q[:m] @ q[:m] - mol.nelectron]

    # Refine the trial by solving stationarity equations on this active face.
    grad = evaluate(y)[1]
    mu = grad[3:m] @ y[3:m] / 12.0
    sol = least_squares(kkt, np.r_[y[3:], mu], gtol=1e-11, xtol=1e-12, ftol=1e-12, max_nfev=50)
    y[3:] = sol.x[:-1]
    occ = y[:m] ** 2
    y[6] = np.sqrt(occ[6] + mol.nelectron - occ.sum())
    val, gap = evaluate(y, True)
    if (
        not sol.success
        or np.linalg.norm(sol.fun) > 1e-8
        or abs(gap) > 1e-8
        or abs(y[:m] @ y[:m] - mol.nelectron) > 1e-11
        or y[:m].min() <= 0
        or y[:m].max() > np.sqrt(2) + 1e-13
    ):
        raise ArithmeticError("Primal, Pauli or tangent check failed")
    return dict(
        hf_det_Ha=hf,
        upper_Ha=val,
        tangent_lower_Ha=val - gap,
        tangent_gap_Ha=gap,
        occupations=sorted((y[:m] ** 2).tolist(), reverse=True),
        trace_residual=float(y[:m] @ y[:m] - mol.nelectron),
        kkt_success=bool(sol.success),
        starting_search=str(result.message),
        iterations=result.nit,
        kkt_residual=np.linalg.norm(sol.fun),
    )


def ci(mol, h, eri, C):
    """Full-space M_s=0 solve, independently rotate occupied and virtual MO pairs."""
    C = C.copy()
    for i, j, t in [(2, 4, 0.37), (3, 5, -0.28), (6, 9, 0.57), (7, 8, -0.64)]:
        C[:, [i, j]] = C[:, [i, j]] @ np.array(
            [[np.cos(t), -np.sin(t)], [np.sin(t), np.cos(t)]]
        )
    m = C.shape[1]
    g = ao2mo.incore.full(eri, C, compact=False).reshape((m,) * 4)
    h1 = C.T @ h @ C
    solver = fci.direct_spin1.FCISolver(mol)
    solver.conv_tol = 1e-13
    solver.conv_tol_residual, solver.lindep = 1.0e-10, 1.0e-25
    solver.max_cycle, solver.max_space = 180, 48
    e, psi = solver.kernel(h1, g, m, mol.nelec)
    g2 = solver.absorb_h1e(h1, g, m, mol.nelec, 0.5)
    hv = solver.contract_2e(g2, psi, m, mol.nelec)
    return dict(
        energy_Ha=e + mol.energy_nuc(),
        converged=bool(solver.converged),
        residual_Ha=np.linalg.norm(hv - e * psi),
        spin_squared=solver.spin_square(psi, m, mol.nelec)[0],
        ci_dimension=psi.size,
    )


def point(d, axis):
    mol = gto.M(
        atom=[("Li", (0.0, 0.0, 0.0)), ("F", np.array(axis) * d)],
        spin=0,
        charge=0,
        unit="Angstrom",
        basis="sto-3g",
        verbose=0,
    )
    mf = scf.RHF(mol).run(conv_tol=1e-12)
    h = mf.get_hcore()
    eri = mol.intor("int2e", aosym="s1")
    r = primal(mol, h, eri, mf.mo_coeff)
    if not mf.converged or abs(r["hf_det_Ha"] - mf.e_tot) > 1e-9:
        raise ArithmeticError("HF calibration failed")
    c = ci(mol, h, eri, mf.mo_coeff)
    if not c["converged"] or c["residual_Ha"] > 1e-8 or abs(c["spin_squared"]) > 1e-8:
        raise ArithmeticError("CI calibration failed")
    return dict(
        d_A=d, axis=axis, rhf_Ha=mf.e_tot, rhf_converged=bool(mf.converged), primal=r, fci=c
    )


if __name__ == "__main__":
    data = [point(d, a) for a in AXES for d in DIST]
    mu = np.array([r["primal"]["upper_Ha"] for r in data]).reshape(2, 2)
    fc = np.array([r["fci"]["energy_Ha"] for r in data]).reshape(2, 2)
    amu, afc = np.diff(mu, axis=1).ravel(), np.diff(fc, axis=1).ravel()
    err = max(np.max(abs(mu[0] - mu[1])), np.max(abs(fc[0] - fc[1])))
    if amu.max() > -1e-8 or afc.min() < 1e-8 or err > 1e-9:
        raise ArithmeticError("Reversal or orientation test failed")
    out = dict(
        versions=dict(pyscf=pyscf.__version__, scipy=scipy.__version__, numpy=np.__version__),
        system="neutral isolated LiF, STO-3G, total energies include nuclear repulsion",
        long_minus_short_Ha=dict(mueller=amu.tolist(), fci=afc.tolist()),
        max_reorientation_Ha=err,
        data=data,
    )
    print(json.dumps(out, indent=2, allow_nan=False))
