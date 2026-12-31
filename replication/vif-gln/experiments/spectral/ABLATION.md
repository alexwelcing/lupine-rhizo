# Exploratory Cu8 comparison

The primary records were already known when designing this comparison. This documents the plan before running either mixed route. The objective is to separate assembly costs from single-mode eigensolver costs within the eight-sector calculation. There is no threshold for the secondary comparison.

Use the same Cu8 pair as the primary study. Keep both the original and the representative-row assembly, and vary the single unstable mode solve between the original direct subset method and the iterative method. Apply the original log-product, prefactor, symmetry and iterative residual tolerances. Use the original single-core settings and timer boundaries. Warm all four paths on Cu4, run all four combinations in three paired rounds on Cu8 in a shuffled order (seed 8052), and retain each wall and process duration.

Compare the ratio of median wall times of old to new assembly separately for each eigensolver, and of direct to iterative solve separately for each assembly. Interpret small differences cautiously under variable host load. These measurements do not replace any primary record.
