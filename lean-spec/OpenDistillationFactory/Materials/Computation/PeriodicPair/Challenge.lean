import Std

/-!
# Exact checks for the periodic pair in Distill's i-PI driver

This file states the reference independently from the proofs. The split and the
fixed-image identity follow the ideas in constantterm/gln at 2e2c0bfdd88e
(comparator.json and GaussianModel/Foundations/LinearAlgebra/Basic.lean,
`Mat.app_natural`). The formulas below are local specifications. They need only
Std and make no assumption about any of the number-theory results.

The units for the integer fixtures are ¼ Å. Both cells are specified by their
rows, with s an integer shear. The first pair has displacement (0,0,5) in a
cell with rows (64,0,0), (64s,64,0), (0,64s,64). The second has displacement
(64,5,0) in a cell with rows (16,0,0), (16s,12,0), (0,0,16).

The rational formulas idealize the fixed-image displacement and the
quintic blend in `distill/src/ipi_driver.rs` (`evaluate_builtin_certified_fp64`).
They do not verify a search algorithm, floating point, or potential accuracy.
-/

namespace OpenDistillationFactory.Materials.Computation.PeriodicPair

def cubeImages (s x y z : Int) : Prop :=
  ∃ i j k : Int, x = 64*i + 64*s*j ∧ y = 64*j + 64*s*k ∧ z = 5 + 64*k

def boxImages (s x y z : Int) : Prop :=
  ∃ i j k : Int, x = 64 + 16*i + 16*s*j ∧ y = 5 + 12*j ∧ z = 16*k

def IsMinimum (images : Int → Int → Int → Prop) (q : Int) : Prop :=
  (∃ x y z, images x y z ∧ x*x + y*y + z*z = q) ∧
  (∀ x y z, images x y z → q ≤ x*x + y*y + z*z)

/-- Compare squared distances after clearing the denominators of ¼ Å and 1.45 Å. -/
def CellClaim : Prop :=
  (∀ s x y z, cubeImages s x y z ↔ cubeImages 0 x y z) ∧
  (∀ s x y z, boxImages s x y z ↔ boxImages 0 x y z) ∧
  (∀ s, IsMinimum (cubeImages s) 25) ∧
  (∀ s, IsMinimum (boxImages s) 25) ∧
  ((25 : Int) * 100^2 < 145^2 * 4^2)

@[ext] structure Vec where
  x : Rat
  y : Rat
  z : Rat

def add (a b : Vec) : Vec := ⟨a.x+b.x, a.y+b.y, a.z+b.z⟩

/-- The image offset is a fixed vector in the cell, so only the atoms translate. -/
def edge (p q image : Vec) : Vec :=
  ⟨q.x-p.x+image.x, q.y-p.y+image.y, q.z-p.z+image.z⟩

/-- Exact 3-4-5 rotation used in the overlap regression. -/
def rotate (p : Vec) : Vec := ⟨(4*p.x-3*p.y)/5, (3*p.x+4*p.y)/5, p.z⟩

def normSq (p : Vec) : Rat := p.x^2 + p.y^2 + p.z^2

def EdgeClaim : Prop :=
  ∀ p q image translation,
    let d := edge p q image
    let d' := edge (add (rotate p) translation) (add (rotate q) translation) (rotate image)
    d' = rotate d ∧ normSq d' = normSq d

/-- A radial function's value, first and second derivatives at one point.
The operations below apply the sum and product rules to the supplied data. -/
@[ext] structure Jet where
  value : Rat
  first : Rat
  second : Rat

namespace Jet

def const (a : Rat) : Jet := ⟨a, 0, 0⟩

def plus (a b : Jet) : Jet := ⟨a.value+b.value, a.first+b.first, a.second+b.second⟩

def mul (a b : Jet) : Jet :=
  ⟨a.value*b.value, a.first*b.value + a.value*b.first,
   a.second*b.value + 2*a.first*b.first + a.value*b.second⟩

/-- t is the normalized radius inside the switch interval. Its first derivative
in the affine interval is the inverse span. -/
def quintic (t : Jet) : Jet :=
  ((t.mul t).mul t).mul ((const 10).plus (t.mul ((const (-15)).plus ((const 6).mul t))))

def blend (t inner outer : Jet) : Jet :=
  let s := quintic t
  let complement := (const 1).plus ((const (-1)).mul s)
  (complement.mul inner).plus (s.mul outer)

end Jet

/-- Match both endpoint jets and the interior product-rule correction. -/
def SwitchClaim : Prop :=
  (∀ u v inner outer, Jet.blend ⟨0,u,v⟩ inner outer = inner) ∧
  (∀ u v inner outer, Jet.blend ⟨1,u,v⟩ inner outer = outer) ∧
  (∀ t inner outer : Jet,
    let x := t.value
    let s := x*x*x * (10 + x * (-15 + 6*x))
    let ds := 30*x*x*(1-x)*(1-x)*t.first
    (Jet.blend t inner outer).first =
      (1-s)*inner.first + s*outer.first + ds*(outer.value-inner.value))

def Claim : Prop := CellClaim ∧ EdgeClaim ∧ SwitchClaim

end OpenDistillationFactory.Materials.Computation.PeriodicPair
