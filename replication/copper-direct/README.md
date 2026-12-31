# Full Cartesian copper matrices

[Study and paper](../vif-gln/experiments/pipeline/return/) · [Replay](../vif-gln/experiments/pipeline/return/REPLAY.md) · [Input and matrix digests](direct.json)

Each XZ file contains a single NumPy array of raw centered Cartesian stiffness entries in eV/Å². Cu6 is 2,589 × 2,589 and Cu7 is 4,113 × 4,113. Labels x and y mean minimum and midpoint, respectively. Row i is the force component and column j is the displacement, both site-major in x, y, z order. Entries are [Fᵢ(−h eⱼ) − Fᵢ(+h eⱼ)] / (2h), with h = 0.001 Å. No translation projection, point-group averaging or symmetrization has been applied. Hashes cover the little-endian binary64 entries in C order before compression. The direct generator and timed methods use the same potential and coordinates.

From the repository root after installing the pinned numerical wheels, run

```sh
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 BLIS_NUM_THREADS=1
python -B replication/vif-gln/experiments/pipeline/return/verify.py --direct replication/copper-direct
```
