# Which carbon controls the splitting?

Local exploratory extension after the nitrogen result. We have seen the H/D crossing, its mode frequencies, infrared tests and the avoided crossing with one heavy nitrogen. We have not evaluated these single-carbon substitutions. The GFN2-xTB primary geometry, electronic force matrix, order indices and pair of moving D labels stay fixed.

## Predictions to freeze

For each of the six inequivalent carbon sites 0 through 5, add mass on one ring only. Use 13.003355 u for ¹³C and 12 u for ¹²C. Predict the minimum local wavenumber separation of ranks 29 and 30, counted from one with the rigid modes included. Use the two mass-normalized modes at the unperturbed crossing. In this basis the slope matrix for changing t is diagonal. If the parity eigenvectors have three-component displacements a and b on that atom, the off-diagonal frequency perturbation is −ν δm (a·b)/2. Retuning t cancels the diagonal difference to first order. The predicted gap is ν δm |a·b|. As a simple comparator use ν δm ‖a‖ ‖b‖, which ignores vector direction. No intercept or rescaling. Freeze the numbers and ranking before evaluating the substituted matrices.

## Checks

1. Check isolation of the doublet and unequal slopes. For each site at 0.001 of the mass increment test whether the measured gap differs by at most 1% relative to its nonzero first-order prediction. If the linear term vanishes use an absolute tolerance of 0.000001 cm⁻¹. This is a numerical limit check.
2. For the full isotope increment report all six gaps, minimizing t, nearest other level, largest predicted and observed site, mean absolute error and rank correlation for both rules. Count this as a useful finite-mass prediction only if the largest site is correct and error is lower than for the direction-blind comparator. Report every failure. The six examples are correlated and cannot establish generalization.
3. For each increment use the full 78-coordinate mass problem, with no parity split. Search the fixed window 0.08 ≤ t ≤ 0.30 on 221 grid points and refine all sampled local minima, including both boundaries as candidates. Repeat at 441 points and require agreement to 0.000001 cm⁻¹. Report any boundary minimum. These are numerical searches over a window, without a global certificate. At full mass repeat on the exchanged site as a check. Then label both half-turn partners and test whether a parity crossing survives in the same window.

This extension is a Rhizo perturbation calculation motivated by the sector test. Neither Gökmen’s theorem nor GLN supplies a quantitative gap after the symmetry is lost. The isotope calculations are conditional harmonic model predictions.
