"""Dense reference for a relative static compliance and a grounded log determinant.

Coordinates are site-major (x,y,z). The caller supplies the full symmetric
Cartesian stiffness, without mass weighting, translation repair or grounding.
The three loads apply +I at target and −I at site 0. Log determinants use the
numerical stiffness in the supplied units, with natural logarithms.
"""

import operator

import numpy as np
from scipy import linalg, sparse


def _peak(a):
    return float(np.max(np.abs(a), initial=0.0))


def _inertia(w):
    """Report literal signs. No eigenvalue threshold reclassifies the solver."""
    return {
        "negative": int(np.count_nonzero(w < 0)),
        "zero": int(np.count_nonzero(w == 0)),
        "positive": int(np.count_nonzero(w > 0)),
        "smallest": float(w[0]),
        "nearest_abs": float(np.min(np.abs(w))),
    }


def _independent(H, target, reference):
    """Diagonalize the full complement, with no grounded rows or columns as input."""
    n = H.shape[0] // 3
    # The reflection T = I − 2 U Uᵀ maps the first three coordinates to
    # minus the normalized translations. The other columns span their complement.
    v = np.full(n, 1 / np.sqrt(n))
    v[0] += 1
    U = np.kron((v / np.linalg.norm(v))[:, None], np.eye(3))

    # Expand (T H T)[3:,3:] as rank-three products. Removing three smallest
    # eigenvalues by magnitude would risk dropping a physical soft mode.
    HU = H @ U
    W = U[3:]
    Z = HU[3:] - W @ (U.T @ HU)
    A = H[3:, 3:].toarray()
    A -= 2 * (Z @ W.T + W @ Z.T)
    A = (A + A.T) * 0.5
    values, vecs = linalg.eigh(A, driver="evd", check_finite=True)
    out = {
        "inertia": _inertia(values),
        "log_product": None,
        "logdet_difference": None,
        "compliance": None,
        "compliance_max_abs_difference": None,
    }
    if values[0] <= 0:
        return out

    # For a translation-invariant H of rank 3n−3, det(A) = n³ det(K).
    # Carry the balanced loads into the complement, then use spectral inversion.
    full_load = np.zeros((3 * n, 3))
    full_load[3 * target : 3 * target + 3] = np.eye(3)
    full_load[:3] = -np.eye(3)
    load = full_load[3:] - 2 * W @ (U.T @ full_load)
    modes = vecs.T @ load
    compliance = modes.T @ (modes / values[:, None])
    log_product = float(np.sum(np.log(values)))
    out.update(log_product=log_product, compliance=compliance.tolist())
    if reference["valid"]:
        out["logdet_difference"] = float(log_product - 3 * np.log(n) - reference["logdet"])
        out["compliance_max_abs_difference"] = _peak(compliance - reference["compliance"])
    return out


def oracle(H, target, deep=False):
    """Solve with a dense Cholesky factor, optionally cross-check by diagonalization.

    A failed Cholesky always returns valid=False and null observables. Eigenvalue
    counts then diagnose the failure. Near a zero pivot these are numerical
    observations, without a claim of verified positive definiteness.
    """
    if not sparse.issparse(H) or H.ndim != 2 or np.iscomplexobj(H.data):
        raise ValueError("Expected a real sparse Cartesian stiffness")
    d = H.shape[0]
    if H.shape != (d, d) or d % 3 or d < 6:
        raise ValueError("Expected a square 3N × 3N stiffness with N ≥ 2")
    if isinstance(target, (bool, np.bool_)) or not 1 <= operator.index(target) < d // 3:
        raise ValueError("Target must be a site distinct from site 0")
    target = int(target)
    H = sparse.csr_matrix(H, dtype=np.float64)
    if not np.isfinite(H.data).all():
        raise ValueError("Nonfinite input stiffness")
    # Use the symmetric part to avoid implicit dependence on the LAPACK triangle.
    # Record any disagreement and translation imbalance for the external checks.
    asymmetry = _peak((H - H.T).data)
    H = (H + H.T) * 0.5
    translations = np.tile(np.eye(3), (d // 3, 1))
    diagnostics = {
        "raw_asymmetry_max_abs": asymmetry,
        "translation_max_abs": _peak(H @ translations),
    }
    result = {"valid": False, "logdet": None, "compliance": None, "diagnostics": diagnostics}
    K = H[3:, 3:].toarray(order="F")
    try:
        L = linalg.cholesky(K, lower=True, check_finite=True)
    except linalg.LinAlgError:
        w = linalg.eigvalsh(K, driver="evd", check_finite=True)
        diagnostics["grounded_inertia"] = _inertia(w)
    else:
        B = np.zeros((d - 3, 3))
        site = slice(3 * (target - 1), 3 * target)
        B[site] = np.eye(3)
        X = linalg.cho_solve((L, True), B, check_finite=True)
        logdet = float(2 * np.log(L.diagonal()).sum())
        if not np.isfinite(logdet) or not np.isfinite(X).all():
            raise ArithmeticError("Nonfinite dense reference")
        diagnostics["min_cholesky_diagonal"] = float(L.diagonal().min())
        diagnostics["residual_max_abs"] = _peak(K @ X - B)
        result.update(valid=True, logdet=logdet, compliance=X[site].tolist())
        del L
    del K
    if deep:
        result["complement"] = _independent(H, target, result)
    return result
