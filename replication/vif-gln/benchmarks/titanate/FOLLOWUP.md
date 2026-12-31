# Equal image budget follow-up

After examining the full profiles and finding differences between component and stored endpoints, test a separate idea. The known hop segmentation might allocate a fixed number of probes better than a grid over the whole route. The data are already visible, so the result will be exploratory. Record the following rules before computing the equal-budget outcomes.

* For Li4+x and Li5+x use component counts from the supplementary methods. Keep each segment's endpoints and its central index. Count each shared endpoint once. Li7−x has a single unsegmented calculation and serves as an identity control.
* At the same budget compare uniform index spacing over the whole profile, rounding to the nearest image with exact half-indices rounded upward. Include both route endpoints. Use the same target for both methods.
* Compare the shortfall in sampled max-minus-min on the complete component-joined profiles and on the deposited stitched tables separately. As a second diagnostic, linearly interpolate the selected energies against the tabulated path distance and calculate mean absolute error over omitted images only. Both diagnostics are in meV.
* A separate lower-budget sensitivity uses one interior sample per hop plus the two route endpoints. It tests whether keeping the intermediate boundaries matters. Compare to the same count of uniform samples. Report all ties, gains and losses. Do not tune locations or extrapolate a computational speedup.
