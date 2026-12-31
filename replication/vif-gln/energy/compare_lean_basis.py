"""Emit a Lean kernel test of the signed integer code in the channel-first basis.

Run from the package root as documented in vif/README.md. The generated
constants come from crosscheck.py and have no role in the ordering proof.
"""
from fractions import Fraction
from itertools import combinations
from pathlib import Path

from crosscheck import shifted


def change(state, masks):
    # From row, spin, column to spin, column, row. Each transposition
    # contributes -1 to the determinant expressed in the new basis.
    orbitals = [2 * (i % 4) + i // 4 for i in state]
    swaps = sum(a > b for a, b in combinations(orbitals, 2))
    return masks.index(sum(1 << i for i in orbitals)), (-1) ** swaps


def tables():
    masks = [m for m in range(256) if m.bit_count() == 3]
    states = sorted(combinations(range(8), 3), key=lambda t: t[::-1])
    perm, signs = zip(*(change(t, masks) for t in states))
    if sorted(perm) != list(range(56)):
        raise ArithmeticError("Not a bijection")
    matrices = []
    for u in (0, 1):
        h = shifted(Fraction(u), Fraction(0))
        unsigned = [[h[i][j] for j in perm] for i in perm]
        aligned = [
            [v * signs[i] * signs[j] for j, v in enumerate(row)]
            for i, row in enumerate(unsigned)
        ]
        differences = sum(x != y for a, b in zip(unsigned, aligned) for x, y in zip(a, b))
        if differences != 40:
            raise ArithmeticError("Unexpected response to dropping fermionic signs")
        matrices.append(aligned)
    left, right = matrices
    for i, j in combinations(range(56), 2):
        if left[i][j] != right[i][j] or left[i][j] not in (-1, 0):
            raise ArithmeticError("Unexpected hopping or repulsion dependence")
    return {
        "onsite": [row[i] for i, row in enumerate(left)],
        "across": [row[i] - left[i][i] for i, row in enumerate(right)],
        "adjacency": [sum(1 << j for j, v in enumerate(row) if v == -1) for row in left],
    }


if __name__ == "__main__":
    print((Path(__file__).parent / "vif/FockBasis.lean").read_text(encoding="utf-8"))
    print("namespace IndependentBasisCheck\nopen Rhizo.TwoRows.Fock")
    for name, values in tables().items():
        print(f"def {name} : State → ℕ := ![" + ",".join(map(str, values)) + "]")
    print("""
theorem coefficients : ∀ i : State, same i = onsite i ∧ facing i = across i := by
  decide +kernel
theorem hops : ∀ i j : State, edge i j ↔ (adjacency i).testBit j.val := by
  decide +kernel
#print axioms coefficients
#print axioms hops
end IndependentBasisCheck""")
