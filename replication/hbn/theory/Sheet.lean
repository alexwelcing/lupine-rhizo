import VifGeneral.Rooms

/-!
# Two-sector transfer with an unchanged full count

A shifted real symmetric matrix splits into two fixed blocks. The first block acquires
negative levels and the second loses as many. Use Gökmen's theorem on each block with
opposite orientations. The two contacts may occur at the same parameter.

`true` labels the even sector and `false` the odd sector. Each rank is zero-based.
All endpoint counts, symmetry and nullity are hypotheses. No numerical solver is trusted
by these proofs, and the existence of an unrestricted matrix path makes no physical claim.
-/

open Matrix Set VIF
namespace Rhizo.Sheet

variable {n : Type} [Fintype n] [DecidableEq n]

abbrev Sectors (n : Type) := Bool → Matrix n n ℝ

/-- Recombine two blocks without cross-coupling. -/
noncomputable def whole (A : Sectors n) : Matrix (n ⊕ n) (n ⊕ n) ℝ :=
  fromBlocks (A true) 0 0 (A false)

/-- A zero-based ordered level is in the null interval of a shifted matrix. -/
def Hit (M : ℝ → Matrix n n ℝ) (j : ℕ) : Prop :=
  ∃ t ∈ Ioo (0 : ℝ) 1, negIdx (M t) ≤ j ∧ j < negIdx (M t) + zeroIdx (M t)

/-- Every rank gained by the first sector or lost by the second has to touch zero. -/
def Contacts (A B : Sectors n) (M : ℝ → Sectors n) : Prop :=
  (∀ j ∈ Ico (negIdx (A true)) (negIdx (B true)), Hit (fun t => M t true) j) ∧
  (∀ j ∈ Ico (negIdx (B false)) (negIdx (A false)), Hit (fun t => M t false) j)

/-- The full counts agree and an unconstrained nonsingular matrix path exists.
A path preserving the two blocks cannot remain nonsingular. -/
def Distinction (A B : Sectors n) : Prop :=
  LPI (whole A) = LPI (whole B) ∧
  JoinedIn (House (n ⊕ n)) (whole A) (whole B) ∧
  ¬ JoinedIn (univ.pi fun _ : Bool => House n) A B

lemma whole_count {A : Sectors n} (h : ∀ s, A s ∈ House n) :
    LPI (whole A) = LPI (A true) + LPI (A false) :=
  LPI_blocks _ _ (h true).1 (h false).1

lemma whole_gapped {A : Sectors n} (h : ∀ s, A s ∈ House n) :
    whole A ∈ House (n ⊕ n) := by
  constructor
  · unfold whole Matrix.IsSymm
    rw [fromBlocks_transpose]
    simp [(h true).1.eq, (h false).1.eq]
  · have e := congrArg (fun p : ℕ × ℕ × ℕ => p.2.1) (whole_count h)
    simpa [LPI, (h true).2, (h false).2] using e

/-- Compare connected components with and without the block constraint. -/
theorem distinguish {A B : Sectors n} (hA : ∀ s, A s ∈ House n)
    (hB : ∀ s, B s ∈ House n)
    (balance : negIdx (A true) + negIdx (A false) = negIdx (B true) + negIdx (B false))
    (gain : negIdx (A true) < negIdx (B true)) :
    Distinction A B := by
  have eq : LPI (whole A) = LPI (whole B) := by
    rw [whole_count hA, whole_count hB]
    have a := counts_sum (hA true).1
    have b := counts_sum (hA false).1
    have c := counts_sum (hB true).1
    have d := counts_sum (hB false).1
    have za := (hA true).2
    have zb := (hA false).2
    have zc := (hB true).2
    have zd := (hB false).2
    simp only [LPI, Prod.mk_add_mk, Prod.mk.injEq]
    exact ⟨balance, by omega, by omega⟩
  refine ⟨eq, (same_room (whole_gapped hA) (whole_gapped hB)).2 eq, ?_⟩
  intro path
  have e := (same_room_species (m := fun _ : Bool => n) hA hB).1 path true
  exact (Nat.ne_of_lt gain) (congrArg Prod.fst e)

