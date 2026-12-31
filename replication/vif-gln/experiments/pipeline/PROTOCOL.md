# From stationary coordinates to a frequency factor

This follow-up uses the already known 863-site Cu6 minimum and saddle. We have seen timing and accuracy data on this material, separate analysis timings, and previous displacement packing. The new target is a single continuous run over both stages. Five paired rounds are timing repeats on one problem. This is an internal check, with no claim of an independent material test.

## Fixed comparison

Use the pinned Mishin copper potential, both archived stationary states, the identical signed Cartesian orbits from the original benchmark and h = 0.001 Å. Compare four combinations of two choices.

* Collect a fresh force change for each signed seed, or use exact two-hop support masks to pack disjoint changes. Symmetry-equivalent signed representatives can be substituted and rotated back. Both approaches already exploit the full point group. Count one reference per state for both. No response reuse between trials.
* Evaluate the prefactor with the unblocked Cholesky plus Lanczos implementation or the representative-row character projection plus Lanczos. Require the same sign checks, symmetry and residual guards as in the analysis challenge. Use the same acoustic and transpose treatment on each reconstructed matrix.

Use one pinned CPU and one numerical thread. Start after creating the calculators and loading stationary coordinates. Include fresh reference forces, orbit construction, graph search if used, every displaced force, recovery and expansion of the Cartesian stencil, translation and symmetry treatment, determinant, unstable eigenpair and frequency ratio. Stop after computing the frequency factor. Exclude calculator startup, verification against the external record, writes, finding or relaxing the states and any surrounding path or dynamics simulation.

Warm both solvers and the engine on Cu4. Shuffle the four methods with seed 12911, use each cyclic order once, then one fresh shuffle. Retain every trial and comparison. The primary contrast is packed with representative rows against sequential with the unblocked iterative solver. Report the separate effects against each single change, including losses.

## Rules

Require every component of every recovered force change within 1e−8 eV/Å of the original uncompressed sequential run in its round. Check each against the archived probes as well. Require each positive log sum within 1e−6 of the archived spectrum and every prefactor within 1e−7 relative. Require a reduction of at least 20% in counted calls, a wall ratio of medians of at least 1.20 and four of five wins for the primary contrast. No replacement of missing trials. Report failures. The Walsh and sign-flip methods from the disordered frames concern a different stencil. Do not attribute savings in this experiment to either decoder.
