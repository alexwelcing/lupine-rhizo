# What the 2027 TMS program suggests testing in hBN

The [TMS Annual Meeting & Exhibition](https://www.tms.org/TMS2027) is scheduled for March 14–18, 2027 in Orlando, Florida. On December 31, 2026 the [technical program](https://www.tms.org/TMS2027/TMS2027/Programming/TMS2027_Technical_Program.aspx) listed the three symposia below. The program indicated that ordinary abstract submissions had closed for these symposia. The later student poster deadline applied to a separate competition. These are research connections. No presentation, acceptance or endorsement by TMS is implied.

**Central question.** Two sheets have identical boron isotope fractions. Does the spatial arrangement alone change which vibrations must exchange order, and can a fast calculation tell when it has lost the symmetry needed to answer that question?

## 1. Which physical change explains a spectral shift?

[2D Materials – Preparation, Properties, Modeling & Applications](https://www.tms.org/tms2027/downloads/flyers/TMS2027-CFA-Flyer-034.pdf) explicitly includes hexagonal boron nitride, optical and thermal properties, and modeling. Two listed abstracts give useful controls.

- [Radiative Color Centers in h-BN via Controlled Electron-Beam Irradiation](https://www.programmaster.org/PM/PM.nsf/ApprovedAbstracts/34E37DA33906E2E185258E2700515E47?OpenDocument) reports a pristine Raman line near 1,367 cm⁻¹ and broadening after irradiation. An isotope-only harmonic calculation cannot assign that broadening to a particular cause. Perturb one bond stiffness at fixed masses as a separate control for broken force symmetry. A real defect would require independently determined force constants.
- [A first-principles study of configurational disorder in MXenes](https://www.programmaster.org/PM/PM.nsf/ApprovedAbstracts/CFAD87F1796CB2F085258E2900629489?OpenDocument) considers both mass and force-constant variation. Isotope order in hBN isolates a simpler question. Keep the force matrix and composition fixed, compare arrangements, and record both the frequencies and the symmetry labels. Frequency splittings alone cannot establish a conductivity change.

## 2. When does a shortcut give the wrong answer?

[Algorithms Development in Materials Science and Engineering](https://www.tms.org/tms2027/downloads/flyers/TMS2027-CFA-Flyer-023.pdf) invites reduced models, simulation acceleration and verification benchmarks. A [fixed-composition zirconia study](https://www.programmaster.org/PM/PM.nsf/ApprovedAbstracts/D41FF967BF657EEB85258E350031897B?OpenDocument) compares search with exact enumeration. For hBN, enumerate a small isotope cell exhaustively and check orbit multiplicities against the binomial count. Use the same observable in the full and reduced calculations. Count false assurances, refusals and missed cases separately. Equal total counts can conceal opposite changes in two symmetry sectors. A failed mass or force symmetry check requires a coupled calculation.

## 3. Does the result survive the choice of cell?

[Computational Discovery and Design of Materials](https://www.tms.org/tms2027/downloads/flyers/TMS2027-CFA-Flyer-029.pdf) emphasizes atomistic mechanisms and comparison to experiments. A [study of ordering in high-entropy MXenes](https://www.programmaster.org/PM/PM.nsf/ApprovedAbstracts/380BE0F31712197585258E260071CE1D?OpenDocument) asks how cell size affects conclusions. Repeat a candidate isotope motif in a larger periodic cell. Project onto the original translation character so that newly folded modes cannot masquerade as a new gap. Separately test genuinely different motifs at the same enrichment and repeat with independent force constants. A mode frequency near a measured peak requires a Raman activity check before assigning it to the line.

The preceding tests are proposed by Rhizo. Conference abstracts motivate these questions. The experimental comparisons use [Cai et al.](https://doi.org/10.1103/PhysRevLett.125.085902) and [Yuan et al.](https://doi.org/10.1038/s42005-019-0145-5), with different sample thicknesses and measurement methods.

## A separate forum for validation

The [9th World Congress on Integrated Computational Materials Engineering](https://www.tms.org/SpecialtyCongress2027/SpecialtyCongress2027/ICME2027/default.aspx) is scheduled for June 13–17, 2027 in Chicago. Its [technical program](https://www.tms.org/SpecialtyCongress2027/SpecialtyCongress2027/Programming/Technical-Program.aspx) includes *Experimental Validation and ICME Integration*. Its extended abstract deadline was December 15, 2026. A useful replication challenge for this audience is to freeze a prediction from one isotope series and test it on the other while reporting sensitivity to layer count and strain.
