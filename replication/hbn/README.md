# Which isotope patterns can a phonon model tell apart?

**Lupine Science · Rhizo research correspondence · 31 December 2026**

[Five-page brief](BoronNitride.pdf) · [Experimental comparisons](EXPERIMENT.md) · [Mathematics](SCIENCE.md) · [Lean proofs](theory/) · [TMS 2027](TMS.md) · [Run the study](REPLAY.md) · [Download the archive](https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/refs/heads/research/vif-gln-correspondence/replication/Rhizo-hBN.zip)

Two pairs of periodic hBN sheets have **identical isotope counts for every single site, pair and triangle after translation averaging**, yet the calculated vibrations distinguish them. In a higher-cutoff first-principles calculation the two same-rank differences are **5.48 and 5.63 cm⁻¹**. A four-site count resolves both ambiguities. The experimental papers constrain the isotope shift. They leave the predicted ordering effect open for a direct test.

## First recover the measurements

| Source | What we recovered | Remaining uncertainty |
|---|---|---|
| [Yuan et al., 2019](yuan/) · bulk | All four Raman centers to the reported precision. A [three-layer refit](yuan/THERMAL.md) gives 564 against 585 ± 80 W m⁻¹ K⁻¹ for the ¹⁰B-rich in-plane conductivity. | Linewidths differ. The heat fit covers one published transient and depends on pulse timing and layer inputs. |
| [Cai et al., 2020](cai/) · monolayers | Both Raman temperature slopes, the optical absorption estimate and a 0.967 beam correction against 0.97. | Raw peak positions and aggregation are missing. We could not independently recover both absolute thermal conductivities. |

[Independent calculations](raman.json) give mean absolute center errors of 2.33 cm⁻¹ against Yuan’s bulk series and 1.81 cm⁻¹ against the graph-derived Cai monolayer estimates, at fixed geometry with no fitted frequency scale. The anchored mass law is competitive. Harmonic results do not establish a change in heat transport.

## Then challenge the representation

1. **Enumerate the whole cell.** [65,536 labelled patterns](catalogue.json) give 845 distinct classes under hBN’s species-preserving operations. [A second enumeration](crosscheck.json) checks the multiplicities. At 50% enrichment the number of indistinguishable pairs falls from 12,246 by composition to 258 with pairs and two with triples.
2. **Explain the two exceptions.** A translation swaps every light and heavy site. [The proof](theory/Complement.lean) shows why the centered odd correlations then vanish. [The mechanism test](mechanism.json) connects the first unequal spectral moment to four-step walks on boron. [A constructive extension](LIFT.md) gives primitive examples for infinitely many cell sizes.
3. **Quantify what a predictor loses.** Any single-spectrum predictor that uses only these complete through-third-order counts incurs at least **2.817 cm⁻¹** worst absolute error to three decimals on the 64 Ry half-heavy table. [One additional motif](information.json) separates its remaining rows. [A 17-integer alternative](fingerprint.py) also works when each feature is averaged over orientations. Both are exact finite-cell identification results.
4. **Keep the physical decision separate.** [Born-charge projections](response.json) predict a small optical contrast under both tested broadenings. [A 0.399% dilation](strain.json) leaves differences of 5.05 and 3.91 cm⁻¹. An actual measurement would require control of order, strain, environment and linewidth.

## Where GLN and VIF mattered

The [GLN character identities](SCIENCE.md) guide Fourier reconstruction, translation tests and mirror labels. **Sinan Gökmen’s formalization of the Valency Interaction Formula** motivated a second experiment and supplies imported theorems for [the sector proof](theory/Sheet.lean). At 1325 cm⁻¹ the total count remains 46 at both endpoints while the even and odd counts change from (22,24) to (23,23). Keeping only the total misses two forced contacts.

The initial 1351 cm⁻¹ prediction selected with an empirical potential **failed in PBE**. The later 1325 cm⁻¹ example was selected at 46 Ry and passed at 64 Ry. Its absolute threshold failed under dilation. [Referencing the natural line](EXPERIMENT.md) restored the counts there and failed on the coarse electronic mesh. Breaking either mass or force symmetry also invalidated the reduction. Rhizo must check each hypothesis before it uses this shortcut.

## Reuse the work

Run `python -B verify.py` after [installing the pinned dependencies](REPLAY.md). Read [sheets.extxyz](sheets.extxyz) with `ase.io.read("sheets.extxyz", index=":")`. The first eight frames use 2.504 Å, the next eight use 2.514 Å. Within each group, frames are ordered 507, 2034, 5100, 37230, 7573, 15026, 17767, 19909. Preserve the per-site `masses` field. Inferring masses from element symbols erases the experiment.

**Decision history** follows the actual sequence of internal design notes. These are git checkpoints, without external preregistration.

[Design](DESIGN.md) → [Primary selection](selection.json) → [Transfer tests](TRANSFER.md) → [Third-order ambiguity](INFORMATION.md) → [Primitive larger cells](LIFT.md) → [Higher cutoff and optical test](RESPONSE.md) → [Strain prediction](STRAIN.md)

The [TMS 2027 program](TMS.md) informed the 2D materials, algorithm verification and materials discovery questions. This is an exploratory research package with [source attributions and reuse terms](REPLAY.md). No conference submission, acceptance or experimental discovery is claimed.
