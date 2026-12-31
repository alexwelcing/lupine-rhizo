"""Axisymmetric layered diffusive model of Yuan et al. Fig. 2b. Inputs in SI unless named."""

import numpy as np
from scipy.interpolate import CubicSpline
from scipy.optimize import brentq, least_squares
from scipy.special import roots_laguerre, roots_legendre


def require(ok, message):
    if not ok:
        raise ValueError(message)


def hankel_laplace(t, radius, nlap, nhankel):
    """Separable Gauss-Laguerre nodes and fixed Talbot contour for t in s."""
    x, weight = roots_laguerre(nhankel)
    phi = np.arange(1, nlap) * np.pi / nlap
    cot = 1 / np.tan(phi)
    m = 2 * nlap / 5
    z = m * np.r_[1, phi * (cot + 1j)]
    derivative = np.r_[0.5, 1 + 1j * (phi * (1 + cot**2) - cot)]
    wt = 0.4 * derivative * np.exp(z)
    s = z[None, :, None] / t[:, None, None]
    fac = weight[None, None, :] * wt[None, :, None] / t[:, None, None]
    beta2 = 8 * x / radius**2
    return s, fac, beta2


def layer(s, beta2, kz, kr, h, cv):
    gamma = np.sqrt((s * cv + kr * beta2) / kz)
    return np.tanh(gamma * h), 1 / (kz * gamma)


def model(
    ns,
    center=15.0,
    spot=41.0,
    rho=2200.0,
    thickness=15.0,
    au_k=318.0,
    resolution=(14, 22, 128, 40),
):
    """Pulse response at the pump axis with no pulse pileup. Time in ns, spot in µm."""
    ns = np.asarray(ns, dtype=float)
    require(
        np.all(np.isfinite(ns)) and ns.min() >= 10 and np.all(np.diff(ns) > 0),
        "invalid time",
    )
    nlap, nhankel, nstep, ng = resolution
    ts = np.geomspace(0.0001, ns.max() + 1, nstep)
    s, fac, beta2 = hankel_laplace(ts * 1e-9, spot * 1e-6, nlap, nhankel)
    gold = layer(s, beta2, au_k, au_k, 50e-9, 19300 * 129.0)
    # Gaussian pump with 10 ns FWHM. Change variable to sqrt(time since heating)
    # so the short-time half-space singularity has finite weight.
    sigma = 10 / np.sqrt(8 * np.log(2))
    x, w = roots_legendre(ng)
    a = np.sqrt(np.maximum(ns[:, None] - center - 7 * sigma, 0))
    b = np.sqrt(ns[:, None])
    u = ((a + b) + (b - a) * x) / 2
    pulse = u * (b - a) * w * np.exp(-0.5 * ((ns[:, None] - u**2 - center) / sigma) ** 2)
    log_lag = np.log(u**2)
    log_ts = np.log(ts)

    def response(params):
        kr, kz, rb = params
        require(min(kr, kz, rb) > 0, "positive transport parameters required")
        arg, scale = layer(s, beta2, kz, kr, thickness * 1e-6, rho * 740.0)
        z = scale / arg  # an insulating back plane
        ti_k = 10.0 / rb  # 10 nm / (rb m² K GW⁻¹)
        titanium = layer(s, beta2, ti_k, ti_k, 10e-9, 4500 * 523.0)
        for h, k in [titanium, gold]:
            z = (z + k * h) / (1 + z * h / k)
        g = np.real((fac * z).sum((1, 2)))
        require(np.isfinite(g).all() and g.min() > 0, "invalid thermal kernel")
        interp = CubicSpline(log_ts, np.log(g))
        thermal = (np.exp(interp(log_lag)) * pulse).sum(1)
        return thermal / thermal[0]

    return response


def rms(x):
    return float(np.sqrt(np.mean(x * x)))


