import VifGeneral.Metal

/-!
# The two real characters of an exchange applied to a VIF count

`S` is the matrix of the half-turn on one component. Its transpose equals itself,
and its square is the identity. In aligned coordinates the physical exchange acts
by swapping the two components and applying `S` to each.
-/

open Matrix VIF
namespace Rhizo.Parity
variable {n : Type} [Fintype n] [DecidableEq n]

def exchange (S : Matrix n n ℝ) := fromBlocks 0 S S 0

def mass (U V : Matrix n n ℝ) := fromBlocks U 0 0 V

/-- A diagonal mass metric must match on exchanged sites. Diagonal `S` and `U`
commute. The converse only requires that commutation and `S² = I`. -/
theorem mass_gate (S U V : Matrix n n ℝ) (sq : S * S = 1) (comm : U * S = S * U) :
    mass U V * exchange S = exchange S * mass U V ↔ U = V := by
  unfold mass exchange
  rw [fromBlocks_multiply, fromBlocks_multiply]
  constructor
  · intro h
    have e : U * S = S * V := by simpa using congrArg Matrix.toBlocks₁₂ h
    calc U = S * (S * U) := by rw [← Matrix.mul_assoc, sq, Matrix.one_mul]
         _ = S * (S * V) := by rw [← comm, e]
         _ = V := by rw [← Matrix.mul_assoc, sq, Matrix.one_mul]
  · rintro rfl
    simp [comm]

/-- Cartesian form with the two copies related by `S`. -/
def paired (A B S : Matrix n n ℝ) := fromBlocks A (B * S) (S * B) (S * A * S)

/-- The two columns of blocks are the unnormalized even and odd embeddings. -/
def columns (S : Matrix n n ℝ) := fromBlocks (1 : Matrix n n ℝ) 1 S (-S)

lemma characters (S : Matrix n n ℝ) (sq : S * S = 1) :
    exchange S * columns S = columns S * fromBlocks (1 : Matrix n n ℝ) 0 0 (-1 : Matrix n n ℝ) := by
  unfold columns exchange
  rw [fromBlocks_multiply, fromBlocks_multiply]
  simp [sq]

lemma orthogonal (S : Matrix n n ℝ) (hs : S.IsSymm) (sq : S * S = 1) :
    (Real.sqrt (1 / 2) • columns S)ᵀ * (Real.sqrt (1 / 2) • columns S) = 1 := by
  have h : (columns S)ᵀ * columns S = 1 + 1 := by
    unfold columns
    rw [fromBlocks_transpose, fromBlocks_multiply, ← fromBlocks_one, fromBlocks_add]
    simp [hs.eq, sq]
  rw [transpose_smul, Matrix.smul_mul, Matrix.mul_smul, h, smul_smul,
      Real.mul_self_sqrt (by norm_num : (0 : ℝ) ≤ 1 / 2)]
  module

lemma decompose (A B S : Matrix n n ℝ) (sq : S * S = 1) :
    paired A B S * columns S = columns S * fromBlocks (A + B) 0 0 (A - B) := by
  unfold paired columns
  rw [fromBlocks_multiply, fromBlocks_multiply]
  simp [Matrix.mul_assoc, sq, sub_eq_add_neg, mul_add, add_comm]

/-- VIF congruence converts the character transform into additive threshold counts. -/
theorem split_count (A B S : Matrix n n ℝ) (ha : A.IsSymm) (hb : B.IsSymm)
    (hs : S.IsSymm) (sq : S * S = 1) :
    LPI (paired A B S) = LPI (A + B) + LPI (A - B) := by
  let T := Real.sqrt (1 / 2) • columns S
  have ht : Tᵀ * T = 1 := orthogonal S hs sq
  have hd : paired A B S * T = T * fromBlocks (A + B) 0 0 (A - B) := by
    unfold T
    rw [Matrix.mul_smul, Matrix.smul_mul, decompose A B S sq]
  rw [← LPI_congr _ T (isUnit_of_orth ht), Matrix.mul_assoc, hd,
    ← Matrix.mul_assoc, ht, Matrix.one_mul]
  apply LPI_blocks
  · unfold Matrix.IsSymm; simp [ha.eq, hb.eq]
  · unfold Matrix.IsSymm; simp [ha.eq, hb.eq]

/-- The mass shift preserves both characters when the mass gate holds. -/
theorem shifted_count (A B S U : Matrix n n ℝ) (q : ℝ)
    (ha : A.IsSymm) (hb : B.IsSymm) (hu : U.IsSymm) (hs : S.IsSymm)
    (sq : S * S = 1) (comm : U * S = S * U) :
    LPI (paired A B S - (q ^ 2) • mass U U) =
       LPI (A + B - (q ^ 2) • U) + LPI (A - B - (q ^ 2) • U) := by
  have h : paired A B S - (q ^ 2) • mass U U = paired (A - (q ^ 2) • U) B S := by
    have e : S * U * S = U := by rw [← comm, Matrix.mul_assoc, sq, Matrix.mul_one]
    unfold paired mass
    rw [Matrix.mul_sub, Matrix.sub_mul, Matrix.mul_smul, Matrix.smul_mul, e]
    ext (i|i) (j|j) <;> simp
  have x : (A - (q ^ 2) • U).IsSymm := by unfold Matrix.IsSymm; simp [ha.eq, hu.eq]
  rw [h, split_count _ _ _ x hb hs sq, sub_add_eq_add_sub, sub_right_comm]

end Rhizo.Parity

#print axioms Rhizo.Parity.mass_gate
#print axioms Rhizo.Parity.characters
#print axioms Rhizo.Parity.split_count
#print axioms Rhizo.Parity.shifted_count
