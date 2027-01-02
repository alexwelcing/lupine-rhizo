# What the Schottky panel should be compared with

The [July draft](../../../paper/gates-licenses-paper/manuscript.md) compared machine-learned potentials with measured Schottky energies, found them 32–105% too low, and read the gap as softening of the potentials. We tested that reading by computing the same energies with PBE, the theory these models were trained to reproduce, in the same 64-atom cell.

**Most of the gap is not the models' error.** PBE falls short of experiment by nearly as much. The newest model, MACE-MPA-0, differs from PBE by 0.02 eV on average.

Energy to form one vacancy pair, in eV:

| | Measured | PBE, same cell | CHGNet | MACE-MP small | MACE-MP medium | MACE-MPA-0 |
|---|---:|---:|---:|---:|---:|---:|
| LiF | 2.42 | **1.51** | 0.98 | 1.40 | 1.39 | 1.53 |
| LiCl | 2.12 | **0.99** | 0.62 | 0.82 | 0.92 | 0.92 |
| LiBr | 1.80 | **0.87** | 0.22 | 0.78 | 0.73 | 0.87 |
| LiI | 1.34 | **0.73** | −0.08 | 0.55 | 0.31 | 0.71 |
| NaCl | 2.12 | **1.45** | 0.89 | 1.30 | 1.30 | 1.44 |
| Mean absolute difference from PBE | | | 0.58 | 0.14 | 0.18 | 0.02 |

The models differ from each other in a way the comparison with experiment hid:

- **CHGNet is too soft on every salt,** by 0.36 to 0.81 eV.
- **MACE-MP medium fails on LiI,** by 0.42 eV, and is within 0.14 eV elsewhere.
- **MACE-MP small** is 0.08 to 0.18 eV low throughout.
- **MACE-MPA-0** is within 0.07 eV everywhere.

## Why PBE is so far below experiment here

**The cell.** The two vacancies carry opposite charges. In this cell they are 1.5 lattice constants apart, and they attract each other and every periodic image. Experiments measure vacancies that are far apart. To leading order the attraction lowers the energy by 0.42 eV in LiF, 0.25 in LiCl, 0.21 in LiBr, 0.23 in LiI and 0.46 in NaCl. `schottky_image_energy_ev` computes it from the measured dielectric constant.

**Everything else** is the remaining 0.2 to 0.9 eV: the error of PBE itself, and the difference between a static calculation and a measurement at high temperature. We did not separate those.

## Does a larger cell help?

**With real electrostatics, slowly.** Rigid-ion crystals have them exactly. Even 4,096 ions are not enough on their own, but with the image term removed the energy is settled from 216 ions on:

| Ions in the perfect cell | 64 | 216 | 512 | 1,000 | 1,728 | 4,096 |
|---|---:|---:|---:|---:|---:|---:|
| NaCl, as computed | 1.98 | 2.16 | 2.26 | 2.33 | 2.37 | 2.42 |
| NaCl, images removed | 2.63 | 2.56 | 2.57 | 2.57 | 2.57 | 2.58 |
| LiF, as computed | 1.55 | 1.58 | 1.61 | 1.64 | 1.66 | 1.69 |
| LiF, images removed | 1.86 | 1.78 | 1.76 | 1.76 | 1.76 | 1.76 |

**PBE behaves the same way.** In a 216-atom LiF cell its energy rises from 1.51 to about 1.56 eV. With the image term removed, the two sizes give 1.93 and 1.83 eV, much like the rigid ions above. We stopped the larger run just short of full relaxation, which would lower it by about 0.01 eV, so it is not in the data file.

**The models follow it only in part.** A model sees only its neighbourhood, so nothing guarantees the long-range part. This is the change in pair energy from 64 to 216 atoms, in eV:

| | Electrostatics, leading term | CHGNet | MACE-MP small | MACE-MP medium | MACE-MPA-0 |
|---|---:|---:|---:|---:|---:|
| LiF | +0.15 | +0.07 | +0.12 | +0.06 | +0.11 |
| LiCl | +0.09 | +0.03 | −0.02 | +0.01 | +0.05 |
| LiBr | +0.08 | −0.05 | −0.03 | 0.00 | 0.00 |
| LiI | +0.09 | −0.10 | −0.04 | −0.05 | −0.04 |
| NaCl | +0.17 | +0.06 | +0.08 | +0.05 | +0.16 |

All four rise in LiF and NaCl, as they should, and all four fall in LiI. So a larger cell does not make a model comparable with experiment. Compare it with DFT in the same cell.

## What this changes in the draft

| Statement | Now |
|---|---|
| Every model is 32–105% below experiment | Stands. PBE is 32–53% below it too |
| The gap is softening, because softening is coordination loss | Not supported. Only the part beyond PBE can be softening. That is nothing for MACE-MPA-0 and 0.36 to 0.81 eV for CHGNet |
| Barriers survive while defect energies collapse | The two were judged differently. Barriers were compared with PBE as well as experiment, defect energies with experiment only. Against PBE, the better models pass both |
| The models rank LiF > LiCl > LiBr > LiI as experiment does | Stands. PBE gives the same order |

## Limits

- One functional, and one pair separation per cell.
- LiCl has a second published measurement of 1.66 eV, and the values for LiCl, LiBr and LiI come from a single 1950 study.
- MgO is in the panel but not here.
- The image term is the leading one. What it leaves out is 0.05 to 0.1 eV in a 64-atom rigid-ion cell.

## Files

| File | Contents | Made by |
|---|---|---|
| `pbe_same_cell.json` | PBE pair energies and settings | `replication/schottky-pbe/pbe.py` |
| `rigid_ion_NaCl.json`, `rigid_ion_LiF.json` | Energy against cell size with full electrostatics | `python/scripts/run_rigid_ion_schottky.py` |
| `models_larger_cells.json` | The panel's models in larger cells | `python/scripts/run_schottky_panel.py --supercell 3` |

`replication/schottky-pbe/compare.py` prints the comparison tables.

## Checks

- Rerunning the panel reproduced its recorded values to 10⁻⁴ eV.
- For LiF, a second pseudopotential library (pslibrary PAW) changes the PBE energy by 0.01 eV, and a larger basis by less than 0.001.
- Sampling only the zone centre is not enough: it is off by up to 0.10 eV, in LiI. The shifted grid used here is within 0.003 eV per cell of a much denser one in the perfect LiF and LiI crystals.
- Starting the relaxation from the ideal lattice or from a MACE geometry gives the same PBE energy.
