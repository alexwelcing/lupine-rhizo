# ruff: noqa: E402
"""Exact finite disorder ensembles and simulated in-plane electric-dipole readout."""

from __future__ import annotations

import os
import sys
from pathlib import Path

for key in (
    "OPENBLAS_NUM_THREADS",
    "OMP_NUM_THREADS",
    "MKL_NUM_THREADS",
    "BLIS_NUM_THREADS",
):
    os.environ[key] = "1"

import argparse
import json
import math
from functools import cache, lru_cache

import numpy as np
from scipy.optimize import brentq
from scipy.signal import fftconvolve
from scipy.special import ndtr, ndtri, voigt_profile

HERE = Path(__file__).resolve().parent
HBN = Path(os.getenv("RHIZO_HBN", HERE.parents[1] / "hbn")).resolve()
if not (HBN / "lattice.py").is_file():
    raise FileNotFoundError(
        "Place this study beside replication/hbn or set RHIZO_HBN to its directory"
    )
sys.path.insert(0, str(HBN))
from dispersion import PRIMITIVE
from lattice import D3, mask, masses, matrices, ops, perm, require, split
from response import charges, oscillator

CASES = {"A": (507, 2034, 53), "B": (5100, 37230, 46)}
MIRROR = (17767, 19909)
RATES = (0, 0.01, 0.02, 0.05, 0.10, 0.125, 0.20, 0.25, 0.50)
WIDTHS = (
    (4, 0),
    (8, 0),
    (2, 1.8),
    (2, 2.1),
    (2, 2.9),
    (2, 7),
    (2, 7.6),
    (2, 9.4),
    (2, 16),
    (2, 2.02),
    (2, 21),
    (0, 21),
)
NOMINAL = (2, 7.6)
TARGET = np.arange(1200, 1501, dtype=float)
CODES = np.array([code for code in range(65536) if code.bit_count() == 8])
BITS = np.array([mask(int(c)) for c in CODES])


@lru_cache(maxsize=1)
def partition():
    """Identify classes under all translations and the six sheet point operations."""
    canonical = np.full(65536, -1, dtype=int)
    for c in CODES:
        if canonical[c] < 0:
            orbit = mask(c)[ops(4)] @ (1 << np.arange(16))
            require(orbit.min() == c and (canonical[orbit] < 0).all(), "orbit partition")
            canonical[orbit] = c
    reps, indices = np.unique(canonical[CODES], return_inverse=True)
    require(
        len(reps) == 157 and len(CODES) == math.comb(16, 8) and reps.min() >= 0,
        "half-cell classes",
    )
    return reps, indices


def aggregate(p):
    return np.bincount(partition()[1], weights=p, minlength=157)


def edges():
    # Once per edge. The primitive axes enclose 120 degrees.
    return np.array(
        [
            (4 * i + j, 4 * ((i + x) % 4) + (j + y) % 4)
            for i, j in np.ndindex(4, 4)
            for x, y in ((1, 0), (0, 1), (1, 1))
        ]
    )


@lru_cache(maxsize=8)
def exchanges(code):
    require(code.bit_count() == 8, "choose a half-heavy cell")
    j = (mask(code) != BITS).sum(axis=1) // 2
    require(
        np.array_equal(np.bincount(j), [math.comb(8, k) ** 2 for k in range(9)]),
        "exchange multiplicity",
    )
    one = j == 1
    neighbors = edges()
    flips = code ^ (1 << neighbors[:, 0]) ^ (1 << neighbors[:, 1])
    local = np.isin(CODES, flips)
    require(local.any() and np.all(local <= one), "local support")
    return j, one, local


@cache
def coefficients(p):
    """Maximum entropy on the 50:50 slice, per-mask weights for each exchange distance."""
    require(0 <= p <= 0.5, "mismatch rate")
    k = np.arange(9)
    sizes = np.array([math.comb(8, i) ** 2 for i in range(9)])
    if p == 0:
        return (k == 0).astype(float)

    def probs(t):
        u = np.exp(k * t)
        return u / (sizes @ u)

    theta = brentq(lambda t: (sizes * k) @ probs(t) / 8 - p, -100, 0)
    return probs(theta)


def scenarios():
    return {
        **{f"maxent_{p:g}": p for p in RATES},
        "one_exchange": 0.125,
        "neighbor_exchange": 0.125,
        "patch_mix_0.05": 0.05,
        "patch_mix_0.125": 0.125,
    }


