# Conductivity comparisons

[Model](TRANSPORT.md) · [Data](transport.json) · [Code](tables.py) · [Raw estimates](runs.csv)

A positive difference favors the first treatment. Intervals are paired and two-sided. Percentages use log ratios. Absolute differences are in W m⁻¹ K⁻¹. Positive blocks count strict wins, including when the outcome is a mean over four masks. Estimates sharing a control are dependent.

## 4.0064 nm · nonlinear forces

| Comparison | Difference (%) | Absolute difference | Positive blocks |
|---|---:|---:|---:|
| Ordered mean − random | +1.35 [+0.73, +1.98] | +0.30 [+0.16, +0.44] | 12/12 |
| 507 − 2034 (A) | -0.17 [-0.73, +0.40] | -0.04 [-0.16, +0.09] | 5/12 |
| 5100 − 37230 (B) | -0.03 [-0.77, +0.72] | -0.01 [-0.18, +0.16] | 8/12 |
| 6.25% errors − random | +0.64 [-0.25, +1.53] | +0.14 [-0.06, +0.34] | 7/12 |
| 6.25% errors − intact parent | -0.65 [-0.95, -0.34] | -0.15 [-0.21, -0.08] | 2/12 |
| Parent − shuffled interior | +1.04 [+0.22, +1.87] | +0.23 [+0.05, +0.41] | 10/12 |
| Shuffled interior − random | +0.25 [-0.31, +0.82] | +0.06 [-0.07, +0.18] | 7/12 |
| Ordered mean − arbitrary tile | +0.46 [-0.37, +1.30] | +0.10 [-0.08, +0.29] | 6/12 |
| Arbitrary tile − random | +0.89 [-0.15, +1.94] | +0.20 [-0.03, +0.43] | 9/12 |
| Shifted domains − random | -0.50 [-1.52, +0.52] | -0.11 [-0.34, +0.11] | 4/12 |
| Shifted domains − intact parent | -1.78 [-2.49, -1.06] | -0.40 [-0.56, -0.24] | 1/12 |

Means for ordered and random sheets are **22.607 and 22.307** W m⁻¹ K⁻¹. One-path conductances per width are 1.8818 and 1.8569 W m⁻¹ K⁻¹. A and B use 97.5% intervals, all others use 95%. Rows from the shuffled interior onward are post hoc.

## 8.0128 nm · nonlinear forces

| Comparison | Difference (%) | Absolute difference | Positive blocks |
|---|---:|---:|---:|
| Ordered mean − random | +3.77 [+2.89, +4.65] | +1.52 [+1.17, +1.86] | 12/12 |
| 507 − 2034 (A) | +0.68 [-0.65, +2.04] | +0.28 [-0.27, +0.83] | 9/12 |
| 5100 − 37230 (B) | +0.11 [-1.10, +1.32] | +0.05 [-0.47, +0.56] | 6/12 |
| 6.25% errors − random | +2.44 [+1.35, +3.55] | +0.98 [+0.54, +1.42] | 11/12 |
| 6.25% errors − intact parent | -1.67 [-2.44, -0.89] | -0.70 [-1.02, -0.37] | 1/12 |
| Parent − shuffled interior | +4.02 [+2.82, +5.23] | +1.62 [+1.15, +2.08] | 12/12 |
| Shuffled interior − random | +0.16 [-0.65, +0.97] | +0.06 [-0.26, +0.38] | 5/12 |
| Ordered mean − arbitrary tile | +0.66 [-0.24, +1.56] | +0.27 [-0.10, +0.65] | 8/12 |
| Arbitrary tile − random | +3.09 [+2.05, +4.14] | +1.24 [+0.83, +1.66] | 12/12 |
| Shifted domains − random | +0.66 [+0.04, +1.29] | +0.26 [+0.01, +0.52] | 10/12 |
| Shifted domains − intact parent | -3.38 [-4.32, -2.42] | -1.42 [-1.82, -1.01] | 0/12 |

