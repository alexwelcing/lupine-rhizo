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

## Lean

Both files need Lean v4.34.1 and Mathlib `d13f23b723b8a846827a245b89c10fc7d3f11612`. Make an empty
folder with that `lean-toolchain` and this `lakefile.toml`:

```toml
name = "externalmath"

[leanOptions]
autoImplicit = false

[[require]]
name = "mathlib"
git = "https://github.com/leanprover-community/mathlib4"
rev = "d13f23b723b8a846827a245b89c10fc7d3f11612"

[[lean_lib]]
name = "ForMathlib"
leanOptions = {maxSynthPendingDepth = 3}

[[lean_lib]]
name = "OAI"

[[lean_lib]]
name = "Checks"
```

Link `ForMathlib` to the folder of that name in a gln checkout (`9924a35`) and `OAI` to `lean/OAI` in
an openai/math checkout (`a2bbc6f`). Copy the two `.lean` files into `Checks/`. Then:

```sh
lake exe cache get
lake build Checks.EwaldIdentity      # under a minute
lake build Checks.TorusFloor         # about 40 minutes on four cores
python ewald_numeric.py              # the same identity, in floating point, on a skewed cell
```

Each Lean file ends with `#print axioms`. Both should report only `propext`, `Classical.choice` and
`Quot.sound`.

## Sources

- openai/math, family 354: *The Isoperimetric Conjecture for the Cubic Flat Three-Torus*. Apache-2.0.
- constantterm/gln: `ForMathlib/Analysis/Fourier/LatticePoissonSummation.lean`. Apache-2.0.

No source file from either project is copied here.
