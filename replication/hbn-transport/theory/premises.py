"""Check the finite mask hypotheses without scientific packages or simulation data."""

from itertools import combinations
from math import comb

PAIRS = ((507, 2034), (5100, 37230))
SUPPORT = (0, 1, 2, 4)
U = (1 << 16) - 1
FACTORS = (1, 12, -22, -36, 90, -36, -22, 12, 1)


def check(ok, msg):
    if not ok:
        raise ValueError(msg)


def operation(site, shift, turn, mirror):
    x, y = divmod(site, 4)
    a, b = divmod(shift, 4)
    for _ in range(turn):
        x, y = -y, x - y
    if mirror:
        x = y - x
    return 4 * ((x + a) % 4) + (y + b) % 4


def transformed(code):
    rows = []
    for shift in range(16):
        for turn in range(3):
            for mirror in [False, True]:
                ix = [operation(i, shift, turn, mirror) for i in range(16)]
                check(sorted(ix) == list(range(16)), "site mapping")
                row = sum(((code >> j) & 1) << i for i, j in enumerate(ix))
                check(row.bit_count() == 8, "unbalanced reference")
                rows.append(row)
    return rows


def subsets(indices, degree):
    for subset in combinations(indices, degree):
        yield sum(1 << i for i in subset)


def motif(code, rows):
    return sum((code & x) == code for x in rows)


def shells(rows):
    support = sum(1 << i for i in SUPPORT)
    rest = sorted(set(range(16)) - set(SUPPORT))
    completions = list(subsets(rest, 4))
    out = [0] * 9
    for row in rows:
        left = (row & support).bit_count()
        check((row & ~support).bit_count() == 4 + 4 - left, "outside heavy")
        check((~row & ~support & U).bit_count() == 4 + left, "outside light")
        for extra in completions:
            out[((extra | support) & ~row).bit_count()] += 1
    check(sum(out) == 96 * comb(12, 4), "completion total")
    return out


def run():
    support = sum(1 << i for i in SUPPORT)
    for a, b in PAIRS:
        p, q = transformed(a), transformed(b)
        tested = 0
        for d in range(4):
            for sub in subsets(range(16), d):
                check(motif(sub, p) == motif(sub, q), "lower motif mismatch")
                tested += 1
        diff = motif(support, p) - motif(support, q)
        check(diff != 0, "no contrast")
        delta = [i - j for i, j in zip(shells(p), shells(q), strict=True)]
        check(delta == [diff * k for k in FACTORS], "shell identity")
        print(a, b, "matched subsets", tested, "contrast", diff, "shell differences", delta)


if __name__ == "__main__":
    run()
