**Scope notes before the audit**

- The `FormalGen` screen you pasted is truncated mid-token (`"M10_superio`) inside `certified_no_harm_chains_by_length["4"]`. I can only audit what is visible; the length-4/5/6 certified lists and any calibration appendix are missing and must be complete before the manifest is hashed.
- In the visible module set `{M0, M2, M3, M5, M7, M8, M9, M10, M11}` the indices **M1, M4, M6 never appear** in any certified chain. Either they are uncalibrated, or they sit on paths with no no-harm certificate. That is a blocking question, not a footnote.
- I cannot verify the cited artifacts (`arXiv:2611.41809v1`, `arXiv:2511.15402`, Zenodo 24893186, Materials Cloud `ayqpn-1h711`) from here; I take them as given. I also note `2511.15402` and `2611.41809` are dated in the future relative to my training data, so I have no independent knowledge of their contents and will not pretend otherwise.
- One arithmetic flag up front, expanded in item 3: **≤ 10⁻⁹ eV absolute is not achievable in pure FP32 for residuals of order 1 eV.** The certificate must state the numeric mode or the residual box explicitly.

---

### 1. Leakage: alloy-series connected components, not stoichiometry strings

The stated unit ("45 exact stoichiometries") is the wrong exchangeability unit. `Li3YCl_{6x}Br_{6(1-x)}` is a continuous series: two compositions differing by 0.1 in x share essentially all local Li–X environments. Splitting by exact stoichiometry will put near-duplicates in `train` and `conformal_cal`, which silently voids split-conformal coverage.

**Pre-register:**
- **Exchangeability unit = alloy cluster**, defined as a connected component of the graph whose nodes are structures and whose edges are `same cation framework (non-Li, non-halide composition identical) AND halide sublattice differs by ≤ 1 atom`. Assign *whole components* to `train` / `conformal_cal` / `confirmatory_test` (GroupKFold, fixed seed), with the pre-registered stratification order: sort clusters by size descending, place each in the split with the lowest running count that still satisfies regime quotas.
- **Regime strata** (for Mondrian conformal, and for the split itself): anion regime ∈ {Cl-rich, Br-rich, mixed/high-entropy, I-containing} × CN bucket ∈ {3–4, 5–6}. Require **n_cal ≥ 50 per stratum**; merge strata *a priori* if not met (minimum for a valid (1−α) quantile at α = 0.10 is n = 9, but that is vacuous, not usable).
- **Duplicate detector**, run before the split and logged: `StructureMatcher(ltol=0.2, stol=0.3, angle_tol=5)` on primitive cells, plus a near-duplicate rule `|dE_i − dE_j| < 1 meV ∧ identical composition`.
- **Leakage report** as a manifest field: counts per split per stratum, max cross-split similarity, and the number of clusters of size 1. Also report the dE distribution per split — with median 0.58 eV and max 14.93 eV, a heavy right tail means the conformal quantile will be set by a handful of large-dE points; consider a Mondrian stratum on dE decile or a normalized nonconformity score, decided now, not after seeing test scores.

**Falsification check:** a label-shuffled null on the same split must not reproduce the observed in-distribution gap.

### 2. QE PBEsol → VASP PBE separation, and the zero-shot CI-NEB

Two different hazards are being conflated: a *systematic method offset* (exchange–correlation + D3), and a *transfer* claim from n = 1 compound.

**Pre-register:**
- **Primary T1 metric on the NEB band:** the migration span `E_span = max_image E − min_image E` (this is the barrier you actually care about), with signed error and absolute error. Secondary: MAE over the 7 images. Do *not* average over images to define the barrier.
- **No calibration on the NEB data, ever.** `Li3YCl6` NEB goes in a locked holdout. The conformal guarantee does not extend to it (different code, different XC, different dispersion, different pseudopotentials) — state that explicitly rather than letting the coverage claim drift.
- **Convergence parity:** plane-wave cutoff, k-mesh density, force criterion, and dispersion treatment must be matched or the offset is uninterpretable. Report the lattice constant of Li3YCl6 under QE-PBEsol vs VASP-PBE+D3; if they differ by > 1%, re-relax both before comparing rather than attributing lattice mismatch to the functional.
- **Method-transfer diagnostic:** an affine map `(a, b)` between QE-PBEsol and VASP-PBE relative barriers can only be estimated if an overlapping compound set exists. With n = 1 compound there is no confidence interval and no slope estimate — report a single signed offset, labelled as a point observation. Do not report it as a correction.
- **Pre-registered decision rule**, e.g. non-inferiority margin 0.05 eV: pass / fail / inconclusive, fixed before the run. Expect a non-zero systematic offset; do not assume relative barriers are method-invariant, particularly for Br/I where D3 contributes.

