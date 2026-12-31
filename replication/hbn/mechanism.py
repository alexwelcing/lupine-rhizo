"""Why the bispectrum loses phase and how the fourth trace can recover order."""

from itertools import combinations

import numpy as np
from information import TWINS, bins
from lattice import freq, mask, masses, perm, require, save
from moments import COMMON, SCALE, SHIFTS, integer_model, triple

INVERT = (2 * perm(4, -np.eye(2, dtype=int))[:, None] + np.arange(2)).ravel()


def anti(c):
    x = mask(c)
    return np.where((x[SHIFTS] + x == 1).all(1))[0].tolist()


def fourier(c):
    s = 2 * mask(c) - 1
    z = np.fft.fft2(s.reshape(4, 4))
    # The characters here take values in {±1,±i}. All products are exact
    # small Gaussian integers, including those with repeated arguments.
    require(np.array_equal(z, z.round()), "character arithmetic")
    z = z.ravel()
    signs = 2 * mask(c)[SHIFTS] - 1
    require(not ((signs * s) @ signs.T).any(), "centered three-site sum")
    sums = SHIFTS
    bi = z[:, None] * z[None, :] * z[sums].conj()
    require(not bi.any(), "nonzero centered bispectrum")
    tri = z[:, None, None] * z[None, :, None] * z[None, None, :] * z[sums[sums]].conj()
    return abs(z.real) ** 2 + abs(z.imag) ** 2, tri


def phase(c, d):
    power, one = fourier(c)
    two, other = fourier(d)
    require(np.array_equal(power, two) and np.array_equal(triple(c), triple(d)), "input mismatch")
    idx = tuple(int(v) for v in np.unravel_index(abs(one - other).argmax(), one.shape))
    require(one[idx] != other[idx], "missing phase witness")
    return {
        "sites": [list(divmod(i, 4)) for i in anti(c)],
        "fourier_support": np.flatnonzero(power).tolist(),
        "wavevectors": [list(divmod(i, 4)) for i in idx],
        "four_point_transform_re_im": [[int(x.real), int(x.imag)] for x in [one[idx], other[idx]]],
    }


def powers(z, c):
    a = z.astype(object) * (COMMON // masses(c).astype(object))[:, None]
    b = a @ a
    h = mask(c).repeat(2).astype(object)[:, None] * z[:32, :32].astype(object)
    h2 = h @ h
    return [
        int(np.trace(a)),
        int(np.trace(b)),
        int((a * b.T).sum()),
        int((b * b.T).sum()),
        int(((a @ b) * b.T).sum()),
    ], int((h2 * h2.T).sum())


def difference(z, c, d):
    x, x4 = powers(z, c)
    y, y4 = powers(z, d)
    diff = [i - j for i, j in zip(x, y, strict=True)]
    # With lower-order correlations matched, the only surviving fourth-order
    # contribution goes around four B sites with four heavy-mask factors.
    from lattice import B10, B11

    require(
        x[:3] == y[:3] and diff[3] == (COMMON // B11 - COMMON // B10) ** 4 * (x4 - y4),
        "walk identity",
    )
    return {
        "first_unequal": next((i + 1 for i, v in enumerate(diff) if v), None),
        "quartic_masked_B_trace_delta": str(x4 - y4),
        "quartic_relative": diff[3] / x[3],
        "quintic_relative": diff[4] / x[4],
    }


def ablation(model):
    z, _ = integer_model(model)
    v = z.copy()
    v[:32, :32] = z[:32, :32][INVERT[:, None], INVERT]
    both = z + v
    details = []
    for c, d in TWINS:
        ref = difference(z, c, d)
        changed = difference(both, c, d)
        require(changed["quartic_masked_B_trace_delta"] == "0", "B-block ablation")
        vals = [freq(both / (2 * SCALE), masses(code))[2:] for code in [c, d]]
        details.append(
            {
                "codes": [c, d],
                "original": ref,
                "averaged_B_block": changed,
                "remaining_max_cm": float(abs(vals[0] - vals[1]).max()),
            }
        )
    return details


def replay():
    reps, classes = bins()
    complement = [c for c in reps if anti(c)]
    pairs = [
        (a, b) for g in classes[1].values() for a, b in combinations(g, 2) if anti(a) and anti(b)
    ]
    require(len(pairs) == 2, "unexpected ambiguity")
    return {
        "half_orbits_with_complement_translation": len(complement),
        "pairs_matching_two": pairs,
        "phase": [phase(*p) for p in TWINS],
        "force_models": {m: ablation(m) for m in ["tersoff", "extep", "coarse", "pbe", "fine"]},
    }


if __name__ == "__main__":
    save("mechanism.json", replay())
