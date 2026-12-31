"""Finite-molecule controls. All pairs are isolated. No embedding, relaxation or sums."""

import os

for var in ("OMP_NUM_THREADS", "MKL_NUM_THREADS", "OPENBLAS_NUM_THREADS"):
    os.environ[var] = "1"

import argparse
from itertools import product
import json
from pathlib import Path
import numpy as np
from scipy import linalg, optimize
from pyscf import ao2mo, cc, fci, gto, lib, scf
import fields
from partner import EV, evaluate, coulomb, exchange

HERE = Path(__file__).resolve().parent


def distances(p):
    coords = np.array(p["positions_angstrom"])
    cell = np.array(p["cell_angstrom"])
    offsets = np.array(list(product((-1, 0, 1), repeat=3))) @ cell
    return np.linalg.norm(coords[:, None] - coords[0] + offsets, axis=-1).min(axis=1)


def jobs():
    p = json.loads((HERE.parent / "inputs.json").read_text())["path0"]
    for i, j in [(3, 35), (3, 79), (0, 35), (6, 79), (3, 1), (3, 26)]:
        basis = ["sto-3g"]
        if (i, j) == (3, 35):
            basis.extend(["sto-6g", "6-31g", "cc-pvdz"])
        key = {0: "endpoint_initial", 3: "saddle", 6: "endpoint_final"}[i]
        for b in basis:
            for tag, geometry in [
                ("input", p["input_images"][i]),
                ("relaxed", p["reference"][key]),
            ]:
                yield f"i{i}-a{j}-{b}-{tag}", j, b, float(distances(geometry)[j])


def fci_reference(mol, h, eri):
    n = len(h)
    solver = fci.direct_spin1.FCI(mol)
    solver.conv_tol = 1e-12
    solver.conv_tol_residual = 3e-7
    solver.max_cycle, solver.max_space = 250, 50
    e, x = solver.kernel(h, eri, n, mol.nelec)
    effective = solver.absorb_h1e(h, eri, n, mol.nelec, 0.5)
    resid = np.linalg.norm(solver.contract_2e(effective, x, n, mol.nelec) - e * x)
    spin = float(solver.spin_square(x, n, mol.nelec)[0])
    if not solver.converged or resid > 1e-6 or abs(spin) > 1e-5:
        raise ArithmeticError(f"FCI convergence or spin check failed: {resid}, {spin}")
    return dict(
        reference="FCI",
        total_ha=e + mol.energy_nuc(),
        residual_ha=float(resid),
        spin_squared=spin,
        determinants=x.size,
    )


def coupled_cluster(mf):
    solver = cc.CCSD(mf)
    solver.conv_tol = 1e-10
    solver.conv_tol_normt = 1e-8
    solver.max_cycle = 160
    solver.kernel()
    if not solver.converged:
        raise ArithmeticError("CCSD did not converge")
    triples = float(solver.ccsd_t())
    return dict(
        reference="CCSD(T)",
        total_ha=solver.e_tot + triples,
        triples_ha=triples,
        t1_norm=float(np.linalg.norm(solver.t1)),
    )


def feasible(d, N):
    occ, u = np.linalg.eigh(d)
    left, right = -occ.max(), 2 - occ.min()
    for _ in range(55):
        mid = (left + right) / 2
        if np.clip(occ + mid, 0, 2).sum() < N:
            left = mid
        else:
            right = mid
    return (u * np.clip(occ + (left + right) / 2, 0, 2)) @ u.T


