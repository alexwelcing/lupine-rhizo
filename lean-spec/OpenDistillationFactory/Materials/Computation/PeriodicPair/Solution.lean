import OpenDistillationFactory.Materials.Computation.PeriodicPair.Challenge

namespace OpenDistillationFactory.Materials.Computation.PeriodicPair

theorem cube_equivalent (s x y z : Int) : cubeImages s x y z ↔ cubeImages 0 x y z := by
  constructor
  · rintro ⟨i,j,k,rfl,rfl,rfl⟩
    exact ⟨i+s*j, j+s*k, k, by grind, by grind, rfl⟩
  · rintro ⟨i,j,k,rfl,rfl,rfl⟩
    exact ⟨i-s*(j-s*k), j-s*k, k, by grind, by grind, rfl⟩

theorem box_equivalent (s x y z : Int) : boxImages s x y z ↔ boxImages 0 x y z := by
  constructor
  · rintro ⟨i,j,k,rfl,rfl,rfl⟩
    exact ⟨i+s*j, j, k, by grind, rfl, rfl⟩
  · rintro ⟨i,j,k,rfl,rfl,rfl⟩
    exact ⟨i-s*j, j, k, by grind, rfl, rfl⟩

private theorem shifted_square (x : Int) (hx : 0 ≤ x ∨ x ≤ -10) : 25 ≤ (5+x)*(5+x) := by
  rcases hx with h | h
  · have hp := Int.mul_nonneg h (show 0 ≤ 10+x by omega)
    grind
  · have hp := Int.mul_nonneg (show 0 ≤ -x by omega) (show 0 ≤ -(10+x) by omega)
    grind

private theorem square_nonnegative (x : Int) : 0 ≤ x*x := by
  by_cases h : 0 ≤ x
  · exact Int.mul_nonneg h h
  · have hn : 0 ≤ -x := by omega
    have hp := Int.mul_nonneg hn hn
    grind

theorem cube_minimum (s : Int) : IsMinimum (cubeImages s) 25 := by
  constructor
  · exact ⟨0,0,5,⟨0,0,0,by simp,by simp,by simp⟩,by decide⟩
  · intro x y z hz
    obtain ⟨_,_,k,_,_,rfl⟩ := hz
    have hx := square_nonnegative x
    have hy := square_nonnegative y
    have hk := shifted_square (64*k) (by omega)
    omega

theorem box_minimum (s : Int) : IsMinimum (boxImages s) 25 := by
  constructor
  · exact ⟨0,5,0,⟨-4,0,0,by simp,by simp,by simp⟩,by decide⟩
  · intro x y z hz
    obtain ⟨_,j,_,_,rfl,_⟩ := hz
    have hx := square_nonnegative x
    have hz := square_nonnegative z
    have hj := shifted_square (12*j) (by omega)
    omega

theorem cell_solution : CellClaim :=
  ⟨cube_equivalent, box_equivalent, cube_minimum, box_minimum, by decide⟩

theorem rotation_preserves_norm (p : Vec) : normSq (rotate p) = normSq p := by
  unfold normSq rotate
  grind

theorem edge_solution : EdgeClaim := by
  intro p q image translation d d'
  have eq : d' = rotate d := by
    apply Vec.ext <;> simp only [d', d, rotate, add, edge] <;> grind
  exact ⟨eq, eq ▸ rotation_preserves_norm d⟩

theorem switch_solution : SwitchClaim := by
  refine ⟨?_, ?_, ?_⟩
  · intro u v inner outer
    apply Jet.ext <;> simp [Jet.blend, Jet.quintic, Jet.mul, Jet.plus, Jet.const] <;> grind
  · intro u v inner outer
    apply Jet.ext <;> simp [Jet.blend, Jet.quintic, Jet.mul, Jet.plus, Jet.const] <;> grind
  · intro t inner outer
    simp only [Jet.blend, Jet.quintic, Jet.mul, Jet.plus, Jet.const]
    grind

theorem solution : Claim := ⟨cell_solution, edge_solution, switch_solution⟩

end OpenDistillationFactory.Materials.Computation.PeriodicPair
