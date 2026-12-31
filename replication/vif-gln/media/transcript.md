# Where the count changes

[Film](../Count.mp4) · [Timed captions](Count.srt) · [Print edition](../brief.pdf) · [Interactive figures](../lab.html)

The narration addresses Sinan Gökmen. The notes after each passage describe the image and identify the evidence.

## 00:00 · What a determinant misses

In your two-row model, the determinant is positive here. And here. Yet between these two points, four states fall below the proposed energy bound. At Lupine Science, we study what simulations miss. What can a change in the count reveal?

**Figure note.** Level heights in the opening are schematic. The endpoint counts come from the full matrix. The four levels are separated horizontally for visibility. H is the three-electron Hamiltonian and L is the attained Müller minimum.

[Two-row matrix and pivot signs](../energy/crosscheck.md)

## 00:20 · Two correlated probes

Consider this path in reciprocal space. Seventeen samples suggest a jump from zero to two unstable modes. We used the Fourier phases from GLN to bound the variation between samples. Direct force calculations confirmed one mode below threshold in each of these narrow windows.

**Figure note.** The cutoff is −0.0025 THz² in signed squared frequency. In this film, unstable means below that working cutoff. The uniform samples miss both one-mode intervals. Four transition bands remain unresolved. GLN supplies the translation identity and Rhizo supplies the variation test. The correlated probes use two displacements in two cell designs.

[Interval rule](../periodic/methods.md) and [reflection control](../periodic/symmetry.md)

## 00:40 · The cost of reuse

Could we reuse the interior block of a framework? In this spring model, all 256 counts agreed. Adding weak springs closed a path across cells. Moving oxygen to the boundary fixed the topology. We still needed every full solve.

**Figure note.** A finite fragment illustrates the 106-site periodic model. The 128-spring baseline is distinct from the two augmented graphs. Adding 24 oxygen pairs to the 398-spring variant gives the winding path. With Zn and O on the interface, the margin test still fails at one threshold at each wavevector. Including H removes those fallbacks.

[IRMOF-1 stress calculation](../framework/stress.md)

## 01:00 · The opening of the gap

For three electrons, where does the energy bound first fail? You proved a violation close to unit repulsion. We kept the reference density in your code. Three eighths on every orbital. We propose a single density matrix that attains your floor throughout the interval.

**Figure note.** The four sites are drawn with two spin orbitals each. The shaded strip marks Gökmen’s violation interval of [0.98, 1]. The plotted difference uses the minimum L minus the true ground energy. The eight bars are diagonal densities in the site and spin basis.

[Two-row reduction](../energy/transition.md)

## 01:20 · The equality case

Here’s the step we’d like you to check. Fix a pair of channels. The difference from the lowest pair energy splits into four squares. Each coefficient is nonnegative. Now choose these four identical blocks. Every term vanishes. The diagonal densities also match the reference.

**Figure note.** Each ordered channel pair contributes four weighted squared moduli. The density root is shown in channel order. For matching rows the coefficient 1 − w vanishes. The other three terms vanish at the proposed amplitudes. Pair nullity counts complex directions, before the physical constraints on a density matrix.

[Exact identity and controls](../energy/identity.md) and [standalone Lean result](../energy/PartnerFloor.md)

## 01:40 · The first crossing

We used a different basis and exact elimination on all 56 states. One fixed transformation gives straight lines, each starting at one. A line that crosses zero can never come back.

**Figure note.** The 56-state count uses integer elimination. An independent Lean proof compares all 56 ordered triples with the attained minimum using a positive test vector. The closing frame refers to the fixed trial in Gökmen’s eight-state sector. See minimum, fixed_violation_hi and Fock.ordering in energy/vif/.

**Closing frame.** The same density attains the minimum. Above contact, a fixed state lies lower. The explicit fixed trial works from u = 0.808240087240 to 1.

[Integer shifts](../energy/crosscheck.py) and [Lean proof with reproducible audit](../energy/vif/)
