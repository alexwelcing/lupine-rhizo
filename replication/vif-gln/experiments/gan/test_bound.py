"""Synthetic checks of BOUND.md, independent of the routing and solver code."""

import unittest

import numpy as np


def direct(A, B):
    """Positive-definite dense spectral reference for the two observables."""
    w, V = np.linalg.eigh(A)
    if w[0] <= 0:
        raise ValueError("Indefinite or singular reference")
    Y = V.T @ B
    return np.log(w).sum(), Y.T @ (Y / w[:, None])


def update(A0, B, sites, D, mu):
    """Test only the algebra of a retained principal change."""
    n = len(A0)
    L0 = np.linalg.cholesky(A0)
    logdet = 2 * np.log(L0.diagonal()).sum()
    X = np.linalg.solve(A0, B)
    C0 = B.T @ X
    if not len(sites):
        return logdet, C0, mu
    U = np.eye(n)[:, sites]
    L = np.linalg.cholesky(U.T @ np.linalg.solve(A0, U))
    T = np.eye(len(sites)) + L.T @ D @ L
    Z = np.linalg.solve(L, U.T @ X)
    t = np.linalg.eigvalsh(T)[0]
    if t <= 0:
        raise ValueError("Unusable update")
    delta = np.linalg.solve(T, Z) - Z
    return logdet + np.linalg.slogdet(T)[1], C0 + Z.T @ delta, mu * min(1.0, t)


class BoundTests(unittest.TestCase):
    def check_budget(self, A, K, B, g):
        s = np.sum(np.abs(K - A))
        rho = s / g
        self.assertGreater(g, 0)
        self.assertLessEqual(g, np.linalg.eigvalsh(A)[0] + 1.0e-12)
        self.assertLess(rho, 1.0)
        log_a, ca = direct(A, B)
        log_k, ck = direct(K, B)
        self.assertLessEqual(abs(log_a - log_k), -np.log1p(-rho) + 1.0e-12)
        rel = np.linalg.norm(ca - ck, "fro") / np.linalg.norm(ck, "fro")
        self.assertLessEqual(rel, rho + 1.0e-12)

    def test_local_changes(self):
        rng = np.random.default_rng(1834)
        for n in (3, 9, 17):
            for k in (0, 1, n // 2, n):
                for sign in (-1, 1):
                    G = rng.normal(size=(n, n))
                    A0 = np.eye(n) + G.T @ G / n
                    B = rng.normal(size=(n, 3))
                    sites = rng.permutation(n)[:k]
                    # This block is singular when k>1. No inverse of D is allowed.
                    v = rng.normal(size=k)
                    D = sign * np.outer(v, v) / (2 * (1 + v @ v))
                    A = A0.copy()
                    A[np.ix_(sites, sites)] += D
                    log_a, ca, g = update(A0, B, sites, D, mu=1.0)
                    log_ref, c_ref = direct(A, B)
                    self.assertAlmostEqual(log_a, log_ref, places=11)
                    np.testing.assert_allclose(ca, c_ref, rtol=1e-11, atol=1e-11)
                    R = rng.normal(size=(n, n))
                    R += R.T
                    for scale in (1e-8, 0.04, 0.9):
                        K = A + R * (scale * g / np.abs(R).sum())
                        self.check_budget(A, K, B, g)

    def test_mixed_parity_and_boundary_terms(self):
        # Couplings straddling the retained block are entirely off parity.
        P = np.diag([1.0, -1.0, 1.0, -1.0])
        B = np.array([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 1.0, 1.0]])
        K = np.diag([1.0, 1.0, 2.0, 3.0])
        K[0, 1] = K[1, 0] = 0.12
        A = (K + P.T @ K @ P) / 2.0
        self.assertAlmostEqual(np.abs(K - A).sum(), 0.24)
        self.assertEqual(K[0, 0] - A[0, 0], 0)
        self.check_budget(A, K, B, 1.0)
        self.assertGreater(np.linalg.norm(direct(A, B)[1] - direct(K, B)[1]), 0.01)

    def test_sharp_diagonal_loss(self):
        A = np.eye(3)
        B = np.array([[1.0], [0.0], [0.0]])
        for rho in (0.25, 0.75, 1 - 2.0**-15):
            K = np.diag([1 - rho, 1, 1])
            la, ca = direct(A, B)
            lk, ck = direct(K, B)
            self.assertAlmostEqual(abs(la - lk), -np.log1p(-rho), places=12)
            self.assertAlmostEqual(np.linalg.norm(ca - ck) / np.linalg.norm(ck), rho, places=12)

    def test_spectral_norm_alone_is_insufficient(self):
        n = 16
        K = np.eye(n) * 0.98
        logloss = -direct(K, np.eye(n, 1))[0]
        self.assertGreater(logloss, -np.log1p(-0.02))
        self.assertLess(logloss, -np.log1p(-0.02 * n))

    def test_update_stability_crossing(self):
        # Full-precision SPD changes sign when the local rank-one loss reaches 1.
        B = np.eye(3)
        for loss in (1.0, 1.0 + 1.0e-5):
            with self.assertRaises(ValueError):
                update(np.eye(3), B, [1], np.array([[-loss]]), mu=1.0)
        _, _, g = update(np.eye(3), B, [1], np.array([[-1.0 + 1.0e-5]]), mu=1.0)
        self.assertAlmostEqual(g, 1.0e-5, places=14)
        # Budget exhaustion is inconclusive about the unprojected system.
        self.assertGreater(2.0e-5 / g, 1.0)
        self.assertGreater(np.linalg.eigvalsh(np.diag([1.0, 3.0e-5, 1.0]))[0], 0)

    def test_half_budget_boundary(self):
        budget = 5.0e-7
        threshold = -np.expm1(-budget)
        self.assertLess(threshold, budget)
        self.assertLess(-np.log1p(-threshold * 0.9999), budget)
        self.assertGreater(-np.log1p(-budget), budget)


if __name__ == "__main__":
    unittest.main()
