# Does a fourth element always make a lattice parameter harder to predict?

**FCC-ALLOY-01 · 29 December 2026 · Analysis plan frozen before new contrasts**

This is a precommitted analysis of **previously published** predictions. The
question and protocol came after the original campaigns. During discovery we
saw the literature values, the starting guesses, some individual Ni₃Al
predictions and earlier campaign summaries. Treat the replay as retrospective.
The independent configuration study at the end has not run.

## Scope and stopping rule

Use only the first-party files listed in `inputs.sha256` from
[Rhizo 6a77bb8](https://github.com/alexwelcing/lupine-rhizo/tree/6a77bb8d30d7bb72013cf95526544780df4a260d)
and the attributed table extracts below. Fail on a missing, duplicate, modified
or inconsistent cell. No fitting, model execution, new simulations, bulk
downloads or activity imports. Stop after these fixed panels and controls.
Report all directions even if they conflict. This is one chemically related
family. No inferential test across atoms, components, codes or checkpoints.

## Primary comparison

Use the four `per_model.properties.a0` entries per FCC random solid solution in
the Round 1 report. Use raw CHGNet, MACE-MP small, MACE-MP medium and MACE-MPA-0
medium, paired by archived model ID and package version. Never choose the best
checkpoint for a composition. Require one shared 108-site FCC protocol, seed
20260713, three conventional repeats per axis. Actual trained-weight digests
and training-set overlap are unknown. The MACE variants are related.

Test the nested path CoNi → CrCoNi → CrFeCoNi (archive names CoNi, CoCrNi,
CoCrFeNi). Include FeNi as the only other binary. It is a chemistry control at
fixed count, not a parent of CrCoNi. Use equal fractions in the Lupine inputs.
Match the nominal FCC formula labels in Table 2 of Shiihara et al. Keep the
VASP and OpenMX reference series separate. The references each average five
60-site special quasirandom structures (SQS). The source does not provide a
site-by-site match or explicit fractions in Table 2. Equal fractions on
the DFT side are an assumption. The comparison includes
sample and relaxation differences. It cannot isolate a species-count effect.

For each code separately, compute signed model minus reference and absolute
gaps in mÅ (1 mÅ = 0.001 Å), with no normalization or averaging over models.
A strict increase requires both consecutive absolute-gap changes to exceed
zero for the same checkpoint. A tie fails strict increase. A negative step
contradicts that finite ordering. Report the two changes, the endpoint
change, and the FeNi minus CoNi absolute-gap difference. Flag any change
of direction across codes. Check the reference-method offset and the
starting guess alone as diagnostics. The guess used reference knowledge
and is not an independent predictor.

For each DFT mean use a sensitivity radius of one reported SQS standard
deviation (square root of the tabulated variance) plus 0.0005 Å for rounding.
Propagate independent worst-case ranges through the absolute value and
subtraction. For point gap g and radius r, the range is [max(0,g−r),g+r].
For a step subtract the earlier upper from the later lower and vice versa.
A sign survives only if zero is excluded. These are stress tests, not
confidence intervals. They do not bound model-side sampling, magnetism,
bias in DFT or training overlap. Repeat the nested path separately against
Laplanche et al. FCC XRD, using ±0.06% scatter plus 0.0005 nm rounding.
No combined DFT/experiment score. A homepage claim of general monotonicity
is ruled out by design, even if all cells increase.

## Secondary controls

1. Compare pure FCC Ni and ordered L1₂ Ni₃Al in the four-site conventional
   cell, using only the July elastic baseline and Ding et al. Table 1 PBE
   rows. Report lattice gaps separately from each signed elastic residual
   (C11, C12, C44 in GPa). For the latter check B = (C11+2C12)/3. A difference
   over 1 GPa quarantines the elastic comparison from any headline. The Ni
   row appears inconsistent at inspection. Do not repair the table or append
   this pair to the random-alloy sequence.
2. Audit the nominal FCC occupations in the companion Round 1 fixture. Map
   perturbed sites to the nearest ideal grid under periodic boundaries and
   require a bijection, 12 first neighbors and 648 undirected bonds. Count
   distinct first-shell species-count vectors together with central species,
   plus the unlike-bond fraction. Compare to a finite, uniformly shuffled
   composition baseline. Report ideal mixing entropy −Σ x ln x in units of
   kB per site as a composition descriptor only. For an equal-size, fixed
   50:50 control compare ordered L1₀ CoNi layers with the CoNi occupation.
   This control is geometric only. No ordered CoNi model output is inferred.
   A later fixture does not prove which coordinates entered a prior job.
3. Keep published force benchmarks, raw energies, formation energies, shear
   moduli, experimental single crystals, relaxation trajectories and gates
   outside these calculations. Archive no new structures or model weights.

## Reference extracts and attribution

[references.json](references.json) transcribes selected numerical cells.
The calculations, unit conversions and visualizations are Lupine Science's
adaptations. The original authors have not evaluated the replay.

- © 2022 Y. Shiihara, Y. Itai, I. Lobzenko and T. Tsuru.
  [Atomic Stress State Inside fcc and bcc Random Alloys](https://doi.org/10.3389/fmats.2022.895626),
  Frontiers in Materials 9, 895626, Table 2, means in Å and variances in Å².
  [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
- © 2018 G. Laplanche, P. Gadaud, C. Bärsch, K. Demtröder, C. Reinhart,
  J. Schreuer and E. P. George.
  [Elastic moduli and thermal expansion coefficients of medium-entropy subsystems of the CrMnFeCoNi high-entropy alloy](https://doi.org/10.1016/j.jallcom.2018.02.251),
  Journal of Alloys and Compounds 746, 244–255, Tables 1–2. XRD in nm.
  [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
  Nominal compositions only. CrFeCoNi contains 1.04 at.% Mn and CrCoNi
  includes 0.95 at.% Fe. Room-temperature samples differ from static models.
- © 2023 Z. Ding, W. Long, Y. Jiu, T. Yang, S. Zhong, J. Yang, W. Fu and J. Qiao.
  [Using First-Principles Calculations to Investigate the Interfacial Properties of Ni(100)/Ni₃Al(100) Eutectic Structures](https://doi.org/10.3390/cryst13020199),
  Crystals 13, 199, Table 1, bulk PBE rows only.
  [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
- Lupine Science, [first-party data](../../LICENSE-DATA.md) and
  [content](../../LICENSE-CONTENT.md) under CC BY 4.0. Code under [MIT](../../LICENSE).
  Existing source files remain in their original locations. Referenced
  external models, software and data retain their own terms.

## Next study, conditional and unrun

Before any further simulation, freeze family and geometry IDs, checkpoint
digests, split/overlap audit, fixed-composition order controls, reference
settings, grouped uncertainty, acceptance thresholds and compute budget.
A stronger study needs per-configuration force residuals at identical
positions plus independent families. The present replay cannot test that claim.
