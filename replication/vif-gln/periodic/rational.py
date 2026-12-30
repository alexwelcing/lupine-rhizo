"""Reference implementation of the loop and zero-loop edge congruences with rational entries.

The gate here covers rationalized matrices. It is independent of LAPACK's factorization.
See Gökmen, lean/VifGeneral/Algorithm.lean, and Sinanoğlu's VIF.
"""

from fractions import Fraction as Q


def exact(matrix):
    matrix = [list(map(Q, row)) for row in matrix]
    below = above = 0
    while matrix:
        n = len(matrix)
        assert all(matrix[j][i] == matrix[i][j] for i in range(n) for j in range(i))
        i = max(range(n), key=lambda k: abs(matrix[k][k]))
        d = matrix[i][i]
        if d:
            ids = [k for k in range(n) if k != i]
            reduced = [[matrix[j][k] - matrix[j][i] * matrix[i][k] / d for k in ids] for j in ids]
            below += int(d < 0)
            above += int(d > 0)
        else:
            edge = next(((j, k) for j in range(n) for k in range(j) if matrix[j][k]), None)
            if edge is None:
                break
            i, j = edge
            ids = [k for k in range(n) if k != i and k != j]
            reduced = [
                [
                    matrix[r][c]
                    - (matrix[r][i] * matrix[j][c] + matrix[r][j] * matrix[i][c]) / matrix[i][j]
                    for c in ids
                ]
                for r in ids
            ]
            below += 1
            above += 1
        matrix = reduced
    return (below, len(matrix), above)


def check_rounded(b):
    """Enclose rounding to 2^-32 by the maximum absolute row sum."""
    scale = 2**32
    matrix = [[Q(round(Q(float(y)) * scale), scale) for y in row] for row in b]
    err = max(
        sum(abs(Q(float(b[j, k])) - matrix[j][k]) for k in range(len(matrix)))
        for j in range(len(matrix))
    )
    assert err <= Q(len(matrix), 2 * scale) < Q(1, 100000)
    counts = {}
    for shift in [-1, 0, 1]:
        tau = -Q(1, 400) + Q(shift, 100000)
        adjusted = [
            [x - tau if j == k else x for k, x in enumerate(row)] for j, row in enumerate(matrix)
        ]
        counts[str(tau)] = list(exact(adjusted))
    return counts
