"""Independent physical, geometric and statistical checks."""

import unittest

import numpy as np
from cubic import AMU, EV, UNIT, VEC, channels, derivatives, gradient, jac, parent, solve, zpf
from protocol import CODES, PANELS, arms, mass, settings
from resolution import paired
from transport import contrast, interval, measure


class Protocol(unittest.TestCase):
    def test_assignment(self):
        for panel, (nx, ny, *rest) in PANELS.items():
            n = nx * ny
            for r in range(rest[-1]):
                for arm in arms(panel, r):
                    m = mass(panel, r, arm)
                    self.assertEqual(m.tolist().count(11.009305), n // 2)
                    self.assertTrue((m[n:] == 14.0067).all())
                    if arm.isnumeric():
                        from lattice import canonical, encode

                        mask = m[:n].reshape(ny, nx)[:4, :4].T == 11.009305
                        self.assertEqual(canonical(encode(mask.ravel())), canonical(int(arm)))
                        np.testing.assert_array_equal(
                            m[:n].reshape(ny, nx),
                            np.tile(np.where(mask.T, 11.009305, 10.012937), (ny // 4, nx // 4)),
                        )
                if panel in ("short", "long"):
                    tiled = mass(panel, r, "mosaic")[:n].reshape(ny, nx)
                    ref = mass(panel, r, str(CODES[r % 4]))[:n].reshape(ny, nx)[:4, :4]
                    translations = {
                        np.roll(ref, (i, j), axis=(0, 1)).tobytes()
                        for i in range(4)
                        for j in range(4)
                    }
                    for i in range(0, ny, 4):
                        for j in range(0, nx, 4):
                            self.assertIn(tiled[i : i + 4, j : j + 4].tobytes(), translations)
                    a = mass(panel, r, str(CODES[r % 4]))
                    bad = mass(panel, r, "damaged")
                    self.assertEqual((a != bad).sum(), n // 16)
                    b = mass(panel, r, "matched")
                    self.assertEqual(b.tolist().count(11.009305), n // 2)
                    j, i = np.indices((ny, nx))
                    # Physical reference coordinates in units of lattice spacings.
                    bath = (((i - j / 2 + 2) % (nx / 2)) < 4).ravel()
                    self.assertEqual(bath.sum(), 8 * ny)
                    np.testing.assert_array_equal(b[:n][bath], a[:n][bath])
                    tiled = mass(panel, r, "tile")[:n].reshape(ny, nx)
                    np.testing.assert_array_equal(tiled, np.tile(tiled[:4, :4], (ny // 4, nx // 4)))
                if panel.startswith("linear"):
                    comparator = "short" if nx == 32 else "long"
                    self.assertEqual(settings(panel, r)[:-1], settings(comparator, r)[:-1])
                    for arm in arms(panel, r):
                        np.testing.assert_array_equal(mass(panel, r, arm), mass(comparator, r, arm))

    def test_geometry(self):
        for panel in PANELS:
            nx, ny, *_ = PANELS[panel]
            j, i = np.indices((ny, nx))
            # The vertical period maps (i,j) to (i+ny/2,j+ny).
            self.assertTrue(np.array_equal((i - j / 2) % nx, ((i + ny // 2) - (j + ny) / 2) % nx))
            self.assertTrue(np.array_equal((i + ny // 2) % 4, i % 4))

    def test_heat(self):
        from scipy.constants import electron_volt

        for panel in PANELS:
            params = settings(panel, 0)
            nx, ny, a, width, _, _, hot, cold, *_ = params
            row = np.zeros((1, 7 + nx))
            row[0, 1:4] = [3, -3, 0]
            row[0, 7:] = 300
            m = measure(params, row)
            expected = (
                (electron_volt / 1.0e-12)
                * (nx / 2)
                * a
                * 1.0e-10
                / (2 * 3.335e-10 * ny * a * 1.0e-10 * np.sin(np.pi / 3) * (hot - cold))
            )
            self.assertAlmostEqual(expected, m["k"], places=12)
            self.assertEqual(m["imbalance"], 0.0)
            self.assertEqual(m["integration"], 0.0)
            self.assertAlmostEqual(m["temp"], 300.0)

    def test_pairing(self):
        x = np.arange(1, 13, dtype=float)
        res = contrast(1.01 * x, x)
        np.testing.assert_allclose(res["pct"], 1.0, rtol=0, atol=1e-11)
        self.assertAlmostEqual(res["sign_test_two_sided"], 2.0 / 4096)
        self.assertEqual(paired(5, 10), 34)
        with self.assertRaises(ValueError):
            interval([1])
        with self.assertRaises(ValueError):
            contrast(x, -x)


class Rates(unittest.TestCase):
    def test_derivatives(self):
        h, h3 = derivatives()
        _, fine = derivatives(0.00005)
        self.assertLess(abs(fine - h3).max(), 1.0e-4)
        np.testing.assert_allclose(h3, h3.transpose(1, 2, 0), atol=1e-8)
        # Flat-sheet reflection forbids odd numbers of out-of-plane displacements.
        s = np.tile([1, 1, -1], 3)
        np.testing.assert_allclose(
            h3, h3 * s[:, None, None] * s[None, :, None] * s[None, None, :], atol=1e-9
        )
        d = np.cos(np.arange(9))
        for delta in (1e-4, 1e-5):
            val = gradient(VEC.ravel() + d * delta) - gradient(VEC.ravel() - d * delta)
            np.testing.assert_allclose(val / (2 * delta), h @ d, atol=1e-5)

    def test_translations(self):
        for c in CODES:
            mu = parent(c)[0]
            rigid = np.tile(np.eye(3), (32, 1)) * np.repeat(np.sqrt(mu), 3)[:, None]
            np.testing.assert_allclose(jac((0, 0), mu) @ rigid, 0, atol=1e-14)
            plus = solve((0.375, 0.125), mu)[0]
            minus = solve((-0.375, -0.125), mu)[0]
            np.testing.assert_allclose(plus.conj(), minus, atol=1.0e-12)

    def test_quantization(self):
        # harmonic zero-point potential energy is one quarter of a quantum
        omega = np.array([100.0, 1350.0])
        spring = AMU * (omega * 2 * np.pi * 29979245800) ** 2 * 1.0e-20 / EV
        np.testing.assert_allclose(0.5 * spring * zpf(omega) ** 2, omega * UNIT / 4, rtol=1.0e-14)

    def test_decay(self):
        # Two distinguishable partner modes. Both orderings cancel the half.
        a2 = np.array([[[0.0, 1.0], [1.0, 0.0]]])
        r = channels(np.array([150.0]), a2, np.array([50.0, 100.0]), 0.0, [1.0])
        self.assertAlmostEqual(float(r[0, 0, 0] * UNIT**2), float(np.sqrt(2 * np.pi)))
        self.assertEqual(float(r[0, 1, 0]), 0.0)
        hot = channels(np.array([150.0]), a2, np.array([50.0, 100.0]), 300.0, [1.0])
        self.assertGreater(float(hot[0, 0, 0]), float(r[0, 0, 0]))
        gain = channels(np.array([50.0]), a2, np.array([50.0, 100.0]), 300.0, [1.0])
        self.assertGreater(float(gain[0, 1, 0]), 0.0)


if __name__ == "__main__":
    unittest.main()