def disorder(code, scenario):
    j, one, local = exchanges(code)
    p = scenarios()[scenario]
    if scenario.startswith("maxent_"):
        prob = coefficients(p)[j]
    elif scenario.startswith("patch_mix_"):
        prob = (1 - 2 * p) * (j == 0) + 2 * p / len(j)
    else:
        support = one if scenario == "one_exchange" else local
        prob = support / support.sum()
    require(abs(prob.sum() - 1) < 1e-11 and prob.min() >= 0, "probability")
    require(abs(prob @ j / 8 - p) < 1e-11, "mean site error")
    return prob


def average_stiffness(name):
    """Remove printed q-star truncation error before enforcing orbit equivalence."""
    raw = matrices(name)[0]
    mats = []
    for r in D3:
        rot = PRIMITIVE @ r @ np.linalg.inv(PRIMITIVE)
        ix = np.r_[perm(4, r), 16 + perm(4, r, sub=1)]
        u = np.kron(np.eye(32)[:, ix], rot)
        mats.append(u.T @ raw @ u)
    k = np.mean(mats, axis=0)
    k = (k + k.T) / 2
    drift = float(abs(k - raw).max())
    require(drift < 0.1, "unexpected point-group error")
    return k, drift


def sticks(name):
    k, error = average_stiffness(name)
    z = np.subtract(*charges(name)) / 2
    reps, ix = partition()
    raw = matrices(name)[0]
    w, y = map(np.array, zip(*(oscillator(k, masses(c), z) for c in reps), strict=True))
    errs = []
    for a, b, _j in CASES.values():
        for code in [a, b]:
            old = oscillator(raw, masses(code), z)[0]
            here = w[ix[np.searchsorted(CODES, code)]]
            errs.append(float(abs(old[2:] - here[2:]).max()))
    require(
        max(errs) < 5e-5 and y.min() >= 0 and np.max(abs(y.sum(1) - 1)) < 1e-12,
        "canonical modes",
    )
    return (
        w,
        y,
        {"max_stiffness_change": error, "max_perfect_internal_drift_cm": max(errs)},
    )


def priors():
    return np.array(
        [
            [[aggregate(disorder(c, s)) for c in pair[:2]] for s in scenarios()]
            for pair in CASES.values()
        ]
    )


def ranks(freqs, probs):
    # Probability of retaining >2 cm^-1 in the clean-sheet direction, for independent fabrication draws.
    out = {}
    for j, (letter, (_a, _b, rank)) in enumerate(CASES.items()):
        line = freqs[:, rank - 1]
        sign = np.sign((probs[j, 0, 0] - probs[j, 0, 1]) @ line)
        ok = (sign * (line[:, None] - line[None, :]) > 2).astype(float)
        out[letter] = {}
        for key, (p, q) in zip(scenarios(), probs[j], strict=True):
            out[letter][key] = {
                "signed_mean_gap_cm": float(sign * ((p - q) @ line)),
                "p_signed_above_2_cm": float(p @ ok @ q),
                "single_orbit_ceiling": float(0.5 + 0.25 * abs(p - q).sum()),
            }
    return out


def mirror(name="fine"):
    k, _ = average_stiffness(name)
    fixed = (BITS[:, perm(4)] == BITS).all(axis=1)
    good = CODES[fixed]
    levels = np.array([split(k, masses(code)) for code in good])
    counts = (levels < 1325).sum(axis=2)
    keep = np.min(np.abs(levels - 1325), axis=(1, 2)) > 0.05
    endpoints = np.array([[22, 24], [23, 23]])
    require(len(good) == 150, "mirror multiplicity")
    out = {}
    for s in scenarios():
        p = np.array([disorder(c, s)[fixed] for c in MIRROR])
        q = (p * (counts[None, :, :] == endpoints[:, None, :]).all(axis=2) * keep).sum(axis=1)
        out[s] = {
            "mirror_marginals": p.sum(axis=1).tolist(),
            "both_fixed": float(np.prod(p.sum(axis=1))),
            "both_pass": float(q.prod()),
        }
    return out


def kernel(x, gaussian, lorentz):
    return voigt_profile(x, gaussian / np.sqrt(8 * np.log(2)), lorentz / 2)


