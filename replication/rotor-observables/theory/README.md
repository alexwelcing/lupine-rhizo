# Rebuilding the conditional proofs

[Why Gökmen’s VIF work changes the prediction](SINAN.md) · [Molecular study](../README.md) · [Axiom and source receipt](audit.json)

These files import [Sinan Gökmen’s `vif-lean`](https://github.com/SinanGokmen/vif-lean/tree/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd). We compiled the required upstream modules from that revision with Lean 4.35.0 and the pinned mathlib. We then compiled the extensions here and repeated the local checks against the saved axiom reports. The axiom queries returned only `propext`, `Classical.choice` and `Quot.sound`. The scope is the dependency chain recorded in [audit.json](audit.json). The [upstream license](LICENSE-VIF) accompanies the source references.

| File | What the result needs | What follows |
|---|---|---|
| [Parity.lean](Parity.lean) | Two matched blocks, a symmetric involution, commuting mass and half-turn matrices | The two characters separate the paired pencil and their counts add. For diagonal masses, exchange symmetry requires matching masses on corresponding sites. |
| [SectorTransfer.lean](SectorTransfer.lean) | Real symmetric endpoint blocks, nonsingular at the threshold, opposite changes of negative index | The full endpoints admit an unrestricted gapped deformation. No blockwise gapped path joins them. Each affected ordered level meets the threshold on every continuous path that keeps the blocks. At the 672 cm⁻¹ example the rank is 14 in each sector, counting from zero. |
| [Reduction.lean](Reduction.lean) | Coordinates ordered active first, fixed threshold, invertible passive block | The Schur complement preserves the full nullity and gives the full negative index after adding the passive index. |
| [FrequencySum.lean](FrequencySum.lean) | Nonnegative wavenumbers, a complete mass-orthonormal generalized eigenbasis and a common upper cutoff | The difference of harmonic zero-point sums equals the reversed difference of counting areas times the physical conversion factor. |

The symbol `q` in `SectorTransfer.mass_pencil` and `generalized_contact` denotes a generalized eigenvalue threshold, which equals $672^2$ for the chosen wavenumber in the converted units. The functions in `Parity` and `MassReduction` take the wavenumber as input and square it explicitly. The proof of `parity_degeneracy` assumes continuous ordered level curves and their endpoint rank semantics. It makes no prediction about overlap of eigenvectors or uniqueness.

## Offline check with Python

From this directory, run

```sh
python -B check_proofs.py
```

This checks local source digests, the declaration queries and the recorded axiom sets. It also recounts variations in the four leading-minor sign traces from [certificate.json](../certificate.json) and compares them with the hypotheses used in `rotor_672`. It reports `reran_lean` as false. The [exact calculation](../exact.py) checks the matrix arithmetic separately.

## Rebuild from the pinned source

Use a new directory for the dependency checkout. The commands assume Git, Python 3.12 and elan with the pinned Lean toolchain available. The initial cache download requires network access and substantial disk space. Work from this directory in a POSIX shell.

```sh
study=$(pwd)
tmp=$(mktemp -d)
git clone --no-checkout https://github.com/SinanGokmen/vif-lean.git "$tmp/vif-lean"
git -C "$tmp/vif-lean" checkout --detach 7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd
cd "$tmp/vif-lean/lean"
lake exe cache get
lake build VifGeneral.Roads
lake env python -B "$study/check_proofs.py" --checkout "$tmp/vif-lean" --lean
```

`VifGeneral.Roads` brings in the complete upstream dependency chain needed here. The final command checks the pinned upstream source files and invokes Lean separately on each local file. Both `checked_upstream_source` and `reran_lean` should be true. To inspect the raw Lean output for the main theorem run `lake env lean "$study/SectorTransfer.lean"`.

## Scope of the audit

The proof assistant checks implications in exact real arithmetic. It does not evaluate an xTB or PBE model, certify the floating-point implementation, derive the four endpoint triples from 39-dimensional data, or check root isolation. The sign traces and numerical reruns provide distinct evidence for those parts of the study. The selected threshold came from the primary data. The additional geometries test whether the same conditions recur.
