"""Exact two-row partner identity. Run with standard Python 3.10+.

All denominators are cleared. Each stored pair (a, b) means a + bλ,
where λ = (1 + √17)/2 satisfies λ² = λ + 4. See identity.md.
"""

import json
from dataclasses import dataclass
from itertools import permutations, product
from math import prod


@dataclass(frozen=True)
class Z:
    """An element of Z[λ]. Only integer coefficients are accepted."""

    a: int
    b: int = 0

    def __post_init__(self):
        if not isinstance(self.a, int) or not isinstance(self.b, int):
            raise TypeError("Nonintegral coefficient")

    def __add__(self, other):
        if isinstance(other, int):
            return Z(self.a + other, self.b)
        return Z(self.a + other.a, self.b + other.b)

    __radd__ = __add__

    def __neg__(self):
        return Z(-self.a, -self.b)

    def __sub__(self, other):
        return self + (-other)

    def __rsub__(self, other):
        return -self + other

    def __mul__(self, other):
        if isinstance(other, int):
            return Z(self.a * other, self.b * other)
        a, b, c, d = self.a, self.b, other.a, other.b
        return Z(a * c + 4 * b * d, a * d + b * c + b * d)

    __rmul__ = __mul__

    def positive(self):
        # Twice the element equals x + y*sqrt(17). Square only opposite signs.
        x, y = 2 * self.a + self.b, self.b
        if y == 0:
            return x > 0
        if y > 0:
            return x >= 0 or 17 * y * y > x * x
        return x > 0 and x * x > 17 * y * y


ZERO, LAM = Z(0), Z(0, 1)
D = LAM * LAM + 4
ORB = list(product(range(2), repeat=3))  # column, row, spin
IDX = range(8)
PAIRS = list(product(IDX, repeat=2))
H = [[-int(i ^ j == 4) for j in IDX] for i in IDX]
# K = λI − 2h equals twice the column matrix C tensored with the channel identity.
K = [[LAM * int(i == j) - 2 * H[i][j] for j in IDX] for i in IDX]


def require(condition, reason):
    if not condition:
        raise ArithmeticError(reason)


def repulsion(u):
    """Construct W as in TwoRows.W, including its diagonal."""
    return [[(1 if r == s else u) if c == d else 0 for d, s, _ in ORB] for c, r, _ in ORB]


def shifted_pair(w, hop_sign=1):
    """Matrix of hψ + ψh + λψ − W ⊙ ψ."""
    pair = [[ZERO] * 64 for _ in PAIRS]
    for x, (i, j) in enumerate(PAIRS):
        pair[x][x] = LAM - w[i][j]
        for k in IDX:
            pair[x][8 * k + j] += hop_sign * H[i][k]
            pair[x][8 * i + k] += hop_sign * H[k][j]
    return pair


def determinant(pair, indices):
    """Leibniz expansion for one three- or four-dimensional principal minor."""
    total = ZERO
    for perm in permutations(indices):
        swaps = sum(a > b for i, a in enumerate(perm) for b in perm[i + 1 :])
        total += (-1) ** swaps * prod(pair[i][j] for i, j in zip(indices, perm, strict=True))
    return total


class GramMismatch(ArithmeticError):
    """Direct pair and factorization disagree."""


