import OpenDistillationFactory
import LupineEvidence

/-!
# Axiom audit

Checks the "zero new axioms" house rule, which `lake build` and `check_no_sorry.sh` do not:
a file that declares `axiom foo : ...` and proves theorems from it passes both.

Run from `lean-spec/` after `lake build`:

    lake env lean scripts/AxiomAudit.lean

Exit status is non-zero when a theorem in our two libraries rests on anything other than Lean's
three standard axioms or compiled evaluation (`native_decide`), or when one of our modules declares
an axiom of its own. An unfinished proof shows up here as `sorryAx`.

`native_decide` is allowed but counted, because it trusts Lean's compiler as well as its kernel.
Lean records each use as an axiom named `<theorem>._native.native_decide.ax_…`, so the check is by
name. Modules that the two library roots do not import are not covered.
-/

open Lean Elab Command

namespace LupineAxiomAudit

/-- The axioms Mathlib itself uses. -/
def standardAxioms : List Name := [``propext, ``Classical.choice, ``Quot.sound]

/-- Axioms Lean generates when a proof trusts compiled evaluation. -/
def isCompiledEvaluation (ax : Name) : Bool := ax.components.contains `_native

def isOurs (module : Name) : Bool :=
  (`OpenDistillationFactory).isPrefixOf module || (`LupineEvidence).isPrefixOf module

run_cmd liftTermElabM do
  let env ← getEnv
  let modules := env.header.moduleNames
  let mut compiled : Nat := 0
  let mut problems : Array MessageData := #[]
  for (name, info) in env.constants.map₁.toList do
    let some idx := env.getModuleIdxFor? name | continue
    let module := modules[idx.toNat]!
    unless isOurs module do continue
    match info with
    | .axiomInfo _ =>
      unless isCompiledEvaluation name do
        problems := problems.push m!"{module} declares the axiom {name}"
    | .thmInfo _ =>
      if name.isInternalDetail then continue
      let extra := (← collectAxioms name).filter (!standardAxioms.contains ·)
      if extra.any isCompiledEvaluation then compiled := compiled + 1
      for ax in extra do
        unless isCompiledEvaluation ax do
          problems := problems.push m!"{name} ({module}) rests on {ax}"
    | _ => continue
  unless problems.isEmpty do
    throwError "axiom audit failed:\n{MessageData.joinSep problems.toList "\n"}"
  logInfo m!"axiom audit passed: every theorem rests on {standardAxioms}, \
    except {compiled} that also trust compiled evaluation (native_decide)"

end LupineAxiomAudit
