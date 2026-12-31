# Exploratory AgNi and CuPt checks
The 4³→8³ audit identified one AgNi endpoint with four segments of equal counts but different midpoints. Check the first returned edge at (2,2,6)/8 to (4,2,6)/8. Recompute AgNi at 8³ and 16³. At (3,2,6)/8 the wave order is eight. Construct its phase kernel and test both predicted negative eigenvectors and the next branch in a smallest compatible supercell via independent central total energy curvature. Use 0.01 and 0.005 Å peak atomic displacements and both cosine and sine quadratures. This is selected after seeing numerical results, for validation of the mechanism, not statistical inference.

## AgNi path after inspecting the 16³ sample

Fix q=(t,1/4,3/4), 1/4 ≤ t ≤ 1/2. Test interval subdivision using the 16³ Fourier coefficients at both steps. Exclude a crossing in a box only if a second-order norm bound passes, using a 0.00001 THz² numerical allowance. Cap depth at 16 and retain unresolved boxes. This is a numerical model check. A separate explicit 64 × 4 × 4 force calculation will test the interpolant at 17 points on this path, including 12 not on the 16-grid per step. Check the full spectrum and all threshold counts. Do not adjust thresholds or interpolation after looking at these holdouts.

## Challenge points after path subdivision

Each one-mode region has a rational point with denominator 68. Test q=(19,17,51)/68 and (32,17,51)/68 at both force steps with a 68-cell quotient and separately with an explicit 68 × 4 × 4 supercell. The prediction for both points is exactly one eigenvalue below −0.0025 THz². Check signed frequencies separately from this threshold statement. Both points come from one selected example. They may be symmetry related.