Means for ordered and random sheets are **41.746 and 40.230** W m⁻¹ K⁻¹. One-path conductances per width are 1.7375 and 1.6744 W m⁻¹ K⁻¹. A and B use 97.5% intervals, all others use 95%. Rows from the shuffled interior onward are post hoc.

## Sensitivity checks

Each comparison is ordered versus random. Harmonic sheets use all four patterns. The final three comparisons cycle through parents at 4.0064 nm. The half-drive control uses a 50 K difference. Width doubles to 16 rows in the next control. The last uses a 0.5 fs step.

| Setup | Difference (%) | Absolute difference | Positive blocks |
|---|---:|---:|---:|
| Harmonic 4.0064 nm | +1.59 [+0.89, +2.29] | +0.38 [+0.21, +0.54] | 8/8 |
| Harmonic 8.0128 nm | +5.52 [+4.12, +6.95] | +2.43 [+1.82, +3.04] | 8/8 |
| Half drive | +1.23 [-0.05, +2.52] | +0.27 [-0.02, +0.57] | 6/8 |
| Double width | +1.02 [+0.61, +1.43] | +0.23 [+0.14, +0.32] | 8/8 |
| Finer step | +0.53 [-0.43, +1.50] | +0.12 [-0.10, +0.34] | 6/8 |

Compare full nonlinear and harmonic forces on exactly the same eight seed blocks. The relative interaction divides the ordered-to-random ratio under nonlinear forces by that under harmonic forces and reports the change from unity as a percentage. The absolute interaction takes the paired difference of the two absolute advantages. Both interactions are exploratory.

| Length | Nonlinear (%) | Harmonic (%) | Relative interaction (%) | Absolute interaction |
|---|---:|---:|---:|---:|
| 4.0064 nm | +1.43 [+0.75, +2.10] | +1.59 [+0.89, +2.29] | -0.16 [-0.64, +0.33] | -0.06 [-0.17, +0.05] |
| 8.0128 nm | +3.68 [+2.64, +4.73] | +5.52 [+4.12, +6.95] | -1.75 [-2.91, -0.56] | -0.96 [-1.49, -0.43] |

## Time windows and energy accounting

Window estimates reuse the same trajectories. They show the percentage gain over random for the first and last 30 ps of production. The imbalance is the signed heat sum divided by mean power magnitude. The integration residual subtracts the heat sum from total energy change before division. Reported maxima use absolute values. For the two nonlinear primary lengths the arm column excludes the later challenges. The individual extremes include all arms. Strip ΔT is the smallest observed hot-minus-cold production mean across runs.

| Panel | First half (%) | Last half (%) | Worst arm imbalance | Worst run imbalance | Worst run integration residual | Min strip ΔT |
|---|---:|---:|---:|---:|---:|---:|
| short | +1.42 [+0.39, +2.47] | +1.30 [+0.69, +1.91] | 0.088% | 1.307% | 0.0124% | 67.7 K |
| long | +4.13 [+2.89, +5.39] | +3.42 [+2.22, +4.64] | 0.417% | 2.305% | 0.0211% | 70.0 K |
| linear32 | +1.95 [+0.64, +3.27] | +1.26 [+0.29, +2.23] | 0.103% | 1.299% | 0.0068% | 66.6 K |
| linear64 | +5.54 [+3.76, +7.34] | +5.52 [+4.06, +6.99] | 1.180% | 3.513% | 0.0159% | 66.7 K |
| weak | +1.17 [-0.82, +3.20] | +1.32 [-1.10, +3.81] | 0.658% | 2.895% | 0.0151% | 32.8 K |
| wide | +1.01 [+0.49, +1.54] | +1.00 [-0.02, +2.04] | 0.133% | 1.131% | 0.0064% | 69.4 K |
| step | -0.10 [-1.41, +1.23] | +1.18 [-0.20, +2.58] | 0.277% | 1.538% | 0.0073% | 67.2 K |

The [primary rule](SAMPLING.md) **passed**. This evaluates one finite-sheet computational hypothesis. The separate question of experimental detectability remains open.
