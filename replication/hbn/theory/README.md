# Which spectral moments can detect isotope order?

[Lean proof](Isotope.lean) · [Compiler axiom report](axioms.txt) · [Finite calculation](../moments.py)

The sums of the second and fourth powers of mode frequencies cannot distinguish two isotope patterns with the same composition and oriented circular pair counts when the common stiffness is translation invariant. This statement holds for every finite abelian translation group and every finite set of local channels. The next moment has a more selective dependence on three-point correlations.

## The claim checked by Lean

Write $G$ for the finite cell translations and $I$ for the local channels. Let $K$ be a matrix indexed by $G \times I$. Simultaneously translating the row and column sites by any $t\in G$ must leave its entries unchanged. Define

$$
D_x(u,v)_{(g,i),(h,j)}=(u_i+v_i x_g)K_{(g,i),(h,j)}.
$$

The proof works over any commutative integral domain of characteristic zero, including the integers. The masks $x,y$ need not be binary. Both must have the same sum and, for every displacement $d$, the same $\sum_g x_g x_{g+d}$. The theorem statements use ordinary matrix multiplication and trace.

| Theorem | Consequence |
|---|---|
| `moment_one` | The first traces agree. This part uses only equality of the sums. |
| `moment_two` | The traces of the matrix squares agree. |
| `moment_three` | The difference of the cubic traces is unchanged on setting every background weight $u_i$ to zero. Only the cubic mask term survives. |
| `moment_three_equal` | If the two masks also agree in $\sum_g x_g x_{g+d}x_{g+e}$ for every ordered pair of displacements $(d,e)$, then the cubic traces agree. |

Each trace expands into products along closed walks. Translate all vertices of each walk together. The force factors are constant along this translation orbit. The mass factors become products of affine functions of the translated mask. Expanding these products cancels the terms of degrees zero through two in the cubic difference. Reindexing the finite sums and cancelling the common group order proves the trace statements. The characteristic-zero assumption ensures that this factor is nonzero.

## Applying it to hBN

For the 4 × 4 monolayer, $G$ is the product of two cyclic groups of order four. The four channels are the two in-plane components on each of B and N. Take $x_g=1$ at a heavy B site and 0 elsewhere. Both B channels have $u_i=1/m_{10}$ and $v_i=1/m_{11}-1/m_{10}$. The N channels have $u_i=1/m_N$ and $v_i=0$. Multiplication by a common mass denominator and a stiffness scale preserves the identities. On setting $u=0$ every walk that visits nitrogen drops out of the cubic difference. The all-boron triangles can be regrouped by their two displacements, as in [the integer implementation](../moments.py). A difference in triangle counts need not yield a nonzero weighted difference.

For positive masses, $D_x=M^{-1}K$ is similar to $M^{-1/2}KM^{-1/2}$. With a real symmetric stiffness, the trace of its $r$th power gives the $r$th power sum of squared mode frequencies in consistent units. This physical interpretation and the regrouping of triangles are separate from the formal algebra. Lean does not inspect input files, certify the force law, or prove that actual masks have matching counts. The Python calculation checks these finite hypotheses for its rounded translation-invariant model. If matching requires a rotation or reflection, first transform into a common frame and separately verify that the operation preserves the model. The theorem makes no claim about isotope-dependent force constants, transport lifetimes, or equality of the full spectra.

This Rhizo proof uses Mathlib directly. The finite translation viewpoint complements the [character decomposition used with GLN](https://github.com/alexwelcing/lupine-rhizo/blob/f0a9f830f0cb154167348734af442201b6c6ea0e/replication/rotor-observables/GLN.md). The moment result is independent of the [Gökmen VIF path criterion](https://github.com/alexwelcing/lupine-rhizo/blob/f0a9f830f0cb154167348734af442201b6c6ea0e/replication/rotor-observables/theory/SINAN.md), which concerns changes in threshold counts.

## Independent replay

The source was checked twice with Lean 4.35.0 and [Mathlib revision 56a0058](https://github.com/leanprover-community/mathlib4/tree/56a005855ea17e0b0958f73ec801ae140b0a1679). Each queried theorem uses only `propext`, `Classical.choice` and `Quot.sound`. Run these commands here with a POSIX shell, Git and elan. The VIF checkout supplies the same pinned Lake environment as the molecular study. A new checkout requires network access and several GB of disk space. For an existing Lake project with this Mathlib revision, run only the last three commands from the project root with `study` set to the directory containing this proof and `work` set to an empty writable directory.

```sh
set -eu
study=$(pwd)
work=$(mktemp -d)
git clone --no-checkout https://github.com/SinanGokmen/vif-lean.git "$work/vif-lean"
git -C "$work/vif-lean" checkout --detach 7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd
cd "$work/vif-lean/lean"
lake exe cache get
test "$(git -C .lake/packages/mathlib rev-parse HEAD)" = 56a005855ea17e0b0958f73ec801ae140b0a1679
lake env lean -j1 "$study/Isotope.lean" > "$work/axioms.txt"
diff -u "$study/axioms.txt" "$work/axioms.txt"
```

A successful diff prints nothing.

## Why a particular three-point test fails

[Complement.lean](Complement.lean) proves two identities over any finite abelian translation group. A sign-flipping translation forces **all odd orders** of centered product sums to vanish. For the raw indicator, twice the third product sum is the sum over translations of the constant one minus the three singles plus the three pairs. The second identity applies even when some offsets coincide. These statements explain the ambiguity in [the aligned examples](../mechanism.json). The proofs do not rely on lattice dynamics.

## How Gökmen’s VIF results enter

[Sheet.lean](Sheet.lean) imports Sinan Gökmen’s actual module `VifGeneral.Rooms`. The argument compares the unrestricted shifted matrix to the product of its two symmetry blocks. The former admits a path avoiding zero when the endpoint counts agree and there is no endpoint nullity. The latter admits no such path when the block counts change. The two uses of `path_touches` force individual contacts on each qualifying continuous symmetric path. A separate intermediate value argument for ordered levels, with potentially different ranks, gives a degeneracy. See the [application and attribution](../SCIENCE.md).

After the first replay above, still in the pinned Lake project, run

```sh
lake env lean -j1 "$study/Complement.lean" > "$work/complement-axioms.txt"
diff -u "$study/complement-axioms.txt" "$work/complement-axioms.txt"
lake build VifGeneral.Rooms
lake env lean -j1 "$study/Sheet.lean" > "$work/sheet-axioms.txt"
diff -u "$study/sheet-axioms.txt" "$work/sheet-axioms.txt"
```

The [complement](complement-axioms.txt) and [sector](sheet-axioms.txt) reports record standard axioms. The sector theorems assume the indicated integer counts and symmetry hypotheses. Their numerical checks use separate code. The proofs establish neither a physical isotope interpolation nor an experimental effect.