def profiles(w, y, gaussian, lorentz, dx=0.1):
    """Linearly deposit oscillator strengths, then convolve with the Voigt kernel."""
    n = round(2000 / dx) + 1
    require(w.shape == y.shape and w.min() >= 0 and w.max() < 2000 - dx, "frequency range")
    base = np.zeros((len(w), n))
    t = w / dx
    loc = np.floor(t).astype(int)
    rem = t - loc
    rows = np.arange(len(w))[:, None]
    np.add.at(base, (rows, loc), y * (1 - rem))
    np.add.at(base, (rows, loc + 1), y * rem)
    v = kernel(np.arange(1 - n, n) * dx, gaussian, lorentz)
    p = fftconvolve(base, v[None, :], axes=1, mode="same")
    require(np.min(p) > -1e-12, "negative spectral weight")
    return p


def sampled(w, y, gaussian, lorentz, shift=0.0):
    # Direct Voigt evaluation at measurement wavenumbers. Independent of the FFT approximation.
    return np.array(
        [
            kernel(TARGET[:, None] - u[None, :] - shift, gaussian, lorentz) @ v
            for u, v in zip(w, y, strict=True)
        ]
    )


def contrast(curves, probs, dx):
    delta = (probs[:, :, 0] - probs[:, :, 1]) @ curves
    return 0.5 * np.trapezoid(abs(delta), dx=dx, axis=-1)


def projected_detector(p, q, profiles0, shift_slope, width_slope):
    """Oracle two-class filter on known mean templates after first-order nuisance removal."""
    ref = (p + q) / 2
    mean = ref @ profiles0
    diff = (p - q) @ profiles0
    directions = np.array(
        [
            np.ones_like(TARGET),
            TARGET - TARGET.mean(),
            mean,
            ref @ shift_slope,
            ref @ width_slope,
        ]
    ).T
    sub = np.linalg.qr(directions, mode="reduced")[0]
    contrast = diff - sub @ (sub.T @ diff)
    d = np.linalg.norm(contrast)
    peak = float(mean.max())
    if d < 1e-13:
        return {
            "fractional_noise_for_95": 0.0,
            "accuracy_one": 0.5,
            "accuracy_mean": 0.5,
        }, np.zeros_like(TARGET)
    filt = contrast / d
    require(
        abs(filt @ mean) < 1e-11 and abs(filt @ diff - d) < 1e-11,
        "filter normalization",
    )
    sigma = 0.005 * peak
    scalar = profiles0 @ filt
    prob = 0.5 * (p @ ndtr(scalar / sigma) + q @ ndtr(-scalar / sigma))
    vars_ = [pr @ (scalar**2) - (pr @ scalar) ** 2 for pr in [p, q]]
    require(min(vars_) >= -1e-12, "score variance")
    # Cantelli's one-sided bound on the error of each class, under independent domain draws.
    budget = (d / 2) ** 2 / 19 - sigma**2
    sufficient = None if budget <= 0 else max(1, math.ceil(max(vars_) / budget))
    return {
        "fractional_noise_for_95": float(d / (2 * ndtri(0.95) * peak)),
        "fraction_of_L2_after_projection": float(d / np.linalg.norm(diff)),
        "accuracy_one": float(prob),
        "accuracy_mean": float(ndtr(d / (2 * sigma))),
        "domains_sufficient_cantelli": sufficient,
        "fractional_noise_for_95_known_calibration": float(
            np.linalg.norm(diff) / (2 * ndtri(0.95) * peak)
        ),
    }, filt


def detectors(w, y, probs, widths=NOMINAL):
    g, lorentz = widths
    p0 = sampled(w, y, g, lorentz)
    h = 0.01
    shift = (sampled(w, y, g, lorentz, h) - sampled(w, y, g, lorentz, -h)) / (2 * h)
    width = (sampled(w, y, g, lorentz + h) - sampled(w, y, g, lorentz - h)) / (2 * h)
    mismatch = {}
    for move in (-3.5, -0.5, 0.5, 3.5):
        mismatch[f"shift_{move:g}"] = sampled(w, y, g, lorentz, move)
    for width_factor in (0.95, 1.05):
        mismatch[f"width_factor_{width_factor:g}"] = sampled(w, y, g, lorentz * width_factor)
    out = {}
    for j, letter in enumerate(CASES):
        out[letter] = {}
        for key, (p, q) in zip(scenarios(), probs[j], strict=True):
            rec, filt = projected_detector(p, q, p0, shift, width)
            sigma = 0.005 * np.max((p + q) @ p0 / 2)
            rec["held_filter_mean_accuracy"] = {
                name: float(
                    (ndtr(p @ (data @ filt) / sigma) + ndtr(-q @ (data @ filt) / sigma)) / 2
                )
                for name, data in mismatch.items()
            }
            out[letter][key] = rec
    return out


