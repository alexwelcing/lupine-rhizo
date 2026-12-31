# A low interior image can change the shortlist

[Study](README.md) · [All paths](paths.csv) · [Selection rule](budget.py) · [Energy and force audit](periodic/extensions.py)

For an index set $S$, write $B(S)=\max_{i\in S}E_i-\min_{i\in S}E_i$. This is the range in the campaign record. Enlarging $S$ can only increase $B$ for one path. **The difference between the ranges of two paths can move in either direction.** This is why a stopping rule for finding a maximum is insufficient.

## What the historical campaign measured

Of 30 locked paths, 23 have dense GPAW ranges and seven were deferred. All four guidance models have complete sparse comparisons on 21. Path 13 has two and path 14 has none. We preserve both rows. Path indices are zero-based. “Outside” means an absolute dense GPAW versus archived VASP range difference above the campaign’s 40 meV comparison threshold.

| Filter on the existing record | Paths | Outside |
|---|---:|---:|
| Active | 23 | 21 |
| Four complete guidance records | 21 | 19 |
| All four guidance models pick the same ordered pair of indices | 9 | 8 |
| All four sparse GPAW ranges recover dense GPAW within 10⁻⁹ eV | 20 | 18 |

The last two rows are separate filters. A guidance pick is a model prediction. The sparse set can also include other images. This audit compares recorded ranges. It does not infer individual GPAW extrema from a model’s picks. Of 253 unordered path pairs, 60 reverse order between the two archived protocols. Among the 20 paths with full four-model recovery, 47 of 190 pairs reverse. Pairs share paths and the 23 paths were selected by the original campaign.

The lowest five by GPAW are **27, 29, 17, 7, 16**. By the VASP record they are **29, 27, 26, 17, 7**. Even a perfect reconstruction of the GPAW order would drop 26. Both disputed paths are among the 20 with four-model recovery.

## A controlled comparison of the exchanged paths

Run fresh periodic GFN1 single points on both coordinate sequences, with parameters held fixed. Each sequence uses the same five indices. “Relaxed” refers to the source of the structures. We never reoptimized them under GFN1. The three-image set is a simple stress test, independent of the campaign’s model-specific anchor sets.

| Geometry source | Images | Range 16 (meV) | Range 26 (meV) | 26 minus 16 (meV) |
|---|---|---:|---:|---:|
| Initial | 0, 2, 4 | 146.972 | 92.676 | −54.296 |
| Initial | 0 through 4 | 176.714 | 286.454 | +109.740 |
| Relaxed | 0, 2, 4 | 136.768 | 34.798 | −101.970 |
| Relaxed | 0 through 4 | 136.768 | 34.798 | −101.970 |

Completing the grid changes the gap by +164.035 meV on the initial coordinates and zero on the relaxed ones. Put another way, exchanging coordinates changes the gap by −47.674 meV on three images and −211.710 meV on five. Rounding follows computation. The geometry and grid effects interact.

The initial path 26 minimum occurs at image 3. Restoring image 1 alone gives 285.878 meV, and restoring 3 gives 286.454 meV. Either exceeds the *complete* range of 16. Enumerating the four supersets of {0,2,4} independently on each path gives 16 choices. For initial coordinates 16 wins the 12 choices that add at least one image to 26. For relaxed coordinates 26 wins all 16. These are deterministic cases on one pair, with no independent-trial interpretation.

Electronic accuracy settings 0.1 and 0.01 shift individual energies by at most $4.31\times10^{-9}$ eV across these twenty comparisons. The [method](periodic/README.md#calculation-record) uses a neutral odd-electron cell and the same occupation prescription throughout. This says little about the physical reliability of GFN1 for Co and V compounds. Competing magnetic states and a different Hamiltonian could change the result.

### Can endpoint forces fill the missing values?

A post hoc check used every initial coordinate but only the energies and forces at 0, 2, 4. For missing image $j$, let $D=R_{j+1}-R_{j-1}$ and $q=R_j-(R_{j-1}+R_{j+1})/2$. A quadratic path on $[0,1]$ through these three structures has end tangents $D+4q$ and $D-4q$. Project the negative forces onto them to get slopes $s_L,s_R$. Cubic Hermite interpolation estimates the midpoint energy as

$$
\widehat E_j=(E_L+E_R)/2+(s_L-s_R)/8.
$$

The estimated ranges are **168.036 and 121.834 meV** for 16 and 26. The interpolant misses the order on the full initial grid. A small error on an observed image does not constrain an unobserved trough.

## Which quantity should the researcher request?

Let $H=\max_i E_i$. For fixed endpoints report $H-E_0$ and $H-E_n$ alongside $B$. Their maximum differs from $B$ by the depth of the lowest interior point below the lower endpoint. This identity needs no kinetic model.

| Full GFN1 profile | Minimum / maximum index | Range (meV) | Peak above first (meV) | Peak above last (meV) |
|---|---|---:|---:|---:|
| 16 initial | 1 / 3 | 176.714 | 164.524 | 17.552 |
| 26 initial | 3 / 2 | 286.454 | 92.599 | 92.676 |
| 16 relaxed | 4 / 2 | 136.768 | 44.859 | 136.768 |
| 26 relaxed | 4 / 2 | 34.798 | 33.483 | 34.798 |

This issue exists in the **archived VASP profiles** as well. Interior minima on 5, 14 and 29 lie 133.179, 58.132 and 67.702 meV below the lower endpoint. Path 29 reaches its maximum at the last image. Ranking by peak above the lower endpoint substitutes path 5 for path 7 in the lowest five. A trough along fixed images may indicate an intermediate, a poor initial interpolation or a model artifact. A physical rate needs validated basins and transitions.

## A rule for declining an unsupported ranking

Given valid intervals $[L_i,U_i]$ for the same target on each path, the best possible rank of $i$ is one plus the number of other $U_j<L_i$. The worst is one plus the number of other $L_j\le U_i$. These are sharp for a product of intervals with arbitrary tie breaking, and conservative under additional correlations. [The implementation](budget.py) returns **in**, **out** or **unresolved** relative to a budget. A missing range interval gets $[0,\infty)$.

For the GPAW list the gap between fifth and sixth is 118.222 meV. Assuming a uniform transfer error strictly below 59.111 meV would protect the set. Treating the 40 meV target as such an error bound would give a confident wrong answer for 16 and 26. With no justified bounds all 23 are unresolved for transfer. The VASP fifth-to-sixth margin is only 5.288 meV.

If every image has an energy interval $[l_i,u_i]$, a conservative range interval is $[\max(0,\max l_i-\min u_i),\max u_i-\min l_i]$. With unbounded missing images the sampled range supplies only a lower bound. An actionable next calculation is on a path whose bounds still cross the cutoff. In the replay field `grid_checks`, both initial GFN1 ranges remain unresolved at 0, 2 and 4. At all five sampled indices the lower range belongs to 16. This resolves a finite grid comparison. A continuous path or transfer to another method still needs a separate envelope.
