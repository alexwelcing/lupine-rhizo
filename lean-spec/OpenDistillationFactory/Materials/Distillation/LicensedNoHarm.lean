import Mathlib.Analysis.InnerProductSpace.Basic
import Mathlib.Analysis.InnerProductSpace.Projection.Basic
import Mathlib.Tactic.Linarith
import Mathlib.Tactic.NormNum
import Mathlib.Tactic.Ring
import OpenDistillationFactory.Materials.Distillation.SubspaceCorrectionScheme
import OpenDistillationFactory.Materials.Theory.UniversalCorrection.NumericContract

/-!
# The License Problem: Exact No-Harm Geometry, Consensus Impossibility, and PTX-Sound Shrinkage

This module formalizes Rungs P1–P4 of the Lupine Theory Program and connects them directly
to compiled GPU PTX tolerances (`TensorLean` `spec_tol` / `NumericContract.OutwardEnclosure`):

1. **P1 (`no_harm_ball_iff`, `scalar_squared_error_identity`, `scalar_no_harm_ball_iff`)**:
   In any real inner-product space `E` and complete subspace `K`, a candidate correction `c ∈ K`
   is no-harm (`‖ρ - c‖ ≤ ‖ρ‖`) if and only if `c` lies inside the closed ball in `K` centered at
   the orthogonal projection `P_K ρ` of radius `‖P_K ρ‖`. In 1-D along unit sign `s` (`s^2 = 1`),
   `(ρ - s * c)^2 = ρ^2 - c * (2 * s * ρ - c)`, so for `c ≥ 0` no-harm holds iff `c ≤ 2 * s * ρ`.
2. **P2 (`deployable_cannot_equal_oracle`)**:
   Any prediction-time operator `Ĉ : X → E` factoring through an observation map `obs : X → O`
   cannot match the oracle residual across distinct targets sharing identical observations.
3. **P3 (`consensus_spread_zero_signal`, `shared_bias_model_independent`)**:
   When model predictions lie in an affine family `a + L` and `u ⊥ L` is the shared external
   bias direction, any ensemble comparison `p_bar - p_i` has identically zero inner product with
   `u`, while `⟨T - p_i, u⟩ = ⟨T - a, u⟩` is model-independent.
4. **P4 + PTX Silicon Soundness (`certified_shrinkage_no_harm`,
   `ptx_gate_no_false_admit_of_outward_enclosure`, `ptx_gated_shrinkage_preserves_real_no_harm`)**:
   Subtracting proved PTX IEEE-754 tolerances at the admission threshold (`ePtx ≤ τ - epsE`) and
   shrinkage margin (`margin_eff = q + epsM + epsSub`, followed by exact IEEE `max(0, dPtx)`)
   eliminates false admissions and guarantees exact real-valued no-harm (`|ρ - s * cApplied| ≤ |ρ|`).

House rules: zero `sorry`, zero new axioms.
-/

namespace OpenDistillationFactory.Materials.Distillation.LicensedNoHarm

open scoped RealInnerProductSpace
open OpenDistillationFactory.Materials.Theory.UniversalCorrection

section InnerProductSpace

variable {E : Type*} [NormedAddCommGroup E] [InnerProductSpace ℝ E]

private lemma norm_le_norm_iff_sq_le_sq (x y : E) :
    ‖x‖ ≤ ‖y‖ ↔ ‖x‖ ^ 2 ≤ ‖y‖ ^ 2 := by
  have hx : 0 ≤ ‖x‖ := norm_nonneg x
  have hy : 0 ≤ ‖y‖ := norm_nonneg y
  constructor
  · intro h
    nlinarith
  · intro h
    have hdiff : ‖y‖ ^ 2 - ‖x‖ ^ 2 = (‖y‖ - ‖x‖) * (‖y‖ + ‖x‖) := by ring
    nlinarith

