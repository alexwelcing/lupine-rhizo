import Pencil
import Pair
import Repulsion
import Witness

/-!
# An attained Müller minimum, in the upstream VIF definitions

The pair test below quantifies over *all* complex matrices. The theorem
`via_partner` instantiates Gökmen's `VIF.Partner.partner_floor` with r = 3/8
and B = 0. The independent gap decomposition does not need the Pauli bound.
It recovers the precise equality conditions rather than just a lower bound.
-/
open Matrix VIF VIF.TwoRows
open scoped ComplexOrder MatrixOrder Matrix.Norms.L2Operator
namespace Rhizo.TwoRows
noncomputable section

def refDens : Orb → ℝ := fun _ => 3/8
def offset (u : ℝ) : ℝ := 3/4 * (1+u)
def hopping : Matrix Orb Orb ℂ := ThreeSpins.T _
def energy (u : ℝ) (s : Matrix Orb Orb ℂ) : ℝ := Partner.mueller hopping (W u) s
def pairValue (u : ℝ) (s : Matrix Orb Orb ℂ) : ℝ :=
  (trace (sᴴ * Partner.pair hopping (W u) s)).re

theorem scale_nonneg : 0 ≤ scale := Real.sqrt_nonneg _

theorem normalized : 8*scale^2*(1+ratio^2) = 3 := by
  unfold scale
  rw [Real.sq_sqrt (by positivity)]
  have : 0 < 1+ratio^2 := by positivity
  field_simp

theorem W_symm (u : ℝ) : (W u)ᵀ = W u := by
  ext x y
  simp [W, eq_comm]

theorem constant_potential (u : ℝ) (x : Orb) :
    ∑ y, W u x y * refDens y = offset u := by
  rcases x with ⟨i,j,k⟩
  fin_cases i <;> fin_cases j <;>
    simp [W, Fintype.sum_prod_type, Fin.sum_univ_two, refDens, offset] <;> ring

theorem reference_cost (u : ℝ) (r : Orb → ℝ) :
    Partner.coulomb (W u) r refDens = offset u * ∑ x, r x := by
  unfold Partner.coulomb
  rw [Finset.mul_sum]
  refine Finset.sum_congr rfl fun x _ => ?_
  rw [← constant_potential u x, Finset.sum_mul]
  exact Finset.sum_congr rfl fun y _ => by ring

theorem reference_mass : ∑ x, refDens x = 3 := by
  norm_num [refDens, Fintype.sum_prod_type, Fin.sum_univ_two]

theorem shifted_pair (u : ℝ) (ψ : Matrix Orb Orb ℂ) :
    (trace (ψᴴ * Partner.pair (hopping + Partner.pot (W u) refDens + 0) (W u) ψ)).re =
      pairValue u ψ + 2 * offset u * (trace (ψᴴ * ψ)).re := by
  have hp : Partner.pot (W u) refDens = (offset u : ℂ) • (1 : Matrix Orb Orb ℂ) := by
    ext i j
    by_cases h : i = j <;> simp [Partner.pot, constant_potential, h]
  have he : Partner.pair (hopping + Partner.pot (W u) refDens + 0) (W u) ψ =
      Partner.pair hopping (W u) ψ + (offset u : ℂ) • ψ + (offset u : ℂ) • ψ := by
    rw [hp, add_zero, Partner.pair, Partner.pair, Matrix.add_mul, Matrix.mul_add,
      smul_mul_assoc, mul_smul_comm, Matrix.one_mul, Matrix.mul_one]
    abel
  rw [he, Matrix.mul_add, Matrix.mul_add, mul_smul_comm, trace_add, trace_add, trace_smul,
    Complex.add_re, Complex.add_re, smul_eq_mul, Complex.re_ofReal_mul]
  unfold pairValue
  ring

/-- The spectral premise in `partner_floor`, with no symmetry assumption on ψ. -/
theorem partner_test {u : ℝ} (h1 : u ≤ 1) (ψ : Matrix Orb Orb ℂ) :
    (2*offset u - 2*ratio) * (trace (ψᴴ * ψ)).re ≤
      (trace (ψᴴ * Partner.pair (hopping + Partner.pot (W u) refDens + 0) (W u) ψ)).re := by
  rw [shifted_pair]
  have h : -2*ratio * (trace (ψᴴ * ψ)).re ≤ pairValue u ψ :=
    pair_floor h1 ratio_ge ratio_eq ψ
  linarith

/-- VIF's general lower bound instantiated at the uniform reference. -/
theorem via_partner {u : ℝ} (h0 : 0 ≤ u) (h1 : u ≤ 1) {s : Matrix Orb Orb ℂ}
    (hs : sᴴ = s) (hPauli : (1 - s*s).PosSemidef) (h3 : (trace (s*s)).re = 3) :
    level u ≤ energy u s := by
  have b := Partner.partner_floor hopping (W_psd h0 h1) refDens
    (show (0 : Matrix Orb Orb ℂ).PosSemidef from PosSemidef.zero) hs hPauli (partner_test h1)
  rw [h3, reference_cost, reference_mass, trace_zero, Complex.zero_re] at b
  unfold level energy
  unfold offset at b
  linarith

theorem density_mass (s : Matrix Orb Orb ℂ) :
    ∑ x, Partner.dens s x = (trace (s*s)).re := by
  simp only [Partner.dens, trace, diag, Complex.re_sum]

