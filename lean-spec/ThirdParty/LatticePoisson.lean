import Mathlib

/-!
# Poisson summation for an arbitrary lattice (third-party)

Copied from constantterm/gln, commit `9924a353b78b2920c20fdf585ae0e302d6206451`, under the Apache
License 2.0 (`LICENSE-APACHE-2.0` in this folder). The authors of that repository are anonymous.

Sources: `ForMathlib/Analysis/SpecialFunctions/ExpTwoPiI.lean`,
`ForMathlib/Analysis/Fourier/CubeUnfolding.lean` and
`ForMathlib/Analysis/Fourier/LatticePoissonSummation.lean`.

Changes: the parts needed for `tsum_lattice_eq_tsum_fourier` are merged into one file, and the
namespace is `MathlibExt.LatticePoisson` instead of `AnalyticNumberTheory`. Statements and proofs are
unchanged.
-/

noncomputable section
namespace MathlibExt.LatticePoisson
open Complex
open scoped Real Classical

def expTwoPiI (z : ℂ) : ℂ := cexp (2 * π * I * z)

lemma norm_expTwoPiI (x : ℂ) : ‖expTwoPiI x‖ = Real.exp (-(2 * π * x.im)) := by
  rw [expTwoPiI, Complex.norm_exp]; simp

lemma norm_expTwoPiI_ofReal (r : ℝ) : ‖expTwoPiI (r : ℂ)‖ = 1 := by
  simp [expTwoPiI, Complex.norm_exp]

section
open BoxIntegral MeasureTheory

variable {ι : Type} [Fintype ι]

def intPoint (n : ι → ℤ) : ι → ℝ := fun i => (n i : ℝ)

omit [Fintype ι] in
lemma coe_unitPartition_box_one (n : ι → ℤ) :
    (unitPartition.box 1 n : Set (ι → ℝ)) = Set.univ.pi fun i => Set.Ioc (n i : ℝ) (n i + 1) := by
  ext t; simp [unitPartition.mem_box_iff]

lemma hasSum_setIntegral_unitPartition_box_one {E : Type} [NormedAddCommGroup E] [NormedSpace ℝ E] {g : (ι → ℝ) → E}
    (hg : Integrable g) : HasSum (fun n : ι → ℤ => ∫ t in unitPartition.box 1 n, g t) (∫ t, g t) := by
  have h := hasSum_integral_iUnion (μ := volume) (f := g) (fun n : ι → ℤ => (unitPartition.box 1 n).measurableSet_coe)
    (fun _ _ => unitPartition.disjoint.1) hg.integrableOn
  rwa [Set.iUnion_eq_univ_iff.2 fun t => ⟨_, unitPartition.mem_box_iff_index.2 rfl⟩, setIntegral_univ] at h

lemma setIntegral_unitPartition_box_one {E : Type} [NormedAddCommGroup E] [NormedSpace ℝ E] (g : (ι → ℝ) → E)
    (n : ι → ℤ) : ∫ t in unitPartition.box 1 n, g t = ∫ t in unitPartition.box 1 (0 : ι → ℤ), g (t + intPoint n) := by
  rw [← (measurePreserving_add_right volume (intPoint n)).setIntegral_preimage_emb
    (measurableEmbedding_addRight _) g]
  congr 1
  apply congrArg (Measure.restrict volume)
  ext t
  simp [coe_unitPartition_box_one, intPoint, add_comm (n _ : ℝ)]

end

open BoxIntegral MeasureTheory Complex Filter Topology
open scoped Classical Real

variable {ι : Type} [Fintype ι] {e : ℝ}

