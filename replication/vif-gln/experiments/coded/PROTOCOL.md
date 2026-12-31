# Can one recover overlapping finite-displacement responses?

This is a prospective solver test inside a retrospective research program. We know the earlier Cu8 results and the lattice constants, cutoffs and crystal structures. We chose the new Cu5 cell because two conservative force support balls cannot fit there, yet three local energy neighborhoods can plausibly be distinct. No new force data or schedules were evaluated before this plan. No external registration.

## Task and domains

Recover every Cartesian centered force-difference column in a frozen, periodically repeated, symmetry-broken vacancy configuration. Use all atoms in all three directions at h = 0.001 Å. The primary case is fcc copper with the Mishin Cu01 table at five conventional cells per edge. Secondary tests are Cu4, Cu6, Al5 with Al99 and diamond Si4 with the Stillinger–Weber table from the pinned LAMMPS wheel. Use the previous nominal fcc lattice constants and 5.431 Å for Si. Remove the origin site. Add independent Cartesian Gaussian offsets of standard deviation 0.025 Å with NumPy default_rng seeds 501, 401, 601, 502 and 403 respectively. These off-equilibrium frames challenge force recovery. No diffusivity, stability, temperature or material ranking follows. No symmetry transport is allowed.

## Method and baselines

One energy term can depend only on atoms in its closed cutoff neighborhood. Construct an undirected graph on sites using the nominal cutoff plus twice the displacement and a positive numerical margin. Moved sites may participate together only if their closed neighborhoods are disjoint. A changed force must then lie in the site's closed two-hop neighborhood.

1. Evaluate every positive and negative displacement individually. This is the numerical reference.
2. Group sites only when their two-hop neighborhoods are disjoint. Use the same direct two signs per batch. A single batch may contain more than two sites. This graph baseline is stronger than requiring empty geometric support-ball intersections.
3. Permit two-hop overlap using nonconstant columns of a Walsh matrix. Each column can be reused only on sites with disjoint two-hop neighborhoods. Distinct columns can share output sites. The input sites must retain disjoint one-hop neighborhoods. Use four- and eight-row candidates. Choose purely by the number of calls with the direct graph scheme available for fallback. No use of energy or force data to choose the plan. Use deterministic greedy packing with natural, degree and fixed random orders. Prefer the cheaper baseline on ties.

Collect five paired rounds for Cu5 and one complete round for each transfer case. Randomize method order within each round with a fixed seed. One CPU thread per process. Use identical state and engine and a common warm-up. Include graph construction, plan search, force calls, decoding and matrix assembly in the relevant timings. Exclude fresh calculator creation, I/O and post-run comparison. Keep each trial and each method, including losses. Report wall and process times. Timings on a shared machine are descriptive.

## Decision rules

* Require maximum absolute error no greater than 1e−7 eV/Å² on **every** raw Hessian entry, before any symmetry or translation correction, for every declared case. Require full coverage and finite values. No excluded sites or failed configurations.
* For Cu5 require at least 20% fewer calls than both controls, at least 1.2× wall time ratio of medians and a wall time win in at least four of five rounds against each. Separate this decision from accuracy and from any secondary examples.
* Compare to an independent decoder for representative batches. Check support and sign rules, periodic rewrapping, a site permutation, a deliberately corrupted route, and a shared-output collision. Challenge the locality assumption with an explicit nonlocal harmonic coupling. Check whether a mixed-difference test alone would detect it. Unknown force models must be declined by the paired runner. Never use this eligibility rule for long-range electrostatics or DFT.
* Demonstrate that a failure on a synthetic control is detected. Record assumptions and deviations even if inconvenient. No claim of a new mathematical identity or an end-to-end simulation speedup.
