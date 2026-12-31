# Disorder beyond a perfectly repeating isotope cell

Internal design note written before calculating these 12 × 12 disorder results. The archived 4 × 4 homometric examples, their classical spectra, the perfect-repetition embedding and the earlier primitive-cell tests were already known. This exercise tests information loss under imperfect order. No assumed defect density or line shape is a fitted experimental parameter.

## Frozen contrasts

Use both pairs A (507, 2034) and B (5100, 37230). Repeat each parent nine times on the archived periodic 12 × 12 hBN lattice, preserving its original orientation. At exactly 72 heavy B sites compare the following conditions.

* Exchange r = 1, 4 or 9 heavy sites with r light sites, sampled uniformly without replacement from each pool over the full sheet. These change 1.39%, 5.56% or 12.5% of placements.
* In each of the nine 4 × 4 tiles independently translate its parent motif by a uniform integer shift modulo four along each lattice axis. Keep the B and N lattice fixed. This creates a mosaic with perfect local recipes and imperfect registration between tiles.
* Draw a uniformly random 72-site heavy set. This reference has no parent label.

## Tests

1. For the same four-site shape as before, count heavy embeddings under all 144 translations and six allowed orientations. Compute the ensemble mean and variance analytically for every parent and condition. Report mean contrast relative to perfect repetition, with the spread of a single independent pair. An ensemble difference alone does not imply reliable assignment of one sheet.
2. Use the 12 × 12 in-plane force records for Tersoff and ExTeP. Treat the four-cell translations along both axes as symmetry tests. Always solve the full 576-dimensional mass-weighted problem for the simulations, including negative controls. Check the ordered limit against the independent small-cell spectra. Quantify leakage out of the normalized repetition subspace. Reject exact reduction whenever either the stiffness or masses lose the required periodicity.
3. Project all modes onto the 64-dimensional repetition subspace and compare the resulting spectral trace to the two perfect-parent templates for that pair and force model. Fix a Lorentzian FWHM of 8 cm⁻¹ and report 4 and 16 as sensitivity checks. Score each sheet by its coordinate on the line joining the templates in the squared-integrable function space. Parent 1 scores +0.5 and parent 2 scores −0.5. Report the mean difference, a standard error, the fraction assigned correctly at threshold zero and the fraction of all cross-parent comparisons correctly ordered (ties count half). A mean score difference of 0.5 retains half the initial separation along that direction. No threshold tuning or detection-limit inference.
4. Use 20 independently drawn sheets per parent and condition, plus 20 shared unlabelled references. Use the same masks for both force models and all widths. This is an exploratory numerical ensemble. Repeated force models and widths are not independent replicates. A failed or transferred spectral pattern here cannot establish conductivity, optical intensity or lifetime.
