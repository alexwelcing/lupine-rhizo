# An unrounded test of the copper vacancy calculation

This is a new, internally specified comparison. The earlier Cu6 experiment missed its archival target. We know the previously published branch results on Cu4, Cu5, Cu6 and Cu8, including the effect of rounding forces and the Cu8 analysis timings. The original outcome stands. No new forces, structures, products or timings have been evaluated for this follow-up.

## One question

For the same specified model, coordinates and centered Cartesian stencil, does disjoint force packing followed by symmetry-block analysis recover a direct full-spectrum Vineyard prefactor at lower cost than an already symmetry-aware sequential calculation?

Use the archived Cu6 endpoints and a new Cu7 minimum and midpoint, with the original fixed-box preparation, Mishin Cu01 file, 3.615 Å lattice constant, Cu mass 63.546 u and 0.001 Å displacement. The new size is a transfer within the same potential, lattice and vacancy mechanism. Do not choose a replacement cell on failure. Require forces below 5 × 10⁻⁵ eV/Å (maximum atomic norm) on stationary inputs. Test Cu7 connectivity independently by releasing the migrating atom by ±0.20 Å along [110], relaxing all sites without symmetry, verifying opposite vacancy endpoints, forces below the same threshold, energies within 10⁻⁷ eV and coordinates within 10⁻⁴ Å after common translation. Keep the prior Cu6 endpoint evidence separate.

Compare exactly the prior sequential unblocked and packed orbit-row implementations, including signed probe and support construction, both reference forces, every displaced force, recovery, translation treatment, determinants, inertia and unstable eigenpair through the frequency factor. No reuse between calls. Exclude calculator and coordinate loading, file I/O, reference generation and scoring, state relaxation and saddle discovery. One pinned CPU, one thread per numerical library, warm both on Cu4. Use eight paired rounds on each size with four runs of each method first. In NumPy default_rng seed 719203 shuffle four zeros followed by four ones separately for Cu6 then Cu7, then shuffle the 16 cell/round pairs. Zero starts with sequential. Retain all trials, paired wall and CPU times and call counts. Analyze each size separately.

## Independent reference

For both states at each size, create every plus and minus displacement independently from the base coordinates. Evaluate all Cartesian force components in the specified one-rank LAMMPS engine. Use no point group, masks, packing, rounding or inferred columns. Retain the unsymmetrized centered Hessian as binary64. Reference collection may proceed concurrently on a different core. Do not score or inspect its spectra until sealing the timed results. Form the symmetric part and remove translations by an explicit orthogonal complement. Diagonalize every remaining mode. Check that there are zero negative modes at the minimum, exactly one at the saddle, no remaining absolute eigenvalue below 10⁻⁵ eV/Å². Compare both timed methods with this reference, including raw matrix entries before symmetrization.

## Decision fixed for both sizes

* Require every signed seed response from packing within 10⁻⁸ eV/Å of sequential, every reconstructed Cartesian Hessian entry within 10⁻⁵ eV/Å² of direct, both positive log sums within 10⁻⁶ absolute and each prefactor within 10⁻⁷ relative to direct. Require the above state, connectivity and sign checks. Any missing or invalid timing trial fails the comparison.
* Require at least 20% fewer counted force calls, a ratio of median wall times of at least 1.20 and at least six of eight paired wall wins at **each** size. Report losses as well as successes. No performance inference about other materials, hardware, stencils, sparse solvers, dynamics, saddle searches or physical rates.
* As a secondary diagnostic only, replay the old 10⁻¹¹ eV/Å storage grid on the sequential signed changes at both sizes. Compare it to full precision. Check Cu6 against the earlier integer archive. No revised tolerance, substitution or pooled pass.
