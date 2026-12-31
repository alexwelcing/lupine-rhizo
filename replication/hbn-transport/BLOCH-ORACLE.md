# A real-space check on the cubic interaction

[Script](bloch_oracle.py) · [Recorded residuals](bloch_oracle.json) · [Bloch calculation](cubic.py) · [Real-space force kernel](sheet.cpp)

The test asks whether a wave in the oblique isotope cell produces the correct forces in a rectangular simulation. For mask 507, an 8 × 8 rectangle contains four copies of the 4 × 4 cell. Its period vectors in those cell units are $(2,0)$ and $(1,2)$. A wave at $q=(1/2,1/4)$ has integer phase cycles on both periods while still exciting imaginary components. Three fixed random directions probe all three spatial components.

For a complex mass-weighted vector $x$, form the real-space displacement $X$ by dividing by square-root masses and multiplying by the Bloch phase. A second, real vector $y$ produces a periodic probe $Y$ at Γ. The negative linear force on $X$ must match the action of the mass-weighted dynamical matrix with output masses and phases restored. In three trials the maximum absolute difference was below $1.8 × 10^{-8}$ eV/Å. Using the opposite wavevector with the original real-space phases gave errors above 30 eV/Å.

For the cubic term, write $F$ for the nonlinear real-space force. Compare the single-cell energy derivative at $(0,q,-q)$ against

$$
-\frac{1}{4h^2}\sum_{u\in\{\Re X,\Im X\}}
Y^T\big[F(hu)+F(-hu)-2F(0)\big].
$$

The minus sign converts force to energy derivative. The real and imaginary parts give the quadratic contraction on a conjugate wave pair. Dividing by four removes the repeated cells. For each direction, reducing the dimensionless displacement multiplier from $10^{-3}$ to $10^{-4}$ decreased the discrepancy. At the smaller step all relative errors were below $2.5 × 10^{-8}$ in the archived run.

Build the executable from this directory's `sheet.cpp` and run `python -B bloch_oracle.py ./sheet` with its actual path. The script checks tolerances and writes JSON to standard output. Different compilers can change the last few digits. This tests phase conventions, derivative signs and repeated-cell normalization against an independent implementation of the same force law. The physical accuracy of the potential, the scattering-rate prefactor and wavevector convergence need separate checks.
