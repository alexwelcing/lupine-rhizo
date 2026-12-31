## Do the two sides reach the intended vacancies?

A single negative mode characterizes local curvature. We also tested where the structure goes. From the projected midpoint, move only the migrating atom 0.20 Å along either sign of the unit vector parallel to [110]. Evaluate the raw energy and force. Then let every atom relax at fixed cell with no imposed symmetry. Each of these tests uses the same potential as the original calculation.

The positive release should return to the saved minimum. For the negative release we construct its partner by inversion about the hop midpoint. With $d=a(1,1,0)/2$, inversion takes $r$ to $d-r$. Match the host labels using ideal half-lattice coordinates modulo the box, keeping the migrant's identity. Check that applying the permutation twice restores every label and that inversion fixes the midpoint. Compare endpoints site by site using shortest periodic differences after subtracting their mean translation. No rotation or fit to an arbitrary permutation is allowed.

| Cell | Initial drop for either sign (meV) | Larger final force norm (µeV/Å) | Larger site error (µÅ) |
|---|---:|---:|---:|
| Cu 4³ | 29.938 | 0.78 | 0.30 |
| Cu 5³ | 29.904 | 0.86 | 0.51 |
| Cu 6³ | 29.898 | 0.97 | 0.40 |
| Cu 8³ | 29.900 | 0.99 | 2.08 |
| Al 4³ | 36.789 | 0.92 | 0.71 |
| Ni 4³ | 55.228 | 0.52 | 0.20 |

All twelve releases lower the energy and have a force component along the release direction. Each final energy differs from the reference minimum by less than $8\times 10^{-10}$ eV. The wrong endpoint gives a maximum site error above 2.45 Å in every case. Together with the curvature check, this supports the modeled nearest-neighbor hop. It does not prove that this is the lowest possible path.

The first pass targeted a maximum gradient component of $10^{-7}$ eV/Å. The negative Al branch reported an abnormal line-search stop at a raw force norm of $2.59\times10^{-7}$ eV/Å. We retained that pass under `initial_trial` and reran the entire set with $10^{-6}$ eV/Å. All twelve then met the gradient criterion. The table uses the second pass. We require the endpoint energy to match within $10^{-7}$ eV, the maximum site difference within $10^{-4}$ Å and the largest unprojected force norm below $5\times10^{-5}$ eV/Å.

[Release script](downhill.py) · [Both run records](downhill.json). Regenerate with `python -B downhill.py POTENTIAL_ROOT STATES_DIRECTORY > fresh-downhill.json` in the same LAMMPS environment. The release optimizations are separate connectivity checks and excluded from displacement and solver timings.
