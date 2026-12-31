# How can a contact inside one cell break reuse?

**A local connection can complete a path into another cell.** In a deliberately modified IRMOF-1 spring network, increasing a distance cutoff from 3.0 to 3.1 Å adds 24 oxygen pairs. Every new pair lies inside the chosen cell. Together with older contacts, the new pairs let an interior path return to the **same site in the next cell**. The zinc-only interface can no longer absorb all the phase changes.

Dropping these weak springs would change **14 of 32** requested counts. Keep them and change which sites are on the interface.

## Follow one wave

At fractional wavevector (1, 2, 3)/17 and threshold 0.020, the shorter model has **56** levels below the threshold and the longer model has **53**. Both counts come from direct 318-coordinate calculations. Extra positive springs stiffen the model, so the ordered eigenvalues can only rise or stay fixed. Three levels have crossed the threshold in this example. This is a change in the modeled interactions.

The first row shows the shorter model. The remaining rows keep the longer model fixed and change only which sites form the interface.

| Radius | Sites on the interface | Interface coordinates | Counts by reduction | Counts by fallback | Full solves needed for fallback |
|---|---|---:|---:|---:|---:|
| 3.0 Å | Zn | 24 | 32 | 0 | 0 |
| 3.1 Å | Zn | 24 | 0 | 32 due to winding | 8 |
| 3.1 Å | Zn, O | 102 | 24 | 8 due to small margin | 8 |
| 3.1 Å | Zn, O, H | 174 | 32 | 0 | 0 |

All four calculations agree with the full counts for their respective models. Each row covers eight wavevectors with four thresholds each. The three longer-model rows share the same direct reference. The last column excludes the reference calculations.

**Why count full solves?** With Zn and O on the interface, the topological problem disappears. At 0.005, however, the estimated numerical safety margin falls below the guard at every wavevector. One dense solve answers every threshold at a given wavevector. Even with 24 successful reductions, the routine still needs all eight dense solves. Moving H onto the interface also avoids those fallbacks here, at the price of a larger reduced matrix. Compare total runtime before choosing a partition. The [original timing results](README.md#timing-and-the-next-test) apply only to the original graph.

## Check the winding by hand

Use zero-based indices in the sorted primitive site list from [model.py](model.py). The following closed walk stays off zinc. Bold arrows in the table indicate the two added oxygen contacts.

| Directed path | Cell shift along that part |
|---|---|
| 3 → 44 | (−1, −1, 0) |
| 44 → 94 **→ 89** | (0, 0, 0) |
| 89 → 24 | (0, 1, 0) |
| 24 → 16 → 80 **→ 75** → 3 | (0, 0, 0) |
| **Net shift** | **(−1, 0, 0)** |

If site labels could remove every interior phase, their successive differences would sum to zero around this walk. The sum is (−1, 0, 0). At the first wavevector the accumulated phase is exp(−2πi/17), which differs from 1. Moving oxygen onto the interface interrupts the path. The code also checks all the remaining interior paths for consistency.

## Replay and challenge

From this directory with the [parent dependencies](../requirements.txt) installed, run the following. The default framework verifier also includes the summary under `stress`.

```sh
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1
python -B stress.py
```

[stress.py](stress.py) retains the 128 original contacts and their stiffnesses. For every missing pair within each radius it adds a spring with 5% of the [original stiffness rule](MODEL.md) in that pair's direction. The graphs have 398 and 422 contacts. The 24 extra O–O distances are about 3.07234 Å. The cutoffs were chosen after inspecting the geometry to expose a winding failure. These springs are artificial, and the exercise tests the algorithm on one graph family.

**Independent assembly.** The original routine accumulates entries directly in the square matrix. The stress test also builds a rectangular matrix F with three rows per spring. For each contact, factor K = LLᵀ and place Lᵀ times the [mass-scaled displacement difference](README.md#why-an-image-label-matters) in its rows. Then F†F reproduces the total spring energy. At each wavevector the two assemblies must agree to within 10⁻¹² per entry. The direct counts use all 318 eigenvalues of F†F. Both assemblies share the contact list and phase convention, so an error in those inputs can survive the comparison.

The off-grid vectors are (k, k² + 1, k³ + 2)/17 modulo one for k from 1 through 8. The JSON lists reduced integer numerators and counts in threshold order. The respective numbers of changed counts at 0.005, 0.020, 0.100 and 0.500 are **6, 8, 0 and 0**. Each direct spectrum must stay beyond the numerical guard of 10⁻⁹ from each threshold. The script checks eigenvalue monotonicity within that guard and exact agreement of integer counts.

For a transfer test, choose another framework and obtain its translation-resolved force blocks. Fix the wavevectors and thresholds before looking at the counts. Include every significant coupling, recompute the site labels, and compare against fresh direct solves. Track how many wavevectors still require a dense solve. A disagreement at a resolved threshold disqualifies that reduction. Signed or non-spring force blocks need their own analysis before applying the monotonicity test.
