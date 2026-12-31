"""Replay the four regenerated cases. Read only. See archive/ for the full panel."""

import argparse
import csv
import itertools
import json
from fractions import Fraction
from pathlib import Path

import numpy as np
from rational import check_rounded, exact
from spectral import (
    EPS,
    TAU,
    FourierPath,
    count_ldl,
    hermitian,
    project,
    propose,
    realify,
)
from symmetry import audit as symmetry_audit

HERE = Path(__file__).resolve().parent
AGNI = "first-B1-AgNi-random"
TRANSVERSE = (Fraction(1, 4), Fraction(3, 4))
FS = 0.09822694788464063  # ASE 3.30.0 in its internal time units
STEPS = (0.00025, 0.000125)


def prior(name):
    return json.loads((HERE / "results" / (name + ".json")).read_text())


def data(path, i):
    with np.load(path, allow_pickle=False) as f:
        assert f["step"] == STEPS[i] and 0 <= f["peak"] <= 0.000051
        return {k: f[k] for k in f.files}


def close(a, b, tol=1e-7):
    np.testing.assert_allclose(a, b, rtol=0, atol=tol, equal_nan=False)


def signed(e):
    return np.sign(e) * np.sqrt(abs(e))


def full_grids(records):
    refs = {row["file"]: row for row in prior("inertia")}
    assert len(refs) == 12
    meta = json.loads((HERE / "structures.json").read_text())
    with (HERE / "archive/sources.csv").open() as f:
        sources = {row["case"]: row for row in csv.DictReader(f)}
    largest = 0.0
    points = 0
    with np.load(HERE / "archive/spectra.npz", allow_pickle=False) as saved:
        for case, geometry in meta["structures"].items():
            assert geometry["source_sha256"] == sources[case]["input_sha256"]
            n = 3 * len(geometry["symbols"])
            for m in [8, 16] if case.startswith("first-") else [8]:
                prev = None
                for i in (0, 1):
                    name = f"{case}_{m}_{i}.npz"
                    ref = refs.pop(name)
                    phi = data(records / name, i)["phi"]
                    assert phi.shape == (m, m, m, n, n)
                    matrices, residual = hermitian(np.fft.fftn(phi, axes=(0, 1, 2)))
                    assert ref["n"] == n and ref["points"] == m**3
                    assert abs(residual - ref["reciprocity"]) < EPS
                    eig = np.linalg.eigvalsh(matrices)
                    # Γ uses a different dimension in the archive. Skip that comparison only.
                    shared = eig[:: m // 8, :: m // 8, :: m // 8].reshape(512, n)[1:]
                    grid = saved[case + "_8"][i].reshape(512, n)[1:]
                    delta = float(np.max(abs(shared - grid * abs(grid))))
                    largest = max(largest, delta)
                    assert delta < 1.0e-7 and abs(eig - TAU).min() > EPS
                    target = np.sum(eig < TAU, axis=-1)
                    assert (
                        np.count_nonzero(target) == ref["negative_q"]
                        and target.max() == ref["max_count"]
                    )
                    if prev is not None:
                        np.testing.assert_array_equal(target, prev)
                    prev = target
                    for shifted, num in zip(
                        matrices.reshape(-1, n, n) - TAU * np.eye(n),
                        target.ravel(),
                        strict=True,
                    ):
                        assert count_ldl(shifted) == num
                        assert count_ldl(realify(shifted)) == 2 * num
                    points += m**3
    assert not refs and points == 20480
    return {"matrices": points, "max_archive_delta_THz2": largest}


def projected(records, tag, i, q, denominator):
    src = data(records / f"target-{tag}-{i}.npz", i)
    images = src["tr"]
    assert len(images) == (68 * 4 * 4 if tag == "rect" else 68)
    spec = (src["phi"], images, src["B"])
    d, _ = project(*spec, q, denominator)
    close(project(*spec, tuple(-k for k in q), denominator)[0], d.conj(), 1e-10)
    close(project(src["phi"], images + [3, -7, 4], src["B"], q, denominator)[0], d, 1e-10)
    if tag == 19:
        # Recreate the rejected absolute-origin calculation before any symmetrization.
        bad = np.einsum(
            "i,ijk->jk",
            np.exp((-2j * np.pi / denominator) * ((images @ q) % denominator)),
            src["phi"],
        )
        assert np.linalg.norm((bad - bad.T.conj()) / 2, 2) > 40
        with np.testing.assert_raises(ValueError):
            hermitian(bad)
    return d


def path_test(records, i):
    phi = data(records / f"{AGNI}_16_{i}.npz", i)["phi"]
    path = FourierPath(np.fft.fftn(phi, axes=(1, 2))[:, 4, 12])
    pieces, visited = path.partition(0.25, 0.5)
    # Select from the model before consulting direct force calculations.
    proposals = [propose(r, TRANSVERSE) for r in pieces if r.count == 1]
    assert proposals == [((19, 17, 51), 68), ((32, 17, 51), 68)]
    ref = prior("path")[i]
    assert visited == ref["boxes_checked"] == 93
    assert [[r.lo, r.hi, r.count] for r in pieces] == ref["segments"]
    assert [r.count for r in pieces] == [0, None, 1, None, 2, None, 1, None, 0]
    unresolved = sum(r.hi - r.lo for r in pieces if r.count is None) / 0.25
    assert unresolved == ref["unresolved_fraction"]

    # Challenge the Fourier interpolant on a separately computed line grid.
    line = data(records / f"line64-{i}.npz", i)["phi"]
    assert line.shape == (64, 4, 4, 12, 12)
    line_d, _ = hermitian(np.fft.fftn(line, axes=(0, 1, 2))[16:33, 1, 3])
    errors = []
    for k, (d, known) in enumerate(zip(line_d, ref["checks"], strict=True), 16):
        t = k / 64
        errors.append(float(np.linalg.norm(d - path.matrix(t), 2)))
        eig = np.linalg.eigvalsh(d)
        assert t == known["qx"] and (eig < TAU).sum() == known["count"] != 1
        assert abs(eig - TAU).min() > EPS
        close(signed(eig[:3]), known["signed_THz"], 1.0e-5)
        region = next(r for r in pieces if r.lo <= t <= r.hi)
        assert region.count == known["count"]

    for q, den in proposals:
        compact = projected(records, q[0], i, q, den)
        large = projected(records, "rect", i, q, den)
        predicted = path.matrix(q[0] / den)
        target = next(row for row in prior("target") if row["q"] == list(q) and row["i"] == i)
        for d, key in [(compact, "signed_THz"), (large, "rect_THz")]:
            errors.append(float(np.linalg.norm(d - predicted, 2)))
            eig = np.linalg.eigvalsh(d)
            assert abs(eig - TAU).min() > 0.0009 and (eig < TAU).sum() == 1 and (eig < 0).sum() == 2
            close(signed(eig), target[key], 1.0e-5)
        errors.append(float(np.linalg.norm(compact - large, 2)))
        counts = check_rounded(realify(compact))
        expected = next(
            row for row in prior("rational") if row["point"] == q[0] and row["step"] == i
        )
        assert counts == expected["counts"] and all(v == [2, 0, 22] for v in counts.values())
    assert max(errors) < 1.0e-7
    return {
        "step_A": STEPS[i],
        "proposals": proposals,
        "visited": visited,
        "unresolved_fraction": unresolved,
        "max_matrix_delta_THz2": max(errors),
        "exact_counts": 3 * len(proposals),
    }


def energy_test(records):
    phi = data(records / f"{AGNI}_8_1.npz", 1)["phi"]
    eig = np.linalg.eigvalsh(hermitian(np.fft.fftn(phi, axes=(0, 1, 2))[3, 2, 6])[0])
    assert eig[1] < TAU < 0 < eig[2]
    expected = set(itertools.product(range(1, 4), ["cos", "sin"], [0.005, 0.01]))
    cell = prior("cell")
    assert cell["atoms"] == 32 and abs(round(np.linalg.det(cell["matrix"]))) == 8
    assert np.all((np.array(cell["matrix"]) @ [3, 2, 6]) % 8 == 0)
    with (records / "curvature.csv").open() as f:
        for row in csv.DictReader(f):
            k, h = int(row["branch"]), float(row["peak_A"])
            expected.remove((k, row["quadrature"], h))
            plus, minus, mass = [
                float(row[j])
                for j in ("plus_minus_base_eV", "minus_minus_base_eV", "mass_norm_amu")
            ]
            assert mass > 0 and np.isfinite(float(row["base_eV"]))
            sign = 1 if k == 3 else -1
            assert min(sign * plus, sign * minus) > 1e-6
            close((plus + minus) * 500 / 32, float(row["mean_delta_meV_per_atom"]))
            curvature = (plus + minus) / (h * h * mass) * (1000 * FS / (2 * np.pi)) ** 2
            close(curvature, float(row["energy_THz2"]))
            close(eig[k - 1], float(row["predicted_THz2"]))
            assert abs(curvature - eig[k - 1]) < 0.05
    assert not expected
    return {"pairs": 12, "signed_THz": signed(eig[:3]).tolist()}


def controls():
    # Invertible zero diagonal, genuine complex coupling and a singular pivot.
    assert count_ldl(np.array([[0, 1j], [-1j, 0]])) == 1
    with np.testing.assert_raises(ArithmeticError):
        count_ldl(np.diag([1.0, 0.0]))
    assert exact([[0, 1, 0], [1, 0, 0], [0, 0, 0]]) == (1, 1, 1)
    n = 2**27
    assert n - 1 - n * n / (n + 1) == 0 and exact([[n + 1, n], [n, n - 1]]) == (1, 0, 1)
    with np.testing.assert_raises(ValueError):
        FourierPath(np.array([[[1.0 + 1000j]]]))
    # Same endpoint signs, narrow pocket, and a possible tangency. Never discard unknowns.
    for offset in (1.0, 2.0):
        test = FourierPath(np.array([offset, 1.0, 1.0]).reshape(-1, 1, 1))
        regions, _ = test.partition(0.0, 1.0, tau=0.0, depth=10)
        assert regions[0].count == regions[-1].count == 0 and any(r.count is None for r in regions)
        assert any(r.count == 1 for r in regions) == (offset == 1.0)
        assert test.partition(0.0, 1.0, tau=0.0, depth=0)[0][0].count is None
    with np.testing.assert_raises(ValueError):
        FourierPath(np.ones((4, 1, 1)))
    basis = np.diag([2, 1, 1])
    images = np.array([[0, 0, 0], [1, 0, 0]])
    for reps, q in [(images, (0, 1, 0)), (images * 2, (0, 0, 0))]:
        with np.testing.assert_raises(ValueError):
            project(np.ones((2, 1, 1)), reps, basis, q, 2)


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Verification requires Python assertions. Remove -O or PYTHONOPTIMIZE.")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--records", type=Path, default=HERE / "records")
    records = parser.parse_args().records
    controls()
    print(
        json.dumps(
            {
                "grids": full_grids(records),
                "paths": [path_test(records, i) for i in (0, 1)],
                "curvature": energy_test(records),
                "symmetry": symmetry_audit(records),
            },
            indent=2,
        )
    )
