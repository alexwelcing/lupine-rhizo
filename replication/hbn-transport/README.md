# Can isotope order improve heat flow in hBN?

**Lupine Science · Rhizo research correspondence**

[Six-page research brief](OrderAndHeat.pdf) · [All comparisons](TABLES.md) · [Measurement design](MEASUREMENT.md) · [Replay](REPLAY.md) · [Download both studies](https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/refs/heads/research/vif-gln-correspondence/replication/Rhizo-hBN-Transport.zip)

**At the same isotope fraction, periodic ordering increased the heat carried across two short simulated paths.** The effect survived one form of placement error at 8 nm. A laboratory conductivity gain remains unproven. The sharper materials question is how far the pattern has to stay aligned.

We took four [previously identified hBN isotope patterns](../hbn/) with precisely half of the boron sites occupied by ¹¹B. We changed the arrangement of masses while holding force law, temperature, geometry and composition fixed. Three tests ask different questions. Can a mathematical descriptor distinguish two patterns? Can an optical spectrum reveal the difference? Does ordering increase thermal transport? We needed a separate experiment for each.

## What carried more heat?

| Nonlinear monolayer simulation | 4.01 nm | 8.01 nm |
|---|---:|---:|
| Four aligned designs, mean apparent conductivity | 22.61 | 41.75 |
| Globally random arrangement, mean apparent conductivity | 22.31 | 40.23 |
| Aligned mean vs random | **+1.35% [0.73, 1.98]** | **+3.77% [2.89, 4.65]** |
| 6.25% misplaced B sites vs random | +0.64% [−0.25, 1.53] | **+2.44% [1.35, 3.55]** |
| Independently shifted tiles vs random | −0.50% [−1.52, 0.52] | +0.66% [0.04, 1.29] |

Conductivities are in W m⁻¹ K⁻¹ using a 3.335 Å thickness. The paths run between thermostat centers at 350 K and 250 K. They include contacts and are too short to establish a length-independent conductivity. Each change uses twelve independent paired seed blocks and a 95% interval on the log ratio. The damaged and shifted cases cycle the parent designs equally. The intervals describe simulation sampling. The disorder models are scenarios whose prevalence in grown specimens is unknown.

**The aligned mean exceeded random in every seed block at both lengths.** An [independent implementation](INDEPENDENT.md) read the primary heat records directly. The gain persisted with a second temperature reference. A constant added contact resistance alone could not explain how the resistance difference changed with length. Other contact effects remain possible.

**The strongest lead is alignment.** In the [exploratory domain test](MOSAIC.md), each tile still held the exact parent pattern. Giving each tile an independent origin reduced heat flow relative to the aligned parent by 1.78% at 4 nm and **3.38% at 8 nm**. At the longer length all twelve shifted sheets lost to their parents. The remaining 0.66% advantage over random barely excludes zero in an unadjusted interval. Pattern shifts also change correlations across tile boundaries. This test cannot separate domain-boundary scattering from long-range coherence.

**The original four designs have no established premium.** At 8 nm an arbitrary 4 × 4 repeating pattern gained 3.09% [2.05, 4.14] over random. The four-design average beat that control by an unresolved 0.66% [−0.24, 1.56]. Neither pair A nor B had a resolved internal difference at either length. Keeping both bath mass patterns fixed while shuffling only the interior still gave the aligned parent a 4.02% [2.82, 5.23] advantage at 8 nm. These [later controls](CONTACTS.md) narrow the interpretation to a benefit consistent with periodicity. Spectral distinguishability alone did not identify a better heat conductor.

**Anharmonicity weakens the longer-path result in this model.** On eight matched seeds at 8.01 nm, restoring nonlinear forces reduced the ordered advantage from 5.52% to 3.68%. The ratio of these ordered-to-random ratios changed by −1.75% [−2.91, −0.56]. At 4.01 nm that interaction was unresolved. The gain already exists with harmonic forces, consistent with an elastic contribution. The calculation does not apportion it among phonon branches.

**Robustness has limits.** Doubling width at the short length yielded +1.02% [0.61, 1.43]. Halving the drive gave +1.23% [−0.05, 2.52]. Decreasing the step gave +0.53% [−0.43, 1.50]. The latter two are directionally consistent with the primary result and individually inconclusive. The [sensitivity tables](TABLES.md) include both time windows, per-arm energy balance, the two individual motif contrasts and the full harmonic comparison. The [force model](SCATTERING.md) misses the absolute optical frequency by hundreds of cm⁻¹ and uses classical populations in dynamics. It is a hypothesis generator for short-scale transport.