open Module in
theorem summable_lattice_of_decay {V ι : Type} [NormedAddCommGroup V] [NormedSpace ℝ V] [FiniteDimensional ℝ V]
    [Fintype ι] (b : Basis ι ℝ V) (f : V → ℂ) (C e : ℝ) (he : (Fintype.card ι : ℝ) < e)
    (hd : ∀ x, ‖f x‖ ≤ C * (1 + ‖x‖) ^ (-e)) (x : V) :
    Summable fun n : ι → ℤ => f (x + ∑ i, (n i : ℝ) • b i) := by
  let L := Submodule.span ℤ (Set.range b)
  let bz : Basis ι ℤ L := b.restrictScalars ℤ
  have hr : finrank ℤ L = Fintype.card ι := finrank_eq_card_basis bz
  have h1 := ZLattice.summable_norm_sub_rpow L (-e) (by rw [hr]; linarith) (-x)
  have h2 : Summable fun z : L => f (x + z) := by
    refine Summable.of_norm_bounded_eventually (h1.mul_left |C|) ?_
    have hf : {z : L | (z : V) = -x}.Finite :=
      Set.Subsingleton.finite fun a ha b hb => Subtype.ext (ha.trans hb.symm)
    filter_upwards [hf.compl_mem_cofinite] with z hz
    have h0 : 0 < ‖x + z‖ := norm_pos_iff.2 fun h => hz (eq_neg_of_add_eq_zero_right h)
    rw [sub_neg_eq_add, add_comm (z : V)]
    refine (hd _).trans (mul_le_mul (le_abs_self _) ?_ (by positivity) (abs_nonneg _))
    refine Real.rpow_le_rpow_of_nonpos h0 (by linarith) ?_
    have : (0 : ℝ) ≤ Fintype.card ι := by positivity
    linarith
  refine ((bz.equivFun.symm.toEquiv.summable_iff).2 h2).congr fun n => ?_
  simp [bz, L, Basis.equivFun_symm_apply, Int.cast_smul_eq_zsmul, Basis.restrictScalars_apply]

def decayWeight (e : ℝ) (t : ι → ℝ) : ℝ := (1 + ‖t‖) ^ (-e)

lemma decayWeight_nonneg (e : ℝ) (t : ι → ℝ) : 0 ≤ decayWeight e t := by unfold decayWeight; positivity

lemma decayWeight_le_mul (he : 0 ≤ e) (s t : ι → ℝ) : decayWeight e t ≤ (1 + ‖s‖) ^ e * decayWeight e (t + s) := by
  have h1 : 0 < 1 + ‖t‖ := by positivity
  have h2 : 0 < 1 + ‖t + s‖ := by positivity
  have h3 : 0 < 1 + ‖s‖ := by positivity
  unfold decayWeight
  rw [Real.rpow_neg h1.le, Real.rpow_neg h2.le, ← div_eq_mul_inv, inv_eq_one_div,
    div_le_div_iff₀ (by positivity) (by positivity), one_mul, ← Real.mul_rpow h3.le h1.le]
  refine Real.rpow_le_rpow h2.le ?_ he
  nlinarith [norm_add_le t s, norm_nonneg t, norm_nonneg s]

lemma integrable_decayWeight (he : (Fintype.card ι : ℝ) < e) : Integrable (decayWeight e : (ι → ℝ) → ℝ) :=
  integrable_one_add_norm (by simpa [Module.finrank_fintype_fun_eq_card] using he)

lemma summable_decayWeight_intPoint (he : (Fintype.card ι : ℝ) < e) : Summable fun n : ι → ℤ => decayWeight e (intPoint n) := by
  have h := summable_lattice_of_decay (Pi.basisFun ℝ ι) (fun t => (decayWeight e t : ℂ)) 1 e he
    (fun t => by rw [norm_real, Real.norm_of_nonneg (decayWeight_nonneg e t), one_mul]; rfl) 0
  refine (summable_ofReal.1 h).congr fun n => congrArg _ (funext fun i => ?_)
  simp [intPoint, Pi.single_apply]

lemma mFourier_coe_eq_expTwoPiI (n : ι → ℤ) (t : ι → ℝ) :
    UnitAddTorus.mFourier n (fun i => (t i : UnitAddCircle)) = expTwoPiI (∑ i, (n i : ℝ) * t i : ℝ) := by
  simp only [UnitAddTorus.mFourier, ContinuousMap.coe_mk, fourier_coe_apply, expTwoPiI]
  rw [← Complex.exp_sum]
  congr 1
  push_cast
  rw [Finset.mul_sum]
  exact Finset.sum_congr rfl fun i _ => by ring

lemma continuous_expTwoPiI_sum (n : ι → ℤ) :
    Continuous fun t : ι → ℝ => expTwoPiI (∑ i, (n i : ℝ) * t i : ℝ) := by
  unfold expTwoPiI; fun_prop

