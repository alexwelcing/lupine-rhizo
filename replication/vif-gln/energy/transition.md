# Where the Müller bound changes sign in the two-row model

**Finite extension for review.** We find a unique change of sign at **0.808240087239 < u★ < 0.808240087240** for the finite model and density-matrix domain below. Above this value the infimum of the Müller functional exceeds the true ground energy. Below it the ordering reverses. The derivation is analytical. Standalone Lean files check the endpoint arithmetic, a scaled derivative inequality, a trial witness and the [sharp scalar variational bound](PartnerFloor.md). The [Lean matrix and occupation proofs](vif/) establish the same ordering by a direct comparison on all 56 states, bypassing the symmetry reduction. We make no priority claim.

The model comes from [Gökmen, §IV A, equation (11)](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/paper/main.pdf), [TwoRows.lean](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/TwoRows.lean#L17-L35) and [the author's numerical comparison](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/python/mueller_circles.py#L89-L106). The [upstream theorem](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/TwoRows.lean#L99-L110) proves a strict violation for 49/50 ≤ u ≤ 1. The following argument determines the transition in the full interval 0 ≤ u ≤ 1.

## 1. Fix the physical and variational domains

Take three spin-½ electrons on two rows of two sites each. Each row has hopping −1 between its columns. There is no hopping between rows. A pair at the same site costs 1, a pair on facing sites in the same column costs u, and pairs in different columns cost zero. The one-particle hopping matrix h flips the column with sign −1 at fixed row and spin. The matrix W contains these pair costs including diagonal entries Wᵢᵢ = 1 for the functional. The true Hamiltonian counts each distinct pair once.

Use the minimum over the full three-electron antisymmetric space of dimension 56. For Müller use **all** 0 ≤ γ ≤ I with tr γ = 3, with no additional constraint on the occupation of any row or spin channel. Energies use the hopping magnitude as unit. The conclusion does not extend on this argument to an infinite crystal, a different density domain or a Coulomb Hamiltonian.

## 2. Exact Müller value

Let s = √γ, ρᵢ = γᵢᵢ. In the convention of [Partner.mueller](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/Partner.lean#L20-L30),

    M(γ) = tr(hγ) + ½ ρᵀWρ − ½ Σᵢⱼ Wᵢⱼ |sᵢⱼ|² .

Write x and y for the Frobenius norms of entries of s within and between columns, respectively. Then x² + y² = 3. Left multiplication by h interchanges the two subspaces isometrically. Cauchy–Schwarz gives tr(hγ) ≥ −2xy. Since W is at most 1 within a column and vanishes across columns, the exchange term is at least −x²/2.

For spin-summed site densities p and q in one column, the direct contribution is

    ½(p² + q² + 2upq) = (1+u)(p+q)²/4 + (1−u)(p−q)²/4 .

The two column totals sum to three. By Cauchy–Schwarz the sum of their squares is at least 9/2. The full direct term is at least 9(1+u)/8. The largest eigenvalue of [[1/2,1],[1,0]] is c = (1+√17)/4. Hence 2xy + x²/2 ≤ 3c.

Equality holds throughout. Choose x = cy, y = √(3/(1+c²)). In channel order (row, spin) take four identical 2 × 2 column blocks of s, each [[x,y],[y,x]]/√8. Their eigenvalues are nonnegative and the largest squared is at most 6/8. The eight diagonal densities are 3/8, so tr γ = 3. The proposed density carries 3/4 of an electron per channel and 3/2 per row. Within-column entries of s vanish except on the diagonal, where W equals 1. Thus exchange contributes −x²/2, and each of the eight hopping entries contributes −2xy/8. Therefore the infimum is attained and equals

    L(u) = 9(1+u)/8 − 3(1+√17)/4 .

## 3. Counting true levels below L

Order spin orbitals by channel and then column, so allowed hops are between consecutive orbitals and have amplitude −1. Channel populations are conserved. The following two patterns exhaust all 56 basis states.

* One channel is doubly occupied and another singly occupied (24 states). The first channel fills both columns. The singleton has hopping ground energy −1, plus repulsion 1 or u. Thus every such level is at least u−1 > L(u) throughout the interval.
* Three different channels are occupied (32 states). Each choice gives an eight-vertex cube of column bits with off-diagonal entries −1 along cube edges. Call the two channels on one row the pair. Partition configurations into three classes. A has all columns equal (size 2). B has the pair together opposite the singleton (size 2). C has a split pair (size 4). Simultaneous column reversal and exchange of the paired bits act transitively within each class. The shifted negative Hamiltonian is nonnegative and irreducible for a sufficiently large diagonal shift. Perron–Frobenius gives a unique positive ground vector in each cube, invariant under those permutations. It lies in the class-constant subspace.

In the normalized class basis each A has one B and two C neighbors, each B has one A and two C neighbors, and each C has one neighbor of each class. For instance, four A–C edges give the normalized matrix element −4/√(2·4) = −√2, and the within-C edges lower its diagonal from u to u−1. The ground energy of each cube is the smallest eigenvalue of

    K(u) = [ 1+2u   −1   −√2  ]
           [  −1     1   −√2  ]
           [ −√2   −√2   u−1  ] .

This is also the global ground energy. A trial vector supported on the class C basis vector has energy u−1, and mixing in A with a small positive coefficient strictly lowers it.

## 4. A single inertia transition

Let a = 1 + 2u − L, b = 1 − L and d = u − 1 − L. Throughout [0,1], a ≥ b > 5/2 and d > 0. The first two leading principal minors of K − LI are a and ab−1, both positive. The sign of the final pivot is the sign of

    P(u) = (ab−1)d − 2(a+b) − 4 .

By inertia under congruence, for P < 0 exactly one eigenvalue of the reduced matrix lies below L. For P > 0 none does, and at P = 0 the lowest equals L. The derivative is strictly negative,

    8 P′ = (7b−9a)d − (ab−1) + 4 < 0 ,

since a ≥ b > 5/2 and d > 0 give 7b−9a < 0 and ab > 5. Here a′ = 7/8, b′ = −9/8, d′ = −1/8. Exact rational bounds on √17 give P(0.808240087239) > 0 and P(0.808240087240) < 0. This proves uniqueness and the bracket. At u = 1 the result recovers E₀ = 1 − √7 and L = (6 − 3√17)/4.

## 5. How to verify bounds without trusting the three-class reduction

At a rational shift z, define a, b, d as above with L replaced by z. The test for positive definiteness of K − zI uses the signs of a, ab−1 and (ab−1)d − 2(a+b) − 4. All are rational. The first pass of [bounds.py](bounds.py) uses this test to bisect the interval [−4,0]. The lower endpoint follows from nonnegative repulsion and at most three unit hops per row. The upper endpoint follows from the Rayleigh quotient u−1 for the class C vector. Sixty iterations leave width 4/2⁶⁰.

A second pass constructs the full Hamiltonian, without classifying cubes, and subtracts the proposed lower endpoint from its diagonal. Every pivot under exact symmetric elimination must be strictly positive. Subtracting the upper endpoint must fail strict positive definiteness. By Sylvester’s criterion these conditions suffice for

    E_low < E₀ ≤ E_high .

Failure of either check rejects the computation. The two-sided verification of E₀ at a given input depends on the occupation-space Hamiltonian and the elimination logic. It can catch an incorrect class reduction. It cannot check the physical modeling assumptions or the analytical formula for L. The separate [dense test](transition.py) uses column-first rather than channel-first ordering and explicitly tracks fermionic signs.

For an uncertain u in [u₁,u₂], the repulsion coefficient multiplies a nonnegative diagonal operator, so E₀ is nondecreasing by the variational principle. L is increasing by its formula. Enclose their ranges independently, giving

    L_low(u₁) − E_high(u₂) ≤ L(u) − E₀(u) ≤ L_high(u₂) − E_low(u₁).

Use strict signs only. If the interval contains zero, the answer is unresolved. Correlations between the two functions can make this bound loose. Increasing the bisection budget repairs purely numerical ambiguity. It cannot remove physical input uncertainty.

## 6. An independent trial witness

For a shorter proof of violation on 0.81 ≤ u ≤ 1, put unnormalized amplitudes 14, 20, 21 on each configuration of classes A, B, C respectively, in a single cube. The squared norm is 2956. Summing the eight diagonal terms and all directed hops gives numerator −7404 + 2548u and trial energy (−1851 + 637u)/739. The variational principle gives E₀ ≤ E_trial. The [exact trial script](verify_two_rows.py) verifies these constants at both endpoints, evaluating each hopping term directly. From √17 < 4.12311 obtain

    L(u) ≥ 9(1+u)/8 − 3·512311/400000 .

Subtracting the trial energy gives a positive affine lower bound on L−E₀. Its slope is 9/8 − 637/739 > 0. At the left endpoint the margin is at least 134013/295600000 > 0.000453 hopping units. This proof needs the lower estimate on the functional but neither the attaining density nor the exact ground vector.

## 7. Scope of the formal check

Run `lean Endpoints.lean` with Lean 4.35.0. The file uses only the standard toolchain and prints the axiom dependencies. It is a stand-alone companion to this calculation, outside the main Lean package.

* `bracket` verifies the radical enclosure, denominator relation, endpoint inequalities and two integer determinant signs. Set s = 10³⁶, t = 8s, r = ⌊s√17⌋. A, B, C enclose t times a, b, d as j ranges from r to r+1. Multiply the determinant by t³. For a lower estimate use the smaller factors in the positive product and the larger values in the subtracted sum. Reverse these choices for the upper estimate.
* `derivative_numerator` checks a negative integer polynomial for rational u = i/m in [0,1] and a rational substitute j/m ≥ 4 for √17. The polynomial scales the expression for 8P′ by (8m)². The derivative identity and the direct strict sign argument at √17 are given in section 4.
* `trial_terms` enumerates the eight column configurations and verifies the integer trial coefficients and coarse radical bound. `trial_gap` verifies the resulting strict comparison after clearing denominators at rational u in [0.81,1].

[PartnerFloor.lean](PartnerFloor.lean) separately checks the sharp variational inequality and an attaining wave in expanded scalar coordinates. For its exact statement and assumptions see [the scalar proof](PartnerFloor.md). The [pinned VIF replay](vif/) checks the real radical, trace, matrix positivity, necessary and sufficient conditions on the density, and the threshold over the full interval. It uses finite differences for monotonicity and a weighted square on every hop for the many-body comparison. It needs neither differentiability of eigenvalues nor a symmetry assumption about the ground vector.

For the same fixed-state quantifier as Gökmen’s theorem, see [Fixed.lean](vif/Fixed.lean). For an independent rational check, [the short script](verify_two_rows.py) tests integer amplitudes (20017, 28514, 30026) from the upper bracket endpoint to one. The exact fourfold multiplicity and the signed change of orbital order are separate from the Lean ordering proof.