### 3. Box bounds for the DyEst certificate

The certificate is only meaningful if the numeric model and the boxes are fixed. Work the bound explicitly. With `s = shell(z)`, `‖s‖₂ = √128 ≈ 11.314`, `a = W1 s + b1`, `h = ReLU(a)`, `r = W2 h + b2`, and elementwise boxes `|W1| ≤ c1`, `|b1| ≤ β1`, `|W2| ≤ c2`, `|b2| ≤ β2` (W1: 16×8, W2: 1×16):

- `‖W1‖₂ ≤ √(mn)·c1 = 11.314·c1`, `‖b1‖₂ ≤ 4β1` ⟹ `‖h‖₂ ≤ 128·c1 + 4β1`
- `|r| ≤ 4·c2·(128·c1 + 4β1) + β2`

FP32 accumulation error (unit roundoff `u = 2⁻²⁴ ≈ 6.0×10⁻⁸`, `γ₁₆ ≈ 16u`) gives the feasibility inequality

  `16u · (16·c2·(128·c1 + 4β1) + β2) ≤ 10⁻⁹`  ⟹  `16·c2·(128·c1 + 4β1) + β2 ≤ 1.04×10⁻³`

With `c1 = 1`, `β1 = 1`, that forces `c2 ≲ 5×10⁻⁷` — i.e. the residual is essentially zero. **The 10⁻⁹ eV claim therefore forces one of two pre-registered choices:** (a) the MLP output is a *residual* clipped to a small box (e.g. `|r| ≤ 0.5 eV`) accumulated in FP64 or with compensated summation (Kahan / two-sum) in the PTX kernel, with the base barrier read out in FP64; or (b) the certificate is only valid over a much smaller output box and must say so. Do not let the certificate be stated for "the MLP" without the box and the rounding model attached.

Additionally require in the certificate: the `shell` normalization is itself a source of *first-order* (not just accumulation) error, `δr ≲ ‖W2‖·‖W1‖·‖δs‖` with `‖δs‖ ≈ 2u·11.3`; the `z = 0` case where `normalize` is undefined must be defined and proven; `|z_d| ≤ 100` gives `‖z‖₂ ≤ 283`, which should be tightened to the actual observed latent radius if the proof margin is tight. Finally, weight clipping is a projection that *changes the function*: re-run conformal calibration on `conformal_cal` after projection, or the P1 No-Harm margin no longer corresponds to the deployed model.

### 4. Species-selective Li–anion coordination

A fixed cutoff is wrong across F → I: the Li–X bond length spans roughly 1.9 Å (F) to 3.1 Å (I).

**Pre-register:**
- **Frozen radii from one table** (Cordero et al. 2008): Li 1.28, F 0.57, Cl 1.02, Br 1.20, I 1.39 Å. **Cutoff `r_c(Li–X) = s·(r_Li + r_X)`** with `s` fixed before locking (s = 1.20 gives Li–F 2.22, Li–Cl 2.76, Li–Br 2.98, Li–I 3.20 Å). No per-system tuning.
- **Exact MIC, not naive rounding.** For skewed triclinic cells, round-to-nearest fractional image fails. Use an image search over neighbouring cells (e.g. `lattice.get_distance_and_image`) and *assert* minimality against a brute-force ±2 search on a sample. Log any structure where the naive and exact images disagree.
- **Boundary and disorder policy:** atoms within `r_c ± 0.05 Å` handled deterministically (pre-registered: exclude, or weight 0.5). Partial occupancy / disordered halide sites: pre-registered skip-or-aggregate rule.
- **Gate aggregation:** `[3, 6]` is applied per Li site; the structure-level decision must be pre-registered (median CN? any-site violation drops the structure?). Report the full CN distribution per halide species and per regime, plus a sensitivity sweep over `s ∈ {1.1, 1.2, 1.3}` *before* locking. If the gate membership flips for > 5% of structures, the gate is not a stable design element and should be softened or reported as a sensitivity axis.

---

**Blocking items before the SHA-256 lock:** complete the truncated `FormalGen` screen; resolve the M1/M4/M6 absence; state the DyEst numeric mode and output box; freeze `s` for the coordination cutoff; publish the split table with cluster counts per stratum; freeze the T1 decision rule and margin.