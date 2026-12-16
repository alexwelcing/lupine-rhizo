# Subtract before compressing

The observations here come from the data of Davide Tisi, Sergey Pozdnyakov and Michele Ceriotti, [Mechanistic study of mixed lithium halides solid state electrolytes](https://doi.org/10.24435/materialscloud:6r-r1). Materials Cloud Archive 2026.157, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). See the [paper](https://arxiv.org/abs/2511.15402). No endorsement is implied.

Lupine grouped the 2,279 frames of `MatCloud/dataset/dataset.extxyz` by exact element counts. For each composition with at least two frames, we used the lowest recorded total energy as the reference, with ties broken by the original file order. We kept all 1,238 pairs. The frame indices start at zero. Both energies are in eV per cell. The `retained` column marks a separate 963-pair subset using differences from 0.005 through 5 eV, skipping later differences less than 0.001 eV from one already retained for that composition. This flag has no role in the full result.

For each pair compute `frame − reference` in double precision. Compare that result to rounding each total to single precision before subtraction and, separately, rounding only the difference to single precision. The test counts an absolute discrepancy strictly above 1.5 meV. The reference is the difference of two stored binary64 numbers. It does not measure DFT accuracy.

* The first order exceeds tolerance on 174 pairs. The largest discrepancy is 6.45938 meV.
* The second exceeds tolerance on zero pairs. The largest discrepancy is 0.0017824 meV.
* All 1,238 single-precision subtractions of already rounded inputs were exact as differences of those rounded numbers. Precision was lost when the totals were rounded. An artificial control with different magnitudes shows this need not always hold.

The original T4 and L4 runs agreed bit for bit for the single- and double-precision subtractions. The variant which stores only the final difference was evaluated on CPU. This sample is an offline calculation. It does not inspect the computer's GPU. The configurations share composition. No pathway, saddle point or migration rate is known from these pairs.

## The tolerance can hide an erased gap

At zero offset, frame 24 and reference 277 have a stored binary64 difference of 1.1797495535574853 meV. Their rounded totals agree, so the round-first gap is zero. Its absolute discrepancy is below 1.5 meV. Subtracting first and rounding the gap gives 1.1797496117651463 meV. This is the only nonzero gap erased in the full reference set at zero offset. It is outside the separate 963-pair subset.

**Verify all pairs** compares each displayed calculation to a second implementation using integer significands and nearest-even rounding. Both take the parsed stored numbers as inputs. The source distribution also has a Python and Lean replay of the full reference table under `verification/`. Lean checks the encoded finite arithmetic. It cannot validate the source observations, decimal parser, application, compiler or hardware.

## Five constructed pairs

The CSV example is a separate numerical test. It includes a reversed pair, a true zero and one exact difference too large to store within the 1.5 meV tolerance in binary32. In that last case, 16383.99609375 − (−65536) = 81919.99609375 eV lies halfway between two binary32 values. Both orders yield 81920 eV, an error of 3.90625 meV. These five rows are illustrative numbers and have no Materials Cloud attribution.

## When both precisions lose the same information

For an extreme input, compare 2⁶⁴ eV with 1 eV. The integer difference is 18,446,744,073,709,551,615 eV. Even binary64 rounds that difference to 2⁶⁴. Agreement with the binary64 reference can therefore mean zero *reported* error alongside an inexact subtraction. The field `subtraction_of_rounded_values_exact` checks the mathematical difference of the two binary32 totals. The main calculation tries to recover the smaller operand. The integer replay checks the number of bits needed by the aligned difference. The [acceptance test](../verification/desktop.py) uses exact integers as a third check for these constructed inputs.

## Source identifiers

* [Original record](https://archive.materialscloud.org/records/ayqpn-1h711) and `MatCloud.zip` SHA-256 `055db60891b52d9f35704c7bbbe4c38faf9e29e1aa40a821242ceb5e8db4259e`.
* Local `halides.csv` SHA-256 `89f8483b44ee3d34fb1d0eecf53efc71ad9bceff766646ff8fa8ba68dfce953e`. The new pairing, filters, numerical experiment and interpretation are Lupine's.
* Local `error_geometry_165.csv` SHA-256 `011618c445a1c3a1e8d1a790e1c1cbaeb395c1150d0ea9fff9cef6a029f5040c` (15 cubic metals across the 4×2 MatPES `{M3GNet, TensorNet, CHGNet-MatPES, QET} × {PBE, r2SCAN}` factorial and `{MACE-MP-0, CHGNet-0.4.2, Orb-v3}` anchors against frozen Simmons & Wang 1971 cubic elastic references; reproduces `replication/error-geometry/data/expected_results.json` to `< 10⁻⁹` while tracking Born mechanical stability and T4 finite-strain rounding sensitivity).
