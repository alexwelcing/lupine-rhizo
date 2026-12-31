import Minimum
import Characterization

/-!
# A necessary and sufficient equality test on physical densities
The gauge is fixed by the continuous functional calculus square root.
No choice of eigenbasis or factorization is required.
-/
open VIF VIF.TwoRows Matrix
open scoped ComplexOrder MatrixOrder Matrix.Norms.L2Operator
namespace Rhizo.TwoRows

/-- The column sums of the density are 3/2, and below unit repulsion
each of the two sites per column must separately have density 3/4. -/
def Balanced (u : ℝ) (d : Orb → ℝ) : Prop :=
  (∀ i, site d i 0 + site d i 1 = 3/2) ∧
  (u < 1 → ∀ i j, site d i j = 3/4)

theorem equality_iff {u : ℝ} (h0 : 0 ≤ u) (h1 : u ≤ 1) {s : Matrix Orb Orb ℂ}
    (hs : sᴴ = s) (h3 : (trace (s*s)).re = 3) :
    energy u s = level u ↔ InPairKernel ratio u s ∧ Balanced u (Partner.dens s) := by
  obtain ⟨hp, hd⟩ := gap_terms h0 h1 hs h3
  have gap := gap_identity u hs h3
  have k : pairValue u s + 6*ratio = 0 ↔ InPairKernel ratio u s := by
    rw [← pair_eq_iff h1 ratio_ge ratio_eq, hs, h3]
    unfold pairValue hopping
    rw [hs]
    constructor <;> intro h <;> linarith
  have c : Partner.coulomb (W u) (Partner.dens s-refDens) (Partner.dens s-refDens) = 0 ↔
      Balanced u (Partner.dens s) := by
    rw [coulomb_eq h0 h1, Balanced]
    simp only [site, Pi.sub_apply, refDens]
    constructor
    · rintro ⟨a,b⟩
      exact ⟨fun i => by linarith [a i], fun hu i j => by linarith [b hu i j]⟩
    · rintro ⟨a,b⟩
      exact ⟨fun i => by linarith [a i], fun hu i j => by linarith [b hu i j]⟩
  rw [← k, ← c, ← add_eq_zero_iff_of_nonneg hp hd, ← gap]
  constructor <;> intro h <;> linarith

theorem minimizer_iff {u : ℝ} (h0 : 0 ≤ u) (h1 : u ≤ 1)
    {γ : Matrix Orb Orb ℂ} (hγ : Physical γ) :
    Partner.mueller (ThreeSpins.T _) (W u) (CFC.sqrt γ) = level u ↔
      InPairKernel ratio u (CFC.sqrt γ) ∧ Balanced u (fun x => (γ x x).re) := by
  obtain ⟨hs, -, h3⟩ := physical_root hγ
  have e := equality_iff h0 h1 hs h3
  have d : Partner.dens (CFC.sqrt γ) = fun x => (γ x x).re := by
    funext x
    rw [Partner.dens, CFC.sqrt_mul_sqrt_self γ hγ.1.nonneg]
  rw [d] at e
  exact e

end Rhizo.TwoRows
