"""Check the fixed-charge phase correction against every saved Ewald column."""

from pathlib import Path
import json
import argparse
import numpy as np
from tail import transfer
from split import SIDE, frame, real_coded, reciprocal, scalar_check, plan, need, cost


def peak(value):
    need(np.isfinite(value).all(), "Nonfinite input")
    return float(np.max(np.abs(value)))


def audit(path, local_path):
    with np.load(path, allow_pickle=False) as z:
        h = z["reference"]
        f = z["mixed"]
        i, j = map(int, z["pair"])
    x, q = frame()
    need(h.shape == (648, 648) and f.shape == (4, 216, 3) and q.sum() == 0, "Shape or charge")
    one, route = plan(x)
    need([i, j] == [s for s, c in route[0][1][:2]] and not one[i, j], "Wrong probes")
    real = real_coded(x, q)
    mask = one.repeat(3, 0).repeat(3, 1)
    need(peak(real[~mask]) == 0, "Pair locality")
    errors = {}
    for radius in (4, 8, 12, 15, 16):
        reciprocal_part = reciprocal(x, q, radius)
        errors[str(radius)] = peak(real + reciprocal_part - h)
        if radius == 15:
            primary = reciprocal_part
    explicit = max(
        peak(primary[:, 3 * a + d] - scalar_check(x, q, a, d))
        for a, d in [(0, 0), (79, 2), (215, 1)]
    )
    translated = x + np.array([8.5, 2.25, -0.3])
    other = translated % SIDE
    invariance = peak(real_coded(other, q) + reciprocal(other, q, 15) - real - primary)
    opposite = peak(real - primary - h)
    mixed = peak(f[3] - f[1] - f[2] + f[0])
    missed = peak(h[~mask])
    eligible = bool(
        errors["15"] <= 1e-6
        and missed > 1e-4
        and opposite > 1e-6
        and explicit <= 1e-8
        and invariance <= 1e-8
    )
    with np.load(local_path, allow_pickle=False) as z:
        short = z["reference"]
        need(np.array_equal(z["pair"], [i, j]) and z["mixed"].shape == f.shape, "Local probe shape")
        a, b, c, d = z["mixed"]
        need(peak(d - b - c + a) < 1e-10 and peak((b - a)[~one[i]]) < 1e-10, "Mixed local control")
    need(short.shape == h.shape and peak(short[~mask]) < 1e-9, "Invalid real-space reference")
    match = real_coded(x, q, True)
    followup = dict(
        short_max=peak(match - short),
        reciprocal_max=peak(primary - (h - short)),
        total_max=peak(match + primary - h),
    )
    need(
        explicit < 1e-8 and invariance < 1e-8 and opposite > 1e-6 and missed > 1e-4,
        "Phase controls",
    )
    need(mixed < 1e-8 and peak((f[1] - f[0])[~one[i]]) > 1e-6, "Mixed probe control")
    other_case = transfer(path.parent)
    # Loose regression checks for the archived observations, independent of
    # the predeclared decisions. Fresh data may legitimately miss a gate.
    if path.resolve() == Path(__file__).with_name("reference.npz").resolve():
        need(max(followup.values()) <= 1e-8 and 2.2e-6 < errors["15"] < 2.4e-6, "Kernel replay")
        need(other_case["transfer_met"] and other_case["coarse"] > 1e-6, "Transfer replay")
    return dict(
        passed=True,
        transfer=other_case,
        phase_test_met=eligible,
        engine_match_met=bool(max(followup.values()) <= 1e-8),
        followup=followup,
        erfc_short_max=peak(real - short),
        max_abs_by_radius=errors,
        omitted_max=missed,
        max_error_real_only=peak(real - h),
        wrong_sign_max=opposite,
        complex_force_max=explicit,
        translation_rewrap_max=invariance,
        pair=[i, j],
        mixed_ev_per_angstrom=mixed,
        probe_outside_support_ev_per_angstrom=peak((f[1] - f[0])[~one[i]]),
        reference_column_calls=2 * x.size,
        extra_probe_calls_per_archive=4,
        real_space_calls=cost(route),
        entries=int(h.size),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "archive", nargs="?", type=Path, default=Path(__file__).with_name("reference.npz")
    )
    parser.add_argument(
        "local", nargs="?", type=Path, default=Path(__file__).with_name("local.npz")
    )
    args = parser.parse_args()
    print(json.dumps(audit(args.archive, args.local), indent=2, allow_nan=False))
