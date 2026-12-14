# Subtract before compressing

The observations here come from the data of Davide Tisi, Sergey Pozdnyakov and Michele Ceriotti, [Mechanistic study of mixed lithium halides solid state electrolytes](https://doi.org/10.24435/materialscloud:6r-r1). Materials Cloud Archive 2026.157, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). See the [paper](https://arxiv.org/abs/2511.15402). No endorsement is implied.

Lupine grouped the 2,279 frames of `MatCloud/dataset/dataset.extxyz` by exact element counts. For each composition with at least two frames, we used the lowest recorded total energy as the reference, with ties broken by the original file order. We kept all 1,238 pairs. The frame indices start at zero. Both energies are in eV per cell. The `retained` column marks a separate 963-pair subset using differences from 0.005 through 5 eV, skipping later differences less than 0.001 eV from one already retained for that composition. This flag has no role in the full result.

For each pair compute `frame − reference` in double precision. Compare that result to rounding each total to single precision before subtraction and, separately, rounding only the difference to single precision. The test counts an absolute discrepancy strictly above 1.5 meV. The reference is the difference of two stored binary64 numbers. It does not measure DFT accuracy.

* The first order exceeds tolerance on 174 pairs. The largest discrepancy is 6.45938 meV.
* The second exceeds tolerance on zero pairs. The largest discrepancy is 0.0017824 meV.
* All 1,238 single-precision subtractions of already rounded inputs were exact as differences of those rounded numbers. Precision was lost when the totals were rounded. An artificial control with different magnitudes shows this need not always hold.

The original T4 and L4 runs agreed bit for bit for the single- and double-precision subtractions. The variant which stores only the final difference was evaluated on CPU. This sample is an offline calculation. It does not inspect the computer's GPU. The configurations share composition. No pathway, saddle point or migration rate is known from these pairs.

## Source identifiers

* [Original record](https://archive.materialscloud.org/records/ayqpn-1h711) and `MatCloud.zip` SHA-256 `055db60891b52d9f35704c7bbbe4c38faf9e29e1aa40a821242ceb5e8db4259e`.
* Local `halides.csv` SHA-256 `89f8483b44ee3d34fb1d0eecf53efc71ad9bceff766646ff8fa8ba68dfce953e`. The new pairing, filters, numerical experiment and interpretation are Lupine's.
