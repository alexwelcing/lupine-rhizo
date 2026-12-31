# What survives a change of representation?

[Overview](README.md) · [Experimental controls](EXPERIMENT.md) · [Proofs](theory/) · [Reproduce](REPLAY.md)

## 1. Use the symmetries of the chemical sheet

The primitive vectors have length $a$ and meet at 120°. In their coordinates B sits at $(0,0)$ and N at $(1/3,2/3)$. In a 4 × 4 periodic sheet, bit $4i+j$ of a mask is 1 for ¹¹B and 0 for ¹⁰B. An in-plane point operation must map **both** sublattices to themselves, allowing a cell shift for N. This leaves six operations, $D_3$. Composing with 16 translations gives 96 permutations. Inverting about a B site alone would map N to an empty site. Treating the B grid as an isolated triangular lattice would discard the very distinctions at issue.

[GroupIndex.sum_character_inv_mul in GLN](https://github.com/constantterm/gln/blob/9924a353b78b2920c20fdf585ae0e302d6206451/ForMathlib/GroupTheory/FiniteAbelian/Characters.lean#L7-L25) states finite-character orthogonality. We use that identity in three places. Fourier synthesis reconstructs the periodic stiffness from wavevector blocks. The trivial character for translations by four selects the embedded 4 × 4 problem in a repeated 8 × 8 cell. The signs of a reflection distinguish even and odd displacement sectors. The [translation phase law](https://github.com/constantterm/gln/blob/9924a353b78b2920c20fdf585ae0e302d6206451/ForMathlib/Analysis/Fourier/Torus.lean#L116-L136) also explains why translation averages hide some isotope information. These are classical identities from the GLN support library. The numerical implementation is Rhizo’s. It uses no GLN executable or result about automorphic forms.

Let $x_g$ denote the binary heavy-site indicator on a finite translation group $G$. Use the unnormalized negative-exponent Fourier transform $X$. For displacement $d$ the pair sum $P(d)=\sum_g x_g x_{g+d}$ transforms to $|X(k)|^2$. For the triple sum $T(d,e)=\sum_g x_g x_{g+d}x_{g+e}$ the corresponding transform is

$$
\widehat T(k,l)=X(k)X(l)\overline{X(k+l)}.
$$

Compare the entire displacement table after **one common** point operation. Minimizing separate directions independently would destroy relative orientation. Repeated offsets recover lower orders for binary masks. [Direct enumeration](catalogue.py) and [a second subset-count implementation](crosscheck.py) agree through triples. Burnside counting checks each population independently.

| Information retained | Distinct keys at 8 heavy sites | Indistinguishable unordered pairs at 8 | Indistinguishable pairs across all 845 orbits |
|---|---:|---:|---:|
| Population | 1 | 12,246 | 46,220 |
| Through pairs | 53 | 258 | 722 |
| Through triples | 155 | 2 | 2 |
| Through triples plus shape 23 | 157 | 0 | 0 |

## 2. Why two pairs evade the bispectrum

Among the [157 half-heavy orbits](mechanism.json), 13 admit a translation $h$ taking every heavy site to a light site and conversely. For the centered sign $s=2x-1$, this means $s(g+h)=-s(g)$. Translating the summation variable by $h$ negates every odd product. **All odd-order centered correlation sums vanish**, including those with repeated offsets. In Fourier space the support lies where the character at $h$ equals −1. The sum of two supported frequencies has sign +1 there. The centered bispectrum is therefore zero. In raw binary variables this gives

$$
2T(d,e)=|G|-3\sum_g x_g +P(d)+P(e)+P(e-d).
$$

[Lean checks both cancellations](theory/Complement.lean). Thus for any pair-matched members of this family, measuring the full triple function cannot help. Two such inequivalent pairs occur here. They exhaust the observed third-order ambiguity. Codes 507 and 2034 flip at $(2,2)$, codes 5100 and 37230 at $(2,0)$. Code 37230 is an aligned representative of orbit 5562. The sign-transform product $S(k)^3\overline{S(3k)}$ at $k=(1,0)$ for the first pair has values $-1792\pm6144i$. This illustrates the returned phase information in a fixed frame.

For an orientation-independent decision, count all placements of the heavy-site motif $F=\{(0,0),(0,1),(0,2),(1,0)\}$ over translations and all six point operations, with multiplicity. The counts are **4 versus 7**, and **3 versus 2**. We found this feature after seeing the ambiguity. [12 of 29 shapes work](crosscheck.json). If all lower-order features are individually averaged over the group, two extra shapes are needed in this dictionary. [Four of 406 shape pairs work](pooled.json). [fingerprint.key](fingerprint.py) implements one such choice with 17 integers. The equality classes match exactly on all 65,536 masks. This guarantee excludes strain, defects and changes of cell.

The [larger-cell construction](LIFT.md) proves that the loss of information persists on primitive $4m$ sheets for every odd $m\ge3$. The [computed 12 × 12 examples](lifted.json) differ by 1.59–4.22 cm⁻¹ at the most separated sorted rank, over two pairs and two empirical potentials. The structure proof extends to infinitely many sizes. The frequency result covers the tested cases.

## 3. What the vibrations recover

Write $D_x=M_x^{-1}K$. With positive diagonal mass this is similar to the symmetric mass-weighted matrix. In the units used here, $\mathrm{tr}(D_x^r)$ sums the $2r$-th powers of the wavenumbers. Each B inverse mass is affine in $x_g$. Nitrogen has a constant inverse mass. For a translation-invariant stiffness each term of the trace is a closed walk. Translating the entire walk leaves the force factors fixed. Averaging therefore reduces the mass factors to correlation sums of order at most $r$.

[Isotope.lean](theory/Isotope.lean) proves the trace statements through degree three. For matched triples, expand the fourth trace. All terms containing fewer than four isotope factors cancel. With $H_x$ the diagonal mask repeated on the two B channels and $v=1/m_{11}-1/m_{10}$, the remaining difference is

$$
\Delta\mathrm{tr}(D^4)=v^4\Delta\mathrm{tr}\left[(H_x K_{BB})^4\right].
$$

This last identity is a derivation and [an exact integer check on the examples](mechanism.py). The two 64 Ry relative fourth-trace differences are only $6.07\times10^{-11}$ and $2.34\times10^{-11}$ despite individual frequencies differing by more than 5 cm⁻¹. A global moment is a poor practical readout here. These digits describe the rounded computational model.

**Two interventions distinguish the mechanisms.** Let $J$ invert cell indices within each species. Replace just the B–B block by its average with $J_B K_{BB}J_B^T$. This kills the fourth-trace contrast exactly. The fifth traces differ and maximum frequency differences of 1.71 and 1.24 cm⁻¹ remain. Averaging the whole matrix with $JKJ^T$ makes inversion an imposed symmetry and eliminates the internal spectral difference to numerical precision. Both interventions are algebraic controls. Neither represents a proposed material.

For each input key consider all compatible 64-component sorted spectra. The coordinatewise midrange attains worst absolute error equal to half the largest within-key coordinate range. No estimator returning one spectrum per key can beat this value, by the triangle inequality on its two extreme targets. The [64 Ry table](information.json) gives 9.080, 4.963, 2.817 and 0 cm⁻¹ for the four representations in the table. Zero means a lookup can identify every entry in this census. No extrapolation, speed benefit or experimental noise model enters this calculation. For context see [Grimm and Baake on homometry](https://arxiv.org/abs/0808.0094) and [Pozdnyakov et al. on incomplete representations](https://doi.org/10.1103/PhysRevLett.125.166001).

## 4. What Sinan Gökmen’s VIF formalization changes

This is a separate experiment using mirror-compatible patterns. In the tradition of Oktay Sinanoğlu’s Valency Interaction Formula, [Sinan Gökmen’s notes](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/notes/one_law.md#L5-L25) motivate keeping the number of levels within each symmetry species. We adapted the question to the inertia of $K-q^2M(t)$ at a fixed wavenumber $q$, with positive masses linearly interpolated between the two endpoints. This interpolation is a mathematical path. Each endpoint is a discrete isotope decoration.

[Sheet.lean](theory/Sheet.lean) directly imports his [VifGeneral.Rooms](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/Rooms.lean). The proof uses `same_room` and `same_room_species` to distinguish unrestricted nonsingular paths from paths respecting both blocks. Applying `path_touches` twice with opposite orientations forces threshold contacts even when the full count is unchanged. Ordered continuous sector levels that reverse order must also coincide somewhere. That coincidence can occur at a different parameter and frequency from either contact. The source of this argument is Gökmen’s formalization. Rhizo supplies the isotope application, rank choices, experiments and extensions. No participation or endorsement is implied.

| Test | Pattern codes | q (cm⁻¹) | Endpoint counts (even, odd) | Result |
|---|---|---:|---|---|
| Selected using Tersoff | 7573 → 15026 | 1351 | (16,17) → (17,16) | Full count 33 |
| Same test with ExTeP | same | 1351 | (16,17) → (17,16) | Transfer passed |
| PBE 46 Ry | same | 1351 | (25,28) → (25,27) | Failed |
| PBE 64 Ry | same | 1351 | (26,29) → (26,28) | Failed |
| Selected using PBE 46 Ry | 17767 → 19909 | 1325 | (22,24) → (23,23) | Full count 46 |
| Same test at 64 Ry | same | 1325 | (22,24) → (23,23) | Transfer passed |

[The search](choose.py) considers 640 related non-complement comparisons with equal pair counts. These are not independent trials. The original even and odd rank 17 reversal also fails at the two 8 × 8 PBE meshes. Reoptimizing a threshold is easy and does not rescue the prediction. At 64 Ry the second example has distinct threshold contacts near $t=0.266,0.716$. Even rank 23 and odd rank 24 meet at $t=0.6130$ near **1323.645 cm⁻¹**. The full solve places the two levels at ranks 46 and 47. Ranks are one-based and include two translations, one in each sector.

[Integer elimination](exact.py) uses sign changes in the nonzero leading minors, refusing a zero pivot. The mass dependence bounds the determinant degree by the number of changed coordinates. Rational Bernstein interpolation with an extra off-grid determinant check and recursive subdivision isolates every threshold root in these examples. The equal-level intersection is solved numerically and checked against the full matrix. Integer proof statements refer to the archived rounded stiffness and masses.

**When to refuse the shortcut.** Test the mass and stiffness commutators with the same fixed mirror. Swapping isotopes at sites 3 and 7, or adding a y-directed 2 eV Å⁻² spring between B7 and N7, invalidates the reduction. Artificial symmetrization can then manufacture a degeneracy. For full ranks 33 and 34 the [interval audit](avoid.py) bounds the minimum gap over the whole broken path using elementwise mass envelopes, shifted inertia and a witness point. At a fixed positive threshold the shifted matrices are ordered by the diagonal mass, so the two endpoint envelopes bound all intermediate counts. Tersoff gives 4.23–4.52 and 1.68–1.96 cm⁻¹ for the two controls. ExTeP gives 4.38–4.67 and 1.66–1.94 cm⁻¹. In an unbroken repeated sheet, the character embedding recovers the smaller cell’s internal frequencies within $5\times10^{-9}$ cm⁻¹ even though the entire 8 × 8 cell has many more levels.