lemma expTwoPiI_sum_add_intPoint (n m : ι → ℤ) (t : ι → ℝ) :
    expTwoPiI (∑ i, (n i : ℝ) * (t + intPoint m) i : ℝ) = expTwoPiI (∑ i, (n i : ℝ) * t i : ℝ) := by
  simp only [← mFourier_coe_eq_expTwoPiI]
  congr 1
  funext i
  simp [intPoint]

def piFourierInt (g : (ι → ℝ) → ℂ) (n : ι → ℤ) : ℂ :=
  ∫ t, expTwoPiI (∑ i, ((-n) i : ℝ) * t i : ℝ) * g t

theorem tsum_intPoint_eq_tsum_piFourierInt (g : (ι → ℝ) → ℂ) (hg : Continuous g) (C : ℝ) (he : (Fintype.card ι : ℝ) < e)
    (hd : ∀ t, ‖g t‖ ≤ C * decayWeight e t) (hs : Summable (piFourierInt g)) :
    ∑' n : ι → ℤ, g (intPoint n) = ∑' n, piFourierInt g n := by
  have he0 : 0 ≤ e := le_trans (Nat.cast_nonneg _) he.le
  have hC : 0 ≤ C := by
    have := hd 0
    simp [decayWeight] at this
    exact (norm_nonneg _).trans this
  have hbd : ∀ R : ℝ, ∀ t : ι → ℝ, ‖t‖ ≤ R → ∀ m, ‖g (t + intPoint m)‖ ≤ C * (1 + R) ^ e * decayWeight e (intPoint m) := by
    intro R t ht m
    refine (hd _).trans ?_
    rw [mul_assoc]
    refine mul_le_mul_of_nonneg_left ?_ hC
    have h := decayWeight_le_mul he0 (-t) (t + intPoint m)
    rw [show t + intPoint m + -t = intPoint m by abel, norm_neg] at h
    exact h.trans (mul_le_mul_of_nonneg_right
      (Real.rpow_le_rpow (by positivity) (by linarith) he0) (decayWeight_nonneg e _))
  set F : (ι → ℝ) → ℂ := fun t => ∑' m, g (t + intPoint m) with hF
  have hFc : Continuous F := by
    refine continuous_iff_continuousAt.2 fun t => ?_
    have h : ContinuousOn F (Metric.closedBall 0 (‖t‖ + 1)) :=
      continuousOn_tsum (fun m => (hg.comp (continuous_id.add continuous_const)).continuousOn)
        ((summable_decayWeight_intPoint he).mul_left _) (fun m s hs' => hbd _ s (by simpa using hs') m)
    exact h.continuousAt (Metric.closedBall_mem_nhds_of_mem (by simp))
  have hper : ∀ t k, F (t + intPoint k) = F t := by
    intro t k
    simp only [hF]
    rw [← (Equiv.addLeft k).tsum_eq (fun m => g (t + intPoint m))]
    refine tsum_congr fun m => congrArg g ?_
    funext i; simp [intPoint]; ring
  let P : (ι → ℝ) → UnitAddTorus ι := fun t i => (t i : UnitAddCircle)
  let S : UnitAddTorus ι → (ι → ℝ) := fun θ i => (AddCircle.equivIoc 1 0 (θ i) : ℝ)
  have hPS : ∀ t, F (S (P t)) = F t := by
    intro t
    have : ∀ i, ∃ k : ℤ, (k : ℝ) = S (P t) i - t i := by
      intro i
      have h1 : ((S (P t) i : ℝ) : UnitAddCircle) = (t i : UnitAddCircle) :=
        (AddCircle.equivIoc 1 0).symm_apply_apply (P t i)
      rw [← sub_eq_zero, ← AddCircle.coe_sub, AddCircle.coe_eq_zero_iff] at h1
      obtain ⟨k, hk⟩ := h1
      exact ⟨k, by simpa using hk⟩
    choose k hk using this
    rw [show S (P t) = t + intPoint k by funext i; simp [intPoint, hk i]]
    exact hper t k
  have hq : IsOpenQuotientMap P := IsOpenQuotientMap.piMap fun _ => QuotientAddGroup.isOpenQuotientMap_mk
  let G : C(UnitAddTorus ι, ℂ) := ⟨F ∘ S, hq.continuous_comp_iff.1 (by
    rw [show (F ∘ S) ∘ P = F from funext hPS]; exact hFc)⟩
  have hcoef : ∀ n, UnitAddTorus.mFourierCoeff G n = piFourierInt g n := by
    intro n
    rw [UnitAddTorus.mFourierCoeff_eq_integral _ n 0]
    have hset : {t : ι → ℝ | ∀ i, t i ∈ Set.Ioc ((0 : ι → ℝ) i) ((0 : ι → ℝ) i + 1)} = unitPartition.box 1 (0 : ι → ℤ) := by
      ext t; simp [unitPartition.mem_box_iff]
    rw [hset]
    set w : (ι → ℝ) → ℂ := fun t => expTwoPiI (∑ i, ((-n) i : ℝ) * t i : ℝ) with hw
    have hwc : Continuous w := continuous_expTwoPiI_sum (-n)
    have hint : Integrable fun t => w t * g t := by
      refine ((integrable_decayWeight he).const_mul C).mono' (hwc.mul hg).aestronglyMeasurable
        (Eventually.of_forall fun t => ?_)
      rw [norm_mul, hw, norm_expTwoPiI_ofReal, one_mul]; exact hd t
    calc ∫ t : ι → ℝ in unitPartition.box 1 (0 : ι → ℤ), UnitAddTorus.mFourier (-n) (fun i => (t i : UnitAddCircle)) •
          G (fun i => (t i : UnitAddCircle))
        = ∫ t in unitPartition.box 1 (0 : ι → ℤ), ∑' m, w t * g (t + intPoint m) := by
          refine integral_congr_ae (Eventually.of_forall fun t => ?_)
          simp only [smul_eq_mul, mFourier_coe_eq_expTwoPiI]
          rw [tsum_mul_left]
          exact congrArg _ (hPS t)
      _ = ∑' m, ∫ t in unitPartition.box 1 (0 : ι → ℤ), w t * g (t + intPoint m) := by
          symm
          have hn : ∀ m, ∀ t ∈ unitPartition.box 1 (0 : ι → ℤ), ‖w t * g (t + intPoint m)‖ ≤ C * (1 + 1) ^ e * decayWeight e (intPoint m) := by
            intro m t ht
            rw [norm_mul, hw, norm_expTwoPiI_ofReal, one_mul]
            refine hbd 1 t ((pi_norm_le_iff_of_nonneg zero_le_one).2 fun i => ?_) m
            have := unitPartition.mem_box_iff.1 ht i
            simp only [Pi.zero_apply, Int.cast_zero, zero_add, Nat.cast_one, div_one] at this
            rw [Real.norm_eq_abs, abs_le]; constructor <;> linarith [this.1, this.2]
          refine integral_tsum_of_summable_integral_norm (fun m => ?_) ?_
          · exact IntegrableOn.of_bound (by simp [unitPartition.volume_box])
              (hwc.mul (hg.comp (continuous_id.add continuous_const))).aestronglyMeasurable _
              ((ae_restrict_iff' (Box.measurableSet_coe _)).2 (Eventually.of_forall (hn m)))
          · refine Summable.of_nonneg_of_le (fun m => integral_nonneg fun _ => norm_nonneg _)
              (fun m => ?_) ((summable_decayWeight_intPoint he).mul_left (C * (1 + 1) ^ e))
            have h := norm_setIntegral_le_of_norm_le_const (f := fun t => ‖w t * g (t + intPoint m)‖)
              (μ := volume) (s := unitPartition.box 1 (0 : ι → ℤ)) (by simp [unitPartition.volume_box]) (fun t ht => by simpa using hn m t ht)
            simpa [measureReal_def, unitPartition.volume_box] using (le_abs_self _).trans h
      _ = ∑' m : ι → ℤ, ∫ t in unitPartition.box 1 m, w t * g t := by
          refine tsum_congr fun m => ?_
          rw [setIntegral_unitPartition_box_one (fun t => w t * g t) m]
          simp only [hw, expTwoPiI_sum_add_intPoint]
      _ = piFourierInt g n := (hasSum_setIntegral_unitPartition_box_one hint).tsum_eq
  have hsum : Summable (UnitAddTorus.mFourierCoeff G) := hs.congr fun n => (hcoef n).symm
  have h := (UnitAddTorus.hasSum_mFourier_series_apply_of_summable hsum (P 0)).tsum_eq
  have h0 : ∀ n, UnitAddTorus.mFourier n (P 0) = 1 := fun n => by
    rw [mFourier_coe_eq_expTwoPiI]; simp [expTwoPiI]
  simp only [h0, hcoef, smul_eq_mul, mul_one] at h
  rw [h]
  show _ = F (S (P 0))
  rw [hPS]
  simp [hF]

section
variable {V ι : Type} [NormedAddCommGroup V] [InnerProductSpace ℝ V] [FiniteDimensional ℝ V]
  [MeasurableSpace V] [BorelSpace V] [Fintype ι]

lemma integral_comp_equivFun_symm (b : Module.Basis ι ℝ V) (h : V → ℂ) :
    ∫ t : ι → ℝ, h (b.equivFun.symm t) =
      ((volume (ZSpan.fundamentalDomain b)).toReal : ℂ)⁻¹ * ∫ v, h v := by
  set φ : (ι → ℝ) ≃L[ℝ] V := b.equivFun.symm.toContinuousLinearEquiv
  have : (Measure.map φ volume).IsAddHaarMeasure := φ.isAddHaarMeasure_map _
  set c := Measure.addHaarScalarFactor (Measure.map φ volume) (volume : Measure V)
  have hμ : Measure.map φ volume = c • (volume : Measure V) :=
    Measure.isAddLeftInvariant_eq_smul _ _
  have h1 : Measure.map φ volume (ZSpan.fundamentalDomain b) = 1 := by
    rw [Measure.map_apply φ.continuous.measurable (ZSpan.fundamentalDomain_measurableSet b)]
    have : φ ⁻¹' ZSpan.fundamentalDomain b = Set.univ.pi fun _ => Set.Ico (0 : ℝ) 1 := by
      ext t
      simp [φ, ZSpan.mem_fundamentalDomain, Finsupp.single_apply]
    simp [this, volume_pi_pi]
  have hc : (c : ℝ) * (volume (ZSpan.fundamentalDomain b)).toReal = 1 := by
    have := congrArg ENNReal.toReal h1
    simpa [hμ, Measure.smul_apply] using this
  calc ∫ t : ι → ℝ, h (b.equivFun.symm t) = ∫ v, h v ∂(Measure.map φ volume) :=
        (φ.toHomeomorph.measurableEmbedding.integral_map h).symm
    _ = (c : ℝ) • ∫ v, h v := by rw [hμ, integral_smul_nnreal_measure]; rfl
    _ = _ := by
        rw [Complex.real_smul, ← Complex.ofReal_inv, eq_inv_of_mul_eq_one_left hc]

end

theorem tsum_lattice_eq_tsum_fourier {V ι : Type} [NormedAddCommGroup V] [InnerProductSpace ℝ V] [FiniteDimensional ℝ V] [MeasurableSpace V] [BorelSpace V]
    [Fintype ι] (b b' : Module.Basis ι ℝ V) (hb : ∀ i j, inner ℝ (b i) (b' j) = if i = j then 1 else 0)
    (f : V → ℂ) (hf : Continuous f) (C e : ℝ) (he : (Fintype.card ι : ℝ) < e) (hd : ∀ x, ‖f x‖ ≤ C * (1 + ‖x‖) ^ (-e))
    (hs : Summable fun n : ι → ℤ => FourierTransform.fourier f (∑ i, (n i : ℝ) • b' i)) (x : V) :
    ∑' n : ι → ℤ, f (x + ∑ i, (n i : ℝ) • b i) =
      ((MeasureTheory.volume (ZSpan.fundamentalDomain b)).toReal : ℂ)⁻¹ * ∑' n : ι → ℤ,
        FourierTransform.fourier f (∑ i, (n i : ℝ) • b' i) * expTwoPiI (inner ℝ x (∑ i, (n i : ℝ) • b' i) : ℝ) := by
  set g : (ι → ℝ) → ℂ := fun t => f (x + b.equivFun.symm t) with hgdef
  set D : ℂ := ((volume (ZSpan.fundamentalDomain b)).toReal : ℂ)⁻¹
  set φ : (ι → ℝ) ≃L[ℝ] V := b.equivFun.symm.toContinuousLinearEquiv
  have he0 : 0 ≤ e := le_trans (Nat.cast_nonneg _) he.le
  have hg : Continuous g := hf.comp (continuous_const.add φ.continuous)
  have hinner : ∀ (t : ι → ℝ) (n : ι → ℤ),
      inner ℝ (b.equivFun.symm t) (∑ i, (n i : ℝ) • b' i) = ∑ i, (n i : ℝ) * t i := by
    intro t n
    simp [Module.Basis.equivFun_symm_apply, sum_inner, inner_sum, inner_smul_left, inner_smul_right,
      hb, mul_comm]
  have hC : 0 ≤ C := by
    have := (norm_nonneg _).trans (hd 0)
    simpa using this
  obtain ⟨M, hM0, hM⟩ : ∃ M : ℝ, 0 < M ∧ ∀ t : ι → ℝ,
      1 + ‖t‖ ≤ M * (1 + ‖x + b.equivFun.symm t‖) := by
    set A := ‖(φ.symm : V →L[ℝ] (ι → ℝ))‖
    have hA : 0 ≤ A := norm_nonneg _
    refine ⟨1 + A + A * ‖x‖, by positivity, fun t => ?_⟩
    have h1 : ‖t‖ ≤ A * ‖φ t‖ := by
      simpa using (φ.symm : V →L[ℝ] (ι → ℝ)).le_opNorm (φ t)
    have h2 : ‖φ t‖ ≤ ‖x + φ t‖ + ‖x‖ := by simpa using norm_sub_le (x + φ t) x
    have h3 := mul_le_mul_of_nonneg_left h2 hA
    show 1 + ‖t‖ ≤ _ * (1 + ‖x + φ t‖)
    nlinarith [norm_nonneg (x + φ t), norm_nonneg x, mul_nonneg hA (norm_nonneg x),
      mul_nonneg (mul_nonneg hA (norm_nonneg x)) (norm_nonneg (x + φ t))]
  have hgd : ∀ t, ‖g t‖ ≤ C * M ^ e * decayWeight e t := by
    intro t
    refine (hd _).trans ?_
    rw [mul_assoc, decayWeight]
    refine mul_le_mul_of_nonneg_left ?_ hC
    rw [Real.rpow_neg (by positivity), Real.rpow_neg (by positivity), ← div_eq_mul_inv,
      inv_eq_one_div, div_le_div_iff₀ (by positivity) (by positivity), one_mul,
      ← Real.mul_rpow hM0.le (by positivity)]
    exact Real.rpow_le_rpow (by positivity) (hM t) he0
  set T : (ι → ℤ) → ℂ := fun n => FourierTransform.fourier f (∑ i, (n i : ℝ) • b' i) *
    expTwoPiI (inner ℝ x (∑ i, (n i : ℝ) • b' i) : ℝ)
  have hfc : ∀ n, piFourierInt g n = D * T n := by
    intro n
    set w : V := ∑ i, (n i : ℝ) • b' i
    have key : piFourierInt g n = ∫ t : ι → ℝ, (fun v => expTwoPiI (-(inner ℝ v w) : ℝ) * f (x + v)) (b.equivFun.symm t) := by
      refine integral_congr_ae (Eventually.of_forall fun t => ?_)
      simp only [g, w, hinner]
      congr 2
      simp
    rw [key, integral_comp_equivFun_symm b (fun v => expTwoPiI (-(inner ℝ v w) : ℝ) * f (x + v))]
    congr 1
    simp only [T]
    rw [Real.fourier_eq' f, ← integral_mul_const,
      ← integral_add_left_eq_self (fun v => cexp ((↑(-2 * π * inner ℝ v w) : ℂ) * I) • f v *
        expTwoPiI (inner ℝ x w : ℝ)) x]
    refine integral_congr_ae (Eventually.of_forall fun v => ?_)
    simp only [smul_eq_mul, expTwoPiI, inner_add_left]
    conv_rhs => rw [mul_right_comm, ← Complex.exp_add]
    congr 2
    push_cast
    ring
  have hT : Summable T := by
    refine Summable.of_norm_bounded hs.norm fun n => ?_
    simp [T, norm_expTwoPiI_ofReal]
  have h := tsum_intPoint_eq_tsum_piFourierInt g hg _ he hgd ((hT.mul_left D).congr fun n => (hfc n).symm)
  rw [tsum_congr hfc, tsum_mul_left] at h
  simpa [g, intPoint, T, Module.Basis.equivFun_symm_apply] using h

end MathlibExt.LatticePoisson
