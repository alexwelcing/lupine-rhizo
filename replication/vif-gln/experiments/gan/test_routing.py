"""Adversarial checks for the sparse gate, its fallback and mirror hypotheses."""

from copy import deepcopy
import unittest

import numpy as np
from scipy import sparse

from geometry import frames, operator
from material import evaluate
from router import accepted, bases, full, matrix, project, Stream
from challenge import springs
from oracle import oracle
from compare import errors
from parity import floor
from analyze import validate_extra


class GuardTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.r = operator("Z64")
        cls.cases = {
            label: evaluate(x, s, t)[2]
            for label, x, s, t in frames("Z64")
            if label in ("ideal", "nitrogen-6", "random-6")
        }
        cls.h = cls.cases["ideal"]

    def test_untrusted_operator(self):
        with self.assertRaises(ValueError):
            bases(self.r * 2)
        bad = self.h.copy()
        bad.data[0] = np.nan
        with self.assertRaises(ValueError):
            matrix(bad)
        with self.assertRaises(ValueError):
            matrix(self.h + sparse.eye(self.h.shape[0]))

    def test_fixed_load_permutation(self):
        # Reindex all unloaded atoms. Canonical order of the two loaded atoms
        # remains mandatory. Conjugate both the operator and every input.
        p = np.r_[0, 1, np.random.default_rng(76).permutation(np.arange(2, 64))]
        idx = (3 * p[:, None] + np.arange(3)).ravel()
        sub = idx[3:] - 3
        primary = Stream(self.r)
        other = Stream(self.r[sub][:, sub].tocsr())
        for h in self.cases.values():
            a, b = primary.decide(h), other.decide(h[idx][:, idx])
            self.assertTrue(errors(a, b)["ok"])
            self.assertEqual(a["route"], b["route"])

    def test_spring_crossing(self):
        stream = Stream(self.r)
        stream.decide(self.h)
        for label, h, _ in springs("Z64", self.h):
            v = stream.decide(h)
            self.assertEqual(v["valid"], label == "soft")
            self.assertTrue(errors(v, oracle(h, 1))["ok"])
            self.assertFalse(errors(full(project(matrix(h), self.r)[0]), oracle(h, 1))["ok"])

    def test_relative_error_is_measured(self):
        a = oracle(self.h, 1)
        b = deepcopy(a)
        b["compliance"][0][0] *= 1.01
        self.assertFalse(errors(b, a)["ok"])
        b = deepcopy(a)
        b["logdet"] += 1.1e-6
        self.assertFalse(errors(b, a)["ok"])

    def test_update_eligibility(self):
        self.assertFalse(accepted(1.0, 1.0))
        self.assertFalse(accepted(0.0, 0.0))
        self.assertFalse(accepted(float("nan"), 0.1))
        self.assertTrue(accepted(1e-9, 0.01))
        self.assertFalse(accepted(1e-7, 0.01))
        forged = dict(
            extra=True, old=False, log_bound=0.0, q=0.0, gap=1.0, trace=0.0, compliance_bound=1e-6
        )
        with self.assertRaises(ValueError):
            validate_extra(forged)

    def test_border_floor(self):
        K = matrix(self.h)
        d = K.shape[0]
        U = sparse.csr_matrix(np.tile(np.eye(3), (d // 3, 1)))
        g = floor(K, U)
        self.assertGreater(g, 0)
        self.assertGreater(np.linalg.eigvalsh(self.h.toarray())[3], g)
        self.assertIsNone(floor(-K, U))

    def test_cache_keeps_site_identity(self):
        x = Stream(self.r)
        x.decide(self.h)
        for j in range(2, 10):
            v = np.zeros(self.h.shape[0])
            v[[0, 3 * j]] = [1, -1]
            H = self.h + sparse.csr_matrix(0.01 * np.outer(v, v))
            if j == 2:
                origin = H
            ans = x.decide(H)
            self.assertTrue(errors(ans, oracle(H, 1))["ok"])
            self.assertLessEqual(len(x.cache), 4)
        self.assertFalse(x.decide(origin)["cache_hit"])


if __name__ == "__main__":
    unittest.main()
