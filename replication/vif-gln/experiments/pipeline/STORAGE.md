# A separate storage diagnostic

The first completed round after restart missed the 10⁻⁷ relative tolerance against the old frequency. The difference between the two fresh force routes was under 2 × 10⁻¹⁴ eV/Å. In the abandoned sequential result, all archived force integers were reproduced by reapplying the old grid of 10⁻¹¹ eV/Å. This is exploratory work on an observed discrepancy.

Before running the new numerical comparison, choose the coarsest binary grid with a conservative log-product perturbation estimate below half the original relative tolerance after exponentiation. Require an absolute minimum curvature of at least 0.25 eV/Å² in both original full spectra after translation replacement, consistent with the known spectra of the old archive. For dimension d, step h and grid spacing t, take the spectral perturbation bound as d t/(2h), then use the worst admissible log change for all d modes at each state. Use powers of two through 2⁻⁶² and reject integer overflow.

Test this choice on both complete force records against newly diagonalized unrounded results, compare to the old grid, check signed mode counts and retain all outcomes. Do not change any original gate. This is an estimate in exact arithmetic under a spectral gap assumption. A separate numerical tolerance is required for the eigensolver.