/-- **P1 (The Exact No-Harm Ball Theorem).** For any complete subspace `K ≤ E`, true residual
`ρ : E`, and candidate correction `c ∈ K`, applying `c` does not increase residual norm if and
only if `c` lies in the closed ball in `K` centered at `K.orthogonalProjectionFn ρ` of radius
`‖K.orthogonalProjectionFn ρ‖`. -/
theorem no_harm_ball_iff (K : Submodule ℝ E) [CompleteSpace K]
    (ρ c : E) (hc : c ∈ K) :
    ‖ρ - c‖ ≤ ‖ρ‖ ↔
      ‖c - K.orthogonalProjectionFn ρ‖ ≤ ‖K.orthogonalProjectionFn ρ‖ := by
  set p := K.orthogonalProjectionFn ρ
  have hp : p ∈ K := Submodule.starProjection_apply_mem K ρ
  have hpc : p - c ∈ K := K.sub_mem hp hc
  have horth_p : inner ℝ (ρ - p) p = 0 :=
    Submodule.orthogonalProjectionFn_inner_eq_zero ρ p hp
  have horth_pc : inner ℝ (ρ - p) (p - c) = 0 :=
    Submodule.orthogonalProjectionFn_inner_eq_zero ρ (p - c) hpc
  have h_rho_eq : ρ = (ρ - p) + p := by abel
  have h_rc_eq : ρ - c = (ρ - p) + (p - c) := by abel
  have h_sq_rho : ‖ρ‖ ^ 2 = ‖ρ - p‖ ^ 2 + ‖p‖ ^ 2 := by
    conv_lhs => rw [h_rho_eq]
    have h := norm_add_sq_eq_norm_sq_add_norm_sq_of_inner_eq_zero (ρ - p) p horth_p
    simpa [pow_two] using h
  have h_sq_rc : ‖ρ - c‖ ^ 2 = ‖ρ - p‖ ^ 2 + ‖c - p‖ ^ 2 := by
    conv_lhs => rw [h_rc_eq]
    have h := norm_add_sq_eq_norm_sq_add_norm_sq_of_inner_eq_zero (ρ - p) (p - c) horth_pc
    rw [norm_sub_rev p c] at h
    simpa [pow_two] using h
  rw [norm_le_norm_iff_sq_le_sq (ρ - c) ρ, norm_le_norm_iff_sq_le_sq (c - p) p]
  rw [h_sq_rc, h_sq_rho]
  constructor <;> intro h <;> linarith

/-- **P3a (Consensus-Magnitude Zero-Signal Theorem).** If two model predictions `p_i` and `p_bar`
lie in an affine model family `a + L` and `u` is orthogonal to `L`, their difference has
identically zero inner product with `u`. -/
theorem consensus_spread_zero_signal (L : Submodule ℝ E) (a u p_i p_bar : E)
    (horth : ∀ w ∈ L, inner ℝ w u = 0)
    (hi : p_i - a ∈ L) (hbar : p_bar - a ∈ L) :
    inner ℝ (p_bar - p_i) u = 0 := by
  have hdiff : p_bar - p_i = (p_bar - a) - (p_i - a) := by abel
  rw [hdiff]
  exact horth _ (L.sub_mem hbar hi)

/-- **P3b (Model-Independence of Shared Bias Magnitude).** Under the affine decomposition
`p_i - a ∈ L` with `u ⊥ L`, the oracle projection `⟨T - p_i, u⟩` equals `⟨T - a, u⟩` for every
model in the family. -/
theorem shared_bias_model_independent (L : Submodule ℝ E) (a u T p_i : E)
    (horth : ∀ w ∈ L, inner ℝ w u = 0) (hi : p_i - a ∈ L) :
    inner ℝ (T - p_i) u = inner ℝ (T - a) u := by
  have hsplit : T - p_i = (T - a) - (p_i - a) := by abel
  rw [hsplit, inner_sub_left, horth _ hi, sub_zero]

end InnerProductSpace

section DeployableSeparation

/-- **P2 (`Deployable` predicate).** A prediction-time operator `C_hat : X → E` is deployable
relative to observation map `obs : X → O` when it factors solely through `obs`. -/
def Deployable {X O E : Type*} (obs : X → O) (C_hat : X → E) : Prop :=
  ∃ f : O → E, ∀ x, C_hat x = f (obs x)

