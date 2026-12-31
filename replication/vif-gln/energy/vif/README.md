# An attained Müller minimum and a sharp two-row threshold

[Correspondence](../../README.md) · [Upstream theorem](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/TwoRows.lean#L99-L110) · [Audited declarations](AuditRhizo.lean) · [Run record](audit.json)

Sinan, we kept two features of your argument. The comparison ranges over every Hermitian root of mass three, and one trial state must work throughout the interval of violation. The explicit choice in [fixed_violation_hi](Fixed.lean) extends the sufficient interval from $[0.98,1]$ to $[0.808240087240,1]$. The state is independent of $u$. The construction at the exact contact works for every strictly larger $u$ through one.

The second result gives both directions. In hopping units let $E_0$ be the ground energy of the three-electron occupation matrix and let $L$ be the least Müller energy over all $0 \preceq \gamma \preceq I$ of trace three. In this finite model,

$$
c=\frac{1+\sqrt{17}}4,\qquad L(u)=\frac98(1+u)-3c,\qquad
0.808240087239 < u_\star < 0.808240087240.
$$

| Range | Ordering | Certificate |
|---|---|---|
| $0\le u < u_\star$ | $L < E_0$ | A positive comparison vector gives a uniform lower bound strictly above $L$ for every normalized state. |
| $u=u_\star$ | $L = E_0$ | An admissible density and a nonzero trial wave attain the same energy. |
| $u_\star < u\le1$ | $E_0 < L$ | A trial wave lies strictly below the energy of every physical density. |

The strict inequalities concern the exact real parameter. For an uncertain input that straddles the bracket, the [numerical interface](../bounds.py) still reports `unresolved`.

## Where to check the proof

All declarations below are in `Rhizo.TwoRows`. The source imports the pinned `VifGeneral.TwoRows` directly. We leave upstream unchanged.

| Result | What to inspect |
|---|---|
| [minimum](Minimum.lean) | An `IsLeast` statement for the actual `VIF.Partner.mueller` evaluated at `CFC.sqrt γ`. The definition `Physical` imposes positive semidefiniteness, the Pauli bound and trace three. No spin or row totals are fixed. |
| [partner_test](Minimum.lean) | Applies [the scalar identity](../PartnerFloor.lean) through [the complex block calculation](Pair.lean) for arbitrary pair waves. The constant potential gives exactly the spectral premise of [partner_floor](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/Partner.lean#L91-L100). The reference is $3/8$ and the penalty is zero. |
| [candidate_physical and density_attained](Minimum.lean) | The same density works across the interval. [Witness](Witness.lean) proves positivity of the root, positivity of the Pauli slack, the trace and the functional calculus square root identity. |
| [minimizer_iff](Equality.lean) | For any physical density, equality is equivalent to the [pair condition](Characterization.lean) on its positive root and the [charge condition](Repulsion.lean) on its diagonal. This also detects the extra freedom at $u=1$. |
| [pair_dimension](Dimensions.lean) | Counts independent complex amplitudes in the linear space of saturating pair waves. The dimension is eight below one and sixteen at one. Physical minimizers obey additional nonlinear constraints. |
| [threshold](Pencil.lean) | Reduces the radical at the endpoints, proves strict decrease by a finite difference, and uses continuity for existence. The sign equivalences imply uniqueness. |
| [ordering](Ordering.lean) and [fixed_violation](Fixed.lean) | Work directly with the eight assignments, normalization and Hamiltonian of Gökmen’s theorem. [Cube](Cube.lean) proves the comparison on all real state vectors. |
| [Fock.ordering](Fock.lean) | Extends the ordering to every complex vector on the full [occupation basis](FockBasis.lean). The proof checks increasing triples, coverage, injectivity, interaction counts and allowed hops. |

## Why this works

**The matrix equality.** The trace identity splits twice the energy into the unshifted partner expectation plus the direct density energy. Centering the latter on the uniform reference leaves two nonnegative remainders. Equality forces both to vanish. Each allowed channel block of the root is proportional to the matrix with diagonal $c$ and off-diagonal 1. Below unit repulsion cross-row blocks vanish and every site carries $3/4$. At unit repulsion cross-row blocks are allowed and only the column totals of $3/2$ remain. See [an equal-spectrum control](../identity.md#a-test-with-identical-occupations).

**The occupation comparison.** Order orbitals by $4\,\mathrm{row}+2\,\mathrm{spin}+\mathrm{column}$. Every legal hop goes to the adjacent orbital in this order. No occupied spectator lies between the two ends, so the hopping entry is $-1$. The formal matrix implements this rule. At energy $E$ put

$$
a=1+2u-E,\quad b=1-E,\quad d=u-1-E,\quad m=ab-1,\quad P=md-2(a+b)-4.
$$

For three distinct row-spin channels use the following positive amplitudes at $E=L(u)$.

| Configuration | Amplitude | Residual $[(H-EI)g]_i$ |
|---|---|---|
| All three columns agree | $2(b+1)$ | $0$ |
| Only the same-row pair agrees | $2(a+1)$ | $0$ |
| The same-row pair splits | $m$ | $P$ |

Each remaining state has two electrons in the same row-spin channel, in opposite columns. Give it amplitude one for the lower comparison. The residual is $-E$ or $d$, both positive here. Give it amplitude zero for the trial wave.

The reason a positive guide bounds arbitrary vectors is elementary. On each undirected edge the difference between the quadratic form and the diagonal comparison contributes

$$
(-H_{ij})g_i g_j\left|\frac{x_i}{g_i}-\frac{x_j}{g_j}\right|^2\ge0.
$$

The proof applies the real inequality separately to the real and imaginary parts. If $P>0$, continuity lets us raise $E$ slightly while retaining the comparison, giving strict separation. When $P=0$ the trial wave has zero residual. When $P<0$ its expectation is strictly below $L$. No assumption that the unknown ground state respects the class partition is required.

**Why one fixed state suffices.** Freeze the eight-state guide at contact. Its unnormalized excess $R(u)=x^*H(u)x-L(u)\|x\|^2$ is affine in $u$, positive at zero and zero at contact. It is therefore negative for every larger $u$ in the interval. Freezing at the upper rational endpoint instead gives a directly evaluable state. Its amplitudes still involve $\sqrt{17}$.

For a quick independent check with only integers, take the amplitudes $(20017,28514,30026)$ in the same three classes of one cube, zero elsewhere. The [direct sum](../verify_two_rows.py) gives

$$
E_{\rm trial}(u)=\frac{-15119379134+5208963860u}{6033699674}.
$$

Using $\sqrt{17}<4.1231056256176606$ gives $L-E_{\rm trial}>2.30\times10^{-13}$ at the upper endpoint. The margin increases thereafter. This separate rational witness is close enough to make precision consequential. The Lean proof uses the analytic guide.

## Reproduce

For just the independent integer witness, run `python -B ../verify_two_rows.py` from this directory. It uses standard Python.

For the complete Lean check, install Git, Python 3.12 and Lean 4.35.0 with Lake. These commands assume a POSIX shell and start in this directory. The first setup downloads Mathlib and its cache. The temporary checkout should have several gigabytes available. Reuse it for subsequent runs.

```sh
work=$(mktemp -d)
git clone https://github.com/SinanGokmen/vif-lean.git "$work/vif-lean"
git -C "$work/vif-lean" checkout --detach 7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd
(cd "$work/vif-lean/lean" && lake exe cache get)
python -B check.py "$work/vif-lean" > "$work/audit.json"
diff -u audit.json "$work/audit.json"
```

[check.py](check.py) checks the upstream revisions, builds the actual upstream module, then compiles the local proofs in a fresh temporary directory. Use `--jobs 1` on smaller machines. A successful replay exits zero and the audit diff is empty. The record covers the source hashes and the axiom dependencies of the declarations requested in [AuditRhizo.lean](AuditRhizo.lean). Only `propext`, `Classical.choice` and `Quot.sound` are allowed. The finite checks use kernel reduction. No compiled objects are shipped.

To combine this with the other replays, use `python -B verify.py --lean --vif "$work/vif-lean"` from the [package root](../../README.md) after installing the Python requirements. Without `--vif`, the report explicitly marks the upstream proof as skipped.

### Independent check of the orbital signs

The [integer implementation](../crosscheck.py) uses spin, column, row order. The [comparison script](../compare_lean_basis.py) transforms its two affine coefficients to row, spin, column order, including the parity of the permutation of each occupied triple. Omitting the signs changes 40 directed matrix entries at each endpoint. For an additional test after the setup above, run the following from this directory.

```sh
python -B ../compare_lean_basis.py > "$work/BasisCheck.lean"
(cd "$work/vif-lean/lean" && lake env lean -DwarningAsError=true "$work/BasisCheck.lean")
```

This independent check asks the kernel to compare both diagonal coefficients and every hopping bit against the actual definitions in FockBasis.lean. Both declarations should depend only on `propext`. It tests the transformed tables. The Python generator and the rule assigning exterior-product signs are outside the formal proof.

## What remains for review

The formal occupation result uses the explicitly defined channel-first matrix. The interpretation of that basis as exterior products, the signed change to the independent integer code and the exact multiplicity of the crossing are separate review points. [The integer calculation](../crosscheck.md) counts four levels at the right endpoint. The Lean ordering theorem needs only one violating state. It makes no claim about a continuum limit, other interactions, experimental accuracy or priority.

The first extension worth testing is unequal hopping along the two rows. The fixed state argument uses affine dependence on repulsion, while the common minimizing root uses equal hopping. Which equality conditions survive when those assumptions are separated?
