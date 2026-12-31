"""Boundary controls independent of observed timing outcomes."""

import unittest
import numpy as np
from scipy import sparse
from compare import errors
from screen import decimal_answer, screen
from unloaded import toy


class Screening(unittest.TestCase):
    def test_zero_load_residual_is_insufficient(self):
        case = toy()
        self.assertEqual(case["answers"]["dense"]["diagnostics"]["residual_max_abs"], 0)
        self.assertTrue(errors(case["answers"]["screened"], case["reference"])["ok"])

    def test_reverse_elimination(self):
        rng = np.random.default_rng(99)
        x = rng.normal(size=(12, 12))
        K = sparse.csr_matrix(np.eye(12) + x.T @ x)
        a = decimal_answer(K)
        b = decimal_answer(K, 70, True)
        np.testing.assert_allclose(a["compliance"], np.linalg.inv(K.toarray())[:3, :3], rtol=1e-12)
        self.assertEqual(a, b)
        self.assertFalse(decimal_answer(-K, 70, True)["valid"])

    def test_oversize_unresolved_is_not_nonpositive(self):
        K = sparse.diags([1.0] * 194 + [1e-13], format="csr")
        self.assertIsNone(screen(K, None))

    def test_retry_uses_actual_matrix(self):
        K = sparse.eye(6, format="csr")
        self.assertEqual(screen(K, dict(route="patch", gap=1e-15, dropped=0))["route"], "sparse")


if __name__ == "__main__":
    unittest.main()
