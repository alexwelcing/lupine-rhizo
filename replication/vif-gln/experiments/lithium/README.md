# Which fifteen lithium paths should Rhizo investigate?

[Decision protocol](PROTOCOL.md) · [All 76 decisions](primary.csv) · [Chemistry stress test](system_stress.csv) · [Results](report.json) · [Replay and sources](REPLAY.md)

**Keep the simpler model as the comparator for future research.** Adding four periodic density features changed one of fifteen choices. That swap lowered the mean archived energy range by 19.54 meV. The uncertainty interval includes a loss, and the direction reverses when we hold out entire chemical systems. Neither comparison in the [frozen decision rule](PROTOCOL.md) cleared its uncertainty threshold.

## What was the decision?

Imagine having funds to investigate 15 lithium hops among 76 materials. Can the initial path and a cheap bond-valence site energy (BVSE) estimate pick hops with low energy ranges after relaxation? We replayed this decision on [LiTraj nebDFT2k](https://doi.org/10.1038/s41524-025-01571-z), using the difference between the highest and lowest energies on each complete archived VASP profile. One material contributes one hop. We kept all 72 parents earmarked in Rhizo's three Z1 locks out of the study.

This target differs from the [earlier discrepancy study](../../materials/fourier.md), which asked where two methods would disagree. A low sampled range on one hop leaves network connectivity, escape from intermediate basins and bulk transport unresolved. We used the same public study to **replay** decisions. We ran no new NEB calculations and measured no savings in computing time.

### Test results

Energies below are in **meV**. Mean and regret concern the 15 selected paths. Regret measures excess mean over the best 15 known after opening the outcomes. Hits count how many of those best 15 were selected. Eighteen of 76 paths meet the illustrative 400 meV threshold. Mean absolute error and Spearman correlation cover all 76 paths.

| Choice rule | Mean ↓ | Regret ↓ | Hits | ≤400 | MAE ↓ | ρ |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| BVSE + geometry + periodic density | **378.52** | 184.01 | 9 | 11 | 247.87 | .811 |
| BVSE + geometry | 398.06 | 203.55 | 9 | 10 | 247.82 | .802 |
| BVSE as supplied | 397.81 | 203.30 | 8 | 8 | 689.06 | .737 |
| Geometry | 418.98 | 224.47 | 8 | 9 | 321.98 | .739 |
| Periodic density | 511.18 | 316.68 | 7 | 7 | 375.68 | .574 |
| Augmented with direct sums | 378.52 | 184.01 | 9 | 11 | 247.86 | .811 |
| Largest clearance to any host | 663.31 | 468.80 | 6 | 6 | — | .511 |
| Largest clearance to other Li | 1,094.74 | 900.23 | 3 | 3 | — | .171 |
| Smallest peak Li density | 1,194.01 | 999.50 | 1 | 2 | — | .145 |
| Training median, lexical ties | 1,339.01 | 1,144.50 | 3 | 3 | 550.39 | — |
| Uniform random expectation | 916.02 | 721.51 | 2.96 | 3.55 | — | — |
| Best possible after reveal | 194.51 | 0 | 15 | 15 | — | 1 |

**The entire gain over the matched base comes from slot 15.** B–Li–Ni–O (`mp-770921`, 372.57 meV) displaced Li–Ni–O–V (`mp-1282931`, 665.62 meV). The incoming path ranks sixteenth by true range. That explains how the 400 meV count improved while the number of hits stayed the same. The primary model's all-path absolute error rose by 0.05 meV.

| Augmented minus comparator | Observed mean difference | Paired 95% bootstrap interval |
| --- | ---: | ---: |
| Matched base | −19.54 meV | [−52.27, +13.20] meV |
| Raw BVSE | −19.29 meV | [−125.83, +31.50] meV |

We drew 10,000 paired resamples of parents, keeping repeated draws, reranking and filling 15 slots each time. These intervals condition on the fitted models. Related structures, repeated chemistry and discontinuous changes at the cutoff make the intervals approximate. Both upper endpoints had to be negative to advance.

**Chemistry stress test.** Training represented 59 of the 60 primary test chemical systems. We repeated the analysis after excluding all 72 locked systems everywhere and all remaining test systems from fitting. Among 53 test parents in 39 systems, the augmented model selected a mean of 365.59 meV against 356.81 for the base, a difference of **+8.78 meV** [−41.61, +90.49]. It recovered 10 of the best 15 against 11 for the base. Its difference against raw BVSE was −69.43 meV [−210.57, +24.33]. This [secondary split](SENSITIVITY.md) shares cases with the first and changes both training size and selection fraction. It cannot isolate the effect of chemical novelty.

## Where did confidence fail?

The augmented prediction interval used the 113th of 124 absolute calibration residuals, 605.00 meV on either side, truncated at zero below. The nominal 90% intervals covered 70 of 76 test outcomes. Mean width was 1,121.68 meV. Even if all intervals covered simultaneously, only nine paths could be ruled out of the best 15, **zero** were sure to enter and 67 remained ambiguous. Marginal calibration cannot promise simultaneous coverage or coverage after selection.

Our third pick, Bi–Li–S (`mp-753477`), had a predicted range of 0.222 eV. Its five relaxed energies relative to the starting image were

```text
0.00000    −1.44789    −1.60673    +0.08959    +0.10647   eV
```

The 1.71320 eV range consists of the 0.10647 eV endpoint difference plus a 1.60673 eV dip below the lower endpoint. Six of the 15 selected paths have such an interior dip of some size. A profile alone cannot establish a stable intermediate. At the other extreme, the model placed B–Co–Li–O (`mp-771019`, 0.09585 eV) 37th. It was the second lowest range.

## What could a mathematical bound buy us?

**Exploratory replay after scoring.** A subset of a fixed profile gives a lower bound on its full range. Of the 58 profiles above 0.4 eV, the two relaxed endpoints alone rule out 9. Adding the relaxed center rules out 55, including 3 of the 4 high-range paths in our shortlist. The other 21 profiles remain undecided. One three-image estimate undershoots by **1.189 eV**. [The complete diagnostic](report.json) lists the three missed high paths and their partial and full ranges.

For simultaneous image bounds $L_i \le E_i \le U_i$ on any sampled set $S$, the full range satisfies

$$R \ge \max\left(0,\max_{i\in S} L_i - \min_{j\in S} U_j\right).$$

A lower energy bound alone leaves the minimum without the needed upper comparison. This is the specific opening for VIF-related research. Seek a matched upper estimate or a bound on the error of a **difference** between two sampled images.

If each image estimate has a certified absolute error at most $\epsilon$, reject only when its estimated span exceeds $0.4+2\epsilon$ eV. The observed span could shrink by another $2\epsilon$ under perturbation from the archived energies. Counting archived spans above $0.4+4\epsilon$ therefore gives the following conservative sensitivity check.

| Hypothetical guaranteed error per image | Exact | 10 meV | 25 meV | 50 meV | 100 meV |
| --- | ---: | ---: | ---: | ---: | ---: |
| Three-image rejections retained under all allowed perturbations | 55 | 51 | 46 | 37 | 28 |

These error budgets are hypothetical. The archived relaxed center already benefited from the full band relaxation. A useful next experiment would freeze a cheap path construction and matched electronic methods before calculating fresh paths. It would measure both geometric mismatch and energy error, retain failures, and charge for every image and relaxation step. Without that evidence this guard applies only to the same fixed images.
