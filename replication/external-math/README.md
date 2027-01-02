# External mathematics, checked against our own code

This is the code behind the
[evaluation of constantterm/gln and openai/math](../../docs/reviews/gln-openai-math-evaluation-2027-01-02.md)
of 2 January 2027. Nothing here is part of the engine.

## Interface floor

```sh
cd interface-floor
cargo run --release                                    # known shapes, random regions, a broken-mesh control
python interface_inventory.py                          # least share of a cubic cell near an interface

g++ -O3 -march=native -ffast-math -o lj lj.cpp         # Lennard-Jones liquid and vapour
mkdir runs
for v in 0.09 0.24 0.45; do for seed in 1 2; do
  ./lj $v 20 0.75 400000 $seed runs/traj_${v}_${seed}.txt
done; done                                             # 2 to 20 minutes each on one core
cargo run --release -- runs/traj_*.txt                 # measured area against the floor, and observed shape
python interface_inventory.py runs 128                 # measured interface share against its floor
```

`cargo run` uses the splatting and meshing code in `distill/crates/lupine-atomistic`. It computes the
enclosed volume separately, so area and volume do not share a bug. The Python script needs NumPy.

## Lattice constants

`madelung_reference.py` computes the reference values in `distill/crates/lupine-atomistic/tests/ewald.rs`
to 22 digits without Ewald summation. It needs mpmath.

## Lean

The proof that the Ewald energy does not depend on its split is part of `lean-spec`, in
`OpenDistillationFactory/Materials/Theory/EwaldSplit.lean`.

`lean/TorusFloor.lean` needs openai/math, which uses Lean v4.34.1 and Mathlib
`d13f23b723b8a846827a245b89c10fc7d3f11612`. Make an empty folder with that `lean-toolchain` and this
`lakefile.toml`:

```toml
name = "externalmath"

[leanOptions]
autoImplicit = false

[[require]]
name = "mathlib"
git = "https://github.com/leanprover-community/mathlib4"
rev = "d13f23b723b8a846827a245b89c10fc7d3f11612"

[[lean_lib]]
name = "OAI"

[[lean_lib]]
name = "Checks"
```

Link `OAI` to `lean/OAI` in an openai/math checkout (`a2bbc6f`), and copy `TorusFloor.lean` into
`Checks/`. Then:

```sh
lake exe cache get
lake build Checks.TorusFloor         # about 40 minutes on four cores
```

It ends with `#print axioms`, which should report only `propext`, `Classical.choice` and `Quot.sound`.

## Sources

- openai/math, family 354: *The Isoperimetric Conjecture for the Cubic Flat Three-Torus*. Apache-2.0.

No source file from openai/math is copied here.