omit [DecidableEq n] in
private lemma interior {M : ℝ → Matrix n n ℝ} {t : ℝ} {j : ℕ}
    (left : zeroIdx (M 0) = 0) (right : zeroIdx (M 1) = 0)
    (ht : t ∈ Icc (0 : ℝ) 1)
    (lo : negIdx (M t) ≤ j) (hi : j < negIdx (M t) + zeroIdx (M t)) :
    Hit M j := by
  have h : zeroIdx (M t) ≠ 0 := by omega
  have ht0 : 0 ≠ t := by intro e; exact h (e ▸ left)
  have ht1 : t ≠ 1 := by intro e; exact h (e.symm ▸ right)
  exact ⟨t, ⟨lt_of_le_of_ne ht.1 ht0, lt_of_le_of_ne ht.2 ht1⟩, lo, hi⟩

/-- Works for every continuous block-preserving path, including nonlinear ones. -/
theorem path_contacts {M : ℝ → Sectors n}
    (hc : ∀ s, ContinuousOn (fun t => M t s) (Icc (0 : ℝ) 1))
    (hs : ∀ s, ∀ t ∈ Icc (0 : ℝ) 1, (M t s).IsSymm)
    (h0 : ∀ s, zeroIdx (M 0 s) = 0) (h1 : ∀ s, zeroIdx (M 1 s) = 0) :
    Contacts (M 0) (M 1) M := by
  constructor
  · intro j hj
    have e : uIcc (0 : ℝ) 1 = Icc (0 : ℝ) 1 := uIcc_of_le zero_le_one
    obtain ⟨t, ht, lo, hi⟩ := path_touches (M := fun t => M t true) (a := 0) (b := 1)
      (j := j) (e.symm ▸ hc true) (e.symm ▸ hs true) (by simpa [h0] using hj.1) hj.2
    exact interior (M := fun t => M t true) (h0 true) (h1 true) (e ▸ ht) lo hi
  · intro j hj
    have e : uIcc (1 : ℝ) 0 = Icc (0 : ℝ) 1 := by
      rw [uIcc_comm, uIcc_of_le zero_le_one]
    obtain ⟨t, ht, lo, hi⟩ := path_touches (M := fun t => M t false) (a := 1) (b := 0)
      (j := j) (e.symm ▸ hc false) (e.symm ▸ hs false) (by simpa [h1] using hj.1) hj.2
    exact interior (M := fun t => M t false) (h0 false) (h1 false) (e ▸ ht) lo hi

omit [Fintype n] [DecidableEq n] in
/-- Linear interpolation of shifted endpoint matrices at a fixed force constant matrix
is exactly the affine mass-transfer pencil. -/
noncomputable def segment (A B : Sectors n) (t : ℝ) (s : Bool) : Matrix n n ℝ :=
  (1 - t) • A s + t • B s

omit [Fintype n] [DecidableEq n] in
theorem mass_pencil (K U V : Sectors n) (q t : ℝ) (s : Bool) :
    segment (fun i => K i - q • U i) (fun i => K i - q • V i) t s =
    K s - q • ((1 - t) • U s + t • V s) := by
  unfold segment
  module

/-- Two nonempty sets of forced contacts from an aggregate count that stays the same
at the endpoints. No claim that the aggregate count is constant in the interior. -/
theorem balanced_transfer {A B : Sectors n} (hA : ∀ s, A s ∈ House n)
    (hB : ∀ s, B s ∈ House n)
    (balance : negIdx (A true) + negIdx (A false) = negIdx (B true) + negIdx (B false))
    (gain : negIdx (A true) < negIdx (B true)) :
    Distinction A B ∧ Contacts A B (segment A B) ∧
    Hit (fun t => segment A B t true) (negIdx (A true)) ∧
    Hit (fun t => segment A B t false) (negIdx (B false)) := by
  have l : segment A B 0 = A := by funext s; simp [segment]
  have r : segment A B 1 = B := by funext s; simp [segment]
  have hits : Contacts A B (segment A B) := by
    have h := path_contacts (M := segment A B)
      (by intro s; unfold segment; fun_prop)
      (by
        intro s t _
        unfold segment Matrix.IsSymm
        simp [(hA s).1.eq, (hB s).1.eq])
      (by intro s; rw [l]; exact (hA s).2)
      (by intro s; rw [r]; exact (hB s).2)
    rwa [l, r] at h
  exact ⟨distinguish hA hB balance gain, hits, hits.1 _ ⟨le_rfl, gain⟩,
    hits.2 _ ⟨le_rfl, by omega⟩⟩

