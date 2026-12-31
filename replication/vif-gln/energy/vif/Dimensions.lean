import Characterization

/-!
# Complex dimension of the equality space

Assign a free complex amplitude to each permitted ordered pair of channels.
The off-diagonal column entry reads this amplitude back, giving injectivity.
These dimensions count pair states before any density constraints.
-/

open Matrix VIF VIF.TwoRows
namespace Rhizo.TwoRows
noncomputable section

private abbrev FreePair (u : ℝ) :=
  {p : PairChannel × PairChannel // p.1.1 = p.2.1 ∨ u = 1}

private def embed (c u : ℝ) : (FreePair u → ℂ) →ₗ[ℂ] Matrix Orb Orb ℂ where
  toFun a := Matrix.of fun x y =>
    if h : x.2.1 = y.2.1 ∨ u = 1 then
      (if x.1 = y.1 then (c : ℂ) else 1) * a ⟨(x.2,y.2), h⟩
    else 0
  map_add' a b := by
    apply Matrix.ext
    intro x y
    simp only [of_apply, Matrix.add_apply, Pi.add_apply]
    split <;> simp [mul_add]
  map_smul' r a := by
    apply Matrix.ext
    intro x y
    simp only [of_apply, Matrix.smul_apply, Pi.smul_apply, RingHom.id_apply, smul_eq_mul]
    split <;> simp [mul_left_comm]

private theorem embed_injective (c u : ℝ) : Function.Injective (embed c u) := by
  intro a b h
  funext p
  have e := congrArg (fun ψ : Matrix Orb Orb ℂ => ψ (0,p.val.1) (1,p.val.2)) h
  simpa [embed, p.property] using e

/-- The complex subspace obtained by filling all allowed channel blocks. -/
def pairSpace (c u : ℝ) : Submodule ℂ (Matrix Orb Orb ℂ) := LinearMap.range (embed c u)

theorem mem_pairSpace (c u : ℝ) (ψ : Matrix Orb Orb ℂ) :
    ψ ∈ pairSpace c u ↔ InPairKernel c u ψ := by
  constructor
  · rintro ⟨a, rfl⟩ i j
    by_cases h : i.1 = j.1 ∨ u = 1
    · rcases h with h | h <;> simp [embed, h]
    · simp [embed, h]
  · intro h
    refine ⟨fun p => ψ (0,p.val.1) (1,p.val.2), ?_⟩
    apply Matrix.ext
    rintro ⟨x,i⟩ ⟨y,j⟩
    obtain ⟨ha, hd, he, hw⟩ := h i j
    by_cases h' : i.1 = j.1 ∨ u = 1
    · fin_cases x <;> fin_cases y <;> simp [embed, h', ha, hd, he]
    · have hz : ψ (0,i) (1,j) = 0 := by tauto
      fin_cases x <;> fin_cases y <;> simp [embed, h', ha, hd, he, hz]

/-- The subspace is exactly the set of pair states attaining the floor. -/
theorem pair_eq_iff_mem {u c : ℝ} (h1 : u ≤ 1) (hc : 1 ≤ c) (he : 2*c^2 = c + 2)
    (ψ : Matrix Orb Orb ℂ) :
    (trace (ψᴴ * Partner.pair (ThreeSpins.T _) (W u) ψ)).re =
      -2*c * (trace (ψᴴ * ψ)).re ↔ ψ ∈ pairSpace c u := by
  rw [pair_eq_iff h1 hc he, mem_pairSpace]

/-- The complex dimension doubles exactly at unit repulsion. -/
theorem pair_dimension (c u : ℝ) :
    Module.finrank ℂ (pairSpace c u) = if u = 1 then 16 else 8 := by
  classical
  unfold pairSpace
  rw [LinearMap.finrank_range_of_inj (embed_injective c u), Module.finrank_pi]
  unfold FreePair
  rw [Fintype.card_subtype]
  by_cases h : u = 1
  · simp [h, PairChannel]
  · simp only [h, or_false, ite_false]
    decide +kernel

end
end Rhizo.TwoRows
