"""Sparse response calculation with conservative symmetry and patch decisions."""

from collections import OrderedDict
from math import log1p
import numpy as np
from scipy import sparse, linalg
from scipy.sparse.linalg import splu
from geometry import check

BUDGET = 5e-7
MAX_FLOOR = 0.01
PATCH_LIMIT = 128
DETECT = 1e-10


def maxabs(a):
    return float(np.abs(a).max(initial=0.0))


def matrix(H):
    check(
        sparse.issparse(H) and H.shape[0] == H.shape[1] >= 6 and H.shape[0] % 3 == 0,
        "Expected Cartesian matrix",
    )
    H = H.tocsr()
    check(np.isfinite(H.data).all() and maxabs((H - H.T).data) == 0, "Invalid Hessian")
    # Translation residual in the full matrix, including pin rows.
    trans = np.tile(np.eye(3), (H.shape[0] // 3, 1))
    check(maxabs(H @ trans) < 1e-8, "Broken translation")
    return H[3:, 3:].tocsr()


def accepted(s, gap):
    if gap <= 0 or s < 0 or not np.isfinite(s + gap) or s >= gap:
        return False
    return -log1p(-s / gap) <= BUDGET


def result(log, compliance, route, gap=None, s=None, **fields):
    check(np.isfinite(log) and np.isfinite(compliance).all(), "Nonfinite response")
    out = dict(route=route, valid=True, logdet=float(log), compliance=compliance.tolist(), **fields)
    if gap is not None:
        check(accepted(s, gap), "Residual exceeds budget")
        out.update(
            gap=float(gap), dropped=float(s), log_bound=-log1p(-s / gap), compliance_bound=s / gap
        )
    return out


def no_answer(route):
    return dict(route=route, valid=False, logdet=None, compliance=None)


def factor(A):
    # A symmetric permutation, no pivot exchanges and positive diagonal are
    # required for the LDL^T interpretation of these LU pivots.
    lu = splu(
        A.tocsc(),
        permc_spec="MMD_AT_PLUS_A",
        diag_pivot_thresh=0.0,
        options={"SymmetricMode": True, "Equil": False},
    )
    piv = lu.U.diagonal()
    if not (
        np.array_equal(lu.perm_r, lu.perm_c) and np.isfinite(piv).all() and np.min(piv) > 1e-12
    ):
        raise linalg.LinAlgError("Unconfirmed positive inertia")
    return lu, float(np.log(piv).sum())


def loads(d):
    b = np.zeros((d, 3), order="F")
    b[:3] = np.eye(3)
    return b


FAILED = (linalg.LinAlgError, RuntimeError)


def full(K):
    b = loads(K.shape[0])
    try:
        lu, log = factor(K)
        y = lu.solve(b)
        if maxabs(K @ y - b) > 1e-9:
            raise linalg.LinAlgError("Unresolved sparse load")
        return result(log, y[:3], "sparse")
    except FAILED:
        try:
            L = linalg.cholesky(K.toarray(), lower=True)
        except linalg.LinAlgError:
            return no_answer("indefinite")
        y = linalg.cho_solve((L, True), b)
        check(maxabs(K @ y - b) <= 1e-8, "Unresolved dense load")
        return result(2 * np.log(np.diag(L)).sum(), y[:3], "dense")


def bases(R):
    n = R.shape[0]
    check(
        R.shape == (n, n)
        and np.all(np.diff(R.indptr) == 1)
        and np.all(np.abs(R.data) == 1)
        and (R - R.T).nnz == 0,
        "Invalid signed involution",
    )
    idx = R.indices
    i = np.arange(n)
    pair = np.flatnonzero(idx > i)
    out = []
    for parity in (1, -1):
        fixed = np.flatnonzero((idx == i) & (R.data == parity))
        row = np.r_[pair, idx[pair], fixed]
        col = np.r_[np.arange(len(pair)), np.arange(len(pair)), len(pair) + np.arange(len(fixed))]
        data = np.r_[
            np.ones(len(pair)) / np.sqrt(2), parity * R.data[pair] / np.sqrt(2), np.ones(len(fixed))
        ]
        out.append(sparse.csr_matrix((data, (row, col)), shape=(n, len(pair) + len(fixed))))
    check(sum(v.shape[1] for v in out) == n, "Parity coverage")
    return out


def project(K, R):
    A = ((K + R @ K @ R) * 0.5).tocsr()
    A.eliminate_zeros()
    return A, float(np.abs((K - A).data).sum())


class Mirror:
    def __init__(self, A, Q, shifted=True):
        self.A = A
        self.blocks = []
        self.log = 0.0
        for q in Q:
            m = (q.T @ A @ q).tocsc()
            # Enforce roundoff-level symmetry before using symmetric pivots.
            if maxabs((m - m.T).data) > 1e-10:
                raise linalg.LinAlgError("Asymmetric parity block")
            m = (m + m.T) * 0.5
            lu, log = factor(m)
            self.log += log
            self.blocks.append((q, m, lu))
        self.gap = self.floor() if shifted else None
        self.y = self.solve(loads(A.shape[0]))
        self.C = self.y[:3]

    def floor(self):
        mu = MAX_FLOOR
        for _ in range(12):
            try:
                for q, m, lu in self.blocks:
                    factor(m - mu * sparse.eye(m.shape[0], format="csc"))
                return mu
            except FAILED:
                mu /= 4
        raise linalg.LinAlgError("No positive floor")

    def solve(self, b):
        y = np.zeros_like(b)
        for q, _, lu in self.blocks:
            y += q @ lu.solve(np.asfortranarray(q.T @ b))
        if maxabs(self.A @ y - b) > 1e-9:
            raise linalg.LinAlgError("Parity solve residual")
        return y


def shadow(K, R):
    """Counterfactual projection, including cases a guard declines."""
    A, s = project(K, R)
    try:
        m = Mirror(A, bases(R))
    except FAILED:
        return dict(answer=full(A), dropped=s, take=False)
    return dict(answer=result(m.log, m.C, "blind"), dropped=s, take=accepted(s, m.gap), gap=m.gap)


class Stream:
    """One stream with a fixed ordering and fixed reference. Helpers never read the oracle."""

    def __init__(self, R):
        self.R = R
        self.Q = bases(R)
        self.base = None
        self.cache = OrderedDict()
        self.started = False

    def patch(self, D):
        # Discover the active coordinates by value. Measure everything excluded.
        coo = D.tocoo()
        active = np.unique(coo.row[np.abs(coo.data) > DETECT])
        k = len(active)
        if k == 0 or k > PATCH_LIMIT:
            return None
        in_patch = np.zeros(D.shape[0], bool)
        in_patch[active] = True
        omitted = ~(in_patch[coo.row] & in_patch[coo.col])
        s = float(np.abs(coo.data[omitted]).sum())
        m = self.base
        if not accepted(s, m.gap):
            return None
        key = tuple(active)
        hit = key in self.cache
        if not hit:
            rhs = np.zeros((D.shape[0], k), order="F")
            rhs[active, np.arange(k)] = 1.0
            W = m.solve(rhs)[active]
            L = linalg.cholesky((W + W.T) / 2, lower=True)
            Z = linalg.solve_triangular(L, m.y[active], lower=True)
            if len(self.cache) == 4:
                self.cache.popitem(last=False)
            self.cache[key] = (L, Z)
        L, Z = self.cache[key]
        delta = D[active][:, active].toarray()
        T = np.eye(k) + L.T @ delta @ L
        T = (T + T.T) / 2
        lo = float(linalg.eigvalsh(T)[0])
        # Require a positive update. A negative projected eigenvalue says
        # nothing decisive about the exact problem when terms were dropped.
        gap = m.gap * min(1.0, lo)
        if lo <= 1e-10 or not accepted(s, gap):
            return None
        t = linalg.cholesky(T, lower=True)
        sol = linalg.cho_solve((t, True), Z)
        if maxabs(T @ sol - Z) > 1e-9:
            return None
        C = m.C + Z.T @ (sol - Z)
        return result(
            m.log + 2 * np.log(t.diagonal()).sum(),
            C,
            "patch",
            gap,
            s,
            size=k,
            cache_hit=hit,
            smallest_update=lo,
        )

    def decide(self, H):
        K = matrix(H)
        if not self.started:
            self.started = True
            A, s = project(K, self.R)
            try:
                m = Mirror(A, self.Q)
                if accepted(s, m.gap):
                    self.base = m
                    return result(m.log, m.C, "setup", m.gap, s)
            except FAILED:
                pass
            return full(K)
        if self.base is not None:
            m = self.base
            D = K - m.A
            s = float(np.abs(D.data).sum())
            if accepted(s, m.gap):
                return result(m.log, m.C, "reuse", m.gap, s)
            try:
                ans = self.patch(D)
                if ans is not None:
                    return ans
            except FAILED:
                pass
        A, s = project(K, self.R)
        if accepted(s, MAX_FLOOR):
            try:
                m = Mirror(A, self.Q)
                if accepted(s, m.gap):
                    return result(m.log, m.C, "mirror", m.gap, s)
            except FAILED:
                pass
        return full(K)
