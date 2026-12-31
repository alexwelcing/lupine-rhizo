# Vacancy hop comparison

Before running the new simulations, we chose fcc Cu with the Mishin 2001 model as the primary example and fcc Al and Ni with the 1999 models as transfer checks. We know their nominal lattice constants and selected literature values. This planning record is internal and retrospective with respect to the literature. It is not a registered blind prediction.

1. Reproduce NIST's fixed-box monovacancy formation energy using a 12×12×12 conventional cell. Also compare the migration energy with the values from the potential papers. Track the finite-cell trend. Use the distributed tables without fitting.
2. For each material use a 4×4×4 cell for the detailed comparison. Include Cu at 5 and 6 cells per edge to assess size dependence. Relax the vacancy and the midpoint of a nearest-neighbor hop. Verify the first-order saddle from its full Hessian and check both downhill branches. Reject a wrong mode count, failed structural match or broken symmetry. A successful local check does not imply a unique lowest path.
3. At each minimum and saddle use 0.001 Å centered Cartesian differences. Compare a full stencil with point-group orbits of signed Cartesian probes. Include Phonopy with symmetry and diagonal displacements as a stronger force-count baseline. Repeat Cu at 0.0005 and 0.002 Å at n=4. Count force evaluations explicitly.
4. Compute the harmonic Vineyard prefactor. Compare an all-mode dense solve, a dense determinant route, and a real character decomposition under the three commuting reflections. Cross-check rates, mode counts and spectra. Report setup as well as application, including a complete Hessian-to-prefactor comparison with one thread. Retain cases where a conventional method wins.
5. These are fixed-cell, classical embedded-atom calculations. They cannot validate changes to the potential, experimental diffusivity, electronic energies, or a speedup over the original authors' software.

## Amendments from setup

An exploratory unconstrained minimization sometimes ran downhill from the saddle (Cu and Ni at n=12). We now explicitly impose the ideal symmetry on the optimizer gradient and project the final coordinates. Check the resulting raw force and release symmetry on the downhill tests. After seeing preliminary energies at n=4,5,6 and formation at n=12 we located the independent Cu reference of Ball et al. (2018). Add their 8×8×8 cell at the reported box size. Keep the smaller cells. The n=12 case is for size convergence and NIST formation only, without a full curvature or connectivity claim.

## Additional prospective test of simultaneous displacements

After measuring separate Cartesian probe counts and inspecting Phonopy counts, we propose to evaluate two disjoint probe responses per force call when possible. Use disjoint balls of radius twice the force cutoff plus a displacement margin and the periodic half-box translation to look for partners among symmetry-equivalent images. Keep every unpaired probe. Prior to running this intervention we fixed the primary comparison to the Cu 8³ minimum and saddle, 0.001 Å, against identical uncombined probes. Measure actual force calls including the common reference, compare recovered full force vectors within 1e−8 eV/Å and check for overlap. Try both Cartesian and Phonopy diagonal-auto seeds. The 4³ to 6³ cells serve as a geometric negative control. This reduction exploits finite-range EAM locality. It has no presumption of applicability to long-range forces.

## Follow-up transfer check

After the Cu8 result, test exactly the same scheduler on the 8³ Al and Ni structures. Keep the displacement size, symmetry rules, strict support criterion with the published element-specific cutoff, and all unpaired calls. The ideal geometry suggests that some partners should fit in these cells. Require agreement with separate evaluations to 1e−8 eV/Å per component. Use the same Phonopy directions only after rechecking site order, symmetry, directional span and count. This follow-up tests the force algorithm, without adding a rate claim for these two sizes.
