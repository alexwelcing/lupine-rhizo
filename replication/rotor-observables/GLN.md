# Why a molecular crossing can disappear from the total count

**The testable idea.** Exchange the distribution of isotope mass between two pairs of symmetry-related hydrogens. Can two vibrational branches exchange order while the number of modes below a chosen frequency is the same at both ends? A single count loses the symmetry label that makes this question decidable.

## Source trace

We checked the [original GLN snapshot](https://github.com/constantterm/gln/tree/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474) against [the revision reviewed here](https://github.com/constantterm/gln/tree/9924a353b78b2920c20fdf585ae0e302d6206451). The three files below were byte-identical between those commits. The [project description](https://github.com/constantterm/gln/blob/9924a353b78b2920c20fdf585ae0e302d6206451/README.md) concerns a much broader formal mathematics challenge. The relevant ingredients for this experiment are classical representation-theoretic identities in its support library.

| Primary source | Content and use |
|---|---|
| [GLN · `GroupIndex.sum_character_inv_mul`](https://github.com/constantterm/gln/blob/9924a353b78b2920c20fdf585ae0e302d6206451/ForMathlib/GroupTheory/FiniteAbelian/Characters.lean#L7-L25) | Summing over all characters of a finite abelian group recovers the group order times the equality indicator. For the two-element group this gives the orthogonal sum and difference transform on an exchanged pair. |
| [GLN · `Representation.expect_trace_mul` and `expect_character`](https://github.com/constantterm/gln/blob/9924a353b78b2920c20fdf585ae0e302d6206451/ForMathlib/Representation/Character.lean#L197-L219) | Averaging a trace over a finite group gives the trace on its invariant space under the stated restriction hypothesis. Averaging the character gives the dimension of that space. These identities give a check on the expected sector sizes and a way to recover the labels in a degenerate space. |
| [GLN · `IsPeriodic.coeff_comp_add`](https://github.com/constantterm/gln/blob/9924a353b78b2920c20fdf585ae0e302d6206451/ForMathlib/Analysis/Fourier/Torus.lean#L116-L136) | This is the translation-phase identity used in [Rhizo’s periodic lithium calculation](https://github.com/alexwelcing/lupine-rhizo/blob/9cd4792fb68deb90b9d0788c77209e9152eaff54/replication/vif-gln/materials/fourier.md). The isolated molecule here uses a finite half-turn. There is no reciprocal-space crystal model. |
| [Sinan Gökmen · `same_room_species`](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/Rooms.lean#L437-L449) and [his explanation](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/notes/one_law.md#L5-L25) | In the product of nonsingular real symmetric matrix spaces, two endpoints can be joined exactly when each component retains its level pattern index. This motivates reporting one count per symmetry species and testing cancellation in the total. |

We read the formal statements at these revisions. The molecular deduction below is a mathematical specialization with explicit assumptions. The upstream Lean sources do not certify the input Hessian, numerical arithmetic or molecular assignment.

## What GLN gives us for this molecule

Let $R$ exchange the two 13-atom halves and rotate each displacement by $D=\operatorname{diag}(-1,-1,1)$. Then $R^T=R$ and $R^2=I$. The two characters of $C_2$ take values $(1,1)$ and $(1,-1)$. Their normalized character table is orthogonal. In a common local frame for the two halves, apply the sum and difference transform to $(u,Dv)$, with $D$ repeated for each atom. Equivalently the orthogonal projectors are

$$
P_+=(I+R)/2,\qquad P_-=(I-R)/2.
$$

For a real invariant vector space $W$, complexification preserves dimension and allows direct use of the character identity. Its even and odd dimensions are

$$
d_\pm(W)=\frac{\dim W\pm\operatorname{tr}(R|_W)}{2}.
$$

The odd formula follows by multiplying the representation by the sign character. There are 78 Cartesian coordinates and no atom fixed by the exchange, so the trace is zero. Translations transform by $D$, with trace $-1$. Infinitesimal rotations transform the same way because this is a **proper** rotation about the centered molecule. For a nonlinear free molecule each rigid subspace therefore contributes one even and two odd directions.

| Space | Even | Odd | Total |
|---|---:|---:|---:|
| All displacements | 39 | 39 | 78 |
| Rigid motions | 2 | 4 | 6 |
| Internal modes | **37** | **35** | **72** |

For an exactly invariant mass-weighted spectral subspace with orthonormal basis $U$, the same count follows from $\operatorname{tr}(U^T R U)$. Individual eigenvectors at a repeated eigenvalue can rotate arbitrarily. Counts on the whole subspace are unchanged. This gives a direct check independent of individual mode matching.

## What Gökmen’s criterion adds

For a real symmetric Cartesian force matrix $K$ and positive diagonal mass matrix $M(t)$, assume both commute with $R$ throughout the continuous path. This requires equal isotope masses on each paired orbit. At a **squared-frequency** threshold $q$ in consistent units, the matrix $K-qM(t)$ splits into two real symmetric blocks. Congruence with $M(t)^{-1/2}$ shows that each negative index counts generalized eigenvalues below $q$. If the full Cartesian model has an exact six-dimensional rigid kernel and $q>0$, subtract two even and four odd rigid contributions. Alternatively remove rigid motions consistently before counting. Endpoint ties require a separate zero-index check.

Write $n_\pm(t)$ for the two strict counts among internal modes. If the sum is unchanged but the components differ, the endpoints have the same total index and different species indices. Gökmen’s `same_room_species` then excludes **every** nonsingular path in the two-block space between these endpoints. Each changed block must touch the threshold. Equality of the total alone would leave this undecided. The converse in the abstract matrix space does not guarantee a realizable molecular path.

**A second step from Rhizo.** A level touching the threshold in each block need not happen at the same mass. To show that two frequencies actually meet, suppose $n_+(1)>n_+(0)$ and $n_-(1)<n_-(0)$. In one-based order choose the even eigenvalue with index $n_+(0)+1$ and the odd one with index $n_-(0)$. At the start the even value lies above $q$ and the odd one below. At the end their ordering reverses. Each ordered eigenvalue varies continuously because the mass is positive and continuous and the symmetric stiffness is fixed. The difference therefore vanishes somewhere along the path. The common value can differ from $q$. The labels can be exchanged for the opposite sign pattern. Neither a unique crossing nor tracking a single eigenvector through an internal degeneracy follows from this argument.

### Reading the 672 cm⁻¹ result

Here $q=(672\,\mathrm{cm}^{-1})^2$ in the mass-scaled units used by the calculation. At the first GFN2-xTB geometry the full block counts $(14,15)$ become $(15,14)$. The total remains 29. In the projected model the internal counts are $(12,11)$ and $(13,10)$ after subtracting the rigid contributions. The selected ordered branches are therefore the 13th even and the 11th odd internal mode, or the 15th eigenvalue in each full block. Their wavenumbers change from approximately $(675.76,667.79)$ to $(663.85,686.82)$ cm⁻¹. Each crosses the threshold. Their mutual coincidence occurs near 674.23 cm⁻¹. The distinction between those two statements matters when comparing electronic models.

## Controls that separate a prediction from a projection

- **Move mass between two complete orbits.** One pair gets heavier as the other gets lighter. The change of the mass matrix has both signs. Intermediate fractional masses parameterize a model. Only the isotope assignments at its ends represent physical substitutions.
- **Increase mass only.** At fixed $q>0$ each sector pencil can only decrease in quadratic-form order. Its negative count cannot fall. Opposite count changes are impossible with this control.
- **Break one isotope pair.** In the fixed electronic approximation the nuclear mass change leaves the clamped-nuclei energy surface intact. The vibrational pencil can nevertheless lose symmetry. An off-diagonal parity block can then mix the modes. A crossing in the artificially block-diagonal matrix would not establish a degeneracy in the coupled one.
- **Audit the exactness assumption.** Report the symmetry defect of the input, effects of any averaging, threshold margins and a full coupled calculation. With only approximate commutation, the exact crossing argument applies to the idealized symmetric model. An observed small gap in a finite-precision calculation is a separate numerical statement.

The distinctive role of the VIF source is the choice of test that can fail even when the total index agrees. GLN supplies a precise formal reference for the character identities that make the test concrete. The atom mapping, isotope path, branch-order argument, numerical checks and chemical interpretation are the responsibility of this study.
