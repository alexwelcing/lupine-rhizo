import Mathlib

/-!
# Three electrons in eight orbitals

Order the orbitals by 4·row + 2·spin + column. An increasing triple labels
one exterior basis vector. A hop flips only the last bit of an orbital,
moving it to an adjacent position in orbital order. An allowed move cannot
cross a spectator, so the deletion and insertion signs cancel.
-/

namespace Rhizo.TwoRows.Fock
abbrev State := Fin 56
abbrev Triple := Fin 8 × Fin 8 × Fin 8

/-- Colexicographic order, last orbital compared first. -/
def triple : State → Triple :=
  ![(0,1,2), (0,1,3), (0,2,3), (1,2,3), (0,1,4), (0,2,4), (1,2,4),
    (0,3,4), (1,3,4), (2,3,4), (0,1,5), (0,2,5), (1,2,5), (0,3,5),
    (1,3,5), (2,3,5), (0,4,5), (1,4,5), (2,4,5), (3,4,5), (0,1,6),
    (0,2,6), (1,2,6), (0,3,6), (1,3,6), (2,3,6), (0,4,6), (1,4,6),
    (2,4,6), (3,4,6), (0,5,6), (1,5,6), (2,5,6), (3,5,6), (4,5,6),
    (0,1,7), (0,2,7), (1,2,7), (0,3,7), (1,3,7), (2,3,7), (0,4,7),
    (1,4,7), (2,4,7), (3,4,7), (0,5,7), (1,5,7), (2,5,7), (3,5,7),
    (4,5,7), (0,6,7), (1,6,7), (2,6,7), (3,6,7), (4,6,7), (5,6,7)]

/-- The number of preceding triples is a + choose(b,2) + choose(c,3). -/
def rank (t : Triple) : ℕ :=
  t.1.val + t.2.1.val.choose 2 + t.2.2.val.choose 3

theorem sorted : ∀ p : State, (triple p).1 < (triple p).2.1 ∧
    (triple p).2.1 < (triple p).2.2 := by decide +kernel

theorem rank_triple : ∀ p : State, rank (triple p) = p.val := by decide +kernel

theorem no_duplicates : Function.Injective triple := by
  intro p q h
  apply Fin.ext
  rw [← rank_triple p, ← rank_triple q, h]

theorem coverage : ∀ a b c : Fin 8, a < b → b < c →
    triple ⟨rank (a,b,c) % 56, Nat.mod_lt _ (by decide)⟩ = (a,b,c) := by
  decide +kernel

private def count (f : Fin 8 → Fin 8 → ℕ) (t : Triple) :=
  f t.1 t.2.1 + f t.1 t.2.2 + f t.2.1 t.2.2

/-- Count unordered pairs at the same site, regardless of spin. -/
def same (p : State) : ℕ :=
  count (fun a b => if a.val % 2 = b.val % 2 ∧ a.val / 4 = b.val / 4 then 1 else 0) (triple p)

/-- Count unordered pairs in facing sites of the same column. -/
def facing (p : State) : ℕ :=
  count (fun a b => if a.val % 2 = b.val % 2 ∧ a.val / 4 ≠ b.val / 4 then 1 else 0) (triple p)

private def hop (a b : Fin 8) : Bool :=
  a.val / 2 == b.val / 2 && a.val % 2 != b.val % 2

/-- A single allowed column hop at fixed spin and row. -/
def edge (p q : State) : Prop :=
  let x := triple p
  let y := triple q
  (hop x.1 y.1 ∧ x.2 = y.2) ∨
  (x.1 = y.1 ∧ hop x.2.1 y.2.1 ∧ x.2.2 = y.2.2) ∨
  (x.1 = y.1 ∧ x.2.1 = y.2.1 ∧ hop x.2.2 y.2.2)

instance (p q : State) : Decidable (edge p q) := by unfold edge; infer_instance

private def doubled (p : State) : Bool :=
  let x := triple p
  x.1.val / 2 == x.2.1.val / 2 || x.2.1.val / 2 == x.2.2.val / 2

/-- Classes 0–2 use distinct channels. Classes 3 and 4 have a doubled channel. -/
def kind (p : State) : Fin 5 :=
  if doubled p then (if same p = 1 then 3 else 4)
  else if facing p = 2 then 0 else if same p = 1 then 1 else 2

theorem costs : ∀ p : State,
    (same p, facing p) = ![(1,2),(1,0),(0,1),(1,0),(0,1)] (kind p) := by
  decide +kernel

theorem edge_symm : ∀ p q : State, edge p q ↔ edge q p := by
  decide +kernel

def neighbors (p : State) (j : Fin 5) :=
  (Finset.univ.filter fun q => edge p q ∧ kind q = j).card

theorem census : ∀ p : State,
    (neighbors p 0, neighbors p 1, neighbors p 2, neighbors p 3, neighbors p 4) =
    ![(0,1,2,0,0),(1,0,2,0,0),(1,1,1,0,0),(0,0,0,1,0),(0,0,0,0,1)] (kind p) := by
  decide +kernel

theorem has_split : ∃ p : State, kind p = 2 := by decide +kernel

end Rhizo.TwoRows.Fock