def solve(h, eri, N, enuc):
    """Optimize the lower bound. Track the best feasible upper independently."""
    n = len(h)
    M = N // 2
    eye = np.eye(n)
    P = np.diag([1.0] * M + [0.0] * (n - M))
    kernel = exchange(eri)
    G = (h + 2 * coulomb(eri, P) - 0.5 * (kernel @ P.ravel()).reshape(P.shape))[:M, :M]
    Z = np.zeros_like(P)
    Z[:M, :M] = linalg.sqrtm((np.linalg.eigvalsh(G)[-1] + 0.025) * np.eye(M) - G)
    best = {"low": -np.inf, "high": np.inf, "steps": 0}

    def objective(y):
        R, z = y.reshape(2, n, n)
        R, B = (R + R.T) / 2, z @ z.T
        J = coulomb(eri, R)
        g = h + J + B
        T = np.kron(g, eye) + np.kron(eye, g) - kernel
        t, a = linalg.eigh(T, subset_by_index=[0, 0], check_finite=False)
        A = a[:, 0].reshape(n, n)
        d = N / 2 * (A @ A.T + A.T @ A)
        lower = enuc + N * t[0] / 2 - 2 * B.trace() - 0.5 * np.sum(R * J)
        if lower > best["low"]:
            best.update(low=lower, R=R.copy(), B=B.copy())
        if best["steps"] % 3 == 0:
            D = feasible(d, N)
            q, u = np.linalg.eigh(D)
            X = ((u * np.sqrt(np.maximum(q, 0))) @ u.T).ravel()
            upper = enuc + np.sum((h + 0.5 * coulomb(eri, D)) * D) - 0.5 * X @ kernel @ X
            if upper < best["high"]:
                best.update(high=upper, D=D.copy())
        best["steps"] += 1
        return -lower, -np.stack((coulomb(eri, d - R), 2 * (d - 2 * eye) @ z)).ravel()

    def stop(_):
        if (best["high"] - best["low"]) * EV < 0.00008:
            raise StopIteration

    result = optimize.minimize(
        objective,
        np.stack((2 * P, Z)).ravel(),
        method="L-BFGS-B",
        jac=True,
        callback=stop,
        options={"ftol": 1e-15, "gtol": 1e-10, "maxiter": 2500, "maxcor": 50, "maxls": 55},
    )
    evidence = dict(h=h, eri=eri, N=N, enuc=enuc, R=best["R"], B=best["B"], D=best["D"])
    report = evaluate(**evidence)
    report.update(
        objective_calls=best["steps"], stop="target" if result.status == 99 else str(result.message)
    )
    return evidence, report


def one(j, basis, r):
    nums, charge = ([3, 9], 0) if j in (35, 79) else ([3, 3], 2)
    pos = [[0.0, 0.0, 0.0], [0.0, 0.0, r]]
    if basis == "sto-3g":
        mol = fields._molecule(nums, pos, charge, 1)
        live = fields._solve(mol, fields._neutral_atoms(nums))[0]
    else:
        mol = gto.M(atom=list(zip(nums, pos)), spin=0, charge=charge, basis=basis, verbose=0)
        live = None
    mf = scf.RHF(mol)
    mf.conv_tol = 1e-12
    mf.max_cycle, mf.chkfile = 150, None
    mf.kernel()
    C = mf.mo_coeff
    if not mf.converged or np.linalg.norm(C.T @ mf.get_ovlp() @ C - np.eye(len(C))) > 1e-9:
        raise ArithmeticError("RHF or overlap check")
    h = C.T @ mf.get_hcore() @ C
    eri = ao2mo.restore(1, ao2mo.kernel(mol, C), len(C))
    ref = fci_reference(mol, h, eri) if basis.startswith("sto") else coupled_cluster(mf)
    row = dict(
        pair="LiF" if charge == 0 else "Li2++",
        basis=basis,
        angstrom=r,
        rhf_ha=mf.e_tot,
        fields_ha=live,
        orbitals=len(C),
        **ref,
    )
    evidence = None
    if basis != "cc-pvdz":
        evidence, values = solve(h, eri, mol.nelectron, mol.energy_nuc())
        if abs(mf.e_tot - values["determinant_ha"]) > 2e-8:
            raise ArithmeticError("The determinant must recover non-fitted RHF")
        row["partner"] = values
    return row, evidence


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--only", choices=["minimal", "extended"])
    args = parser.parse_args()
    lib.num_threads(1)
    args.output.mkdir(exist_ok=True, parents=True)
    for name, j, b, r in jobs():
        if args.only and (b == "sto-3g") != (args.only == "minimal"):
            continue
        if any((args.output / (name + ext)).exists() for ext in (".json", ".npz")):
            parser.error(f"Refusing to overwrite {name}")
        print(name, flush=True)
        row, data = one(j, b, r)
        print(row, flush=True)
        if data is not None:
            np.savez_compressed(args.output / (name + ".npz"), **data)
        (args.output / (name + ".json")).write_text(
            json.dumps(row, sort_keys=True, indent=2) + "\n"
        )
