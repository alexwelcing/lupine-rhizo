# What the benzidine benchmark can test

Molecule **4** in [Venkataraman et al., *Nature* 442, 904–907 (2006)](https://doi.org/10.1038/nature05037) is 4,4′-diaminobiphenyl (benzidine, C₁₂H₁₂N₂). The Columbia team measured conductance through gold junctions and calculated how the rings twist. The isolated molecule gives Rhizo a test of the latter calculation. [OpenAlex W2023150460](https://openalex.org/W2023150460) provides the citation record.

## Which numbers go together?

| Quantity | Reported result for molecule 4 | Source and conditions |
|---|---|---|
| Static inter-ring angle | **34°** free, **29°** with one Au atom per amine | [Supplement p. 5](https://www.columbia.edu/~lv2117/SIs/VenkataramanNature2006SI.pdf#page=5). Relaxed PBE, `6-31G**` on light atoms and `LACVP**` on Au, no solvent. The 39° comparison is unsubstituted biphenyl. |
| Free torsional barriers | **1.6 kcal/mol** at 0° and **2.6 kcal/mol** at 90°, relative to the minimum | [Supplement p. 6, Fig. S3B](https://www.columbia.edu/~lv2117/SIs/VenkataramanNature2006SI.pdf#page=6). Separate PBE/`6-311G**` calculation, including its own minimum. The plotted curve uses two cubic interpolants. |
| Room-temperature averaging | Mean angle ≈1.5° above the minimum. The static angle giving the average conductance is ≈2.5° above the minimum. | [Supplement p. 6](https://www.columbia.edu/~lv2117/SIs/VenkataramanNature2006SI.pdf#page=6). One-coordinate Boltzmann average with a cos² weighting for transmission. Averaging the angle and averaging cos² of the angle differ. |
| Gold-junction conductance | **1.16 × 10⁻³ G₀** measured histogram peak, **1.6 × 10⁻³ G₀** estimated | [Table 1, row 4](https://arxiv.org/pdf/cond-mat/0607836#page=10). The authors [normalized squared couplings](https://www.columbia.edu/~lv2117/SIs/VenkataramanNature2006SI.pdf#page=6) to measured 1,4-diaminobenzene conductance. |

**Terminal orientation matters.** [Figure 3B](https://arxiv.org/pdf/cond-mat/0607836#page=15) draws each terminal plane through the Au contact, N and the attached ring carbon. The [discussion of the three rotations](https://arxiv.org/pdf/cond-mat/0607836#page=5) assigns about 90° to each amine–ring angle. For a free molecule, let both amines relax. Imposing H–N–C–C = 90° would use a different coordinate.

Compare barriers to the minimum from the same method and basis. A torsion scan alone cannot establish a first-order saddle. Check the full gradient, the number and character of unstable modes, and the minima reached downhill. Keep solver agreement separate from agreement with the paper.

## Independent checks on the same compound

* **Packing.** Forms I, III and IV each contain a planar molecule on an inversion center alongside nonplanar molecules. This offers a direct test of how packing changes torsion. [Rafilovich and Bernstein, *JACS* (2006)](https://doi.org/10.1021/ja063224b)
* **Transport.** A second group found a peak near 1.2 × 10⁻³ G₀ for the two-ring compound. This corroborates the conductance scale only. [Kim and Kim, *Journal of Sensors* (2015), Fig. 3b](https://doi.org/10.1155/2015/353095)
