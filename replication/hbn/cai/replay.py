"""Numerical audit of Q. Cai et al., PRL 125, 085902 (2020), Figures 2 and S4–S7."""

import json
from math import log, pi, sqrt
from pathlib import Path

import numpy as np
from scipy.integrate import quad
from scipy.special import expi

HERE = Path(__file__).resolve().parent
# Published markers and text are distinct observations. Units cm^-1, cm^-1/K,
# W/(m K) respectively. Keys "10", "nat", "11" refer to boron.
G_BULK = {"10": [1392, 5.9], "nat": [1366.9, 9.4], "11": [1358, 5.6]}
CHI = {"10": [-0.0223, 0.0018], "11": [-0.0220, 0.0022]}
KAPPA = {
    "1L10": [958, 355],
    "1L11": [1009, 313],
    "2L10": [880, 174],
    "3L10": [833, 209],
    "2L11": [930, 204],
    "3L11": [902, 193],
}
# SI Fig. S4. Powers in mW, top to bottom, all 17 traces per isotope.
POWERS = {
    "10": [9.1, 8.8, 8.5, 8.2, 7.9, 7.6, 7.2, 6.9, 6.6, 6.3, 6.0, 5.7, 5.4, 5.1, 4.8, 4.5, 4.2],
    "11": [10.8, 10.4, 10.1, 9.7, 9.3, 9.0, 8.6, 8.2, 7.9, 7.5, 7.1, 6.8, 6.4, 6.0, 5.7, 5.3, 4.9],
}
RADIUS_UM = 1.9
BEAM_UM = 0.32


def require(test, message):
    if not test:
        raise ValueError(message)


def array(data, shape):
    a = np.asarray(data, float)
    require(a.shape == shape and np.isfinite(a).all(), "check plotting data")
    return a


def fit_slope(x, y, scale):
    """OLS slope, residual RMS and worst shift for ±1 pixel per vertical value."""
    x = np.array(x)
    dx = x - x.mean()
    w = dx / (dx @ dx)
    slope = w @ y
    rmse = np.sqrt(np.mean((y - y.mean() - slope * dx) ** 2))
    return {"slope": slope, "rms": rmse, "one_pixel_bound": scale * abs(w).sum()}


def raman(obs):
    scale = 70 / (648 - 117.5)
    result = {}
    for name, (center, width) in G_BULK.items():
        a = array(obs["fig2a_center_width_px"][name], (4, 2))
        position = 1340 + (a[:, 0] - 117.5) * scale
        fwhm = a[:, 1] * scale
        require(
            np.all((position > 1340) & (position < 1410)) and np.all(fwhm > 0),
            "invalid Raman trace",
        )
        result[name] = {
            "center_cm": position.tolist(),
            "FWHM_cm": fwhm.tolist(),
            "bulk_reference_cm": [center, width],
            "bulk_center_error_cm": position[0] - center,
            "bulk_width_error_cm": fwhm[0] - width,
            "one_minus_bulk_cm": position[-1] - position[0],
        }
    return result


def radial_factor(beam=BEAM_UM):
    """SI section 7. Average the radial solution against the probe intensity."""
    limit = (RADIUS_UM / beam) ** 2

    def integrand(v):
        # v=(r/beam)^2. 2 pi k t [T(r)-Ta] / Q times intensity.
        return 0.5 * (log(limit / v) + expi(-v) - expi(-limit)) * np.exp(-v)

    val, err = quad(integrand, 0, limit, epsabs=1e-11, epsrel=1e-11)
    require(err < 1e-9, "unresolved quadrature")
    a = val / (-np.expm1(-limit))
    # Independent integration in exchanged order, integrating the probe
    # from the center out to each shell in the radial heat-flow integral.
    b = quad(lambda v: np.expm1(-v) ** 2 / (2 * v), 0, limit)[0] / (-np.expm1(-limit))
    require(abs(a - b) < 1e-10, "radial integrals disagree")
    return a


