# Reconstructing one thermoreflectance transient

[Source and replay](README.md) · [Three-layer solver](heat.py) · [Signal coordinates](traces/ttr.csv) · [Numerical results](report.json)

At room temperature [Yuan et al.](https://doi.org/10.1038/s42005-019-0145-5) show one experimental transient for the ¹⁰B-rich crystal. We recovered the **black data curve** of Fig. 2b directly from the article. We fit this curve without using the red fitted curve as data. The published estimates were already known when we chose the reconstruction, so this is exploratory.

| Quantity | Published Fig. 2b | Refit | Difference |
|---|---:|---:|---:|
| In-plane $k_r$, W m⁻¹ K⁻¹ | 585 ± 80 | 564.17 | −3.6% |
| Through-plane $k_z$, W m⁻¹ K⁻¹ | 3.5 ± 0.8 | 3.869 | +10.5% |
| Effective thermal boundary resistance R, m² K GW⁻¹ | 33 ± 17 | 22.29 | −32.5% |

All three point estimates fall inside the authors’ quoted intervals **under the baseline assumptions**. The inverse problem is sensitive to the assumed pulse and transducer properties.

## Physics and numerical implementation

Use the anisotropic heat equation with cylindrical symmetry, cross-plane coordinate z, radius r and volumetric heat capacity C. With initially uniform temperature, the Laplace variable s and radial Hankel wavenumber β reduce each layer to a second-order equation with decay parameter

$$
\gamma=\sqrt{\frac{Cs+k_r\beta^2}{k_z}},\qquad Z_0=1/(k_z\gamma).
$$

For the hBN layer of thickness h with an insulated back face, the temperature per applied heat flux in transform space is $Z=Z_0\coth(\gamma h)$. Adding the Ti then Au layers from bottom to top gives the recurrence, evaluated with each new layer’s own $Z_0$, thickness and decay parameter,

$$
Z_{\rm top}=\frac{Z+Z_0\tanh(\gamma h)}
{1+(Z/Z_0)\tanh(\gamma h)} .
$$

The pump has intensity proportional to $\exp(-2r^2/w^2)$ with radius w. On the axis, the inverse radial transform has weight $\exp(-x)dx$ for $x=\beta^2w^2/8$, apart from an overall factor that cancels in normalization. We use 22 Gauss–Laguerre nodes and a 14-point fixed Talbot contour for the inverse Laplace transform. The 128-point impulse grid is logarithmic in time. Cubic spline interpolation of the log response and 40-point Gauss–Legendre integration convolve this kernel with a Gaussian pulse. The square root of the lag is the integration variable to remove the short-time singularity.

For a semi-infinite substrate alone the normalized spatial integral of the impulse response, before pulse convolution, is

$$
G(t)=\frac{1}{\sqrt{\pi t k_z C}\,[1+8k_r t/(C w^2)]}.
$$

The [test suite](test_yuan.py) checks this limit between 0.1 ns and 2.8 µs. Maximum relative error is below $3\times10^{-6}$ at baseline resolution and $10^{-9}$ at higher resolution. In the three-layer problem, increasing the contour, radial, temporal and convolution resolutions to 19, 42, 220 and 62 changes the normalized signal at the refit by less than $6\times10^{-7}$. These tests quantify numerical error separately from physical assumptions.

## Inputs and ambiguities

* From Methods, Fig. 2 and [Supplementary Notes 2–3](https://static-content.springer.com/esm/art%3A10.1038%2Fs42005-019-0145-5/MediaObjects/42005_2019_145_MOESM1_ESM.pdf), use a 50 nm Au film with density 19,300 kg m⁻³, a 10 nm Ti interlayer, hBN thickness 15 µm, an insulating backing, a 41 µm pump radius, a 10 ns pulse and a central probe. Following the authors, fit an effective layer resistance by setting the Ti conductivity to its thickness divided by R.
* We use the illustrative hBN specific heat 740 J kg⁻¹ K⁻¹ of Fig. 2d and assume density 2200 kg m⁻³. For the thin metal films we approximate Au conductivity as 318 W m⁻¹ K⁻¹ and specific heat as 129 J kg⁻¹ K⁻¹, and Ti density and specific heat as 4500 kg m⁻³ and 523 J kg⁻¹ K⁻¹. We do not have the authors’ exact temperature-dependent property tables. The Au conductivity is a bulk-like approximation, so we also test 160 W m⁻¹ K⁻¹.
* We idealize the probe as on-axis, approximate the pulse as a Gaussian with 10 ns FWHM centered at 15 ns and treat it as an isolated shot. This center is consistent with a transient peaking near 20 ns. The experimental time origin and exact pump shape are unavailable. We omit detector filtering, finite optical absorption depth, finite lateral extent and repeated-pulse heating. These assumptions prevent an exact duplication of the original analysis.

## What changes the answer?

[digitize.py](digitize.py) calibrates both axes by fitting the logarithm of the tick values against their PDF coordinates. Of 272 retained vertices from about 20 to 2798 ns, the first fixes the normalization time and the remaining 271 enter unweighted least squares in linear signal. The solver starts from the representative conditions in Fig. 2d, $k_r=400$, $k_z=4$ and $R=50$. The fitted normalized RMS residual is 0.00224. Applying the published parameters in our forward model yields 0.00399. These residuals describe this particular reconstruction. No comparison of original solver accuracy follows.

| Change from baseline | $k_r$ | $k_z$ | R | Fit RMS |
|---|---:|---:|---:|---:|
| Pulse center 14 ns | 553.4 | 3.12 | 33.7 | 0.00219 |
| Pulse center 16 ns | 572.3 | 7.28 | 8.1 | 0.00228 |
| Spot radius −5% | 508.4 | 3.87 | 22.2 | 0.00223 |
| Spot radius +5% | 622.8 | 3.87 | 22.4 | 0.00224 |
| hBN density 2100 kg m⁻³ | 538.5 | 4.05 | 22.3 | 0.00224 |
| Au conductivity 160 W m⁻¹ K⁻¹ | 568.2 | 3.83 | 23.0 | 0.00226 |
| Fit through 1 µs | 572.2 | 3.90 | 21.8 | 0.00237 |

With only the first microsecond used for fitting, the subsequent signal has RMS error 0.00217. These points are from the same experiment. Changing one fitted parameter while holding all others and the apparatus fixed until the sum of squared residuals rises by 5% gives intervals [546.0, 582.9], [3.79, 3.95] and [21.46, 23.15]. **Those intervals do not reproduce the much wider published bars.** Correlations and changes to instrument inputs matter more than these individual intervals suggest. For the sensitivity comparison we apply Eq. 9 as a log difference of normalized signals for ±10% changes about the Fig. 2d conditions. We compare magnitudes because signs depend on the parameter and normalization.

## An exact ambiguity in the inverse problem

For any $\lambda>0$, the transformation

$$
(C,k_r,k_z,h)\longmapsto
(\lambda C,\lambda k_r,k_z/\lambda,h/\lambda)
$$

multiplies γ by λ while leaving $k_z\gamma$ and $\gamma h$ unchanged. Consequently the full complex impedance, overlying layers, pulse convolution and predicted transient are identical. A single transient cannot separate all four parameters. The fitted quantities are conditional on the external density, heat capacity and thickness inputs. The source study fixes these inputs.

For a numerical check, `invariance()` uses λ = 1.1 at the reported conductivity values. It changes the hBN thickness from 15 to 13.64 µm. The maximum normalized signal discrepancy is below $10^{-12}$. Holding C and h fixed while changing only the two conductivities gives 0.01145. Holding h alone fixed is also nearly indistinguishable on the short measurement interval because the thermal penetration length is small relative to the flake thickness. This is a property of the heat model. It neither establishes uncertainty in the authors’ independent inputs nor requires the spectral crossing theorem.
