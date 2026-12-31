"""Offline, read-only tests of the two-row energy bounds and threshold."""

import argparse
import identity
import partner_check
import json
from collections import Counter
from fractions import Fraction as Q
from itertools import combinations
from pathlib import Path

import numpy as np
from bounds import (
    LEFT,
    RIGHT,
    ROOT_FLOOR,
    ROOT_SCALE,
    Interval,
    certify_ground,
    compare,
    ground,
    mueller,
    ordering,
    threshold_determinant,
)
from crosscheck import check as full_inertia, shifted
from transition import FACING, HOP, SAME, dense
from verify_two_rows import sharp_witness, witness


def require(condition, reason):
    if not condition:
        raise AssertionError(reason)


def examples():
    return {
        "model": "two-rows/three-electrons/v1",
        "units": "hopping magnitude",
        "ordering": "Müller minimum relative to the ground energy",
        "cases": {
            "on_site": compare(Q(0)),
            "below": compare(Q("0.800")),
            "left_endpoint": compare(LEFT),
            "straddling": compare(LEFT, RIGHT),
            "right_endpoint": compare(RIGHT),
            "coarse": compare(Q("0.809"), iterations=4),
            "refined": compare(Q("0.809")),
            "above_range": compare(Q("0.98"), Q(1)),
            "equal_repulsion": compare(Q(1)),
        },
        "trial_witness": witness(),
    }


def expect_error(kind, f, *args):
    try:
        f(*args)
    except kind:
        return
    raise AssertionError(f"{f.__name__} should reject {args!r}")


def check_controls(actual):
    cases = actual["cases"]
    expected = {
        "on_site": "below",
        "below": "below",
        "left_endpoint": "below",
        "straddling": "unresolved",
        "right_endpoint": "above",
        "coarse": "unresolved",
        "refined": "above",
        "above_range": "above",
        "equal_repulsion": "above",
    }
    require({k: v["ordering"] for k, v in cases.items()} == expected, "Wrong case decisions")
    for pair in [(-1, 0), (0, 1), (0, 0), (-1, 1)]:
        require(ordering(Interval(*map(Q, pair))) == "unresolved", "Contact must abstain")
    expect_error(TypeError, compare, 0.8)
    expect_error(ValueError, compare, Q(-1, 10))
    expect_error(ValueError, compare, Q(0), Q(101, 100))
    expect_error(ValueError, compare, RIGHT, LEFT)
    expect_error(ValueError, compare, Q(0), None, 0)

    # A plausible-looking interval moved one width past either end must fail.
    e = ground(LEFT)
    width = e.high - e.low
    expect_error(ArithmeticError, certify_ground, LEFT, Interval(e.high, e.high + width))
    expect_error(ArithmeticError, certify_ground, LEFT, Interval(e.low - width, e.low))

    # Closed form E0(1) = 1 − sqrt(7), checked without a floating-point root.
    e = ground(Q(1))
    require((1 - e.low) ** 2 > 7 >= (1 - e.high) ** 2, "Wrong u=1 energy")
    require(ROOT_FLOOR**2 < 17 * ROOT_SCALE**2 < (ROOT_FLOOR + 1) ** 2, "Bad √17")
    require(threshold_determinant(LEFT).low > 0, "Left determinant not positive")
    require(threshold_determinant(RIGHT).high < 0, "Right determinant not negative")


def check_basis():
    """Cross-check the signed change of orbitals for both affine coefficients."""
    masks = [m for m in range(256) if m.bit_count() == 3]
    change = np.zeros((56, 56), dtype=int)
    for i, state in enumerate(combinations(range(8), 3)):
        # Column, row, spin → spin, column, row. Sorting each determinant
        # in the new orbital order contributes the parity of that permutation.
        mapped = [4 * (p % 2) + p // 2 for p in state]
        swaps = sum(a > b for a, b in combinations(mapped, 2))
        target = masks.index(sum(1 << p for p in mapped))
        change[target, i] = (-1) ** swaps
    unsigned = abs(change)
    for u in (0, 1):
        original = HOP + np.diag(SAME + u * FACING)
        integer = original.astype(int)
        require(np.array_equal(original, integer), "Non-integer matrix at u=0 or 1")
        rebuilt = shifted(Q(u), Q(0))
        require(np.array_equal(change @ integer @ change.T, rebuilt), "Basis mismatch")
        require(
            not np.array_equal(unsigned @ integer @ unsigned.T, rebuilt),
            "Unsigned determinant permutation should fail",
        )


def check_grid():
    errors = Counter()
    decisions = Counter()
    for i in range(1001):
        u = Q(i, 1000)
        e = ground(u)
        m = mueller(u)
        delta = Interval(m.low - e.high, m.high - e.low)
        status = ordering(delta)
        decisions[status] += 1
        require(status == ("below" if u < LEFT else "above"), f"Wrong ordering at {u}")
        e0, e3, functional, minimum = dense(float(u))
        discrepancies = {
            "dense_vs_reduced": abs(e0 - e3),
            "attaining_density": abs(functional - minimum),
            "dense_vs_rational_midpoint": abs(e0 - float((e.low + e.high) / 2)),
            "functional_vs_rational_midpoint": abs(functional - float((m.low + m.high) / 2)),
        }
        for name, value in discrepancies.items():
            require(np.isfinite(value) and value < 2e-13, f"{name} at {u} differs by {value}")
            errors[name] = max(errors[name], value)
    return {"decisions": decisions, "max_absolute_errors": errors}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--examples", action="store_true", help="Print exact cases only")
    args = parser.parse_args()
    actual = examples()
    check_controls(actual)
    if args.examples:
        print(json.dumps(actual, ensure_ascii=False, indent=2))
        return
    archived = json.loads(Path(__file__).with_name("examples.json").read_text(encoding="utf-8"))
    require(actual == archived, "Saved energy cases differ from exact replay")
    check_basis()
    inertia = full_inertia()
    require(list(map(Q, inertia["u"])) == [0, LEFT, RIGHT, 1], "Inertia probes differ")
    print(
        json.dumps(
            {
                "grid": 1001,
                "integer_trial": sharp_witness(),
                "affine_identity": identity.check(),
                "partner_float": partner_check.check(),
                "threshold": [str(LEFT), str(RIGHT)],
                "full_inertia": inertia,
                **check_grid(),
            }
        )
    )


if __name__ == "__main__":
    main()