/-- **P2 (No-Go Separation Between Deployable and Oracle Operators).** Whenever two instances
share identical prediction-time observations (`obs x₁ = obs x₂`) and raw predictions
(`raw x₁ = raw x₂`) but have distinct true targets (`target x₁ ≠ target x₂`), no deployable
operator can equal the exact residual on both instances. -/
theorem deployable_cannot_equal_oracle {X O E : Type*} [AddGroup E]
    (obs : X → O) (raw target C_hat : X → E)
    (hdep : Deployable obs C_hat)
    {x₁ x₂ : X} (hobs : obs x₁ = obs x₂) (hraw : raw x₁ = raw x₂)
    (htgt : target x₁ ≠ target x₂) :
    ¬ (C_hat x₁ = target x₁ - raw x₁ ∧ C_hat x₂ = target x₂ - raw x₂) := by
  rcases hdep with ⟨f, hf⟩
  rintro ⟨h1, h2⟩
  have heq : C_hat x₁ = C_hat x₂ := by rw [hf x₁, hf x₂, hobs]
  rw [h1, h2, hraw] at heq
  exact htgt (sub_left_inj.mp heq)

end DeployableSeparation

section ScalarAndPtxSoundness

/-- **P1 (Exact 1-D Squared-Error Reduction Identity).** For unit direction sign `s` (`s^2 = 1`),
applying magnitude `c` along `s` changes squared error by `-c * (2 * s * ρ - c)`. -/
theorem scalar_squared_error_identity {ρ s c : ℝ} (hs : s ^ 2 = 1) :
    (ρ - s * c) ^ 2 = ρ ^ 2 - c * (2 * s * ρ - c) := by
  calc (ρ - s * c) ^ 2
      = ρ ^ 2 - 2 * s * ρ * c + s ^ 2 * c ^ 2 := by ring
    _ = ρ ^ 2 - 2 * s * ρ * c + 1 * c ^ 2 := by rw [hs]
    _ = ρ ^ 2 - c * (2 * s * ρ - c) := by ring

private lemma abs_le_abs_iff_sq_le_sq (a b : ℝ) :
    |a| ≤ |b| ↔ a ^ 2 ≤ b ^ 2 := by
  rw [← sq_abs a, ← sq_abs b]
  have ha : 0 ≤ |a| := abs_nonneg a
  have hb : 0 ≤ |b| := abs_nonneg b
  constructor
  · intro h; nlinarith
  · intro h; nlinarith

/-- **P1 (1-D No-Harm Ball Characterization).** Along unit sign `s` (`s^2 = 1`), `|ρ - s * c| ≤ |ρ|`
holds if and only if `0 ≤ c * (2 * s * ρ - c)`. -/
theorem scalar_no_harm_ball_iff {ρ s c : ℝ} (hs : s ^ 2 = 1) :
    |ρ - s * c| ≤ |ρ| ↔ 0 ≤ c * (2 * s * ρ - c) := by
  rw [abs_le_abs_iff_sq_le_sq, scalar_squared_error_identity hs]
  constructor <;> intro h <;> linarith

/-- Non-negative shrinkage inside `[0, 2 * s * ρ]` guarantees per-case no-harm. -/
theorem scalar_no_harm_of_mem_ball {ρ s c : ℝ} (hs : s ^ 2 = 1)
    (hc0 : 0 ≤ c) (hc2 : c ≤ 2 * s * ρ) :
    |ρ - s * c| ≤ |ρ| := by
  rw [scalar_no_harm_ball_iff hs]
  have h2 : 0 ≤ 2 * s * ρ - c := by linarith
  exact mul_nonneg hc0 h2

/-- **P4 (Certified One-Sided Shrinkage Theorem).** If `0 ≤ m ≤ s * ρ` (`s^2 = 1`), then `s * m`
is strictly no-harm and reduces squared error by at least `m^2`. -/
theorem certified_shrinkage_reduces_sq_error {ρ s m : ℝ} (hs : s ^ 2 = 1)
    (hm0 : 0 ≤ m) (hm : m ≤ s * ρ) :
    (ρ - s * m) ^ 2 ≤ ρ ^ 2 - m ^ 2 ∧ |ρ - s * m| ≤ |ρ| := by
  have hid := scalar_squared_error_identity (ρ := ρ) (c := m) hs
  have hgain : m ^ 2 ≤ m * (2 * s * ρ - m) := by nlinarith
  constructor
  · linarith
  · exact scalar_no_harm_of_mem_ball hs hm0 (by linarith)

/-- Abstention (`c = 0`, zero mutation on `REFUSE`) is unconditionally risk-free. -/
theorem abstention_no_harm (ρ s : ℝ) : |ρ - s * 0| ≤ |ρ| := by
  simp

