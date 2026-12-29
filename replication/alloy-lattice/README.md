# Does adding elements make an alloy harder to predict?

**FCC-ALLOY-01 · Lupine Science · 29 December 2026 · Retrospective replay**

For this series, **the answer changes with the reference calculation**.
We compared the predicted size of a repeating crystal cell with two published
density functional theory (DFT) calculations. From CoNi to CrCoNi to CrFeCoNi,
one of four models moved farther away at both steps against VASP. The other
three did so against OpenMX. **No model did so against both.**

These are three related face-centered cubic (FCC) alloy labels. Each step
changes which elements are present and the fractions of the previous elements.
The model cells and DFT cells also differ. This comparison cannot tell us the
causal effect of adding a species or predict force accuracy, simulation
stability or computational cost.

![Absolute lattice gaps in milliångströms. Only MACE-MPA-0 medium rises twice against VASP. CHGNet and the two MACE-MP models rise twice against OpenMX.](comparison.svg)

[Measured inputs and gaps](points.csv) · [Changes and bounds](steps.csv) ·
[Figure guide](FIGURE.md) · [Machine-readable result](summary.json) · [Frozen protocol](PROTOCOL.md) ·
[References and licenses](PROTOCOL.md#reference-extracts-and-attribution) ·
[What to test next](FOLLOWUP.md)

## A reversal you can verify by hand

MACE-MPA-0 medium predicts 3.533897 Å for CrCoNi and 3.555012 Å for CrFeCoNi.
For both alloys the OpenMX reference lies **36 mÅ above** the VASP reference.
Both predictions fall between them. Moving closer to one means moving
farther from the other by exactly the same amount at the tabulated means.

| Absolute gap in mÅ | CrCoNi | CrFeCoNi | Change | Reference sensitivity of change |
| --- | ---: | ---: | ---: | ---: |
| VASP | 12.897 | 20.012 | +7.115 | +1.471 to +12.758 |
| OpenMX | 23.103 | 15.988 | −7.115 | −8.844 to −5.385 |

Both signs survive the planned variation of the reference means. The exact
symmetry depends on the rounded means. Neither code's result identifies a
unique true value. A different reversal occurs for CHGNet at the first step.
Its gap shrinks by 4.612 mÅ against VASP and grows by 10.388 mÅ against OpenMX.

### All four models

Each pair gives the **change in absolute gap** in mÅ, first for the step
adding Cr, then the step adding Fe. Positive means farther from that reference.
Bold values retain their sign under the reference sensitivity check.

| Model label | VASP | OpenMX | Room-temperature XRD, separate comparison |
| --- | ---: | ---: | ---: |
| CHGNet | **−4.612**, **+9.831** | **+10.388**, **+9.831** | **+18.388**, −4.169 |
| MACE-MP small | +0.996, −1.167 | **+6.489**, +1.167 | **+14.489**, −12.833 |
| MACE-MP medium | −1.752, −0.471 | **+7.843**, +0.471 | **+15.843**, −13.529 |
| MACE-MPA-0 medium | +1.527, **+7.115** | **+13.473**, **−7.115** | **+21.473**, **−21.115** |

Only CHGNet against OpenMX retains **two positive steps** under that check.
The endpoint alone tells a different story. Against OpenMX, all four
CrFeCoNi point gaps exceed their CoNi counterparts. Against VASP, two do.
Against X-ray diffraction (XRD), all four point gaps rise then fall and
**all four endpoint ranges include zero**. XRD is a separate physical
comparison with temperature, composition and processing differences.
The nominal CrCoNi and CrFeCoNi samples even contain, respectively, 0.95 at.%
Fe and 1.04 at.% Mn. We do not pool these references.

## Controls that change the interpretation

- **Change identity at fixed count.** The two binary companion cells have
  identical Ni site assignments under Co → Fe relabeling. Yet the absolute
  gap for FeNi minus CoNi ranges from +4.333 to +13.105 mÅ across the four
  VASP comparisons and −9.333 to +8.105 mÅ against OpenMX. Both binaries use
  different starting volumes and may relax differently. They share an
  occupation pattern, so counting them as independent draws would overstate
  replication.
- **Change order at fixed composition.** The [geometry audit](motifs.csv)
  finds 13 distinct first-shell environments and 332 unlike bonds out of 648
  in the random CoNi fixture. In a constructed 50:50 CoNi cell with
  alternating (001) planes, those counts are **2 and 432**. Both have the
  same ideal mixing descriptor, ln 2. A larger unlike fraction can coexist
  with fewer environments. The layered cell has no model or DFT prediction.
  CrCoNi and CrFeCoNi have 55 and 93 environments in these finite fixtures.
- **Start with an element.** In a [separate July baseline](nickel.csv),
  replacing FCC Ni with ordered L1₂ Ni₃Al changes the absolute lattice gap
  against the bulk PBE rows of Ding et al. (CASTEP, 450 eV, 13 × 13 × 13
  k-point mesh) by −5.151, +2.857, +2.762 and
  +7.973 mÅ in table order. The chemistry, composition and ordering all
  change. This pair cannot extend the random-solution series.
- **Check the elastic reference.** For Ni the printed C11 and C12 give
  (283.78 + 2 × 178.75) / 3 = 213.76 GPa. The same row reports 203.76 GPa.
  Ni₃Al gives 182.64 GPa by both routes. The model elastic and equation-of-state
  bulk estimates also differ by more than 1 GPa for three cells. We retain
  the individual signed C11, C12 and C44 residuals in the CSV for inspection
  only. We cannot infer why the estimates differ.
- **Check the starting guess.** The initial guesses differ from the OpenMX
  means by only 0, 3, 1 and 0 mÅ in absolute value for CoNi, CrCoNi,
  CrFeCoNi and FeNi. These reference-informed guesses make a poor independent
  baseline. The four models alone enter the headline counts.

## What was matched

We [froze the question, inputs and analysis](https://github.com/alexwelcing/lupine-rhizo/commit/3b2aa1495d22436215725d2b1c520ef24deae60f)
after the original studies, before computing the new contrasts. No new
model, DFT or molecular dynamics calculation ran. The artifact verifies
arithmetic on archived predictions and published tables. It has no claim
to prospective validation, independent experimental replication or peer review.

| Dimension | Model archive | Published comparison |
| --- | --- | --- |
| Property | Conventional cubic lattice parameter in Å, raw model result | Same nominal parameter, averaged by DFT code |
| Composition | Equal fractions, four FCC labels including FeNi | Same formula labels. Table 2 omits exact fractions, so matching equal fractions is an assumption |
| Structure | One seeded random occupation per label, 3 × 3 × 3 conventional cells, 108 sites | Five 60-site special quasirandom structures (SQS) per label |
| Relaxation | Initial internal relaxation followed by isotropic energy–volume scans at fixed fractional coordinates | SQS size and internal positions relaxed |
| Reference | Same model ID and calculator version across labels | Spin-polarized PBE, 4 × 4 × 4 mesh. VASP uses PAW and a 520 eV plane-wave cutoff. OpenMX uses localized orbitals and norm-conserving pseudopotentials |

The [Round 1 code](https://github.com/alexwelcing/lupine-rhizo/blob/6a77bb8d30d7bb72013cf95526544780df4a260d/python/scripts/run_candidate_campaign.py#L385-L472)
uses seed 20260713, 11 volume points over ±6%, recentering and a refined
Birch–Murnaghan fit. It [reports](https://github.com/alexwelcing/lupine-rhizo/blob/6a77bb8d30d7bb72013cf95526544780df4a260d/python/scripts/run_candidate_campaign.py#L534-L552)
the lattice parameter as (equilibrium volume / 27) raised to the ⅓ power.
We use the [raw report](https://github.com/alexwelcing/lupine-rhizo/blob/6a77bb8d30d7bb72013cf95526544780df4a260d/data/candidates/round1/report.json)
and new, attributed reference extracts. We exclude corrected predictions,
gate decisions and the [withdrawn pooled comparisons](../../docs/plans/2026-07-13-errata-and-red-team-dispositions.md).
The [ordered baseline](../../python/scripts/run_elastic_baseline.py) instead
uses the conventional [four-site builders](../../python/lupine_distill/statics/structures.py#L207-L230)
and a [relaxed-ion elastic probe](../../python/scripts/run_discovery_gates.py#L306-L332).
The individual baseline receipts do not independently record site counts.

The [calculator registry](../../python/scripts/run_discovery_gates.py#L181-L207)
uses the default [CHGNet 0.4.2 calculator](https://github.com/CederGroupHub/chgnet/blob/8d04abc467630b30cd8349c2fe12eeab10f62171/README.md#L68-L78)
and [MACE 0.3.16 aliases](https://github.com/ACEsuit/mace/blob/4d2da09413ac1407f37cdbb6b81fa28e4c15655e/mace/calculators/foundations_models.py#L91-L101)
`small`, `medium` and `medium-mpa-0`. Training sources overlap through
MPTrj. [MACE-MPA-0 additionally uses sAlex](https://github.com/ACEsuit/mace/blob/4d2da09413ac1407f37cdbb6b81fa28e4c15655e/README.md#L252-L254).
The archive cannot establish exact weight hashes, disjoint training,
magnetic-state equivalence or identical relaxed geometries. The four labels
are correlated comparisons within one family.

### How to read the files

1. `points.csv` contains 44 model comparisons and 11 starting guesses.
   `mA` in column names means milliångström (mÅ). Signed residuals are
   1,000 × (prediction in Å − reference in Å). The absolute
   gap discards the sign. Extra digits support replay, not physical precision.
2. `steps.csv` subtracts the earlier absolute gap from the later one.
   A strict rise requires both adjacent changes to be positive. A tie fails.
   `survives` means the range excludes zero. Each DFT radius is the square
   root of its tabulated variance plus 0.0005 Å. For XRD, convert nm to Å
   and use 0.06% scatter plus 0.0005 nm rounding. Clip the absolute gap's
   lower bound at zero and subtract opposite bounds. These worst-case
   ranges omit model sampling, systematic bias and covariance. They have
   no confidence level. `DFT_directions_differ` compares the two DFT signs only.
3. `motifs.csv` uses a [companion fixture](../../data/candidates/round1_cloud/manifest.json).
   Nearest ideal FCC sites must be unique within 0.3 Å. In a six-unit
   periodic grid with spacing a/2, offsets of type (±1, ±1, 0) give 12
   neighbors. A motif is the central species plus counts by species in
   that shell, ignoring orientation. For N sites with counts nᵢ, shuffled
   unlike fraction is 1 − Σ nᵢ(nᵢ−1) / [N(N−1)]. Ideal mixing per site is
   −Σ xᵢ ln xᵢ in units of kB. This descriptor ignores order. The test
   also computes the 12 nearest sites directly from perturbed coordinates.
   This later fixture cannot certify coordinates of the earlier model runs.

## Reproduce offline

From a checkout containing this kit and the [12 pinned inputs](inputs.sha256),
use Python 3.11 or later. The standard library suffices.

```sh
python3 -I -B replication/alloy-lattice/replay.py
python3 -I -B python/tests/test_alloy_lattice.py -v
```

The first command checks the frozen protocol, source bytes and all six
generated files. Add `--write` to regenerate those outputs. For a source
audit compare [references.json](references.json) with the
[original tables](PROTOCOL.md#reference-extracts-and-attribution). Corrected
tables, changed source identities or newly available exact configurations
warrant a new analysis version. Keep the original replay available.

**Citation** · Lupine Science, *Does adding elements make an alloy harder to
predict?*, FCC-ALLOY-01 (2026). AI-assisted archival analysis. Independent
arithmetic and geometry checks used the same public inputs. No new registry
verdict, private run or external review is represented here.
