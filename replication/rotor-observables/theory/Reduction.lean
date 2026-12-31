import VifGeneral.Metal

/-!
# Eliminate coordinates whose masses do not change

At a fixed wavenumber `q` the shifted passive block is constant along the mass path.
Its contribution to the negative count must be retained even when it is indefinite.
All matrices here are already reindexed with the changing coordinates first.
-/

open Matrix VIF
namespace Rhizo.MassReduction

structure Blocks (a p : Type) where
  active : Matrix a a ℝ
  coupling : Matrix a p ℝ
  passive : Matrix p p ℝ
  first : Matrix a a ℝ
  last : Matrix a a ℝ
  mass : Matrix p p ℝ
  ha : active.IsSymm
  hp : passive.IsSymm
  hf : first.IsSymm
  hl : last.IsSymm
  hm : mass.IsSymm

namespace Blocks
variable {a p : Type} (X : Blocks a p)

noncomputable def mix (t : ℝ) := (1 - t) • X.first + t • X.last

/-- Fixed stiffness minus squared wavenumber times the varying mass matrix. -/
noncomputable def pencil (q t : ℝ) : Matrix (a ⊕ p) (a ⊕ p) ℝ :=
  fromBlocks X.active X.coupling X.couplingᵀ X.passive -
    (q ^ 2) • fromBlocks (X.mix t) 0 0 X.mass

noncomputable def fixed (q : ℝ) := X.passive - (q ^ 2) • X.mass

lemma pencil_blocks (q t : ℝ) :
    X.pencil q t =
      fromBlocks (X.active - (q ^ 2) • X.mix t) X.coupling X.couplingᵀ (X.fixed q) := by
  ext (i|i) (j|j) <;> simp [pencil, fixed]

variable [Fintype a] [DecidableEq a] [Fintype p] [DecidableEq p]

/-- The correction can be precomputed once for the entire path at fixed `q`. -/
noncomputable def reduced (q t : ℝ) : Matrix a a ℝ :=
  (X.active - X.coupling * (X.fixed q)⁻¹ * X.couplingᵀ) - (q ^ 2) • X.mix t

/-- Apply Gökmen's elimination theorem at every real parameter.
The fixed block need only be invertible. Its inertia is added exactly once. -/
theorem counts (q : ℝ) (hu : IsUnit (X.fixed q)) (t : ℝ) :
    LPI (X.pencil q t) = LPI (X.reduced q t) + LPI (X.fixed q) := by
  have hupp : (X.active - (q ^ 2) • X.mix t).IsSymm := by
    unfold mix Matrix.IsSymm
    simp [X.ha.eq, X.hf.eq, X.hl.eq]
  have hlow : (X.fixed q).IsSymm := by
    unfold fixed Matrix.IsSymm
    simp [X.hp.eq, X.hm.eq]
  rw [pencil_blocks, LPI_eliminate _ _ _ hupp hlow hu]
  unfold reduced
  rw [sub_right_comm X.active]

/-- The full nullity is preserved even at a threshold contact. -/
theorem nullity (q : ℝ) (hu : IsUnit (X.fixed q)) (t : ℝ) :
    zeroIdx (X.pencil q t) = zeroIdx (X.reduced q t) := by
  have z : zeroIdx (X.fixed q) = 0 := by
    rw [zeroIdx, rank_of_isUnit _ hu, Nat.sub_self]
  have all := congrArg (fun x : ℕ × ℕ × ℕ => x.2.1) (X.counts q hu t)
  simpa [LPI, z] using all

end Blocks

/-- For paired H/D exchange, each 39-coordinate sector has six active coordinates. -/
theorem sector_query (X : Blocks (Fin 6) (Fin 33)) (q : ℝ) (hu : IsUnit (X.fixed q)) (t : ℝ) :
    negIdx (X.pencil q t) = negIdx (X.reduced q t) + negIdx (X.fixed q) :=
  congrArg Prod.fst (X.counts q hu t)

/-- When the sector split is unavailable the coupled 78-coordinate calculation
can still eliminate 66 passive coordinates. -/
theorem coupled_query (X : Blocks (Fin 12) (Fin 66)) (q : ℝ) (hu : IsUnit (X.fixed q)) (t : ℝ) :
    negIdx (X.pencil q t) = negIdx (X.reduced q t) + negIdx (X.fixed q) :=
  congrArg Prod.fst (X.counts q hu t)

end Rhizo.MassReduction

#print axioms Rhizo.MassReduction.Blocks.counts
#print axioms Rhizo.MassReduction.Blocks.nullity
#print axioms Rhizo.MassReduction.sector_query
#print axioms Rhizo.MassReduction.coupled_query
