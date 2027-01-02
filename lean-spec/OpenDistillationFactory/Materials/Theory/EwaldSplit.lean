import ThirdParty.LatticePoisson

/-!
# The Ewald split is exact

`distill/crates/lupine-atomistic/src/ewald.rs` sums the electrostatic energy of a periodic set of point
charges. It splits the energy into a short-range sum and a reciprocal sum with a parameter `α` that has
no physical meaning. `ChargedCell.energy` is the formula it evaluates, before either sum is cut off.

`ChargedCell.energy_split_invariant` proves that the value is the same for every `α > 0`, for a cell of
any shape and for any charges, neutral or not. So when the engine evaluates one structure with two
values of `α`, the results can differ only through cutoffs and rounding. Any larger difference is a
fault in the code.

The proof writes the change in each sum as an integral over the width of a Gaussian. At every width,
Poisson summation for the cell makes the two integrands cancel, and the self-energy and background
terms account for the two terms that the sums leave out.

**Scope.** The theorem is about real numbers, not floating-point ones. It does not bound the cutoffs;
those bounds are derived in the Rust documentation and tested there. It does not say which order of
summation of the conditionally convergent Coulomb series the energy corresponds to.

**Conventions.** Wave vectors here leave out the factor `2π` that the Rust code includes. With
`k = 2πG`, the prefactor `2π/V · exp(-k²/4α²)/k²` becomes `1/(2πV) · exp(-π²G²/α²)/G²`.

House rules: zero `sorry`, zero new axioms.
-/

namespace OpenDistillationFactory.Materials.Theory.EwaldSplit

open MeasureTheory Filter Topology
open scoped Real

noncomputable section

/-! ## The complementary error function -/

/-- `erfc x = 2/√π ∫_x^∞ exp(-s²) ds`. -/
def erfc (x : ℝ) : ℝ := 2 / √π * ∫ s in Set.Ioi x, Real.exp (-s ^ 2)

lemma integrable_gauss : Integrable fun s : ℝ => Real.exp (-s ^ 2) := by
  simpa using integrable_exp_neg_mul_sq one_pos

lemma erfc_nonneg (x : ℝ) : 0 ≤ erfc x :=
  mul_nonneg (by positivity) (setIntegral_nonneg measurableSet_Ioi fun _ _ => (Real.exp_pos _).le)

/-- Gaussian decay, enough for every sum below. -/
lemma exists_erfc_le : ∃ K : ℝ, ∀ x, 0 ≤ x → erfc x ≤ K * Real.exp (-(1 / 2) * x ^ 2) := by
  refine ⟨2 / √π * ∫ s : ℝ, Real.exp (-(1 / 2) * s ^ 2), fun x hx => ?_⟩
  have hi : Integrable fun s : ℝ => Real.exp (-(1 / 2) * s ^ 2) :=
    integrable_exp_neg_mul_sq (by norm_num)
  have h1 : ∫ s in Set.Ioi x, Real.exp (-s ^ 2) ≤
      ∫ s in Set.Ioi x, Real.exp (-(1 / 2) * x ^ 2) * Real.exp (-(1 / 2) * s ^ 2) := by
    refine setIntegral_mono_on integrable_gauss.integrableOn (hi.const_mul _).integrableOn
      measurableSet_Ioi fun s hs => ?_
    rw [← Real.exp_add]
    refine Real.exp_le_exp.2 ?_
    have : x ^ 2 ≤ s ^ 2 := pow_le_pow_left₀ hx (le_of_lt hs) 2
    linarith
  have h2 : ∫ s in Set.Ioi x, Real.exp (-(1 / 2) * s ^ 2) ≤ ∫ s : ℝ, Real.exp (-(1 / 2) * s ^ 2) :=
    setIntegral_le_integral hi (Eventually.of_forall fun _ => (Real.exp_pos _).le)
  rw [integral_const_mul] at h1
  have h3 : ∫ s in Set.Ioi x, Real.exp (-s ^ 2) ≤
      Real.exp (-(1 / 2) * x ^ 2) * ∫ s : ℝ, Real.exp (-(1 / 2) * s ^ 2) :=
    h1.trans (mul_le_mul_of_nonneg_left h2 (Real.exp_pos _).le)
  calc erfc x ≤ 2 / √π * (Real.exp (-(1 / 2) * x ^ 2) * ∫ s : ℝ, Real.exp (-(1 / 2) * s ^ 2)) :=
        mul_le_mul_of_nonneg_left h3 (by positivity)
    _ = _ := by ring