def line_metrics(w, y, probs, widths):
    out = {}
    for g, lorentz in widths:
        step = 0.1
        curves = profiles(w, y, g, lorentz, step)
        checks = sampled(w, y, g, lorentz)
        max_err = abs(curves[:, 12000:15001:10] - checks).max()
        mass = np.trapezoid(curves, dx=step, axis=1)
        metric = contrast(curves, probs, step)
        direct_step = 0.05
        alt = profiles(w, y, g, lorentz, direct_step)
        drift = float(np.max(abs(contrast(alt, probs, direct_step) - metric)))
        require(drift < 5e-5 and np.max(abs(mass - 1)) < 0.02, "spectral quadrature")
        pair_data = {
            letter: {label: float(row) for label, row in zip(scenarios(), metric[j], strict=True)}
            for j, letter in enumerate(CASES)
        }
        out[f"G{g:g}_L{lorentz:g}"] = {
            "TV": pair_data,
            "max_missing_mass": float(np.max(abs(mass - 1))),
            "max_point_error_vs_direct": float(max_err),
            "max_TV_change_half_step": drift,
        }
    return out


def shell_polynomials():
    """For each symmetry class, integer differences of swap-shell multiplicities."""
    reps, labels = partition()

    def shells(code):
        j = exchanges(code)[0]
        k = np.bincount(labels * 9 + j, minlength=len(reps) * 9).reshape(-1, 9)
        require(np.array_equal(k, k[:, ::-1]), "complement symmetry")
        return k

    out = {}
    for case, (a, b, _) in CASES.items():
        delta = shells(a) - shells(b)
        # Coefficients in u=1-z, evaluated with exact small integer sums.
        transform = np.array(
            [[(-1) ** power * math.comb(j, power) for power in range(9)] for j in range(9)]
        )
        basis = delta @ transform
        require(not basis[:, :4].any() and basis[:, 4].any(), "quartic suppression")
        witness = int(np.argmax(abs(basis[:, 4])))
        out[case] = {
            "orbits_with_nonzero_fourth": int(np.count_nonzero(basis[:, 4])),
            "fourth_L1": int(abs(basis[:, 4]).sum()),
            "witness_mask": int(reps[witness]),
            "witness_shell_delta": delta[witness].tolist(),
            "witness_in_one_minus_z": basis[witness].tolist(),
        }
    return out


def response_factor(n, degree):
    """Integer numerator coefficients of the fixed-composition attenuation."""
    from fractions import Fraction

    require(0 <= degree <= n, "degree outside slice")
    direct = []
    for k in range(n + 1):

        def term(r, k=k):
            top = math.comb(n - k, r) * math.comb(k, degree - r)
            bottom = math.comb(n, r) * math.comb(n, degree - r)
            return Fraction(top, bottom) * math.comb(degree, r) * (-1) ** (degree - r)

        value = math.comb(n, k) ** 2 * sum(term(r) for r in range(degree + 1))
        require(value.denominator == 1, "shell numerator")
        direct.append(int(value))
    factored = [
        sum(
            (-1) ** i * math.comb(degree, i) * math.comb(n - degree, k - i) ** 2
            for i in range(min(k, degree) + 1)
        )
        for k in range(n + 1)
    ]
    require(factored == direct, "shell polynomial")
    return factored


def attenuation():
    from information import fourth

    num = response_factor(8, 4)
    weights = np.array([math.comb(8, j) ** 2 for j in range(9)])
    feature = np.array([fourth(c) for c in partition()[0]])
    for a, b, _ in CASES.values():

        def total(c):
            j = exchanges(c)[0]
            return np.bincount(j, weights=feature[partition()[1]])

        diff = total(a) - total(b)
        require(
            np.array_equal(diff, (fourth(a) - fourth(b)) * np.array(num)),
            "motif identity",
        )
    return {
        "orbit_law": shell_polynomials(),
        "fourth_shell_numerators": num,
        "fourth_shell_denominators": weights.tolist(),
        "maxent": [
            {
                "mismatch": p,
                "z": float(coefficients(p)[1] / coefficients(p)[0]),
                "retention": float(num @ coefficients(p)),
            }
            for p in RATES
        ],
    }