def fit(times, obs, diagnostics=False, cutoff=np.inf, **kwargs):
    times = np.asarray(times)
    obs = np.asarray(obs)
    require(
        len(obs) == len(times) and np.all(np.isfinite(obs)) and np.all(obs > 0),
        "invalid signal",
    )
    fn = model(times, **kwargs)
    use = (times > 25) & (times <= cutoff)
    require(use.sum() > 10, "too few points")

    def residual(x):
        return (fn(x) - obs)[use]

    start = np.array(
        [400.0, 4.0, 50.0]
    )  # Fig. 2d example conditions, distinct from the Fig. 2b fit
    result = least_squares(
        residual,
        start,
        bounds=([10, 0.1, 0.01], [1500, 40, 300]),
        x_scale="jac",
        diff_step=1.0e-5,
        gtol=1e-11,
    )
    require(result.success and not result.active_mask.any(), "failed or bounded fit")
    out = {
        "kr_W_mK": result.x[0],
        "kz_W_mK": result.x[1],
        "R_m2K_GW": result.x[2],
        "fit_rms": rms(result.fun),
        "fitted_points": int(use.sum()),
    }
    if not np.isinf(cutoff):
        out["late_rms"] = rms((fn(result.x) - obs)[times > cutoff])
    if diagnostics:
        ref = np.array([585.0, 3.5, 33.0])
        out["rms_at_article_params"] = rms(residual(ref))
        out["log_jacobian_singular_values"] = np.linalg.svd(
            result.jac * result.x, compute_uv=False
        ).tolist()
        out["refined_grid_max_signal_difference"] = float(
            abs(model(times, resolution=(19, 42, 220, 62))(result.x) - fn(result.x)).max()
        )
        out["five_percent_sse_intervals"] = []
        for j in range(3):

            def score(factor, j=j):
                x = result.x.copy()
                x[j] *= factor
                r = residual(x)
                return (r @ r) / (result.fun @ result.fun) - 1.05

            low = brentq(score, 0.1, 1, xtol=1.0e-5)
            high = brentq(score, 1, 5, xtol=1.0e-5)
            out["five_percent_sse_intervals"].append([low * result.x[j], high * result.x[j]])
    return out


def sensitivity():
    ns = np.geomspace(20, 2800, 400)
    f = model(ns)
    y = np.array([400.0, 4.0, 50.0])
    columns = []
    for i in range(3):
        lo = y.copy()
        hi = y.copy()
        lo[i] *= 0.9
        hi[i] *= 1.1
        columns.append(np.log(f(hi) / f(lo)) / np.log(1.1 / 0.9))
    values = np.array(columns).T
    return ns, values


def first_sustained(ns, values):
    magnitude = abs(values)
    lost = np.where(magnitude[:, 0] <= magnitude[:, 1:].max(axis=1))[0]
    require(len(lost) and lost[-1] < len(ns) - 1, "no sustained radial dominance")
    return float(ns[lost[-1] + 1])


def invariance():
    """Exact nuisance symmetry of a finite insulating-backed layer and its breakdown."""
    ns = np.geomspace(20, 2800, 80)
    z = np.array([585.0, 3.5, 33.0])
    lam = 1.1
    x = z * np.array([lam, 1 / lam, 1.0])
    require(13 < 15 / lam < 17, "outside nominal thickness range")
    original = model(ns)(z)
    transformed = model(ns, rho=2200 * lam, thickness=15 / lam)(x)
    partial = model(ns, rho=2200 * lam)(x)
    control = model(ns)(x)
    exact_delta = abs(original - transformed).max()
    control_delta = abs(original - control).max()
    require(exact_delta < 1.0e-9 and control_delta > 1.0e-4, "invariance and control")
    return {
        "factor": lam,
        "max_delta_compensated": float(exact_delta),
        "max_delta_fixed_thickness": float(abs(original - partial).max()),
        "max_delta_conductivity_only": float(control_delta),
    }