theorem centered_cost (u : ℝ) (r : Orb → ℝ) (hr : ∑ x, r x = 3) :
    Partner.coulomb (W u) (r-refDens) (r-refDens) =
      Partner.coulomb (W u) r r - 3 * offset u := by
  have e : Partner.coulomb (W u) (r-refDens) (r-refDens) =
      Partner.coulomb (W u) r r - Partner.coulomb (W u) r refDens -
        Partner.coulomb (W u) refDens r + Partner.coulomb (W u) refDens refDens := by
    simp only [Partner.coulomb, Pi.sub_apply, ← Finset.sum_sub_distrib, ← Finset.sum_add_distrib]
    exact Finset.sum_congr rfl fun x _ => Finset.sum_congr rfl fun y _ => by ring
  rw [e, Partner.coulomb_symm (W_symm u) refDens r, reference_cost, reference_cost, reference_mass, hr]
  ring

/-- The same exact energy as the scalar splitting, with upstream matrix arguments. -/
theorem trace_identity (u : ℝ) {s : Matrix Orb Orb ℂ} (hs : sᴴ = s) :
    2*energy u s = pairValue u s + Partner.coulomb (W u) (Partner.dens s) (Partner.dens s) := by
  unfold energy pairValue
  rw [Partner.pair_energy hopping hs (W_symm u), Partner.mueller]
  ring

theorem gap_identity (u : ℝ) {s : Matrix Orb Orb ℂ}
    (hs : sᴴ = s) (h3 : (trace (s*s)).re = 3) :
    2 * (energy u s - level u) = (pairValue u s + 6*ratio) +
      Partner.coulomb (W u) (Partner.dens s-refDens) (Partner.dens s-refDens) := by
  rw [centered_cost u _ ((density_mass s).trans h3), mul_sub, trace_identity u hs]
  unfold level offset
  ring

theorem gap_terms {u : ℝ} (h0 : 0 ≤ u) (h1 : u ≤ 1) {s : Matrix Orb Orb ℂ}
    (hs : sᴴ = s) (h3 : (trace (s*s)).re = 3) :
    0 ≤ pairValue u s + 6*ratio ∧
    0 ≤ Partner.coulomb (W u) (Partner.dens s-refDens) (Partner.dens s-refDens) := by
  constructor
  · have hh : -2*ratio * (trace (sᴴ * s)).re ≤ pairValue u s :=
      pair_floor h1 ratio_ge ratio_eq s
    rw [hs,h3] at hh
    linarith
  · let d := Partner.dens s - refDens
    have ht := Partner.coulomb_tangent (W_psd h0 h1) d 0
    have z : ∀ f, Partner.coulomb (W u) f 0 = 0 := fun f => by simp [Partner.coulomb]
    rw [z,z] at ht
    change 0 ≤ Partner.coulomb (W u) d d
    linarith

/-- Even the enlarged domain in VIF.TwoRows.three_electrons obeys this bound. -/
theorem hermitian_floor {u : ℝ} (h0 : 0 ≤ u) (h1 : u ≤ 1) {s : Matrix Orb Orb ℂ}
    (hs : sᴴ = s) (h3 : (trace (s*s)).re = 3) : level u ≤ energy u s := by
  obtain ⟨hp,hd⟩ := gap_terms h0 h1 hs h3
  linarith [gap_identity u hs h3]

def S : Matrix Orb Orb ℂ := root ratio scale
def candidate : Matrix Orb Orb ℂ := S*S

theorem S_trace : (trace (S*S)).re = 3 := root_trace normalized
theorem S_hermitian : Sᴴ = S := root_hermitian ratio scale

theorem attained (u : ℝ) : energy u S = level u := by
  have hp : pairValue u S = -2*ratio * (trace (Sᴴ * S)).re :=
    pair_saturated ratio_eq u scale S (fun _ _ => rfl)
  rw [S_hermitian, S_trace] at hp
  have hd : Partner.dens S = refDens := root_dens normalized
  have e := gap_identity u S_hermitian S_trace
  rw [hd, sub_self, show Partner.coulomb (W u) 0 0 = 0 by simp [Partner.coulomb]] at e
  linarith

/-- The admissible objects are density matrices, with no sector restrictions. -/
def Physical (γ : Matrix Orb Orb ℂ) : Prop :=
  γ.PosSemidef ∧ (1-γ).PosSemidef ∧ trace γ = 3

theorem candidate_physical : Physical candidate :=
  ⟨root_square_psd _ _, root_pauli ratio_ge normalized, root_trace_eq normalized⟩

theorem density_attained (u : ℝ) : energy u (CFC.sqrt candidate) = level u := by
  have h : CFC.sqrt candidate = S := root_sqrt ratio_ge scale_nonneg
  rw [h, attained]

theorem physical_root {γ : Matrix Orb Orb ℂ} (hγ : Physical γ) :
    (CFC.sqrt γ)ᴴ = CFC.sqrt γ ∧ (1 - CFC.sqrt γ * CFC.sqrt γ).PosSemidef ∧
    (trace (CFC.sqrt γ * CFC.sqrt γ)).re = 3 := by
  rw [CFC.sqrt_mul_sqrt_self γ hγ.1.nonneg, hγ.2.2]
  exact ⟨(CFC.sqrt_nonneg γ).posSemidef.isHermitian.eq, hγ.2.1, by norm_num⟩

/-- A single physical density realizes the minimum for the entire interval. -/
theorem minimum {u : ℝ} (h0 : 0 ≤ u) (h1 : u ≤ 1) :
    IsLeast {e : ℝ | ∃ γ : Matrix Orb Orb ℂ, Physical γ ∧
      e = Partner.mueller (ThreeSpins.T _) (W u) (CFC.sqrt γ)} (level u) := by
  refine ⟨⟨candidate, candidate_physical, (density_attained u).symm⟩, ?_⟩
  rintro _ ⟨γ, hγ, rfl⟩
  obtain ⟨hs, hp, h3⟩ := physical_root hγ
  exact via_partner h0 h1 hs hp h3

end
end Rhizo.TwoRows