def check_factorization(pair, u):
    """Assemble the Gram matrix in channel order, then compare all entries."""
    gram = [[ZERO] * 64 for _ in PAIRS]
    nullity = 0
    # Channel indices 0..3 label row and spin. Each block has columns 00, 01, 10, 11.
    for a, b in product(range(4), repeat=2):
        block = [8 * (4 * i + a) + 4 * j + b for i, j in product(range(2), repeat=2)]
        w = Z(1 if a // 2 == b // 2 else u)
        # In 8(P−tI), the first term becomes λ|2(ψ01+ψ10) − (λ−1)(ψ00+ψ11)|².
        terms = [
            (LAM, [1 - LAM, 2, 2, 1 - LAM]),
            (4 * (1 - w), [1, 0, 0, 1]),
            (4 * (LAM - w), [1, 0, 0, -1]),
            (4 * LAM, [0, 1, -1, 0]),
        ]
        for weight, form in terms:
            require(weight == ZERO or weight.positive(), "Negative Gram weight")
            for i, x in zip(block, form, strict=True):
                for j, y in zip(block, form, strict=True):
                    gram[i][j] += weight * x * y
        require(determinant(pair, block[:3]).positive(), "Missing rank-three minor")
        det = determinant(pair, block)
        require(det == ZERO or det.positive(), "Negative block determinant")
        nullity += int(det == ZERO)
    for i, j in product(range(64), repeat=2):
        if gram[i][j] != 8 * pair[i][j]:
            raise GramMismatch(f"u={u}, entry {(i, j)}")
    return nullity


def check_density(flip):
    """Return the numerator of s, its square, and d, with s scaled by sqrt(3/(8d))."""
    # F = I or (8I + X)/sqrt(65). X flips the spin bit (1) or the row bit (2).
    if flip == 0:
        root, d, largest = K, D, 1
    else:
        require(flip in (1, 2), "Invalid channel flip")
        root = [[8 * K[i][j] + K[i][j ^ flip] for j in IDX] for i in IDX]
        d, largest = 65 * D, 9
    # h is a symmetric involution. In the mixed cases, 8I+X has eigenvalues 7 and 9.
    require((LAM - 2).positive() and d.positive(), "Nonpositive root or denominator")
    for i, j in PAIRS:
        require(H[i][j] == H[j][i], "Asymmetric hopping")
        require(sum(H[i][k] * H[k][j] for k in IDX) == int(i == j), "h^2 differs from I")
        require(root[i][j] == root[j][i], "Asymmetric root")
    square = [[sum(root[i][k] * root[k][j] for k in IDX) for j in IDX] for i in IDX]
    require(all(square[i][i] == d for i in IDX), "Diagonal density differs from 3/8")
    require(3 * sum(square[i][i] for i in IDX) == 3 * 8 * d, "Wrong trace")
    limit = 6 if flip == 0 else 8  # 3/4 for the equal-channel witness, 1 for the other two
    upper = largest * (LAM + 2)
    require((limit * d - 3 * upper * upper).positive(), "Occupation bound exceeded")
    return root, square, d


def check_witness(w, u, flip, eight_l):
    """Evaluate 16*d*M directly. Spin mixing costs zero, row mixing costs 24λ²(1-u)."""
    root, square, d = check_density(flip)
    hopping = sum(H[i][j] * square[j][i] for i, j in PAIRS)
    direct = sum(w[i][j] for i, j in PAIRS)
    exchange = sum(w[i][j] * root[i][j] * root[i][j] for i, j in PAIRS)
    require(direct % 8 == 0, "Direct contribution has an unexpected denominator")
    energy = 6 * hopping + 9 * (direct // 8) * d - 3 * exchange
    excess = 24 * LAM * LAM * (1 - u) if flip == 2 else ZERO
    require(energy - 2 * d * eight_l == excess, "Incorrect witness energy")


def endpoint(u):
    w = repulsion(u)
    # W(0) and W(1) are Gram matrices of site and column indicators respectively.
    labels = [i // (2 if u == 0 else 4) for i in IDX]
    require(all(w[i][j] == int(labels[i] == labels[j]) for i, j in PAIRS), "W factor")
    require(all(sum(row) == 2 * (1 + u) for row in w), "Wrong Hartree potential")
    pair = shifted_pair(w)
    nullity = check_factorization(pair, u)
    for row in pair:
        value = sum(v * K[i][j] for v, (i, j) in zip(row, PAIRS, strict=True))
        require(value == ZERO, "K outside kernel")

    # 8 times the floor 3t/2 - r'Wr/2, with 2t = 3(1+u) - 2λ.
    direct = sum(w[i][j] for i, j in PAIRS)
    eight_l = 9 * (1 + u) - 12 * LAM
    floor = 6 * (3 * (1 + u) - 2 * LAM) - 9 * (direct // 16)
    require(direct % 16 == 0 and floor == eight_l, "Partner floor differs from L")
    for flip in (0, 1, 2):
        check_witness(w, u, flip, eight_l)

    # Controls use the same complete matrix comparison as the positive test.
    no_self = [[w[i][j] if i != j else 0 for j in IDX] for i in IDX]
    for bad in (shifted_pair(no_self), shifted_pair(w, hop_sign=-1)):
        try:
            check_factorization(bad, u)
        except GramMismatch:
            continue
        raise ArithmeticError("Corrupted pair matrix passed")
    return nullity, [eight_l.a, eight_l.b]


def check():
    outputs = [endpoint(u) for u in (0, 1)]
    nullities, energies = map(list, zip(*outputs, strict=True))
    require(nullities == [8, 16], "Unexpected endpoint nullities")
    # At u=2 a cross-row block has a strictly negative direction.
    block = [2, 6, 34, 38]
    vec = [LAM, 2, 2, LAM]
    pair = shifted_pair(repulsion(2))
    value = sum(
        vec[i] * pair[x][y] * vec[j] for i, x in enumerate(block) for j, y in enumerate(block)
    )
    require(value == -2 * LAM * LAM and (-value).positive(), "Failed exterior control")
    return {
        "passed": True,
        "basis": ["1", "(1+sqrt(17))/2"],
        "endpoint_u": [0, 1],
        "pair_nullity": nullities,
        "eight_times_minimum": energies,
        "gram_entries_checked": 2 * len(PAIRS) ** 2,
        "minimizers": {"identity": "0 <= u <= 1", "spin_mix": "0 <= u <= 1", "row_mix": "only u=1"},
        "controls": ["exchange diagonal removed", "hopping reversed", "negative direction at u=2"],
    }


if __name__ == "__main__":
    print(json.dumps(check(), indent=2))