/-- The short-range terms for two splitting parameters differ by an integral of Gaussians. -/
lemma erfc_div_sub {d : ℝ} (hd : 0 < d) (α β : ℝ) :
    erfc (α * d) / d - erfc (β * d) / d =
      2 / √π * ∫ t in α..β, Real.exp (-(t * d) ^ 2) := by
  have h := intervalIntegral.integral_Ioi_sub_Ioi' (a := α * d) (b := β * d)
    integrable_gauss.integrableOn integrable_gauss.integrableOn
  rw [intervalIntegral.integral_comp_mul_right (fun s => Real.exp (-s ^ 2)) hd.ne', ← h]
  simp only [erfc, smul_eq_mul]
  field_simp

/-- The reciprocal terms for two splitting parameters differ by an integral of Gaussians. -/
lemma gauss_div_sub {g α β : ℝ} (hg : 0 < g) (hα : 0 < α) (hαβ : α ≤ β) :
    Real.exp (-(π ^ 2 * g) / β ^ 2) / g - Real.exp (-(π ^ 2 * g) / α ^ 2) / g =
      ∫ t in α..β, 2 * π ^ 2 / t ^ 3 * Real.exp (-(π ^ 2 * g) / t ^ 2) := by
  have hpos : ∀ t ∈ Set.uIcc α β, 0 < t := fun t ht => by
    rw [Set.uIcc_of_le hαβ] at ht; exact hα.trans_le ht.1
  symm
  refine intervalIntegral.integral_eq_sub_of_hasDerivAt
    (f := fun t => Real.exp (-(π ^ 2 * g) / t ^ 2) / g) (fun t ht => ?_) ?_
  · have ht' := (hpos t ht).ne'
    have h1 : HasDerivAt (fun t : ℝ => -(π ^ 2 * g) / t ^ 2) (2 * π ^ 2 * g / t ^ 3) t := by
      have h := (hasDerivAt_const t (-(π ^ 2 * g))).div (hasDerivAt_pow 2 t) (pow_ne_zero 2 ht')
      convert h using 1
      field_simp
      ring
    convert (h1.exp.div_const g) using 1
    field_simp
  · refine ContinuousOn.intervalIntegrable fun t ht => ContinuousAt.continuousWithinAt ?_
    have ht' := (hpos t ht).ne'
    fun_prop (disch := positivity)

lemma integral_inv_cube {α β : ℝ} (hα : 0 < α) (hαβ : α ≤ β) :
    ∫ t in α..β, 1 / t ^ 3 = (1 / α ^ 2 - 1 / β ^ 2) / 2 := by
  have hpos : ∀ t ∈ Set.uIcc α β, 0 < t := fun t ht => by
    rw [Set.uIcc_of_le hαβ] at ht; exact hα.trans_le ht.1
  have hd : ∀ t ∈ Set.uIcc α β, HasDerivAt (fun t : ℝ => -(1 / t ^ 2) / 2) (1 / t ^ 3) t := by
    intro t ht
    have ht' := (hpos t ht).ne'
    have h := (((hasDerivAt_const t (1 : ℝ)).div (hasDerivAt_pow 2 t) (pow_ne_zero 2 ht')).neg).div_const 2
    convert h using 1
    field_simp
    ring
  have hi : IntervalIntegrable (fun t : ℝ => 1 / t ^ 3) volume α β := by
    refine ContinuousOn.intervalIntegrable fun t ht => ContinuousAt.continuousWithinAt ?_
    have ht' := (hpos t ht).ne'
    fun_prop (disch := positivity)
  rw [intervalIntegral.integral_eq_sub_of_hasDerivAt hd hi]
  ring

/-! ## Exchanging a sum with an integral -/

lemma hasSum_integral_of_bound {ι : Type} [Countable ι] {F : ι → ℝ → ℝ} {B : ι → ℝ} {α β : ℝ}
    (hαβ : α ≤ β) (hc : ∀ n, ContinuousOn (F n) (Set.Icc α β))
    (hB : ∀ n, ∀ t ∈ Set.Icc α β, |F n t| ≤ B n) (hs : Summable B) :
    HasSum (fun n => ∫ t in α..β, F n t) (∫ t in α..β, ∑' n, F n t) := by
  have hsub : Set.uIoc α β ⊆ Set.Icc α β := by
    rw [Set.uIoc_of_le hαβ]; exact Set.Ioc_subset_Icc_self
  refine intervalIntegral.hasSum_integral_of_dominated_convergence (fun n _ => B n)
    (fun n => ((hc n).mono hsub).aestronglyMeasurable measurableSet_uIoc)
    (fun n => Eventually.of_forall fun t ht => hB n t (hsub ht))
    (Eventually.of_forall fun _ _ => hs) intervalIntegrable_const
    (Eventually.of_forall fun t ht => ?_)
  exact (Summable.of_norm_bounded hs fun n => hB n t (hsub ht)).hasSum

/-! ## Gaussian sums over a lattice -/

/-- Ordinary three-dimensional space. -/
abbrev Space := EuclideanSpace ℝ (Fin 3)

/-- A Gaussian decays faster than the inverse fourth power. -/
lemma gauss_decay {a : ℝ} (ha : 0 < a) :
    ∃ K : ℝ, ∀ x : Space, ‖Complex.exp (-(a : ℂ) * (‖x‖ : ℂ) ^ 2)‖ ≤ K * (1 + ‖x‖) ^ (-(4 : ℝ)) := by
  refine ⟨Real.exp (4 + 4 / a), fun x => ?_⟩
  have hpos : 0 < 1 + ‖x‖ := by positivity
  have hn : ‖Complex.exp (-(a : ℂ) * (‖x‖ : ℂ) ^ 2)‖ = Real.exp (-a * ‖x‖ ^ 2) := by
    rw [show (-(a : ℂ) * (‖x‖ : ℂ) ^ 2) = ((-a * ‖x‖ ^ 2 : ℝ) : ℂ) by push_cast; ring,
      Complex.norm_exp_ofReal]
  have h4 : (1 + ‖x‖) ^ (4 : ℝ) ≤ Real.exp (4 * ‖x‖) := by
    have h : (1 + ‖x‖) ^ 4 ≤ Real.exp ‖x‖ ^ 4 := by
      gcongr; linarith [Real.add_one_le_exp ‖x‖]
    rw [← Real.exp_nat_mul] at h
    exact_mod_cast h
  rw [hn, Real.rpow_neg hpos.le, ← div_eq_mul_inv, le_div_iff₀ (by positivity)]
  calc Real.exp (-a * ‖x‖ ^ 2) * (1 + ‖x‖) ^ (4 : ℝ)
      ≤ Real.exp (-a * ‖x‖ ^ 2) * Real.exp (4 * ‖x‖) := by gcongr
    _ = Real.exp (-a * ‖x‖ ^ 2 + 4 * ‖x‖) := (Real.exp_add _ _).symm
    _ ≤ Real.exp (4 + 4 / a) := by
        refine Real.exp_le_exp.2 ?_
        have h : 4 / a - (-a * ‖x‖ ^ 2 + 4 * ‖x‖) = (a * ‖x‖ - 2) ^ 2 / a := by
          field_simp; ring
        have : 0 ≤ (a * ‖x‖ - 2) ^ 2 / a := by positivity
        linarith

lemma summable_gauss (b : Module.Basis (Fin 3) ℝ Space) {a : ℝ} (ha : 0 < a) (x : Space) :
    Summable fun n : Fin 3 → ℤ => Real.exp (-a * ‖x + ∑ i, (n i : ℝ) • b i‖ ^ 2) := by
  obtain ⟨K, hK⟩ := gauss_decay ha
  have h := (MathlibExt.LatticePoisson.summable_lattice_of_decay b
    (fun v : Space => Complex.exp (-(a : ℂ) * (‖v‖ : ℂ) ^ 2)) K 4 (by norm_num) hK x).norm
  refine h.congr fun n => ?_
  rw [show ∀ r : ℝ, (-(a : ℂ) * (r : ℂ) ^ 2) = ((-a * r ^ 2 : ℝ) : ℂ) from fun r => by push_cast; ring,
    Complex.norm_exp_ofReal]

/-- All but finitely many lattice points are at least unit distance from any point. -/
lemma eventually_one_le (b : Module.Basis (Fin 3) ℝ Space) (x : Space) :
    ∀ᶠ n : Fin 3 → ℤ in cofinite, 1 ≤ ‖x + ∑ i, (n i : ℝ) • b i‖ := by
  have h := (summable_gauss b one_pos x).tendsto_cofinite_zero
  filter_upwards [h.eventually_lt_const (Real.exp_pos (-1))] with n hn
  have h1 := Real.exp_lt_exp.1 hn
  by_contra hlt
  rw [not_le] at hlt
  nlinarith [norm_nonneg (x + ∑ i, (n i : ℝ) • b i)]

/-- **Poisson summation for Gaussians in any triclinic cell.** -/
theorem tsum_gauss_eq (cell recip : Module.Basis (Fin 3) ℝ Space)
    (dual : ∀ i j, inner ℝ (cell i) (recip j) = if i = j then (1 : ℝ) else 0)
    {a : ℝ} (ha : 0 < a) (x : Space) :
    ∑' n : Fin 3 → ℤ, Complex.exp (-(a : ℂ) * (‖x + ∑ i, (n i : ℝ) • cell i‖ : ℂ) ^ 2) =
      ((volume (ZSpan.fundamentalDomain cell)).toReal : ℂ)⁻¹ *
        ∑' n : Fin 3 → ℤ, ((π / a : ℂ) ^ ((3 : ℂ) / 2) *
            Complex.exp (-(π : ℂ) ^ 2 * (‖∑ i, (n i : ℝ) • recip i‖ : ℂ) ^ 2 / a)) *
          MathlibExt.LatticePoisson.expTwoPiI (inner ℝ x (∑ i, (n i : ℝ) • recip i) : ℝ) := by
  set f : Space → ℂ := fun v => Complex.exp (-(a : ℂ) * (‖v‖ : ℂ) ^ 2) with hf
  have hF : ∀ w, FourierTransform.fourier f w =
      (π / a : ℂ) ^ ((3 : ℂ) / 2) * Complex.exp (-(π : ℂ) ^ 2 * (‖w‖ : ℂ) ^ 2 / a) := by
    intro w
    have h := fourier_gaussian_innerProductSpace (V := Space) (b := (a : ℂ)) (by simpa using ha) w
    simpa [hf, finrank_euclideanSpace] using h
  obtain ⟨K, hK⟩ := gauss_decay ha
  have hdual : Summable fun n : Fin 3 → ℤ =>
      FourierTransform.fourier f (∑ i, (n i : ℝ) • recip i) := by
    have hb : 0 < π ^ 2 / a := by positivity
    obtain ⟨D, hD⟩ := gauss_decay hb
    have h := MathlibExt.LatticePoisson.summable_lattice_of_decay recip
      (fun v : Space => Complex.exp (-((π ^ 2 / a : ℝ) : ℂ) * (‖v‖ : ℂ) ^ 2)) D 4 (by norm_num) hD 0
    refine (h.mul_left ((π / a : ℂ) ^ ((3 : ℂ) / 2))).congr fun n => ?_
    rw [hF, zero_add]
    congr 2
    push_cast
    ring
  have key := MathlibExt.LatticePoisson.tsum_lattice_eq_tsum_fourier cell recip
    (fun i j => by convert dual i j) f (by fun_prop) K 4 (by norm_num) hK hdual x
  simpa only [hF] using key

/-! ## The energy of a periodic set of charges -/

/-- Point charges in a periodic cell of any shape. `recip` holds the reciprocal vectors without the
factor `2π`. No two charges may share a position, counting periodic images. -/
structure ChargedCell (N : ℕ) where
  cell : Module.Basis (Fin 3) ℝ Space
  recip : Module.Basis (Fin 3) ℝ Space
  dual : ∀ i j, inner ℝ (cell i) (recip j) = if i = j then (1 : ℝ) else 0
  position : Fin N → Space
  charge : Fin N → ℝ
  distinct : ∀ i j (n : Fin 3 → ℤ),
    position j - position i + ∑ a, (n a : ℝ) • cell a = 0 → i = j ∧ n = 0

namespace ChargedCell

variable {N : ℕ} (C : ChargedCell N)

/-- Volume of the cell. -/
def cellVolume : ℝ := (volume (ZSpan.fundamentalDomain C.cell)).toReal

/-- Distance from charge `i` to the image of charge `j` shifted by `n` cells. -/
def distance (i j : Fin N) (n : Fin 3 → ℤ) : ℝ :=
  ‖C.position j - C.position i + ∑ a, (n a : ℝ) • C.cell a‖

/-- Reciprocal lattice vector `n`, without the factor `2π`. -/
def wave (n : Fin 3 → ℤ) : Space := ∑ a, (n a : ℝ) • C.recip a

/-- `S(n) = Σᵢ qᵢ exp(2πi rᵢ · Gₙ)`. -/
def structureFactor (n : Fin 3 → ℤ) : ℂ :=
  ∑ i, (C.charge i : ℂ) * Complex.exp (2 * π * Complex.I * ((inner ℝ (C.position i) (C.wave n) : ℝ) : ℂ))

/-- Short-range part of the potential of charge `j` and its images at charge `i`. A charge does not
act on itself. -/
def shortRange (α : ℝ) (i j : Fin N) : ℝ :=
  ∑' n : Fin 3 → ℤ, if i = j ∧ n = 0 then 0 else erfc (α * C.distance i j n) / C.distance i j n

/-- Reciprocal-space sum without its prefactor. -/
def reciprocal (α : ℝ) : ℝ :=
  ∑' n : Fin 3 → ℤ, if n = 0 then 0 else
    Real.exp (-(π ^ 2 * ‖C.wave n‖ ^ 2) / α ^ 2) / ‖C.wave n‖ ^ 2 * ‖C.structureFactor n‖ ^ 2

/-- The Ewald energy for splitting parameter `α`, in units where `e²/4πε₀ = 1`. The last two terms are
the self-energy of the smeared charges and the uniform background that neutralizes the cell. -/
def energy (α : ℝ) : ℝ :=
  1 / 2 * ∑ i, ∑ j, C.charge i * C.charge j * C.shortRange α i j
    + 1 / (2 * π * C.cellVolume) * C.reciprocal α
    - α / √π * ∑ i, C.charge i ^ 2
    - π / (2 * C.cellVolume * α ^ 2) * (∑ i, C.charge i) ^ 2

/-! ### The short-range sum -/

lemma distance_pos {i j : Fin N} {n : Fin 3 → ℤ} (h : ¬(i = j ∧ n = 0)) : 0 < C.distance i j n :=
  norm_pos_iff.2 fun h0 => h (C.distinct i j n h0)

/-- The Gaussian whose integral over the splitting parameter gives the short-range term. -/
def gaussTerm (i j : Fin N) (n : Fin 3 → ℤ) (t : ℝ) : ℝ :=
  if i = j ∧ n = 0 then 0 else Real.exp (-(t * C.distance i j n) ^ 2)

lemma continuous_gaussTerm (i j : Fin N) (n : Fin 3 → ℤ) : Continuous (C.gaussTerm i j n) := by
  unfold gaussTerm
  split_ifs <;> fun_prop

lemma gaussTerm_le {α t : ℝ} (hα : 0 < α) (ht : α ≤ t) (i j : Fin N) (n : Fin 3 → ℤ) :
    |C.gaussTerm i j n t| ≤ Real.exp (-α ^ 2 * C.distance i j n ^ 2) := by
  unfold gaussTerm
  split_ifs
  · simpa using (Real.exp_pos _).le
  · rw [abs_of_pos (Real.exp_pos _)]
    refine Real.exp_le_exp.2 ?_
    have h : α ^ 2 ≤ t ^ 2 := pow_le_pow_left₀ hα.le ht 2
    nlinarith [sq_nonneg (C.distance i j n)]

lemma summable_shortRange {α : ℝ} (hα : 0 < α) (i j : Fin N) :
    Summable fun n : Fin 3 → ℤ =>
      if i = j ∧ n = 0 then 0 else erfc (α * C.distance i j n) / C.distance i j n := by
  obtain ⟨K, hK⟩ := exists_erfc_le
  have hK0 : 0 ≤ K := by simpa using (erfc_nonneg 0).trans (hK 0 le_rfl)
  refine Summable.of_norm_bounded_eventually
    ((summable_gauss C.cell (a := 1 / 2 * α ^ 2) (by positivity)
      (C.position j - C.position i)).mul_left K) ?_
  filter_upwards [eventually_one_le C.cell (C.position j - C.position i)] with n hn
  split_ifs
  · simpa using mul_nonneg hK0 (Real.exp_pos _).le
  · have hd : 1 ≤ C.distance i j n := hn
    have hd0 : 0 < C.distance i j n := one_pos.trans_le hd
    rw [Real.norm_of_nonneg (div_nonneg (erfc_nonneg _) hd0.le)]
    calc erfc (α * C.distance i j n) / C.distance i j n ≤ erfc (α * C.distance i j n) :=
          div_le_self (erfc_nonneg _) hd
      _ ≤ K * Real.exp (-(1 / 2) * (α * C.distance i j n) ^ 2) := hK _ (by positivity)
      _ = _ := by rw [distance]; ring_nf

lemma shortRange_sub {α β : ℝ} (hα : 0 < α) (hαβ : α ≤ β) (i j : Fin N) :
    C.shortRange α i j - C.shortRange β i j =
      2 / √π * ∫ t in α..β, ∑' n, C.gaussTerm i j n t := by
  have hβ := hα.trans_le hαβ
  have hs := (summable_gauss C.cell (a := α ^ 2) (by positivity) (C.position j - C.position i))
  have h := hasSum_integral_of_bound hαβ (fun n => (C.continuous_gaussTerm i j n).continuousOn)
    (fun n t ht => C.gaussTerm_le hα ht.1 i j n) hs
  rw [← h.tsum_eq, ← tsum_mul_left, shortRange, shortRange,
    ← (C.summable_shortRange hα i j).tsum_sub (C.summable_shortRange hβ i j)]
  refine tsum_congr fun n => ?_
  unfold gaussTerm
  split_ifs with h0
  · simp
  · exact erfc_div_sub (C.distance_pos h0) α β

/-- The full Gaussian sum over images, including a charge acting on itself. -/
def theta (i j : Fin N) (t : ℝ) : ℝ := ∑' n, Real.exp (-t ^ 2 * C.distance i j n ^ 2)

lemma tsum_gaussTerm {t : ℝ} (ht : 0 < t) (i j : Fin N) :
    ∑' n, C.gaussTerm i j n t = C.theta i j t - if i = j then 1 else 0 := by
  have hs : Summable fun n => Real.exp (-t ^ 2 * C.distance i j n ^ 2) :=
    summable_gauss C.cell (by positivity) (C.position j - C.position i)
  by_cases h : i = j
  · subst h
    rw [theta, hs.tsum_eq_add_tsum_ite 0]
    have h0 : C.distance i i 0 = 0 := by simp [distance]
    simp only [h0, gaussTerm, true_and, ite_true]
    have : ∀ n, (if n = 0 then (0 : ℝ) else Real.exp (-(t * C.distance i i n) ^ 2)) =
        if n = 0 then 0 else Real.exp (-t ^ 2 * C.distance i i n ^ 2) := fun n => by
      split_ifs <;> ring_nf
    simp [this]
  · simp only [gaussTerm, h, false_and, ite_false, sub_zero, theta]
    exact tsum_congr fun n => by ring_nf

/-! ### The reciprocal sum -/

lemma wave_ne_zero {n : Fin 3 → ℤ} (h : n ≠ 0) : C.wave n ≠ 0 := fun h0 => h <| funext fun a => by
  have := Fintype.linearIndependent_iff.1 C.recip.linearIndependent (fun a => (n a : ℝ)) h0 a
  exact_mod_cast this

lemma norm_structureFactor_le (n : Fin 3 → ℤ) : ‖C.structureFactor n‖ ≤ ∑ i, |C.charge i| := by
  refine (norm_sum_le _ _).trans (Finset.sum_le_sum fun i _ => ?_)
  rw [norm_mul, show ∀ r : ℝ, (2 * π * Complex.I * (r : ℂ)) = ((2 * π * r : ℝ) : ℂ) * Complex.I from
    fun r => by push_cast; ring, Complex.norm_exp_ofReal_mul_I, mul_one, Complex.norm_real,
    Real.norm_eq_abs]

lemma summable_waveGauss {t : ℝ} (ht : 0 < t) :
    Summable fun n => Real.exp (-(π ^ 2 * ‖C.wave n‖ ^ 2) / t ^ 2) := by
  have h := summable_gauss C.recip (a := π ^ 2 / t ^ 2) (by positivity) 0
  refine h.congr fun n => ?_
  rw [zero_add, wave]
  ring_nf

lemma summable_waveGauss_mul {t : ℝ} (ht : 0 < t) :
    Summable fun n => Real.exp (-(π ^ 2 * ‖C.wave n‖ ^ 2) / t ^ 2) * ‖C.structureFactor n‖ ^ 2 := by
  refine Summable.of_norm_bounded ((C.summable_waveGauss ht).mul_right ((∑ i, |C.charge i|) ^ 2))
    fun n => ?_
  rw [Real.norm_of_nonneg (by positivity)]
  gcongr
  exact C.norm_structureFactor_le n

lemma summable_reciprocal {α : ℝ} (hα : 0 < α) :
    Summable fun n : Fin 3 → ℤ => if n = 0 then 0 else
      Real.exp (-(π ^ 2 * ‖C.wave n‖ ^ 2) / α ^ 2) / ‖C.wave n‖ ^ 2 * ‖C.structureFactor n‖ ^ 2 := by
  refine Summable.of_norm_bounded_eventually (C.summable_waveGauss_mul hα) ?_
  filter_upwards [eventually_one_le C.recip 0] with n hn
  rw [zero_add] at hn
  split_ifs
  · simpa using by positivity
  · rw [Real.norm_of_nonneg (by positivity)]
    gcongr
    exact div_le_self (Real.exp_pos _).le (one_le_pow₀ hn)

/-- The Gaussian whose integral over the splitting parameter gives the reciprocal term. -/
def waveTerm (n : Fin 3 → ℤ) (t : ℝ) : ℝ :=
  if n = 0 then 0 else
    2 * π ^ 2 / t ^ 3 * Real.exp (-(π ^ 2 * ‖C.wave n‖ ^ 2) / t ^ 2) * ‖C.structureFactor n‖ ^ 2

lemma continuousOn_waveTerm {α β : ℝ} (hα : 0 < α) (n : Fin 3 → ℤ) :
    ContinuousOn (C.waveTerm n) (Set.Icc α β) := fun t ht => by
  have ht' := (hα.trans_le ht.1).ne'
  unfold waveTerm
  split_ifs
  · exact continuousWithinAt_const
  · refine ContinuousAt.continuousWithinAt ?_
    fun_prop (disch := positivity)

lemma waveTerm_le {α β t : ℝ} (hα : 0 < α) (ht : t ∈ Set.Icc α β) (n : Fin 3 → ℤ) :
    |C.waveTerm n t| ≤ 2 * π ^ 2 / α ^ 3 *
      (Real.exp (-(π ^ 2 * ‖C.wave n‖ ^ 2) / β ^ 2) * ‖C.structureFactor n‖ ^ 2) := by
  have ht0 := hα.trans_le ht.1
  unfold waveTerm
  split_ifs
  · simpa using by positivity
  · rw [abs_of_nonneg (by positivity), mul_assoc]
    have h1 : 2 * π ^ 2 / t ^ 3 ≤ 2 * π ^ 2 / α ^ 3 := by
      gcongr; exact ht.1
    have h2 : -(π ^ 2 * ‖C.wave n‖ ^ 2) / t ^ 2 ≤ -(π ^ 2 * ‖C.wave n‖ ^ 2) / β ^ 2 := by
      rw [neg_div, neg_div, neg_le_neg_iff]
      gcongr; exact ht.2
    gcongr

lemma reciprocal_sub {α β : ℝ} (hα : 0 < α) (hαβ : α ≤ β) :
    C.reciprocal β - C.reciprocal α = ∫ t in α..β, ∑' n, C.waveTerm n t := by
  have hβ := hα.trans_le hαβ
  have h := hasSum_integral_of_bound hαβ (fun n => C.continuousOn_waveTerm hα n)
    (fun n t ht => C.waveTerm_le hα ht n) ((C.summable_waveGauss_mul hβ).mul_left _)
  rw [← h.tsum_eq, reciprocal, reciprocal,
    ← (C.summable_reciprocal hβ).tsum_sub (C.summable_reciprocal hα)]
  refine tsum_congr fun n => ?_
  unfold waveTerm
  split_ifs with h0
  · simp
  · have hg : 0 < ‖C.wave n‖ ^ 2 := by
      have := norm_pos_iff.2 (C.wave_ne_zero h0); positivity
    rw [intervalIntegral.integral_mul_const, ← gauss_div_sub hg hα hαβ]
    ring

lemma tsum_waveTerm {t : ℝ} (ht : 0 < t) :
    ∑' n, C.waveTerm n t = 2 * π ^ 2 / t ^ 3 *
      (∑' n, Real.exp (-(π ^ 2 * ‖C.wave n‖ ^ 2) / t ^ 2) * ‖C.structureFactor n‖ ^ 2
        - (∑ i, C.charge i) ^ 2) := by
  have hw : C.wave 0 = 0 := by simp [wave]
  have hS : ‖C.structureFactor 0‖ ^ 2 = (∑ i, C.charge i) ^ 2 := by
    have : C.structureFactor 0 = ((∑ i, C.charge i : ℝ) : ℂ) := by simp [structureFactor, hw]
    rw [this, Complex.norm_real, Real.norm_eq_abs, sq_abs]
  rw [(C.summable_waveGauss_mul ht).tsum_eq_add_tsum_ite 0, hS, hw]
  simp only [norm_zero, ne_eq, OfNat.ofNat_ne_zero, not_false_eq_true, zero_pow, mul_zero, neg_zero,
    zero_div, Real.exp_zero, one_mul, add_sub_cancel_left]
  rw [← tsum_mul_left]
  refine tsum_congr fun n => ?_
  unfold waveTerm
  split_ifs <;> ring

/-! ### The two sums agree at every width -/

/-- Reciprocal Gaussian sum at width `t`, including the zero vector. -/
def powerSum (t : ℝ) : ℝ :=
  ∑' n, Real.exp (-(π ^ 2 * ‖C.wave n‖ ^ 2) / t ^ 2) * ‖C.structureFactor n‖ ^ 2

lemma prefactor {t : ℝ} (ht : 0 < t) :
    (π / ((t ^ 2 : ℝ) : ℂ)) ^ ((3 : ℂ) / 2) = ((π * √π / t ^ 3 : ℝ) : ℂ) := by
  have h1 : (π / ((t ^ 2 : ℝ) : ℂ)) ^ ((3 : ℂ) / 2) = (((π / t ^ 2) ^ (3 / 2 : ℝ) : ℝ) : ℂ) := by
    rw [Complex.ofReal_cpow (by positivity)]
    push_cast
    rfl
  have h2 : (π : ℝ) ^ (3 / 2 : ℝ) = π * √π := by
    rw [show (3 / 2 : ℝ) = 1 + 1 / 2 by norm_num, Real.rpow_add Real.pi_pos, Real.rpow_one,
      Real.sqrt_eq_rpow]
  have h3 : (t ^ 2) ^ (3 / 2 : ℝ) = t ^ 3 := by
    rw [← Real.rpow_natCast t 2, ← Real.rpow_mul ht.le, ← Real.rpow_natCast t 3]
    norm_num
  rw [h1, Real.div_rpow Real.pi_pos.le (by positivity), h2, h3]

lemma sum_phase (n : Fin 3 → ℤ) :
    ∑ i, ∑ j, (C.charge i * C.charge j : ℂ) *
        MathlibExt.LatticePoisson.expTwoPiI
          ((inner ℝ (C.position j - C.position i) (C.wave n) : ℝ) : ℂ) =
      ((‖C.structureFactor n‖ ^ 2 : ℝ) : ℂ) := by
  rw [Complex.ofReal_pow, ← Complex.mul_conj', structureFactor, map_sum, Finset.sum_mul_sum,
    Finset.sum_comm]
  refine Finset.sum_congr rfl fun j _ => Finset.sum_congr rfl fun i _ => ?_
  rw [map_mul, Complex.conj_ofReal, ← Complex.exp_conj, mul_mul_mul_comm, ← Complex.exp_add,
    inner_sub_left, mul_comm (C.charge i : ℂ)]
  congr 1
  rw [MathlibExt.LatticePoisson.expTwoPiI]
  congr 1
  simp only [map_mul, Complex.conj_ofReal, Complex.conj_I, map_ofNat]
  push_cast
  ring

lemma sum_theta {t : ℝ} (ht : 0 < t) :
    ∑ i, ∑ j, C.charge i * C.charge j * C.theta i j t =
      π * √π / t ^ 3 * C.cellVolume⁻¹ * C.powerSum t := by
  apply Complex.ofReal_injective
  have ht2 : 0 < t ^ 2 := by positivity
  set term : Fin N → Fin N → (Fin 3 → ℤ) → ℂ := fun i j n =>
    ((Real.exp (-(π ^ 2 * ‖C.wave n‖ ^ 2) / t ^ 2) : ℝ) : ℂ) *
      MathlibExt.LatticePoisson.expTwoPiI
        ((inner ℝ (C.position j - C.position i) (C.wave n) : ℝ) : ℂ) with hterm
  have hsum : ∀ i j, Summable (term i j) := fun i j => by
    refine Summable.of_norm ((C.summable_waveGauss ht).congr fun n => ?_)
    rw [hterm, norm_mul, MathlibExt.LatticePoisson.norm_expTwoPiI_ofReal, mul_one,
      Complex.norm_real, Real.norm_of_nonneg (Real.exp_pos _).le]
  have htheta : ∀ i j, (C.theta i j t : ℂ) =
      ((π * √π / t ^ 3 * C.cellVolume⁻¹ : ℝ) : ℂ) * ∑' n, term i j n := fun i j => by
    have h := tsum_gauss_eq C.cell C.recip C.dual ht2 (C.position j - C.position i)
    have h1 : (C.theta i j t : ℂ) = ∑' n : Fin 3 → ℤ, Complex.exp (-((t ^ 2 : ℝ) : ℂ) *
        (‖C.position j - C.position i + ∑ a, (n a : ℝ) • C.cell a‖ : ℂ) ^ 2) := by
      rw [theta, Complex.ofReal_tsum]
      refine tsum_congr fun n => ?_
      rw [distance]
      push_cast
      rfl
    rw [h1, h, prefactor ht, ← tsum_mul_left, ← tsum_mul_left]
    refine tsum_congr fun n => ?_
    simp only [hterm, cellVolume, wave]
    push_cast
    ring_nf
  have hcomm : ∑ i, ∑ j, (C.charge i * C.charge j : ℂ) * ∑' n, term i j n =
      ∑' n, ((Real.exp (-(π ^ 2 * ‖C.wave n‖ ^ 2) / t ^ 2) * ‖C.structureFactor n‖ ^ 2 : ℝ) : ℂ) := by
    have h1 : ∀ i j, (C.charge i * C.charge j : ℂ) * ∑' n, term i j n =
        ∑' n, (C.charge i * C.charge j : ℂ) * term i j n := fun i j => tsum_mul_left.symm
    simp_rw [h1]
    have h2 : ∀ i, ∑ j, ∑' n, (C.charge i * C.charge j : ℂ) * term i j n =
        ∑' n, ∑ j, (C.charge i * C.charge j : ℂ) * term i j n := fun i =>
      (Summable.tsum_finsetSum fun j _ => (hsum i j).mul_left _).symm
    simp_rw [h2]
    rw [← Summable.tsum_finsetSum fun i _ =>
      (summable_sum fun j _ => (hsum i j).mul_left (C.charge i * C.charge j : ℂ))]
    refine tsum_congr fun n => ?_
    rw [Complex.ofReal_mul, ← C.sum_phase n, Finset.mul_sum]
    refine Finset.sum_congr rfl fun i _ => ?_
    rw [Finset.mul_sum]
    exact Finset.sum_congr rfl fun j _ => by rw [hterm]; ring
  push_cast
  simp_rw [htheta]
  calc ∑ i, ∑ j, (C.charge i : ℂ) * C.charge j *
        (((π * √π / t ^ 3 * C.cellVolume⁻¹ : ℝ) : ℂ) * ∑' n, term i j n)
      = ((π * √π / t ^ 3 * C.cellVolume⁻¹ : ℝ) : ℂ) *
          ∑ i, ∑ j, (C.charge i * C.charge j : ℂ) * ∑' n, term i j n := by
        rw [Finset.mul_sum]
        refine Finset.sum_congr rfl fun i _ => ?_
        rw [Finset.mul_sum]
        exact Finset.sum_congr rfl fun j _ => by ring
    _ = _ := by
        rw [hcomm, powerSum, Complex.ofReal_tsum]
        push_cast
        ring

/-! ### The main theorem -/

private lemma energy_eq_of_le {α β : ℝ} (hα : 0 < α) (hαβ : α ≤ β) : C.energy α = C.energy β := by
  have hβ := hα.trans_le hαβ
  have hsqrt : 0 < √π := Real.sqrt_pos.2 Real.pi_pos
  set Q := ∑ i, C.charge i with hQ
  set q2 := ∑ i, C.charge i ^ 2 with hq2
  set pair : Fin N → Fin N → ℝ → ℝ := fun i j t => ∑' n, C.gaussTerm i j n t with hpair
  set waves : ℝ → ℝ := fun t => ∑' n, C.waveTerm n t with hwaves
  have hIcc : Set.uIcc α β = Set.Icc α β := Set.uIcc_of_le hαβ
  -- Every piece is continuous on the interval, hence integrable.
  have ipair : ∀ i j, IntervalIntegrable (pair i j) volume α β := fun i j => by
    refine ContinuousOn.intervalIntegrable ?_
    rw [hIcc]
    exact continuousOn_tsum (fun n => (C.continuous_gaussTerm i j n).continuousOn)
      (summable_gauss C.cell (a := α ^ 2) (by positivity) (C.position j - C.position i))
      fun n t ht => C.gaussTerm_le hα ht.1 i j n
  have iwaves : IntervalIntegrable waves volume α β := by
    refine ContinuousOn.intervalIntegrable ?_
    rw [hIcc]
    exact continuousOn_tsum (fun n => C.continuousOn_waveTerm hα n)
      ((C.summable_waveGauss_mul hβ).mul_left _) fun n t ht => C.waveTerm_le hα ht n
  have icube : IntervalIntegrable (fun t : ℝ => 1 / t ^ 3) volume α β := by
    refine ContinuousOn.intervalIntegrable fun t ht => ContinuousAt.continuousWithinAt ?_
    rw [hIcc] at ht
    have ht' := (hα.trans_le ht.1).ne'
    fun_prop (disch := positivity)
  have irow : ∀ i, IntervalIntegrable
      (fun t => ∑ j, C.charge i * C.charge j * pair i j t) volume α β := fun i => by
    convert IntervalIntegrable.sum Finset.univ fun j _ =>
      (ipair i j).const_mul (C.charge i * C.charge j) using 1
    ext t
    simp
  have ipairs : IntervalIntegrable
      (fun t => ∑ i, ∑ j, C.charge i * C.charge j * pair i j t) volume α β := by
    convert IntervalIntegrable.sum Finset.univ fun i _ => irow i using 1
    ext t
    simp
  -- At every width the integrands cancel.
  have hzero : ∀ t ∈ Set.uIcc α β,
      1 / √π * ∑ i, ∑ j, C.charge i * C.charge j * pair i j t
        - 1 / (2 * π * C.cellVolume) * waves t + q2 / √π
        - π * Q ^ 2 / C.cellVolume * (1 / t ^ 3) = 0 := fun t ht => by
    rw [hIcc] at ht
    have ht0 := hα.trans_le ht.1
    have h1 : ∑ i, ∑ j, C.charge i * C.charge j * pair i j t =
        π * √π / t ^ 3 * C.cellVolume⁻¹ * C.powerSum t - q2 := by
      rw [← C.sum_theta ht0, hq2, ← Finset.sum_sub_distrib]
      refine Finset.sum_congr rfl fun i _ => ?_
      simp only [hpair, C.tsum_gaussTerm ht0, mul_sub, Finset.sum_sub_distrib]
      simp [pow_two]
    have h2 : waves t = 2 * π ^ 2 / t ^ 3 * (C.powerSum t - Q ^ 2) := C.tsum_waveTerm ht0
    rw [h1, h2]
    by_cases hV : C.cellVolume = 0
    · simp [hV]; field_simp; ring
    · field_simp
      ring
  have hint := intervalIntegral.integral_congr (μ := volume) hzero
  rw [intervalIntegral.integral_zero, intervalIntegral.integral_sub
      (((ipairs.const_mul _).sub (iwaves.const_mul _)).add intervalIntegrable_const)
      (icube.const_mul _),
    intervalIntegral.integral_add ((ipairs.const_mul _).sub (iwaves.const_mul _))
      intervalIntegrable_const,
    intervalIntegral.integral_sub (ipairs.const_mul _) (iwaves.const_mul _),
    intervalIntegral.integral_const_mul, intervalIntegral.integral_const_mul,
    intervalIntegral.integral_const_mul, intervalIntegral.integral_const, integral_inv_cube hα hαβ,
    intervalIntegral.integral_finsetSum fun i _ => irow i] at hint
  have hpairs : ∀ i, ∫ t in α..β, ∑ j, C.charge i * C.charge j * pair i j t =
      ∑ j, C.charge i * C.charge j * (√π / 2 * (C.shortRange α i j - C.shortRange β i j)) := fun i => by
    rw [intervalIntegral.integral_finsetSum fun j _ => (ipair i j).const_mul _]
    refine Finset.sum_congr rfl fun j _ => ?_
    rw [intervalIntegral.integral_const_mul, C.shortRange_sub hα hαβ, ← mul_assoc (√π / 2),
      show √π / 2 * (2 / √π) = 1 by field_simp, one_mul]
  have hwave : ∫ t in α..β, waves t = C.reciprocal β - C.reciprocal α :=
    (C.reciprocal_sub hα hαβ).symm
  rw [Finset.sum_congr rfl fun i _ => hpairs i, hwave] at hint
  have hsplit : ∑ i, ∑ j, C.charge i * C.charge j *
      (√π / 2 * (C.shortRange α i j - C.shortRange β i j)) =
      √π / 2 * (∑ i, ∑ j, C.charge i * C.charge j * C.shortRange α i j
        - ∑ i, ∑ j, C.charge i * C.charge j * C.shortRange β i j) := by
    rw [← Finset.sum_sub_distrib, Finset.mul_sum]
    refine Finset.sum_congr rfl fun i _ => ?_
    rw [← Finset.sum_sub_distrib, Finset.mul_sum]
    exact Finset.sum_congr rfl fun j _ => by ring
  rw [hsplit] at hint
  rw [← sub_eq_zero, ← hint, energy, energy]
  simp only [smul_eq_mul]
  field_simp
  ring

/-- **The Ewald energy does not depend on the splitting parameter.** This holds for a periodic cell of
any shape and for any charges, neutral or not. -/
theorem energy_split_invariant {α β : ℝ} (hα : 0 < α) (hβ : 0 < β) : C.energy α = C.energy β := by
  rcases le_total α β with h | h
  · exact C.energy_eq_of_le hα h
  · exact (C.energy_eq_of_le hβ h).symm

end ChargedCell

end

end OpenDistillationFactory.Materials.Theory.EwaldSplit