def optics(obs):
    widths = array(obs["s5d_widths_px"], (2,)) * 8 / (825.5 - 657)
    bars = array(obs["s6c_limits_px"], (3, 2))
    scale = 1.2 / (211 - 22)
    fraction = (211 - bars.mean(1)) * scale
    half = np.diff(bars, axis=1).ravel() * scale / 2
    require(
        np.all(half > 0) and np.all(np.diff(fraction) > 0) and np.all(widths > 0), "optical markers"
    )
    shape = radial_factor()
    return {
        "radius_data_fit_um": widths[0],
        "radius_plot_fit_um": widths[1],
        "radius_reported_um": [BEAM_UM, 0.01],
        "absorbance_pct": fraction.tolist(),
        "half_width_pct": half.tolist(),
        "absorbance_1L_reported_pct": [0.32, 0.13],
        "alpha": shape / log(RADIUS_UM / BEAM_UM),
        "reported_alpha": 0.97,
        "alpha_1_over_e_squared": shape / log(RADIUS_UM / (sqrt(2) * BEAM_UM)),
    }


def thermometry(obs, name):
    a = array(obs["fig2b_xy_px"][name], (13, 2))
    # The article states 293–413 K at 10 K intervals. Keep the plotted
    # ordinates too since the lowest blue marker lies above nominal 293 K.
    nominal = np.arange(413, 292, -10)
    plotted = 440 - (a[:, 1] - 663) / 3.1
    require(abs(plotted - nominal).max() < 3.5, "temperature order")
    scale = 70 / 528
    frequency = 1340 + (a[:, 0] - 116.5) * scale
    hot = fit_slope(nominal, frequency, scale)
    alt = fit_slope(plotted, frequency, scale)
    centers = array(obs["s4_centers_px"][name], (17,))
    power = fit_slope(POWERS[name], centers * 80 / 453, 80 / 453)
    # Additional sensitivity diagnostic using a constant effective kappa.
    # dT/dP uses the slope of the published plot, not a measured ambient T.
    dt = power["slope"] / hot["slope"]
    require(dt > 0, "expected red shift")
    factor = 0.0032 * (1 - 0.018) * radial_factor() / (2 * pi * 3.335e-10 * 1000)
    estimate = factor / dt
    target = hot["slope"] * factor / KAPPA["1L" + name][0]
    stress = abs(target - power["slope"]) / power["one_pixel_bound"]
    return {
        "nominal_temperature_K": nominal.tolist(),
        "plotted_temperature_K": plotted.tolist(),
        "G_cm": frequency.tolist(),
        "dG_dT_cm_K": hot,
        "dG_dT_using_plotted_temperature": alt["slope"],
        "dG_dT_reported": CHI[name],
        "dG_dP_cm_mW": power,
        "T_rise_K_per_mW": dt,
        "diagnostic_constant_kappa_W_mK": estimate,
        "slope_for_published_mean_cm_mW": target,
        "adversarial_shift_to_published_mean_px": stress,
    }


def conductivities(obs):
    result = {}
    # Tick endpoints read separately in each S7 panel, from high to low.
    y_axis = {"2L10": (14, 162), "3L10": (14.5, 163), "2L11": (212.5, 360), "3L11": (212, 359.5)}
    for name, (ref, sigma) in KAPPA.items():
        single = name.startswith("1L")
        x, y = array(obs["fig2c_s7_xy_px"][name], (5 if single else 4, 2)).T
        top, bottom = (13.5, 542) if single else y_axis[name]
        scale = 1400 / (bottom - top)
        k = 400 + (bottom - y) * scale
        require(np.all(np.diff(x) > 0) and np.all((k > 400) & (k < 1800)), "conductivity markers")
        result[name] = {
            "kappa_W_mK": k.tolist(),
            "mean": k.mean(),
            "published": [ref, sigma],
            "difference": k.mean() - ref,
            "difference_pct": 100 * (k.mean() / ref - 1),
            "one_pixel_W_mK": scale,
        }
        if single:
            result[name]["temperature_K"] = (300 + (x - 829) * 40 / (1332.5 - 829)).tolist()
    return result


def calculate(obs):
    return {
        "boron_10_fractions": {"10": 0.992, "nat": 0.199, "11": 0.001},
        "fig2a_order": ["bulk", "3L", "2L", "1L"],
        "Raman": raman(obs),
        "optics": optics(obs),
        "heating": {k: thermometry(obs, k) for k in CHI},
        "conductivity": conductivities(obs),
    }


def round_values(x):
    if isinstance(x, dict):
        return {k: round_values(v) for k, v in x.items()}
    if isinstance(x, list):
        return [round_values(v) for v in x]
    if isinstance(x, (float, np.floating)):
        return round(float(x), 7)
    return x


def audit():
    return round_values(calculate(json.loads((HERE / "observations.json").read_text())))


if __name__ == "__main__":
    print(json.dumps(audit(), indent=2, allow_nan=False))