## What remains of the vibrational signatures?

* **Disorder.** [Exact enumeration](spectra/) of all 12,870 half-heavy 4 × 4 cells gives mean same-rank frequency gaps of 3.71 and 3.60 cm⁻¹ at 5% mean misplacement, down from 5.48 and 5.63. The probability of retaining more than 2 cm⁻¹ in the original direction is about three in four. These are between-sheet differences at selected ranks. A visible doublet in one sample would be a different observation.
* **Experimental widths.** In the PBE electric-dipole proxy, 5% misplacement and a 2 cm⁻¹ Gaussian instrument response leave 0.916% and 1.213% integrated contrast at a 7.6 cm⁻¹ bulk Raman width. Using the 21 cm⁻¹ infrared width of a supported monolayer leaves **0.300% and 0.408%**. The [published widths](REFERENCES.md) belong to different systems. These sensitivity tests do not determine the detection limit. A synthetic detector was vulnerable to common frequency shifts.
* **Anharmonic linewidths.** In a [separate cubic calculation](SCATTERING.md), mode-dependent three-phonon scattering cut the ideal empirical optical contrasts by roughly 40–44%. We retained out-of-plane partners and varied integration mesh and smoothing. We kept these rates separate from the electronic-structure spectra and from the directly simulated heat currents.
* **Loss of registry.** In [larger disordered cells](domains/), independently shifting neighboring 4 × 4 tiles severely reduced the optical template separation. Imposing a periodic reduction after its symmetry failed changed 117 of 640 classification decisions. Rhizo should check the mass pattern before using this acceleration. When it fails, solve the coupled problem and project the modes afterward.

## The mathematical contribution

The [original work](../hbn/SCIENCE.md) used finite character orthogonality from the [GLN support library](https://github.com/constantterm/gln/blob/9924a353b78b2920c20fdf585ae0e302d6206451/ForMathlib/GroupTheory/FiniteAbelian/Characters.lean#L7-L25) to distinguish exact translation sectors and recover periodic motion in larger cells. The two pairs match through three-site counts. A four-site count resolves both.

The [new Lean argument](theory/) gives a general attenuation factor when lower-order counts match and the composition stays fixed. At 5% mean misplacement in the small-cell maximum-entropy model, **69.6% of the four-site contrast remains**. The same calculation would be inappropriate for the thermal test, which perturbs a much larger sheet with a fixed number of exchanges.

[Sinan Gökmen’s VIF formalization](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/Rooms.lean) supplies the sector-count argument directly imported by the [preceding proof](../hbn/theory/). It motivates a falsifiable check on a **separate mirror pair**. Under 5% mean misplacement, only 40.4% of independently perturbed endpoint pairs retain the required mirror and counts. Losing that guarantee does not establish absence of a crossing. Rhizo supplies the new disorder law, numerical experiments and interpretation. Neither mathematical source predicts a conductivity gain or implies endorsement.

## The decisive comparison

A 1.5% artificial increase in radial conductivity in the [Yuan bulk transient](../hbn/yuan/THERMAL.md) was nearly mimicked by a 0.71% decrease in pump radius. The [measurement plan](MEASUREMENT.md) separates sample fabrication, independent isotope mapping, contact effects and calibration. At an assumed 5 percentage points of paired scatter, detecting a 3% effect against zero would need 24 independent matched blocks for 80% power. That assumption needs pilot data. Neither [reference experiment](../hbn/EXPERIMENT.md) compares ordered and disordered monolayers at equal enrichment.

For the [TMS 2027 research themes](../hbn/TMS.md), the strongest next test is a domain-size series at fixed composition with independently checked force constants and a measured spatial temperature profile. Validate transport over multiple lengths before proposing a device benefit.

## Evidence and scope

[Design](DESIGN.md) · [Sampling](SAMPLING.md) · [Contact and tile controls](CONTACTS.md) · [Domain control](MOSAIC.md) · [Methods](TRANSPORT.md) · [Cubic protocol](CUBIC-PLAN.md) · [Independent force checks](BLOCH-ORACLE.md)

The archive contains [344 trajectories summarized in CSV](runs.csv), [all block records](traces/), [analysis](transport.json), proof sources, the [earlier hBN study](../hbn/) and a [verification guide](REPLAY.md). During development we corrected a same-species cutoff guard and repeated 122 potentially affected runs. [The audit](guard_report.json) compares the original and stricter records. Only the minimum-distance diagnostic changed, in 69 records. The thermal comparisons use the stricter runs once each.

This is an exploratory computational study for independent review. No physical sample was fabricated or measured here.
