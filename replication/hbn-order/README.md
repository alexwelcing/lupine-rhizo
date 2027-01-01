# Does boron isotope order still improve heat flow at 64 nm?

**Rhizo · experiment 03 · proposed for an independent Google Cloud run**

[Operator instructions](RUN.md) · [680 planned trajectories](jobs.csv) · [Earlier 4 and 8 nm study](../hbn-transport/) · [Pattern selection](../hbn/)

**Please run the eight settling tests first and return their records for review.** The full experiment tests whether keeping a boron isotope pattern aligned across a sheet of hexagonal boron nitride (hBN) increases in-plane heat transport. Hold the boron mixture at exactly 50% ¹⁰B and 50% ¹¹B. Change only where the isotopes sit within each paired comparison.

## Why this comparison matters

At 8 nm, the [earlier simulations](../hbn-transport/README.md) found a 3.77% advantage over randomly placed isotopes. An arbitrary repeating tile also gained 3.09%. Repetition itself could explain most of the gain. The critical control keeps the same local pattern in every 4 × 4 tile but shifts each tile independently. This tests whether alignment across tiles matters as the heat path grows. Shifting the tiles also changes their boundaries, so the result alone cannot establish phonon coherence.

## What to run

| Stage | Design | Runs | Four-worker estimate |
|---|---|---:|---:|
| **1 · Settling** | One aligned and one random sheet at 16, 32 and 64 nm, plus a wider 64 nm pair | 8 | 2.7 h |
| **2 · Main study** | Eight arrangements per seed, with 16, 16 and 32 independent seeds at those three lengths | 512 | 115.7 h |
| **3 · Sensitivity** | At 64 nm, vary width, temperature difference, timestep, measurement time and bath damping separately | 160 | 81.1 h |

These are local throughput projections. Benchmark the target CPU before reserving the remaining time. Each stage needs its own decision. Keep the pilot outside the statistical sample.

The previous local pilot passed its automated limits, yet all four 64 nm sheets warmed by 1.00–1.44 K between the first two measurement windows. This time let the system settle for **144 ps** after switching on the temperature difference. Measure the following **288 ps**. Compare against the old 72 ps settling schedule within each new trace. Stop for review if the sheet is still warming or the estimated heat flow depends materially on the window.

## What would count as a result?

At 64 nm, compare the aligned pattern against **both** random placement and independently shifted 4 × 4 tiles. Require the lower end of each paired 97.5% confidence interval to exceed a **1% gain**. Report the estimates, intervals and sensitivity results even if either test fails. An advantage over arbitrary repeating tiles is a separate question.

A positive result would support an effect in this finite classical model. Experimental conductivity, linewidths and a unique benefit from the four chosen designs remain open questions.

**Return** the raw heat and temperature blocks, all diagnostics and failures, executable and input hashes, paired analysis, actual timing and cost, and the operator’s review of settling and contact effects. See the [run and return checklist](RUN.md).
