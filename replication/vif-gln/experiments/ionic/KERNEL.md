# Follow-up after the failed Ewald tolerance

The radius-15 error was 2.263017 × 10⁻⁶ eV/Å² and persisted at 16. Recomputing the complex force at three columns agreed with the finite phase difference to 3 × 10⁻¹³ eV/Å². The local implementation used SciPy erfc. Source inspection shows that LAMMPS approximates both erfc and the factor 2/√π. This discrepancy could explain the plateau.

**Before testing this explanation**, keep the reference, coordinates, routes, step and radius fixed. Replace only the real-space formula with the one specified by the pinned LAMMPS source. Require agreement within 10⁻⁸ eV/Å². Separately regenerate all short-range reference columns by turning off the reciprocal force computation in LAMMPS after specifying the same split. Compare local and reciprocal contributions independently at that tolerance. Retain the original failed comparison regardless of the outcome.
