# Does a constant extra resistance explain the length effect?

[Independent script](independent.py) · [Numerical record](independent.json) · [Sampling plan](SAMPLING.md)

The periodic sheets carried more heat than the globally random controls in **every independent seed block at both lengths**. The resistance advantage increased with length. A fixed extra resistance at the contacts alone would predict the same difference at both lengths. Length-dependent contact effects, finite-size transport and the different free path lengths can still contribute. Two short periodic paths cannot determine the macroscopic conductivity.

## Reconstructing the primary result

Run `python -B independent.py` from the study directory. The script reads 144 raw records without importing the simulation protocol or the primary analysis. After discarding six blocks it sums hot input and signed cold output over 60 ps. Power per path equals their difference divided by four times the observation period. The factors of two average the two baths and divide the result between two paths. For sheet width $W$, path length $L$, thickness $t$ and one-path power $P$, the finite observable is $PL/(WtΔT)$.

The prespecified bath difference is 100 K. The alternative divides each run by the observed kinetic temperature difference of its two strips. That denominator is noisy and correlated with the heat flow. Changing it changes the observable.

| Temperature reference | L (nm) | Ordered | Random | Paired gain, 95% interval | Positive seeds |
|---|---:|---:|---:|---:|---:|
| Reservoirs | 4.0064 | 22.61 | 22.31 | 1.35% [0.73, 1.98] | 12/12 |
| Reservoirs | 8.0128 | 41.75 | 40.23 | 3.77% [2.89, 4.65] | 12/12 |
| Kinetic strips | 4.0064 | 32.42 | 31.83 | 1.86% [0.99, 2.73] | 11/12 |
| Kinetic strips | 8.0128 | 57.78 | 55.00 | 5.08% [4.12, 6.04] | 12/12 |

Means use W m⁻¹ K⁻¹. Average the four ordered patterns within each seed before comparison to its random control. Gains use the exponentiated mean paired log ratio and Student intervals. For the reservoir definition, removing any one seed leaves a positive mean difference at each length. Two-sided exact sign tests and all 4,096 sign flips of the paired mean give $p=0.000488$ separately at each length. The sign test assumes equiprobable independent signs under its null. Sign flips additionally assume symmetric differences. The two tests reuse the same observations.

## Exploratory length contrast

Compute $R_W=WΔT/P$ separately for each sheet, then subtract the control from the mean of the four resistances within each seed. The mean of reciprocals differs from the reciprocal of a mean. Subtract the short-path contrast from the long-path contrast. This preserves covariance within each seed and treats lengths as independent. Intervals use Welch degrees of freedom across lengths.

| Reference | Ordered − random, short | Ordered − random, long | Long minus short, 95% interval |
|---|---:|---:|---:|
| Reservoirs | −0.00722 | −0.02162 | −0.01439 [−0.02012, −0.00866] |
| Kinetic strips | −0.00695 | −0.02107 | −0.01412 [−0.01911, −0.00914] |

Units are m K W⁻¹. This calculation needs no thickness convention. As a sensitivity check, all 2,704,156 reassignments of the 24 seed contrasts to two equal groups give two-sided permutation probabilities of 0.000041 and 0.000010, respectively. These require exchangeable distributions across lengths, a stronger null than equality of means. The length and kinetic analyses are exploratory, with no adjustment for other comparisons. The intervals describe simulation sampling alone.
