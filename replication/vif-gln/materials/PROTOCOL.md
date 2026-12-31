# Decision and controls

This is a retrospective investigation. The two source files on the Z1 panel predate it. We use them only for an audit, with no tuning, fitting, changes to the campaign or comparisons on the disjoint replication panel.

The pilot showed that path 0 has a large protocol discrepancy, and that the isolated Li0–F35 contact at its initial-path and relaxed saddle geometries reverses order between a molecular Müller estimate and full configuration interaction in STO-3G. The following controls are fixed before their calculations. They are sensitivity checks on one selected path.

1. Recompute the comparison for **all 23 active paths**, including missing guidance. Keep the campaign’s 40 meV threshold. Compare the initial and relaxed images at each reference saddle and both endpoints with periodic, species-resolved Fourier components. Retain direct Cartesian and nearest-neighbor checks. Relaxed coordinates are privileged information. No use as a prospective classifier.
2. On the Ag–F–Li example, calculate periodic single points on the initial and relaxed geometries at indices 0, 3 and 6 using GFN1-xTB and GFN2-xTB. Compare 3 minus 0 and 3 minus 6 separately. Test numerical tightening. All sites remain fixed. Neither model identifies a DFT contribution.
3. Use isolated, neutral LiF at the two shortest frozen saddle Li–F contacts of moving Li0 (indices 35 and 79), tracking each fluorine through relaxation. Use the same contacts at their respective near endpoints (0 and 6). Use Li0–Li1 and Li0–Li26 as separate isolated doubly charged pairs at image 3. No periodic embedding or energy additivity is assumed. Evaluate the Müller minimum by the spatial partner bound and a feasible density in the same orbital basis. Use a numerical interval only if its gap is under 1 meV per geometry. Check against converged full CI in STO-3G. Repeat Li0–F35 at the saddle in STO-6G and 6-31G. Use CCSD(T) in place of full CI for 6-31G and as a larger-basis check in cc-pVDZ. These latter energies are approximate. Track any change of sign with basis. The two contacts share a cell and are correlated.
4. Separate agreement about the geometries, the energy order and the tolerance. The sign of a difference is unresolved if its interval contains zero. Compare differences in eV, with the nuclear term retained. No inference about a periodic barrier from an isolated contact.

The field solver, campaign and code revisions are listed with the results. This note records the order of the work. It has no external registration or blind holdout.

### Exploratory triage

After seeing the path 0 forces and before scoring this extension, add an **input-only** comparison on the same 23 paths. Test whether the tightest approach to another Li, the tightest approach to any host, or the peak Gaussian Li density at the moving ion identifies large discrepancies. Use the entire supplied initial sequence without the reference saddle index. Use a 0.7 Å standard deviation and a 6 Å⁻¹ reciprocal cutoff. Compare the top five flags with the five largest absolute discrepancies, also showing the ranks after dropping paths 0 and 14. These two paths already stood out in the old campaign. This is exploratory and uses the same data that motivated the question.

### Post hoc intervention

At the reference peak index on path 0, the four preselected neighbors also carry the four largest initial GFN1 force norms. Test the effect of transferring their archived coordinates in a full factorial comparison. The three groups are the mobile Li, these four neighbors and the other 106 atoms. Use GFN1 accuracy 0.1. Additionally transfer the two Li neighbors alone and the two F neighbors alone against the frozen background. All hybrid images are artificial fixed configurations. A mixed difference tests coupling, without an additive interpretation of the energies.

### Shortlist challenge

The bottom five archived profiles exchange exactly one candidate. Path 26 enters under the VASP protocol and path 16 under GPAW. Both have complete guidance and recover the sparse comparison, and neither is in the top five Li crowding flags. After identifying this miss, run periodic GFN1 at accuracy 0.1 on all ten initial frames and the six available relaxed frames. Preserve failures. Compare ranges over the same selected indices 0, 2 and 4 separately from the full five-image initial ranges. Use the same spin convention as for path 0. These transition-metal cells have uncertain electronic structure and this model cannot arbitrate the two DFT calculations.

At first glance the full initial and three-image relaxed results had opposite order. Checking the three-image initial range immediately exposed the sampling confound. At fixed geometry, subsetting alone changes the ranking. Repeat the same 16 points at 0.01 and enumerate all common subsets retaining both endpoints. This tests sensitivity in GFN1 only.

### Completing the image grid

The primary Rhizo snapshot stores only selected relaxed coordinates. To separate image sampling from geometry, recover the remaining coordinates of paths 0, 16 and 26 from the original LiTraj archive by its pinned SHA-256 digest. Match every initial image, every relaxed energy and every overlapping relaxed structure before using the additional images. Calculate all missing GFN1 points at accuracy 0.1. Include 0.01 on paths 16 and 26. Never combine the energy column of an initial file with the DFT energies of relaxed images.
