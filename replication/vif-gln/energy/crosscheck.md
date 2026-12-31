# A positive determinant can hide four levels

**Can we detect the loss of a lower bound without reducing the Hamiltonian?** Yes, for this finite model and the [attained Müller minimum](transition.md#2-exact-müller-value). Build the 56-state Hamiltonian directly. Count its energy levels strictly below that minimum, including repeated levels. Even one lower state rules out using the estimate as an energy floor.

Run `python -B crosscheck.py` from this folder. It needs only the Python standard library. The [implementation](crosscheck.py) is independent of the reduced matrix, eigensolver and stored examples.

| Repulsion u | Levels below L(u) | Sign of det(H − LI) | Is L(u) below the ground energy? |
|---|---:|:---:|---|
| 0 | 0 | + | Yes |
| 0.808240087239 | 0 | + | Yes |
| 0.808240087240 | 4 | + | No |
| 1 | 4 | + | No |

The determinant multiplies all shifted energies together. Four negative factors contribute a positive sign. A test that reads only the final sign gives the same answer on both sides of the transition. **Inertia retains the count.** This distinction matters when symmetry permits repeated levels. The smaller determinant test in [the original argument](transition.md#4-a-single-inertia-transition) uses additional information about its leading minors and the symmetry reduction.

## Why four inputs tell us more than a dense grid

Let $A(u)=H(u)-L(u)I$ with $L(u)=(3+9u-6\sqrt{17})/8$ in hopping units. Both terms are affine in $u$. At zero the calculation gives $A(0)$ strictly positive definite. Set $S=A(0)^{-1/2}$. Then

$$
S A(u) S = I + u B, \qquad B=S[A(1)-A(0)]S.
$$

By Sylvester's law of inertia, the transformation preserves the counts of negative, zero and positive eigenvalues. On the right the levels are straight lines $1+u\beta_i$, where the $\beta_i$ are eigenvalues of the fixed symmetric matrix $B$. These lines describe the transformed matrix. The physical energy levels can be curved.

Every line starts at 1. For increasing $u$ in $[0,1]$ a line can cross zero only downwards. Thus the negative count remains zero through the left interior input and equals four from the right interior input through 1. The **first** crossing lies strictly between the two interior inputs. It is the unique value where $L=E_0$, because a lower state persists thereafter. The four counts alone do not distinguish simultaneous crossings from closely spaced crossings inside the bracket.

## How to challenge the count

1. **Change the basis.** Use eight orbital bits in spin, column, row order, with row varying fastest. Enumerate all masks with three occupied bits. An occupied pair on one site costs 1. A pair on different rows of the same column costs u. For each allowed hop from orbital p to p + 2 or back, the intervening orbital p + 1 reverses the hopping sign when occupied. Across the matrix the check finds 40 positive and 80 negative directed hops.
2. **Bracket the threshold.** The code checks by squaring that $4.123105625617660549 < \sqrt{17} < 4.123105625617660550$. Substitute the upper radical into L for the lower shift and the lower radical for the upper shift. Expand each side by $10^{-14}$ hopping units. At each input both shifts give the same count and neither shifted matrix is singular. Consequently the distance from L to every level exceeds this guard.
3. **Count with integers.** Multiply each shifted matrix by a positive denominator. Fraction-free Bareiss elimination gives successive leading principal determinants $D_k$, starting with $D_0=1$. When all are nonzero, the corresponding symmetric pivots are $D_k/D_{k-1}$. Count sign changes in the sequence. The script stops on a zero minor or a non-exact division.
4. **Try to break the decision.** Widen the left guard to $10^{-13}$ hopping units. The counts now differ, 0 and 4. Report the wider test as unresolved. The JSON field `wide_left_counts` records this control. The guard concerns energy precision at fixed u, independent of uncertainty in u itself.

### Check a second implementation entry by entry

Run `python -B verify.py` for the combined replay. Its `check_basis` function changes from the column-first orbital order in [the dense calculation](transition.py) to the spin-first order above. Sorting each occupied triple introduces a minus sign for an odd permutation. With these signs the matrices agree entry by entry at u = 0 and 1. Since every entry is affine, this checks the basis change throughout the interval. Dropping the signs breaks the comparison at both inputs.

For a third representation, [compare the transformed integer tables directly to Lean](vif/README.md#independent-check-of-the-orbital-signs). Here the channels are adjacent pairs in the orbital order. The kernel compares all 56 diagonal costs, their repulsion coefficients and all hopping entries.

## What still needs review

The integer test verifies finite matrix counts at these inputs. The extension across the interval uses the written affine argument above. Both routes share the physical Hamiltonian and the formula for L. Review the [density domain and equality construction](transition.md#1-fix-the-physical-and-variational-domains) independently. The [full ordering proof](vif/Fock.lean) uses a positive guide and a trial wave. It does not formalize Bareiss elimination or the count of four. A new material, Hamiltonian or density domain needs its own analysis.