def variable_composition():
    """Independent B-site flips as a stress test. The global enrichment is fixed only in expectation."""
    from catalogue import orbits

    reps = orbits()
    labels = np.full(65536, -1, dtype=int)
    for i, c in enumerate(reps):
        orbit = mask(c)[ops(4)] @ (1 << np.arange(16))
        require((labels[orbit] < 0).all(), "overlapping orbits")
        labels[orbit] = i
    require(len(reps) == 845 and labels.min() == 0, "incomplete partition")
    counts = np.array([int(c).bit_count() for c in reps])

    def rows(c):
        j = np.array([(int(c) ^ v).bit_count() for v in range(65536)])
        census = np.bincount(labels * 17 + j, minlength=len(reps) * 17).reshape(len(reps), 17)
        d = np.arange(17)
        weights = np.array([census @ ((p**d) * ((1 - p) ** (16 - d))) for p in RATES])
        require(
            abs(weights.sum(axis=1) - 1).max() < 1e-12 and abs(weights @ counts - 8).max() < 1e-12,
            "weight sum",
        )
        return weights

    probs = np.array([[rows(a), rows(b)] for a, b, _ in CASES.values()])
    # Before normalizing each ensemble, weight every mask by its full oscillator strength.
    # Factors shared by all masks, including charge squared, cancel.
    strength = np.array([(1 / masses(c)).sum() for c in reps])
    weights = probs * strength
    weights = weights / weights.sum(axis=-1, keepdims=True)
    k, _ = average_stiffness("fine")
    z = np.subtract(*charges("fine")) / 2
    w, y = map(np.array, zip(*(oscillator(k, masses(c), z) for c in reps), strict=True))
    contrasts = np.zeros((len(CASES), len(RATES), 20001))
    for i in range(0, len(reps), 64):
        chunk = slice(i, i + 64)
        curves = profiles(w[chunk], y[chunk], *NOMINAL)
        contrasts += (weights[:, 0, :, chunk] - weights[:, 1, :, chunk]) @ curves
    tv = 0.5 * np.trapezoid(abs(contrasts), dx=0.1, axis=-1)
    out = {}
    for j, (letter, (_, _, rank)) in enumerate(CASES.items()):
        gap = (probs[j, 0] - probs[j, 1]) @ w[:, rank - 1]
        out[letter] = {
            "signed_mean_gap_cm": (gap * np.sign(gap[0])).tolist(),
            "TV": tv[j].tolist(),
            "single_orbit_ceiling": (
                0.5 + 0.25 * abs(probs[j, 0] - probs[j, 1]).sum(axis=1)
            ).tolist(),
        }
    return {"mismatch": list(RATES), "results": out}


def run():
    probs = priors()
    out = {
        "attenuation": attenuation(),
        "independent_flips": variable_composition(),
        "scenarios": scenarios(),
        "mirror_64_Ry": mirror(),
    }
    for name in ("fine", "pbe", "strain"):
        w, y, diagnostics = sticks(name)
        rec = {
            "drift": diagnostics,
            "ranks": ranks(w, probs),
            "profiles": line_metrics(w, y, probs, WIDTHS if name == "fine" else (NOMINAL,)),
        }
        if name == "fine":
            rec["detectors"] = detectors(w, y, probs)
            rec["supported_sheet_detector"] = detectors(w, y, probs, (2, 21))
        out[name] = rec
    return out


def compare(actual, expected):
    if isinstance(expected, dict):
        require(expected.keys() == actual.keys(), "keys differ")
        for key in expected:
            compare(actual[key], expected[key])
    elif isinstance(expected, list):
        for x, y in zip(actual, expected, strict=True):
            compare(x, y)
    elif isinstance(expected, float):
        require(
            math.isclose(actual, expected, abs_tol=1e-8, rel_tol=1e-7),
            "numerical drift",
        )
    else:
        require(actual == expected, "decision mismatch")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check", action="store_true", help="recompute and compare every saved value"
    )
    args = parser.parse_args()
    results = run()
    if args.check:
        compare(results, json.loads((HERE / "spectral.json").read_text()))
        print("Spectral replay passed")
    else:
        print(json.dumps(results, indent=2, allow_nan=False))