/-- **OutwardEnclosure Gate Soundness.** If `encE` is an `OutwardEnclosure` of the real JEPA
energy `eReal` under a well-formed `NumericContract`, checking the upper decoded endpoint
`decodeRaw contract encE.upper ≤ τ` guarantees `eReal ≤ τ` with zero false admissions. -/
theorem ptx_gate_no_false_admit_of_outward_enclosure
    {encE : FixedEnvelope} {contract : NumericContract} {eReal τ : ℝ}
    (hwf : contract.WellFormed)
    (henc : FixedEnvelope.OutwardEnclosure encE contract eReal eReal)
    (hadm : FixedEnvelope.decodeRaw contract encE.upper ≤ τ) :
    eReal ≤ τ := by
  have hscale : (0 : ℝ) < (contract.scale : ℝ) := by
    exact_mod_cast hwf
  unfold FixedEnvelope.OutwardEnclosure at henc
  unfold FixedEnvelope.decodeRaw at hadm
  have h_le : eReal ≤ (encE.upper : ℝ) / (contract.scale : ℝ) := by
    rw [le_div_iff₀ hscale]
    linarith [henc.2.2]
  exact h_le.trans hadm

/-- **PTX Shifted-Threshold Gate Soundness.** When `TensorLean` proves `|ePtx - eReal| ≤ epsE`,
testing `ePtx ≤ τ - epsE` in PTX implies the exact real inequality `eReal ≤ τ`. -/
theorem ptx_shifted_threshold_no_false_admit
    {ePtx eReal τ epsE : ℝ}
    (htol : |ePtx - eReal| ≤ epsE)
    (hadm : ePtx ≤ τ - epsE) :
    eReal ≤ τ := by
  have h1 : -(epsE) ≤ ePtx - eReal := (abs_le.mp htol).1
  linarith

/-- **End-to-End Silicon-to-Theorem No-Harm Soundness.**
Suppose `TensorLean` certifies:
1. `|mPtx - mReal| ≤ epsM` (upstream magnitude tolerance),
2. `|dPtx - (mPtx - (q + epsM + epsSub))| ≤ epsSub` (PTX subtraction round-off),
3. `cApplied = if admitted then max 0 dPtx else 0` (exact IEEE `max(0.0, dPtx)` and zero-mutation
   on `admitted = false`).
Whenever `admitted = true` implies the split-conformal no-harm ball bound `mReal - q ≤ 2 * s * ρ`
(`s^2 = 1`), the PTX-executed output `cApplied` satisfies exact real-valued no-harm
`|ρ - s * cApplied| ≤ |ρ|`. -/
theorem ptx_gated_shrinkage_preserves_real_no_harm
    {ρ s mReal mPtx dPtx q epsM epsSub : ℝ} {admitted : Bool}
    (hs : s ^ 2 = 1)
    (h_m_tol : |mPtx - mReal| ≤ epsM)
    (h_sub_tol : |dPtx - (mPtx - (q + epsM + epsSub))| ≤ epsSub)
    (h_conf : admitted = true → mReal - q ≤ 2 * s * ρ) :
    let cApplied := if admitted then max 0 dPtx else 0
    |ρ - s * cApplied| ≤ |ρ| := by
  dsimp only
  cases hadm : admitted
  · simp
  · by_cases hd : dPtx ≤ 0
    · rw [if_pos rfl, max_eq_left hd]
      simp
    · have hd' : 0 < dPtx := lt_of_not_ge hd
      rw [if_pos rfl, max_eq_right (le_of_lt hd')]
      have hm_ub : mPtx ≤ mReal + epsM := by linarith [(abs_le.mp h_m_tol).2]
      have hd_ub : dPtx ≤ mPtx - (q + epsM + epsSub) + epsSub := by
        linarith [(abs_le.mp h_sub_tol).2]
      have hd_le_mq : dPtx ≤ mReal - q := by linarith
      have h_ball : dPtx ≤ 2 * s * ρ := hd_le_mq.trans (h_conf hadm)
      exact scalar_no_harm_of_mem_ball hs (le_of_lt hd') h_ball

end ScalarAndPtxSoundness

end OpenDistillationFactory.Materials.Distillation.LicensedNoHarm
