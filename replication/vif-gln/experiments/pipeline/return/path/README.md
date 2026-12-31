# Which vacancies do the two Cu7 releases reach?

[Design](../PROTOCOL.md) · [Measurements](data/) · [Result](report.json) · [Offline audit](verify.py) · [Fresh calculation](measure.py)

**Both releases reached the intended vacancies.** Let $d=a(1,1,0)/2$ in a cubic $7a$ box, with $a=3.615$ Å. At the midpoint, atom 0 lies at $d/2$. Moving it toward $d$ and relaxing leaves a vacancy at the origin. Moving it the other way leaves a vacancy at $d$. Both relaxations converged after 47 iterations. The stationary midpoint was 0.68857018 eV above the reference minimum for this model and cell.

| Measured quantity | Positive release | Negative release | Requirement |
|---|---:|---:|---:|
| Initial energy change (meV) | −29.89870 | −29.89870 | < 0 |
| Outward force on atom 0 (eV/Å) | 0.29127 | 0.29127 | > 0 |
| Absolute endpoint energy difference (eV) | 3.09 × 10⁻¹¹ | 4.55 × 10⁻¹² | < 10⁻⁷ |
| Maximum endpoint force norm (eV/Å) | 1.13 × 10⁻⁶ | 1.13 × 10⁻⁶ | < 5 × 10⁻⁵ |
| Maximum site error at intended endpoint (Å) | 3.64 × 10⁻⁶ | 3.64 × 10⁻⁶ | < 10⁻⁴ |
| Maximum site error at opposite endpoint (Å) | 2.4904 | 2.4904 | > 1 |

## How the assignment works

The inputs have 1,371 Cu atoms with mass 63.546 u each. The largest force norm across both stationary inputs was 4.75 × 10⁻⁶ eV/Å or less. For each branch we move only atom 0 by 0.20 Å along the corresponding sign of the [110] unit vector. We then relax all atoms with fixed lattice vectors, unconstrained L-BFGS-B and a gradient component target of 10⁻⁶ eV/Å. This calculation uses the same Cu01 potential and engine as the main comparison and is outside the timing interval.

We specify host identities before comparing the endpoints. Half-lattice integer labels identify all fcc sites except the two hop sites at the midpoint. The positive endpoint must match the original minimum. For the negative endpoint we translate that minimum by $d$ and assign the translated atoms to the prescribed host labels, with the migrant at the origin. Independently, inversion about $d/2$ and the induced host permutation predict the same partner to within 1.07 × 10⁻¹⁴ Å. For each comparison we subtract the mean of the shortest periodic site differences, then take the largest remaining Euclidean norm. Each relaxed atom must also occupy its designated lattice site. This prevents a small energy difference alone from passing an incorrect hop.

Two downhill relaxations support the proposed local connection. They do not establish a minimum-energy path, exclude a competing mechanism or determine a physical rate. The stationary curvature check is separate.

## Reproduction

From this directory, the NumPy-only commands below check the stored six configurations, all their forces and energies, both source coordinates and metadata, lattice assignments and convergence records. Inspect `connectivity_met` for the scientific decision. The tests include a swapped endpoint, a force vector with small components but excessive norm, a translated and wrapped endpoint, a failed optimizer and an incorrect initial displacement.

```sh
python -B verify.py
python -B -m unittest discover -v
```

To rerun the relaxations, use the simulation environment and potential table from the main experiment. Set `TABLES` to the directory containing the Cu01 model folder. The destination must be new.

```sh
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 BLIS_NUM_THREADS=1
work=$(mktemp -d)
python -B measure.py "$TABLES" ../Cu7.npz "$work/path"
python -B verify.py "$work/path"
```

The stored arrays contain the minimum, midpoint, then the displaced and relaxed structures on each side. They support offline checks of the endpoints. Regenerate to repeat the force evaluations and optimization.
