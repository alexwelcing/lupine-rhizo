#!/bin/sh
# Check only the exact periodic-pair contract, offline after installing Lean.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^leanprover\/lean4:v//p' lean-toolchain | tr -d '\r')
case "$(lean --version)" in
  "Lean (version $version,"*) ;;
  *) echo "Expected Lean $version from lean-spec/lean-toolchain" >&2; exit 1 ;;
esac
dir=OpenDistillationFactory/Materials/Computation/PeriodicPair
sh scripts/check_no_sorry.sh "$dir"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
mkdir -p "$out/$dir"
# Never resolve an old project object in place of the fresh challenge.
export LEAN_PATH="$out"
for name in Challenge Solution; do
  lean -DwarningAsError=true -o "$out/$dir/$name.olean" "$dir/$name.lean"
done
lean -DwarningAsError=true --stdin <<'LEAN'
import OpenDistillationFactory.Materials.Computation.PeriodicPair.Solution
import Lean.Elab.Command
import Lean.Util.CollectAxioms
open OpenDistillationFactory.Materials.Computation.PeriodicPair

example : Claim := solution

run_cmd do
  let allowed := #[``propext, ``Classical.choice, ``Quot.sound]
  for ax in ← Lean.collectAxioms ``solution do
    unless allowed.contains ax do
      throwError "Unexpected axiom {ax}"

#print axioms solution
LEAN