/-- A shifted contact is an actual generalized level when the metric is positive definite.
Here `q` has units of a generalized stiffness eigenvalue, not a wavenumber. -/
theorem generalized_contact (K : Matrix n n ℝ) (M : ℝ → Matrix n n ℝ) (q : ℝ) (j : ℕ)
    (hK : K.IsSymm) (hM : ∀ t ∈ Ioo (0 : ℝ) 1, (M t).PosDef)
    (hit : Hit (fun t => K - q • M t) j) :
    ∃ t ∈ Ioo (0 : ℝ) 1, ∃ C : Matrix n n ℝ, ∃ ε : n → ℝ,
      IsUnit C ∧ Cᵀ * M t * C = 1 ∧ Cᵀ * K * C = diagonal ε ∧
      Fintype.card {i // ε i < q} ≤ j ∧
      j < Fintype.card {i // ε i < q} + Fintype.card {i // ε i = q} ∧
      ∃ i, ε i = q := by
  obtain ⟨t, ht, lo, hi⟩ := hit
  obtain ⟨C, ε, hu, hm, hk⟩ := exists_levels K (M t) hK (hM t ht)
  have e := LPI_counts_levels K (M t) C ε q hu hm hk
  simp only [LPI, Prod.mk.injEq] at e
  change negIdx (K - q • M t) ≤ j at lo
  change j < negIdx (K - q • M t) + zeroIdx (K - q • M t) at hi
  rw [e.1] at lo
  rw [e.1, e.2.1] at hi
  refine ⟨t, ht, C, ε, hu, hm, hk, lo, hi, ?_⟩
  have hpos : 0 < Fintype.card {i // ε i = q} := by omega
  obtain ⟨⟨i, he⟩⟩ := Fintype.card_pos_iff.mp hpos
  exact ⟨i, he⟩

theorem classical_1351 {A B : Sectors (Fin 32)}
    (sa : ∀ i, (A i).IsSymm) (sb : ∀ i, (B i).IsSymm)
    (ae : LPI (A true) = (16, 0, 16)) (ao : LPI (A false) = (17, 0, 15))
    (be : LPI (B true) = (17, 0, 15)) (bo : LPI (B false) = (16, 0, 16)) :
    LPI (whole A) = (33, 0, 31) ∧ LPI (whole B) = (33, 0, 31) ∧
    Distinction A B ∧ Hit (fun t => segment A B t true) 16 ∧
    Hit (fun t => segment A B t false) 16 := by
  have ha : ∀ s, A s ∈ House (Fin 32) := by
    intro s
    refine ⟨sa s, ?_⟩
    cases s
    · exact congrArg (fun p : ℕ × ℕ × ℕ => p.2.1) ao
    · exact congrArg (fun p : ℕ × ℕ × ℕ => p.2.1) ae
  have hb : ∀ s, B s ∈ House (Fin 32) := by
    intro s
    refine ⟨sb s, ?_⟩
    cases s
    · exact congrArg (fun p : ℕ × ℕ × ℕ => p.2.1) bo
    · exact congrArg (fun p : ℕ × ℕ × ℕ => p.2.1) be
  have a : negIdx (A true) = 16 := congrArg Prod.fst ae
  have b : negIdx (A false) = 17 := congrArg Prod.fst ao
  have c : negIdx (B true) = 17 := congrArg Prod.fst be
  have d : negIdx (B false) = 16 := congrArg Prod.fst bo
  obtain ⟨dist, _, evenHit, oddHit⟩ := balanced_transfer ha hb (by omega) (by omega)
  rw [a] at evenHit
  rw [d] at oddHit
  have full : LPI (whole A) = (33, 0, 31) := by
    rw [whole_count ha, ae, ao]
    rfl
  exact ⟨full, dist.1.symm.trans full, dist, evenHit, oddHit⟩

theorem pbe_1325 {A B : Sectors (Fin 32)}
    (sa : ∀ i, (A i).IsSymm) (sb : ∀ i, (B i).IsSymm)
    (ae : LPI (A true) = (22, 0, 10)) (ao : LPI (A false) = (24, 0, 8))
    (be : LPI (B true) = (23, 0, 9)) (bo : LPI (B false) = (23, 0, 9)) :
    LPI (whole A) = (46, 0, 18) ∧ LPI (whole B) = (46, 0, 18) ∧
    Distinction A B ∧ Hit (fun t => segment A B t true) 22 ∧
    Hit (fun t => segment A B t false) 23 := by
  have ha : ∀ s, A s ∈ House (Fin 32) := by
    intro s
    refine ⟨sa s, ?_⟩
    cases s
    · exact congrArg (fun p : ℕ × ℕ × ℕ => p.2.1) ao
    · exact congrArg (fun p : ℕ × ℕ × ℕ => p.2.1) ae
  have hb : ∀ s, B s ∈ House (Fin 32) := by
    intro s
    refine ⟨sb s, ?_⟩
    cases s
    · exact congrArg (fun p : ℕ × ℕ × ℕ => p.2.1) bo
    · exact congrArg (fun p : ℕ × ℕ × ℕ => p.2.1) be
  have a : negIdx (A true) = 22 := congrArg Prod.fst ae
  have b : negIdx (A false) = 24 := congrArg Prod.fst ao
  have c : negIdx (B true) = 23 := congrArg Prod.fst be
  have d : negIdx (B false) = 23 := congrArg Prod.fst bo
  obtain ⟨dist, _, evenHit, oddHit⟩ := balanced_transfer ha hb (by omega) (by omega)
  rw [a] at evenHit
  rw [d] at oddHit
  have full : LPI (whole A) = (46, 0, 18) := by
    rw [whole_count ha, ae, ao]
    rfl
  exact ⟨full, dist.1.symm.trans full, dist, evenHit, oddHit⟩

/-- Contract for any ordered generalized level at a fixed threshold `q`. -/
def ReadsRank (j : ℕ) (X : Matrix n n ℝ) (q v : ℝ) : Prop :=
  (j < negIdx X → v < q) ∧ (negIdx X + zeroIdx X ≤ j → q < v)

omit [DecidableEq n] in
/-- A separate conclusion from continuity of ranked levels. This equality need not
occur at `q`. The assumption is continuity of the two ordered eigenvalue curves,
not of any chosen eigenvectors, and the conclusion does not label a normal mode. -/
theorem parity_degeneracy {A B : Sectors n} (q : ℝ) (j k : ℕ) (f g : ℝ → ℝ)
    (hf : ContinuousOn f (Icc (0 : ℝ) 1)) (hg : ContinuousOn g (Icc (0 : ℝ) 1))
    (fa : ReadsRank j (A true) q (f 0)) (ga : ReadsRank k (A false) q (g 0))
    (fb : ReadsRank j (B true) q (f 1)) (gb : ReadsRank k (B false) q (g 1))
    (a : negIdx (A true) + zeroIdx (A true) ≤ j) (b : k < negIdx (A false))
    (c : j < negIdx (B true)) (d : negIdx (B false) + zeroIdx (B false) ≤ k) :
    ∃ t ∈ Ioo (0 : ℝ) 1, f t = g t := by
  have l : g 0 - f 0 < 0 := sub_neg.mpr ((ga.1 b).trans (fa.2 a))
  have r : 0 < g 1 - f 1 := sub_pos.mpr ((fb.1 c).trans (gb.2 d))
  obtain ⟨t, ht, h⟩ := intermediate_value_Icc (zero_le_one : (0 : ℝ) ≤ 1) (hg.sub hf)
    (show (0 : ℝ) ∈ Icc ((g - f) 0) ((g - f) 1) from ⟨l.le, r.le⟩)
  change g t - f t = 0 at h
  have ht0 : 0 ≠ t := by intro e; rw [← e] at h; exact l.ne h
  have ht1 : t ≠ 1 := by intro e; rw [e] at h; exact r.ne' h
  exact ⟨t, ⟨lt_of_le_of_ne ht.1 ht0, lt_of_le_of_ne ht.2 ht1⟩, (sub_eq_zero.mp h).symm⟩

end Rhizo.Sheet

#print axioms Rhizo.Sheet.distinguish
#print axioms Rhizo.Sheet.path_contacts
#print axioms Rhizo.Sheet.mass_pencil
#print axioms Rhizo.Sheet.balanced_transfer
#print axioms Rhizo.Sheet.generalized_contact
#print axioms Rhizo.Sheet.classical_1351
#print axioms Rhizo.Sheet.pbe_1325
#print axioms Rhizo.Sheet.parity_degeneracy
